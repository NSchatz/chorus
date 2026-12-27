/* The playout path, graded on a host (audit A-9, chorus goal 8).
 *
 * A fake DMA drives firmware/src/playout.c the way the ESP32-S3's I2S
 * controller will: the writer hands over one DMA buffer of frames at a time,
 * and each buffer the fake controller finishes calls the interrupt hook at the
 * instant it finishes, on a fake MONOTONIC clock. The fake DAC runs at a
 * skewed rate, the server's chunks arrive with jitter, and the session's
 * offset arrives with noise. The PCM carries a frame counter, so the test can
 * read which content frame reaches the pins at every buffer boundary and grade
 * the true playout error, independently of what the unit believes.
 *
 * Deterministic: a fixed-seed generator and no sleeps. The numbers are a
 * model, labelled as such, and never timing evidence (BRIEF section 3.1 rule 3). */

#include <dirent.h>
#include <inttypes.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "chorus/conf.h"
#include "chorus/playout.h"
#include "chorus/protocol.h"
#include "chorus/sync_conf.h"
#include "harness.h"

#define RATE 48000u
#define DMA_FRAMES 240u
#define DMA_DESC 6u
#define CHUNK_FRAMES 960u
#define OUT_BYTES 3u
#define FRAME_OUT (2u * OUT_BYTES)

static uint64_t fake_now;
static uint64_t fake_clock(void)
{
    return fake_now;
}

static uint32_t lcg_state = 12345u;
static uint32_t lcg(void)
{
    lcg_state = lcg_state * 1664525u + 1013904223u;
    return lcg_state >> 8;
}

static chorus_sync_conf_t sync_conf;
static uint8_t ring_storage[RATE * 300u / 1000u * FRAME_OUT];
static chorus_playout_chunk_t chunk_storage[128];

static chorus_playout_config_t make_config(void)
{
    chorus_playout_config_t c =
        chorus_playout_config_from(&sync_conf, RATE, 24, DMA_FRAMES, CHORUS_PLAYOUT_BUFFER_MS);
    return c;
}

/* One stereo s24le chunk whose left sample carries content index + 1 (zero is
 * silence) and whose right sample carries its negation. */
static void make_chunk(uint8_t *pcm, uint64_t first_content)
{
    for (uint32_t f = 0; f < CHUNK_FRAMES; f++) {
        uint32_t v = (uint32_t)((first_content + f) % 8388000u) + 1u;
        uint32_t r = (uint32_t)(-(int32_t)v) & 0xffffffu;
        pcm[f * 6 + 0] = (uint8_t)v;
        pcm[f * 6 + 1] = (uint8_t)(v >> 8);
        pcm[f * 6 + 2] = (uint8_t)(v >> 16);
        pcm[f * 6 + 3] = (uint8_t)r;
        pcm[f * 6 + 4] = (uint8_t)(r >> 8);
        pcm[f * 6 + 5] = (uint8_t)(r >> 16);
    }
}

static uint32_t out_left(const uint8_t *frame)
{
    return (uint32_t)frame[0] | (uint32_t)frame[1] << 8 | (uint32_t)frame[2] << 16;
}

/* --- the modelled run --------------------------------------------------------- */

typedef struct {
    double skew_ppm;       /* the fake DAC's rate error */
    double offset_ns;      /* server minus endpoint, true */
    double offset_bias_ns; /* added to what the session reports, from bias_from_s */
    double bias_from_s;
    double gap_from_s; /* chunks lost for gap_s from here */
    double gap_s;
    double seconds;
    int skip_fill_at_event; /* the writer stalls here long enough for the DMA to run dry */
} scenario_t;

typedef struct {
    chorus_playout_stats_t stats;
    double true_err_max_us; /* over the graded tail */
    double own_err_max_us;
    double corr_mean_ppm;
    uint64_t audio_written;
    uint64_t audio_in_consumed_blocks;
    uint32_t hard_after_acquisition;
    int stamp_matches; /* every hook call stamped the clock of its instant */
    int delay_matches; /* observe's delay = written - consumed - in flight */
    int error_matches; /* observe's error formed from that delay */
    uint32_t observations;
} outcome_t;

