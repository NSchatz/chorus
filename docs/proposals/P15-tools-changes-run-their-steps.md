# P15: A pull request that changes a gate step's script runs that step

- Decisions: `docs/decisions/0276-a-pull-request-runs-the-steps-its-scripts-feed.md`
  (proposed 2026-12-21 by chorus's lead session, for the owner)
- Status: DECIDED (2026-12-21, the owner's standing approval): option C as the Recommendation
  describes, with the recommended answer to each item of "What the owner decides" (an
  over-two-minute mapped run stays a warning; a `full-gate` run does not hold the merge).
  Implemented in the same pull request. Item 3's answer was given under 0140's merge rule; ADR
  0283, the same day, makes every merge wait for its pull request's CI, a `full-gate` run
  included, and ADR 0276 item 4 keeps that wait.
- If deferred: nothing changes; a `tools/` change keeps meeting its step first in the nightly
- Builds on: ADR 0140 (CI is the gate) and the owner's decision of 2026-10-06 that a pull
  request runs only what it touches (`docs/working-agreement.md`), `tools/changed.sh`,
  `tools/gate.sh changed`

## Question

Should a pull request that changes the script behind a gate step run that step, not only the
conventions checks?

Today `tools/changed.sh` prints nothing for a `tools/` script ("Anything else (docs, tools,
workflows) prints nothing: the conventions checks ... are what hold those"; only a `.conf` file
under `tools/` can reach a crate or the firmware, through the code that names it). So a pull request
that rewrites `tools/image.sh` or `tools/qemu-boot-run.sh` is green after shellcheck and the
other conventions checks, and the step itself first runs in the nightly, on `main`.

## What happened (2026-12-21, UTC)

- #267 changed `tools/image.sh` (the free-port helper) and #271 changed
  `tools/qemu-boot-run.sh` and `tools/qemu/lib.sh`. Their pull request runs ran the conventions
  checks, printed `gate: nothing to build or test` and passed in about a minute; the first
  real run of either is the next nightly. Both were reviewed and tested by hand, so this is a
  gap in the gate, not a known bug.
- #269 changed `tools/gate.sh` itself (and the `Makefile`). A mistake there would have turned
  every nightly red, and no pull request run would have seen it.
- Of the 40 nightlies before 2026-12-21, 22 were red, and 10 of those failed in the `image` or
  `qemu-boot` step (most of them the free-port race #267 fixed in `tools/image.sh`). A fix to one
  of those scripts is exactly the change that today reaches its step only after it merges.

## Constraints that bind every option

- **What a pull request runs.** ADR 0140 made CI the gate; the owner's decision of 2026-10-06
  (`docs/working-agreement.md`, `.github/workflows/ci.yml`) narrowed a pull request's run to
  what its change touches, in 2 minutes or less, with a warning (not a failure) when over. The
  full gate runs nightly on `main`.
- **Merging.** CLAUDE.md and ADR 0140: a reviewed pull request is squash-merged without
  waiting for CI.
- **Step costs** (nightly of 2026-12-19, green, run 50493685699): conventions checks about 50 s
  in all; `build` 63 s; `firmware-esp32s3-qemu` 100 s; `qemu-boot` 16 s and `ota-qemu` 373 s,
  each after `build` (both scripts run `build_once`, `tools/lib.sh`, and start the workspace's
  `chorus-server`) and the emulator's image; `image` 71 s (it builds its own release server in a
  throwaway directory and needs no other step); `soloist-image` 29 s; `endpoint-packages`
  141 s. The whole nightly took about 45 minutes.
- **CLAUDE.md.** No gate runs on a development host; this is about CI only.

## Options

**A. Keep it as it is.** Cost: none. A broken step script is found the next night and fixed
forward. Risk: a red night per such mistake, and a fix-forward under pressure.

**B. Map each step script to its step.** `tools/changed.sh` prints a `step <name>` line for a
changed step script, and `tools/gate.sh changed` runs those steps after the conventions checks:

| Changed path | Steps run | About (with the conventions checks) |
|---|---|---|
| `tools/image.sh`, `tools/zig-musl-cc.sh`, `deploy/compose.yaml` | `image` | 2 min |
| `tools/build-dir.sh`, `tools/soloist-image.sh`, `tools/soloist-image-test.py`, `tools/soloist-lists.py`, `deploy/soloist/*` | `image`, `soloist-image`, `soloist-lists` (`soloist-lists` reads both images' trees) | 2.5 min |
| `tools/qemu-boot-run.sh` | `build`, `firmware-esp32s3-qemu`, `qemu-boot` | 4 min |
| `tools/qemu/*`, `tools/qemu-env.sh` | `build`, `firmware-esp32s3-qemu`, `qemu-boot`, `ota-qemu` | 10 min |
| `tools/ota-qemu-run.sh`, `tools/firmware-stage.sh` | `build`, `firmware-esp32s3-qemu`, `ota-qemu` | 10 min |
| `tools/web.sh` | `web-test`, `web-build` (as for `web/`; not `web-live` or `web-smoke`, which need the built server) | 1.5 min |
| `tools/endpoint-package.sh` | `endpoint-packages` | 3 min |

Cost: such a pull request takes 1.5 to 4 minutes instead of about 1, and 10 when `ota-qemu` runs;
five of the seven rows are over the two-minute target and warn. Most pull requests touch none of
these and cost nothing more. Out of scope: `tools/gate.sh`, `tools/changed.sh` and `tools/lib.sh`,
which feed nearly every step, and `tools/firmware-image.sh`, which builds every `firmware-esp32s3-*`
image (about 10 minutes for the six) and both emulator steps; their only full test is the full gate
(option C).

**C. B, plus a full gate on request.** A pull request labelled `full-gate` runs `make gate-full`
(about 45 minutes) instead of `gate-quick`; the lead labels one that changes `tools/gate.sh`,
`tools/changed.sh`, `tools/lib.sh`, `tools/firmware-image.sh` or a workflow. Cost: 45 runner minutes
per such pull request, a handful a month. As written, the run is evidence for the reviewer and the
merge does not wait for it (CLAUDE.md); making the merge wait is a change to that rule, item 3
below.

## Recommendation

**C.** B closes the gap for the steps that fail most, at a cost only the pull requests that
change them pay. The label covers the files B cannot map (`tools/gate.sh`, `tools/changed.sh`,
`tools/lib.sh`, `tools/firmware-image.sh`) without making every gate change slow by rule.

## What the owner decides

1. A, B or C.
2. Whether an over-two-minute pull request for a mapped step stays a warning (recommended) or
   needs the owner's go-ahead.
3. For C: whether a `full-gate` pull request's merge waits for its run (safer for a change to
   the gate itself, but a change to the "without waiting for CI" rule).

Decided 2026-12-21 as recommended: C, a warning, and no wait. The pull request that proposed
this document also implements it (ADR 0276).

## What was read

Local files and this repository's own GitHub records only; no web page and no outside source.
At `origin/main` f20a686, read 2026-12-21: `tools/changed.sh`, `tools/gate.sh` (the changed mode and
the step list), `tools/lib.sh` (`build_once`), `tools/image.sh`, `tools/qemu-boot-run.sh`,
`tools/ota-qemu-run.sh`, `tools/qemu/lib.sh`, `tools/firmware-image.sh`,
`.github/workflows/ci.yml`, `docs/decisions/0140-ci-is-the-gate.md`, `docs/working-agreement.md`
and CLAUDE.md. GitHub: pull requests #267, #269 and #271 and their `ci` runs, the nightly run
50493685699 (step times) and `gh run list -w nightly` for the 40 nightlies before 2026-12-21.
