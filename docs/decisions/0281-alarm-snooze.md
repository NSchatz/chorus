# 0281: a ringing alarm can be snoozed: `alarm_snooze`, 9 minutes by default, kept by the schedule runtime only, from a button in the app

- Status: decided by the owner, 2026-12-21 (standing approval of P16's Recommendation); accepts
  `docs/proposals/P16-alarm-snooze.md`, PROPOSED the same day
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/control/src/catalog.rs` (`Command::AlarmSnooze`),
  `crates/control/src/rooms.rs` (`DEFAULT_SNOOZE_MIN`, `MAX_SNOOZE_MIN`),
  `crates/control/src/zones.rs` (`set_alarm_snoozed`, the state's `alarms[].snoozed_s`),
  `crates/server/src/schedule_runtime.rs`, `crates/schedule/src/lib.rs` (exports
  `MAX_SNOOZE_MIN`), `fixtures/control/v2/alarm_snooze*`,
  `fixtures/control/v2/error-alarm-snooze-minutes.*`, `web/src/api.js`, `web/src/state.js`,
  `web/src/alarms.js`, `web/dist/`
- Builds on: [0072](0072-the-schedule-library.md) (`Alarm::snooze`),
  [0076](0076-the-schedule-runtime.md), [0129](0129-stored-alarm-sources-line-in-sharing-and-streamer-inputs.md)
  (its follow-up "Snooze as a control command"),
  [0194](0194-chimes-sleep-time-left-and-input-kinds-in-the-state.md) (`remaining_s`, the
  countdown `snoozed_s` copies)

## Context

The schedule library has had snooze arithmetic since 0072 (`Alarm::snooze`, `snoozed_until`,
honoured by `due_between`), but no command reached it: the catalog had `alarm_set`,
`alarm_delete` and `alarm_stop` only, and the app said "There is no snooze". P16 put the
question and four choices to the owner; the owner approved its Recommendation.

## Decision

1. **1a: a catalog v2 command `alarm_snooze`**, fields `alarm` and an optional `minutes`, 1 to
   `MAX_SNOOZE_MIN` (1440); absent is `DEFAULT_SNOOZE_MIN` (9). Both numbers stay ASSUMED, as
   0072 left them. chorus-control depends on nothing, so it repeats them in `rooms.rs`, and
   `crates/control/tests/catalog_v2.rs` holds them equal to the schedule library's. An unknown
   alarm is refused (`alarm`), as for `alarm_stop`; 0 minutes is refused (`minutes`): stopping
   is `alarm_stop`.
2. **The runtime's shape, as P16 drew it.** A ringing alarm (one not already in its end fade)
   ends exactly as for `alarm_stop` (`end_alarm`, reason `snooze`: the two-second end fade,
   then each room's group, volume, mute and source restored), and the runtime records
   `Alarm::snooze(last civil instant, minutes)`: a UTC instant, on the clock the alarms ring
   on. It keeps one snooze per alarm and merges it in `schedule_of` on every poll, so
   `due_between` rings it again from the start of its ramp with the same source, volume and
   duration, and rings a one-shot alarm the runtime already disabled. A snooze due is spent
   whether it rings or is skipped late. `alarm_stop`, `alarm_delete` and a person's
   `alarm_set` (disabling it included) clear it; the runtime's own `alarm_set` that disables a
   fired one-shot alarm never reaches `on_command_applied`, so it does not. Snoozing an alarm
   that is not ringing is not an error and changes nothing. None of this is the audio path.
3. **2a: not persisted.** The snooze lives in the runtime only; a server that restarts loses
   it and rings the alarm next at its usual time (a one-shot alarm: never). Said in
   `docs/control-plane.md` and `docs/app.md`.
4. **The state:** `alarms[].snoozed_s`, written only while a snooze is pending, the whole
   seconds left, counted each tick and sent for the countdown alone only when the whole minutes
   change, as 0194's `remaining_s`. No committed state vector moved.
5. **3a: the app.** A Snooze button beside Stop on a ringing alarm sends `alarm_snooze` with no
   `minutes`; while a snooze is pending the alarm shows "Snoozed, rings again in N min" with
   Stop, counted down between states on the monotonic clock as a sleep timer is.
6. **4a: no cap.** Each press is another snooze; `duration_min` bounds each ring.

## Not chosen

- 1b (`minutes` required): the default would live in every client.
- 2b (a snooze in the state file): it helps only a restart that ends before the snooze is due.
- 3b (chorusctl's `alarms` noun), 3c (Home Assistant) and 3d (a speaker's button): each its
  own later change; 3b is P16's suggested follow-up.
- 4b (a cap on repeated snoozes): a rule nobody asked for.

## Consequences

- `fixtures/control/v2/` gains `alarm_snooze`, `alarm_snooze-minutes` and
  `error-alarm-snooze-minutes`; fixtures/control is Rust-only, so the C core is untouched.
- Tests: the catalog vectors (Rust and the app's builder), the model's `snoozed_s` and its
  clearing in `catalog_v2.rs`, and four runtime tests on modelled time in
  `crates/server/tests/schedule_runtime.rs` (rings again after the interval and not a second
  before, counting down; a snooze with no minutes is 9 and `alarm_stop` clears it; a snoozed
  one-shot alarm rings again and stays disabled; a snooze of an alarm not ringing changes
  nothing and a person's `alarm_set` clears one), and the app's button test.
- If the civil clock jumps past a pending snooze, or the snooze falls in the same tick as an
  earlier ring of the same alarm, it is dropped and logged rather than rung late.
- A snooze is a UTC instant on the civil clock, as the alarms are, not a span on the monotonic
  clock as a sleep timer is: if the civil clock steps back during a snooze, the snooze lasts
  that much longer. Nothing here is the audio path.

## What was read

Local files only, at `origin/main` 90b976b, 2026-12-21: P16 and the files it lists,
`crates/server/src/conductor.rs` (`Clocks`, how the runtime is told of a command) and
`tools/conventions/check-adrs.sh`. No web page and no outside source.
