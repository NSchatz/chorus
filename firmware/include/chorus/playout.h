/* The endpoint's playout path: the jitter buffer, the I2S writer's source of
 * frames, the DMA-consumed-frames measure and the servo it feeds (audit A-9,
 * chorus goal 8).
 *
 * The Linux client's design, on a board (crates/client-linux/src/sync.rs,
 * buffer.rs and run.rs). There the device delay is ALSA's `snd_pcm_delay`;
 * here there is no ALSA, so the endpoint measures it itself: every frame the
 * writer hands the I2S driver is counted as written, and every DMA buffer the
 * controller finishes sending is counted as consumed, IN THE INTERRUPT, and
 * stamped there on the monotonic clock. Written minus consumed, less the part
 * of the current buffer that has played since that stamp, is how far the next
 * frame written is from the pins. The error the servo corrects is formed from
 * it exactly as the Linux client forms it:
 *
 *     error_ns = (next_write_ts_ns + playout_latency_ns)
 *                - (now_ns + device_delay_ns + offset_ns)
 *
 * positive meaning playout is AHEAD, the sign crates/sync's servo uses. With
 * the endpoint's sound chain engaged (goal 12, chorus/endpoint_dsp.h) the
 * device delay also carries the chain's fixed latency (the limiter's 2 ms
 * look-ahead): a frame written now is that much further from the pins, so the
 * loop writes content that much earlier and it is heard at the sync target,
 * the accounting the Linux client's sink makes too. The output part's own
 * fixed delay after the I2S pins (output_delay_frames: the subwoofer's line
 * DAC filter, chorus/line_dac.h) is counted the same way. A fine
 * correction inserts or drops whole frames at the rate the servo names; a hard
 * resync steps the playout pointer under a mute. Both change WHAT is written,
 * never when, for the reason the Linux module gives.
 *
 * Pure and host-graded: no ESP-IDF header, no task, no allocation. The caller
 * hands in every buffer and a clock, and on the board firmware/main/ binds the
 * interrupt hook to the I2S driver's `on_sent` callback and the writer to
 * `i2s_channel_write`. firmware/tests/test_playout.c drives it with a fake DMA
 * on a fake monotonic clock. Nothing here has been heard on hardware: a timing
 * claim about it needs a hardware report in docs/measurements/. */

#ifndef CHORUS_PLAYOUT_H
#define CHORUS_PLAYOUT_H

#include <stddef.h>
#include <stdint.h>

#include "chorus/endpoint_dsp.h"
#include "chorus/protocol_v2.h"
#include "chorus/sync.h"
#include "chorus/sync_conf.h"
#include "chorus/volume.h"

/* The jitter buffer the board allocates, and the `buffer` this endpoint's
 * capabilities advertise (session.c): the playout latency (180 ms in
 * config/sync.conf) less what the DMA holds (6 x 240 frames, 30 ms, in
 * firmware/config/endpoint.conf), plus a 20 ms chunk in flight and headroom.
 * ASSUMED until a bench run measures the level it actually holds. */
#define CHORUS_PLAYOUT_BUFFER_MS 200u

/* The jitter buffer in bytes, for stereo at a rate and a slot width, and what a
 * speaker's image reserves for it in internal RAM when it is linked
 * (firmware/main/esp_playout.c): the 48 kHz and 24 bits every board profile
 * declares. A configuration that needs more is refused before anything is built
 * from it (chorus_endpoint_config_validate). */
#define CHORUS_PLAYOUT_RING_BYTES(rate_hz, slot_bits)                                              \
    ((size_t)(rate_hz) * CHORUS_PLAYOUT_BUFFER_MS / 1000u * 2u * ((slot_bits) / 8u))
#define CHORUS_PLAYOUT_IMAGE_RING_BYTES CHORUS_PLAYOUT_RING_BYTES(48000u, 24u)
/* One descriptor per 5 ms of buffer (chorus_playout_config_from). */
#define CHORUS_PLAYOUT_IMAGE_CHUNKS (CHORUS_PLAYOUT_BUFFER_MS / 5u + 1u)

