# 0000: the state file is written by a thread of its own, and an answer waits for the disk for at most 100 ms

- Status: decided, 2026-12-24; amends 0018 ("The state is persisted BEFORE it is fanned out")
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/server/src/statefile.rs`, `crates/server/src/control/mod.rs`
  (`ControlState::persist`, `ControlState::settle`), `crates/server/src/control/routes.rs`,
  `crates/server/src/main.rs`, `crates/server/tests/control_answers.rs`,
  `crates/server/tests/control_thread_population.rs`, `docs/control-plane.md`

## Context

0018 had the server write the state file before it fanned a change out, so that nobody is told
something the disk would contradict after a restart. Whoever made the change wrote the file, with
the room model locked, and since audit finding B-9 a write waits for the disk twice.

So the disk's worst moment was everybody's. In CI run 51095767152 a `take` got no answer in the 5 s
its test gives it. Nothing was measured inside that server; the evidence is the durations of the
tests beside it. Against 25 other runs, the ones that create or sync files in those seconds were
seconds late, and the ones that touch no file were on time. A disk that is held still on purpose
shows the rest (`control_answers.rs`): the command has no answer, and neither has `GET /api/state`.

In a house, everybody needs the room model: the next command, a speaker that connects, the
conductor that carries a change to the speakers, a control point. And the app sends one command at
a time, each after the answer to the last, so on a slow disk every tap costs two waits for it (0140:
an fsync p50 of 287 ms on a busy HDD).

## Decision

1. **One thread writes the file**, the `state-writer`: with `--state-file` only, created with the
   rest before the scheduling report, so the population is one more with the flag. It is the only
   thread that waits for that file's disk.
2. **A change is handed over and fanned out at once.** What is handed over, under the room model's
   lock, is a copy of the whole state. The newest one replaces one that still waits, so changes made
   during a write become one write after it. The write itself is as it was: read back before it is
   installed, `fsync`, rename, `fsync`.
3. **An answer to a person waits for the disk, for at most 100 ms** (ASSUMED: short enough not to be
   felt), counted from the oldest change the disk does not have. With a disk that keeps up, a change
   that was answered is on it, as 0018 wanted. With one that is behind, the first answer comes after
   100 ms and the ones after it at once. Only `POST /api/command` and `POST /api/leaving` wait; a
   control point, a speaker's button, a session and the conductor never do.
4. **What the disk does not have is said**: `state-file unsaved=<n>` at `GET /api/report`, a write of
   a second or more on standard error with how long it took, and a write that failed as before.
5. **The end of a run gives the disk 2 s** to take the last changes.

## What this gives up

0018's order, for as long as a write takes. A subscriber can be told of a change the file does not
have yet, and a server that is killed, or loses its power, in that time comes back as it was before
the change. It comes back whole: the file is always one state. On a disk that keeps up that is only
open to changes nobody was given an answer for. 0018 rejected a timer for this same window; there is
no timer here, a write begins as soon as the last one has ended.

A test that ends a server and starts another waits for `unsaved=0` first
(`RunningServer::saved`), because a CI disk can be busy for longer than an answer waits.

## Not chosen

- **Unlock the room model, then write on the same thread.** The person who made the change still
  waits for as long as the disk takes, and so do the conductor and a session that starts, which
  change the model too.
- **Answer without waiting at all.** Simpler, and every change would have the window, on a good disk
  too.
- **Wait for a second.** On a slow disk every step of a volume slider would take one write.
- **Leave the `fsync`s out**, since a rename alone survives a SIGKILL. That gives B-9 back (a power
  cut can leave an empty file), and a busy disk holds up creating and renaming a file as well.

## What was read

2026-12-24: 0018, 0075 (B-9), 0077 (the thread population), 0112 and 0140 (the slow disk), the log
of CI run 51095767152 and the gate logs of 25 other runs, `web/src/state.js` (one command at a
time), and this repository's control plane, conductor and UPnP manager. No outside source.
