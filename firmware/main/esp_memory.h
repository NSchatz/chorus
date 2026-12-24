/* How much internal RAM a speaker keeps free.
 *
 * Compiled only by ESP-IDF and claimed no more than the rest of the binding. */

#ifndef CHORUS_ESP_MEMORY_H
#define CHORUS_ESP_MEMORY_H

/* The internal RAM this firmware keeps free once everything has started: room
 * for what asks for internal memory later (an SPI transfer's DMA copy of a
 * frame, the driver of a link that came back). The check on the built image
 * (tools/firmware-ram-check.sh) reads it from this line. ASSUMED enough: ten
 * whole Ethernet frames and some, not a measured need. */
#define CHORUS_INTERNAL_RAM_FLOOR_BYTES 16384u

#endif /* CHORUS_ESP_MEMORY_H */