/* Mono is carried to both slots; more than two channels is chorus#TV-9's. */
#define CHORUS_PLAYOUT_MAX_CHANNELS 2u

/* Blocks written but not yet known to be consumed, for the "played" count.
 * The DMA holds at most dma_desc_num blocks (6 in endpoint.conf) plus the one
 * the writer is blocked on. */
#define CHORUS_PLAYOUT_MAX_BLOCKS 32u

/* The monotonic clock, injectable: chorus_monotonic_now_ns on the board, a
 * fake in the test. It is read in the interrupt, so on the board it has to be
 * ISR-safe (esp_timer_get_time is; docs/decisions/ records the source). */
typedef uint64_t (*chorus_playout_clock_fn)(void);

/* Serialises the session task (offer, offset) against the writer task (fill,
 * observe). NULL on a single-threaded host. Never taken in the interrupt. */
typedef void (*chorus_playout_lock_fn)(void *ctx);

typedef struct {
    uint32_t rate_hz;
    /* Slots per frame on the I2S line: 2 (stereo). */
    uint8_t channels;
    /* Bytes per slot in the buffer the I2S driver takes: 2, 3 or 4. At a
     * 24-bit slot width the ESP32-S3 driver takes packed 3-byte samples. */
    uint8_t out_sample_bytes;
    /* The jitter buffer, in frames, and the chunk descriptors beside it. */
    uint32_t capacity_frames;
    uint32_t max_chunks;
    /* Frames per DMA buffer: how far the interpolation inside one buffer may
     * run before the next interrupt is due. */
    uint32_t dma_frame_num;
    uint64_t playout_latency_ns;
    uint64_t staleness_limit_ns;
    uint64_t mute_ns;
    uint32_t interval_ms;
    chorus_servo_config_t servo;
    /* The GPIO marker's period on the server timeline, in ns; 0 turns the
     * marker off. See chorus_playout_marker_due. */
    uint64_t marker_period_ns;
    /* The endpoint's own volume ceiling, in thousandths (`max_volume` in
     * endpoint.conf; chorus/volume.h). chorus_playout_config_from sets the
     * default, CHORUS_VOLUME_DEFAULT_CEILING; above 1000 is not playable. */
    uint32_t max_volume_thousandths;
    /* Frames the output part holds a sample after the I2S pins have it
     * (`board_output_delay_frames` in endpoint.conf), counted in the device
     * delay; 0 by default. The GPIO marker is a cross-check of the I2S line
     * and does not count it. */
    uint32_t output_delay_frames;
} chorus_playout_config_t;

/* The playout configuration config/sync.conf and the I2S clock imply. */
chorus_playout_config_t chorus_playout_config_from(const chorus_sync_conf_t *sync, uint32_t rate_hz,
                                                   uint8_t slot_bit_width, uint32_t dma_frame_num,
                                                   uint32_t buffer_ms);

/* Bytes of jitter buffer and chunk descriptors a configuration needs. */
size_t chorus_playout_ring_bytes(const chorus_playout_config_t *config);
size_t chorus_playout_chunk_bytes(const chorus_playout_config_t *config);

typedef struct {
    uint64_t timestamp_ns;
    uint32_t frames;
    uint32_t sequence;
} chorus_playout_chunk_t;

typedef struct {
    uint64_t written_end; /* written_frames when the block was handed over */
    uint32_t audio_frames;
} chorus_playout_block_t;

typedef enum {
    CHORUS_PLAYOUT_QUEUED = 0,
    CHORUS_PLAYOUT_DUPLICATE,
    CHORUS_PLAYOUT_LATE,
    CHORUS_PLAYOUT_OVERFLOW,
    CHORUS_PLAYOUT_REFUSED
} chorus_playout_offer_t;

typedef enum {
    CHORUS_PLAYOUT_NO_DATA = 0,
    CHORUS_PLAYOUT_NO_OFFSET,
    CHORUS_PLAYOUT_STALE,
    CHORUS_PLAYOUT_FINE,
    CHORUS_PLAYOUT_HARD_RESYNC
} chorus_playout_observation_t;

const char *chorus_playout_observation_name(chorus_playout_observation_t observation);