static int run(const scenario_t *s, outcome_t *o)
{
    memset(o, 0, sizeof(*o));
    o->stamp_matches = 1;
    o->delay_matches = 1;
    o->error_matches = 1;
    chorus_playout_config_t config = make_config();
    static chorus_playout_t p;
    fake_now = 1000000000ull;
    if (chorus_playout_init(&p, &config, ring_storage, chunk_storage, fake_clock) != 0) {
        return -1;
    }
    const uint64_t start = fake_now;
    const double tail_from = s->seconds - 20.0;

    /* Preload: the binding stops the channel, resets the counts, preloads
     * DMA_DESC buffers and enables it. Those buffers are silence here. */
    chorus_playout_dma_reset(&p);
    static uint8_t block[DMA_FRAMES * FRAME_OUT];
    /* First content value of each written block not yet finished, in order. */
    static uint32_t fifo_first[64];
    static uint32_t fifo_audio[64];
    uint32_t fifo_read = 0, fifo_count = 0;
    for (uint32_t i = 0; i < DMA_DESC; i++) {
        uint32_t audio = chorus_playout_fill(&p, block, DMA_FRAMES);
        fifo_first[(fifo_read + fifo_count) % 64] = out_left(block);
        fifo_audio[(fifo_read + fifo_count) % 64] = audio;
        fifo_count++;
        o->audio_written += audio;
    }

    const double buffer_ns = (double)DMA_FRAMES * 1e9 / ((double)RATE * (1.0 + s->skew_ppm * 1e-6));
    double next_dma = (double)start + buffer_ns;
    double next_chunk_gen = (double)start;
    uint64_t chunk_content = 0;
    uint32_t sequence = 0;
    double pending_arrival = -1.0;
    uint64_t pending_ts = 0, pending_content = 0;
    uint32_t pending_seq = 0;
    double next_observe = (double)start + (double)config.interval_ms * 1e6;
    const double end = (double)start + s->seconds * 1e9;
    uint32_t events = 0;
    uint32_t hard_before_tail = 0;
    double corr_sum = 0.0;
    uint32_t corr_n = 0;
    static uint8_t pcm[CHUNK_FRAMES * 6];

    for (;;) {
        double next_arrival = (pending_arrival >= 0.0) ? pending_arrival : 1e300;
        double t = next_dma;
        int kind = 0;
        if (next_chunk_gen < t && pending_arrival < 0.0) {
            t = next_chunk_gen;
            kind = 1;
        }
        if (next_arrival < t) {
            t = next_arrival;
            kind = 2;
        }
        if (next_observe < t) {
            t = next_observe;
            kind = 3;
        }
        if (t >= end) {
            break;
        }
        fake_now = (uint64_t)t;
        double since_s = (t - (double)start) / 1e9;

        if (kind == 0) {
            /* The controller finished one buffer: the interrupt. */
            chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
            if (p.dma_stamp_lo != (uint32_t)fake_now ||
                p.dma_stamp_hi != (uint32_t)(fake_now >> 32)) {
                o->stamp_matches = 0;
            }
            events++;
            fifo_read = (fifo_read + 1u) % 64u;
            fifo_count--;
            /* The block now starting at the pins, and its true error. */
            if (fifo_count > 0 && fifo_first[fifo_read] != 0 && since_s >= tail_from) {
                double content = (double)(fifo_first[fifo_read] - 1u);
                double content_ts = (double)start + s->offset_ns + content * 1e9 / RATE;
                double err = content_ts + (double)config.playout_latency_ns - (t + s->offset_ns);
                double us = fabs(err) / 1000.0;
                if (us > o->true_err_max_us) {
                    o->true_err_max_us = us;
                }
            }
            uint32_t stall = (uint32_t)s->skip_fill_at_event;
            if (stall != 0 && events >= stall && events < stall + 5u) {
                /* The writer is stalled: the DMA drains its queue. */
            } else if (stall != 0 && events == stall + 5u) {
                /* Queue empty: the DMA sends one auto-cleared buffer of zeros
                 * the writer never handed over. */
                fifo_first[(fifo_read + fifo_count) % 64] = 0;
                fifo_audio[(fifo_read + fifo_count) % 64] = 0;
                fifo_count++;
            } else {
                /* The writer keeps DMA_DESC buffers queued; after a stall it
                 * refills every free slot at once, as i2s_channel_write does. */
                while (fifo_count < DMA_DESC) {
                    uint32_t audio = chorus_playout_fill(&p, block, DMA_FRAMES);
                    fifo_first[(fifo_read + fifo_count) % 64] = out_left(block);
                    fifo_audio[(fifo_read + fifo_count) % 64] = audio;
                    fifo_count++;
                    o->audio_written += audio;
                }
                /* Until the loop has placed the stream, the writer ticks it at
                 * every buffer rather than every interval. */
                if (!chorus_playout_acquired(&p)) {
                    (void)chorus_playout_observe(&p, NULL);
                }
            }
            next_dma += buffer_ns;
        } else if (kind == 1) {
            /* The server cuts a chunk at its own now, stamped on its timeline. */
            make_chunk(pcm, chunk_content);
            pending_ts =
                (uint64_t)((double)start + s->offset_ns + (double)chunk_content * 1e9 / RATE);
            pending_content = chunk_content;
            pending_seq = sequence++;
            pending_arrival = t + 2e6 + (double)(lcg() % 1000000u);
            chunk_content += CHUNK_FRAMES;
            next_chunk_gen += (double)CHUNK_FRAMES * 1e9 / RATE;
            if (s->gap_s > 0.0 && since_s >= s->gap_from_s && since_s < s->gap_from_s + s->gap_s) {
                pending_arrival = -1.0; /* lost */
            }
        } else if (kind == 2) {
            make_chunk(pcm, pending_content);
            (void)chorus_playout_offer(&p, pending_ts, pending_seq, CHORUS_FMT_PCM_S24LE, 2, RATE,
                                       pcm, CHUNK_FRAMES);
            pending_arrival = -1.0;
        } else {
            /* The session's filtered offset, with noise, then one servo tick. */
            double noise = (double)((int32_t)(lcg() % 40001u) - 20000);
            double bias =
                (since_s >= s->bias_from_s && s->bias_from_s > 0.0) ? s->offset_bias_ns : 0.0;
            chorus_playout_set_offset(&p, s->offset_ns + noise + bias, fake_now);
            uint32_t hard_before = p.stats.hard_resyncs;
            chorus_playout_report_t r;
            chorus_playout_observation_t kind_seen = chorus_playout_observe(&p, &r);
            o->observations++;
            if (kind_seen == CHORUS_PLAYOUT_FINE || kind_seen == CHORUS_PLAYOUT_HARD_RESYNC) {
                /* Re-derive the delay and the error from the report's own
                 * DMA snapshot, the way the Linux client's formula reads. */
                double queued = (double)(r.written_frames - r.dma_consumed_frames);
                double partial = (double)(r.now_ns - r.dma_stamp_ns) * RATE / 1e9;
                if (partial > DMA_FRAMES) {
                    partial = DMA_FRAMES;
                }
                if (partial > queued) {
                    partial = queued;
                }
                if (fabs(r.device_delay_frames - (queued - partial)) > 1e-6) {
                    o->delay_matches = 0;
                }
                double expected = (double)r.next_write_ts_ns + (double)config.playout_latency_ns -
                                  ((double)r.now_ns + r.device_delay_ns + r.offset_ns);
                /* The error adds what the corrector still owes; fine ticks
                 * owe less than a frame (20.8 us), hard resyncs are graded
                 * by their own count. */
                if (kind_seen == CHORUS_PLAYOUT_FINE && fabs(r.error_ns - expected) > 21000.0) {
                    o->error_matches = 0;
                }
                if (since_s >= tail_from) {
                    double us = fabs(r.error_ns) / 1000.0;
                    if (us > o->own_err_max_us) {
                        o->own_err_max_us = us;
                    }
                    corr_sum += r.correction_ppm;
                    corr_n++;
                }
            }
            if (p.stats.hard_resyncs > hard_before && since_s > 2.0 && since_s < tail_from) {
                hard_before_tail++;
            }
            next_observe += (double)config.interval_ms * 1e6;
        }
    }
    chorus_playout_stats(&p, &o->stats);
    /* The blocks the DMA has passed, by the test's own bookkeeping: every
     * block written minus those still queued. */
    uint64_t still = 0;
    for (uint32_t i = 0; i < fifo_count; i++) {
        still += fifo_audio[(fifo_read + i) % 64u];
    }
    o->audio_in_consumed_blocks = o->audio_written - still;
    o->corr_mean_ppm = (corr_n > 0) ? corr_sum / corr_n : 0.0;
    o->hard_after_acquisition = hard_before_tail;
    return 0;
}

