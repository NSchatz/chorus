#!/usr/bin/env bash
# The standard gate targets (Makefile gate-quick and gate-full) and the workflows that call them,
# the per-test limit of the web tests' run, the failure lines a red gate step prints, the
# default goal (help, not a build), the gate step scripts tools/changed.sh maps to their steps,
# the `full-gate` label (P15), and the parts CI runs the full gate in: each step in one of them,
# and between them the commands of one run, each as often.
# chorus has no host gate, so the targets are aliases: this reads what make would run (`make -n`)
# and what the workflows' run steps call, runs tools/gate.sh on stubs of its tools only, and builds
# nothing.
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

# job <workflow> <job>: that job's lines, without comments and blank lines.
job() {
    awk -v j="  $2:" '$0 == j {on = 1; print; next} on && /^  [a-z]/ {exit} on' "$1" | grep -vE '^ *(#|$)'
}

# 9. A pull request labelled full-gate runs the full gate: ci.yml starts on the label, and then its
# full-* jobs run in place of the changed-only one, never both. They run on the full-gate label
# and no other, and a run started by another label has a concurrency group of its own (its run
# id), so it cancels nothing.
test_full_gate_label_runs_full_gate() {
    local ci=.github/workflows/ci.yml conc when labelled quick checks verdict
    conc="$(sed -n '/^concurrency:$/,/cancel-in-progress:/p' "$ci" | tr -s ' \n' ' ')"
    when="(github.event.action != 'labeled' || github.event.label.name == 'full-gate')"
    labelled="contains(github.event.pull_request.labels.*.name, 'full-gate')"
    quick="$(job "$ci" gate | tr -s ' \n' ' ')"
    checks="$(job "$ci" full-checks | tr -s ' \n' ' ')"
    verdict="$(job "$ci" full-verdict | tr -s ' \n' ' ')"
    if ! grep -q 'types: \[.*labeled.*\]' "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not start on a label"
    elif ! grep -qF "|| github.event.action == 'labeled' && github.event.label.name != 'full-gate' && github.run_id ||" <<< "$conc"; then
        fail "${FUNCNAME[0]}" "$ci's concurrency group does not give another label's run its own group: $conc"
    elif [[ "$quick" != *" if: >- $when && !$labelled runs-on:"* ]]; then
        fail "${FUNCNAME[0]}" "$ci's gate job is not the one of an unlabelled pull request"
    elif [[ "$checks" != *" if: >- $labelled && $when runs-on:"* ]]; then
        fail "${FUNCNAME[0]}" "$ci's full-checks job does not run on the full-gate label alone"
    elif [[ "$verdict" != *" if: >- always() && $labelled && $when runs-on:"* ]]; then
        fail "${FUNCNAME[0]}" "$ci's full-verdict job does not run whenever full-checks was asked for"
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
    parts="$(job "$ci" gate | sed -n 's/^ *part: \[\(.*\)\]$/\1/p' | tr -d ' ')"
    n="$(tr ',' '\n' <<< "$parts" | wc -l)"
    want="$(seq -s, 1 "$n")"
    if [ -z "$parts" ] || [ "$parts" != "$want" ]; then
        fail "${FUNCNAME[0]}" "$ci's matrix parts are '$parts', not 1 to N in order"
        return
    elif ! grep -qF "$expr" "$ci"; then
        fail "${FUNCNAME[0]}" "$ci does not give each part its own K/N"
        return
    elif ! job "$ci" gate | grep -xF '      fail-fast: false' > /dev/null; then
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
firmware/src/amp.c|rust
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
    if [ "$plan" != "chorus-audio-path chorus-control chorus-server" ]; then
        fail "${FUNCNAME[0]}" "a chorus-server change selects '$plan', not chorus-audio-path, chorus-control and chorus-server"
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

# 12b. A test that reads another tree's files, which no manifest says, is selected by a change to
# them, and what depends on that test's crate is not.
test_changed_follows_reads_cargo_cannot_see() {
    local dir path want got bad=0
    dir="$(mktemp -d)"
    git clone -q --shared --no-tags . "$dir/repo" 2> /dev/null
    cp tools/changed.sh "$dir/repo/tools/"
    git -C "$dir/repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -am base
    while IFS='|' read -r path want; do
        printf '\n' >> "$dir/repo/$path"
        got="$(bash "$dir/repo/tools/changed.sh" HEAD | sed 's/^crate \([^ ]*\) .*/\1/' | paste -sd' ' -)"
        git -C "$dir/repo" reset -q --hard
        if [ "$got" != "$want" ]; then
            fail "${FUNCNAME[0]}" "$path selects '$got', wanted '$want'"
            bad=1
        fi
    done << 'TABLE'
crates/hostprobe/src/lib.rs|chorus-audio-path chorus-hostprobe
firmware/src/amp.c|firmware chorus-protocol
crates/client-linux/src/sync.rs|firmware chorus-audio-path chorus-client-linux chorus-server
crates/server/src/metrics.rs|ha chorus-audio-path chorus-control chorus-server
docs/chorusctl.md|chorus-ctl
docs/mqtt.md|chorus-mqtt
docs/measurements/latency-growth-sim.md|chorus-sync
docs/measurements/low-latency-budget-sim.md|chorus-sync
docs/measurements/rig3-free-run-noiseless-fixture.md|chorus-measure
deploy/endpoint/chorus-client.service|chorus-client-linux
docs/control-page.md|chorus-control chorus-server
docs/control-plane.md|web
docs/chimes.md|web
docs/decisions/0103-wifi-provisioning-over-softap.md|web
docs/upnp.md|
TABLE
    rm -rf "$dir"
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# 13. The two workflows run the full gate in tools/gate.sh's parts: `checks`, then one matrix job
# with every other part, then `verdict`, which runs whatever became of them and is red unless both
# succeeded. The jobs are the same in both, but that nightly.yml alone saves the build cache. No
# job or step of the parts may fail without its run failing.
test_workflows_run_every_part() {
    local ci=.github/workflows/ci.yml nightly=.github/workflows/nightly.yml w pre want got a b bad=0
    want="$(bash tools/gate.sh parts | grep -vx -e checks -e verdict | paste -sd, - | sed 's/,/, /g')"
    for w in "$ci" "$nightly"; do
        pre=''
        [ "$w" = "$nightly" ] || pre=full-
        got="$(job "$w" "${pre}parts")"
        if ! grep -qxF "        part: [$want]" <<< "$got"; then
            fail "${FUNCNAME[0]}" "$w's parts are not tools/gate.sh's: $want"
            bad=1
        fi
        if ! grep -qxF '      fail-fast: false' <<< "$got" || ! grep -qxF "    needs: ${pre}checks" <<< "$got" ||
            grep -qE '^    if:' <<< "$got"; then
            fail "${FUNCNAME[0]}" "$w's parts do not each run to their end once the checks passed"
            bad=1
        fi
        # shellcheck disable=SC2016 # the workflow's own text
        if ! grep -qxF '          CHORUS_GATE_PART: ${{ matrix.part }}' <<< "$got" ||
            ! grep -qxF '          CHORUS_GATE_PART: checks' <<< "$(job "$w" "${pre}checks")" ||
            ! grep -qxF '          CHORUS_GATE_PART: verdict' <<< "$(job "$w" "${pre}verdict")"; then
            fail "${FUNCNAME[0]}" "a job of $w does not run its own part"
            bad=1
        fi
        got="$(job "$w" "${pre}verdict")"
        # shellcheck disable=SC2016 # the workflow's own text
        if ! grep -qxF "    needs: [${pre}checks, ${pre}parts]" <<< "$got" || ! sed '/^    steps:$/,$d' <<< "$got" | grep 'always()' > /dev/null ||
            ! grep -A8 -- '- name: Every part succeeded' <<< "$got" |
            grep -qxF '          test "$CHECKS $PARTS" = "success success"'; then
            fail "${FUNCNAME[0]}" "$w's verdict is not red unless every part succeeded"
            bad=1
        fi
        if grep -q 'continue-on-error' "$w"; then
            fail "${FUNCNAME[0]}" "$w lets a step or a job fail quietly"
            bad=1
        fi
    done
    for w in checks parts verdict; do
        # From the steps on (a part's `needs` and `if` are held above), nightly's cache lines out.
        a="$(job "$nightly" "$w" | sed -n '/^    steps:$/,$p' | sed -e '/^          save-if: >-$/{N;s/.*/          save-if: false/}' \
            -e "/^      - name: clippy's dependencies/,/^        run:/d")"
        b="$(job "$ci" "full-$w" | sed -n '/^    steps:$/,$p' | sed 's/needs\.full-/needs./')"
        if [ -z "$a" ] || [ "$a" != "$b" ]; then
            fail "${FUNCNAME[0]}" "nightly.yml's $w and ci.yml's full-$w differ: $(diff <(echo "$a") <(echo "$b"))"
            bad=1
        fi
    done
    got="$(grep -A1 'save-if: >-' "$nightly" | tr -s ' \n-' ' ')"
    # shellcheck disable=SC2016 # the workflow's own text
    if [ "$got" != ' save if: > ${{ github.ref == '"'refs/heads/main' && matrix.part == 'app'"' }} ' ] ||
        grep 'save-if:' "$ci" "$nightly" | grep -vq -e 'save-if: false$' -e 'nightly.yml: *save-if: >-$'; then
        fail "${FUNCNAME[0]}" "the build cache is not saved by nightly.yml's app part on main alone: $got"
        bad=1
    fi
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# stub_gate: a directory whose tools/gate.sh is this one and whose every tool is a stub that
# writes the command it was run with to $CALLS: cargo, make, mise and ccache on PATH, the
# conventions checks (by their real names) and the scripts the gate runs itself. $STUB_FAIL is a
# pattern of commands that exit 1.
stub_gate() {
    local d f
    d="$(mktemp -d)"
    mkdir -p "$d/bin" "$d/tools/conventions" "$d/firmware"
    cp tools/gate.sh tools/failure-lines.sh "$d/tools/"
    cp mise.toml "$d/"
    cp -r firmware/boards "$d/firmware/"
    cat > "$d/stub" <<'STUB'
#!/usr/bin/env bash
call="$(basename "$0") $*${CHORUS_BOARD_PROFILE:+ profile=$CHORUS_BOARD_PROFILE}${CHORUS_SERVER_BIN:+ server}"
case "$call" in "cargo --version" | ccache* | "mise where"*) echo stub; exit 0 ;; esac
echo "$call" >> "$CALLS"
if [ -n "${STUB_FAIL:-}" ] && grep -qE -- "$STUB_FAIL" <<< "$call"; then exit 1; fi
if [ -n "${STUB_SKIP:-}" ] && grep -qE -- "$STUB_SKIP" <<< "$call"; then echo "  SKIPPED: no library"; fi
case "$(basename "$0")" in
    make) for a in "$@"; do echo "$a: PASS"; done ;;
    firmware-image.sh)
        echo "safety scan: $CHORUS_BOARD_PROFILE: no eFuse write, no Secure Boot, no Flash Encryption, no anti-rollback: pass" ;;
esac
exit 0
STUB
    chmod +x "$d/stub"
    for f in bin/cargo bin/make bin/mise bin/ccache tools/firmware-image.sh tools/qemu-boot-run.sh \
        tools/ota-qemu-run.sh; do cp "$d/stub" "$d/$f"; done
    for f in tools/conventions/check-*.sh; do cp "$d/stub" "$d/$f"; done
    echo "$d"
}
# gate_in <dir> <log directory> [VAR=value]...: that tools/gate.sh, in mode full, on the stubs.
gate_in() {
    local d="$1" log="$2"
    shift 2
    env -u CHORUS_GATE_PART -u CHORUS_GATE_LOG -u CARGO_TARGET_DIR -u IDF_PATH CHORUS_IDF_ENV= \
        PATH="$d/bin:$PATH" CALLS="$d/calls" CHORUS_CCACHE_DIR="$d/ccache" CHORUS_GATE_LOG="$log" \
        CHORUS_GATE_PARTS_LOG="$d/parts" "$@" bash "$d/tools/gate.sh" full
}
# steps_of <summary>...: the names of the steps those runs ran, in order.
steps_of() { sed -n 's/^gate: \([a-z0-9-]*\) *rc=.*/\1/p' "$@"; }

