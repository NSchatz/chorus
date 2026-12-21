# 0283: a pull request merges when an independent reviewer passes it and its CI run is green, through the merge queue

- Status: decided by the owner, 2026-12-21; amends decision 2 of 0140 (a merge did not wait for
  CI)
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: the lead session's merge queue (outside this repository), whose gate for chorus
  waits for every `pull_request` run on the merge candidate's commit and passes only when all
  succeed; `CLAUDE.md`, `README.md` and `docs/conventions.md` say the same

## Context

ADR 0140 made CI the gate and let a pull request merge as soon as an independent reviewer passed
it, with CI as evidence rather than a merge condition. Since 2026-12-20 chorus's changes merge
through the owner's pipeline's merge queue, which merges `main` into the pull request, gates the
result and merges exactly what passed. The development host runs no gate (0140, decision 4), so
the queue's gate for chorus is the pull request's own CI run on that candidate.

That wait caught a real gap on its first night: #272 was held because 8 unrelated server tests
failed on CI, which cloned the ESP-IDF crypto sources only for firmware paths; #274 fixed it and
#272 then merged green. Without the wait, #272 would have merged and turned `main` red.

## Decision

1. **A pull request merges when an independent reviewer passes it and its CI run is green.**
   The merge goes through the merge queue, which pushes the candidate (the pull request with
   `main` merged in) when it differs from the branch's head, waits for every `pull_request` run
   on that commit, and merges only when all succeeded. A red run holds the pull request with its
   reason; it is fixed and retried, never merged around.
2. **One rerun of the failed jobs before a hold.** A run that failed is rerun once on the same
   commit (`gh run rerun --failed`) before the pull request is held, so a single flake does not
   hold a change; a flake that repeats is a task of its own.
3. **Everything else in 0140 stands**: CI is the gate, `main` and the nightly still run it, a red
   `main` or night still gets a fix-forward task, and nothing gates on the development host.

## Why

The owner chose it on 2026-12-21, asked directly whether the queue should keep waiting for CI or
merge without waiting as 0140 said. The one rerun before a hold (decision 2) is the lead
session's own, made when the queue's first hold re-read the same failed run rather than trying
again; it changes no rule the owner set. A pull request's CI runs only what its change touches and
targets two minutes, so the wait is short, and it keeps a red `main` from being the first place a
change is built.

## What was not chosen

- **Merging without waiting (0140 as it was)**: a gap like #272's reaches `main` and every pull
  request after it inherits the red until a fix-forward lands.
- **The queue running the gate on the development host**: 0140, decision 4.

## What was read

Local files and this repository's own GitHub records only. At `origin/main` 7389c04, read
2026-12-21: `docs/decisions/0140-ci-is-the-gate.md`, `CLAUDE.md`, `README.md`,
`docs/conventions.md`, `docs/working-agreement.md`; pull requests #272 and #274 and their runs.