/* --- the Rust client's constants, for A-12 ---------------------------------- */

static int rust_const(const char *text, const char *name, double *out)
{
    char needle[96];
    snprintf(needle, sizeof(needle), "pub const %s:", name);
    const char *at = strstr(text, needle);
    if (at == NULL) {
        return -1;
    }
    at = strchr(at, '=');
    if (at == NULL) {
        return -1;
    }
    char digits[64];
    size_t n = 0;
    for (at++; *at != ';' && *at != '\0' && n + 1 < sizeof(digits); at++) {
        if (*at != '_' && *at != ' ') {
            digits[n++] = *at;
        }
    }
    digits[n] = '\0';
    *out = strtod(digits, NULL);
    return 0;
}

static char *slurp(const char *path)
{
    FILE *f = fopen(path, "rb");
    if (f == NULL) {
        return NULL;
    }
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *text = malloc((size_t)size + 1);
    if (text != NULL && fread(text, 1, (size_t)size, f) != (size_t)size) {
        free(text);
        text = NULL;
    }
    if (text != NULL) {
        text[size] = '\0';
    }
    fclose(f);
    return text;
}

static void test_sync_conf(void)
{
    chorus_section(
        "A-12: the endpoint reads config/sync.conf, and it agrees with the Linux client");
    char path[512];
    chorus_repo_path(path, sizeof(path), "crates/client-linux/src/sync.rs");
    char *rust = slurp(path);
    chorus_check(rust != NULL, "the Linux client's sync.rs is readable");
    if (rust == NULL) {
        return;
    }
    struct {
        const char *rust_name;
        double value;
    } rows[] = {
        {"FILTER_WINDOW", sync_conf.filter_window},
        {"SMOOTHING_ALPHA", sync_conf.smoothing_alpha},
        {"HARD_RESYNC_THRESHOLD_US", sync_conf.hard_resync_threshold_us},
        {"MAX_CORRECTION_PPM", sync_conf.max_correction_ppm},
        {"STALENESS_LIMIT_MS", sync_conf.staleness_limit_ms},
        {"MAX_RTT_US", sync_conf.max_rtt_us},
        {"SYNC_INTERVAL_MS", sync_conf.sync_interval_ms},
        {"PLAYOUT_LATENCY_US", sync_conf.playout_latency_us},
        {"MUTE_US", sync_conf.mute_us},
    };
    for (size_t i = 0; i < sizeof(rows) / sizeof(rows[0]); i++) {
        double rust_value = 0.0;
        int found = rust_const(rust, rows[i].rust_name, &rust_value);
        chorus_check(found == 0 && rust_value == rows[i].value,
                     "sync.conf %s = %g on the endpoint, %g in crates/client-linux",
                     rows[i].rust_name, rows[i].value, rust_value);
    }
    free(rust);

    chorus_sync_conf_t broken;
    char detail[256];
    int refused =
        chorus_sync_conf_parse(&broken, "a sync.conf without mute_us",
                               "filter_window = 64\nsmoothing_alpha = 0.0625\n"
                               "hard_resync_threshold_us = 2000\nmax_correction_ppm = 300\n"
                               "staleness_limit_ms = 10000\nmax_rtt_us = 100000\n"
                               "sync_interval_ms = 500\nplayout_latency_us = 180000\n",
                               detail, sizeof(detail));
    chorus_check(refused != 0 && strstr(detail, "mute_us") != NULL,
                 "a sync.conf missing a key is refused by name (%s)", detail);

    chorus_playout_config_t c = make_config();
    chorus_check(
        c.servo.hard_resync_threshold_ns == sync_conf.hard_resync_threshold_us * 1000.0 &&
            c.servo.max_correction_ppm == sync_conf.max_correction_ppm &&
            c.playout_latency_ns == (uint64_t)sync_conf.playout_latency_us * 1000u &&
            c.interval_ms == sync_conf.sync_interval_ms,
        "the playout servo takes its threshold, clamp, latency and interval from sync.conf");
}

/* --- the interrupt hook and the error, step by step -------------------------- */

