#include "chorus/session.h"

#include "chorus/codec.h"
#include "chorus/dial.h"
#include "chorus/identity.h"
#include "chorus/monotonic.h"
#include "chorus/noise.h"
#include "chorus/protocol.h"
#include "chorus/protocol_v2.h"

#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stdio.h>
#include <string.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/types.h>
#include <unistd.h>

/* One DMA-sized read at a time, and a buffer big enough that the largest frame
 * the protocol can carry (65538 bytes) always fits whole. Sized once here
 * rather than grown, because the endpoint has no heap on the audio path. A
 * record is opened IN PLACE, over its own ciphertext in this buffer (goal 8):
 * the PSA Crypto API lets an output buffer overlap an input buffer "with the
 * same result as if the buffers did not overlap" (PSA Certified Crypto API 1.2,
 * section 5.4.4, arm-software.github.io/psa-api/crypto/1.2/overview/
 * conventions.html, read 2026-09-30), and firmware/tests/test_noise.c checks
 * it. That frees the second 64 KiB buffer the jitter buffer needs. */
#define CHORUS_SESSION_BUFFER (CHORUS_FRAME_HEADER_LEN + CHORUS_MAX_PAYLOAD_LEN + 4096)

/* What this endpoint itself sends is small: a handshake message, a refusal
 * (at most a 1024-byte detail), and records carrying its greeting, a time-sync
 * request or its telemetry. One buffer of this size holds any of them, so the
 * only 64 KiB buffer is the one the receive side needs. */
#define CHORUS_SESSION_SEND_BUFFER 1280u

/* How long one address has to accept a connection. Where nothing is, nothing
 * answers, and a connect left to the stack waits about 19 s at lwIP's defaults
 * and over two minutes on Linux before the next address gets its turn. ASSUMED:
 * four seconds leaves room for a lost SYN and its repeat. */
#define CHORUS_SESSION_CONNECT_MS 4000u

/* A sentence that stays true is said on the console again only after this
 * long: a speaker that is refused goes on trying every few seconds, and the
 * person typing there should not have to type through it. */
#define CHORUS_SESSION_SAY_AGAIN_NS (600ull * 1000000000ull)
#define CHORUS_SESSION_SAID 8u

/* What this endpoint says it is and what it can play. PCM only: the FLAC and
 * Opus decoders are a sibling track's, and advertising a codec with no
 * decoder behind it would be negotiating a stream this endpoint cannot play.
 * The rates, formats and channels are what its I2S path is configured for
 * (firmware/config/endpoint.conf); the buffer is the playout path's jitter
 * buffer (chorus/playout.h) and, like the intrinsic latency, ASSUMED until the
 * output stage is measured on a bench. */
#define CHORUS_SESSION_SOFTWARE "chorus-endpoint 0.3.0"
#define CHORUS_SESSION_BUFFER_MS CHORUS_PLAYOUT_BUFFER_MS
#define CHORUS_SESSION_INTRINSIC_LATENCY_NS 0u

/* About once a second, which is docs/protocol.md's intent for telemetry. */
#define CHORUS_SESSION_TELEMETRY_INTERVAL_NS 1000000000ull

const char *chorus_session_end_name(chorus_session_end_t end)
{
    switch (end) {
    case CHORUS_SESSION_RAN_ITS_TIME:
        return "ran-its-time";
    case CHORUS_SESSION_ADDRESS_UNUSABLE:
        return "address-unusable";
    case CHORUS_SESSION_STOPPED_ON_AMP_FAULT:
        return "stopped-on-amp-fault";
    case CHORUS_SESSION_LOG_UNWRITABLE:
        return "log-unwritable";
    case CHORUS_SESSION_IDENTITY_UNUSABLE:
        return "identity-unusable";
    case CHORUS_SESSION_REBOOTING:
        return "rebooting";
    }
    return "unknown";
}

typedef struct {
    uint32_t what;
    uint64_t at_ns;
} said_t;

typedef struct {
    FILE *log;
    chorus_telemetry_t telemetry;
    /* Where the next attempt goes (chorus/dial.h). */
    chorus_dial_t dial;
    /* What the console was told lately, as a number each. */
    said_t said[CHORUS_SESSION_SAID];
    uint32_t said_next;
    const chorus_session_config_t *config;
    chorus_session_result_t *out;
    const char *endpoint_id;
    /* The id read from the store, when the configuration names none and
     * hands in a store (chorus/identity.h). */
    char stored_id[CHORUS_IDENTITY_ID_LEN + 1];
    chorus_noise_keypair_t identity;
    /* The pinned servers (one per server id met), and the text they are read
     * from and written as: here and not on the task's stack. */
    chorus_pins_t pins;
    char pins_text[CHORUS_PINS_TEXT_MAX];
    /* The playout path's underrun and resync counts when this session began
     * (telemetry reports both since then). */
    uint32_t underruns_at_session;
    uint32_t resyncs_at_session;
} session_state_t;

/* The console's `status` reads what the run last published (audit A-13). */
static void hand_on_telemetry(const session_state_t *state)
{
    if (state->config->on_telemetry != NULL) {
        state->config->on_telemetry(state->config->telemetry_ctx, &state->telemetry);
    }
}

/* The playout path's counters into the published telemetry: what the DMA
 * consumed, not what arrived. */
static void refresh_playout(session_state_t *state)
{
    chorus_playout_t *playout = state->config->playout;
    if (playout == NULL) {
        return;
    }
    chorus_playout_stats_t st;
    chorus_playout_stats(playout, &st);
    state->telemetry.playout_attached = 1;
    state->telemetry.frames_played = st.frames_played;
    state->telemetry.underrun_frames = st.underrun_frames;
    state->telemetry.late_chunks = st.late_chunks;
    state->telemetry.correction_ppm = st.correction_ppm;
    state->telemetry.sync_error_known = st.error_known;
    state->telemetry.sync_error_ns = (int64_t)st.last_error_ns;
}

static void publish(session_state_t *state, const char *event)
{
    refresh_playout(state);
    hand_on_telemetry(state);
    char line[1024];
    chorus_telemetry_line(&state->telemetry, line, sizeof(line));
    if (state->log != NULL) {
        fprintf(state->log, "%s event=%s\n", line, event);
        fflush(state->log);
    }
}

/* An event with a sentence beside it, for the ones a person has to read:
 * a refusal, a pin, a key change. */
static void publish_detail(session_state_t *state, const char *event, const char *detail)
{
    refresh_playout(state);
    hand_on_telemetry(state);
    char line[1024];
    chorus_telemetry_line(&state->telemetry, line, sizeof(line));
    if (state->log != NULL) {
        fprintf(state->log, "%s event=%s detail=\"%s\"\n", line, event, detail);
        fflush(state->log);
    }
}

/* `text` as a console can show it. Part of it may be a peer's own words, so
 * nothing but printable ASCII gets through, and no quote to end the field. */
static void printable(const char *text, char *out, size_t out_len)
{
    size_t i = 0;
    for (; text[i] != '\0' && i + 1 < out_len; i++) {
        out[i] = (text[i] >= ' ' && text[i] <= '~' && text[i] != '"') ? text[i] : '?';
    }
    out[i] = '\0';
}

/* publish_detail, for what a person at the endpoint's console has to read:
 * which server this is, which one was refused and why. */
static void tell(session_state_t *state, const char *event, const char *detail)
{
    publish_detail(state, event, detail);
    if (state->config->say == NULL) {
        return;
    }
    char shown[CHORUS_TELEMETRY_REFUSAL_MAX];
    printable(detail, shown, sizeof(shown));
    uint32_t what = 2166136261u;
    for (const char *c = event; *c != '\0'; c++) {
        what = (what ^ (uint8_t)*c) * 16777619u;
    }
    for (const char *c = shown; *c != '\0'; c++) {
        what = (what ^ (uint8_t)*c) * 16777619u;
    }
    uint64_t now_ns = chorus_monotonic_now_ns();
    for (uint32_t i = 0; i < CHORUS_SESSION_SAID; i++) {
        if (state->said[i].what == what && state->said[i].at_ns != 0 &&
            now_ns - state->said[i].at_ns < CHORUS_SESSION_SAY_AGAIN_NS) {
            return;
        }
    }
    state->said[state->said_next].what = what;
    state->said[state->said_next].at_ns = now_ns;
    state->said_next = (state->said_next + 1u) % CHORUS_SESSION_SAID;
    state->config->say(state->config->say_ctx, event, shown);
}

/* tell, for a reason no session is open: `status` repeats it until one is. */
static void tell_refusal(session_state_t *state, const char *event, const char *detail)
{
    char shown[CHORUS_TELEMETRY_REFUSAL_MAX - 32];
    printable(detail, shown, sizeof(shown));
    snprintf(state->telemetry.refusal, sizeof(state->telemetry.refusal), "%.30s: %s", event, shown);
    tell(state, event, detail);
}

/* --- identity: the endpoint's key and its server pins ---------------------- */

static int unhex(const char *text, uint8_t *out, size_t len)
{
    for (size_t i = 0; i < len; i++) {
        unsigned value = 0;
        for (int k = 0; k < 2; k++) {
            char c = text[2 * i + (size_t)k];
            unsigned nibble;
            if (c >= '0' && c <= '9') {
                nibble = (unsigned)(c - '0');
            } else if (c >= 'a' && c <= 'f') {
                nibble = (unsigned)(c - 'a' + 10);
            } else if (c >= 'A' && c <= 'F') {
                nibble = (unsigned)(c - 'A' + 10);
            } else {
                return -1;
            }
            value = (value << 4) | nibble;
        }
        out[i] = (uint8_t)value;
    }
    return 0;
}

static void tohex(const uint8_t *bytes, size_t len, char *out)
{
    static const char HEX[] = "0123456789abcdef";
    for (size_t i = 0; i < len; i++) {
        out[2 * i] = HEX[bytes[i] >> 4];
        out[2 * i + 1] = HEX[bytes[i] & 0x0F];
    }
    out[2 * len] = '\0';
}

static int random_bytes(const chorus_session_config_t *config, uint8_t *out, size_t len)
{
    chorus_noise_random_fn source =
        (config->random != NULL) ? config->random : chorus_noise_system_random;
    return source(config->random_ctx, out, len);
}

/* Where this run's identity lives, for a line in the log: the store, a file,
 * or nowhere past this run. */
