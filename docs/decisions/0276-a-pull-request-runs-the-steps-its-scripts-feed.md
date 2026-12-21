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
   gate's order (P15's option B table): `tools/image.sh` and `tools/zig-musl-cc.sh` run `image`;
   `tools/build-dir.sh` runs `image`, `soloist-image` and `soloist-lists`;
   `tools/soloist-image.sh` and `deploy/soloist/*` run `soloist-image` and `soloist-lists`;
   `tools/qemu-boot-run.sh` runs `build`, `firmware-esp32s3-qemu` and `qemu-boot`; `tools/qemu/*`
   runs those and `ota-qemu`; `tools/ota-qemu-run.sh` runs `build`, `firmware-esp32s3-qemu` and
   `ota-qemu`; `tools/endpoint-package.sh` runs `endpoint-packages`; `tools/web.sh` runs the app's
   `web-test` and `web-build`, as a `web/` change does. `tools/gate.sh changed` runs them after
   the other changed-only steps through `script_step`, the same code the full gate runs them
   with. `ci.yml` installs ESP-IDF, ccache and the emulator only when such a step needs them.
2. **A run over two minutes stays a warning.** Most mapped rows take 1.5 to 10 minutes; they
   warn as any slow changed-only run does and need no go-ahead.
3. **A pull request labelled `full-gate` runs the full gate.** `ci.yml` starts on the label and
   its job runs `make gate-full` in place of `make gate-quick`, after the same setup as
   `nightly.yml` (Chromium, ESP-IDF, ccache, the emulator; the pinned tools as before); a later
   push to that pull request runs the full gate again. It is not a call of `nightly.yml`: a
   reusable workflow's `uses:` names no commit, which the pins check refuses. The lead labels a pull request that changes
   `tools/gate.sh`, `tools/changed.sh`, `tools/lib.sh`, `tools/firmware-image.sh` or a workflow,
   the files that feed nearly every step and that no row maps. Any other label starts a run that
   cancels nothing and skips every job.
4. **The merge does not wait, as P15 recommended; overtaken the same day by 0283.** P15's item 3
   asked whether a `full-gate` pull request's merge should wait for its run, and the recommended
   answer was no, under 0140's rule that no merge waits for CI. Later on 2026-12-21,
   [0283](0283-a-merge-waits-for-its-pull-requests-ci.md) made every merge wait for its pull
   request's CI run, and the `full-gate` run is that run: a labelled pull request's merge waits
   about 45 minutes for it. Nothing here exempts it. Should the owner want item 3's answer kept,
   the lead removes the label once the full run has been read, before the merge queue takes the
   pull request, and the queue's candidate then runs the changed-only gate.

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
