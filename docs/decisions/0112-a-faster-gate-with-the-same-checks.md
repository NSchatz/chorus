# 0112: the gate runs the workspace tests under nextest with the wall-clock tests one at a time, builds the firmware objects once and in parallel with header dependencies, lints in parallel, builds lighter, and stops after a failed cheap step; CI is started by hand

- Status: accepted (2026-10-03)
- Decided by: the owner (2026-10-03, in the goals program's main session: "Implement all of your
  findings and improvement across the board"), on the gate-speed research of the same day; the
  owner's standing rule is that quality is not sacrificed for speed, so every check the gate ran
  still runs and no target changes meaning
- Implemented in: `tools/gate.sh` (the test step, `CARGO_INCREMENTAL=0`, the stop after the cheap
  steps), `.config/nextest.toml` (new), `mise.toml` and `mise.lock` (cargo-nextest 0.9.146),
  `Cargo.toml` (`[profile.dev]`, `[profile.test]`, the proc-macro overrides), `firmware/Makefile`
  (objects, `-MD -MP`), `Makefile` (`firmware-check` builds with `-j`),
  `tools/conventions/check-cppcheck.sh`, `check-shell.sh`, `check-pins.sh`,
  `crates/server/tests/adoption.rs` (the build lock), `firmware/tests/test_protocol_v2.c` (two
  bounded `%s`), `.github/workflows/ci.yml`

## Context

`make gate` grew from 439 s to 1,171 s (the owner's agent-harness repository, its ADR 0003, from this program's ledgers) and measured 1,311 to 1,706 s on
2026-10-02 and 03 (the nightly, `/cache/goals/maker/nightly/chorus-2026-10-02T08:34:49Z.log`:
1,483 s; goal 14's twelve gates, 1,130 to 1,706 s). `make tier-fast` measured 520 s, 408 s of it
the test step. Every one of those minutes is spent under the host-wide heavy locks, and on
2026-10-02 `chorus-heavy` was held 6.05 hours. Measured on 2026-10-03 (logs under
`/cache/tmp/ci-research/chorus-out/`):

- **The test step is mostly running tests, one binary after another.** With the build already
  done ("Finished `test` profile ... 0.13s"), `cargo test --workspace` still took 424.5 s: it runs
  its 140 test binaries in series, so the step is the sum of them. Ten binaries are 282 s of it,
  each one either a CPU-bound simulation or a real server paced on the wall clock.
- **The build disk is the shared bottleneck.** `/workspace` and `/cache` are one 7200 rpm disk
  (a degraded RAID 1) at 100% utilisation for most of the day, with I/O pressure of 40 to 69% and
  CPU pressure under 2%. One goal worktree's `target/` held 5.8 GB in 26,491 files: 2.7 GB in
  23,730 files of incremental-compilation cache, and 3.0 GB of test executables, about 85% of
  each one debug information (a chorus-server test binary is 50 to 57 MB).
- **syn sat on the build's critical path** for 81 s: `[profile.dev.package."*"] opt-level = 2`
  optimises the proc-macro toolchain too, and only curve25519-dalek's derive uses it.
- **The firmware host build compiled the endpoint library once per binary.** Every test binary
  named every `firmware/src` file on one `cc` line, so the library (34 units, 15.7k lines, at
  `-O2 -g`) compiled about twenty-five times, serially: 262 s of CPU, 95.6 s at `make -j8`.
  The binaries named only `.c` files, so a change to a header alone rebuilt nothing and the next
  run tested stale binaries.
- **cppcheck and shellcheck ran on one CPU**: 49.6 s and 53.6 s of every tier.
- **A failed lint still cost the whole gate**: every step ran after a red fmt or clippy.
- **CI burned the month's Actions minutes in a day and never went green.** On 2026-10-01 the
  workflow ran 246 times for 1,995 minutes: on every `push` and again on every `pull_request`
  (91 of 155 commits twice, 782 minutes; the concurrency group was `github.ref`, which differs
  between the two events), and every run went red on two failures that only the runner has.

## What was read

All read 2026-10-03: the repository's `Makefile`, `tools/gate.sh`, `tools/lib.sh`,
`tools/control-determinism.sh`, `tools/conventions/*.sh`, `firmware/Makefile`,
`firmware/tests/session-outage.sh`, `Cargo.toml`, every crate's `Cargo.toml`, `rust-toolchain.toml`,
`mise.toml`, `.github/workflows/ci.yml`, ADRs 0002 and 0020, and the integration tests
named below; the nightly and goal gate logs named above; `gh run list` and the jobs and logs of
runs 36846006728 and 34797144550; the owner's agent-harness repository's ADRs 0003 (speed) and 0018 (gate tiers) and its spec
`gates.md`.
cargo-nextest's documentation at https://nexte.st (test groups, overrides, priorities, `retries`,
`fail-fast`, JUnit output) and its release page
https://github.com/nextest-rs/nextest/releases/tag/cargo-nextest-0.9.146 (Apache-2.0 OR MIT,
2026-09-21); cppcheck's manual on `--cppcheck-build-dir` and whole-program analysis; the Cargo
book's profile chapter (`debug = "line-tables-only"`, per-package overrides, precedence); GCC's
manual on `-MD`, `-MP` and `-Wformat-truncation`. No GPL source was opened: cppcheck and
shellcheck run as unmodified binaries, as `mise.toml` already says.

