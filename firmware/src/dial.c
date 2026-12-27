#include "chorus/dial.h"

#include <stdio.h>
#include <string.h>

/* `to` and `from` may be the same text. */
static void take(char to[CHORUS_DIAL_ADDRESS_MAX], const char *from)
{
    size_t len = strlen(from);
    if (len >= CHORUS_DIAL_ADDRESS_MAX) {
        len = CHORUS_DIAL_ADDRESS_MAX - 1;
    }
    memmove(to, from, len);
    to[len] = '\0';
}

void chorus_dial_begin(chorus_dial_t *dial, const char *address)
{
    take(dial->at, address);
    take(dial->home, address);
    dial->avoid[0] = '\0';
    dial->misses = 0;
}

void chorus_dial_opened(chorus_dial_t *dial)
{
    take(dial->home, dial->at);
    dial->misses = 0;
    if (strcmp(dial->avoid, dial->at) == 0) {
        /* The server there has its key back. */
        dial->avoid[0] = '\0';
    }
}

int chorus_dial_missed(chorus_dial_t *dial, int key_changed)
{
    if (key_changed) {
        take(dial->avoid, dial->at);
    }
    if (strcmp(dial->at, dial->home) != 0) {
        /* An offer that did not open: back home, with a fresh count. */
        take(dial->at, dial->home);
        dial->misses = 0;
        return 0;
    }
    dial->misses++;
    if (dial->misses < CHORUS_DIAL_TRIES) {
        return 0;
    }
    dial->misses = 0;
    return 1;
}

void chorus_dial_offered(chorus_dial_t *dial, const char *address)
{
    take(dial->at, address);
}

int chorus_dial_may(const uint8_t address[4], int same_machine)
{
    if (address[0] == 127) {
        return same_machine != 0;
    }
    return address[0] != 0 && address[0] < 224;
}

int chorus_dial_may_text(const char *address, int same_machine)
{
    static const char LOCALHOST[] = "localhost";
    const char *colon = strrchr(address, ':');
    size_t host_len = (colon == NULL) ? strlen(address) : (size_t)(colon - address);
    if (host_len == sizeof(LOCALHOST) - 1) {
        size_t same = 0;
        while (same < host_len && (address[same] | 0x20) == LOCALHOST[same]) {
            same++;
        }
        if (same == host_len) {
            return same_machine != 0;
        }
    }
    char host[16];
    if (host_len >= sizeof(host)) {
        return 1;
    }
    memcpy(host, address, host_len);
    host[host_len] = '\0';
    unsigned part[4];
    char beyond;
    if (sscanf(host, "%3u.%3u.%3u.%3u%c", &part[0], &part[1], &part[2], &part[3], &beyond) != 4) {
        return 1;
    }
    uint8_t bytes[4];
    for (int i = 0; i < 4; i++) {
        if (part[i] > 255) {
            return 1;
        }
        bytes[i] = (uint8_t)part[i];
    }
    return chorus_dial_may(bytes, same_machine);
}
