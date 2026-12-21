# P15: A pull request that changes a gate step's script runs that step

- Decisions: none yet (proposed 2026-12-21 by chorus's lead session, for the owner)
- Status: PROPOSED
- If deferred: nothing changes; a `tools/` change keeps meeting its step first in the nightly
- Builds on: ADR 0140 (CI is the gate), `tools/changed.sh`, `tools/gate.sh changed`

## Question

Should a pull request that changes the script behind a gate step run that step, not only the
conventions checks?

Today `tools/changed.sh` prints nothing for a `tools/` path ("Anything else (docs, tools,
workflows) prints nothing: the conventions checks ... are what hold those"). So a pull request
that rewrites `tools/image.sh` or `tools/qemu-boot-run.sh` is green after shellcheck and the
other conventions checks, and the step itself first runs in the nightly, on `main`.

## What happened (2026-12-20 and 21)

- #267 changed `tools/image.sh` (the free-port helper) and #271 changed
  `tools/qemu-boot-run.sh` and `tools/qemu/lib.sh`. Both merged on conventions alone; the first
  real run of either is the next nightly. Both were reviewed and tested by hand, so this is a
  gap in the gate, not a known bug.
- #269 changed `tools/gate.sh` itself. A mistake there would have turned every nightly red, and
  no pull request run would have seen it.
- Of the 40 nightlies before 2026-12-21, 22 were red, and 10 of those failed in the `image` or
  `qemu-boot` step (most of them the free-port race #267 fixed in `tools/image.sh`). A fix to one
  of those scripts is exactly the change that today reaches its step only after it merges.

## Constraints that bind every option

- **ADR 0140.** A pull request runs only what its change touches, in 2 minutes or less, with a
  warning (not a failure) when over. The full gate runs nightly on `main`.
- **Step costs** (nightly of 2026-12-19, green): `qemu-boot` 16 s after its image
  (`firmware-esp32s3-qemu`, 100 s); `image` 71 s (after `build`, 63 s); `soloist-image` 29 s;
  `web-smoke` 18 s; `ota-qemu` 373 s; `determinism` 404 s; `test` 433 s.
- **CLAUDE.md.** No gate runs on a development host; this is about CI only.

## Options

**A. Keep it as it is.** Cost: none. A broken step script is found the next night and fixed
forward. Risk: a red night per such mistake, and a fix-forward under pressure.

**B. Map each step script to its step.** `tools/changed.sh` prints a `step <name>` line for a
changed step script, and `tools/gate.sh changed` runs those steps after the conventions checks:

| Changed path | Steps run |
|---|---|
| `tools/image.sh` | `build`, `image` |
| `tools/soloist-image.sh`, `deploy/soloist/*` | `soloist-image` |
| `tools/qemu-boot-run.sh`, `tools/qemu/*` | `firmware-esp32s3-qemu`, `qemu-boot` |
| `tools/ota-qemu-run.sh` | `firmware-esp32s3-qemu`, `ota-qemu` |
| `tools/web.sh` | the `web` steps (already mapped for `web/`) |
| `tools/endpoint-package.sh` | `endpoint-packages` |

Cost: such a pull request takes 2 to 3 minutes instead of 1.5 (over the target, so a warning),
and up to 8 for `ota-qemu`. Most pull requests touch none of these and cost nothing more.
`tools/gate.sh` itself is not mapped: its only full test is the full gate.

**C. B, plus a full gate on request.** A pull request labelled `full-gate` runs `make gate-full`
(about 40 minutes) instead of `gate-quick`; the lead labels one that changes `tools/gate.sh`,
`tools/changed.sh` or a workflow. Cost: 40 runner minutes per such pull request, a handful a
month; the merge waits for it.

## Recommendation

**C.** B closes the gap for the steps that fail most, at a cost only the pull requests that
change them pay. The label covers the one file B cannot map, the gate itself, without making
every gate change slow by rule.

## What the owner decides

1. A, B or C.
2. Whether an over-two-minute pull request for a mapped step stays a warning (recommended) or
   needs the owner's go-ahead.

Nothing is built until the owner decides; this pull request adds only this document.