## Decision

1. **The test step runs the workspace tests under cargo-nextest, then the documentation tests
   with `cargo test --doc`.** nextest runs every test in its own process, eight at a time
   (`.config/nextest.toml`), so the slow binaries overlap instead of queueing; nextest does not
   run doctests, so `cargo test --doc --workspace --locked` runs them after it, and both run even
   when the first fails. Its fitness: per-test processes, a per-test duration for every run
   (`target/nextest/default/junit.xml`), and test groups, which `cargo test` has none of.
   `retries = 0` (a red test is red, never re-run until green) and `fail-fast = false` (a red
   run names every failing test). Pinned in `mise.toml` with its sha256 in `mise.lock`, run
   through `mise exec` as `tools/endpoint-package.sh` runs its pinned tools; `check-pins.sh`
   holds the gate's `cargo nextest run` to `--locked` as it holds build, test and clippy.
2. **The wall-clock tests run one at a time, first.** Under `cargo test` each of their binaries
   ran with nothing else of the suite beside it. Here the tests that pace a real server, client
   or hub on the wall clock and grade underruns, inserted zeros, latency or loss
   (`tv_low_latency`, `tv_capture_rate_match`, `alarms_sleep_autoplay`, `regress_0031_f1`,
   `dsp_end_to_end`, `front_panel`, `cec_tv`, `fifo_source`) are one test group with
   `max-threads = 1`: no two of them ever share the host's CPUs, which is less contention than
   before for each of them, not more. They start first, because their chain is the longest.
   `control_thread_population` stays out on purpose: ADR 0020 grades it under contention, and
   the determinism step repeats it alone.
3. **The three tests that run `make -f firmware/Makefile` take one file lock and one group.**
   `firmware_install.rs` and `firmware_session.rs` already took
   `firmware/build/.chorus-endpoint-session.lock`; `adoption.rs` now does too, and the three are
   a `max-threads = 1` group, since nextest runs them in separate processes where `cargo test`
   ran them one binary after another.
4. **Lighter builds, the same code.** `[profile.dev]` and `[profile.test]` carry
   `debug = "line-tables-only"`: a panic, a backtrace and a breakpoint still name the file and
   line, and debug information is not an input to code generation. syn, proc-macro2 and quote
   build at `opt-level = 0`: they run only at compile time and expand the same code at any
   optimisation level. The gate exports `CARGO_INCREMENTAL=0`: its builds are one-shot, the
   incremental cache is gigabytes of small files on the shared disk for a rebuild that never
   comes, and the nested builds its steps and tests start inherit it, so they reuse the gate's
   artifacts. `make check`, `make test` and every developer build are untouched by the last one.
