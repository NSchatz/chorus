#include "chorus/sync_exchange.h"

const char *chorus_sync_exchange_verdict_name(chorus_sync_exchange_verdict_t verdict)
{
    switch (verdict) {
    case CHORUS_SYNC_EXCHANGE_ACCEPTED:
        return "accepted";
    case CHORUS_SYNC_EXCHANGE_CLIENT_INTERVAL_NOT_POSITIVE:
        return "client-interval-not-positive";
    case CHORUS_SYNC_EXCHANGE_SERVER_INTERVAL_NEGATIVE:
        return "server-interval-negative";
    case CHORUS_SYNC_EXCHANGE_ROUND_TRIP_UNDERFLOWS:
        return "round-trip-underflows";
    case CHORUS_SYNC_EXCHANGE_ROUND_TRIP_ABOVE_CEILING:
        return "round-trip-above-ceiling";
    }
    return "unknown";
}

void chorus_sync_exchange_init(chorus_sync_exchange_t *exchange, uint32_t filter_window,
                               double smoothing_alpha, uint32_t interval_ms, uint32_t max_rtt_us)
{
    chorus_offset_filter_init(&exchange->filter, filter_window, smoothing_alpha);
    exchange->interval_ns = (uint64_t)interval_ms * 1000000ull;
    exchange->max_rtt_ns = (uint64_t)max_rtt_us * 1000ull;
    exchange->next_request_ns = 0;
}

void chorus_sync_exchange_begin(chorus_sync_exchange_t *exchange, uint64_t now_ns)
{
    chorus_offset_filter_reset(&exchange->filter);
    exchange->next_request_ns = now_ns + exchange->interval_ns;
}

void chorus_sync_exchange_ask_now(chorus_sync_exchange_t *exchange)
{
    exchange->next_request_ns = 0;
}

int chorus_sync_exchange_due(chorus_sync_exchange_t *exchange, uint64_t now_ns)
{
    if (now_ns < exchange->next_request_ns) {
        return 0;
    }
    exchange->next_request_ns = now_ns + exchange->interval_ns;
    return 1;
}

/* The Linux client's `nonsense`, check for check. chorus_time_sync_rtt_ns
 * saturates at zero, and the window prefers the smallest round trip: an
 * impossible exchange that got in would be the best sample there is. */
static chorus_sync_exchange_verdict_t judge(const chorus_time_sync_t *stamps, uint64_t max_rtt_ns)
{
    if (stamps->t3_ns <= stamps->t0_ns) {
        return CHORUS_SYNC_EXCHANGE_CLIENT_INTERVAL_NOT_POSITIVE;
    }
    if (stamps->t2_ns < stamps->t1_ns) {
        return CHORUS_SYNC_EXCHANGE_SERVER_INTERVAL_NEGATIVE;
    }
    uint64_t client_elapsed_ns = stamps->t3_ns - stamps->t0_ns;
    uint64_t server_elapsed_ns = stamps->t2_ns - stamps->t1_ns;
    if (server_elapsed_ns > client_elapsed_ns) {
        return CHORUS_SYNC_EXCHANGE_ROUND_TRIP_UNDERFLOWS;
    }
    if (client_elapsed_ns - server_elapsed_ns > max_rtt_ns) {
        return CHORUS_SYNC_EXCHANGE_ROUND_TRIP_ABOVE_CEILING;
    }
    return CHORUS_SYNC_EXCHANGE_ACCEPTED;
}

chorus_sync_exchange_verdict_t chorus_sync_exchange_answer(chorus_sync_exchange_t *exchange,
                                                           const chorus_time_sync_t *stamps,
                                                           double *offset_ns)
{
    chorus_sync_exchange_verdict_t verdict = judge(stamps, exchange->max_rtt_ns);
    if (verdict == CHORUS_SYNC_EXCHANGE_ACCEPTED) {
        *offset_ns = chorus_offset_filter_push(&exchange->filter, (double)stamps->t3_ns,
                                               (double)chorus_time_sync_rtt_ns(stamps),
                                               (double)chorus_time_sync_offset_ns(stamps));
    }
    return verdict;
}