# 14. Between them the parts run what one run runs: the same steps, and the same commands under
# them, each as often; and one run still has the list's order. Then what must not pass does not:
# a cheap step that fails stops one run and its own part; the verdict refuses a part that is
# missing, failed or ran a step of another; and a step that printed SKIPPED is red.
test_parts_run_what_one_run_runs() {
    local d p want one_calls one_steps out bad=0
    d="$(stub_gate)"
    miss() { fail "test_parts_run_what_one_run_runs" "$1"; bad=1; }
    out="$(gate_in "$d" "$d/one" 2>&1)" || miss "one run of the stubs is red: $(tail -n 20 <<< "$out")"
    one_calls="$(sort "$d/calls")"
    one_steps="$(steps_of "$d/one/summary.txt")"
    want="$(bash tools/gate.sh steps | awk '{ print $1 }' | while read -r p; do
        if [ "$p" = conventions ]; then
            for f in tools/conventions/check-*.sh; do f="${f##*/check-}"; echo "${f%.sh}"; done
        else echo "$p"; fi
    done)"
    [ "$one_steps" = "$want" ] || miss "one run's steps are not the list's, in order: $(diff <(echo "$want") <(echo "$one_steps"))"

    : > "$d/calls"
    for p in $(bash tools/gate.sh parts); do
        out="$(gate_in "$d" "$d/parts/gate-logs-$p" CHORUS_GATE_PART="$p" 2>&1)" || miss "part $p is red: $(tail -n 20 <<< "$out")"
    done
    diff <(echo "$one_calls") <(sort "$d/calls") > "$d/diff" || miss "the parts do not run one run's commands: $(cat "$d/diff")"
    diff <(sort <<< "$one_steps") <(steps_of "$d"/parts/*/summary.txt | grep -vx parts | sort) > "$d/diff" ||
        miss "the parts do not run one run's steps, each once: $(cat "$d/diff")"
    rm -rf "$d/parts/gate-logs-verdict"

    # refused <what> <text>: the verdict on $d/parts as it stands exits 1 and says why.
    refused() {
        local rc=0
        out="$(gate_in "$d" "$d/verdict" CHORUS_GATE_PART=verdict 2>&1)" || rc=$?
        if [ "$rc" != 1 ] || ! grep -qF -- "$2" <<< "$out"; then miss "the verdict took $1 (exit $rc): $out"; fi
    }
    cp -r "$d/parts" "$d/kept"
    again() { rm -rf "$d/parts"; cp -r "$d/kept" "$d/parts"; }
    rm -r "$d/parts/gate-logs-test"
    refused "a missing part" "part test left no summary"
    again
    gate_in "$d" "$d/parts/gate-logs-test" CHORUS_GATE_PART=test STUB_FAIL='^cargo test' > /dev/null 2>&1 && miss "part test passed with a failing test"
    refused "a failed part" "part test did not pass"
    again
    sed -i '/^gate: alsa-null /d' "$d/parts/gate-logs-determinism/summary.txt"
    refused "a step no part ran" "did not pass in any part: alsa-null"
    again
    grep '^gate: test ' "$d/parts/gate-logs-test/summary.txt" >> "$d/parts/gate-logs-app/summary.txt"
    refused "a step two parts ran" "passed in more than one part: test"
    again
    rm "$d/parts/gate-logs-firmware/firmware-esp32s3-sub.log"
    refused "a profile no part built" "firmware-profiles"
    again

    for p in '' checks; do
        : > "$d/calls"
        out="$(gate_in "$d" "$d/red" CHORUS_GATE_PART="$p" STUB_FAIL='^cargo fmt' 2>&1)" && miss "a failed fmt passed (part '$p')"
        grep -q '^cargo clippy' "$d/calls" || miss "a failed fmt kept clippy from running (part '$p')"
        grep -qE '^(make|cargo build)' "$d/calls" && miss "a failed fmt did not stop the run (part '$p')"
        grep -q 'gate: FAIL (fmt)' <<< "$out" || miss "a failed fmt is not named (part '$p')"
    done
    for p in alsa-null:determinism endpoint-packages:app; do
        out="$(gate_in "$d" "$d/red" CHORUS_GATE_PART="${p#*:}" STUB_SKIP="${p%:*}" 2>&1)" && miss "${p%:*} printed SKIPPED and passed"
        grep -qF "gate: FAIL (${p%:*})" <<< "$out" || miss "a skipped ${p%:*} is not named: $out"
    done
    for p in tests app,test 1/3; do
        out="$(gate_in "$d" "$d/red" CHORUS_GATE_PART="$p" 2>&1)" && miss "CHORUS_GATE_PART=$p was taken"
        grep -q 'rc=' <<< "$out" && miss "CHORUS_GATE_PART=$p ran a step"
    done
    rm -rf "$d"
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# 15. A step list that is not whole stops tools/gate.sh in every mode, before it runs a step: a step
# claimed twice, by no part, by no list line, by no case, before what it needs or apart from it.
test_gate_refuses_a_broken_step_list() {
    local d what expr want out rc bad=0 s
    d="$(mktemp -d)"
    mkdir "$d/tools"
    cp mise.toml "$d/"
    while IFS='|' read -r what expr want; do
        sed "$expr" tools/gate.sh > "$d/tools/gate.sh"
        for s in full fast parts; do
            rc=0
            out="$(CHORUS_GATE_LOG="$d/log" bash "$d/tools/gate.sh" "$s" 2>&1)" || rc=$?
            if [ "$rc" != 2 ] || ! grep -qF -- "$want" <<< "$out" || grep -q 'rc=' <<< "$out"; then
                fail "${FUNCNAME[0]}" "$what, mode $s: exit $rc, not a refusal saying '$want': $out"
                bad=1
            fi
        done
    done <<'TABLE'
a step listed twice|s/^verify  .*/&\ntest test -/|test is listed twice (test, test)
a step claimed by two parts|s/^verify  .*/&\nimage firmware -/|image is listed twice (firmware, app)
a step with no part|s/^alsa-null .*/alsa-null - -/|alsa-null is in no part (-)
a step with its part left out|s/^alsa-null .*/alsa-null -/|is not a step, one part and its needs
a step gone from the list|/^alsa-null .*/d|alsa-null is a case of script_step and in no part
a step with no case|s/^verify  .*/&\nnew-step app -/|new-step is no case of script_step
a need in another part|s/^qemu-boot .*/qemu-boot app firmware-esp32s3-qemu/|qemu-boot needs firmware-esp32s3-qemu, which is in another part (emulator)
a need after its step|s/^build  .*/build app web-smoke/|build needs web-smoke, which is not listed before it
a cheap step late|s/^clippy  .*//;s/^verify  .*/&\nclippy checks -/|clippy is a cheap step listed after
TABLE
    rm -rf "$d"
    # Nor may a step run beside the list: every `step <name>` of the file is in it.
    while read -r s; do
        [ "$s" = parts ] || bash tools/gate.sh steps | grep -q "^$s " || {
            fail "${FUNCNAME[0]}" "tools/gate.sh runs step $s, which is not in its list"
            bad=1
        }
    done < <(sed -nE 's/^( *|.*(\|\||&&|;|then) )step ([a-z][a-z0-9-]*) .*/\3/p' tools/gate.sh | sort -u)
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
}

