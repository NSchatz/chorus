/* The endpoint, on the board.
 *
 * Deliberately thin. Everything of consequence - the protocol core, the sync
 * core, the bring-up ORDER, the clock and pin rules, the session supervisor's
 * rejoin - is in firmware/src and is graded by `make firmware-check` on a
 * machine with no ESP32-S3. What is here is the sequence those pieces are
 * asked to run in, and the sequence is the same one
 * firmware/tests/test_amp.c grades against a simulated part.
 *
 * NOT HOST-GRADABLE and NOT CLAIMED. This file and esp_hal.c are compiled only
 * by ESP-IDF; the two criteria that grade them, AC-1 and AC-3, are the
 * operator ones, and tools/endpoint-rig-run.sh refuses by name until somebody
 * has the hardware. docs/verification-record.md says so in as many words.
 *
 * The committed configuration is EMBEDDED in the image rather than read from a
 * filesystem the board does not have, and it is parsed by the same reader the
 * host build uses, so the values a bench runs on are the values a host
 * graded. */

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "console_esp.h"
#include "esp_discovery.h"
#include "esp_hal.h"
#include "esp_identity.h"
#include "esp_knobs.h"
#include "esp_link.h"
#include "esp_log.h"
#include "esp_memory.h"
#include "esp_ota.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

#include "esp_playout.h"
#include "esp_provision.h"
#include "esp_store.h"

#include "chorus/amp.h"
#include "chorus/endpoint_config.h"
#include "chorus/line_dac.h"
#include "chorus/link.h"
#include "chorus/playout.h"
#include "chorus/session.h"
#include "chorus/sync_conf.h"
#include "chorus/telemetry.h"
#include "chorus/wifi.h"

static const char *TAG = "chorus-endpoint";

/* firmware/config/endpoint.conf, embedded by the component's CMakeLists. */
extern const char endpoint_conf_start[] __asm__("_binary_endpoint_conf_start");
extern const char endpoint_conf_end[] __asm__("_binary_endpoint_conf_end");
/* The board profile the image was built for (firmware/boards/, chosen by
 * tools/firmware-image.sh), embedded under one fixed name. */
extern const char board_profile_conf_start[] __asm__("_binary_board_profile_conf_start");
extern const char board_profile_conf_end[] __asm__("_binary_board_profile_conf_end");

/* config/sync.conf, embedded the same way (audit A-12): the loop's constants
 * come from the one file the Linux client is held to, not from literals. */
extern const char sync_conf_start[] __asm__("_binary_sync_conf_start");
extern const char sync_conf_end[] __asm__("_binary_sync_conf_end");

/* The session task's stack. The session decodes FLAC and Opus inline, and
 * libopus (built with VAR_ARRAYS, third_party/opus/chorus-build.txt) keeps its
 * scratch on the caller's stack: decoding the RFC 8251 CELT stereo vector took
 * 22,056 bytes of stack on the host (x86-64, -O2; the method is in
 * docs/decisions/0058-the-endpoint-playout-path.md), FLAC 10,048. 32 KiB is that plus the session's
 * own frames with headroom for the Xtensa windowed ABI; ASSUMED until the bench reads
 * uxTaskGetStackHighWaterMark (ESP-IDF's tasks take bytes). */
#define SESSION_STACK_BYTES 32768
#define SESSION_PRIORITY 5

/* How often the amplifier's fault register is read while audio is playing. A
 * fault that is surfaced a second late is still surfaced; one that is never
 * read is not. */
#define FAULT_POLL_MS 1000
/* The poll's calls go down into the I2C driver and the log; the report and the
 * line they fill are not on this stack (fault_watch_t). ASSUMED until the bench
 * reads the high-water mark (the console's `resources`). */
#define FAULT_STACK_BYTES 4096