static const char *identity_home(const chorus_session_config_t *config)
{
    if (config->store != NULL) {
        return "store";
    }
    return (config->key_path == NULL) ? "this-run" : config->key_path;
}

/* The endpoint's id: the one the configuration names; else, with a store, the
 * board's own (made at first boot and kept, chorus/identity.h); else the
 * shared default. */
static int load_id(session_state_t *state, char *detail, size_t detail_len)
{
    const chorus_session_config_t *config = state->config;
    if (config->endpoint_id[0] != '\0') {
        state->endpoint_id = config->endpoint_id;
        return 0;
    }
    if (config->store == NULL) {
        state->endpoint_id = CHORUS_SESSION_DEFAULT_ID;
        return 0;
    }
    chorus_identity_status_t status =
        chorus_identity_id(config->store, config->random, config->random_ctx, state->stored_id,
                           sizeof(state->stored_id), NULL);
    if (status != CHORUS_IDENTITY_OK) {
        snprintf(detail, detail_len,
                 "the endpoint id could not be read from or kept in the store: %s",
                 chorus_identity_status_name(status));
        return -1;
    }
    state->endpoint_id = state->stored_id;
    return 0;
}

/* The long-term key. With a store: the store's, made and KEPT at first boot,
 * and a key the store did not keep is refused rather than used for one boot
 * (chorus/identity.h). Otherwise read the key at `path`, or make one from the
 * random source and write it with mode 0600 if there is none. The secret is
 * never printed. */
static int load_identity(session_state_t *state, char *detail, size_t detail_len)
{
    const chorus_session_config_t *config = state->config;
    uint8_t secret[CHORUS_NOISE_KEY_LEN];
    int have = 0;
    if (config->store != NULL) {
        chorus_identity_status_t kept =
            chorus_identity_secret(config->store, config->random, config->random_ctx, secret, NULL);
        if (kept != CHORUS_IDENTITY_OK) {
            snprintf(detail, detail_len,
                     "the endpoint's key could not be read from or kept in the store: %s",
                     chorus_identity_status_name(kept));
            return -1;
        }
        have = 1;
    } else if (config->key_path != NULL) {
        FILE *file = fopen(config->key_path, "r");
        if (file != NULL) {
            char text[2 * CHORUS_NOISE_KEY_LEN + 8];
            size_t got = fread(text, 1, sizeof(text) - 1, file);
            fclose(file);
            text[got] = '\0';
            if (got < 2 * CHORUS_NOISE_KEY_LEN ||
                (got > 2 * CHORUS_NOISE_KEY_LEN && text[2 * CHORUS_NOISE_KEY_LEN] != '\n') ||
                unhex(text, secret, CHORUS_NOISE_KEY_LEN) != 0) {
                snprintf(detail, detail_len,
                         "%s is not a key: it must hold 64 hex digits and a newline",
                         config->key_path);
                return -1;
            }
            have = 1;
        } else if (errno != ENOENT) {
            snprintf(detail, detail_len, "%s could not be read: %s", config->key_path,
                     strerror(errno));
            return -1;
        }
    }
    if (!have) {
        if (random_bytes(config, secret, sizeof(secret)) != 0) {
            snprintf(detail, detail_len, "the random source gave no key");
            return -1;
        }
        if (config->store == NULL && config->key_path != NULL) {
            int fd = open(config->key_path, O_WRONLY | O_CREAT | O_EXCL, 0600);
            if (fd < 0) {
                snprintf(detail, detail_len, "%s could not be created: %s", config->key_path,
                         strerror(errno));
                return -1;
            }
            char text[2 * CHORUS_NOISE_KEY_LEN + 2];
            tohex(secret, sizeof(secret), text);
            text[2 * CHORUS_NOISE_KEY_LEN] = '\n';
            text[2 * CHORUS_NOISE_KEY_LEN + 1] = '\0';
            ssize_t wrote = write(fd, text, 2 * CHORUS_NOISE_KEY_LEN + 1);
            int synced = fsync(fd);
            close(fd);
            if (wrote != (ssize_t)(2 * CHORUS_NOISE_KEY_LEN + 1) || synced != 0) {
                snprintf(detail, detail_len, "%s could not be written", config->key_path);
                return -1;
            }
        }
    }
    chorus_noise_status_t status = chorus_noise_keypair_from_secret(secret, &state->identity);
    memset(secret, 0, sizeof(secret));
    if (status != CHORUS_NOISE_OK) {
        snprintf(detail, detail_len, "the key could not be used: %s",
                 chorus_noise_status_name(status));
        return -1;
    }
    chorus_noise_fingerprint(state->identity.public_key, state->out->key_fingerprint);
    return 0;
}

static int load_pins(session_state_t *state, char *detail, size_t detail_len)
{
    if (state->config->store != NULL) {
        int line_number = 0;
        chorus_identity_status_t status =
            chorus_identity_pins_load(state->config->store, &state->pins, &line_number,
                                      state->pins_text, sizeof(state->pins_text));
        if (status == CHORUS_IDENTITY_NOT_AN_IDENTITY) {
            snprintf(detail, detail_len,
                     "the store's server pins, line %d, is not `pinned <public key hex> <server "
                     "id>` (or names a server twice, or the store is full)",
                     line_number);
            return -1;
        }
        if (status != CHORUS_IDENTITY_OK) {
            snprintf(detail, detail_len, "the store's server pins could not be read: %s",
                     chorus_identity_status_name(status));
            return -1;
        }
        return 0;
    }
    const char *path = state->config->server_pins_path;
    if (path == NULL) {
        return 0;
    }
    FILE *file = fopen(path, "r");
    if (file == NULL) {
        if (errno == ENOENT) {
            return 0;
        }
        snprintf(detail, detail_len, "%s could not be read: %s", path, strerror(errno));
        return -1;
    }
    size_t got = fread(state->pins_text, 1, sizeof(state->pins_text), file);
    int more = (got == sizeof(state->pins_text)) && fgetc(file) != EOF;
    int failed = ferror(file);
    fclose(file);
    if (failed) {
        snprintf(detail, detail_len, "%s could not be read", path);
        return -1;
    }
    int line_number = 0;
    if (more || chorus_pins_parse(state->pins_text, got, &state->pins, &line_number) != 0) {
        snprintf(detail, detail_len,
                 "%s line %d is not `pinned <public key hex> <server id>` (or the store is full)",
                 path, line_number);
        return -1;
    }
    return 0;
}

/* Keep the pins. In the store: one value replaced whole, or not at all
 * (chorus/store.h). In a file: rewritten by writing a temporary beside it and
 * renaming it over the old one, so a reader never sees half a file. */
static int save_pins(void *ctx, const chorus_pins_t *pins)
{
    session_state_t *state = (session_state_t *)ctx;
    if (state->config->store != NULL) {
        return chorus_identity_pins_save(state->config->store, pins, state->pins_text,
                                         sizeof(state->pins_text));
    }
    const char *path = state->config->server_pins_path;
    if (path == NULL) {
        return 0;
    }
    long length = chorus_pins_render(pins, state->pins_text, sizeof(state->pins_text));
    if (length < 0) {
        return -1;
    }
    char temporary[512];
    if (snprintf(temporary, sizeof(temporary), "%s.writing", path) >= (int)sizeof(temporary)) {
        return -1;
    }
    FILE *file = fopen(temporary, "w");
    if (file == NULL) {
        return -1;
    }
    size_t wrote = fwrite(state->pins_text, 1, (size_t)length, file);
    int failed = ferror(file) || wrote != (size_t)length;
    if (fclose(file) != 0 || failed) {
        return -1;
    }
    return rename(temporary, path);
}

/* --- the socket ------------------------------------------------------------- */

/* Split "host:port". IPv6 in brackets is not accepted here and says so rather
 * than being parsed wrong: an address the endpoint cannot use is a refusal at
 * start, not a reconnect loop against nothing. */
static int split_address(const char *address, char *host, size_t host_len, char *port,
                         size_t port_len)
{
    const char *colon = strrchr(address, ':');
    if (colon == NULL || colon == address || colon[1] == '\0') {
        return -1;
    }
    size_t host_bytes = (size_t)(colon - address);
    if (host_bytes + 1 > host_len) {
        return -1;
    }
    memcpy(host, address, host_bytes);
    host[host_bytes] = '\0';
    if (strlen(colon + 1) + 1 > port_len) {
        return -1;
    }
    snprintf(port, port_len, "%s", colon + 1);
    return 0;
}

/* connect(), for at most `limit_ms`. 0 when connected, and `fd` blocks again. */
static int connect_within(int fd, const struct sockaddr *to, socklen_t to_len, uint32_t limit_ms)
{
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) != 0) {
        return -1;
    }
    if (connect(fd, to, to_len) != 0) {
        if (errno != EINPROGRESS) {
            return -1;
        }
        fd_set answered;
        FD_ZERO(&answered);
        FD_SET(fd, &answered);
        struct timeval limit;
        limit.tv_sec = (long)(limit_ms / 1000u);
        limit.tv_usec = (long)(limit_ms % 1000u) * 1000;
        int error = 0;
        socklen_t error_len = sizeof(error);
        if (select(fd + 1, NULL, &answered, NULL, &limit) != 1 ||
            getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &error_len) != 0 || error != 0) {
            return -1;
        }
    }
    return (fcntl(fd, F_SETFL, flags) == 0) ? 0 : -1;
}

static int connect_once(const char *host, const char *port, uint32_t limit_ms)
{
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;

    struct addrinfo *results = NULL;
    if (getaddrinfo(host, port, &hints, &results) != 0) {
        return -1;
    }
    int fd = -1;
    for (struct addrinfo *entry = results; entry != NULL; entry = entry->ai_next) {
        fd = socket(entry->ai_family, entry->ai_socktype, entry->ai_protocol);
        if (fd < 0) {
            continue;
        }
        if (connect_within(fd, entry->ai_addr, entry->ai_addrlen, limit_ms) == 0) {
            break;
        }
        close(fd);
        fd = -1;
    }
    freeaddrinfo(results);
    if (fd >= 0) {
        int one = 1;
        (void)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        /* A read that blocks for ever is a supervisor that cannot service its
         * own exchange cadence or notice that its run is over. A timeout is
         * not a failure: it returns to the loop, which decides what to do. */
        struct timeval timeout;
        timeout.tv_sec = 0;
        timeout.tv_usec = 200000;
        (void)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout));
    }
    return fd;
}

