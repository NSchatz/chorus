#!/usr/bin/env bash
# The standard gate targets (Makefile gate-quick and gate-full) and the workflows that call them,
# the per-test limit of the web tests' run, the failure lines a red gate step prints, the
# default goal (help, not a build), the gate step scripts tools/changed.sh maps to their steps
# and the `full-gate` label (P15).
# chorus has no host gate, so the targets are aliases: this reads what make would run (`make -n`)
# and what the workflows' run steps call, and builds and runs nothing.
#
#   bash tools/gate-targets-test.sh
set -euo pipefail

cd "$(dirname "$0")/.."

fails=0
pass() { echo "ok   $1"; }
fail() {
    echo "FAIL $1: $2" >&2
    fails=$((fails + 1))
}

# 1. A CHORUS_GATE_BASE already in the environment (ci.yml exports it) wins over the merge base.
test_gate_quick_keeps_ci_base() {
    local out base
    out="$(CHORUS_GATE_BASE=abc123 make -s -n gate-quick)"
    if ! grep -q 'bash tools/gate.sh changed' <<< "$out"; then
        fail "${FUNCNAME[0]}" "make -n gate-quick does not run tools/gate.sh changed: $out"
        return
    fi
    # The recipe line as make would run it, with tools/gate.sh changed swapped for a printenv.
    base="$(CHORUS_GATE_BASE=abc123 bash -c "$(grep 'tools/gate.sh changed' <<< "$out" |
        sed 's|bash tools/gate.sh changed|printenv CHORUS_GATE_BASE|')")"
    if [ "$base" = abc123 ]; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "tools/gate.sh changed would run with CHORUS_GATE_BASE='$base', not abc123"
    fi
}

# 2. gate-full is the full gate.
test_gate_full_is_gate() {
    local out
    out="$(make -s -n gate-full)"
    if grep -qx 'bash tools/gate.sh full' <<< "$out"; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "make -n gate-full does not run 'bash tools/gate.sh full': $out"
    fi
}

# 3. The workflows call the standard names, and neither the old ones.
test_workflows_call_standard_targets() {
    local ci=.github/workflows/ci.yml nightly=.github/workflows/nightly.yml runs
    runs="$(grep -hE '^[[:space:]]*(- )?run:' "$ci" "$nightly")"
    if ! grep -qE '^[[:space:]]*(- )?run: make gate-quick$' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not run make gate-quick"
    elif ! grep -qE '^[[:space:]]*(- )?run: make gate-full$' "$nightly"; then
        fail "${FUNCNAME[0]}" "$nightly does not run make gate-full"
    elif grep -qE 'make gate-changed|make gate([[:space:]]|$)' <<< "$runs"; then
        fail "${FUNCNAME[0]}" "a run step still calls make gate-changed or a bare make gate"
    else
        pass "${FUNCNAME[0]}"
    fi
}

# 4. The web tests' run (tools/web.sh) holds each test to a minute.
test_web_sh_sets_60_second_limit() {
    local line
    line="$(grep -E '^[[:space:]]*node .*--test( |$)' tools/web.sh)"
    if [ -z "$line" ]; then
        fail "${FUNCNAME[0]}" "tools/web.sh has no node --test line"
    elif grep -q -- '--test-timeout=60000 ' <<< "$line"; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "tools/web.sh's node --test line has no --test-timeout=60000: $line"
    fi
}

# 5. A failed step names what failed (tools/failure-lines.sh): each nextest FAIL line once, its
# Summary and a panic, and nothing from a log with no failure in it.
test_failure_lines_name_the_failing_tests() {
    local log out
    log="$(mktemp)"
    printf '%s\n' \
        '        PASS [   0.010s] (1/3) crate::t a_passing_test' \
        '        FAIL [   0.100s] (2/3) crate::t a_failing_test' \
        "    thread 'a_failing_test' (1) panicked at crates/x/tests/t.rs:1:1:" \
        '     Summary [   1.000s] 3 tests run: 2 passed, 1 failed, 0 skipped' \
        '        FAIL [   0.100s] (2/3) crate::t a_failing_test' \
        'test result: ok. 1 passed; 0 failed' > "$log"
    out="$(bash tools/failure-lines.sh "$log")"
    if [ "$(grep -c 'FAIL \[' <<< "$out")" != 1 ] || ! grep -q 'Summary \[' <<< "$out" ||
        ! grep -q 'panicked at' <<< "$out" || grep -q 'PASS\|test result: ok' <<< "$out"; then
        fail "${FUNCNAME[0]}" "tools/failure-lines.sh printed: $out"
    elif [ -n "$(printf 'all good\n' > "$log" && bash tools/failure-lines.sh "$log")" ]; then
        fail "${FUNCNAME[0]}" "tools/failure-lines.sh printed lines from a log with no failure"
    else
        pass "${FUNCNAME[0]}"
    fi
    rm -f "$log"
}

