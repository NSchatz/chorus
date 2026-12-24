# 0000: a server adopts at most 64 speakers, a whole house at once and then one a minute, and a full list drops the ones nobody named, placed or is connected to

- Status: decided, 2026-12-24
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/server/src/newcomers.rs` (the numbers, the pace, the refusals),
  `crates/server/src/session.rs` (`Adoptions`, `SessionContext::adopt`),
  `crates/control/src/zones.rs` (`Zones::speaker_unclaimed`), `crates/protocol/src/v2/adoption.rs`
  (`Verdict::NotTaken`), `docs/control-plane.md`, `docs/protocol.md`, `docs/telemetry.md`
- Replaces: the part of ADR 0106 item 11 that let an id past the 64th record be adopted and not
  listed. The rest of 0106 stands.

## Context

A speaker is adopted on its first handshake with nobody asked (K92, ADR 0039, ADR 0106), and that
stays. ADR 0106 bounded the list of speakers the app shows at 64 and let an id past that be adopted
all the same: it played, and nobody could see, name or forget it. This record gives the pins and
the list one bound, and says what happens at it.

## Decision

- **One bound for both lists: 64** (`MAX_ADOPTED` is `MAX_SPEAKERS`; ASSUMED). Twenty rooms with a
  pair each and two theaters of six is 52. The two are one number so that whatever was adopted is
  on the list a person sees and can be forgotten there. An existing file that holds more is read
  whole; everyone on it stays known, and nobody new is taken until it is below 64.
- **New ids are paced: 64 at once, then one a minute** (ASSUMED). 64 because the case to serve is
  a whole house plugged in together, and it must not wait. One a minute after that because no
  house gets there, and the writes for new ids stay a few a minute at most. The pace is in memory:
  a restart starts it afresh, and leaves the bound as it was.
- **A known speaker is never paced, refused or held up by this.** It is answered from memory, and
  the lock it needs is not held while a new one's pin is written.
- **A full list drops whom nobody would miss.** That is a speaker that was never named, is in no
  room (assigned or attached by itself), has no input that a label, an autoplay rule, an alarm or
  a playing group names, is not connected, and was not let in within the last minute (its session
  may still be starting). All of them go together, record and pin, with one write of each file. A
  speaker with a name or a room is never dropped. If nobody can go, the new one is refused.
- **A server with no control plane drops nobody**: it has no names or rooms to tell by.
- **The refused speaker is told, on the wire as it is**: `session_refused` with `server_full` (its
  first use) and a sentence that says what to do; `handshake_failed` when the pin could not be
  written, where the server used to say that the owner had removed the speaker.
- **The log says it once in ten minutes for each reason** (ASSUMED), with the count since, and
  `GET /metrics` counts every one (`chorus_adoptions_refused_total{reason}`).

## Why dropping is right

A list that fills and stays full would lock out the owner's next speaker for the sake of ids that
came once and that nobody has touched. Nothing is lost with one of them: it has no name, no room
and no setting, and when it comes back it is adopted as it was the first time. What its pin
protected was the promise that a named, placed speaker is the same one as before, and nobody had
made any use of that yet. All of them go at once, not the oldest: the server keeps no dates to
choose by.

## Not chosen

- **Asking a person before a speaker is adopted**, or a time window for it: K92 is settled.
- **Refusing without ever dropping**: see above. The owner could forget them one by one, 64 times.
- **A bound per address**: a house behind one bridge, or a test host, presents many ids from one
  address, and the bound on the list holds whatever the addresses are.
- **A member of the state message for the app**, or a wire reason of its own: a catalog and a wire
  change are the owner's to decide. The log, the metrics and the sentence need neither.
- **A command that forgets every unnamed speaker**: a full list does it by itself.

## ASSUMED

- `MAX_ADOPTED` = 64, `AT_ONCE` = 64, `ONE_PER` = 60 s, `SAY_EVERY` = 600 s.

## Follow-ups

- The app does not show that the list is full; it would need the state to say so.
- The C endpoint starts again at its first reconnect wait after every refusal that comes after its
  side of the handshake, this one included.

## What was read

2026-12-24: ADRs 0039, 0106 and 0115, `docs/protocol.md`, `docs/control-plane.md`,
`docs/telemetry.md`, and this repository's `crates/server/src/session.rs`, `clients.rs` and
`control/`, `crates/protocol/src/v2/`, `crates/control/src/`, `crates/client-linux/src/session.rs`
and `firmware/src/session.c`. No outside source.