/* What one observation formed, for telemetry and for the test. */
typedef struct {
    chorus_playout_observation_t kind;
    uint64_t now_ns;
    /* The DMA side's snapshot this observation used. */
    uint64_t dma_consumed_frames;
    uint64_t dma_stamp_ns;
    uint64_t written_frames;
    /* Frames between the next frame written and the pins, and the same in ns:
     * the device-delay term of the error. */
    double device_delay_frames;
    double device_delay_ns;
    uint64_t next_write_ts_ns;
    double offset_ns;
    double error_ns;
    double correction_ppm;
    double step_ns;
} chorus_playout_report_t;

typedef struct {
    uint64_t dma_consumed_frames;
    uint64_t dma_interrupts;
    uint64_t frames_played;
    uint64_t written_frames;
    uint64_t underrun_frames;
    uint64_t starved_frames;
    uint64_t late_chunks;
    uint64_t duplicate_chunks;
    uint64_t overflow_chunks;
    uint64_t refused_chunks;
    /* Chunks dropped from the front while the loop was acquiring and the
     * buffer was full: the oldest are the stalest. */
    uint64_t discarded_before_start;
    uint64_t inserted_frames;
    uint64_t dropped_frames;
    uint64_t muted_frames;
    uint32_t hard_resyncs;
    uint32_t fine_corrections;
    /* Underruns as events (goal 15, what telemetry's `underruns` carries):
     * each run of underrun silence counts once, however many frames it
     * lasts; `underrun_frames` above is its length. */
    uint32_t underruns;
    uint32_t queued_frames;
    double correction_ppm;
    int error_known;
    double last_error_ns;
    /* The GPIO marker: boundaries armed, edges the interrupt scheduled, and
     * armed boundaries dropped (the DMA passed the frame before its buffer
     * started, or starvation moved the frame), and the server-timeline
     * instant of the last boundary armed. */
    uint64_t marker_armed;
    uint64_t marker_edges;
    uint64_t marker_missed;
    uint64_t marker_last_boundary_ns;
    /* The room's volume (goal 11): room_volume messages taken, and the gain
     * the next frame plays at, in thousandths. */
    uint32_t room_volume_messages;
    uint32_t applied_volume_thousandths;
    /* The endpoint's sound chain (goal 12, chorus/endpoint_dsp.h): whether it
     * is in the path, the latency it adds to the device delay, `sound`s it
     * took and settings or streams it refused. All zero with no chain. */
    uint32_t dsp_engaged;
    uint32_t dsp_latency_frames;
    uint32_t sounds_applied;
    uint32_t dsp_refusals;
} chorus_playout_stats_t;

