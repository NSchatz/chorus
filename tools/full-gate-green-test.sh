#!/usr/bin/env bash
# tools/full-gate-green.sh, the release's question "did the full gate pass on this commit?", on a
# stub `gh` that answers as GitHub's REST API does: each case it must refuse, by name, and the
# ones it may pass. Then that nightly.yml still has the step names it reads and that release.yml
# asks before it builds. Needs no network.
#
#   bash tools/full-gate-green-test.sh
set -euo pipefail

cd "$(dirname "$0")/.."

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fails=0
pass() { echo "ok   $1"; }
fail() {
    echo "FAIL $1: $2" >&2
    fails=$((fails + 1))
}

SHA=1111111111111111111111111111111111111111
OTHER=2222222222222222222222222222222222222222

# `gh api <path>`: $API/runs.json for the runs of nightly.yml, $API/jobs-<id>.json for a run's
# jobs; a file that is absent is an API error.
mkdir "$T/bin"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
[ "$1" = api ] || exit 64
case "$2" in
    repos/o/r/actions/workflows/nightly.yml/runs\?head_sha=*) f="$API/runs.json" ;;
    repos/o/r/actions/runs/*/jobs\?*) f="${2#repos/o/r/actions/runs/}"; f="$API/jobs-${f%%/*}.json" ;;
    *) echo "unexpected call: $*" >&2; exit 64 ;;
esac
[ -e "$f" ] || { echo "gh: Bad Gateway (HTTP 502)" >&2; exit 1; }
cat "$f"
STUB
chmod +x "$T/bin/gh"

# api <run>...: a fresh API whose list holds these runs, each
# "<id> <status> <conclusion> <started> <event> <head sha>".
api() {
    API="$(mktemp -d "$T/api.XXXX")"
    export API
    local r
    for r in "$@"; do
        jq -n --arg r "$r" '$r | split(" ") | {id: (.[0] | tonumber), status: .[1],
            conclusion: (if .[2] == "null" then null else .[2] end), run_started_at: .[3], event: .[4],
            head_sha: .[5]}'
    done | jq -s '{total_count: length, workflow_runs: .}' > "$API/runs.json"
}
# jobs <id> <make gate-full's conclusion> <Emulator soak's conclusion>, null for none
jobs() {
    jq -n --arg g "$2" --arg s "$3" 'def c($v): if $v == "null" then null else $v end;
        {total_count: 1, jobs: [{name: "make gate-full (nightly)", steps: [
        {name: "Check out", conclusion: "success"}, {name: "make gate-full", conclusion: c($g)},
        {name: "Emulator soak", conclusion: c($s)}]}]}' > "$API/jobs-$1.json"
}
# expect <case> <0|1|2|3> <text> [<commit>]
expect() {
    local got=0
    PATH="$T/bin:$PATH" GH_REPO=o/r bash tools/full-gate-green.sh "${4-$SHA}" > "$T/out" 2>&1 || got=$?
    if [ "$got" != "$2" ]; then
        fail "$1" "exit $got, not $2: $(cat "$T/out")"
    elif ! grep -q -F -- "$3" "$T/out"; then
        fail "$1" "did not print '$3': $(cat "$T/out")"
    else
        pass "$1"
    fi
}

D1=2026-12-20T07:41:00Z
D2=2026-12-21T07:41:00Z

api "10 completed success $D1 schedule $SHA"
jobs 10 success skipped
expect green_nightly_passes 0 "green on $SHA (run 10)"

api "10 completed success $D1 workflow_dispatch $SHA"
jobs 10 success skipped
expect green_by_hand_passes 0 "green on $SHA (run 10)"

api
expect no_run_refuses 3 "no full-gate run found for $SHA"

api "10 completed success $D1 schedule $OTHER"
jobs 10 success skipped
expect another_commits_run_refuses 3 "no full-gate run found"

api "10 completed success $D1 pull_request $SHA"
jobs 10 success skipped
expect another_event_refuses 3 "no full-gate run found"

for status in queued in_progress waiting; do
    api "11 $status null $D2 workflow_dispatch $SHA" "10 completed success $D1 schedule $SHA"
    jobs 10 success skipped
    expect "${status}_refuses_beside_a_green_run" 3 "in progress ($status, run 11)"
done

for conclusion in failure cancelled timed_out; do
    api "10 completed $conclusion $D1 schedule $SHA"
    jobs 10 "$conclusion" skipped
    expect "${conclusion}_refuses" 1 "is not green (run 10: $conclusion"
done

api "10 completed failure $D1 schedule $SHA"
jobs 10 skipped skipped
expect setup_failure_refuses 1 "is not green (run 10: failure, make gate-full: skipped)"

api "10 completed success $D1 schedule $SHA" "11 completed failure $D2 schedule $SHA"
jobs 10 success skipped
jobs 11 failure skipped
expect red_after_green_refuses 1 "is not green (run 11"

api "10 completed failure $D1 schedule $SHA" "11 completed success $D2 workflow_dispatch $SHA"
jobs 10 failure skipped
jobs 11 success skipped
expect green_after_red_passes 0 "(run 11)"

api "10 completed success $D1 workflow_dispatch $SHA"
jobs 10 skipped success
expect only_a_soak_refuses 3 "only emulator soaks"

api "10 completed success $D1 schedule $SHA" "11 completed success $D2 workflow_dispatch $SHA"
jobs 10 success skipped
jobs 11 skipped success
expect a_soak_is_passed_over 0 "(run 10)"
jobs 11 skipped failure
expect a_failed_soak_is_passed_over 0 "(run 10)"

# The newest run ended with neither step done (a lost runner, a cancel): it is not a soak, and
# the older green run beside it does not count.
while read -r gate soak; do
    api "10 completed success $D1 schedule $SHA" "11 completed failure $D2 schedule $SHA"
    jobs 10 success skipped
    jobs 11 "$gate" "$soak"
    expect "newest_run_ended_${gate}_${soak}_refuses" 1 "is not green (run 11: failure, make gate-full: $gate)"
done <<'CASES'
null null
failure null
cancelled cancelled
skipped cancelled
skipped null
CASES

api "10 completed success $D1 schedule $SHA"
jq -n '{jobs: [{name: "renamed", steps: [{name: "make all", conclusion: "success"}]}]}' > "$API/jobs-10.json"
expect a_run_without_the_gate_step_refuses 1 "make gate-full: absent"

api
rm "$API/runs.json"
expect api_error_on_the_runs_refuses 2 "GitHub API error listing"

api "10 completed success $D1 schedule $SHA"
expect api_error_on_the_jobs_refuses 2 "GitHub API error reading the jobs of run 10"

api
echo '{"message": "rate limited"}' > "$API/runs.json"
expect an_unreadable_list_refuses 2 "does not read"
echo '<html>' > "$API/runs.json"
expect a_list_that_is_not_json_refuses 2 "does not read"
: > "$API/runs.json"
expect an_empty_answer_refuses 2 "REFUSED"

api "10 completed success $D1 schedule $SHA"
echo '{"message": "rate limited"}' > "$API/jobs-10.json"
expect unreadable_jobs_refuse 2 "does not read"
: > "$API/jobs-10.json"
expect empty_jobs_refuse 2 "REFUSED"

expect a_short_sha_refuses 1 "is not a full commit SHA" abc123

n=nightly_has_the_steps_it_reads
if [ "$(grep -c -x -E '      - name: (make gate-full|Emulator soak)' .github/workflows/nightly.yml)" = 2 ]; then
    pass "$n"
else
    fail "$n" "nightly.yml does not have one 'make gate-full' and one 'Emulator soak' step; tools/full-gate-green.sh reads both"
fi

# Only a dry run goes on without a green gate.
n=release_asks_before_it_builds
rel=.github/workflows/release.yml
gate="$(awk '/^  gate:$/ {on = 1; print; next} on && /^  [a-z]/ {exit} on' "$rel")"
dry="$(grep -A1 'DRY_RUN:' <<< "$gate")"
# shellcheck disable=SC2016 # the workflow's own text
want_dry='          DRY_RUN: >-
            ${{ github.event_name == '"'workflow_dispatch'"' && inputs.dry-run }}'
build="$(awk '/^  build:$/ {on = 1; print; next} on && /^  [a-z]/ {exit} on' "$rel")"
# shellcheck disable=SC2016 # the workflow's own text
want='          if bash tools/full-gate-green.sh "$(git rev-parse HEAD)"; then
            exit 0
          fi
          if [ "$DRY_RUN" = true ]; then'
if ! grep -qx '    needs: gate' <<< "$build"; then
    fail "$n" "$rel's build job does not need the gate job"
elif [[ "$gate" != *"$want"* ]] || [ "$(tail -n 1 <<< "$(grep . <<< "$gate")")" != '          exit 1' ]; then
    fail "$n" "$rel's gate job does not refuse when tools/full-gate-green.sh does"
elif [ "$dry" != "$want_dry" ]; then
    fail "$n" "$rel's gate job takes a real release for a dry run: $dry"
else
    pass "$n"
fi

if [ "$fails" -ne 0 ]; then
    echo "full gate: $fails failed" >&2
    exit 1
fi
