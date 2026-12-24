# 0000: a speaker's image holds its audio memory in internal RAM when it is linked, the session's two buffers live in external RAM, and an image that would run short is refused

- Status: decided, 2026-12-24
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `firmware/main/esp_playout.c`, `firmware/main/app_main.c`,
  `firmware/main/esp_knobs.c` (the static objects), `firmware/main/esp_memory.{c,h}` (what is
  outside, the floor, the line at boot), `firmware/src/session.c` (`chorus_session_storage_t`),
  `firmware/check/internal-ram.list` and `tools/firmware-ram-check.sh` (the check on a built image),
  `tools/qemu-boot-run.sh` (the check on a booted one), `firmware/check/endpoint_scan.c`
  (rule 3), `firmware/sdkconfig.defaults`, `firmware/sdkconfig.compact-s3-wifi`,
  `firmware/sdkconfig.qemu-s3-openeth`, `firmware/main/CMakeLists.txt` and `firmware/Makefile`
  (the limit on a stack frame)
- Amends: [0058](0058-the-endpoint-playout-path.md) decision 5 (the jitter buffer came from the
  heap) and the question it left open;
  [0109](0109-an-emulator-board-profile-and-the-pinned-emulator.md) decision 1 (the emulated
  board's two memory options) and its finding about the speakers; rule 3 of
  `firmware/endpoint-units.conf`

## Context

**The images of v0.3.0 could not play a note.** At boot the jitter buffer asks the heap for 57,600
bytes of internal RAM in one piece. On a wired board the only region that large has 85,008 bytes
after the image, ESP-IDF sets 32,768 of them aside for DMA before `app_main` runs, and 52,240 are
left. The request is refused, the console says so, and the speaker stays silent. The figures are in
the released image itself: its memory map, and the arguments its code passes.

Nothing saw it. The endpoint's tests run on a host, where memory is not short. The emulated board
plays through nothing, so it takes neither the jitter buffer nor the sound chain. ADR 0058 left the
question to the bench ("Whether the internal heap closes is not known here"), ADR 0109 found the
emulated board short of one 32 KiB block and gave that board two options of its own.

**A second fault waited behind the first.** The task that watches the amplifier for a fault had a
4,096-byte stack and a function with a 4,672-byte frame. One second after a speaker that did start,
it would have written past its stack.

**A comment was untrue.** `firmware/sdkconfig.defaults` set `CONFIG_SPIRAM_USE_MALLOC=n` "to keep
DMA descriptors out of external RAM". The option is one of a Kconfig choice, where `n` selects
nothing: every image was built with it on, and the build log said so each time.

## Decision

1. **What the audio path touches is static, in internal RAM**: the jitter buffer and its index, the
   sound chain, and the stacks of the session, the audio writer, the amplifier watch and the
   subwoofer's knobs (`xTaskCreateStatic`). An image they do not fit in does not link. Their sizes
   are settled when the image is built, so a configuration that needs a larger jitter buffer is
   refused with the others (`jitter-buffer-larger-than-the-image-reserves`).
2. **The session's two buffers live in external RAM**: 69,634 bytes it receives into, and 34,560 it
   decodes into. No interrupt touches them, no I2S DMA, and not the audio writer's task, which
   reads the jitter buffer. They are the only memory chorus asks for there by name, once, at boot,
   before the amplifier is powered; a board that cannot give them says so and stops. Rule 3 of
   `firmware/endpoint-units.conf` now says this: one unit may ask for external RAM
   (`firmware/main/esp_memory.c`, named in the scanner), it may not ask for DMA memory, and an
   attribute that places an object there is refused in every unit.
3. **A plain `malloc()` of more than 4 KiB comes from external RAM first**
   (`CONFIG_SPIRAM_MALLOC_ALWAYSINTERNAL`; ESP-IDF's default is 16 KiB). Such memory is for the
   processor alone: what has to be internal, or within a DMA's reach, is asked for by capability.
   It is the decoders that matter. With the default, a FLAC stream whose blocks are 1,472 frames
   long would take 40,040 bytes of internal RAM; now 8,344 is the most any block length can. No
   server sends a speaker a coded stream yet. The limit is a preference: each side falls back to
   the other.
4. **The Wi-Fi driver's code runs from flash** (`CONFIG_ESP_WIFI_IRAM_OPT` and
   `CONFIG_ESP_WIFI_RX_IRAM_OPT` off). On this chip code in RAM and the heap share one memory, and
   the driver's takes up to 26,051 bytes of it in every image, the wired ones too, which link the
   driver and never start it. With them on, the subwoofer's image would be 3,700 bytes too large to
   link, by the sum below, and the Wi-Fi one at the limit.
5. **On the Wi-Fi board, memory nobody asks to be internal comes from external RAM first**: the
   driver's and lwIP's frames and state, and every plain `malloc()`
   (`firmware/sdkconfig.compact-s3-wifi`). With the wired boards' rules the sum below left a new
   Wi-Fi speaker nothing while it is being set up.
6. **Every built image is held to a sum.** `tools/firmware-ram-check.sh` reads from the image where
   its heap begins, subtracts what `firmware/check/internal-ram.list` says a running speaker takes,
   line by line with where each number comes from, and refuses an image that would be left with less
   than 16,384 bytes, while it starts or once it runs. It also refuses an image in which one of
   decision 1's objects is no longer static. It runs wherever an image is built, a release's too.
7. **The emulated board runs under a speaker's rules**, not its own, and its boot is held to the
   same sum: at its lowest it may not have less than the image was let through with. Less would mean
   that the list misses a need.
8. **The console says at boot what is left**, in one line once everything is started, and warns when
   it is less than the floor (`docs/first-sound.md`).
9. **No function of chorus's own takes a frame of more than 2,048 bytes** in the image (3,072 in the
   host build, whose compiler inlines more). It is a compiler error, held by
   `tools/conventions/check-c-flags.sh`. The amplifier watch's report and line are static now.

