#!/usr/bin/env bash
# Did the full gate pass on this exact commit? release.yml asks before it builds a release
# (docs/release.md, "Which run counts"; ADR 0235's note of 2026-12-21). Exit 0 only for yes; 3 when no run
# has answered yet (none was started, or one is in progress), 2 when GitHub's answer is an error
# or does not read, 1 for every other no.
#
#   GH_REPO=<owner>/<repo> bash tools/full-gate-green.sh <40-hex commit>
#
# What counts is a run of nightly.yml, scheduled or by hand, whose head commit is this one: the
# newest that was a gate run must have succeeded, and so must every part of it. The parts are the
# ones this checkout's tools/gate.sh names (`tools/gate.sh parts`), each one job, `make gate-full:
# <part>`, with its `make gate-full` step run. The last part, verdict, is already red unless the
# others passed; they are read here too, so a verdict that stopped looking, or a part that was
# skipped, renamed, dropped or added without its list, refuses. A run by hand can be an emulator
# soak instead, green without a gate: one that skipped every gate job and whose `Emulator soak`
# step ran to an end, pass or fail, is passed over, and no other. ci.yml's runs never count: a push
# runs the changed-only gate, and a pull request labelled full-gate runs the full one on another
# commit than the squash merge.
#
# A run from before the parts (one job, `make gate-full (nightly)`) refuses: it cannot show them.
# release.yml runs the tagged commit's own copy of this script, so a commit that old is asked its
# own question, by the script it came with.
#
# It fails closed, by name: no run, an unfinished run, a red one, or an answer from GitHub that
# is an error or does not read.
set -euo pipefail

refuse() {
    echo "full-gate: REFUSED: $*" >&2
    exit 1
}
# GitHub gave no answer that reads.
unread() {
    echo "full-gate: REFUSED: $*" >&2
    exit 2
}
# Nothing red, only no answer yet.
not_yet() {
    echo "full-gate: REFUSED: $*" >&2
    exit 3
}
sha="${1:-}"
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || refuse "'$sha' is not a full commit SHA"
repo="${GH_REPO:?full-gate: GH_REPO=<owner>/<repo> is not set}"
parts="$(bash "$(dirname "$0")/gate.sh" parts)" && [ -n "$parts" ] || refuse "tools/gate.sh does not name its parts"
how="run the full gate on it: gh workflow run nightly.yml --ref <main or the tag, at this commit>"

runs="$(gh api "repos/$repo/actions/workflows/nightly.yml/runs?head_sha=$sha&per_page=100")" ||
    unread "GitHub API error listing the full-gate runs of $sha"
# "<id> <status> <conclusion>" of this commit's runs, newest start first.
list="$(jq -er --arg sha "$sha" '
    if (.workflow_runs | type) != "array" then error("no workflow_runs") else . end
    | [.workflow_runs[] | select(.head_sha == $sha and (.event == "schedule" or .event == "workflow_dispatch"))]
    | sort_by(.run_started_at) | reverse
    | map("\(.id) \(.status) \(.conclusion)") | join("\n")' <<< "$runs")" ||
    unread "GitHub's list of the full-gate runs of $sha does not read"
[ -n "$list" ] || not_yet "no full-gate run found for $sha; $how"

while read -r id status _; do
    [ "$status" = completed ] || not_yet "a full-gate run of $sha is in progress ($status, run $id); wait for it"
done <<< "$list"

while read -r id _ conclusion; do
    jobs="$(gh api "repos/$repo/actions/runs/$id/jobs?per_page=100")" ||
        unread "GitHub API error reading the jobs of run $id"
    # "soak", or what is not green about the gate's jobs, a line each; "green" when nothing is.
    verdict="$(jq -er --arg parts "$parts" '
        if (.jobs | type) != "array" then error("no jobs") else . end
        | def step($n): [.steps[]? | select(.name == $n) | .conclusion] | if length == 1 then .[0] else "absent" end;
        ([.jobs[] | select(.name | startswith("make gate-full"))]) as $gate
        | ($parts | split("\n") | map("make gate-full: " + .)) as $want
        | if ($gate | length) > 0 and all($gate[]; .conclusion == "skipped")
            and any(.jobs[]; step("Emulator soak") | . == "success" or . == "failure")
          then "soak"
          else [($want[] as $n | [$gate[] | select(.name == $n)]
                | if length == 0 then "\($n): absent"
                  elif length > 1 then "\($n): \(length) jobs"
                  elif .[0].conclusion != "success" then "\($n): \(.[0].conclusion)"
                  elif (.[0] | step("make gate-full")) != "success"
                  then "\($n): its make gate-full step: \(.[0] | step("make gate-full"))"
                  else empty end),
                ($gate[].name | select(IN($want[]) | not) | "\(.): not a part tools/gate.sh names")]
            | if length == 0 then "green" else join("; ") end
          end' <<< "$jobs")" ||
        unread "GitHub's answer about the jobs of run $id does not read"
    if [ "$verdict" = soak ]; then
        echo "full-gate: run $id was an emulator soak, not a gate; passed over"
        continue
    fi
    [ "$conclusion" = success ] && [ "$verdict" = green ] ||
        refuse "the newest full-gate run of $sha is not green (run $id: $conclusion; $verdict)"
    echo "full-gate: green on $sha (run $id)"
    exit 0
done <<< "$list"
not_yet "no full-gate run found for $sha, only emulator soaks; $how"