typedef struct {
    chorus_playout_config_t config;
    chorus_playout_clock_fn now_ns;
    chorus_playout_lock_fn lock;
    chorus_playout_lock_fn unlock;
    void *lock_ctx;

    /* The jitter buffer: frames already converted to the I2S layout. */
    uint8_t *ring;
    uint32_t ring_read;
    uint32_t ring_count;
    chorus_playout_chunk_t *chunks;
    uint32_t chunk_read;
    uint32_t chunk_count;
    uint32_t front_taken;
    int have_highwater;
    uint32_t highwater;
    int have_playout_ts;
    uint64_t playout_ts_ns;

    /* The DMA side. Written ONLY by chorus_playout_on_dma_sent, in the
     * interrupt; read by the writer task through the sequence counter, which
     * is odd while the interrupt is writing. 32-bit counters, because a
     * 32-bit store is a single instruction on the ESP32-S3 and a 64-bit one is
     * not; the task extends them to 64 bits by their differences. */
    volatile uint32_t dma_seq;
    volatile uint32_t dma_consumed32;
    volatile uint32_t dma_interrupts32;
    volatile uint32_t dma_stamp_lo;
    volatile uint32_t dma_stamp_hi;
    /* Frames the DMA sent that the writer had not handed over (the driver's
     * auto-cleared zeros), counted by the interrupt against written32. */
    volatile uint32_t dma_starved32;
    /* written_frames, published by the writer for the interrupt. */
    volatile uint32_t written32;

    /* The task side's 64-bit view of the DMA counters. */
    uint32_t seen_consumed32;
    uint64_t dma_consumed;
    uint32_t seen_interrupts32;
    uint64_t dma_interrupts;
    uint32_t seen_starved32;

    uint64_t written_frames;
    chorus_playout_block_t blocks[CHORUS_PLAYOUT_MAX_BLOCKS];
    uint32_t block_read;
    uint32_t block_count;
    uint64_t frames_played;

    /* The offset, from the session's filter. */
    int has_offset;
    double offset_ns;
    uint64_t offset_at_ns;

    /* The servo and the corrector (crates/client-linux's PlayoutCorrector). */
    chorus_servo_t servo;
    double correction_ppm;
    double pending_frames;
    uint64_t mute_frames;
    uint64_t last_advance_ns;
    int advancing;
    /* Whether the loop has placed this stream on the timeline yet. Until the
     * first observation that forms an error, the writer holds the buffer and
     * writes silence: audio played before the offset is known would be played
     * at an instant nobody chose. */
    int acquired;
    /* Inside a run of underrun silence: the next audio frame written ends
     * it, so one run is one `stats.underruns`. */
    int underrunning;

    /* The GPIO marker's one slot, written by the writer task only while
     * marker_pending is 0 and read and cleared by the interrupt: the frame
     * (in the 32-bit written count) whose server timestamp is the first at or
     * after the boundary, how far that frame's timestamp is past the
     * boundary, and the level the edge sets. */
    volatile uint32_t marker_pending;
    volatile uint32_t marker_frame32;
    volatile uint32_t marker_lead_ns;
    volatile uint32_t marker_level;
    volatile uint32_t marker_edges32;
    volatile uint32_t marker_missed32;
    /* ns per frame in 16.16 fixed point, so the interrupt needs no division. */
    uint32_t frame_ns_q16;

    /* The room's gain, limit and this endpoint's ceiling, applied to every
     * audio frame the writer hands over (chorus/volume.h). */
    chorus_volume_t volume;

    /* The endpoint's sound chain (chorus/endpoint_dsp.h), or NULL: then, and
     * while it is not engaged, the frames are written exactly as before goal
     * 12. Caller-owned (one static per image); touched only under the lock. */
    chorus_endpoint_dsp_t *dsp;

    chorus_playout_stats_t stats;
    chorus_playout_report_t last;
} chorus_playout_t;

/* Initialise over caller-owned storage of chorus_playout_ring_bytes and
 * chorus_playout_chunk_bytes. Returns 0, or -1 when the configuration cannot
 * be played (zero rate, an unsupported slot size, no storage). */
int chorus_playout_init(chorus_playout_t *p, const chorus_playout_config_t *config, uint8_t *ring,
                        chorus_playout_chunk_t *chunks, chorus_playout_clock_fn now_ns);

void chorus_playout_set_lock(chorus_playout_t *p, chorus_playout_lock_fn lock,
                             chorus_playout_lock_fn unlock, void *ctx);

/* THE INTERRUPT HOOK. Called from the I2S TX `on_sent` callback with the size
 * of the DMA buffer that just finished sending: adds its frames to the
 * consumed count and stamps them on the monotonic clock, here, in the
 * interrupt. No lock, no float, no call but the clock. */
void chorus_playout_on_dma_sent(chorus_playout_t *p, size_t bytes);

/* Forget every DMA count: called with the I2S channel stopped, before it is
 * preloaded and enabled, so that written and consumed count the same frames
 * from the same instant. */
void chorus_playout_dma_reset(chorus_playout_t *p);

/* `frames` of silence were preloaded into the DMA buffers while the channel
 * was stopped (i2s_channel_preload_data): they count as written, so that
 * written and consumed count the same frames from the first interrupt. */
void chorus_playout_note_preloaded(chorus_playout_t *p, uint32_t frames);

/* A chunk of PCM on the server timeline, from the session task. `sample_format`
 * is the wire byte (chorus/protocol.h). */
chorus_playout_offer_t chorus_playout_offer(chorus_playout_t *p, uint64_t timestamp_ns,
                                            uint32_t sequence, uint8_t sample_format,
                                            uint16_t channels, uint32_t rate_hz, const uint8_t *pcm,
                                            uint32_t frames);