static void test_hook_and_error(void)
{
    chorus_section("the interrupt hook: DMA-consumed frames stamped on the monotonic clock");
    chorus_playout_config_t config = make_config();
    static chorus_playout_t p;
    fake_now = 5000000000ull;
    chorus_check(chorus_playout_init(&p, &config, ring_storage, chunk_storage, fake_clock) == 0,
                 "a playout initialises over caller storage (%zu bytes of buffer for %u frames)",
                 chorus_playout_ring_bytes(&config), config.capacity_frames);
    chorus_playout_dma_reset(&p);
    static uint8_t block[DMA_FRAMES * FRAME_OUT];
    /* The binding preloads the stopped channel with silence, as the board does. */
    chorus_playout_note_preloaded(&p, DMA_DESC * DMA_FRAMES);
    static uint8_t pcm[CHUNK_FRAMES * 6];
    make_chunk(pcm, 0);
    uint64_t ts = 7000000000ull;
    chorus_check(chorus_playout_offer(&p, ts, 1, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm,
                                      CHUNK_FRAMES) == CHORUS_PLAYOUT_QUEUED,
                 "a chunk on the server timeline is queued");

    fake_now = 5005000000ull;
    chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
    chorus_playout_report_t r;
    chorus_playout_set_offset(&p, 2000000000.0, fake_now);
    fake_now += 2000000ull; /* 2 ms into the next buffer */
    chorus_playout_observation_t kind = chorus_playout_observe(&p, &r);
    chorus_check(r.dma_consumed_frames == DMA_FRAMES && r.dma_stamp_ns == 5005000000ull,
                 "the hook added %" PRIu64 " consumed frames stamped at %" PRIu64
                 " ns, the monotonic instant of the interrupt",
                 r.dma_consumed_frames, r.dma_stamp_ns);
    double expected_delay = (double)(DMA_DESC * DMA_FRAMES - DMA_FRAMES) - 0.002 * RATE;
    chorus_check(fabs(r.device_delay_frames - expected_delay) < 1e-6,
                 "device delay = written %" PRIu64 " - consumed %" PRIu64
                 " - %.1f frames played since the stamp = %.1f frames (%.1f us)",
                 r.written_frames, r.dma_consumed_frames, 0.002 * RATE, r.device_delay_frames,
                 r.device_delay_ns / 1000.0);
    double expected_error = (double)ts + (double)config.playout_latency_ns -
                            ((double)fake_now + expected_delay * 1e9 / RATE + 2000000000.0);
    chorus_check(kind == CHORUS_PLAYOUT_HARD_RESYNC && fabs(r.error_ns - expected_error) < 1.0,
                 "the servo got error = next_write_ts + latency - (now + device delay + offset) "
                 "= %.1f us (%s, step %.1f us)",
                 r.error_ns / 1000.0, chorus_playout_observation_name(kind), r.step_ns / 1000.0);
    chorus_check(p.servo.updates == 1, "the error reached chorus_servo_update (%" PRIu32 " update)",
                 p.servo.updates);

    chorus_section("frames_played counts DMA-consumed audio only (A-9)");
    chorus_playout_stats_t st;
    chorus_playout_stats(&p, &st);
    chorus_check(st.frames_played == 0 && st.dma_consumed_frames == DMA_FRAMES,
                 "before any audio block is consumed: frames_played = %" PRIu64 " with %" PRIu64
                 " (silent) frames consumed",
                 st.frames_played, st.dma_consumed_frames);
    /* A fresh stream, so the block below is audio rather than the step's
     * silence. */
    chorus_playout_reset_stream(&p);
    p.acquired = 1; /* placed on the timeline, as by a zero-error tick */
    (void)chorus_playout_offer(&p, ts, 1, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm, CHUNK_FRAMES);
    uint32_t audio = chorus_playout_fill(&p, block, DMA_FRAMES);
    chorus_playout_stats(&p, &st);
    chorus_check(st.frames_played == 0,
                 "a written block of %u frames (%u of them audio) is not played until the DMA "
                 "consumes it: frames_played = %" PRIu64,
                 DMA_FRAMES, audio, st.frames_played);
    for (uint32_t i = 0; i < DMA_DESC; i++) {
        chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
    }
    chorus_playout_stats(&p, &st);
    chorus_check(audio == DMA_FRAMES && st.frames_played == audio &&
                     st.dma_interrupts == DMA_DESC + 1u,
                 "once the DMA has consumed it: frames_played = %" PRIu64 " (the block's audio)",
                 st.frames_played);

    chorus_section("the DMA running dry");
    chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
    chorus_playout_stats(&p, &st);
    chorus_check(st.starved_frames == DMA_FRAMES,
                 "a buffer consumed that the writer never handed over is counted starved (%" PRIu64
                 " frames) and the timeline moves on from it",
                 st.starved_frames);
}