## The sum

Bytes. This is the arithmetic from before the first build, from the compiled objects and the pinned
sources; the pull request's own build corrects it.

| | wired: brick, LouderHat, two-way | subwoofer | Wi-Fi compact | emulated | where the number comes from |
|---|---|---|---|---|---|
| code that runs from RAM | 58,500 to 64,500 | the same | the same | the same | v0.3.0's 84,480, less the Wi-Fi driver's (20,000 to 26,000, the linker decides) |
| static data | 251,870 | 260,994 | 257,462 | 251,870 | the compiled objects, and ESP-IDF's own part of v0.3.0 |
| in it: session's stack | 32,768 | 32,768 | 32,768 | 32,768 | `app_main.c`; libopus takes 22,056 of it (ADR 0058) |
| in it: jitter buffer and index | 58,256 | 58,256 | 58,256 | 58,256 | 200 ms at 48 kHz, two 24-bit slots |
| in it: sound chain | 75,024 | 75,024 | 75,024 | 75,024 | `sizeof(chorus_endpoint_dsp_t)`, the same with the two-way crossover on or off |
| in it: writer's and watch's stacks, knobs' stack | 8,192 | 11,264 | 8,192 | 8,192 | `esp_playout.c`, `app_main.c`, `esp_knobs.c` |
| **heap** | **137,800 to 143,800** | **128,700 to 134,700** | **132,300 to 138,300** | **137,800 to 143,800** | what the image leaves up to 0x3FCE9710, and two regions of 22,308 and 32,768 |
| of it set aside for DMA | 32,768 | 32,768 | 32,768 | 32,768 | `CONFIG_SPIRAM_MALLOC_RESERVE_INTERNAL`; usable by any internal request |
| ESP-IDF's tasks | 18,976 | 18,976 | 18,976 | 18,976 | idle, IPC, timers, events, lwIP: their options and `esp_task.h` |
| the console's task | 16,484 | 16,484 | 16,484 | 16,484 | `console_esp.c` |
| the heap's tables, small objects | 8,000 | 8,000 | 8,000 | 8,000 | 6,978 measured on the emulated board (v0.3.0), rounded up |
| plain mallocs of 4 KiB or less | 8,192 | 8,192 | 0 | 8,192 | ASSUMED |
| the watch over an update's first boot | 4,196 | 4,196 | 4,196 | 4,196 | `esp_ota.c` |
| I2S DMA buffers and channel | 9,640 | 9,640 | 9,640 | none | 6 buffers of 240 frames of 6 bytes; 1,000 for the channel ASSUMED |
| I2C driver | 1,500 | none | 1,500 | none | ASSUMED |
| network driver | 7,718 | 7,718 | 38,936 | 12,196 | W5500, Wi-Fi and emulator sources; 2,000 and 4,628 of the first two ASSUMED |
| only while it starts | 8,804 | 8,804 | 16,804 | 8,804 | `app_main`'s task, and a new Wi-Fi speaker's setup (3,804 ASSUMED) |
| only once it runs | 21,364 | 21,364 | 1,652 | 21,364 | the session's TCP window and send buffer, and a FLAC decoder's blocks (8,344) |
| **left while it starts** | **54,300 to 60,300** | **46,700 to 52,700** | **17,700 to 23,700** | **61,000 to 67,000** | |
| **left once it runs** | **41,800 to 47,800** | **34,200 to 40,200** | **32,900 to 38,900** | **48,400 to 54,400** | |

**The largest free block** cannot be added up: it depends on the order in which things are taken.
Three of the heap's four pieces are 32,768 bytes or smaller, so expect about 31,000, or less. After
the start the largest piece anything asks for by capability is a task's stack of 4 KiB (the watch
over an update); plain mallocs fall back to external RAM.