static int send_all(int fd, const uint8_t *bytes, size_t len)
{
    size_t sent = 0;
    while (sent < len) {
        ssize_t n = send(fd, bytes + sent, len - sent, 0);
        if (n <= 0) {
            if (n < 0 && errno == EINTR) {
                continue;
            }
            return -1;
        }
        sent += (size_t)n;
    }
    return 0;
}

/* The receive side: bytes off the socket, and the frame at their front. */
typedef struct {
    uint8_t *buf;
    size_t cap;
    size_t held;
} receive_t;

/* The length of the whole frame at the front, or 0 when it is not all here
 * yet. The buffer fits the largest frame, so "not all here" always means
 * "wait for more". */
static size_t whole_frame(const receive_t *rx)
{
    if (rx->held < CHORUS_FRAME_HEADER_LEN) {
        return 0;
    }
    size_t len = CHORUS_FRAME_HEADER_LEN + (((size_t)rx->buf[1] << 8) | rx->buf[2]);
    return (rx->held >= len) ? len : 0;
}

static void consume(receive_t *rx, size_t n)
{
    memmove(rx->buf, rx->buf + n, rx->held - n);
    rx->held -= n;
}

/* One read. 1 when bytes arrived, 0 when the read timed out, -1 when the peer
 * closed, -2 when the read failed. */
static int receive_some(int fd, receive_t *rx)
{
    ssize_t got = recv(fd, rx->buf + rx->held, rx->cap - rx->held, 0);
    if (got == 0) {
        return -1;
    }
    if (got < 0) {
        return (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) ? 0 : -2;
    }
    rx->held += (size_t)got;
    return 1;
}

/* --- the handshake ---------------------------------------------------------- */

typedef enum {
    HANDSHAKE_DONE,
    /* The link went away or never answered: an outage, so a reconnect. */
    HANDSHAKE_OUTAGE,
    /* The server refused this session, or spoke out of turn: logged by name,
     * and a reconnect. */
    HANDSHAKE_REFUSED,
    /* The server's key is not its pin: refused here, the pin untouched, and
     * the next attempt goes to the server this endpoint knows. */
    HANDSHAKE_KEY_CHANGED
} handshake_result_t;

static const uint8_t PROLOGUE[7] = {
    0x43, 0x48, 0x52, 0x53, 0x00, 0x02, CHORUS_V2_SUITE_NOISE_XX_25519_CHACHAPOLY_SHA256};

static int send_message(int fd, const chorus_v2_message_t *m)
{
    static uint8_t frame[CHORUS_SESSION_SEND_BUFFER];
    size_t len = 0;
    if (chorus_v2_encode(m, frame, sizeof(frame), &len, NULL) != CHORUS_ENCODE_OK) {
        return -1;
    }
    return send_all(fd, frame, len);
}

/* Send session_refused in the clear, best effort: the refusal is already
 * decided, and a peer that has gone away does not change it. */
static void refuse(int fd, uint8_t reason, const char *detail)
{
    chorus_v2_message_t m;
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_SESSION_REFUSED;
    m.as.session_refused.reason = reason;
    m.as.session_refused.detail.data = (const uint8_t *)detail;
    m.as.session_refused.detail.len = strlen(detail);
    if (m.as.session_refused.detail.len > CHORUS_V2_MAX_LONG_TEXT) {
        m.as.session_refused.detail.len = CHORUS_V2_MAX_LONG_TEXT;
    }
    (void)send_message(fd, &m);
}

/* Wait for one whole frame in the clear, until `deadline_ns`. Returns its
 * length, 0 at the deadline, or -1 when the link went away. */
static long await_frame(int fd, receive_t *rx, uint64_t deadline_ns)
{
    for (;;) {
        size_t len = whole_frame(rx);
        if (len > 0) {
            return (long)len;
        }
        if (chorus_monotonic_now_ns() >= deadline_ns) {
            return 0;
        }
        int got = receive_some(fd, rx);
        if (got < 0) {
            return -1;
        }
    }
}

/* A clear session_refused from the server, surfaced by name. Never a command:
 * nothing this endpoint holds changes because of it. */
static void surface_refusal(session_state_t *state, const chorus_v2_session_refused_t *r)
{
    char detail[CHORUS_V2_MAX_LONG_TEXT + 64];
    const char *reason = chorus_v2_enum_name(CHORUS_V2_ENUM_REFUSAL_REASON, r->reason);
    snprintf(detail, sizeof(detail), "the server refused the session (%s): %.*s",
             (reason == NULL) ? "?" : reason, (int)r->detail.len, (const char *)r->detail.data);
    state->out->refusals_received++;
    tell_refusal(state, "refused-by-server", detail);
}

static handshake_result_t handshake(session_state_t *state, int fd, receive_t *rx,
                                    chorus_noise_transport_t *transport)
{
    const chorus_session_config_t *config = state->config;
    uint32_t timeout_ms =
        (config->handshake_timeout_ms == 0) ? 2000u : config->handshake_timeout_ms;
    uint64_t deadline_ns = chorus_monotonic_now_ns() + (uint64_t)timeout_ms * 1000000ull;

    uint8_t ephemeral_secret[CHORUS_NOISE_KEY_LEN];
    chorus_noise_keypair_t ephemeral;
    if (random_bytes(config, ephemeral_secret, sizeof(ephemeral_secret)) != 0 ||
        chorus_noise_keypair_from_secret(ephemeral_secret, &ephemeral) != CHORUS_NOISE_OK) {
        memset(ephemeral_secret, 0, sizeof(ephemeral_secret));
        tell_refusal(state, "handshake-failed", "no ephemeral key from the random source");
        return HANDSHAKE_REFUSED;
    }
    memset(ephemeral_secret, 0, sizeof(ephemeral_secret));

    static chorus_noise_handshake_t hs;
    chorus_noise_handshake_init(&hs, 1, PROLOGUE, sizeof(PROLOGUE), &state->identity, &ephemeral);
    memset(&ephemeral, 0, sizeof(ephemeral));

    /* -> e */
    uint8_t noise[512];
    size_t noise_len = 0;
    chorus_v2_message_t m;
    memset(&m, 0, sizeof(m));
    if (chorus_noise_write_message(&hs, NULL, 0, noise, sizeof(noise), &noise_len) !=
        CHORUS_NOISE_OK) {
        chorus_noise_handshake_clear(&hs);
        tell_refusal(state, "handshake-failed", "message 1 could not be written");
        return HANDSHAKE_REFUSED;
    }
    m.type = CHORUS_V2_HANDSHAKE_INIT;
    m.as.handshake_init.protocol_version = CHORUS_V2_PROTOCOL_VERSION;
    m.as.handshake_init.suite = CHORUS_V2_SUITE_NOISE_XX_25519_CHACHAPOLY_SHA256;
    m.as.handshake_init.noise.data = noise;
    m.as.handshake_init.noise.len = noise_len;
    if (send_message(fd, &m) != 0) {
        chorus_noise_handshake_clear(&hs);
        return HANDSHAKE_OUTAGE;
    }

    /* <- e, ee, s, es, or a refusal. */
    long len = await_frame(fd, rx, deadline_ns);
    if (len <= 0) {
        chorus_noise_handshake_clear(&hs);
        if (len == 0) {
            tell_refusal(state, "no-v2-answer",
                         "the server did not answer the v2 handshake; it may speak chorus "
                         "protocol v1");
        }
        return HANDSHAKE_OUTAGE;
    }
    chorus_v2_frame_t frame = chorus_v2_decode_frame(rx->buf, (size_t)len);
    if (frame.outcome == CHORUS_FRAME_DECODED && frame.message_type == CHORUS_V2_SESSION_REFUSED) {
        surface_refusal(state, &frame.message.as.session_refused);
        consume(rx, (size_t)len);
        chorus_noise_handshake_clear(&hs);
        return HANDSHAKE_REFUSED;
    }
    if (frame.outcome != CHORUS_FRAME_DECODED ||
        frame.message_type != CHORUS_V2_HANDSHAKE_RESPONSE) {
        char detail[128];
        snprintf(detail, sizeof(detail), "expected handshake_response, got message type 0x%02x",
                 frame.message_type);
        refuse(fd, CHORUS_V2_REFUSED_HANDSHAKE_FAILED, detail);
        tell_refusal(state, "handshake-failed", detail);
        chorus_noise_handshake_clear(&hs);
        return HANDSHAKE_REFUSED;
    }
    uint8_t id_payload[CHORUS_SESSION_ID_MAX + 1];
    size_t id_len = 0;
    chorus_noise_status_t status = chorus_noise_read_message(
        &hs, frame.message.as.handshake_response.noise.data,
        frame.message.as.handshake_response.noise.len, id_payload, sizeof(id_payload), &id_len);
    consume(rx, (size_t)len);
    if (status != CHORUS_NOISE_OK || id_len < 2 || (size_t)id_payload[0] != id_len - 1 ||
        !chorus_v2_is_utf8(id_payload + 1, id_len - 1)) {
        char detail[128];
        snprintf(detail, sizeof(detail), "message 2 is not a server id sealed to this key (%s)",
                 chorus_noise_status_name(status));
        refuse(fd, CHORUS_V2_REFUSED_HANDSHAKE_FAILED, detail);
        tell_refusal(state, "handshake-failed", detail);
        chorus_noise_handshake_clear(&hs);
        return HANDSHAKE_REFUSED;
    }
    char server_id[CHORUS_SESSION_ID_MAX];
    memcpy(server_id, id_payload + 1, id_len - 1);
    server_id[id_len - 1] = '\0';

    /* The server's key against its pin: trust on first use, and a changed
     * key refused and surfaced, never re-pinned. */
    uint8_t pinned[CHORUS_NOISE_KEY_LEN];
    chorus_pin_verdict_t verdict =
        chorus_pins_check(&state->pins, server_id, hs.rs, pinned, save_pins, state);
    char offered_fp[CHORUS_NOISE_FINGERPRINT_LEN];
    chorus_noise_fingerprint(hs.rs, offered_fp);
    if (verdict == CHORUS_PIN_CHANGED || verdict == CHORUS_PIN_UNSAVED) {
        char detail[CHORUS_SESSION_ID_MAX + 160];
        if (verdict == CHORUS_PIN_CHANGED) {
            char pinned_fp[CHORUS_NOISE_FINGERPRINT_LEN];
            chorus_noise_fingerprint(pinned, pinned_fp);
            snprintf(detail, sizeof(detail),
                     "%s presented key %s but key %s has been pinned since its adoption; refused",
                     server_id, offered_fp, pinned_fp);
            refuse(fd, CHORUS_V2_REFUSED_KEY_CHANGED, detail);
            char where[sizeof(detail) + CHORUS_DIAL_ADDRESS_MAX + 8];
            snprintf(where, sizeof(where), "at %s: %s", state->dial.at, detail);
            tell_refusal(state, "server-key-changed", where);
        } else {
            snprintf(detail, sizeof(detail),
                     "the pin of %s (key %s) could not be written to %s; refused", server_id,
                     offered_fp,
                     (config->store != NULL)              ? "the store"
                     : (config->server_pins_path != NULL) ? config->server_pins_path
                                                          : "the pins of this run");
            refuse(fd, CHORUS_V2_REFUSED_HANDSHAKE_FAILED, detail);
            tell_refusal(state, "pin-not-persisted", detail);
        }
        chorus_noise_handshake_clear(&hs);
        return (verdict == CHORUS_PIN_CHANGED) ? HANDSHAKE_KEY_CHANGED : HANDSHAKE_REFUSED;
    }
    if (verdict == CHORUS_PIN_ADOPTED) {
        char detail[CHORUS_SESSION_ID_MAX + 64];
        snprintf(detail, sizeof(detail), "server pinned id=%s key=%s", server_id, offered_fp);
        state->out->servers_pinned++;
        tell(state, "server-pinned", detail);
    }

    /* -> s, se with this endpoint's id. */
    size_t own_len = strlen(state->endpoint_id);
    id_payload[0] = (uint8_t)own_len;
    memcpy(id_payload + 1, state->endpoint_id, own_len);
    status =
        chorus_noise_write_message(&hs, id_payload, own_len + 1, noise, sizeof(noise), &noise_len);
    if (status == CHORUS_NOISE_OK) {
        status = chorus_noise_split(&hs, transport);
    }
    if (status != CHORUS_NOISE_OK) {
        chorus_noise_handshake_clear(&hs);
        tell_refusal(state, "handshake-failed", chorus_noise_status_name(status));
        return HANDSHAKE_REFUSED;
    }
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_HANDSHAKE_FINISH;
    m.as.handshake_finish.noise.data = noise;
    m.as.handshake_finish.noise.len = noise_len;
    if (send_message(fd, &m) != 0) {
        chorus_noise_transport_clear(transport);
        return HANDSHAKE_OUTAGE;
    }
    state->out->handshakes++;
    return HANDSHAKE_DONE;
}

