#include "esp_memory.h"

#include "esp_heap_caps.h"
#include "esp_log.h"

static const char *TAG = "chorus-memory";

#define INTERNAL (MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT)
#define EXTERNAL (MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT)

chorus_session_storage_t *chorus_esp_memory_session_storage(void)
{
    static chorus_session_storage_t *storage;
    if (storage == NULL) {
        storage = heap_caps_malloc(sizeof(*storage), EXTERNAL);
    }
    if (storage == NULL) {
        ESP_LOGE(TAG, "no external RAM for the session's %u bytes of buffers (%u bytes free)",
                 (unsigned)sizeof(*storage), (unsigned)heap_caps_get_free_size(EXTERNAL));
    }
    return storage;
}

void chorus_esp_memory_report(void)
{
    size_t free_bytes = heap_caps_get_free_size(INTERNAL);
    ESP_LOGI(TAG,
             "everything is started: internal RAM free %u bytes, largest block %u, lowest so far "
             "%u; external RAM free %u bytes",
             (unsigned)free_bytes, (unsigned)heap_caps_get_largest_free_block(INTERNAL),
             (unsigned)heap_caps_get_minimum_free_size(INTERNAL),
             (unsigned)heap_caps_get_free_size(EXTERNAL));
    if (free_bytes < CHORUS_INTERNAL_RAM_FLOOR_BYTES) {
        ESP_LOGW(TAG,
                 "that is less internal RAM than the %u bytes this firmware keeps free; the "
                 "speaker plays on, and what next asks for some may be refused",
                 (unsigned)CHORUS_INTERNAL_RAM_FLOOR_BYTES);
    }
}