# 6. A bare `make` prints help and runs no cargo command (the default goal was once `check`, the
# whole workspace's build and tests).
test_bare_make_builds_nothing() {
    local out
    out="$(make -s -n)"
    if grep -qE '^(env [^ ]+ )?cargo ' <<< "$out"; then
        fail "${FUNCNAME[0]}" "make -n with no target would run cargo: $out"
    elif ! grep -q 'CI is the gate' <<< "$(make -s)"; then
        fail "${FUNCNAME[0]}" "a bare make does not print the help"
    else
        pass "${FUNCNAME[0]}"
    fi
}

# 7. A changed gate step script runs its step and the steps it needs before it (P15, ADR 0276):
# tools/changed.sh --steps, run in a throwaway repository, prints the table's steps for each path,
# in the full gate's order, and nothing for a docs change or a script it does not map.
test_changed_maps_step_scripts() {
    local repo out want path bad=0
    repo="$(mktemp -d)"
    mkdir -p "$repo/tools"
    cp tools/changed.sh "$repo/tools/"
    git -C "$repo" init -q
    git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m base
    while IFS='|' read -r path want; do
        mkdir -p "$repo/$(dirname "$path")"
        : > "$repo/$path"
        out="$(bash "$repo/tools/changed.sh" --steps HEAD | paste -sd' ' -)"
        rm -f "$repo/$path"
        if [ "$out" != "$want" ]; then
            fail "${FUNCNAME[0]}" "$path printed '$out', not '$want'"
            bad=1
        fi
    done <<'TABLE'
tools/image.sh|step image
tools/zig-musl-cc.sh|step image
deploy/compose.yaml|step image
tools/build-dir.sh|step image step soloist-image step soloist-lists
tools/soloist-image.sh|step image step soloist-image step soloist-lists
tools/soloist-image-test.py|step image step soloist-image step soloist-lists
tools/soloist-lists.py|step image step soloist-image step soloist-lists
deploy/soloist/debian-packages.pins|step image step soloist-image step soloist-lists
deploy/soloist/server.compose.yaml|step image step soloist-image step soloist-lists
tools/qemu-boot-run.sh|step build step firmware-esp32s3-qemu step qemu-boot
tools/qemu/lib.sh|step build step firmware-esp32s3-qemu step qemu-boot step ota-qemu
tools/qemu-env.sh|step build step firmware-esp32s3-qemu step qemu-boot step ota-qemu
tools/ota-qemu-run.sh|step build step firmware-esp32s3-qemu step ota-qemu
tools/firmware-stage.sh|step build step firmware-esp32s3-qemu step ota-qemu
tools/endpoint-package.sh|step endpoint-packages
tools/gate.sh|
docs/x.md|
TABLE
    # tools/web.sh is the app's step, as web/ is: `web`, with no crate.
    : > "$repo/tools/web.sh"
    out="$(bash "$repo/tools/changed.sh" HEAD | paste -sd' ' -)"
    if [ "$out" != web ]; then
        fail "${FUNCNAME[0]}" "tools/web.sh printed '$out', not 'web'"
        bad=1
    fi
    rm -rf "$repo"
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# 8. Every step tools/changed.sh can print is a case of tools/gate.sh's script_step, which runs it
# by name: a case label inside that function's body, not anywhere in the file.
test_gate_runs_every_mapped_step() {
    local s body missing=()
    body="$(sed -n '/^script_step() {$/,/^}$/p' tools/gate.sh)"
    if [ -z "$body" ]; then
        fail "${FUNCNAME[0]}" "tools/gate.sh has no script_step function"
        return
    fi
    for s in $(sed -n 's/.*steps+=(\(.*\)) ;;$/\1/p' tools/changed.sh | tr ' ' '\n' | sort -u); do
        grep -qE "^ *$s\)" <<< "$body" || missing+=("$s")
    done
    if [ "${#missing[@]}" -eq 0 ]; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "tools/gate.sh's script_step has no case for: ${missing[*]}"
    fi
}

# 9. A pull request labelled full-gate runs the full gate: ci.yml starts on the label, reads it,
# and runs make gate-full in place of make gate-quick when it is there. The job runs on the
# full-gate label and no other, and a run started by another label has a concurrency group of
# its own (its run id), so it cancels nothing.
test_full_gate_label_runs_full_gate() {
    local ci=.github/workflows/ci.yml job conc
    job="$(sed -n '/^  gate:$/,/runs-on:/p' "$ci" | tr -s ' \n' ' ')"
    conc="$(sed -n '/^concurrency:$/,/cancel-in-progress:/p' "$ci" | tr -s ' \n' ' ')"
    if ! grep -q 'types: \[.*labeled.*\]' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not start on a label"
    elif ! grep -qF "if: >- github.event.action != 'labeled' || github.event.label.name == 'full-gate'" <<< "$job"; then
        fail "${FUNCNAME[0]}" "$ci's gate job does not run on the full-gate label alone: $job"
    elif ! grep -qF "|| github.event.action == 'labeled' && github.event.label.name != 'full-gate' && github.run_id ||" <<< "$conc"; then
        fail "${FUNCNAME[0]}" "$ci's concurrency group does not give another label's run its own group: $conc"
    elif ! grep -q 'contains(github.event.pull_request.labels.\*.name,' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not read the pull request's labels"
    elif ! grep -A1 -- '- name: make gate-full' "$ci" | grep -q "if: steps.plan.outputs.full == '1'"; then
        fail "${FUNCNAME[0]}" "$ci has no make gate-full step run when the plan says full"
    elif ! grep -A1 -- '- name: make gate-quick' "$ci" | grep -q "if: steps.plan.outputs.full != '1'"; then
        fail "${FUNCNAME[0]}" "$ci's make gate-quick step still runs on a full-gate pull request"
    elif ! grep -qE '^[[:space:]]*run: make gate-full$' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not run make gate-full"
    else
        pass "${FUNCNAME[0]}"
    fi
}

# 10. ci.yml's parts are 1 to N, each told its own K/N, so between them they run every slice of the
# tests; and tools/gate.sh refuses a part that is not one, before it runs a step.
test_ci_parts_cover_every_slice() {
    local ci=.github/workflows/ci.yml parts n want bad out rc expr
    # shellcheck disable=SC2016  # the workflow's own expression, matched as text
    expr='CHORUS_TEST_PART: ${{ matrix.part }}/${{ strategy.job-total }}'
    parts="$(sed -n 's/^ *part: \[\(.*\)\]$/\1/p' "$ci" | tr -d ' ')"
    n="$(tr ',' '\n' <<< "$parts" | wc -l)"
    want="$(seq -s, 1 "$n")"
    if [ -z "$parts" ] || [ "$parts" != "$want" ]; then
        fail "${FUNCNAME[0]}" "$ci's matrix parts are '$parts', not 1 to N in order"
        return
    elif ! grep -qF "$expr" "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not give each part its own K/N"
        return
    elif ! grep -qE '^ *fail-fast: false$' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci ends the other parts when one fails"
        return
    fi
    for bad in 0/3 4/3 3 a/b 1/3/3; do
        rc=0
        out="$(CHORUS_TEST_PART="$bad" CHORUS_GATE_LOG="$(mktemp -d)" bash tools/gate.sh changed 2>&1)" || rc=$?
        if [ "$rc" -ne 2 ] || grep -q 'rc=' <<< "$out"; then
            fail "${FUNCNAME[0]}" "tools/gate.sh took CHORUS_TEST_PART=$bad (exit $rc): $out"
            return
        fi
    done
    pass "${FUNCNAME[0]}"
}

# 11. `tools/changed.sh --rust`, by which ci.yml's parts 2 and 3 decide whether to run, says `rust`
# exactly when the whole plan names a crate. A path it missed would leave part 1 running its slice
# of the tests and nobody the rest, all green.
test_changed_rust_agrees_with_the_plan() {
    local dir path want short full bad=0
    dir="$(mktemp -d)"
    git clone -q --shared --no-tags . "$dir/repo" 2> /dev/null
    cp tools/changed.sh "$dir/repo/tools/"
    git -C "$dir/repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -am base
    while IFS='|' read -r path want; do
        mkdir -p "$dir/repo/$(dirname "$path")"
        printf '\n' >> "$dir/repo/$path"
        short="$(bash "$dir/repo/tools/changed.sh" --rust HEAD)"
        full="$(bash "$dir/repo/tools/changed.sh" HEAD | grep -m 1 -o '^crate' || true)"
        git -C "$dir/repo" reset -q --hard
        git -C "$dir/repo" clean -fdq
        if [ "$short" != "$want" ] || [ "${full:+rust}" != "$want" ]; then
            fail "${FUNCNAME[0]}" "$path: --rust says '$short', the plan '${full:+rust}', wanted '$want'"
            bad=1
        fi
    done << 'TABLE'
crates/server/src/main.rs|rust
crates/hostprobe/src/lib.rs|rust
web/src/main.js|rust
Cargo.lock|rust
.config/nextest.toml|rust
deploy/endpoint/client.conf|rust
deploy/endpoint/front-panel.conf|rust
docs/measurements/free-run-baseline.conf|rust
tools/bench/topics.conf|rust
docs/app.md|
tools/gate.sh|
firmware/src/amp.c|
.github/workflows/ci.yml|
TABLE
    # A base git cannot read is a failure, not a change that touches nothing.
    if short="$(bash "$dir/repo/tools/changed.sh" --rust no-such-commit 2> /dev/null)"; then
        fail "${FUNCNAME[0]}" "--rust passed on a base that does not exist, printing '$short'"
        bad=1
    fi
    rm -rf "$dir"
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# 12. A crate whose tests use a changed one is selected, and what depends on that crate is not: a
# dev-dependency reaches its own package's tests alone. chorus-control dev-depends on
# chorus-server, and chorus-mqtt depends on chorus-control.
test_changed_follows_dev_dependencies_once() {
    local dir plan
    dir="$(mktemp -d)"
    git clone -q --shared --no-tags . "$dir/repo" 2> /dev/null
    cp tools/changed.sh "$dir/repo/tools/"
    git -C "$dir/repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -am base
    printf '\n' >> "$dir/repo/crates/server/src/main.rs"
    plan="$(bash "$dir/repo/tools/changed.sh" HEAD | awk '$1 == "crate" { print $2 }' | paste -sd' ' -)"
    git -C "$dir/repo" reset -q --hard
    if [ "$plan" != "chorus-control chorus-server" ]; then
        fail "${FUNCNAME[0]}" "a chorus-server change selects '$plan', not chorus-control and chorus-server"
        rm -rf "$dir"
        return
    fi
    printf '\n' >> "$dir/repo/crates/control/src/lib.rs"
    plan="$(bash "$dir/repo/tools/changed.sh" HEAD)"
    rm -rf "$dir"
    if grep -q '^crate chorus-mqtt ' <<< "$plan" && grep -q '^crate chorus-server ' <<< "$plan"; then
        pass "${FUNCNAME[0]}"
    else
        fail "${FUNCNAME[0]}" "a chorus-control change does not select the crates that depend on it: $plan"
    fi
}

test_gate_quick_keeps_ci_base
test_gate_full_is_gate
test_workflows_call_standard_targets
test_web_sh_sets_60_second_limit
test_failure_lines_name_the_failing_tests
test_bare_make_builds_nothing
test_changed_maps_step_scripts
test_gate_runs_every_mapped_step
test_full_gate_label_runs_full_gate
test_ci_parts_cover_every_slice
test_changed_rust_agrees_with_the_plan
test_changed_follows_dev_dependencies_once

if [ "$fails" -ne 0 ]; then
    echo "gate targets: $fails failed" >&2
    exit 1
fi