/* --- inside the session ----------------------------------------------------- */

/* Seal whole frames into one record and send it. */
static int send_sealed(session_state_t *state, int fd, chorus_noise_cipher_t *cipher,
                       const uint8_t *frames, size_t len)
{
    static uint8_t record[CHORUS_SESSION_SEND_BUFFER];
    size_t written = 0;
    if (chorus_noise_seal_record(cipher, frames, len, record, sizeof(record), &written) !=
        CHORUS_NOISE_OK) {
        return -1;
    }
    if (send_all(fd, record, written) != 0) {
        return -1;
    }
    state->out->records_sent++;
    return 0;
}

/* The first record: hello, then capabilities. */
static int send_greeting(session_state_t *state, int fd, chorus_noise_cipher_t *cipher)
{
    uint8_t frames[512];
    size_t at = 0;
    size_t len = 0;
    chorus_v2_message_t m;
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_HELLO;
    m.as.hello.protocol_version = CHORUS_V2_PROTOCOL_VERSION;
    /* And `voice` when the class has a microphone (chorus/session.h). */
    m.as.hello.roles = CHORUS_V2_ROLE_PLAYER | chorus_session_voice_roles(state->config->voice);
    /* Named after adoption, so the name is empty (docs/protocol.md). */
    m.as.hello.software.data = (const uint8_t *)CHORUS_SESSION_SOFTWARE;
    m.as.hello.software.len = strlen(CHORUS_SESSION_SOFTWARE);
    if (chorus_v2_encode(&m, frames, sizeof(frames), &len, NULL) != CHORUS_ENCODE_OK) {
        return -1;
    }
    at += len;
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_CAPABILITIES;
    /* PCM, and FLAC and Opus through firmware/src/codec.c (Opus in mapping
     * family 0, one or two channels, as max_channels says). */
    m.as.capabilities.codecs = CHORUS_V2_CODEC_BIT(CHORUS_V2_CODEC_PCM) |
                               CHORUS_V2_CODEC_BIT(CHORUS_V2_CODEC_FLAC) |
                               CHORUS_V2_CODEC_BIT(CHORUS_V2_CODEC_OPUS);
    m.as.capabilities.sample_formats =
        (uint8_t)((1u << (CHORUS_FMT_PCM_S16LE - 1)) | (1u << (CHORUS_FMT_PCM_S24LE - 1)));
    m.as.capabilities.max_channels = 2;
    m.as.capabilities.rate_count = 2;
    m.as.capabilities.sample_rates_hz[0] = 44100;
    m.as.capabilities.sample_rates_hz[1] = 48000;
    m.as.capabilities.buffer_ms = CHORUS_SESSION_BUFFER_MS;
    m.as.capabilities.intrinsic_latency_ns = CHORUS_SESSION_INTRINSIC_LATENCY_NS;
    /* Goal 14: with an update unit this endpoint takes a firmware image in
     * its session; without one it never claims to, and is never offered. */
    if (state->config->ota != NULL) {
        m.as.capabilities.features |= CHORUS_V2_FEATURE_OTA;
    }
    if (chorus_v2_encode(&m, frames + at, sizeof(frames) - at, &len, NULL) != CHORUS_ENCODE_OK) {
        return -1;
    }
    at += len;
    return send_sealed(state, fd, cipher, frames, at);
}

/* --- the voice path (chorus/session.h, docs/protocol.md "The voice role") ---- */

void chorus_session_voice_init(chorus_session_voice_t *voice, const chorus_controls_t *controls)
{
    memset(voice, 0, sizeof(*voice));
    voice->controls = controls;
    voice->reported = CHORUS_SESSION_VOICE_NOT_REPORTED;
}

uint16_t chorus_session_voice_roles(const chorus_session_voice_t *voice)
{
    if (voice == NULL || voice->controls == NULL || voice->controls->profile == NULL ||
        !voice->controls->profile->has_microphone) {
        return 0;
    }
    return CHORUS_V2_ROLE_VOICE;
}

void chorus_session_voice_begin(chorus_session_voice_t *voice)
{
    voice->uplink = 0;
    voice->listening = 0;
    voice->reported = CHORUS_SESSION_VOICE_NOT_REPORTED;
    voice->streaming = 0;
    voice->next_sequence = 0;
}

void chorus_session_voice_control(chorus_session_voice_t *voice,
                                  const chorus_v2_voice_control_t *control)
{
    if (chorus_session_voice_roles(voice) == 0) {
        return;
    }
    voice->uplink = control->uplink ? 1 : 0;
    voice->listening = control->listening ? 1 : 0;
}

int chorus_session_voice_listening(const chorus_session_voice_t *voice)
{
    return chorus_session_voice_roles(voice) != 0 && voice->listening;
}

size_t chorus_session_voice_report(chorus_session_voice_t *voice, uint8_t *out, size_t out_len)
{
    if (chorus_session_voice_roles(voice) == 0) {
        return 0;
    }
    uint8_t gate = chorus_controls_mic_live(voice->controls) ? CHORUS_V2_MIC_GATE_LIVE
                                                             : CHORUS_V2_MIC_GATE_MUTED;
    if (gate == voice->reported) {
        return 0;
    }
    chorus_v2_message_t m;
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_MIC_STATE;
    m.as.mic_state.gate = gate;
    size_t len = 0;
    if (chorus_v2_encode(&m, out, out_len, &len, NULL) != CHORUS_ENCODE_OK) {
        return 0;
    }
    voice->reported = gate;
    voice->reports_sent++;
    if (gate == CHORUS_V2_MIC_GATE_MUTED) {
        /* The next chunk, after a later `live`, starts a new run. */
        voice->streaming = 0;
    }
    return len;
}

size_t chorus_session_voice_capture(chorus_session_voice_t *voice, const int16_t *samples,
                                    size_t count, uint64_t captured_ns, int offset_known,
                                    int64_t offset_ns, uint8_t *out, size_t out_len)
{
    if (count == 0) {
        return 0;
    }
    if (count > CHORUS_SESSION_VOICE_MAX_CAPTURE) {
        voice->refused_captures++;
        voice->samples_withheld += count;
        voice->streaming = 0;
        return 0;
    }
    /* The server's request, the server knowing the gate is live, and a
     * timestamp that is not a guess. The gate itself is asked below, per
     * chunk, by the one function that hands samples on. */
    if (chorus_session_voice_roles(voice) == 0 || !voice->uplink ||
        voice->reported != CHORUS_V2_MIC_GATE_LIVE || !offset_known) {
        voice->samples_withheld += count;
        voice->streaming = 0;
        return 0;
    }
    size_t at = 0;
    size_t done = 0;
    while (done < count) {
        size_t n = count - done;
        if (n > CHORUS_V2_MIC_MAX_SAMPLES) {
            n = CHORUS_V2_MIC_MAX_SAMPLES;
        }
        /* THE gate: what is encoded below is `passed`, which only
         * chorus_controls_mic_pass fills. Closed, it copies nothing. */
        size_t passed = chorus_controls_mic_pass(voice->controls, samples + done, n, voice->passed);
        if (passed == 0) {
            voice->samples_withheld += count - done;
            voice->streaming = 0;
            break;
        }
        for (size_t i = 0; i < passed; i++) {
            uint16_t u = (uint16_t)voice->passed[i];
            voice->wire[2 * i] = (uint8_t)(u & 0xFFu);
            voice->wire[2 * i + 1] = (uint8_t)(u >> 8);
        }
        if (!voice->streaming) {
            voice->next_sequence = 0;
        }
        chorus_v2_message_t m;
        memset(&m, 0, sizeof(m));
        m.type = CHORUS_V2_MIC_AUDIO;
        m.as.mic_audio.format = CHORUS_V2_MIC_FORMAT_PCM_S16LE_16K_MONO;
        m.as.mic_audio.sequence = voice->next_sequence;
        /* The capture instant on the server timeline: the endpoint's
         * monotonic stamp of this chunk's first sample, through the offset. */
        uint64_t local_ns =
            captured_ns + (uint64_t)done * 1000000000ull / CHORUS_V2_MIC_SAMPLE_RATE_HZ;
        m.as.mic_audio.timestamp_ns = (uint64_t)((int64_t)local_ns + offset_ns);
        m.as.mic_audio.data.data = voice->wire;
        m.as.mic_audio.data.len = passed * CHORUS_V2_MIC_BYTES_PER_SAMPLE;
        size_t len = 0;
        if (chorus_v2_encode(&m, out + at, out_len - at, &len, NULL) != CHORUS_ENCODE_OK) {
            /* No room for a whole frame: the rest is lost, and the next
             * chunk says so by starting again at 0. */
            voice->samples_withheld += count - done;
            voice->streaming = 0;
            break;
        }
        at += len;
        done += passed;
        voice->streaming = 1;
        voice->next_sequence++;
        voice->chunks_sent++;
        voice->samples_sent += passed;
    }
    return at;
}

