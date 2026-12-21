# P16: Snooze a ringing alarm

- Decisions: none yet (proposed 2026-12-21 by chorus's lead session, for the owner)
- Status: PROPOSED
- If deferred: nothing changes; a ringing alarm can only be stopped (`alarm_stop`), let run to
  its `duration_min`, or ended by a command naming one of its rooms
- Builds on: ADR 0072 (the schedule library: `Alarm::snooze`, `DEFAULT_SNOOZE_MIN`,
  `MAX_SNOOZE_MIN`), ADR 0129 (stored alarm sources; its follow-up "Snooze as a control
  command"), `docs/control-plane.md` (the catalog and the schedule runtime), `docs/app.md`
  (the alarms screen)

## Question

Should a ringing alarm be snoozable, and from where?

Today the arithmetic exists and nothing uses it. `crates/schedule/src/alarm.rs` has
`Alarm::snooze(now, minutes)` and a `snoozed_until` field that `next_ring` and `due_between`
already honour (a pending snooze rings even after a one-shot alarm disabled itself), with
`DEFAULT_SNOOZE_MIN = 9` and `MAX_SNOOZE_MIN = 24 h`, both marked ASSUMED. But the catalog has
no command for it (`docs/control-plane.md`, the v2 table: `alarm_set`, `alarm_delete`,
`alarm_stop`), the server never sets `snoozed_until` (no use outside `crates/schedule`), and the
app says so: "There is no snooze: the catalog has no command for one" (`docs/app.md`, the alarms
screen). `docs/inputs.md` and ADR 0129 note that "snooze behaves as for the other sources" is
true only vacuously. For a person woken by chorus, the one button every alarm clock has is
missing: the choice is silence for the day or getting up.

## The shape every option shares

- **A catalog v2 command `alarm_snooze`**, fields `alarm` and `minutes` (1 to `MAX_SNOOZE_MIN`).
  A vector pair under `fixtures/control/v2/` holds the Rust codec and the app's builder to the
  same bytes, as for every command.
- **The schedule runtime** ends the ring exactly as `alarm_stop` does (the two-second end fade,
  each room's group, volume, mute and source restored: `end_alarm`, reason `snooze`), then sets
  `snoozed_until` to now plus `minutes` on the server's monotonic clock, per ADR 0072 (elapsed
  time, not a wall-clock reading; the audio-path monotonic-clock rule is untouched because this is
  the schedule's own clock, as the sleep timer's is). At that instant it rings again, from the
  start of its ramp, with the same source, volume and duration.
- **`alarm_stop`, `alarm_delete`, `alarm_set` on the same id, or disabling it** clear a pending
  snooze (ADR 0072 already says stop or disabling clears it).
- **The state** shows a pending snooze on the alarm (`snoozed_s`, the seconds left, counted the
  way a sleep timer's `remaining_s` is, ADR 0194), so every screen can say "snoozed, rings again
  in 6 min" and offer to stop it.
- **A snooze of an alarm that is not ringing is not an error** (as `alarm_stop`), and changes
  nothing.

## Options

### 1. Minutes: required, or defaulted

- **1a. Optional, default 9** (`DEFAULT_SNOOZE_MIN`). A button sends no number. The catalog's
  other commands have no optional numbers except `take`'s `source`, so this adds one.
- **1b. Required.** Every sender says how long; the app's button sends 9. The catalog stays
  all-required, and the default lives in each client.

### 2. Does a snooze survive a server restart?

- **2a. No (recommended first cut).** `snoozed_until` is a monotonic instant, and a monotonic
  clock does not survive a restart; the alarm's next scheduled ring is unaffected. A server that
  restarts inside a 9-minute snooze rings the alarm next at its usual time, which for a one-shot
  alarm is never: the snooze is lost.
- **2b. Yes.** Persist the wall-clock instant beside the alarm in the state file and convert it
  back at start. More code, a state-file field, and a wall-clock read in the schedule (already
  done for alarm times, ADR 0072).

### 3. Where a person can press it

- **3a. The app (recommended).** A Snooze button beside Stop on a ringing alarm
  (`web/src/alarms.js`), and "snoozed, rings again in N min" with Stop while one is pending.
- **3b. chorusctl.** chorusctl has no `alarms` noun yet (ADR 0114, follow-ups). Adding
  `alarms list`, `alarms stop <id>` and `alarms snooze <id> [minutes]` is its own small change
  (the grammar, the help text in `docs/chorusctl.md`, the rows and the vector tests).
- **3c. Home Assistant.** The integration has no alarm entities; a `chorus.snooze_alarm` service
  would come with them, as a later change.
- **3d. The speaker.** A press on a speaker's own button is firmware and hardware work, and out
  of scope here.

### 4. How many snoozes

- **4a. Unlimited (recommended).** Each press is another `minutes`; the alarm's `duration_min`
  bounds each ring, not the morning.
- **4b. A cap** (say 3), after which Snooze stops the alarm. A rule nobody asked for yet.

## Recommendation

1a, 2a, 3a and 4a: `alarm_snooze` with an optional `minutes` defaulting to 9, not persisted
across a restart (said so in the docs), a Snooze button in the app, no cap. chorusctl's `alarms`
noun (3b) follows as its own change. Size: the catalog command and its vector, the runtime
(`end_alarm` plus `Alarm::snooze`, which is already tested), `snoozed_s` in the state, the app
button, and tests: a codec vector, a runtime test that a snoozed alarm rings again after the
interval and not before (on the runtime's injected clock), that stop clears a pending snooze, and
an app test of the button. One pull request, M.

## What the owner decides

1. Whether to build snooze at all (or defer: nothing changes).
2. Minutes: optional with a default of 9 (1a), or required (1b). And whether 9 is the default.
3. Restart: lose a pending snooze (2a), or persist it (2b).
4. Where: the app (3a), and whether chorusctl's `alarms` noun (3b) and Home Assistant (3c)
   follow.
5. A cap on repeated snoozes (4b), or none (4a).

## What was read

Local files only; no web page and no outside source. At `origin/main` 02c8e7e, read
2026-12-21: `crates/schedule/src/alarm.rs` and `lib.rs`, `crates/control/src/catalog.rs` (the
alarm commands), `crates/control/src/zones.rs` (ringing alarms in the state),
`crates/server/src/schedule_runtime.rs` (`end_alarm`, ringing alarms), `web/src/alarms.js`,
`web/src/api.js`, `fixtures/control/v2/alarm_stop.*`, `docs/control-plane.md`,
`docs/app.md`, `docs/inputs.md`, `docs/decisions/0072-the-schedule-library.md`,
`docs/decisions/0114-chorusctl.md`, `docs/decisions/0129-stored-alarm-sources-line-in-sharing-and-streamer-inputs.md`,
`docs/decisions/0194-chimes-sleep-time-left-and-input-kinds-in-the-state.md` and
`docs/program-report-2026-09-chorus.md`.
