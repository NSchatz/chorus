# 0276: a pull request that changes a gate step's script runs that step, and one labelled full-gate runs the full gate

- Status: decided by the owner, 2026-12-21 (standing approval of P15's recommendation);
  accepts `docs/proposals/P15-tools-changes-run-their-steps.md`, option C
- Recorded by: chorus's lead session, in the pull request that proposed P15 and implements it
- Implemented in: `tools/changed.sh`, `tools/gate.sh` (changed mode and `script_step`),
  `tools/gate-targets-test.sh`, `.github/workflows/ci.yml`, the `full-gate` label
- Amends: [0140](0140-ci-is-the-gate.md) and the owner's decision of 2026-10-06 (a pull request
  runs only what it touches): a gate step's own script now counts as something it touches

## Context

P15 found that a pull request changing the script behind a gate step (`tools/image.sh`,
`tools/qemu-boot-run.sh`, `tools/gate.sh`) ran only the conventions checks, so the step first ran
in the nightly on main. 10 of the 22 red nightlies of the 40 before 2026-12-21 failed in the
`image` or `qemu-boot` step. P15 gives the evidence and the step costs.

## Decision

1. **A changed step script runs its step.** `tools/changed.sh` prints `step <name>` for each
   full-gate step whose own script changed, with the steps it needs before it, in the full
   gate's order (P15's option B table, completed in review): `tools/image.sh`,
   `tools/zig-musl-cc.sh` and `deploy/compose.yaml` run `image`; `tools/build-dir.sh`,
   `tools/soloist-image.sh`, `tools/soloist-image-test.py`, `tools/soloist-lists.py` and
   `deploy/soloist/*` run `image`, `soloist-image` and `soloist-lists` (`soloist-lists` refuses
   unless both images' trees exist); `tools/qemu-boot-run.sh` runs `build`,
   `firmware-esp32s3-qemu` and `qemu-boot`; `tools/qemu/*` and `tools/qemu-env.sh` run those
   and `ota-qemu`; `tools/ota-qemu-run.sh` and `tools/firmware-stage.sh` run `build`,
   `firmware-esp32s3-qemu` and `ota-qemu`; `tools/endpoint-package.sh` runs
   `endpoint-packages`; `tools/web.sh` runs the app's
   `web-test` and `web-build`, as a `web/` change does. `tools/gate.sh changed` runs them after
   the other changed-only steps through `script_step`, the same code the full gate runs them
   with. `ci.yml` installs ESP-IDF, ccache and the emulator only when such a step needs them.
2. **A run over two minutes stays a warning.** Most mapped rows take 1.5 to 10 minutes; they
   warn as any slow changed-only run does and need no go-ahead.
3. **A pull request labelled `full-gate` runs the full gate.** `ci.yml` starts on the label and
   its job runs `make gate-full` in place of `make gate-quick`, after the same setup as
   `nightly.yml` (Chromium, ESP-IDF, ccache, the emulator; the pinned tools as before); a later
   push to that pull request runs the full gate again. It is not a call of `nightly.yml`: a
   reusable workflow's `uses:` names no commit, which the pins check refuses. The lead labels a
   pull request that changes `tools/gate.sh`, `tools/changed.sh`, `tools/lib.sh`,
   `tools/firmware-image.sh` or a workflow, the files that feed nearly every step and that no
   row maps. Any other label starts a run that cancels nothing and skips the job; removing a
   label starts no run. The merge queue reads the newest run of each workflow on the candidate
   commit, so neither another label's skipped run nor a changed-only run the full gate
   cancelled holds the pull request.
4. **A `full-gate` pull request's merge waits for its full run.** P15's item 3 asked whether it
   should, and the recommended answer was no, under 0140's rule that no merge waits for CI. Later
   on 2026-12-21 the owner, asked directly, decided that every merge waits for its pull request's
   CI ([0283](0283-a-merge-waits-for-its-pull-requests-ci.md)), and the `full-gate` run is that
   run. The lead session settled the overlap the same day in favour of 0283, the owner's direct
   and later answer: no exemption, and a labelled pull request waits about 45 minutes. The label
   is rare (a change to the gate's own machinery), so the wait is too; the label is not removed
   to skip it.

## Consequences

- A pull request touching a mapped script costs 1.5 to 10 minutes instead of about 1; one with
  the label about 45. Pull requests touching neither cost nothing more.
- The full gate's run on a pull request is in that pull request's concurrency group, as its
  changed-only run is, so it never waits on or displaces a night, and a new push cancels it.
- `ci.yml` repeats `nightly.yml`'s setup steps for it; a change to one belongs in both.
- `tools/gate-targets-test.sh` holds the table (every row, in a throwaway repository), that
  `tools/gate.sh` runs every step `tools/changed.sh` can name, and the label's wiring.

## What was not chosen

- **A: keep it as it is.** A broken step script stays a red night and a fix-forward.
- **B alone.** It leaves `tools/gate.sh`, `tools/changed.sh`, `tools/lib.sh` and
  `tools/firmware-image.sh` tested only by the nightly.
- **A full gate for every change to those files by rule.** P15 recommended against it; the
  label keeps it the lead's call.

## What was read

At `origin/main` 90b976b, 2026-12-21: P15, `tools/changed.sh`, `tools/gate.sh`,
`tools/gate-targets-test.sh`, `tools/lib.sh`, `.github/workflows/ci.yml`,
`.github/workflows/nightly.yml`, `tools/conventions/check-adrs.sh`,
`docs/decisions/0140-ci-is-the-gate.md` and `docs/working-agreement.md`; at `origin/main`
be9b546, `docs/decisions/0283-a-merge-waits-for-its-pull-requests-ci.md`. No outside source.

## Note, 2026-12-21: a dev-dependency is followed once

`tools/changed.sh` followed every kind of dependency as far as it went. `chorus-control`'s tests
use `chorus-server`, so a change to the server selected `chorus-control`, and through it the
Linux client, the MQTT publisher, `chorusctl` and the Soloist crates, none of which can contain
the changed code. It now follows normal and build dependencies as far as they go, then adds the
crates whose tests use any of those. A `chorus-server` change selects 2 crates and not 8, a
`chorus-ctl` one 2 and not 8, a `chorus-protocol` one 8 and not 13; a `chorus-control` one still
selects 8. The nightly tests the whole workspace, as before.

## Note, 2026-12-21: the full gate on a labelled pull request is parallel jobs

A labelled pull request's full gate runs in jobs of its own in `ci.yml` (`full-checks`, `full-parts`
and `full-verdict`), the same parts as `nightly.yml`'s, and the changed-only job is skipped. The
wait of decision 4 is an estimated 15 minutes and not 45 (0112's note of the same day has the
parts and the times). `tools/gate-targets-test.sh` now compares the two workflows' jobs, so a
change to one that is not in both fails.

## Note, 2026-12-22: reads no manifest shows

The review of the note above found tests that read files of a tree they do not depend on, so a pull
request that broke them was green and the nightly was not. `tools/changed.sh` now names them:

- any crate's Rust source selects `chorus-audio-path`, whose tests scan all of them for a settable
  clock on the audio path. It has no dependency, so this costs seconds;
- `firmware/` selects `chorus-protocol`, whose `firmware_session` holds a session with the
  endpoint built from that tree, and so does a shared file `firmware/` names (its longest test
  took 48 s in CI). A firmware pull request ran no Rust test before;
- `crates/client-linux/src/sync.rs` selects the firmware's host suites, one of which compares its
  constants, and `crates/server/src/metrics.rs` the Home Assistant suites, which parse it;
- the documents and the unit file that tests compare with the program: `docs/chorusctl.md`,
  `docs/mqtt.md`, the two generated
  `docs/measurements/*-sim.md`, the `rig3-*.md` reports beside them, `docs/control-page.md` (the
  server embeds it), `docs/control-plane.md`, `docs/chimes.md`, ADR 0103 and
  `deploy/endpoint/chorus-client.service`.

The crates picked this way are picked alone: their tests read the files, they do not contain them.

**Left to the nightly:** three suites of `chorus-server` also build the endpoint (`adoption`,
`firmware_install` and `metrics_scrape`). Selecting the server for every firmware change would
add its whole suite, over 4 minutes on three runners, to reach them. So are the four
capture scripts under `tools/` that `chirp_pairs_with_lag` reads, for the same reason, and a
server change against `firmware/tests/{session-outage,identity-session,dsp-session}.sh`, which
run in `firmware-check`.