static void test_buffer_rules(void)
{
    chorus_section("the jitter buffer: late, duplicate, overflow, refused, underrun");
    chorus_playout_config_t config = make_config();
    static chorus_playout_t p;
    fake_now = 1000;
    (void)chorus_playout_init(&p, &config, ring_storage, chunk_storage, fake_clock);
    p.acquired = 1; /* the buffer's rules, apart from the loop */
    static uint8_t pcm[CHUNK_FRAMES * 6];
    make_chunk(pcm, 0);
    static uint8_t out[CHUNK_FRAMES * FRAME_OUT];
    uint64_t ts = 1000000000ull;
    (void)chorus_playout_offer(&p, ts, 10, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm, CHUNK_FRAMES);
    chorus_check(chorus_playout_offer(&p, ts, 10, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm,
                                      CHUNK_FRAMES) == CHORUS_PLAYOUT_DUPLICATE,
                 "a repeated sequence is a duplicate");
    uint32_t audio = chorus_playout_fill(&p, out, CHUNK_FRAMES);
    chorus_check(audio == CHUNK_FRAMES && out_left(out) == 1u && out_left(out + FRAME_OUT) == 2u,
                 "the chunk plays in order, converted to packed 24-bit slots");
    chorus_check(chorus_playout_offer(&p, ts + 10000000ull, 11, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm,
                                      CHUNK_FRAMES) == CHORUS_PLAYOUT_LATE &&
                     p.stats.late_chunks == 1,
                 "a chunk stamped before the playout point (the end of what already played) is "
                 "dropped as late and counted");
    chorus_check(chorus_playout_offer(&p, ts + 20000000ull, 12, CHORUS_FMT_PCM_S24LE, 2, 44100, pcm,
                                      CHUNK_FRAMES) == CHORUS_PLAYOUT_REFUSED,
                 "a chunk at another rate is refused: one clock domain, no resampler");
    uint32_t more = chorus_playout_fill(&p, out, 100);
    chorus_check(p.stats.underruns == 1,
                 "that run of underrun silence is one underrun event (%u), however long",
                 (unsigned)p.stats.underruns);
    chorus_check(more == 0 && p.stats.underrun_frames == 100 && out_left(out) == 0,
                 "an empty buffer after audio writes silence and counts an underrun of %" PRIu64
                 " frames",
                 p.stats.underrun_frames);
    chorus_check(!chorus_playout_acquired(&p),
                 "and the stream has lost its place: the loop places what comes next");
    p.acquired = 1;
    uint32_t n = 0;
    chorus_playout_offer_t v = CHORUS_PLAYOUT_QUEUED;
    for (uint32_t seq = 20; v == CHORUS_PLAYOUT_QUEUED && seq < 200; seq++, n++) {
        v = chorus_playout_offer(&p, ts + (uint64_t)seq * 20000000ull, seq, CHORUS_FMT_PCM_S24LE, 2,
                                 RATE, pcm, CHUNK_FRAMES);
    }
    chorus_check(v == CHORUS_PLAYOUT_OVERFLOW && p.stats.overflow_chunks == 1,
                 "the buffer holds %u chunks of 20 ms (%u frames) and the next overflows", n - 1,
                 config.capacity_frames);

    chorus_section("formats into the I2S layout");
    chorus_playout_reset_stream(&p);
    p.acquired = 1;
    uint8_t s16[4] = {0x34, 0x12, 0xcd, 0xab};
    (void)chorus_playout_offer(&p, ts, 1, CHORUS_FMT_PCM_S16LE, 1, RATE, s16, 2);
    (void)chorus_playout_fill(&p, out, 2);
    chorus_check(out[0] == 0x00 && out[1] == 0x34 && out[2] == 0x12 && out[3] == 0x00 &&
                     out[4] == 0x34 && out[5] == 0x12,
                 "mono s16le 0x1234 is left-justified into both 24-bit slots (00 34 12)");
    float half = 0.5f;
    uint8_t f32[8];
    memcpy(f32, &half, 4);
    memcpy(f32 + 4, &half, 4);
    (void)chorus_playout_offer(&p, ts + 1000000ull, 2, CHORUS_FMT_PCM_F32LE, 2, RATE, f32, 1);
    (void)chorus_playout_fill(&p, out, 1);
    chorus_check(out[0] == 0x00 && out[1] == 0x00 && out[2] == 0x40,
                 "f32le 0.5 becomes 24-bit 0x400000");
}

static void test_modelled_runs(void)
{
    chorus_section("the modelled loop: a skewed fake DAC, jittered chunks, a noisy offset "
                   "(simulation, not timing evidence)");
    const double skews[] = {100.0, -100.0, 0.0};
    for (size_t i = 0; i < 3; i++) {
        scenario_t s;
        memset(&s, 0, sizeof(s));
        s.skew_ppm = skews[i];
        s.offset_ns = 3.25e9;
        s.seconds = 90.0;
        outcome_t o;
        lcg_state = 12345u + (uint32_t)i;
        chorus_check(run(&s, &o) == 0, "skew %+.0f ppm: the run completes", s.skew_ppm);
        chorus_check(o.stamp_matches,
                     "skew %+.0f ppm: all %" PRIu64
                     " interrupts stamped the monotonic instant they ran at",
                     s.skew_ppm, o.stats.dma_interrupts);
        chorus_check(o.delay_matches && o.error_matches,
                     "skew %+.0f ppm: every one of %u ticks formed its device delay from the DMA "
                     "counts and its error from that delay",
                     s.skew_ppm, o.observations);
        chorus_check(o.stats.hard_resyncs == 1 && o.hard_after_acquisition == 0,
                     "skew %+.0f ppm: one hard resync (the acquisition) and none after (%" PRIu32
                     ")",
                     s.skew_ppm, o.stats.hard_resyncs);
        chorus_check(fabs(o.corr_mean_ppm + s.skew_ppm) < 5.0,
                     "skew %+.0f ppm: the servo's correction settles at %.2f ppm (inserting or "
                     "dropping to cancel the DAC's rate error)",
                     s.skew_ppm, o.corr_mean_ppm);
        chorus_check(o.true_err_max_us < 100.0 && o.own_err_max_us < 100.0,
                     "skew %+.0f ppm: last 20 s, true error at the pins max %.1f us, the servo's "
                     "error max %.1f us (bound 100 us)",
                     s.skew_ppm, o.true_err_max_us, o.own_err_max_us);
        chorus_check(o.stats.frames_played == o.audio_in_consumed_blocks &&
                         o.stats.frames_played < o.audio_written,
                     "skew %+.0f ppm: frames_played %" PRIu64
                     " = audio in DMA-consumed blocks, fewer than the %" PRIu64 " written",
                     s.skew_ppm, o.stats.frames_played, o.audio_written);
        chorus_check(o.stats.underrun_frames == 0 && o.stats.late_chunks == 0 &&
                         o.stats.overflow_chunks == 0,
                     "skew %+.0f ppm: no underrun, late or overflowed chunk once acquired (%" PRIu64
                     " stale chunks given up while acquiring)",
                     s.skew_ppm, o.stats.discarded_before_start);
    }

    scenario_t step;
    memset(&step, 0, sizeof(step));
    step.skew_ppm = 50.0;
    step.offset_ns = 1e9;
    step.seconds = 90.0;
    step.bias_from_s = 40.0;
    step.offset_bias_ns = 5e6;
    outcome_t o;
    lcg_state = 777u;
    (void)run(&step, &o);
    chorus_check(o.stats.hard_resyncs == 2 && o.stats.muted_frames >= 960u,
                 "a 5 ms step in the offset: a second hard resync under a mute of %" PRIu64
                 " frames (%" PRIu32 " in all)",
                 o.stats.muted_frames, o.stats.hard_resyncs);
    chorus_check(o.own_err_max_us < 100.0,
                 "after the step the servo's error settles again (max %.1f us, last 20 s)",
                 o.own_err_max_us);

    scenario_t gap;
    memset(&gap, 0, sizeof(gap));
    gap.skew_ppm = -30.0;
    gap.offset_ns = 2e9;
    gap.seconds = 90.0;
    gap.gap_from_s = 30.0;
    gap.gap_s = 0.4;
    lcg_state = 4242u;
    (void)run(&gap, &o);
    chorus_check(o.stats.underrun_frames > 0,
                 "400 ms of lost chunks: an underrun of %" PRIu64 " frames written as silence and "
                 "counted",
                 o.stats.underrun_frames);
    chorus_check(o.true_err_max_us < 100.0,
                 "after the underrun the loop re-acquires (true error max %.1f us, last 20 s)",
                 o.true_err_max_us);

    scenario_t dry;
    memset(&dry, 0, sizeof(dry));
    dry.skew_ppm = 20.0;
    dry.offset_ns = 1e9;
    dry.seconds = 90.0;
    dry.skip_fill_at_event = 4000;
    lcg_state = 99u;
    (void)run(&dry, &o);
    chorus_check(o.stats.starved_frames == DMA_FRAMES && o.true_err_max_us < 100.0,
                 "a writer stalled past its DMA queue: %" PRIu64
                 " starved frames counted, and the loop recovers (true error max %.1f us)",
                 o.stats.starved_frames, o.true_err_max_us);
}