/* Tell the server the gate when it is not what it was last told. */
static int send_voice_report(session_state_t *state, int fd, chorus_noise_cipher_t *cipher)
{
    chorus_session_voice_t *voice = state->config->voice;
    if (voice == NULL) {
        return 0;
    }
    uint8_t frame[CHORUS_FRAME_HEADER_LEN + 8];
    size_t len = chorus_session_voice_report(voice, frame, sizeof(frame));
    if (len == 0) {
        return 0;
    }
    if (send_sealed(state, fd, cipher, frame, len) != 0) {
        return -1;
    }
    publish_detail(state, "mic-state",
                   voice->reported == CHORUS_V2_MIC_GATE_LIVE ? "gate=live" : "gate=muted");
    return 0;
}

/* Samples per ask of the capture source: the wire's nominal 20 ms chunk, so
 * one ask is one mic_audio in one record that fits the send buffer. And the
 * most asks in one pass of the session's loop, so a source that always has
 * more cannot starve the receive side. ASSUMED, like the chunk's length. */
#define CHORUS_SESSION_MIC_PULL_SAMPLES 320u
#define CHORUS_SESSION_MIC_PULLS_PER_PASS 16
#define CHORUS_SESSION_MIC_FRAME_BYTES                                                             \
    (CHORUS_FRAME_HEADER_LEN + 13u +                                                               \
     CHORUS_SESSION_MIC_PULL_SAMPLES * CHORUS_V2_MIC_BYTES_PER_SAMPLE)
/* The record adds its own frame header and the AEAD tag (16 bytes). */
_Static_assert(CHORUS_SESSION_MIC_FRAME_BYTES + CHORUS_FRAME_HEADER_LEN + 16u <=
                   CHORUS_SESSION_SEND_BUFFER,
               "one captured chunk fits one record of the send buffer");

/* Ask the capture source and send what the voice path lets out. The report
 * goes first, so a `live` precedes the audio it allows and a `muted` follows
 * the last audio sent (docs/protocol.md, "0x3B mic state"). */
static int pump_voice(session_state_t *state, int fd, chorus_noise_cipher_t *cipher)
{
    const chorus_session_config_t *config = state->config;
    if (config->voice == NULL) {
        return 0;
    }
    if (send_voice_report(state, fd, cipher) != 0) {
        return -1;
    }
    if (config->mic_capture == NULL) {
        return 0;
    }
    static int16_t captured[CHORUS_SESSION_MIC_PULL_SAMPLES];
    static uint8_t frames[CHORUS_SESSION_MIC_FRAME_BYTES];
    for (int pull = 0; pull < CHORUS_SESSION_MIC_PULLS_PER_PASS; pull++) {
        uint64_t captured_ns = 0;
        size_t got = config->mic_capture(config->mic_capture_ctx, captured,
                                         CHORUS_SESSION_MIC_PULL_SAMPLES, &captured_ns);
        if (got == 0) {
            break;
        }
        if (got > CHORUS_SESSION_MIC_PULL_SAMPLES) {
            got = CHORUS_SESSION_MIC_PULL_SAMPLES;
        }
        size_t len = chorus_session_voice_capture(
            config->voice, captured, got, captured_ns, state->telemetry.offset_known,
            state->telemetry.offset_ns, frames, sizeof(frames));
        if (len != 0 && send_sealed(state, fd, cipher, frames, len) != 0) {
            return -1;
        }
    }
    return 0;
}

/* --- the firmware update (goal 14, chorus/ota.h) ----------------------------
 *
 * The session is the update's transport and its self-test, and nothing more:
 * it hands offers and chunks to the unit, sends the statuses the unit raises,
 * tells it when the server was reached, passes it the time, and ends the run
 * when it reboots. Every decision is the unit's. */

/* Send every status the unit has waiting. */
static int send_ota_statuses(session_state_t *state, int fd, chorus_noise_cipher_t *cipher)
{
    chorus_ota_t *ota = state->config->ota;
    chorus_ota_status_t status;
    while (ota != NULL && chorus_ota_take_status(ota, &status)) {
        chorus_v2_message_t m;
        memset(&m, 0, sizeof(m));
        m.type = CHORUS_V2_FIRMWARE_STATUS;
        m.as.firmware_status.transfer = status.transfer;
        m.as.firmware_status.state = status.state;
        m.as.firmware_status.reason = status.reason;
        m.as.firmware_status.received = status.received;
        m.as.firmware_status.version.data = (const uint8_t *)status.version;
        m.as.firmware_status.version.len = strlen(status.version);
        m.as.firmware_status.board.data = (const uint8_t *)status.board;
        m.as.firmware_status.board.len = strlen(status.board);
        m.as.firmware_status.slot = status.slot;
        m.as.firmware_status.image_version.data = (const uint8_t *)status.image_version;
        m.as.firmware_status.image_version.len = strlen(status.image_version);
        uint8_t frame[256];
        size_t len = 0;
        if (chorus_v2_encode(&m, frame, sizeof(frame), &len, NULL) != CHORUS_ENCODE_OK) {
            /* A version or board that is not UTF-8 cannot be sent; the
             * session carries on without this status. */
            continue;
        }
        if (send_sealed(state, fd, cipher, frame, len) != 0) {
            return -1;
        }
        char detail[200];
        snprintf(detail, sizeof(detail), "state=%s reason=%s transfer=%lu received=%lu slot=%u",
                 chorus_v2_enum_name(CHORUS_V2_ENUM_FIRMWARE_STATE, status.state),
                 chorus_v2_enum_name(CHORUS_V2_ENUM_FIRMWARE_REASON, status.reason),
                 (unsigned long)status.transfer, (unsigned long)status.received,
                 (unsigned)status.slot);
        publish_detail(state, "firmware-status", detail);
    }
    return 0;
}

/* A text field into the unit's fixed buffer. The decoder held it to
 * CHORUS_V2_FIRMWARE_MAX_TEXT, which the buffer fits with its terminator. */
static void ota_text(char *out, const chorus_v2_bytes_t *text)
{
    size_t n = (text->len < CHORUS_OTA_TEXT_MAX - 1) ? text->len : CHORUS_OTA_TEXT_MAX - 1;
    memcpy(out, text->data, n);
    out[n] = '\0';
}

/* Send one time-sync request with t0 stamped and the other three zero, which
 * is what docs/protocol.md says a client sends. */
static int send_time_sync_request(session_state_t *state, int fd, chorus_noise_cipher_t *cipher,
                                  uint64_t t0_ns)
{
    chorus_time_sync_t request;
    memset(&request, 0, sizeof(request));
    request.t0_ns = t0_ns;
    uint8_t frame[CHORUS_FRAME_HEADER_LEN + CHORUS_TIME_SYNC_PAYLOAD_LEN];
    size_t written = 0;
    if (chorus_encode_time_sync(&request, frame, sizeof(frame), &written) != CHORUS_ENCODE_OK) {
        return -1;
    }
    return send_sealed(state, fd, cipher, frame, written);
}

void chorus_session_health_unknown(chorus_session_health_t *health)
{
    health->link = 0;
    health->rssi_dbm = INT8_MIN;
    health->temperature_centi_c = INT16_MIN;
    health->heap_free_bytes = CHORUS_V2_TELEMETRY_HEAP_UNKNOWN;
    health->heap_min_free_bytes = CHORUS_V2_TELEMETRY_HEAP_UNKNOWN;
}

/* Where the playout path's two counters stood when this session began:
 * telemetry's `underruns` and `resyncs` are "since the session began"
 * (docs/protocol.md), and the playout path counts since boot. */
static void telemetry_baseline(session_state_t *state)
{
    state->underruns_at_session = 0;
    state->resyncs_at_session = 0;
    if (state->config->playout != NULL) {
        chorus_playout_stats_t st;
        chorus_playout_stats(state->config->playout, &st);
        state->underruns_at_session = st.underruns;
        state->resyncs_at_session = st.hard_resyncs;
    }
}

/* The endpoint's periodic report (docs/telemetry.md says which field has which
 * source). What it does not know (a playout error before the loop has formed
 * one; the link, the radio, a temperature and the heap where the board's
 * `health` seam does not say) it says it does not know, rather than reporting
 * zero. The four playout figures have no "unknown" on the wire: an endpoint
 * with no playout path (the host session program) reports them as 0. */
static void fill_telemetry(session_state_t *state, chorus_v2_telemetry_t *t)
{
    t->taken_ns = chorus_monotonic_now_ns();
    t->sync_error_ns = INT64_MIN;
    if (state->config->playout != NULL) {
        chorus_playout_stats_t st;
        chorus_playout_stats(state->config->playout, &st);
        if (st.error_known) {
            /* The last error the playout loop formed from DMA-consumed frames
             * (firmware/src/playout.c): this endpoint's own view of its playout
             * against the timeline, not a measured inter-device error. */
            t->sync_error_ns = (int64_t)st.last_error_ns;
        }
        /* The jitter buffer: frames queued ahead of the writer, as time at
         * the stream's rate. Not the FIFO after the writer. */
        uint32_t rate_hz = state->config->playout->config.rate_hz;
        if (rate_hz != 0) {
            uint64_t fill_us = (uint64_t)st.queued_frames * 1000000ull / rate_hz;
            t->buffer_fill_us = (fill_us > UINT32_MAX) ? UINT32_MAX : (uint32_t)fill_us;
        }
        t->underruns = st.underruns - state->underruns_at_session;
        t->resyncs = st.hard_resyncs - state->resyncs_at_session;
        /* The rate correction in force, ppm to ppb, rounded half away from
         * zero. The servo clamps it to a few hundred ppm, far inside i32. */
        double ppb = st.correction_ppm * 1000.0;
        t->correction_ppb = (int32_t)(ppb >= 0.0 ? ppb + 0.5 : ppb - 0.5);
    }
    chorus_session_health_t health;
    chorus_session_health_unknown(&health);
    if (state->config->health != NULL) {
        state->config->health(state->config->health_ctx, &health);
    }
    t->link = (health.link <= 2u) ? health.link : 0u;
    /* A signal strength is a wireless link's: anything else reports none. */
    t->rssi_dbm = (t->link == 2u) ? health.rssi_dbm : INT8_MIN;
    t->temperature_centi_c = health.temperature_centi_c;
    t->heap_free_bytes = health.heap_free_bytes;
    t->heap_min_free_bytes = health.heap_min_free_bytes;
}

