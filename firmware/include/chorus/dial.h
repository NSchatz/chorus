/* Where the endpoint dials next (docs/decisions/0000-a-speaker-keeps-looking-for-its-server.md).
 *
 * A speaker stands where nobody watches it. When its server is away, is not
 * the one it knows, or turns it away, there is one right thing to do: go on
 * trying, at the right address, for as long as there is power. This unit is
 * that decision and nothing else.
 *
 *   home      the last address a session opened at, which the store keeps
 *             across boots (chorus/identity.h), or one the owner typed. A run
 *             starts there and comes back there.
 *   an offer  another address, from discovery (chorus/discovery.h). It gets
 *             ONE attempt. A session that opens there makes it home; after
 *             anything else the next attempt is home's again.
 *
 * CHORUS_DIAL_TRIES attempts in a row at home that opened no session, and
 * discovery is asked. A server whose key is not the one pinned to its id is
 * refused (chorus/identity.h; nothing here or from a peer changes a pin), and
 * its address is remembered: discovery passes it over while any other server
 * answers, so a stranger that answers first does not hide the right one. When
 * nothing else answers it is offered again, because a server can get its key
 * back.
 *
 * Nothing counts attempts towards an end, because there is none.
 *
 * The Linux client keeps the same rule (crates/discovery/src/dial.rs), and
 * both are held to the same steps: fixtures/dial. Pure: no socket, no clock,
 * no heap. */

#ifndef CHORUS_DIAL_H
#define CHORUS_DIAL_H

#include <stdint.h>

/* `host:port` and its NUL: the session's own bound. */
#define CHORUS_DIAL_ADDRESS_MAX 128

/* Attempts in a row at home that opened no session before discovery is asked.
 * ASSUMED: at the committed backoff that is well under a second of failures
 * the first time, and every third longest backoff after. */
#define CHORUS_DIAL_TRIES 3u

typedef struct {
    /* The address the next attempt goes to. */
    char at[CHORUS_DIAL_ADDRESS_MAX];
    char home[CHORUS_DIAL_ADDRESS_MAX];
    /* The last address whose server showed another key than its pin, or empty. */
    char avoid[CHORUS_DIAL_ADDRESS_MAX];
    /* Attempts in a row at home that opened no session. */
    uint32_t misses;
} chorus_dial_t;

/* Start over at `address`, which is home from now on: the address a run is
 * given, or one the owner types. */
void chorus_dial_begin(chorus_dial_t *dial, const char *address);

/* A session opened at the address being dialled. Say so when the server's
 * first record arrived and not when the handshake is done: the server gives its
 * verdict on this endpoint after the handshake. */
void chorus_dial_opened(chorus_dial_t *dial);

/* The attempt opened no session, for whatever reason; `key_changed` is the one
 * reason that matters here. Returns 1 when discovery is to be asked now, with
 * `avoid` as the address to pass over. */
int chorus_dial_missed(chorus_dial_t *dial, int key_changed);

/* What discovery found: the next attempt goes there. When it found nothing
 * there is nothing to say, and the next attempt is home's. */
void chorus_dial_offered(chorus_dial_t *dial, const char *address);

/* Whether an address out of an advertisement may be dialled. Loopback means
 * whoever reads it, so it is followed only when the advertisement came from
 * this same machine: `same_machine` is 0 on a board, always. Never "this host"
 * (0.0.0.0/8), multicast, reserved or broadcast addresses. */
int chorus_dial_may(const uint8_t address[4], int same_machine);

/* The same question about a `host:port` a person wrote. A name is allowed: it
 * says nothing until it is looked up. `localhost` is loopback. */
int chorus_dial_may_text(const char *address, int same_machine);

#endif /* CHORUS_DIAL_H */
