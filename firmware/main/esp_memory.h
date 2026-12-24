/* Which buffers live outside the chip, and how much internal RAM is left.
 *
 * The ESP32-S3 has 512 KB of internal RAM, and a speaker's jitter buffer, sound
 * chain, task stacks, DMA buffers and network need most of it. What does not
 * need internal RAM is taken from the module's external RAM, here and in no
 * other unit: this is THE ONLY one the scanner lets name the capability
 * (firmware/check/endpoint_scan.c, EXTERNAL_RAM_UNIT), and what it hands out is
 * the session's two buffers and nothing else (rule 3 of
 * firmware/endpoint-units.conf,
 * docs/decisions/0000-the-speaker-image-fits-its-internal-ram.md).
 *
 * Compiled only by ESP-IDF and claimed no more than the rest of the binding. */

#ifndef CHORUS_ESP_MEMORY_H
#define CHORUS_ESP_MEMORY_H

#include "chorus/session.h"

/* The internal RAM this firmware keeps free once everything has started: room
 * for what asks for internal memory later (an SPI transfer's DMA copy of a
 * frame, the driver of a link that came back). One number for the check on the
 * built image (tools/firmware-ram-check.sh reads it from this line), for the
 * emulator's run and for the board's own warning below. ASSUMED enough: ten
 * whole Ethernet frames and some, not a measured need. */
#define CHORUS_INTERNAL_RAM_FLOOR_BYTES 16384u

/* The two buffers a session works in (chorus/session.h), from external RAM,
 * taken once: a second call answers with the same ones. Call at boot, before
 * anything is powered. NULL when there is no external RAM for them, having said
 * so; there is then no session to run. */
chorus_session_storage_t *chorus_esp_memory_session_storage(void);

/* One console line with what is free, for the moment everything has started,
 * and a warning when it is less than the floor above. */
void chorus_esp_memory_report(void);

#endif /* CHORUS_ESP_MEMORY_H */