static int send_telemetry(session_state_t *state, int fd, chorus_noise_cipher_t *cipher)
{
    chorus_v2_message_t m;
    memset(&m, 0, sizeof(m));
    m.type = CHORUS_V2_TELEMETRY;
    fill_telemetry(state, &m.as.telemetry);
    uint8_t frame[64];
    size_t len = 0;
    if (chorus_v2_encode(&m, frame, sizeof(frame), &len, NULL) != CHORUS_ENCODE_OK) {
        return -1;
    }
    return send_sealed(state, fd, cipher, frame, len);
}

/* The most bytes one coded_chunk decodes to on this endpoint: an Opus packet
 * of 120 ms (5760 frames, more than FLAC's streamable-subset block of 4608 at
 * up to 48 kHz, RFC 9639 section 7) in two channels of pcm_s24le, the most
 * this endpoint's capabilities list. */
#define CHORUS_SESSION_DECODE_BYTES ((size_t)CHORUS_CODEC_OPUS_MAX_FRAMES * 2u * 3u)

typedef struct {
    int announced;
    chorus_v2_stream_format_t format;
    /* A FLAC or Opus stream's decoder, opened from its stream_format, and the
     * codec setup it was opened from (the frame it arrived in is gone). */
    chorus_decoder_t *decoder;
    uint8_t codec_config[64];
    uint64_t output_delay_ns;
    int exchange_outstanding;
    uint64_t pending_t0_ns;
    uint64_t next_exchange_ns;
    chorus_offset_filter_t *filter;
} stream_state_t;

/* One decoded frame from inside a record. Returns 0 to carry on, or -1 with
 * `why` set when the session has to end. */
static int handle_inner(session_state_t *state, stream_state_t *stream,
                        const chorus_v2_frame_t *frame, const char **why)
{
    const chorus_session_config_t *config = state->config;
    switch (frame->message_type) {
    case CHORUS_V2_AUDIO_CHUNK: {
        const chorus_audio_chunk_t *chunk = &frame->message.as.audio_chunk;
        /* Every chunk of a PCM stream agrees with the announcement's rate,
         * channel count and format; a disagreement is a framing error. */
        if (stream->announced && (stream->format.codec != CHORUS_V2_CODEC_PCM ||
                                  chunk->sample_rate_hz != stream->format.sample_rate_hz ||
                                  chunk->channels != stream->format.channels ||
                                  chunk->sample_format != stream->format.sample_format)) {
            *why = "chunk-disagrees-with-stream-format";
            return -1;
        }
        size_t sample_bytes = chorus_sample_format_bytes(chunk->sample_format);
        size_t frame_bytes = (size_t)chunk->channels * sample_bytes;
        size_t frames = (frame_bytes == 0) ? 0 : chunk->audio_data_len / frame_bytes;
        /* Counted as received; what plays is what the playout path's DMA
         * consumes (audit A-9, goal 8). */
        state->telemetry.chunks_received++;
        state->telemetry.frames_received += frames;
        if (config->playout != NULL) {
            (void)chorus_playout_offer(config->playout, chunk->timestamp_ns, chunk->sequence,
                                       chunk->sample_format, chunk->channels, chunk->sample_rate_hz,
                                       chunk->audio_data, (uint32_t)frames);
        }
        state->telemetry.last_sequence = chunk->sequence;
        state->telemetry.have_sequence = 1;
        if (state->telemetry.audio == CHORUS_AUDIO_IDLE) {
            state->telemetry.audio = CHORUS_AUDIO_RUNNING;
        }
        return 0;
    }
    case CHORUS_V2_TIME_SYNC: {
        if (!stream->exchange_outstanding) {
            return 0;
        }
        chorus_time_sync_t exchange = frame->message.as.time_sync;
        /* t3 is the endpoint's own receive stamp on the endpoint's clock. The
         * server cannot know it and one that invented it would be handing us
         * a round trip it made up. */
        exchange.t3_ns = chorus_monotonic_now_ns();
        if (exchange.t0_ns == stream->pending_t0_ns) {
            uint64_t rtt = chorus_time_sync_rtt_ns(&exchange);
            int64_t offset = chorus_time_sync_offset_ns(&exchange);
            double filtered = chorus_offset_filter_push(stream->filter, (double)exchange.t3_ns,
                                                        (double)rtt, (double)offset);
            const chorus_sample_t *selected = chorus_offset_filter_selected(stream->filter);
            state->telemetry.offset_known = 1;
            state->telemetry.offset_ns = (int64_t)filtered;
            state->telemetry.round_trip_ns = (selected == NULL) ? rtt : (uint64_t)selected->rtt_ns;
            /* Half the round trip of the sample the offset came FROM, which
             * RFC 5905 section 4 makes the bound on that offset. */
            state->telemetry.bound_ns = state->telemetry.round_trip_ns / 2;
            state->telemetry.exchanges++;
            if (config->playout != NULL) {
                /* The loop forms its error from this offset (playout.h). */
                chorus_playout_set_offset(config->playout, filtered, exchange.t3_ns);
            }
            stream->exchange_outstanding = 0;
            stream->next_exchange_ns =
                chorus_monotonic_now_ns() + (uint64_t)config->sync_interval_ms * 1000000ull;
        }
        return 0;
    }
    case CHORUS_V2_STREAM_FORMAT: {
        const chorus_v2_stream_format_t *f = &frame->message.as.stream_format;
        stream->format = *f;
        stream->format.codec_config.data = NULL;
        stream->announced = 1;
        if (config->playout != NULL) {
            /* A new stream starts from an empty buffer and a fresh loop, and
             * the sound chain (goal 12) from this stream's channel map. */
            chorus_playout_reset_stream(config->playout);
            uint8_t map[CHORUS_MAX_CHANNELS];
            size_t n = (f->channels < CHORUS_MAX_CHANNELS) ? f->channels : CHORUS_MAX_CHANNELS;
            memcpy(map, f->channel_map, n);
            chorus_playout_set_stream_layout(config->playout, (uint32_t)n, map);
        }
        chorus_codec_close(stream->decoder);
        stream->decoder = NULL;
        if (f->codec != CHORUS_V2_CODEC_PCM) {
            /* FLAC or Opus: the decoder is opened from this announcement
             * (firmware/include/chorus/codec.h). A stream it cannot decode is
             * one this endpoint cannot play, and it says so by name. */
            if (f->codec_config.len > sizeof(stream->codec_config)) {
                *why = "codec-setup-too-long";
                return -1;
            }
            memcpy(stream->codec_config, f->codec_config.data, f->codec_config.len);
            chorus_codec_stream_t setup = {f->codec,
                                           f->sample_format,
                                           f->sample_rate_hz,
                                           (uint8_t)f->channels,
                                           stream->codec_config,
                                           f->codec_config.len};
            char detail[160];
            if (chorus_codec_open(&stream->decoder, &setup, detail, sizeof(detail)) !=
                CHORUS_CODEC_OK) {
                *why = "codec-not-decodable";
                return -1;
            }
        }
        publish(state, "stream-format");
        return 0;
    }
    case CHORUS_V2_CODED_CHUNK: {
        /* One FLAC frame or Opus packet, decoded through the seam into the
         * same accounting and the same playout path a PCM chunk gets. */
        const chorus_v2_coded_chunk_t *chunk = &frame->message.as.coded_chunk;
        if (!stream->announced || stream->decoder == NULL) {
            *why = "coded-chunk-without-a-coded-stream-format";
            return -1;
        }
        static uint8_t pcm[CHORUS_SESSION_DECODE_BYTES];
        uint32_t got = 0;
        char detail[160];
        if (chorus_codec_decode(stream->decoder, chunk->data.data, chunk->data.len, chunk->frames,
                                pcm, sizeof(pcm), &got, detail,
                                sizeof(detail)) != CHORUS_CODEC_OK) {
            /* One bad frame or packet is one lost chunk, as a malformed PCM
             * chunk is; the decoder takes the next. */
            publish(state, "coded-chunk-refused");
            return 0;
        }
        state->telemetry.chunks_received++;
        state->telemetry.frames_received += got;
        if (config->playout != NULL) {
            (void)chorus_playout_offer(
                config->playout, chunk->timestamp_ns, chunk->sequence, stream->format.sample_format,
                (uint16_t)stream->format.channels, stream->format.sample_rate_hz, pcm, got);
        }
        state->telemetry.last_sequence = chunk->sequence;
        state->telemetry.have_sequence = 1;
        if (state->telemetry.audio == CHORUS_AUDIO_IDLE) {
            state->telemetry.audio = CHORUS_AUDIO_RUNNING;
        }
        return 0;
    }
    case CHORUS_V2_OUTPUT_DELAY:
        stream->output_delay_ns = frame->message.as.output_delay.delay_ns;
        return 0;
    case CHORUS_V2_ROOM_VOLUME:
        /* The room's gain and limit, enforced where the frames are written
         * (chorus/volume.h, ADR 0074): the decoder has already rejected a
         * value out of range, and the playout path clamps a gain above the
         * limit or the ceiling. It travels only inside a record, like every
         * frame here. */
        if (config->playout != NULL) {
            const chorus_v2_room_volume_t *rv = &frame->message.as.room_volume;
            chorus_playout_set_room_volume(config->playout, rv->gain, rv->limit, rv->ramp_ms);
        }
        return 0;
    case CHORUS_V2_SOUND: {
        /* The room's sound (goal 12): held to its ranges by the decoder,
         * kept as the last one received, and handed on. The playout path's
         * sound chain is configured from it (chorus/endpoint_dsp.h). */
        const chorus_v2_sound_t *sound = &frame->message.as.sound;
        chorus_session_keep_sound(state->out, sound);
        if (config->playout != NULL) {
            /* Into the playout path's sound chain, from the next frame
             * written (chorus/endpoint_dsp.h). */
            chorus_playout_set_sound(config->playout, sound);
        }
        if (config->on_sound != NULL) {
            config->on_sound(config->sound_ctx, sound);
        }
        char detail[160];
        snprintf(detail, sizeof(detail),
                 "bass_db=%d treble_db=%d flags=0x%02x role=%u sub_present=%u crossover_hz=%u "
                 "sub_level_cdb=%d eq_count=%u",
                 sound->bass_db, sound->treble_db, sound->flags, sound->role, sound->sub_present,
                 sound->crossover_hz, sound->sub_level_cdb, sound->eq_count);
        publish_detail(state, "sound", detail);
        return 0;
    }
    case CHORUS_V2_FIRMWARE_OFFER: {
        if (config->ota == NULL) {
            /* No update unit: this endpoint never set the `ota` feature. */
            return 0;
        }
        const chorus_v2_firmware_offer_t *wire = &frame->message.as.firmware_offer;
        chorus_ota_offer_t offer;
        memset(&offer, 0, sizeof(offer));
        offer.transfer = wire->transfer;
        offer.size = wire->size;
        memcpy(offer.sha256, wire->sha256, sizeof(offer.sha256));
        offer.chunk_bytes = wire->chunk_bytes;
        ota_text(offer.version, &wire->version);
        ota_text(offer.board, &wire->board);
        chorus_ota_offer(config->ota, &offer, chorus_monotonic_now_ns());
        return 0;
    }
    case CHORUS_V2_FIRMWARE_CHUNK: {
        if (config->ota == NULL) {
            return 0;
        }
        const chorus_v2_firmware_chunk_t *chunk = &frame->message.as.firmware_chunk;
        chorus_ota_chunk(config->ota, chunk->transfer, chunk->offset, chunk->data.data,
                         chunk->data.len, chorus_monotonic_now_ns());
        return 0;
    }
    case CHORUS_V2_VOICE_CONTROL: {
        /* The server's request and the room's listening state. A request
         * only: the gate is the endpoint's (chorus/session.h). An endpoint
         * that did not declare `voice` steps over it. */
        if (chorus_session_voice_roles(config->voice) == 0) {
            return 0;
        }
        const chorus_v2_voice_control_t *vc = &frame->message.as.voice_control;
        chorus_session_voice_control(config->voice, vc);
        char detail[48];
        snprintf(detail, sizeof(detail), "uplink=%u listening=%u", vc->uplink ? 1u : 0u,
                 vc->listening ? 1u : 0u);
        publish_detail(state, "voice-control", detail);
        return 0;
    }
    case CHORUS_V2_STREAM_END:
        publish(state, "stream-end");
        return 0;
    case CHORUS_V2_SESSION_REFUSED:
        surface_refusal(state, &frame->message.as.session_refused);
        *why = "refused-inside-the-session";
        return -1;
    default:
        /* The server's hello, and any role message this endpoint did not
         * declare, are stepped over: a peer ignores messages of a role it
         * did not declare (docs/protocol.md, "The four roles"). */
        return 0;
    }
}