**What the margin rests on.** The lines about FreeRTOS, ESP-IDF's tasks, the console, lwIP and the
heap itself are checked by the emulated board's boot. The W5500's, the audio output's and the
radio's are not: their hardware is not in the emulator, and their numbers are read from the drivers
or ASSUMED, as the list says line by line. The Wi-Fi image has the thinnest margin and the least
behind it: no radio has run any image of chorus.

## What is not measured

- **Time.** Decrypting and decoding now happen in external RAM, which is slower than internal RAM
  and shares its cache with the code in flash. How much of the processor that costs is for the bench
  (`docs/bench-packet.md`, S6); nothing here claims it is little.
- **The audio writer can wait a little longer.** The session holds the playout path's lock while it
  copies a chunk into the jitter buffer, and it now copies from external RAM. The writer's own reads
  are all internal.
- **Wi-Fi with its code in flash.** Espressif's figure for this chip is 35 Mbit/s of received TCP
  under those options, with a larger window than this image's; a speaker needs under 3. No radio has
  run this image.
- **The memory on a real board.** The first boot prints it.

## What ESP-IDF does with the outside buffer

Two peripherals can meet the receive buffer, and ESP-IDF handles both. The SHA engine reads a
handshake's or an update's bytes by DMA: its driver writes the cache back first and keeps its
descriptors inside (`components/mbedtls/port/sha/core/sha.c`). The flash writer cannot read external
RAM while it writes, so it copies 32 bytes at a time, each a program operation of its own; an
update now passes 1,024 internal bytes at a time (`firmware/main/esp_ota.c`).

## What was not chosen

- **The jitter buffer in external RAM.** BRIEF.md section 5 says "PSRAM is where the jitter buffer
  lives", with the innermost I2S buffers inside; ADR 0058 kept it internal and so does this. The
  audio writer reads it against the DMA's deadline, and what external RAM does to that beside flash
  and Wi-Fi has not been measured. It would free another 57,600 bytes, so it is the next thing to
  try if a board shows the margin is too thin, with a measurement.
- **A smaller jitter buffer or chain.** The first is what carries a speaker over a Wi-Fi stall, the
  second is the room's equaliser.
- **`EXT_RAM_BSS_ATTR` for the two buffers.** It places them with nobody asking, and it can be put
  as easily on an object that must not be there. A request can be refused, and says so.
- **The Wi-Fi board's rules on the wired ones.** They fit without, and network frames in external
  RAM would cost the W5500 a copy each.
- **Leaving the Wi-Fi driver out of the wired images.** It would give back about 14 KB more. It is a
  change to how the radio is bound and not needed for this.
- **ESP-IDF's fixed size for static RAM** (`CONFIG_ESP32S3_USE_FIXED_STATIC_RAM_SIZE`). It limits
  the static part and says nothing about what the heap must still hold.

## What it costs

- **`dsp-cost` answers `no memory for a 72792 byte chain` on every image**, because it wants a second
  sound chain beside the one that is now always there. v0.3.0 had no room for it either. Lending it
  the image's own chain while nothing plays is the way back, and a task of its own.
- **Wi-Fi throughput**, as above.
- **A change that adds a task, a large buffer or a driver adds its line to the list**, and an image
  that no longer has the room is refused. That is the point.

## What was read

- ESP-IDF v6.1, commit fff9895c82d744c7237be8847347bdd1b07c6643 (Apache-2.0), read 2026-12-24:
  `components/heap/port/esp32s3/memory_layout.c` and `heap_caps_init.c`,
  `components/esp_psram/esp_psram.c` and `Kconfig.spiram.common`,
  `components/esp_system/ld/esp32s3/memory.ld.in`, `include/esp_task.h` and `esp_ipc.c`,
  `components/freertos/port_common.c`, `components/esp_driver_i2s/i2s_common.c`,
  `components/esp_driver_i2c/i2c_master.c`, `components/esp_eth/src/openeth/`,
  `components/lwip/Kconfig`, `components/esp_wifi/Kconfig` and `linker.lf`,
  `components/esp_http_server/`, `components/mbedtls/port/sha/core/sha.c`,
  `components/spi_flash/esp_flash_api.c`, `tools/cmake/scripts/data_file_embed_asm.cmake`,
  `docs/en/api-guides/external-ram.rst` and
  `docs/en/api-guides/wifi-driver/wifi-performance-and-power-save.rst`.
- Espressif's Wi-Fi libraries for that version, esp32-wifi-lib commit
  7cd4d7b2b4acc38aead43b029ac9409c3eba9c54 (Apache-2.0): section sizes, and the sizes its functions
  ask the heap for, read from the compiled library, 2026-12-24.
- espressif/w5500 2.0.0 and espressif/wiznet_common 1.0.0 (Apache-2.0), `wiznet_mac_common.c`, read
  2026-12-24.
- The released images of v0.3.0 (their memory map and code), and the emulated board's console from
  the nightly run 51093423128 of 2026-12-22, read 2026-12-24.
