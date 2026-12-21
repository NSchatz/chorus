# 0282: a line-in start with no `stream_format` within 3 s (ASSUMED), or one whose format is refused, counts as the input gone, so an alarm on it rings the chime

- Status: decided, 2026-12-21 (#282, the tree of #280, closed for a commit subject over 100 characters; ADR 0129's first follow-up)
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/server/src/linein.rs` (`START_BOUND`, `InputEvent::Unanswered`,
  `LineIns::expire_starts`, `LineIns::next_start_deadline`), `crates/server/src/conductor.rs`,
  `crates/server/src/schedule_runtime.rs` (`Runtime::on_input_failed`),
  `crates/server/tests/line_in_sharing.rs`, `crates/server/tests/common/line_in.rs`,
  `docs/inputs.md`

## Context

ADR 0129 decision 6: an endpoint that refuses a `source_control` start sends nothing, and the
server is to notice any start that gets no `stream_format`, whatever the reason, by a bound of
its own. That bound was a follow-up, and until it existed an alarm whose source was a line-in
that never answered played silence: the group kept `line-in:` as its source, the port stayed
empty, and nothing was logged. A start whose `stream_format` the server refused
(`format-mismatch`) was logged and stopped, but its groups also kept the line-in and an alarm
on it was silent too.

## Decision

- A start waits `START_BOUND` = 3 s for its `stream_format`. ASSUMED, not measured: 3 s is
  how long an alarm whose input never answers is silent before its chime, and nothing here
  says how fast an endpoint answers. The
  bound is on the host's monotonic clock (`Instant`), in real time, not on the schedule's
  scaled clock: the endpoint's answer does not run faster with `--schedule-time-scale`. No
  timing claim is made about it; it is a timeout, not a measured latency.
- `LineIns` reads no clock: the conductor passes the instant of each start in, calls
  `expire_starts` at the top of each pass, and wakes for the earliest bound's end
  (`next_start_deadline`). An expired start is refused from then on (a late `stream_format` is
  ignored, its port freed) and queued as `InputEvent::Unanswered`, logged `line-in unanswered
  input= reason=no-stream-format waited_ms=`.
- An unanswered start and a refused one are handled as `InputEvent::Gone` is, through
  `Runtime::on_input_failed` with the reason `input-unanswered` or `input-refused`: an alarm
  playing the input rings the fallback chime and keeps ringing (`schedule alarm=<id>
  fallback=chime reason=...`), an autoplay stops and restores its rooms, any other group
  playing it goes to `none`, and the input leaves the state's `inputs`. The conductor sends
  `source_control` stop, as it did for a refusal. The endpoint's next `source_offer`,
  whatever it says (a failed start makes it fresh even with the same signal), or its next
  session, offers the input again. An endpoint that offers only on a signal change (the Linux
  client) leaves the input out of the state until its signal changes or it reconnects; until
  then an alarm on it rings `not-offered` and an autoplay on it does not start. That is the
  price of one path for every failure, and a stall that repeats is not retried every time.

## Not chosen

- **A wire message for a refusal**: ADR 0129 decision 6 already declined it; the bound covers a
  refusal, a stall and a dead session alike.
- **Leaving the input offered after a failed start**: an alarm firing on it again would start
  it again and be silent for the bound each time; gone until offered again is what a
  disconnect does, and is one path, not two.
- **The bound on the schedule clock**: a test at `--schedule-time-scale 10` would give a real
  endpoint 300 ms of real time for an answer that does not run faster.
- **Showing the refusal in the state**: still ADR 0129's follow-up; the log says why.

## What was read

2026-12-21: ADR 0129 (decision 6 and its follow-ups), ADR 0066 item 6, ADR 0076 (the
fallback chime), `docs/inputs.md`, `docs/protocol.md` (the source role's start), and this
repository's `crates/server/src/linein.rs`, `conductor.rs` and `schedule_runtime.rs`. No
outside source.