/* Open one record and act on every frame in it. Returns 0, or -1 with `why`
 * set: a record that fails to decrypt, ends inside a frame, or carries a frame
 * that travels in the clear ends the session, because nothing after it can be
 * trusted to be aligned or authentic. */
static int take_record(session_state_t *state, stream_state_t *stream,
                       chorus_noise_cipher_t *receive, uint8_t *ciphertext, size_t len,
                       const char **why)
{
    /* Opened in place (see CHORUS_SESSION_BUFFER): the plaintext overwrites
     * the ciphertext it came from, which nothing reads again. */
    uint8_t *plain = ciphertext;
    size_t plain_len = 0;
    if (chorus_noise_open_record(receive, ciphertext, len, plain, len, &plain_len) !=
        CHORUS_NOISE_OK) {
        *why = "record-did-not-decrypt";
        return -1;
    }
    state->out->records_received++;
    if (state->config->ota != NULL) {
        /* The server opened this session and its record opened here: the
         * handshake, the adoption and the greeting all held. That is the new
         * image's self-test (chorus/ota.h rule 3); the unit decides what it
         * is worth. */
        chorus_ota_session_healthy(state->config->ota, chorus_monotonic_now_ns());
    }
    size_t at = 0;
    while (at < plain_len) {
        chorus_v2_frame_t frame = chorus_v2_decode_frame(plain + at, plain_len - at);
        if (frame.consumed == 0) {
            *why = "record-ends-inside-a-frame";
            return -1;
        }
        at += frame.consumed;
        switch (frame.outcome) {
        case CHORUS_FRAME_DECODED:
            if (chorus_v2_type_is_plaintext(frame.message_type)) {
                *why = (frame.message_type == CHORUS_V2_SESSION_REFUSED)
                           ? NULL
                           : "clear-frame-inside-a-record";
                if (*why != NULL) {
                    return -1;
                }
            }
            if (handle_inner(state, stream, &frame, why) != 0) {
                return -1;
            }
            break;
        case CHORUS_FRAME_SKIPPED_UNKNOWN_TYPE:
            /* AC-7 and rule 3: inside a record the boundaries are known and
             * authenticated, so an unassigned type is stepped over. */
            state->telemetry.skipped_frames++;
            break;
        default:
            /* One frame, not the session. */
            state->out->rejected_frames++;
            break;
        }
    }
    return 0;
}

void chorus_session_keep_sound(chorus_session_result_t *result, const chorus_v2_sound_t *sound)
{
    result->sound = *sound;
    result->have_sound = 1;
    result->sounds_received++;
}

int chorus_session_last_sound(const chorus_session_result_t *result, chorus_v2_sound_t *out)
{
    if (!result->have_sound) {
        return 0;
    }
    *out = result->sound;
    return 1;
}

/* One more attempt that opened no session, for whatever reason: decide where
 * the next one goes (chorus/dial.h), asking discovery when that says to.
 * Returns 1 when discovery named another address, which is dialled at once:
 * looking for it was the pause. */
static int missed(session_state_t *state, int key_changed)
{
    const chorus_session_config_t *config = state->config;
    chorus_dial_t *dial = &state->dial;
    char before[CHORUS_DIAL_ADDRESS_MAX];
    memcpy(before, dial->at, sizeof(before));
    int look = chorus_dial_missed(dial, key_changed);
    if (look && config->relocate != NULL) {
        char offered[CHORUS_SESSION_ADDRESS_MAX];
        char host[CHORUS_SESSION_ADDRESS_MAX];
        char port[16];
        const char *avoid = (dial->avoid[0] == '\0') ? NULL : dial->avoid;
        if (config->relocate(config->relocate_ctx, avoid, offered, sizeof(offered)) == 1 &&
            split_address(offered, host, sizeof(host), port, sizeof(port)) == 0) {
            chorus_dial_offered(dial, offered);
        }
    }
    if (strcmp(before, dial->at) == 0) {
        return 0;
    }
    char detail[CHORUS_DIAL_ADDRESS_MAX + 16];
    snprintf(detail, sizeof(detail), "server=%s", dial->at);
    tell(state, "server-relocated", detail);
    return look;
}

/* A session opened: the server sent its first record, which it does only for
 * an endpoint it has accepted. Its address is home from now on, in this run
 * and after the next boot. Written only when it differs from the one held; a
 * store that refuses is said, and is no reason to drop a session that is up. */
static void opened(session_state_t *state)
{
    chorus_dial_opened(&state->dial);
    state->telemetry.refusal[0] = '\0';
    if (state->config->store != NULL &&
        chorus_identity_server_save(state->config->store, state->dial.at) != 0) {
        tell(state, "server-address-not-kept", state->dial.at);
    }
}

/* The pause after every attempt and every session that ended. Doubling,
 * capped: never zero, never unbounded, and there is no attempt counter that
 * can run out. */
static void pause_and_double(const chorus_session_config_t *config, uint32_t *backoff_ms)
{
    chorus_monotonic_sleep_ms(*backoff_ms);
    *backoff_ms =
        (*backoff_ms * 2 > config->max_backoff_ms) ? config->max_backoff_ms : *backoff_ms * 2;
}