# 16. The conventions checks run side by side and each still counts: two that wait for each other
# both pass; a red one and one killed with its shell are named, the others all reported, in order.
test_conventions_run_side_by_side() {
    local d f out rc=0 want bad=0
    d="$(stub_gate)"
    # Each says it is there, then waits up to 10 s for the other.
    for f in amp-map:web web:amp-map; do
        # shellcheck disable=SC2016 # the check's own text
        printf '#!/usr/bin/env bash\ntouch "$CALLS.%s"\nfor _ in {1..100}; do [ ! -f "$CALLS.%s" ] || exit 0; sleep 0.1; done\nexit 1\n' \
            "${f%:*}" "${f#*:}" > "$d/tools/conventions/check-${f%:*}.sh"
    done
    want="$(for f in tools/conventions/check-*.sh; do f="${f##*/check-}"; echo "${f%.sh}"; done)"
    fast() {
        env -u CHORUS_GATE_PART PATH="$d/bin:$PATH" CALLS="$d/calls" CHORUS_GATE_LOG="$d/log" "$@" bash "$d/tools/gate.sh" fast 2>&1
    }
    if ! out="$(fast)"; then
        fail "${FUNCNAME[0]}" "red with every check green, or the two never met: $(tail -n 5 <<< "$out")"
        bad=1
    fi
    # shellcheck disable=SC2016 # the check's own text
    printf '#!/usr/bin/env bash\nkill -9 "$PPID" $$\n' > "$d/tools/conventions/check-pins.sh"
    out="$(fast STUB_FAIL=check-licence)" || rc=$?
    if [ "$rc" != 1 ] || ! grep -qF 'gate: FAIL (licence pins)' <<< "$out" ||
        [ "$(steps_of "$d/log/summary.txt")" != "$want" ]; then
        fail "${FUNCNAME[0]}" "exit $rc; a red and a killed check are not both named, or a check is not reported: $out"
        bad=1
    fi
    rm -rf "$d"
    [ "$bad" = 0 ] && pass "${FUNCNAME[0]}"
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
test_changed_follows_reads_cargo_cannot_see
test_workflows_run_every_part
test_parts_run_what_one_run_runs
test_gate_refuses_a_broken_step_list
test_conventions_run_side_by_side

if [ "$fails" -ne 0 ]; then
    echo "gate targets: $fails failed" >&2
    exit 1
fi
