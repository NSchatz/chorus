#!/usr/bin/env bash
# tools/full-gate-green.sh, the release's question "did the full gate pass on this commit?", on a
# stub `gh` that answers as GitHub's REST API does: each case it must refuse, by name, and the
# ones it may pass. Then that nightly.yml still has the job and step names it reads and that release.yml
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
mapfile -t PARTS < <(bash tools/gate.sh parts)
# jobs <id> [<part>=<job>[/<step>]]...: a gate run whose parts all succeeded, but for the ones
# named: that job's conclusion, and its `make gate-full` step's (the job's when not given); `gone`
# leaves the job out. The soak job is there, skipped, as GitHub lists it.
jobs() {
    local id="$1" p c
    shift
    local -A as=()
    for c in "$@"; do as[${c%%=*}]="${c#*=}"; done
    for p in "${PARTS[@]}"; do
        c="${as[$p]:-success}"
        [ "$c" = gone ] || jq -n --arg n "make gate-full: $p" --arg j "${c%/*}" --arg s "${c#*/}" '
            def c($v): if $v == "null" then null else $v end;
            {name: $n, conclusion: c($j), steps: [{name: "Check out", conclusion: "success"},
             {name: "make gate-full", conclusion: c($s)}]}'
    done | jq -s '{jobs: (. + [{name: "Emulator soak", conclusion: "skipped", steps: []}])}' > "$API/jobs-$id.json"
}
# soak <id> <Emulator soak's conclusion> [<the gate jobs'>]: a soak by hand. GitHub lists a skipped
# matrix as one job, its name not filled in.
soak() {
    jq -n --arg s "$2" --arg g "${3:-skipped}" 'def c($v): if $v == "null" then null else $v end;
        {jobs: [("checks", "${{ matrix.part }}", "verdict" | {name: "make gate-full: \(.)", conclusion: c($g), steps: []}),
        {name: "Emulator soak", conclusion: c($s), steps: [{name: "Emulator soak", conclusion: c($s)}]}]}' > "$API/jobs-$1.json"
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
jobs 10
expect green_nightly_passes 0 "green on $SHA (run 10)"

api "10 completed success $D1 workflow_dispatch $SHA"
jobs 10
expect green_by_hand_passes 0 "green on $SHA (run 10)"

api
expect no_run_refuses 3 "no full-gate run found for $SHA"

api "10 completed success $D1 schedule $OTHER"
jobs 10
expect another_commits_run_refuses 3 "no full-gate run found"

api "10 completed success $D1 pull_request $SHA"
jobs 10
expect another_event_refuses 3 "no full-gate run found"

for status in queued in_progress waiting; do
    api "11 $status null $D2 workflow_dispatch $SHA" "10 completed success $D1 schedule $SHA"
    jobs 10
    expect "${status}_refuses_beside_a_green_run" 3 "in progress ($status, run 11)"
done

for conclusion in failure cancelled timed_out; do
    api "10 completed $conclusion $D1 schedule $SHA"
    jobs 10 "test=$conclusion" verdict=failure
    expect "${conclusion}_refuses" 1 "is not green (run 10: $conclusion"
done

api "10 completed failure $D1 schedule $SHA"
jobs 10 emulator=failure/skipped verdict=failure
expect setup_failure_refuses 1 "is not green (run 10: failure; make gate-full: emulator: failure"

api "10 completed success $D1 schedule $SHA" "11 completed failure $D2 schedule $SHA"
jobs 10
jobs 11 test=failure verdict=failure
expect red_after_green_refuses 1 "is not green (run 11"

api "10 completed failure $D1 schedule $SHA" "11 completed success $D2 workflow_dispatch $SHA"
jobs 10 test=failure verdict=failure
jobs 11
expect green_after_red_passes 0 "(run 11)"

api "10 completed success $D1 workflow_dispatch $SHA"
soak 10 success
expect only_a_soak_refuses 3 "only emulator soaks"

api "10 completed success $D1 schedule $SHA" "11 completed success $D2 workflow_dispatch $SHA"
jobs 10
soak 11 success
expect a_soak_is_passed_over 0 "(run 10)"
soak 11 failure
expect a_failed_soak_is_passed_over 0 "(run 10)"

# The newest run ended with neither done (a lost runner, a cancel): it is not a soak, and the older
# green run beside it does not count.
while read -r gate soak; do
    api "10 completed success $D1 schedule $SHA" "11 completed failure $D2 workflow_dispatch $SHA"
    jobs 10
    soak 11 "$soak" "$gate"
    expect "newest_run_ended_${gate}_${soak}_refuses" 1 "is not green (run 11: failure; make gate-full: checks: $gate"
done <<'CASES'
null null
failure null
cancelled cancelled
cancelled success
skipped cancelled
skipped null
CASES

# Each part is asked for by name, whatever the run and the verdict say: every one of these runs
# is `success` to GitHub, its other parts and its verdict job too.
api "10 completed success $D1 schedule $SHA"
for p in "${PARTS[@]}"; do
    for c in failure cancelled skipped null; do
        jobs 10 "$p=$c"
        expect "part_${p}_${c}_refuses" 1 "is not green (run 10: success; make gate-full: $p: $c)"
    done
    jobs 10 "$p=gone"
    expect "part_${p}_missing_refuses" 1 "is not green (run 10: success; make gate-full: $p: absent)"
    jobs 10 "$p=success/skipped"
    expect "part_${p}_without_its_gate_step_refuses" 1 "make gate-full: $p: its make gate-full step: skipped"
done
# edit <jq filter>: a green run's jobs, changed
edit() {
    jobs 10
    jq "$1" "$API/jobs-10.json" > "$T/edited" && mv "$T/edited" "$API/jobs-10.json"
}
edit '(.jobs[] | select(.name == "make gate-full: test")).name = "make gate-full: tests"'
expect a_renamed_part_refuses 1 "make gate-full: test: absent; make gate-full: tests: not a part tools/gate.sh names"
edit '.jobs += [.jobs[0] | .name = "make gate-full: extra"]'
expect an_unlisted_part_refuses 1 "make gate-full: extra: not a part tools/gate.sh names"
edit '.jobs += [.jobs[0]]'
expect a_part_run_twice_refuses 1 "make gate-full: checks: 2 jobs"
edit '.jobs = []'
expect a_run_without_jobs_refuses 1 "make gate-full: checks: absent"
api "10 completed failure $D1 schedule $SHA"
jobs 10
expect a_red_run_of_green_parts_refuses 1 "is not green (run 10: failure; green)"

# A run from before the parts: one job, green or a soak.
api "10 completed success $D1 schedule $SHA"
jq -n '{jobs: [{name: "make gate-full (nightly)", conclusion: "success", steps: [
    {name: "make gate-full", conclusion: "success"}, {name: "Emulator soak", conclusion: "skipped"}]}]}' > "$API/jobs-10.json"
expect a_run_of_the_old_single_job_refuses 1 "make gate-full: checks: absent"
jq -n '{jobs: [{name: "make gate-full (nightly)", conclusion: "success", steps: [
    {name: "make gate-full", conclusion: "skipped"}, {name: "Emulator soak", conclusion: "success"}]}]}' > "$API/jobs-10.json"
expect an_old_soak_refuses 1 "make gate-full: checks: absent"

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

# (tools/gate-targets-test.sh holds the parts' matrix to tools/gate.sh.)
n=nightly_has_the_names_it_reads
names="$(grep -E '^    name: |^      - name: (make gate-full|Emulator soak)$' .github/workflows/nightly.yml)"
# shellcheck disable=SC2016 # the workflow's own text
want_names="    name: 'make gate-full: checks'
      - name: make gate-full
    name: 'make gate-full: \${{ matrix.part }}'
      - name: make gate-full
    name: 'make gate-full: verdict'
      - name: make gate-full
    name: Emulator soak
      - name: Emulator soak"
if [ "$names" = "$want_names" ]; then
    pass "$n"
else
    fail "$n" "nightly.yml's job and step names are not the ones tools/full-gate-green.sh reads: $names"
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