/* --- a gap in the network ------------------------------------------------------ */

/* One of fixtures/playout, which the Linux client's crates/client-linux/tests/gaps.rs reads too:
 * the network between the server and the speaker stops at gap_from_ms for gap_ms. */
typedef struct {
    uint32_t gap_from_ms;
    uint32_t gap_ms;
    uint32_t server_keeps_ms;   /* audio the server holds for the speaker, then drops the newest */
    uint32_t return_chunk_us;   /* between two chunks of it once the network is back */
    uint32_t silent_at_most_ms; /* in all, from the gap on */
    uint32_t watch_ms;          /* once the network is back */
} gap_t;

typedef struct {
    double silent_ms; /* silence at the pins, from the gap on */
    double wrong_ms;  /* audio at the pins more than the hard resync threshold from its place */
    double worst_ms;  /* the furthest any of that was from its place */
    double back_ms;   /* first audio in its place, after the network was back */
    chorus_playout_stats_t stats;
} gap_outcome_t;

#define GAP_MAX_CHUNKS 4096u
#define ONE_WAY_NS 2000000.0

/* When each chunk reaches the speaker, and -1 for one the server dropped. The server cuts a chunk
 * every 20 ms whatever the network does. */
static uint32_t gap_arrivals(const gap_t *g, double start, double end, double *arrival)
{
    const double chunk_ns = (double)CHUNK_FRAMES * 1e9 / RATE;
    const double from = start + g->gap_from_ms * 1e6;
    const double to = from + g->gap_ms * 1e6;
    uint32_t room = (uint32_t)(g->server_keeps_ms * 1e6 / chunk_ns);
    double last = 0.0;
    uint32_t n = 0;
    for (; n < GAP_MAX_CHUNKS && start + n * chunk_ns < end; n++) {
        double cut = start + n * chunk_ns;
        double at = cut + ONE_WAY_NS;
        if (cut >= from && cut < to) {
            if (room == 0) {
                arrival[n] = -1.0;
                continue;
            }
            room--;
            at = to;
        }
        if (at < last + g->return_chunk_us * 1e3) {
            at = last + g->return_chunk_us * 1e3;
        }
        arrival[n] = at;
        last = at;
    }
    return n;
}

/* The writer task of firmware/main/esp_playout.c and the session's replies, on the fake clock. */
static void run_gap(const gap_t *g, gap_outcome_t *o)
{
    memset(o, 0, sizeof(*o));
    o->back_ms = -1.0;
    chorus_playout_config_t config = make_config();
    static chorus_playout_t p;
    fake_now = 1000000000ull;
    (void)chorus_playout_init(&p, &config, ring_storage, chunk_storage, fake_clock);
    chorus_playout_dma_reset(&p);
    chorus_playout_note_preloaded(&p, DMA_DESC * DMA_FRAMES);

    const double start = (double)fake_now;
    const double offset_ns = 3.25e9;
    const double from = start + g->gap_from_ms * 1e6;
    const double to = from + g->gap_ms * 1e6;
    const double end = to + g->watch_ms * 1e6;
    static double arrival[GAP_MAX_CHUNKS];
    const uint32_t chunks = gap_arrivals(g, start, end, arrival);

    static uint8_t block[DMA_FRAMES * FRAME_OUT];
    static uint8_t pcm[CHUNK_FRAMES * 6];
    /* The middle frame of each buffer in the DMA ring (the first may be a single silent one the
     * servo inserted); the preloaded buffers are silence. */
    const uint32_t middle = DMA_FRAMES / 2u;
    uint32_t ring_middle[DMA_DESC] = {0};
    uint32_t at_pins = 0;
    const double buffer_ns = (double)DMA_FRAMES * 1e9 / (RATE * (1.0 + 40e-6));
    const double interval_ns = (double)config.interval_ms * 1e6;
    double next_dma = start + buffer_ns;
    double next_reply = start + ONE_WAY_NS;
    double next_tick = 0.0;
    uint32_t next_chunk = 0;

    for (;;) {
        while (next_chunk < chunks && arrival[next_chunk] < 0.0) {
            next_chunk++;
        }
        double next_arrival = (next_chunk < chunks) ? arrival[next_chunk] : 1e300;
        double t = next_dma;
        if (next_arrival < t) {
            t = next_arrival;
        }
        if (next_reply < t) {
            t = next_reply;
        }
        if (t >= end) {
            break;
        }
        fake_now = (uint64_t)t;
        if (t == next_arrival) {
            uint64_t content = (uint64_t)next_chunk * CHUNK_FRAMES;
            make_chunk(pcm, content);
            (void)chorus_playout_offer(
                &p, (uint64_t)(start + offset_ns + (double)content * 1e9 / RATE), next_chunk,
                CHORUS_FMT_PCM_S24LE, 2, RATE, pcm, CHUNK_FRAMES);
            next_chunk++;
        } else if (t == next_reply) {
            /* The server answers a time request every interval, and none through the gap. */
            if (t < from || t >= to) {
                chorus_playout_set_offset(&p, offset_ns, fake_now);
            }
            next_reply += interval_ns;
        } else {
            chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
            uint32_t freed = at_pins;
            at_pins = (at_pins + 1u) % DMA_DESC;
            if (t >= from) {
                const double buffer_ms = (double)DMA_FRAMES * 1e3 / RATE;
                if (ring_middle[at_pins] == 0) {
                    o->silent_ms += buffer_ms;
                } else {
                    double due = start + (double)(ring_middle[at_pins] - 1u) * 1e9 / RATE +
                                 (double)config.playout_latency_ns;
                    double off_ns = fabs(due - (t + (double)middle * 1e9 / RATE));
                    if (off_ns >= config.servo.hard_resync_threshold_ns) {
                        o->wrong_ms += buffer_ms;
                        o->worst_ms = fmax(o->worst_ms, off_ns / 1e6);
                    } else if (t >= to && o->back_ms < 0.0) {
                        o->back_ms = (t - to) / 1e6;
                    }
                }
            }
            (void)chorus_playout_fill(&p, block, DMA_FRAMES);
            ring_middle[freed] = out_left(block + (size_t)middle * FRAME_OUT);
            if (!chorus_playout_acquired(&p) || t >= next_tick) {
                (void)chorus_playout_observe(&p, NULL);
                next_tick = t + interval_ns;
            }
            next_dma += buffer_ns;
        }
    }
    chorus_playout_stats(&p, &o->stats);
}