int chorus_session_run(const chorus_session_config_t *config, chorus_session_result_t *out)
{
    memset(out, 0, sizeof(*out));
    chorus_telemetry_init(&out->telemetry);

    char host[CHORUS_SESSION_ADDRESS_MAX];
    char port[16];
    if (split_address(config->server, host, sizeof(host), port, sizeof(port)) != 0) {
        out->end = CHORUS_SESSION_ADDRESS_UNUSABLE;
        snprintf(out->detail, sizeof(out->detail),
                 "the server address '%s' is not host:port, so there is nothing to join",
                 config->server);
        return -1;
    }

    static session_state_t state;
    memset(&state, 0, sizeof(state));
    chorus_telemetry_init(&state.telemetry);
    state.config = config;
    state.out = out;
    chorus_dial_begin(&state.dial, config->server);
    /* The crypto library first: the id may be made from its random source. */
    if (chorus_noise_setup() != CHORUS_NOISE_OK) {
        out->end = CHORUS_SESSION_IDENTITY_UNUSABLE;
        snprintf(out->detail, sizeof(out->detail), "the crypto library did not start");
        return -1;
    }
    if (load_id(&state, out->detail, sizeof(out->detail)) != 0) {
        out->end = CHORUS_SESSION_IDENTITY_UNUSABLE;
        return -1;
    }
    if (!chorus_v2_is_utf8((const uint8_t *)state.endpoint_id, strlen(state.endpoint_id))) {
        out->end = CHORUS_SESSION_IDENTITY_UNUSABLE;
        snprintf(out->detail, sizeof(out->detail), "the endpoint id is not UTF-8");
        return -1;
    }
    if (load_identity(&state, out->detail, sizeof(out->detail)) != 0 ||
        load_pins(&state, out->detail, sizeof(out->detail)) != 0) {
        out->end = CHORUS_SESSION_IDENTITY_UNUSABLE;
        return -1;
    }

    state.log = NULL;
    if (config->event_log_path != NULL) {
        state.log = fopen(config->event_log_path, "w");
        if (state.log == NULL) {
            out->end = CHORUS_SESSION_LOG_UNWRITABLE;
            snprintf(out->detail, sizeof(out->detail), "%s could not be opened for writing",
                     config->event_log_path);
            return -1;
        }
    }

    static chorus_offset_filter_t filter;
    chorus_offset_filter_init(&filter, config->filter_window, config->smoothing_alpha);

    static uint8_t buffer[CHORUS_SESSION_BUFFER];
    receive_t rx = {buffer, sizeof(buffer), 0};

    uint64_t started_ns = chorus_monotonic_now_ns();
    uint64_t run_ns = (uint64_t)config->run_seconds * 1000000000ull;
    uint32_t backoff_ms = config->first_backoff_ms;
    uint64_t went_down_ns = 0;
    int have_been_up = 0;
    chorus_ota_t *ota = config->ota;

    {
        char detail[CHORUS_SESSION_ID_MAX + 96];
        snprintf(detail, sizeof(detail), "identity id=%s key=%s store=%s", state.endpoint_id,
                 out->key_fingerprint, identity_home(config));
        publish_detail(&state, "start", detail);
    }

    while (run_ns == 0 || chorus_monotonic_now_ns() - started_ns < run_ns) {
        if (ota != NULL) {
            /* An image on trial that never reaches a server still meets its
             * deadline: the clock is passed in here too, between attempts. */
            chorus_ota_tick(ota, chorus_monotonic_now_ns());
            if (chorus_ota_rebooting(ota)) {
                break;
            }
        }
        /* A server address set on the console since the last attempt
         * (audit A-13) applies from this attempt on. */
        char next[CHORUS_SESSION_ADDRESS_MAX];
        if (config->server_update != NULL &&
            config->server_update(config->server_update_ctx, next, sizeof(next)) == 1) {
            char detail[CHORUS_SESSION_ADDRESS_MAX + 64];
            if (split_address(next, host, sizeof(host), port, sizeof(port)) == 0) {
                chorus_dial_begin(&state.dial, next);
                backoff_ms = config->first_backoff_ms;
                snprintf(detail, sizeof(detail), "server=%s", next);
                publish_detail(&state, "server-changed", detail);
            } else {
                snprintf(detail, sizeof(detail), "'%s' is not host:port; kept the old one", next);
                publish_detail(&state, "server-refused", detail);
            }
        }
        state.telemetry.link = CHORUS_LINK_CONNECTING;
        state.telemetry.connect_attempts++;
        /* Every address `dial` holds splits: the first was checked above, one
         * from the console just now, one from discovery in missed(). */
        int fd = -1;
        if (split_address(state.dial.at, host, sizeof(host), port, sizeof(port)) == 0) {
            fd = connect_once(host, port,
                              (config->connect_timeout_ms == 0) ? CHORUS_SESSION_CONNECT_MS
                                                                : config->connect_timeout_ms);
        }
        if (fd < 0) {
            state.telemetry.link = CHORUS_LINK_DOWN;
            state.telemetry.audio = (state.telemetry.audio == CHORUS_AUDIO_STOPPED_ON_AMP_FAULT)
                                        ? state.telemetry.audio
                                        : CHORUS_AUDIO_IDLE;
            publish(&state, "connect-failed");
            /* The server may not be down but MOVED (a new address lease, a
             * new host), which is what discovery is asked after a few of
             * these. */
            if (!missed(&state, 0)) {
                pause_and_double(config, &backoff_ms);
            }
            continue;
        }

        rx.held = 0;
        static chorus_noise_transport_t transport;
        handshake_result_t shaken = handshake(&state, fd, &rx, &transport);
        if (shaken != HANDSHAKE_DONE) {
            close(fd);
            state.telemetry.link = CHORUS_LINK_DOWN;
            publish(&state, "link-down");
            if (have_been_up && went_down_ns == 0) {
                went_down_ns = chorus_monotonic_now_ns();
            }
            if (!missed(&state, shaken == HANDSHAKE_KEY_CHANGED)) {
                pause_and_double(config, &backoff_ms);
            }
            continue;
        }

        state.telemetry.link = CHORUS_LINK_UP;
        if (have_been_up) {
            state.telemetry.rejoins++;
            uint64_t outage = chorus_monotonic_now_ns() - went_down_ns;
            if (outage > out->longest_outage_ns) {
                out->longest_outage_ns = outage;
            }
        }
        have_been_up = 1;
        went_down_ns = 0;
        publish(&state, "link-up");
        /* The server has proved its pinned key and not yet said whether it
         * takes this endpoint: that is its first record, or a refusal. */
        int is_open = 0;
        const char *why = NULL;
        if (config->voice != NULL) {
            /* A new session: the uplink is off and the gate is not yet told. */
            chorus_session_voice_begin(config->voice);
        }
        if (send_greeting(&state, fd, &transport.send) != 0) {
            why = "greeting-not-sent";
        } else if (send_voice_report(&state, fd, &transport.send) != 0) {
            /* Once after capabilities, in every session of a voice endpoint. */
            why = "send-failed";
        } else if (ota != NULL) {
            /* Right after capabilities, on every session: what runs here and
             * how any transfer stands (docs/protocol.md, "Firmware update"). */
            chorus_ota_session_started(ota);
            if (send_ota_statuses(&state, fd, &transport.send) != 0) {
                why = "send-failed";
            } else {
                chorus_ota_reported(ota);
            }
        }

        uint64_t chunks_at_connect = state.telemetry.chunks_received;
        stream_state_t stream;
        memset(&stream, 0, sizeof(stream));
        stream.filter = &filter;
        stream.next_exchange_ns = chorus_monotonic_now_ns();
        uint64_t next_telemetry_ns = chorus_monotonic_now_ns();
        telemetry_baseline(&state);

        while (why == NULL) {
            uint64_t now_ns = chorus_monotonic_now_ns();
            if (run_ns != 0 && now_ns - started_ns >= run_ns) {
                break;
            }
            if (!stream.exchange_outstanding && now_ns >= stream.next_exchange_ns) {
                stream.pending_t0_ns = chorus_monotonic_now_ns();
                if (send_time_sync_request(&state, fd, &transport.send, stream.pending_t0_ns) !=
                    0) {
                    why = "send-failed";
                    break;
                }
                stream.exchange_outstanding = 1;
            }
            if (now_ns >= next_telemetry_ns) {
                if (send_telemetry(&state, fd, &transport.send) != 0) {
                    why = "send-failed";
                    break;
                }
                next_telemetry_ns = now_ns + CHORUS_SESSION_TELEMETRY_INTERVAL_NS;
            }

            int got = receive_some(fd, &rx);
            if (got == -1) {
                why = "peer-closed";
                break;
            }
            if (got == -2) {
                why = "read-failed";
                break;
            }

            /* Every frame on the stream is a record; during the session the
             * only other thing a server may send is a refusal. Anything else
             * is the end of the session. */
            size_t len;
            while (why == NULL && (len = whole_frame(&rx)) > 0) {
                uint8_t type = rx.buf[0];
                if (type == CHORUS_V2_SECURE_RECORD) {
                    if (take_record(&state, &stream, &transport.receive,
                                    rx.buf + CHORUS_FRAME_HEADER_LEN, len - CHORUS_FRAME_HEADER_LEN,
                                    &why) == 0 &&
                        !is_open) {
                        is_open = 1;
                        opened(&state);
                        backoff_ms = config->first_backoff_ms;
                    }
                } else if (type == CHORUS_V2_SESSION_REFUSED) {
                    chorus_v2_frame_t frame = chorus_v2_decode_frame(rx.buf, len);
                    if (frame.outcome == CHORUS_FRAME_DECODED) {
                        surface_refusal(&state, &frame.message.as.session_refused);
                    }
                    why = "refused-by-server";
                } else {
                    why = "not-a-record";
                }
                consume(&rx, len);
            }

            if (why == NULL && pump_voice(&state, fd, &transport.send) != 0) {
                why = "send-failed";
                break;
            }

            if (ota != NULL && why == NULL) {
                chorus_ota_tick(ota, chorus_monotonic_now_ns());
                if (send_ota_statuses(&state, fd, &transport.send) != 0) {
                    why = "send-failed";
                    break;
                }
                if (chorus_ota_reboot_due(ota)) {
                    /* The new image is selected and the server has been
                     * told. On the board this does not return. */
                    publish(&state, "firmware-reboot");
                    chorus_ota_reboot(ota);
                }
                if (chorus_ota_rebooting(ota)) {
                    why = "rebooting";
                }
            }
        }

        close(fd);
        if (config->voice != NULL) {
            /* A session's end is uplink 0, listening 0 (docs/protocol.md). */
            chorus_session_voice_begin(config->voice);
        }
        chorus_codec_close(stream.decoder);
        chorus_noise_transport_clear(&transport);
        if (why != NULL) {
            publish(&state, why);
        }
        if (!is_open && why != NULL && strcmp(why, "peer-closed") == 0) {
            /* What a server does whose stream this endpoint cannot play: only
             * its own log has the reason (crates/server/src/session.rs). */
            tell_refusal(&state, "not-greeted",
                         "the server closed the session after this endpoint's capabilities "
                         "without greeting it; its log says why");
        }
        if (state.telemetry.chunks_received > chunks_at_connect) {
            out->connections_that_played++;
        }
        state.telemetry.link = CHORUS_LINK_DOWN;
        if (state.telemetry.audio != CHORUS_AUDIO_STOPPED_ON_AMP_FAULT) {
            state.telemetry.audio = CHORUS_AUDIO_IDLE;
        }
        went_down_ns = chorus_monotonic_now_ns();
        publish(&state, "link-down");

        if (run_ns != 0 && chorus_monotonic_now_ns() - started_ns >= run_ns) {
            break;
        }
        if (ota != NULL && chorus_ota_rebooting(ota)) {
            break;
        }
        if (is_open || !missed(&state, 0)) {
            pause_and_double(config, &backoff_ms);
        }
    }

    refresh_playout(&state);
    out->telemetry = state.telemetry;
    out->end = (ota != NULL && chorus_ota_rebooting(ota)) ? CHORUS_SESSION_REBOOTING
                                                          : CHORUS_SESSION_RAN_ITS_TIME;
    publish(&state, "stop");
    if (state.log != NULL) {
        fclose(state.log);
    }
    return 0;
}