/* Both tasks' stacks are static, in internal RAM, like the playout path's
 * memory (esp_playout.c): an image they do not fit in does not link, where a
 * stack the heap could not give was a speaker that stayed silent
 * (docs/decisions/0344-the-speaker-image-fits-its-internal-ram.md).
 * tools/firmware-ram-check.sh looks for them by name in the built image. */
static StackType_t session_stack[SESSION_STACK_BYTES];
static StaticTask_t session_control;
static StackType_t fault_stack[FAULT_STACK_BYTES];
static StaticTask_t fault_control;

/* One telemetry line of text: the bring-up's below, and from the moment the
 * fault watch starts the watch's alone. */
static char telemetry_line[1024];

/* Everything the fault watch needs. It shares the I2C bus and the output stage
 * with nothing else: the session supervisor touches a socket, a filter and the
 * playout buffer, and the playout writer only writes to the I2S channel, which
 * the driver serialises itself (ESP-IDF v6.1 I2S guide, "Thread Safety"). */
typedef struct {
    const chorus_endpoint_config_t *config;
    chorus_i2c_bus_t *bus;
    chorus_output_stage_t *stage;
    chorus_i2s_controller_t *controller;
    chorus_telemetry_t *telemetry;
    /* What a poll fills: 3.6 KB, on no task's stack. app_main's, which is done
     * with it when the watch starts. */
    chorus_amp_report_t *report;
} fault_watch_t;

/* Everything the session task needs; static, like the rest of what app_main
 * hands to a task that outlives it. */
typedef struct {
    chorus_session_config_t session;
    chorus_i2s_controller_t *controller;
    chorus_output_stage_t *stage;
    chorus_audio_output_t output;
    const chorus_amp_config_t *amp;
    chorus_i2c_bus_t *bus;
} session_task_t;

/* AC-5, on the board: read the fault register, and on a fault stop the audio
 * and say which fault by name. Never swallow one, and never keep playing
 * through one. */
static void fault_watch(void *argument)
{
    fault_watch_t *watch = (fault_watch_t *)argument;
    for (;;) {
        vTaskDelay(pdMS_TO_TICKS(FAULT_POLL_MS));
        chorus_amp_status_t status = chorus_amp_poll_fault(
            &watch->config->amp, watch->bus, watch->stage, watch->controller, watch->report);
        chorus_telemetry_record_amp(watch->telemetry, watch->report);
        if (status != CHORUS_AMP_OK) {
            chorus_telemetry_line(watch->telemetry, telemetry_line, sizeof(telemetry_line));
            ESP_LOGE(TAG, "%s", telemetry_line);
            ESP_LOGE(TAG, "%s", watch->report->detail);
            /* chorus_amp_poll_fault has already stopped the clock and put the
             * output stage in high impedance. The watch stops rather than
             * re-reading a part it has just shut down. */
            vTaskDelete(NULL);
            return;
        }
    }
}

/* The output stage back to high impedance, on every path that stops after the
 * output came up: the amplifier's shutdown, or the line DAC's mute and then its
 * clock. A board that plays through nothing (the emulated one) has no output
 * stage, and nothing is asked of a bus that was never created. */
static void output_stage_off(chorus_audio_output_t output, const chorus_amp_config_t *amp,
                             chorus_i2c_bus_t *bus, chorus_output_stage_t *stage,
                             chorus_i2s_controller_t *controller)
{
    if (output == CHORUS_AUDIO_OUTPUT_AMPLIFIER) {
        (void)chorus_amp_shut_down(amp, bus, stage, controller);
    } else if (output == CHORUS_AUDIO_OUTPUT_LINE_DAC) {
        chorus_line_dac_stop(stage, controller);
    }
}

/* The session runs in its own task, sized for the decoders, rather than on
 * app_main's (CONFIG_ESP_MAIN_TASK_STACK_SIZE). */
