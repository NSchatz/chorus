#include "esp_playout.h"

#include <stdint.h>
#include <string.h>

#include "esp_hal.h"
#include "esp_marker.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"

#include "chorus/monotonic.h"

static const char *TAG = "chorus-playout";

/* The writer's stack. It fills one DMA buffer (the buffer itself is static)
 * and calls i2s_channel_write and the loop's tick, neither of which recurses;
 * 4 KiB is ESP-IDF's usual task size for a driver-calling task and is ASSUMED
 * until the bench reads uxTaskGetStackHighWaterMark. */
#define WRITER_STACK_BYTES 4096

/* Above the session (which only fills the buffer), below nothing that must not
 * be preempted: the writer is the one task whose lateness is audible. */
#define WRITER_PRIORITY (configMAX_PRIORITIES - 2)

static chorus_playout_t playout;
static int created;
static SemaphoreHandle_t lock;
static uint8_t block[CHORUS_ESP_HAL_MAX_DMA_BYTES];
static uint32_t block_frames;
static size_t block_bytes;

/* The path's large memory is static, in internal RAM (rule 3 of
 * firmware/endpoint-units.conf), so that an image it does not fit in is one
 * that does not link. Taken from the heap at boot it was a speaker that stayed
 * silent instead (docs/decisions/0000-the-speaker-image-fits-its-internal-ram.md).
 * tools/firmware-ram-check.sh looks for these objects by name in the built
 * image (firmware/check/internal-ram.list). */
static uint8_t playout_ring[CHORUS_PLAYOUT_IMAGE_RING_BYTES];
static chorus_playout_chunk_t playout_chunks[CHORUS_PLAYOUT_IMAGE_CHUNKS];
static chorus_endpoint_dsp_t sound_chain;
static StackType_t writer_stack[WRITER_STACK_BYTES];
static StaticTask_t writer_task;

static void take(void *ctx)
{
    (void)ctx;
    (void)xSemaphoreTake(lock, portMAX_DELAY);
}

static void give(void *ctx)
{
    (void)ctx;
    (void)xSemaphoreGive(lock);
}

chorus_playout_t *chorus_esp_playout_create(const chorus_endpoint_config_t *config,
                                            const chorus_sync_conf_t *sync)
{
    chorus_playout_config_t c = chorus_playout_config_from(
        sync, config->clock.sample_rate_hz, (uint8_t)config->clock.slot_bit_width,
        config->clock.dma_frame_num, CHORUS_PLAYOUT_BUFFER_MS);
    /* The endpoint's own volume ceiling (max_volume, ADR 0074). */
    c.max_volume_thousandths = config->max_volume_thousandths;
    /* The output part's delay after the pins (the line DAC's filter). */
    c.output_delay_frames = config->board.output_delay_frames;
    /* The GPIO marker's period, only when the board names a marker pin. */
    if (config->pins.marker != CHORUS_PIN_NONE) {
        c.marker_period_ns = (uint64_t)config->marker_period_ms * 1000000ull;
    }
    size_t ring_bytes = chorus_playout_ring_bytes(&c);
    if (ring_bytes > sizeof(playout_ring) ||
        chorus_playout_chunk_bytes(&c) > sizeof(playout_chunks)) {
        /* The configuration's own rules refuse this before an image is built. */
        ESP_LOGE(TAG, "a %u-byte jitter buffer is larger than the %u bytes this image reserves",
                 (unsigned)ring_bytes, (unsigned)sizeof(playout_ring));
        return NULL;
    }
    lock = xSemaphoreCreateMutex();
    if (lock == NULL) {
        ESP_LOGE(TAG, "no internal RAM for the playout path's lock");
        return NULL;
    }
    if (chorus_playout_init(&playout, &c, playout_ring, playout_chunks, chorus_monotonic_now_ns) !=
        0) {
        ESP_LOGE(TAG, "the playout configuration is not playable");
        return NULL;
    }
    chorus_playout_set_lock(&playout, take, give, NULL);
    block_frames = config->clock.dma_frame_num;
    block_bytes = (size_t)block_frames * 2u * ((size_t)config->clock.slot_bit_width / 8u);
    if (block_bytes > sizeof(block) || chorus_esp_hal_attach_playout(&playout, config) != 0) {
        ESP_LOGE(TAG, "the playout path could not be attached to the I2S interrupt");
        return NULL;
    }
    (void)chorus_esp_marker_start(config);
    created = 1;
    ESP_LOGI(TAG, "jitter buffer %u bytes (%u frames)", (unsigned)ring_bytes,
             (unsigned)c.capacity_frames);

    /* The sound chain (goal 12, chorus/endpoint_dsp.h), configured from
     * endpoint.conf's two-way and from each `sound` and stream_format the
     * session hands the path; out of the path until a `sound` arrives or the
     * two-way is on. The subwoofer's knobs reach it through
     * chorus_playout_set_sub_knobs (esp_knobs.c). */
    chorus_endpoint_dsp_init(&sound_chain, &config->two_way);
    chorus_playout_set_dsp(&playout, &sound_chain);
    ESP_LOGI(TAG, "sound chain %u bytes, two_way=%s crossover_hz=%u woofer_slot=%u tweeter_slot=%u",
             (unsigned)sizeof(sound_chain), config->two_way.enabled ? "on" : "off",
             (unsigned)config->two_way.crossover_hz, (unsigned)config->two_way.woofer_slot,
             (unsigned)config->two_way.tweeter_slot);
    return &playout;
}

static void writer(void *argument)
{
    chorus_playout_t *p = (chorus_playout_t *)argument;
    i2s_chan_handle_t tx = chorus_esp_hal_i2s_tx();
    uint64_t interval_ns = (uint64_t)p->config.interval_ms * 1000000ull;
    uint64_t next_tick_ns = 0;
    for (;;) {
        (void)chorus_playout_fill(p, block, block_frames);
        size_t written = 0;
        /* Blocks until the DMA frees a buffer, which is the writer's pacing:
         * it runs exactly as fast as the I2S clock consumes. */
        esp_err_t err = i2s_channel_write(tx, block, block_bytes, &written, 1000);
        if (err != ESP_OK) {
            /* The clock was stopped: an amplifier fault (app_main's fault
             * watch) or a channel never started. The output stage is already
             * in high impedance; the counts no longer describe a DMA. */
            ESP_LOGE(TAG, "i2s_channel_write: %s; the writer waits", esp_err_to_name(err));
            vTaskDelay(pdMS_TO_TICKS(1000));
            continue;
        }
        uint64_t now = chorus_monotonic_now_ns();
        if (!chorus_playout_acquired(p) || now >= next_tick_ns) {
            (void)chorus_playout_observe(p, NULL);
            next_tick_ns = now + interval_ns;
        }
    }
}

chorus_playout_t *chorus_esp_playout_get(void)
{
    return created ? &playout : NULL;
}

void chorus_esp_playout_start(chorus_playout_t *p)
{
    (void)xTaskCreateStatic(writer, "chorus-playout", WRITER_STACK_BYTES, p, WRITER_PRIORITY,
                            writer_stack, &writer_task);
}