static int by_name(const void *a, const void *b)
{
    return strcmp((const char *)a, (const char *)b);
}

static void test_gaps(void)
{
    chorus_section("a gap in the network costs its own length (fixtures/playout; simulation, not "
                   "timing evidence)");
    char dir_path[256];
    chorus_repo_path(dir_path, sizeof(dir_path), "fixtures/playout");
    DIR *dir = opendir(dir_path);
    char names[32][64];
    size_t count = 0;
    struct dirent *entry;
    while (dir != NULL && (entry = readdir(dir)) != NULL && count < 32) {
        if (entry->d_name[0] != '.') {
            snprintf(names[count++], sizeof(names[0]), "%.63s", entry->d_name);
        }
    }
    if (dir != NULL) {
        closedir(dir);
    }
    chorus_check(count > 0 && count < 32, "fixtures/playout holds %zu scenarios", count);
    qsort(names, count, sizeof(names[0]), by_name);

    for (size_t i = 0; i < count; i++) {
        static chorus_conf_t conf;
        char path[512];
        char detail[256] = "";
        snprintf(path, sizeof(path), "%.255s/%.63s", dir_path, names[i]);
        gap_t g;
        const struct {
            const char *key;
            uint32_t *value;
        } keys[] = {
            {"gap_from_ms", &g.gap_from_ms},
            {"gap_ms", &g.gap_ms},
            {"server_keeps_ms", &g.server_keeps_ms},
            {"return_chunk_us", &g.return_chunk_us},
            {"silent_at_most_ms", &g.silent_at_most_ms},
            {"watch_ms", &g.watch_ms},
        };
        int read = chorus_conf_load(&conf, path, detail, sizeof(detail)) == CHORUS_CONF_OK &&
                   conf.count == sizeof(keys) / sizeof(keys[0]);
        for (size_t k = 0; read && k < sizeof(keys) / sizeof(keys[0]); k++) {
            read = chorus_conf_u32(&conf, keys[k].key, keys[k].value, detail, sizeof(detail)) ==
                   CHORUS_CONF_OK;
        }
        chorus_check(read, "%s: read, every key known %s", names[i], detail);
        if (!read) {
            continue;
        }
        gap_outcome_t o;
        run_gap(&g, &o);
        chorus_check(o.wrong_ms == 0.0,
                     "%s: from the gap on, %.0f ms of audio is heard out of its place (the "
                     "furthest %.0f ms from it)",
                     names[i], o.wrong_ms, o.worst_ms);
        chorus_check(o.back_ms >= 0.0 && o.silent_ms <= (double)g.silent_at_most_ms,
                     "%s: %.0f ms of silence for a gap of %u ms (at most %u); in its place %.0f ms "
                     "after the network was back",
                     names[i], o.silent_ms, (unsigned)g.gap_ms, (unsigned)g.silent_at_most_ms,
                     o.back_ms);
        chorus_check(o.stats.underruns == (g.silent_at_most_ms > 0 ? 1u : 0u),
                     "%s: counted as %u underrun(s)", names[i], (unsigned)o.stats.underruns);
    }
}

/* The GPIO marker (BRIEF.md section 10's digital cross-check) and the FIFO
 * depth the console reports. The chunk's timestamps are deliberately not
 * aligned to the boundary, so the lead and the offset inside the buffer are
 * both exercised. */