static void session_task(void *argument)
{
    session_task_t *task = (session_task_t *)argument;
    static chorus_session_result_t result;
    (void)chorus_session_run(&task->session, &result);

    /* run_seconds is zero, so the line above does not return while the board
     * has power. If it ever does, the output stage goes dead rather than being
     * left live with nothing feeding it. */
    if (task->output != CHORUS_AUDIO_OUTPUT_NONE) {
        output_stage_off(task->output, task->amp, task->bus, task->stage, task->controller);
        ESP_LOGE(TAG, "the session ended; the output stage is in high impedance");
    } else {
        ESP_LOGE(TAG, "the session ended (%s): %s", chorus_session_end_name(result.end),
                 result.detail);
    }
    vTaskDelete(NULL);
}

/* Whether an embedded text can be read where it lies in flash, with no copy in
 * RAM: the build ends each of them with a NUL (EMBED_TXTFILES in this
 * component's CMakeLists; ESP-IDF v6.1's tools/cmake/scripts/
 * data_file_embed_asm.cmake appends it before the end symbol). Looked at rather
 * than trusted, because without it the reader would run on into whatever
 * follows. The address is an integer because C does not define stepping back
 * from the end symbol, which the compiler sees as an object of its own. */
static int ends_with_nul(const char *end)
{
    return *(const char *)((uintptr_t)end - 1u) == '\0';
}

/* The same validation the host build gates its compile on. A board that
 * somehow booted an image built from a configuration that breaks a platform
 * rule stops here rather than driving a loudspeaker with it. Its findings are
 * 6 KB, needed only here, so they are given back. */
static int configuration_holds(const chorus_endpoint_config_t *config)
{
    enum {
        FINDINGS = 16
    };
    chorus_finding_t *findings = malloc(FINDINGS * sizeof(*findings));
    if (findings == NULL) {
        ESP_LOGE(TAG, "no memory to check the configuration; no clock is started");
        return 0;
    }
    size_t count = 0;
    chorus_endpoint_config_validate(config, findings, FINDINGS, &count);
    for (size_t i = 0; i < count; i++) {
        ESP_LOGE(TAG, "FAIL %s :: %s", findings[i].rule, findings[i].detail);
    }
    free(findings);
    if (count > 0) {
        ESP_LOGE(TAG, "the committed configuration is refused; no clock is started");
    }
    return count == 0;
}