/* The session's filtered offset (server minus endpoint), taken at `at_ns` on
 * the endpoint's monotonic clock. */
void chorus_playout_set_offset(chorus_playout_t *p, double offset_ns, uint64_t at_ns);

/* A new stream (or a lost session): the buffer, the highwater, the playout
 * point, the servo and the offset are forgotten. The DMA counts are kept. */
void chorus_playout_reset_stream(chorus_playout_t *p);

/* The writer: fill `out` with exactly `frames` frames in the I2S layout and
 * count them as written. Returns how many of them are audio (the rest is
 * silence: an insertion, an underrun, or nothing to play yet). */
uint32_t chorus_playout_fill(chorus_playout_t *p, uint8_t *out, uint32_t frames);

/* A room_volume from the session task (docs/protocol.md, "0x38 room
 * volume"), already validated by the decoder. It takes effect at the next
 * frame the writer hands over: the limit at once, the gain ramped over
 * `ramp_ms` counted in frames at the stream's rate. Kept across
 * chorus_playout_reset_stream: a new stream is not a reason to play louder. */
void chorus_playout_set_room_volume(chorus_playout_t *p, uint16_t gain, uint16_t limit,
                                    uint16_t ramp_ms);

/* The endpoint's sound chain (goal 12): hand the playout path its chain
 * (NULL removes it). Called before the session starts. */
void chorus_playout_set_dsp(chorus_playout_t *p, chorus_endpoint_dsp_t *dsp);

/* The stream's channel count and positions, from stream_format, for the
 * chain. A new stream is a new chain. No-op without a chain. */
void chorus_playout_set_stream_layout(chorus_playout_t *p, uint32_t channels, const uint8_t *map);

/* A `sound` from the session task (docs/protocol.md, "0x39 sound"), already
 * validated by the decoder. It takes effect at the next frame the writer
 * hands over. No-op without a chain. */
void chorus_playout_set_sound(chorus_playout_t *p, const chorus_v2_sound_t *sound);

/* The subwoofer class's level (tenths of a dB, -120..0) and phase (0..180
 * degrees) knobs (goal 9, ADR 0063), combined with the catalog's sub level and
 * polarity. No-op without a chain. */
void chorus_playout_set_sub_knobs(chorus_playout_t *p, int32_t level_tenths_db, int32_t phase_deg);

/* One tick of the loop, from the writer task every interval_ms: snapshot the
 * DMA side, form the error, feed the servo and set the corrector. */
chorus_playout_observation_t chorus_playout_observe(chorus_playout_t *p,
                                                    chorus_playout_report_t *report);

void chorus_playout_stats(chorus_playout_t *p, chorus_playout_stats_t *out);

/* Frames handed to the I2S driver and not yet at the pins, as the loop forms
 * its device delay (written minus consumed, less what of the buffer in flight
 * has played since the interrupt's stamp), and the same in ns. This is the
 * FIFO after the writer; what the amplifier adds after the pins is a
 * datasheet figure plus a bench measurement, never this. */
void chorus_playout_fifo(chorus_playout_t *p, double *frames, double *ns);

/* THE MARKER, in the interrupt (BRIEF.md section 10's digital cross-check).
 * Called right after chorus_playout_on_dma_sent. The writer arms one frame at
 * a time: the first frame whose server timestamp is at or after a multiple of
 * marker_period_ns. When the buffer now starting at the pins holds that
 * frame, this returns 1 with the delay, from this instant, to the boundary
 * itself (the frame's offset in the buffer less how far its timestamp is past
 * the boundary, never below 0) and the level the edge sets (the boundary's
 * index modulo 2, so both endpoints of a pair agree on it). Returns 0
 * otherwise. No lock, no float, no division. */
int chorus_playout_marker_due(chorus_playout_t *p, uint32_t *delay_ns, uint32_t *level);

/* Whether the loop has acquired the timeline: the writer ticks the loop at
 * every buffer until it has, then every interval_ms. */
int chorus_playout_acquired(chorus_playout_t *p);

#endif /* CHORUS_PLAYOUT_H */