static void test_marker_and_fifo(void)
{
    chorus_section("the GPIO marker: a server-timeline boundary scheduled from the interrupt");
    chorus_playout_config_t config = make_config();
    config.marker_period_ns = 1000000000ull;
    static chorus_playout_t p;
    fake_now = 5000000000ull;
    (void)chorus_playout_init(&p, &config, ring_storage, chunk_storage, fake_clock);
    chorus_playout_dma_reset(&p);
    chorus_playout_note_preloaded(&p, DMA_DESC * DMA_FRAMES);
    static uint8_t pcm[CHUNK_FRAMES * 6];
    static uint8_t block[DMA_FRAMES * FRAME_OUT];
    make_chunk(pcm, 0);
    /* The boundary at 7 s falls 9,899,993 ns into the chunk: between frames
     * 475 and 476, at frame position 475.199664. */
    const uint64_t ts0 = 7000000000ull - 9899993ull;
    (void)chorus_playout_offer(&p, ts0, 1, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm, CHUNK_FRAMES);
    p.acquired = 1;
    (void)chorus_playout_fill(&p, block, DMA_FRAMES);
    chorus_playout_stats_t st;
    chorus_playout_stats(&p, &st);
    chorus_check(st.marker_armed == 0,
                 "a block that holds no boundary arms nothing (frames 0-239 of the chunk)");
    (void)chorus_playout_fill(&p, block, DMA_FRAMES);
    chorus_playout_stats(&p, &st);
    uint32_t preload = DMA_DESC * DMA_FRAMES;
    chorus_check(st.marker_armed == 1 && p.marker_frame32 == preload + 476u &&
                     p.marker_level == 1u && st.marker_last_boundary_ns == 7000000000ull,
                 "the block holding the boundary arms the first frame at or after it: frame "
                 "%" PRIu32 " of the written count (preload %u + 476), level %" PRIu32
                 " (boundary 7 is odd), lead %" PRIu32 " ns past the boundary",
                 p.marker_frame32, preload, p.marker_level, p.marker_lead_ns);
    uint32_t delay = 0, level = 0;
    int early = 0;
    for (uint32_t i = 0; i < 6; i++) {
        chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
        early |= chorus_playout_marker_due(&p, &delay, &level);
    }
    chorus_check(!early, "no edge while the buffers ahead of the marked one start (%u calls)", 6);
    chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
    int due = chorus_playout_marker_due(&p, &delay, &level);
    /* The buffer now starting holds frames 1680-1919; the boundary sits at
     * frame position 1440 + 475.199664 = 1915.199664. */
    double true_delay_ns = (1915.199664 - 1680.0) * 1e9 / RATE;
    chorus_check(due == 1 && fabs((double)delay - true_delay_ns) < 1000.0 && level == 1u,
                 "the buffer holding the frame starts: the edge is due in %" PRIu32
                 " ns (the boundary itself is %.0f ns away), level %" PRIu32,
                 delay, true_delay_ns, level);
    chorus_check(chorus_playout_marker_due(&p, &delay, &level) == 0,
                 "an edge is scheduled once per boundary");
    chorus_playout_stats(&p, &st);
    chorus_check(st.marker_edges == 1 && st.marker_missed == 0,
                 "the counts say one edge and no miss (%" PRIu64 ", %" PRIu64 ")", st.marker_edges,
                 st.marker_missed);

    chorus_section("a boundary the interrupt passed is counted missed, never fired late");
    p.marker_frame32 = p.dma_consumed32 + 10u;
    p.marker_pending = 1u;
    chorus_playout_on_dma_sent(&p, 2u * DMA_FRAMES * FRAME_OUT);
    due = chorus_playout_marker_due(&p, &delay, &level);
    chorus_playout_stats(&p, &st);
    chorus_check(due == 0 && st.marker_missed == 1 && p.marker_pending == 0u,
                 "a frame whose buffer started unseen: no edge, %" PRIu64 " missed",
                 st.marker_missed);

    chorus_section("starvation drops an armed boundary rather than marking the wrong instant");
    p.marker_frame32 = p.written32 + 100u;
    p.marker_pending = 1u;
    for (uint32_t i = 0; i < 16; i++) {
        chorus_playout_on_dma_sent(&p, DMA_FRAMES * FRAME_OUT);
    }
    chorus_playout_stats(&p, &st);
    chorus_check(st.starved_frames > 0 && p.marker_pending == 0u && st.marker_missed == 2,
                 "the DMA ran dry (%" PRIu64 " frames starved): the boundary is dropped, %" PRIu64
                 " missed",
                 st.starved_frames, st.marker_missed);

    chorus_section("the marker off");
    chorus_playout_config_t off = make_config();
    static chorus_playout_t q;
    (void)chorus_playout_init(&q, &off, ring_storage, chunk_storage, fake_clock);
    chorus_playout_dma_reset(&q);
    (void)chorus_playout_offer(&q, ts0, 1, CHORUS_FMT_PCM_S24LE, 2, RATE, pcm, CHUNK_FRAMES);
    q.acquired = 1;
    for (uint32_t i = 0; i < 4; i++) {
        (void)chorus_playout_fill(&q, block, DMA_FRAMES);
    }
    chorus_playout_stats(&q, &st);
    chorus_check(off.marker_period_ns == 0 && st.marker_armed == 0,
                 "with marker_period_ns = 0 (pin_marker = none) nothing is ever armed");

    chorus_section("the FIFO after the writer, as the console reports it");
    static chorus_playout_t f;
    fake_now = 9000000000ull;
    (void)chorus_playout_init(&f, &off, ring_storage, chunk_storage, fake_clock);
    chorus_playout_dma_reset(&f);
    chorus_playout_note_preloaded(&f, DMA_DESC * DMA_FRAMES);
    chorus_playout_on_dma_sent(&f, DMA_FRAMES * FRAME_OUT);
    fake_now += 1000000ull; /* 1 ms into the next buffer */
    double frames = 0.0, ns = 0.0;
    chorus_playout_fifo(&f, &frames, &ns);
    double expected = (double)(DMA_DESC * DMA_FRAMES - DMA_FRAMES) - 0.001 * RATE;
    chorus_check(fabs(frames - expected) < 1e-6 && fabs(ns - expected * 1e9 / RATE) < 1.0,
                 "fifo = written %u - consumed %u - 48 frames played since the stamp = %.1f "
                 "frames (%.1f us)",
                 DMA_DESC * DMA_FRAMES, DMA_FRAMES, frames, ns / 1000.0);
}

int main(void)
{
    char path[512];
    char detail[256];
    chorus_repo_path(path, sizeof(path), "config/sync.conf");
    if (chorus_sync_conf_load(&sync_conf, path, detail, sizeof(detail)) != 0) {
        printf("FAIL config/sync.conf: %s\n", detail);
        return 1;
    }
    test_sync_conf();
    test_hook_and_error();
    test_buffer_rules();
    test_modelled_runs();
    test_gaps();
    test_marker_and_fifo();
    return chorus_test_report("test_playout");
}