void app_main(void)
{
    if (!ends_with_nul(endpoint_conf_end) || !ends_with_nul(board_profile_conf_end) ||
        !ends_with_nul(sync_conf_end)) {
        ESP_LOGE(TAG, "an embedded configuration text has no end; nothing is started");
        return;
    }

    /* Static, like everything below that the fault watch is handed: the watch
     * is its own task and outlives this function if the session ever returns,
     * so nothing it points at may live on this task's stack. The board
     * profile is laid over endpoint.conf by the reader the host build grades
     * (firmware/tests/test_link.c). */
    static chorus_endpoint_config_t config;
    char detail[512];
    detail[0] = '\0';
    if (chorus_endpoint_config_parse_profile(
            &config, "firmware/config/endpoint.conf", endpoint_conf_start,
            "the embedded board profile", board_profile_conf_start, detail, sizeof(detail)) != 0) {
        ESP_LOGE(TAG, "%s", detail);
        return;
    }
    /* Which board this image believes it is on, and how sure it is. */
    ESP_LOGI(TAG, "board profile=%s model=\"%s\" status=%s needs_item=\"%s\" link=%s",
             config.board.profile, config.board.model,
             chorus_board_status_name(config.board.model_status), config.board.needs_item,
             chorus_transport_name(config.link.transport));

    /* The serial console (audit A-13), as soon as the configuration has parsed,
     * so it answers on a board whose bring-up stops below. Runtime-only
     * settings and the bench's commands; a console that cannot start is logged
     * and the endpoint runs on without it. */
    (void)chorus_esp_console_start(&config);

    if (!configuration_holds(&config)) {
        return;
    }

    /* The session's two buffers (esp_memory.c), before anything is powered: a
     * board that cannot give them has no session to run and says so here. */
    chorus_session_storage_t *storage = chorus_esp_memory_session_storage();
    if (storage == NULL) {
        return;
    }

    /* What the board keeps across boots (goal 14, chorus/store.h): NVS, once,
     * before anything reads it. A store that cannot be initialised is said
     * and nothing is erased; whoever needs it then refuses by name. */
    (void)chorus_esp_store_init();

    /* Which slot runs and what the bootloader recorded about it (goal 14),
     * and, for an image on its trial boot, the backstop that rolls it back
     * if nothing below ever gets as far as a session. */
    chorus_esp_ota_boot_report(config.ota_confirm_seconds);

    /* Whether this board plays through anything (goal 14, chorus/
     * endpoint_config.h), and through what. Every speaker does: the amplifier,
     * or on the subwoofer a line DAC with no control bus (chorus/line_dac.h),
     * which has no I2C bus, no register map and no fault watch. The
     * emulator's board declares `none` (the validation above refuses that on
     * any other link), and then no I2C bus, I2S channel, amplifier, playout
     * path or fault watch is brought up: the session runs with nowhere to
     * play, and everything else below is the code a speaker runs. */
    const chorus_audio_output_t output = config.board.audio_output;
    const int plays = output != CHORUS_AUDIO_OUTPUT_NONE;
    const int amplifier = output == CHORUS_AUDIO_OUTPUT_AMPLIFIER;
    if (!plays) {
        ESP_LOGW(TAG, "board_audio_output = none: no amplifier, no I2S and no I2C are brought up "
                      "(the emulated board); the session runs with nowhere to play");
    }

    static chorus_i2c_bus_t bus;
    static chorus_output_stage_t stage;
    static chorus_i2s_controller_t controller;
    if (plays && chorus_esp_hal_init(&config, &bus, &stage, &controller) != 0) {
        ESP_LOGE(TAG, "the hardware could not be brought up; the output stage stays dead");
        return;
    }

    /* config/sync.conf, then the playout path, BEFORE the amplifier's
     * bring-up starts the I2S clock: the path preloads the stopped channel's
     * DMA ring so that written and consumed count the same frames. */
    static chorus_sync_conf_t sync;
    if (chorus_sync_conf_parse(&sync, "config/sync.conf", sync_conf_start, detail,
                               sizeof(detail)) != 0) {
        ESP_LOGE(TAG, "%s", detail);
        return;
    }
    chorus_playout_t *playout = plays ? chorus_esp_playout_create(&config, &sync) : NULL;
    if (plays && playout == NULL) {
        ESP_LOGE(TAG, "no playout path; the output stage stays dead");
        return;
    }

    static chorus_telemetry_t telemetry;
    chorus_telemetry_init(&telemetry);

    static chorus_amp_report_t report;
    if (plays) {
        /* The line DAC's clock starts into a muted part, which stays muted
         * until the writer runs (below). */
        chorus_amp_status_t status =
            amplifier ? chorus_amp_bring_up(&config.amp, &config.gain, &config.clock, &bus, &stage,
                                            &controller, &report)
                      : chorus_line_dac_start(&config.clock, &stage, &controller, &report);
        chorus_telemetry_record_amp(&telemetry, &report);
        if (status != CHORUS_AMP_OK) {
            chorus_telemetry_line(&telemetry, telemetry_line, sizeof(telemetry_line));
            /* Surfaced, not swallowed, and the endpoint stops here rather than
             * starting a session it cannot play. */
            ESP_LOGE(TAG, "%s", telemetry_line);
            ESP_LOGE(TAG, "%s", report.detail);
            return;
        }
        ESP_LOGI(TAG, "%s", report.detail);
    }

    /* The link, before the session is told it is usable.
     *
     * P1: a wired endpoint brings up the W5500 and never the radio; a
     * wireless one (the compact speakers' Wi-Fi tier, K91) runs
     * `chorus#WIFI-7`'s bring-up, which SETS the power save mode from the
     * committed configuration rather than inheriting it, reads it back and
     * publishes it on the line below. firmware/src/link.c decides which, and
     * firmware/tests/test_link.c grades that decision. A bring-up that left the
     * link down stops here rather than opening a session against no network,
     * and the output stage goes back to high impedance rather than being left
     * live with nothing feeding it. */
    chorus_radio_t radio;
    chorus_esp_hal_radio(&radio);
    chorus_ethernet_t ethernet;
    if (config.link.transport == CHORUS_TRANSPORT_EMULATED) {
        /* The emulator's controller instead of the W5500 (esp_link.h). */
        chorus_esp_link_emulated(&ethernet);
    } else {
        chorus_esp_link_ethernet(&ethernet);
    }
    /* Goal 14: a wireless speaker gets its network from the store, or raises
     * its own access point and waits here until a phone gives it one
     * (esp_provision.h). In a wired image this is nothing. */
    chorus_esp_provision_or_join(&config, &radio);
    static chorus_link_report_t link;
    chorus_bring_up_status_t link_status =
        chorus_link_bring_up(&config.link, &config.eth, &config.pins, &ethernet, &radio, &link);
    chorus_telemetry_record_wifi(&telemetry, &link.wifi);
    chorus_telemetry_line(&telemetry, telemetry_line, sizeof(telemetry_line));
    if (link.link_up) {
        ESP_LOGI(TAG, "%s", telemetry_line);
        ESP_LOGI(TAG, "%s", link.detail);
    } else {
        ESP_LOGE(TAG, "%s", telemetry_line);
        ESP_LOGE(TAG, "%s", link.detail);
        ESP_LOGE(TAG, "%s", link.wifi.detail);
    }
    if (!link.link_up) {
        ESP_LOGE(TAG, "the link is down (%s); no session is opened",
                 chorus_bring_up_status_name(link_status));
        output_stage_off(output, &config.amp, &bus, &stage, &controller);
        return;
    }

    /* The writer, now that the clock runs: it paces itself on the DMA. Then
     * the line DAC's mute is released (pin_amp_power_down high), the moment
     * playout starts. */
    if (plays) {
        chorus_esp_playout_start(playout);
    }
    if (output == CHORUS_AUDIO_OUTPUT_LINE_DAC) {
        if (chorus_line_dac_unmute(&stage, &report) != CHORUS_AMP_OK) {
            ESP_LOGE(TAG, "%s", report.detail);
            output_stage_off(output, &config.amp, &bus, &stage, &controller);
            return;
        }
        ESP_LOGI(TAG, "%s", report.detail);
    }

    /* The subwoofer's knobs, into the sound chain once it plays (a board
     * without them reads none). */
    if (plays) {
        (void)chorus_esp_knobs_start(&config, playout);
    }

    static session_task_t task;
    chorus_session_config_t *session = &task.session;
    memset(session, 0, sizeof(*session));
    snprintf(session->server, sizeof(session->server), "%s", config.server_address);
    if (config.link.transport == CHORUS_TRANSPORT_EMULATED) {
        /* The emulator's network carries no multicast and the committed
         * address is the guest's own loopback; its server is the gateway the
         * address lease named, at the committed port (chorus/link.h). The
         * emulator is also the one board with nobody at its console, so the
         * session's events go to the console, where the run that grades it
         * reads them (tools/qemu-boot-run.sh). */
        static char gateway[32];
        static char emulated_server[sizeof(session->server)];
        if (chorus_esp_link_gateway(gateway, sizeof(gateway)) == 0 &&
            chorus_link_emulated_server(gateway, config.server_address, emulated_server,
                                        sizeof(emulated_server)) == 0) {
            snprintf(session->server, sizeof(session->server), "%s", emulated_server);
            ESP_LOGI(TAG, "emulated link: the server is the gateway, %s", session->server);
        } else {
            ESP_LOGE(TAG,
                     "emulated link: the address lease named no gateway; the session keeps "
                     "the configured %s",
                     session->server);
        }
        session->event_log_path = "/dev/console";
    }
    session->storage = storage;
    session->first_backoff_ms = config.reconnect_first_backoff_ms;
    session->max_backoff_ms = config.reconnect_max_backoff_ms;
    session->run_seconds = 0; /* until the power goes away */
    session->sync_interval_ms = sync.sync_interval_ms;
    session->filter_window = sync.filter_window;
    session->smoothing_alpha = sync.smoothing_alpha;
    session->playout = playout;
    /* The update unit; it confirms or rolls back through the session, never
     * from here (firmware/main/esp_ota.c is the only unit that names the
     * calls). */
    session->ota = chorus_esp_ota_unit(config.board.profile, config.ota_confirm_seconds);
    /* What the speaker reports about itself in telemetry (goal 15): the link
     * it was built for, the radio's signal, the heap. */
    static chorus_transport_t health_transport;
    health_transport = config.link.transport;
    session->health = chorus_esp_hal_health;
    session->health_ctx = &health_transport;
    task.controller = &controller;
    task.stage = &stage;
    /* `none` on a board that plays through nothing: the session task then has
     * no output stage to put in high impedance if the session ever ends. */
    task.output = output;
    task.amp = &config.amp;
    task.bus = &bus;

    /* The fault poll runs BESIDE the session, in its own task, rather than
     * between slices of it: the supervisor's state - the backoff, the filter,
     * the counters - lives inside one call to chorus_session_run, and cutting
     * that call into one-second pieces would reset the very thing AC-4 is
     * about. An amplifier that faults while audio is playing has its output
     * stage placed in high impedance and its clock stopped by
     * chorus_amp_poll_fault, so the audio stops at the pins whatever the
     * session is doing, and the condition is published by name. */
    static fault_watch_t watch;
    watch.config = &config;
    watch.bus = &bus;
    watch.stage = &stage;
    watch.controller = &controller;
    watch.telemetry = &telemetry;
    watch.report = &report;
    /* An amplifier's alone: a line DAC has no fault register to read. */
    if (amplifier) {
        (void)xTaskCreateStatic(fault_watch, "chorus-amp-fault", FAULT_STACK_BYTES, &watch, 5,
                                fault_stack, &fault_control);
    }

    /* The console's hooks into the session (audit A-13): `server` and `status`. */
    chorus_esp_console_attach(session);

    /* Who this board is and where its server is (goal 14), with the link up
     * and before the session runs. The identity is the store's: an id and a
     * Noise key made at the first boot and the same at every boot after, so
     * the server that adopted this board knows it again. A board that cannot
     * keep one opens no session: under an id and key that change at the next
     * boot it would be adopted once and refused ever after. Then the server:
     * a DNS-SD browse, else the last server this board shook hands with, else
     * a configured address that is not loopback (firmware/src/discovery.c). */
    if (chorus_esp_identity_load(session) != 0) {
        ESP_LOGE(TAG, "this board has no identity it can keep; no session is opened and the "
                      "output stage goes back to high impedance");
        output_stage_off(output, &config.amp, &bus, &stage, &controller);
        return;
    }
    chorus_esp_discovery_locate(session);

    (void)xTaskCreateStatic(session_task, "chorus-session", SESSION_STACK_BYTES, &task,
                            SESSION_PRIORITY, session_stack, &session_control);

    /* Everything is started: how much memory is left, for whoever watches a
     * first boot (docs/first-sound.md). */
    chorus_esp_memory_report();
    /* app_main returns and its task is deleted (CONFIG_ESP_MAIN_TASK_STACK_SIZE
     * help: "If app_main() returns then this task is deleted"), which gives its
     * own stack back to the figures above; everything the tasks above use is
     * static. */
}
