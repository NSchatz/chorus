/* The time exchange: when the endpoint asks the server for its clock, which
 * answers it believes, and what a new session forgets.
 *
 * The C side of the Linux client's SyncLoop::offer
 * (crates/client-linux/src/sync.rs). fixtures/sync/exchanges/ holds the two to
 * the same verdict, round trip and offset for the same four stamps.
 *
 * Pure: it reads no clock and holds no socket. Every instant is handed to it,
 * chorus_monotonic_now_ns on the board and a fake clock in the tests. */

#ifndef CHORUS_SYNC_EXCHANGE_H
#define CHORUS_SYNC_EXCHANGE_H

#include <stdint.h>

#include "chorus/protocol.h"
#include "chorus/sync.h"

/* What became of one answer. The reasons, the order they are looked for in and
 * their names are the Linux client's DiscardReason: each describes stamps that
 * cannot have come from a round trip worth believing. */
typedef enum {
    CHORUS_SYNC_EXCHANGE_ACCEPTED = 0,
    /* Received before, or at, the moment the request was sent. */
    CHORUS_SYNC_EXCHANGE_CLIENT_INTERVAL_NOT_POSITIVE,
    /* The server transmitted before it received. */
    CHORUS_SYNC_EXCHANGE_SERVER_INTERVAL_NEGATIVE,
    /* The server says it held the request for longer than the whole exchange
     * took. */
    CHORUS_SYNC_EXCHANGE_ROUND_TRIP_UNDERFLOWS,
    /* Longer on the road than config/sync.conf's max_rtt_us. */
    CHORUS_SYNC_EXCHANGE_ROUND_TRIP_ABOVE_CEILING
} chorus_sync_exchange_verdict_t;

const char *chorus_sync_exchange_verdict_name(chorus_sync_exchange_verdict_t verdict);

typedef struct {
    chorus_offset_filter_t filter;
    uint64_t interval_ns;
    uint64_t max_rtt_ns;
    uint64_t next_request_ns;
} chorus_sync_exchange_t;

/* The four constants are config/sync.conf's: filter_window, smoothing_alpha,
 * sync_interval_ms and max_rtt_us. */
void chorus_sync_exchange_init(chorus_sync_exchange_t *exchange, uint32_t filter_window,
                               double smoothing_alpha, uint32_t interval_ms, uint32_t max_rtt_us);

/* A session begins, and with it an empty window: a server's clock starts with
 * its process, so what the last session measured may be the clock of a server
 * that is gone, and one kept sample of it is enough to outvote the new ones.
 * The first request is due an interval from now, or as soon as the stream is
 * announced (chorus_sync_exchange_ask_now). */
void chorus_sync_exchange_begin(chorus_sync_exchange_t *exchange, uint64_t now_ns);

/* Make the next request due at once. The session calls it when the server has
 * announced the stream: a request sent any earlier waits, unstamped, while the
 * server sets the session up, and that wait reads as time on the road. */
void chorus_sync_exchange_ask_now(chorus_sync_exchange_t *exchange);

/* 1 when a request is due at `now_ns`; the next is then due an interval later,
 * whether or not this one is ever answered. */
int chorus_sync_exchange_due(chorus_sync_exchange_t *exchange, uint64_t now_ns);

/* One answer, whose t3 the caller has stamped. An accepted one goes into the
 * window and `offset_ns` is then the filtered offset, server clock minus the
 * endpoint's; any other leaves both as they were. */
chorus_sync_exchange_verdict_t chorus_sync_exchange_answer(chorus_sync_exchange_t *exchange,
                                                           const chorus_time_sync_t *stamps,
                                                           double *offset_ns);

#endif /* CHORUS_SYNC_EXCHANGE_H */