5. **The firmware host build compiles each unit once, to its own object, recording the headers
   it read.** Every binary links the objects of the sources it named, in the same order; gcc
   compiled each source of a one-line build as its own translation unit anyway (no `-flto`), so
   the code linked is the code it was. Each unit keeps the include paths it had: a
   `firmware/src` unit includes nothing from `firmware/tests` or `firmware/check`, and its
   preprocessed text is the same with and without the `-I` the test binaries added (checked for
   all 67 units). `-MD -MP` (not `-MMD`, so the vendored headers seen through `-isystem` count
   too) records every header, and a changed header now rebuilds exactly the objects that include
   it; before, it rebuilt nothing. Nothing of the endpoint compiles until the configuration gate
   has passed, as before (an order-only prerequisite on the stamp). `make firmware-check` builds
   every binary first with `-j$(CHORUS_FIRMWARE_JOBS)` (default 8), then runs the checks one
   after another exactly as before.
6. **cppcheck and shellcheck run eight at a time and find the same things.** cppcheck takes
   `-j8 --cppcheck-build-dir` with a new directory each run: `-j` alone silently drops the
   whole-program (`ctu*`) checks, which run only over summaries kept in a build directory
   (measured: an injected `ctunullpointer` was found serially and with the build directory, and
   missed by `-j8` alone; with the build directory the findings on injected defects were
   identical to the serial run's). shellcheck runs once per script through `xargs -P 8`; it
   analyses every script it is given on its own, and the findings on injected defects were
   identical to the one-process run's.
7. **The gate stops after a failed cheap step.** The conventions checks, fmt and clippy all run
   and every failure among them is listed; if any failed, the gate prints the steps it did not
   run and fails. A change that fails a lint is red whatever its tests say. Once the cheap steps
   pass, every later step runs even after one fails, as before.
8. **CI is started by hand.** `ci.yml` runs on `workflow_dispatch` only: Actions does not start
   jobs on this account, and the local gate is the merge gate (ADR 0002, R12). Its concurrency
   group is the branch's name for a push and for a pull request alike, so if the triggers come
   back the two events share one group and never run twice. Of the two runner-only failures, the
   trivial one is fixed: `test_protocol_v2.c` bounds two `%s` of a `char[128]` stem with `%.127s`,
   as its rejected-vector loop already did, which the runner's fortified `snprintf` needs
   (reproduced here with `-D_FORTIFY_SOURCE=3`: those two lines, and nothing else).

## Measured (2026-10-03, this host, shared with live goal gates)

| What | Before | After |
|---|---|---|
| firmware host build, cold, `-j8` | 95.6 s (262 s of CPU serially) | 7.3 s |
| firmware host build after a header-only change | rebuilt nothing (stale binaries) | the objects that include it, and their binaries |
| cppcheck | 49.6 s | 9.9 s |
| shellcheck | 53.6 s | 12.5 s |
| a test binary's size (`latency_growth`) | 14.9 MB | 9.4 MB |
| files a test build leaves in `target/debug` (chorus-sync's tests) | 1,298 | 359 |

The gate's own before and after are in the pull request that adds this record.

## Not done here, each its own decision

- **`opt-level = 1` for chorus's own crates** would cut the simulations' run time about five
  times (`latency_growth` 30.5 s to 6.3 s, measured). Not taken: faster code could make the
  scheduling race the determinism step exists to catch rarer, and the owner decides that trade.
- **Determinism repetitions in parallel lanes** (four lanes on disjoint two-CPU sets, each
  repetition still on two CPUs, 100 on one build): about 254 s to 65 s. It changes how the claim
  of ADR 0020 and `config/verification.conf` is made, so it needs its own record.
- **One worktree per lane, reused between pull requests**, so a pull request's first gate is not
  a cold build of the workspace and the firmware. A change to the goals program's tooling.
- **The second runner-only failure**: systemd 255's `systemd-analyze verify` on the runner does
  not flag the misspelt directive `tools/endpoint-package.sh` plants to prove the check works.
  Not trivial; it matters only if CI's triggers come back.

## Note, 2026-12-21: a pull request's tests are split over three runners

The `wall-clock` group (decision 2) had grown to 78 tests that run one at a time for 422 to
432 s, which was the whole of the test step on a pull request that touches `chorus-server` and on
the nightly (runs 50850323379, 50853838295 and 50854965353, from their `gate-logs`). `ci.yml` now
runs the changed-only gate as three parts, each on a runner of its own: `CHORUS_TEST_PART=K/3`
gives part K the K-th slice of the selected tests (`cargo nextest run --partition slice:K/3`), and
part 1 runs every other step as well. nextest cuts the slices from the one list, so each test is
in exactly one.

- The group's rule holds: in each part its tests still run one at a time, and no two of them
  share a host.
- Every test runs as often as before, and with `fail-fast: false` a red run still names each
  failing test in each part.
- Only a change that selects `chorus-server` is split. For any other, and on a pull request
  labelled `full-gate`, parts 2 and 3 run no test. The nightly full gate is not split.
  (The next note splits the full gate, another way.)
- Whether parts 2 and 3 are needed at all is asked of `tools/changed.sh --rust`, the mapping the
  gate itself uses. The first version matched paths in `ci.yml`, and review found it missed
  `deploy/endpoint/client.conf`: part 1 would have run its slice and nobody the other two.
- The run prints each part's test count (`gate: tests: Summary`). `tools/gate-targets-test.sh`,
  which the nightly runs in `make verify`, holds the parts to 1 to N.

## Note, 2026-12-21: the full gate runs as parallel jobs

`make gate-full` was one serial job of 40 to 50 minutes, and a pull request labelled `full-gate`
held the merge queue for all of it. `nightly.yml` and a labelled pull request's `ci.yml` now run it
as seven jobs. `make gate-full` with nothing set still runs everything in one run, in the same order.

- **One list.** `FULL_STEPS` in `tools/gate.sh` names each step, its one part and the steps it needs
  before it; one run and every part read it. `tools/gate.sh` refuses, in every mode, a step in no
  part, in two, without code, or without what it needs before it in its part.
- **A part is one runner, and its steps still run one after another**, so nothing graded on time
  shares a host with anything it did not before. The tests stay whole, in a part of their own: they
  fit, and a slice would only add a job. The determinism claim (0020) is made as it was:
  the same script, the committed 100 repetitions, on one build, on two CPUs, alone on its host.
- **The cheap steps are the first part, `checks`, and the others start only when it passed.** That
  keeps decision 7: a failed lint is red in about 2 minutes. It costs every green run those
  minutes; starting everything at once was the alternative.
- **The last part, `verdict`, needs all the others.** It runs whatever became of them, is red unless
  each succeeded, holds their logs to the list (each step once, passed), and runs
  `firmware-profiles`, which needs the image logs of two parts.
- **A skipped step is red.** `alsa-null` and the endpoint packages' probe print SKIPPED and exit 0
  under CI without `libasound.so.2`, which the one job had only because Chromium's packages
  brought it. Their parts install it, and in the full gate a SKIPPED from either now fails.
- **The build cache** is still saved by one job on main, `app`, which builds the workspace, the
  images and the packages. When it is about to save a new one it also runs clippy once, whose
  half of the dependencies is otherwise built only in `checks`.

Measured: the step times are one serial nightly's, of 2026-12-21, 2,650 s in all. The job times,
setup included, are the first run of the parts, 50976098140 of 2026-12-22: green, 1,989 tests, and
13 min 54 s from the start of the first job to the end of the last.

| Part | Steps | Steps' time in one run | Job |
|---|---|---|---|
| `checks` | the conventions checks, `fmt`, `clippy` | 81 s | 110 s |
| `app` | the Home Assistant and web steps, `build`, `firmware-check`, the images, `endpoint-packages` | 640 s | 694 s |
| `test` | `test` | 433 s | 526 s |
| `determinism` | `determinism`, `verify`, `alsa-null` | 510 s | 583 s |
| `firmware` | the five board images | 507 s | 583 s |
| `emulator` | the emulator's image, `qemu-boot`, `ota-qemu` | 479 s | 568 s |
| `verdict` | `firmware-profiles` | 0 s | 24 s |

One run is one sample: a nightly's times vary by some minutes. `tools/gate-targets-test.sh` runs
every part and one run on stubs of their tools and compares the commands.

## Shortening the wall-clock chain (2026-12-21)

The chain is as long as the whole test step: 432.3 s of 432.308 s in run 50853838295, 422.4 s of
422.428 s in run 50882153405. Decision 2's group is for tests graded on time, so a test in it
that is not graded on time only makes the chain longer.

- `regress_0031_f1` leaves the group. Its 20.9 s was two reads that each ended at their 10 s
  read timeout, because the server keeps a connection open after `stream_end`. Each read now
  ends at `stream_end`, and a stream without one fails the test. The second client connects at
  once; its arrival, sent after its handshake, may land where the server used to discard it
  (ADR 0014, note of 2026-12-21), which `stream.rs`'s unit tests hold in every order. The
  timeouts left in it only bound a hang.
- Nine tests of `upnp_control_point` that listen to no audio and assert no time moved, with their
  helpers, to `upnp_protocol`, outside the group. Three single readings in two of them became
  waits for the same condition, with the same assertions after. These stayed in the group: the
  tests that capture a room's audio; the search and sixteen-renderer tests (answers inside MX, a
  burst inside one second); eventing and pause/seek (intervals); the metadata test (it must see
  the room playing inside a 3 s track); and both OpenHome tests without audio (each counts, once,
  the search answers that arrive within 1.1 s).
- A moved test that fails once because the host was busy goes back into the group.

## Note, 2026-12-22: the conventions checks run side by side

Every pull request waits for the conventions checks, and they ran one after another: 54 s of the
`checks` job of run 50983462125, of which `shell` is 18.5 s and `cppcheck` 11.1 s. `tools/gate.sh` now
runs them side by side, one for each processor, the two longest first, and reports them in the
order they had. Every check runs and is judged as before. They may share a host because each only
reads the tree, writes in a scratch directory of its own and is graded on no time: all of them at
once, three times, gave the same verdicts and left no file in the tree. A check that is killed
before it can say how it ended is red.

Measured on the pull request's own run, 50987241866: the conventions checks took about 41 s and not
54, the gate step 63 s and not 77, the job 97 s and not 110. It is no more than that because
`shell` already runs eight shellchecks at a time and the runner has four processors: what is left
is work, not waiting. One run of each is one sample.

`fmt` and `clippy` stay as they were, after them: `clippy` uses every processor itself. No other
step is run beside another; those that are graded on time still have the host to themselves.

## Note, 2026-12-22: the firmware check is a part of its own

`app` was the longest part of the full gate: 694 s in its first run, where the next two are 583 s.
`firmware-check`, 148 s of it, needs nothing the steps before it leave, so it is now the part
`endpoint`, the eighth job. The images and the packages stayed: `app` saves the build cache, and
they are half of what is in it.

Three of its scripts run the real server and built every test program of the workspace first; they
now build the programs alone (`build_once --bins`), here and in a pull request that touches
`firmware/`.

Measured on the pull request's own run, 50988917744, green: `endpoint` 212 s, `app` 542 s and not
694, and the longest part now `emulator` at 618 s (568 s in the first run: the runners differ by
that much). The run took 14 min 22 s, no less than before, because the parts waited up to 2 min 26 s
for a runner while other pull requests' full gates held them. Its longest chain, `checks`, `emulator`
and `verdict`, is 12 min 35 s of work. One run is one sample.

## Note, 2026-12-29: one crate of chorus's own is optimised in test builds

The owner allowed it for `chorus-decode` alone (#349); the choice for the other crates, under "Not
done here", stays open. `gapless_across_a_rate_change_keeps_every_frame` plays through the
resampler in real time. Unoptimised, that took 0.60 to 0.66 s for 0.68 s of audio on the
development host, so a slower runner played gaps (run 52628827750); optimised it takes 6 ms. The
crate decodes and resamples; the server's own code, whose scheduling the determinism step looks
at, is compiled as before.
