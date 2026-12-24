#!/usr/bin/env bash
# `make gate`: the one check a change has to pass before it merges.
#
# The cheap steps (the conventions checks, fmt and clippy) all run, in order, even
# after one fails, so a red run lists every broken one. If any of them failed the
# gate stops there, names them, and lists the steps it did not run: a change that
# fails a lint is red whatever its tests say, and the tests and builds after it
# are most of the gate's time. Once the cheap steps pass, every later step runs,
# in order, even after one fails. Each step prints its exit code and its
# wall-clock; the run ends with the total and PASS or FAIL. A step's full output
# goes to its own log under CHORUS_GATE_LOG (default target/gate/), and the last
# lines of a failing step are printed beside it.
#
# The workspace tests run under cargo-nextest (pinned in mise.toml, configured in
# .config/nextest.toml): every test in its own process, several at once, the
# wall-clock-sensitive ones one at a time, no retries. The documentation tests,
# which nextest does not run, run after them with `cargo test --doc`.
# docs/decisions/0112-a-faster-gate-with-the-same-checks.md says why.
#
# The gate takes no lock: CI runs it (docs/decisions/0140-ci-is-the-gate.md), and a development
# host runs one crate's focused test or one conventions check instead.
#
#   make gate             # everything, in one run (`make gate-full` is the same)
#   bash tools/gate.sh steps   # the full gate's steps, each with its part and the steps it needs
#   bash tools/gate.sh parts   # the parts CI runs the full gate in
#   make gate-fast        # the conventions checks only, for docs-only changes
#   make gate-changed     # a pull request's gate: the conventions checks, then only the
#                         # crates, trees, tests and steps the change touches (tools/changed.sh),
#                         # two minutes the target; `make gate` runs nightly on main
#   make tier-fast        # the conventions checks, fmt, clippy, the Home Assistant
#                         # integration's tests, the web app's tests and rebuild
#                         # and the workspace tests, with no separate build, firmware,
#                         # verify or image step; `make tier-full` is `make gate`
#
# Environment:
#   CHORUS_IDF_ENV            a script that puts ESP-IDF on PATH and sets IDF_PATH,
#                             sourced when IDF_PATH is unset (Makefile default:
#                             the rootless install this repository is built with)
#   CHORUS_CCACHE_DIR         where ccache keeps its cache (default /cache/ccache/chorus)
#   (the image step pulls its digest-pinned base once, then reads it from a cache)
#   CHORUS_SOLOIST_IMAGE_CACHE  where the soloist-image step keeps its base and the pinned
#                             Debian packages (default /cache/chorus-soloist-image); warm, the
#                             step needs no network
#   CHORUS_GATE_OUTAGE_SECONDS  the outage-of-minutes run's length in the gate
#                             (default 30; `make firmware-check` runs the committed 130)
#   IDF_PY_BUILD_JOBS         idf.py's ninja job count; passed through explicitly
#   CHORUS_ALSA_PREFIX        a rootless alsa-lib for the alsa-null step when the
#                             system has no libasound.so.2 (default /cache/opt/chorus-alsa;
#                             SKIPPED under CI when neither exists)
#   UV_PROJECT_ENVIRONMENT    where the ha-test and ha-hassfest steps keep the Home
#                             Assistant integration's virtual environment (default
#                             /cache/venvs/chorus-ha; never inside the repository); they fetch
#                             the pinned Python and the locked packages once, then need no
#                             network (a missing uv fails the step, under CI too)
#   CHORUS_HA_CORE            where the ha-hassfest step keeps its checkout of Home Assistant
#                             core at the pinned tag (default /cache/chorus-ha-core); cloned
#                             once, then no network
#   (the web-test and web-build steps install web/'s locked packages into web/node_modules
#   with the pinned node and pnpm of mise.toml; the first run fetches them once, into pnpm's
#   store; a missing tool fails the step, under CI too)
#   PLAYWRIGHT_BROWSERS_PATH, CHORUS_CHROMIUM_LIBS, CHORUS_CHROMIUM_FONTS
#                             where the web-smoke step finds the pinned Chromium build and,
#                             on a host with no root, its libraries and fonts (tools/web.sh
#                             says each default; `bash tools/web.sh smoke-install` downloads
#                             the build once, and a missing one fails the step)
#   NEXTEST_TEST_THREADS     how many tests run at once (default: .config/nextest.toml)
#   CHORUS_TEST_PART          `gate-changed` only: K/N, this run's part of N that run at once on
#                             a runner each (.github/workflows/ci.yml). When the change selects
#                             chorus-server, part K runs the K-th of N slices of the tests, and
#                             part 1 every other step too; when it does not, part 1 runs
#                             everything and the others nothing. Unset: everything, in one run
#   CHORUS_GATE_PART          the full gate only: the one part (FULL_STEPS, below) this run is, as
#                             nightly.yml and a pull request labelled full-gate run it, a job and
#                             a runner each. Unset: every step, in one run
#   CHORUS_GATE_PARTS_LOG     where the verdict part finds the other parts' logs, a directory
#                             gate-logs-<part> each (default target/gate-parts)
#   CHORUS_FIRMWARE_JOBS      make's job count for the firmware host build (default 8)

# Every step function is invoked by name through step(), which shellcheck
# cannot see.
# shellcheck disable=SC2329

set -u
cd "$(dirname "$0")/.." || exit 2

# The gate already runs under the machine's BUILD_RUNNER (the Makefile wraps it), so every make
# it runs again is told to run plainly: an inner target asking the runner again would wait for a
# second slot while the gate holds the first. A command-line value also overrides one that
# arrives through MAKEFLAGS or the environment. setsid runs the make binary, not this function,
# so web_step's setsid line and the `env ... make` firmware-check steps pass the same two values
# themselves.
make() { command make BUILD_RUNNER= RELEASE_RUNNER= "$@"; }
ROOT="$(pwd)"

MODE="${1:-full}"

# The full gate's steps, in the order one run runs them: the step, the part it belongs to, and the
# steps it needs before it. Each is a case of script_step, below, which runs it by name.
#
# A part is one CI job on a runner of its own, and its steps still run one after another, so
# nothing whose verdict depends on timing (the wall-clock tests, determinism, alsa-null, the
# firmware's session checks, the emulator) shares a host with anything it did not share one with
# before. `checks` is the cheap steps: the other parts start only when it passed, as one run stops
# after them. `verdict` runs last, on the other parts' logs, and holds them to this list.
#
# A step that needs the workspace built and is not here with `build` before it builds it itself
# (build_once in tools/lib.sh; cargo does for the tests). check_full_steps refuses a list that is
# not whole, in every mode, so the shortest gate finds it.
CHEAP_PART=checks
VERDICT_PART=verdict
FULL_STEPS='
conventions               checks       -
fmt                       checks       -
clippy                    checks       -
ha-test                   app          -
ha-hassfest               app          -
web-test                  app          -
web-build                 app          -
build                     app          -
ha-live                   app          build
web-live                  app          build
web-smoke                 app          build
test                      test         -
determinism               determinism  -
firmware-check            endpoint     -
firmware-sanitize         endpoint     -
verify                    determinism  -
alsa-null                 determinism  -
firmware-esp32s3-wired    firmware     -
firmware-esp32s3-wifi     firmware     -
firmware-esp32s3-modules  firmware     -
firmware-esp32s3-twoway   firmware     -
firmware-esp32s3-sub      firmware     -
firmware-esp32s3-qemu     emulator     -
firmware-profiles         verdict      firmware-esp32s3-wired,firmware-esp32s3-wifi,firmware-esp32s3-modules,firmware-esp32s3-twoway,firmware-esp32s3-sub,firmware-esp32s3-qemu
qemu-boot                 emulator     firmware-esp32s3-qemu
ota-qemu                  emulator     firmware-esp32s3-qemu
image                     app          -
soloist-image             app          -
soloist-lists             app          image,soloist-image
endpoint-packages         app          -
'
full_steps() { awk 'NF' <<< "$FULL_STEPS"; }
# The parts, in the order they first appear, the verdict last.
full_parts() {
    full_steps | awk -v v="$VERDICT_PART" '$2 != v && !seen[$2]++ { print $2 } END { print v }'
}
# Every step is in the list once, in one part, after the steps it needs and in their part (the
# verdict's are in the parts before it), and the list and script_step's cases are the same set.
check_full_steps() {
    local cases bad
    cases="$(declare -f script_step | sed -n 's/^ *\([a-z0-9][a-z0-9-]*\))$/\1/p')"
    bad="$(full_steps | CASES="$cases" awk -v cheap="$CHEAP_PART" -v verdict="$VERDICT_PART" '
        BEGIN { n = split(ENVIRON["CASES"], c, "\n"); for (i = 1; i <= n; i++) runs[c[i]] = 1 }
        NF != 3 { print "\"" $0 "\" is not a step, one part and its needs"; next }
        $2 !~ /^[a-z][a-z0-9]*$/ { print $1 " is in no part (" $2 ")"; next }
        $1 in part { print $1 " is listed twice (" part[$1] ", " $2 ")"; next }
        !($1 in runs) { print $1 " is no case of script_step" }
        $2 == cheap && other { print $1 " is a cheap step listed after " other }
        $2 != cheap { other = $1 }
        { part[$1] = $2; m = $3 == "-" ? 0 : split($3, need, ",")
          for (i = 1; i <= m; i++) {
              if (!(need[i] in part)) print $1 " needs " need[i] ", which is not listed before it"
              else if (part[need[i]] != $2 && $2 != verdict) print $1 " needs " need[i] ", which is in another part (" part[need[i]] ")"
          } }
        END { for (r in runs) if (!(r in part)) print r " is a case of script_step and in no part" }')"
    [ -z "$bad" ] && return 0
    printf '%s\n' "$bad" | sort | sed 's/^/gate: the full gate step list: /' >&2
    return 1
}

# Every cargo build in the gate, and every one its steps and tests start, is a
# one-shot build: incremental compilation would write gigabytes of small cache
# files (2.7 GB in 23,730 files in one goal worktree, measured 2026-10-03) for a
# rebuild that never comes. Exported so the nested builds agree with the gate's
# and reuse its artifacts. The code built is the same either way.
export CARGO_INCREMENTAL=0

# The pinned test runner (mise.toml), run through mise as tools/endpoint-package.sh
# runs its pinned tools.
NEXTEST_VERSION="$(sed -n 's|^"aqua:nextest-rs/nextest/cargo-nextest" = "\(.*\)"$|\1|p' mise.toml)"

LOG="${CHORUS_GATE_LOG:-${CARGO_TARGET_DIR:-$ROOT/target}/gate}"
PARTS_LOG="${CHORUS_GATE_PARTS_LOG:-${CARGO_TARGET_DIR:-$ROOT/target}/gate-parts}"
# Taken out of the environment: `verify` runs this script's own tests.
GATE_PART="${CHORUS_GATE_PART:-}"
unset CHORUS_GATE_PART
FAILED=()
T0=$(date +%s.%N)

elapsed() { awk -v a="$1" -v b="$2" 'BEGIN{printf "%.1f", b-a}'; }

step() {
    run_step "$@"
    report_step "$1"
}

# The two halves of a step: its run, which leaves "<rc> <seconds>" beside its log under this run's
# process number, and its line in the summary. conventions() runs several at once and reports them
# after, in order.
run_step() {
    local name="$1"
    shift
    local s e rc
    rm -f "$LOG/$name.rc.$$"
    s=$(date +%s.%N)
    ( "$@" ) > "$LOG/$name.log" 2>&1
    rc=$?
    e=$(date +%s.%N)
    echo "$rc $(elapsed "$s" "$e")" > "$LOG/$name.rc.$$"
}
report_step() {
    local name="$1" rc="" took=""
    # A step that was killed before it could say how it ended did not pass.
    [ ! -f "$LOG/$name.rc.$$" ] || read -r rc took < "$LOG/$name.rc.$$"
    rm -f "$LOG/$name.rc.$$"
    [[ "$rc" =~ ^[0-9]+$ ]] || rc=125 took=0.0
    printf 'gate: %-22s rc=%-3s %7ss\n' "$name" "$rc" "$took" | tee -a "$LOG/summary.txt"
    if [ "$rc" -ne 0 ]; then
        FAILED+=("$name")
        # What failed, by name, then the tail: a workspace run's tail is its passing doc-tests.
        bash tools/failure-lines.sh "$LOG/$name.log" | sed "s/^/  $name| /"
        tail -n 15 "$LOG/$name.log" | sed "s/^/  $name| /"
    fi
}

# The workspace tests: every test under nextest, then the documentation tests,
# which nextest does not run. Both run even when the first fails, so a red run
# names every failing test.
workspace_tests() {
    local rc=0
    if [ -z "$NEXTEST_VERSION" ]; then
        echo "mise.toml pins no aqua:nextest-rs/nextest/cargo-nextest; the gate runs the workspace tests with it"
        return 2
    fi
    MISE_TRUSTED_CONFIG_PATHS="$ROOT" \
        mise exec "aqua:nextest-rs/nextest/cargo-nextest@$NEXTEST_VERSION" -- \
        cargo nextest run --workspace --locked || rc=1
    cargo test --doc --workspace --locked || rc=1
    return "$rc"
}

# After the cheap steps: stop here when any of them failed, naming them and the
# steps that will not run.
stop_if_cheap_steps_failed() {
    [ "${#FAILED[@]}" -eq 0 ] && return 0
    local T1
    T1=$(date +%s.%N)
    printf 'gate: STOPPED after the cheap steps: %s failed; not run: %s\n' "${FAILED[*]}" "$*" |
        tee -a "$LOG/summary.txt"
    printf 'gate: FAIL (%s), wall-clock %ss\n' "${FAILED[*]}" "$(elapsed "$T0" "$T1")" | tee -a "$LOG/summary.txt"
    exit 1
}

# --- the conventions checks (also the whole of gate-fast) -----------------------

# docs/conventions.md: every rule names its check, and every check is a
# tools/conventions/check-*.sh script run here as its own timed step (the
# conventions table check holds the two lists to each other).
#
# They run side by side, one for each processor: each reads the tree, writes only in a scratch
# directory of its own and is graded on no time (a check that cannot promise that does not belong
# here). The two longest start first. Every one runs and is reported, in the order of their names.
conventions() {
    local c at_once names=() first=(shell cppcheck)
    local -A started=()
    at_once="$(nproc)"
    [ "$at_once" -ge 2 ] || at_once=2
    for c in tools/conventions/check-*.sh; do
        c="${c##*/check-}"
        names+=("${c%.sh}")
    done
    for c in "${first[@]}" "${names[@]}"; do
        if [ -z "${started[$c]:-}" ] && [ -f "tools/conventions/check-$c.sh" ]; then
            started[$c]=1
            while [ "$(jobs -rp | wc -l)" -ge "$at_once" ]; do wait -n; done
            run_step "$c" bash "tools/conventions/check-$c.sh" &
        fi
    done
    wait
    for c in "${names[@]}"; do report_step "$c"; done
}

# --- the firmware image ------------------------------------------------------

# ESP-IDF and ccache, for every step that builds an image.
firmware_env() {
    if [ -z "${IDF_PATH:-}" ] && [ -n "${CHORUS_IDF_ENV:-}" ] && [ -f "$CHORUS_IDF_ENV" ]; then
        # shellcheck disable=SC1090
        . "$CHORUS_IDF_ENV" > "$LOG/idf-env.log" 2>&1
    fi
    # A mise shim can be on PATH without a version behind it, so what is asked is
    # whether ccache runs, not whether the name resolves.
    if ! ccache --version > /dev/null 2>&1 && command -v mise > /dev/null 2>&1; then
        PATH="$(mise where github:ccache/ccache@4.14.1 2>/dev/null):$PATH"
    fi
    if ! ccache --version > /dev/null 2>&1; then
        echo "ccache is not on PATH; the gate builds the firmware through it"
        echo "install it rootless: mise install github:ccache/ccache@4.14.1, and put \$(mise where github:ccache/ccache@4.14.1) on PATH"
        return 1
    fi
    export CCACHE_DIR="${CHORUS_CCACHE_DIR:-/cache/ccache/chorus}"
    # Every checkout builds in its own directory, so absolute paths differ
    # between worktrees and would make every compile a miss. ccache rewrites
    # paths under the checkout as relative ones and leaves the working
    # directory out of the hash, so a new worktree's first build hits the cache.
    export CCACHE_BASEDIR="$ROOT"
    export CCACHE_NOHASHDIR=true
    mkdir -p "$CCACHE_DIR"
    echo "ccache: $(ccache --version | head -n 1), CCACHE_DIR=$CCACHE_DIR"
}

# One image per board profile of the one P1 target (esp32s3): the wired
# classes' W5500 default, the compact speakers' Wi-Fi tier, the compact and
# the two-way on their bought modules (DevKitC, Louder Hat Plus, WIZ850io), the
# subwoofer on its (DevKitC, PCM5102A line DAC, WIZ850io), and the emulator's
# board (goal 14). $1 is the board profile (firmware/boards/),
# each built in its own persistent directory and each held to the same safety
# scans.
firmware_idf() {
    local profile="$1"
    firmware_env || return 1
    ccache --zero-stats > /dev/null
    CHORUS_IDF_CCACHE=1 \
        CHORUS_BOARD_PROFILE="$profile" \
        CHORUS_IMAGE_OUT="$ROOT/firmware/build/gate-esp32s3-$profile" \
        IDF_PY_BUILD_JOBS="${IDF_PY_BUILD_JOBS:-2}" \
        bash tools/firmware-image.sh || return 1
    ccache --show-stats | head -n 8
    # The last lines of the step's log: what was built, for which board, on
    # which link.
    echo "firmware image: target esp32s3, board profile $profile"
}

# The emulator's image, booted (goal 14): tools/qemu-boot-run.sh on the
# directory the firmware-esp32s3-qemu step just built, so the image is not
# built twice. It refuses by name when the pinned emulator is absent
# (bash tools/qemu-env.sh install); it is never skipped. Source: simulation.
firmware_qemu_boot() {
    firmware_env || return 1
    CHORUS_IDF_CCACHE=1 \
        CHORUS_IMAGE_OUT="$ROOT/firmware/build/gate-esp32s3-qemu-s3-openeth" \
        CHORUS_QEMU_OUT="$LOG/qemu-boot" \
        IDF_PY_BUILD_JOBS="${IDF_PY_BUILD_JOBS:-2}" \
        bash tools/qemu-boot-run.sh
}

# The firmware update under the emulator (goal 14, line B): tools/ota-qemu-run.sh,
# image A from the directory the firmware-esp32s3-qemu step built, GOOD and BAD
# in directories of their own. Refuses by name like qemu-boot. Source: simulation.
firmware_ota_qemu() {
    firmware_env || return 1
    CHORUS_IDF_CCACHE=1 \
        CHORUS_IMAGE_OUT="$ROOT/firmware/build/gate-esp32s3-qemu-s3-openeth" \
        CHORUS_QEMU_OUT="$LOG/ota-qemu" \
        IDF_PY_BUILD_JOBS="${IDF_PY_BUILD_JOBS:-2}" \
        bash tools/ota-qemu-run.sh
}

# What an image is, from its own build log, into the summary: the target, the board and its ASSUMED
# status with the Needs item, the link, the safety scan's verdict for that target and what the
# image leaves a running speaker of its internal RAM.
image_summary() {
    sed -n -e 's/^  board: *\(.*\)/  board \1/p' -e 's/^  needs item: *\(.*\)/  needs item \1/p' \
        -e 's/^chorus: image built: \(.*\)/  built: \1/p' \
        -e 's/^\(safety scan: .*\)/  \1/p' -e 's/^\(internal RAM: .*\)/  \1/p' "$LOG/$1.log" |
        sed "s/^/gate: $1 /" | tee -a "$LOG/summary.txt"
}

# The profiles the image steps built and scanned in THIS run (each step's log
# ends with `firmware image: target esp32s3, board profile <p>` and carries the
# guard's `safety scan: <p>: ... pass` line) against firmware/boards/*.conf.
# Fails naming the profile when one was not built, did not pass its scan, or
# was built without being a committed profile.
# In the verdict part the steps ran in other jobs, so their logs are in those parts' directories.
profiles_all_built() {
    local committed built scanned p rc=0 logs=("$LOG"/firmware-esp32s3-*.log)
    [ "$GATE_PART" != "$VERDICT_PART" ] || logs=("$PARTS_LOG"/gate-logs-*/firmware-esp32s3-*.log)
    committed="$(for p in firmware/boards/*.conf; do p="${p##*/}"; echo "${p%.conf}"; done | sort)"
    built="$(sed -n 's/^firmware image: target esp32s3, board profile \(.*\)$/\1/p' \
        "${logs[@]}" 2>/dev/null | sort -u)"
    scanned="$(sed -n 's/^safety scan: \([^:]*\): no eFuse write, no Secure Boot, no Flash Encryption, no anti-rollback: pass$/\1/p' \
        "${logs[@]}" 2>/dev/null | sort -u)"
    for p in $committed; do
        if ! printf '%s\n' "$built" | grep -qx -- "$p"; then
            echo "FAIL board-profile-not-built :: firmware/boards/$p.conf has no image step in tools/gate.sh that built it in this run"
            rc=1
        elif ! printf '%s\n' "$scanned" | grep -qx -- "$p"; then
            echo "FAIL board-profile-not-scanned :: the image for $p did not pass tools/firmware-image-guard.sh in this run"
            rc=1
        else
            echo "safety scan: $p: no eFuse write, no Secure Boot, no Flash Encryption, no anti-rollback: pass"
        fi
    done
    for p in $built; do
        if ! printf '%s\n' "$committed" | grep -qx -- "$p"; then
            echo "FAIL image-built-for-no-committed-profile :: $p is not one of firmware/boards/*.conf"
            rc=1
        fi
    done
    [ "$rc" -eq 0 ] && echo "pass firmware-profiles: the images built and scanned are exactly firmware/boards/*.conf: $(echo "$committed" | tr '\n' ' ')"
    return "$rc"
}

# The verdict part's own check: every other part left its log, ended in PASS, and between them they
# ran each step of the list once (`conventions` is its scripts, a step each) and nothing else.
parts_ran_every_step() {
    local p f rc=0 want ran twice
    for p in $(full_parts); do
        [ "$p" != "$VERDICT_PART" ] || continue
        f="$PARTS_LOG/gate-logs-$p/summary.txt"
        if [ ! -f "$f" ]; then
            echo "FAIL: part $p left no summary; it did not run, or not to its end"
            rc=1
        elif ! grep -q '^gate: PASS, ' "$f"; then
            echo "FAIL: part $p did not pass: $(tail -n 1 "$f")"
            rc=1
        fi
    done
    want="$({
        full_steps | awk -v v="$VERDICT_PART" '$2 != v && $1 != "conventions" { print $1 }'
        for f in tools/conventions/check-*.sh; do f="${f##*/check-}"; echo "${f%.sh}"; done
    } | sort)"
    ran="$(sed -n 's/^gate: \([a-z0-9-]*\) *rc=0 .*/\1/p' "$PARTS_LOG"/gate-logs-*/summary.txt 2> /dev/null | sort)"
    twice="$(uniq -d <<< "$ran")"
    [ -z "$twice" ] || { echo "FAIL: passed in more than one part: $(paste -sd' ' - <<< "$twice")"; rc=1; }
    if [ "$(uniq <<< "$ran")" != "$want" ]; then
        diff <(echo "$want") <(uniq <<< "$ran") |
            sed -n -e 's/^< /FAIL: did not pass in any part: /p' -e 's/^> /FAIL: not a step of the full gate: /p'
        rc=1
    fi
    [ "$rc" -eq 0 ] && echo "every part passed; between them they ran each of the $(wc -l <<< "$want") steps once"
    return "$rc"
}

# A script that finds no libasound.so.2 under CI prints SKIPPED and exits 0. In the full gate it
# runs or it is red: a part's runner has the library only because its job installs it.
unskipped() {
    local out rc=0
    out="$(mktemp "${TMPDIR:-/tmp}/chorus-gate-unskipped.XXXXXX")"
    "$@" > "$out" 2>&1 || rc=$?
    cat "$out"
    if [ "$rc" -eq 0 ] && [ "$MODE" = full ] && grep -q '^ *SKIPPED:' "$out"; then
        echo "FAIL: the step printed SKIPPED; in the full gate it runs or it is red"
        rc=1
    fi
    rm -f "$out"
    return "$rc"
}

# A Home Assistant step (ha-test, ha-hassfest, ha-live) is green only when it ran: its make
# target exits 0 AND its output carries the step's own `<name>: PASS` line and no SKIPPED
# line. A run that skipped (no uv, no built server, a narrowed test run) is red
# (docs/decisions/0142-the-home-assistant-gate-steps-run-or-fail.md). HA_TEST_ARGS is passed
# empty so a value in the environment cannot narrow the gate's run.
ha_step() {
    local name="$1" out rc=0
    out="$(mktemp "${TMPDIR:-/tmp}/chorus-gate-$name.XXXXXX")"
    make --no-print-directory "$name" HA_TEST_ARGS= > "$out" 2>&1 || rc=$?
    cat "$out"
    if [ "$rc" -eq 0 ]; then
        # (pytest's own `SKIPPED [1] <file>` summary lines are a test's, not the step's.)
        if grep -q -e '^SKIPPED:' -e "^$name: SKIPPED" "$out"; then
            echo "FAIL: the $name step printed SKIPPED; in the gate it runs or it is red"
            rc=1
        elif ! grep -q "^$name: PASS" "$out"; then
            echo "FAIL: the $name step exited 0 without its '$name: PASS' line; it did not run whole"
            rc=1
        fi
    fi
    rm -f "$out"
    return "$rc"
}
# The live-server test against the chorus-server the build step made.
ha_live() {
    CHORUS_SERVER_BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/chorus-server" ha_step ha-live
}
# The step's verdict line into the summary.
ha_summary() {
    sed -n -e "s/^$1: \\(PASS.*\\)/gate: $1 \\1/p" -e "s/^\\(FAIL: .*\\)/gate: $1 \\1/p" "$LOG/$1.log" | tee -a "$LOG/summary.txt"
}

# A web step (web-test, web-build, web-live, web-smoke) is green only when it ran, like a Home Assistant
# step: its make target exits 0 and prints its own `<name>: PASS` line and no SKIPPED line
# (tools/web.sh).
web_step() {
    local name="$1" out rc=0
    out="$(mktemp "${TMPDIR:-/tmp}/chorus-gate-$name.XXXXXX")"
    if [ -n "${WEB_STEP_SESSION:-}" ]; then
        # --wait: setsid forks when its caller leads a process group, and the step's exit
        # status is the make's either way. A make ended by a signal has none: setsid says so
        # and exits non-zero.
        setsid --wait make --no-print-directory BUILD_RUNNER= RELEASE_RUNNER= "$name" > "$out" 2>&1 || rc=$?
    else
        make --no-print-directory "$name" > "$out" 2>&1 || rc=$?
    fi
    cat "$out"
    if [ "$rc" -eq 0 ]; then
        if grep -q "^$name: SKIPPED" "$out"; then
            echo "FAIL: the $name step printed SKIPPED; in the gate it runs or it is red"
            rc=1
        elif ! grep -q "^$name: PASS" "$out"; then
            echo "FAIL: the $name step exited 0 without its '$name: PASS' line; it did not run whole"
            rc=1
        fi
    fi
    rm -f "$out"
    return "$rc"
}
# The app's live test, against the chorus-server the build step made. It runs in a session
# (and so a process group) of its own, WEB_STEP_SESSION: three CI runs (one of them main at
# 4449bf7) ended inside this step with SIGTERM delivered to every process of the job at once,
# make and the runner's worker included, so the job stopped with exit 143, no failed step and
# no logs. A signal sent to the step's process group now ends the step alone: it is red with
# what it had printed, the gate goes on and the logs are kept.
web_live() {
    WEB_STEP_SESSION=1 CHORUS_SERVER_BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/chorus-server" web_step web-live
}
# The one browser test, against the chorus-server the build step made.
web_smoke() {
    CHORUS_SERVER_BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/chorus-server" web_step web-smoke
}
# The app's output is committed (chorus-server embeds web/dist with no node in the Rust build),
# so it must be what web/src builds: rebuild it, then fail on any difference from the index, a
# changed file or one the build added or removed.
web_build() {
    local changed
    web_step web-build || return 1
    changed="$(git status --porcelain -- web/dist)"
    if [ -n "$changed" ]; then
        printf '%s\n' "$changed"
        git --no-pager diff --stat -- web/dist
        echo "FAIL: web/dist is not what web/src builds; run \`make web-build\` and commit web/dist with the change"
        return 1
    fi
    echo "web-build: web/dist is byte for byte what web/src builds"
}

# Every step of the full gate, by name (FULL_STEPS, above), with its summary lines. The other modes
# run the ones they share through here too, so a step is the same in each: a pull request runs a
# full-gate step when its own script changes (tools/changed.sh prints it as `step <name>`; P15,
# docs/decisions/0276-a-pull-request-runs-the-steps-its-scripts-feed.md).
script_step() {
    case "$1" in
        conventions)
            conventions
            ;;
        fmt)
            step fmt cargo fmt --all --check
            ;;
        clippy)
            step clippy cargo clippy --workspace --all-targets --locked -- -D warnings
            ;;
        # The Home Assistant integration (goal 18): its lint, types and tests under the pinned
        # harness, then Home Assistant's own hassfest over it from the pinned core checkout.
        # Both are under a minute warm, so they come before the builds. (The conventions check
        # of the same rule, check-ha-integration.sh, is step ha-integration.)
        ha-test)
            step ha-test ha_step ha-test
            ha_summary ha-test
            ;;
        ha-hassfest)
            step ha-hassfest ha_step ha-hassfest
            ha_summary ha-hassfest
            ;;
        # The web app (web/): its unit tests under node with no browser, then its committed
        # output rebuilt and held to the index. Seconds each, so before the builds.
        web-test)
            step web-test web_step web-test
            ;;
        web-build)
            step web-build web_build
            ;;
        build)
            step build cargo build --workspace --all-targets --locked
            ;;
        # The integration against the chorus-server the build step just made, on loopback: join,
        # unjoin, volume, group volume, sources and an announcement through Home Assistant's
        # service calls (goal 18; tests/test_live_server.py).
        ha-live)
            step ha-live ha_live
            ha_summary ha-live
            ;;
        # The app's live test (web/live/): its elements and state layer in node, with no browser,
        # against the server just built: two rooms and a bonded set rendered, a volume change and
        # a mute through them read back from /api/state, another client's change followed.
        web-live)
            step web-live web_live
            ha_summary web-live
            ;;
        # The one browser test (web/smoke/): headless Chromium loads the app from the server
        # just built, through a fake login. About 5 s.
        web-smoke)
            step web-smoke web_smoke
            ha_summary web-smoke
            ;;
        test)
            step test workspace_tests
            ;;
        determinism)
            step determinism make --no-print-directory verify-control-determinism
            ;;
        firmware-check)
            step firmware-check env CHORUS_OUTAGE_SECONDS="${CHORUS_GATE_OUTAGE_SECONDS:-30}" \
                make --no-print-directory BUILD_RUNNER= RELEASE_RUNNER= firmware-check
            ;;
        # The same suites built again with the sanitizers in them: their own step, so that a
        # report is not looked for in firmware-check's log and its cost shows in every summary.
        firmware-sanitize)
            step firmware-sanitize make --no-print-directory firmware-sanitize
            ;;
        verify)
            step verify make --no-print-directory verify
            ;;
        alsa-null)
            step alsa-null unskipped make --no-print-directory verify-alsa-null
            ;;
        firmware-esp32s3-wired)
            step firmware-esp32s3-wired firmware_idf brick-s3-wired
            image_summary firmware-esp32s3-wired
            ;;
        firmware-esp32s3-wifi)
            step firmware-esp32s3-wifi firmware_idf compact-s3-wifi
            image_summary firmware-esp32s3-wifi
            ;;
        firmware-esp32s3-modules)
            step firmware-esp32s3-modules firmware_idf devkitc-s3-louderhat-wired
            image_summary firmware-esp32s3-modules
            ;;
        firmware-esp32s3-twoway)
            step firmware-esp32s3-twoway firmware_idf devkitc-s3-louderhat-twoway
            image_summary firmware-esp32s3-twoway
            ;;
        firmware-esp32s3-sub)
            step firmware-esp32s3-sub firmware_idf devkitc-s3-pcm5102-sub
            image_summary firmware-esp32s3-sub
            ;;
        firmware-esp32s3-qemu)
            step firmware-esp32s3-qemu firmware_idf qemu-s3-openeth
            image_summary firmware-esp32s3-qemu
            ;;
        # Every board profile is built and scanned (goal 14): a profile added to
        # firmware/boards without an image step here would ship unbuilt and
        # unguarded, so the two sets are held to each other.
        firmware-profiles)
            step firmware-profiles profiles_all_built
            ;;
        # The emulator's image, booted against a real server: adopted, and the same
        # speaker after a reboot. The run prints its own wall-clock.
        qemu-boot)
            step qemu-boot firmware_qemu_boot
            sed -n -e 's/^qemu-boot: \(.*\)/gate: qemu-boot \1/p' "$LOG/qemu-boot.log" | tee -a "$LOG/summary.txt"
            ;;
        # A good image installed and confirmed, a bad one rolled back by the
        # bootloader, both by the server's explicit install (line B).
        ota-qemu)
            step ota-qemu firmware_ota_qemu
            sed -n -e 's/^ota-qemu: \(.*\)/gate: ota-qemu \1/p' "$LOG/ota-qemu.log" | tee -a "$LOG/summary.txt"
            ;;
        image)
            step image make --no-print-directory image
            ;;
        # The Soloist receiver image (goal 17), built from pinned packages and tested
        # unpacked; then the listings of both images and the release, held to "no
        # Soloist file" (conventions rule 24). The image prints its own wall-clock.
        soloist-image)
            step soloist-image make --no-print-directory soloist-image
            sed -n -e 's/^soloist-image: \(manifest digest .*\|wall-clock .*\)/gate: soloist-image \1/p' "$LOG/soloist-image.log" | tee -a "$LOG/summary.txt"
            ;;
        soloist-lists)
            step soloist-lists make --no-print-directory soloist-lists
            ;;
        # Both architectures: the two cross builds and their checks take about 45 s
        # cold and 9 s warm here (measured 2026-09-30), inside the gate's budget.
        endpoint-packages)
            step endpoint-packages unskipped make --no-print-directory endpoint-packages
            ;;
        *)
            echo "gate: step $1 was asked for, which tools/gate.sh does not have" | tee -a "$LOG/summary.txt"
            FAILED+=("$1")
            ;;
    esac
}

check_full_steps || exit 2
case "$MODE" in
    steps) full_steps; exit 0 ;;
    parts) full_parts; exit 0 ;;
esac
# The full gate's part this run is (CHORUS_GATE_PART, above); empty is all of it.
if [ -n "$GATE_PART" ] && { [ "$MODE" != full ] || ! full_parts | grep -qx -- "$GATE_PART"; }; then
    echo "gate: CHORUS_GATE_PART is '$GATE_PART' in mode $MODE; it is one of: $(full_parts | paste -sd' ' -), in mode full only"
    exit 2
fi
mkdir -p "$LOG"
: > "$LOG/summary.txt"

echo "gate: $MODE${GATE_PART:+ (part $GATE_PART)}, $(git rev-parse --short HEAD 2>/dev/null), $(cargo --version), IDF_PY_BUILD_JOBS=${IDF_PY_BUILD_JOBS:-2}" | tee -a "$LOG/summary.txt"

# Which part of a split changed-only gate this is (CHORUS_TEST_PART, above); 1 when it is not split.
PART=1
if [ -n "${CHORUS_TEST_PART:-}" ]; then
    if [ "$MODE" != changed ] || ! [[ "$CHORUS_TEST_PART" =~ ^([1-9][0-9]?)/([1-9][0-9]?)$ ]] ||
        [ "${BASH_REMATCH[1]}" -gt "${BASH_REMATCH[2]}" ]; then
        echo "gate: CHORUS_TEST_PART is '$CHORUS_TEST_PART' in mode $MODE; it is K/N, K from 1 to N, in mode changed only"
        exit 2
    fi
    PART="${BASH_REMATCH[1]}"
fi

[ "$PART" -gt 1 ] || [ "$MODE" = full ] || conventions

if [ "$MODE" = tier-fast ]; then
    # The steps of the full gate that check the Rust code itself, without the long runs (the
    # determinism, firmware, verify and image steps): cargo test builds what it tests, so the
    # separate build step is left to the full tier.
    script_step fmt
    script_step clippy
    stop_if_cheap_steps_failed ha-test web-test web-build test
    for s in ha-test web-test web-build test; do script_step "$s"; done
fi

if [ "$MODE" = changed ]; then
    # The pull request's gate: the conventions checks above, then only what the change
    # touches (tools/changed.sh): fmt, clippy and the tests of the touched crates and the
    # crates that depend on them, the Home Assistant integration's tests, the app's tests and
    # rebuild, and the firmware's host checks, each only when its tree changed, then the full
    # gate's steps whose own scripts changed (P15). A docs-only
    # change builds and tests nothing. The full gate runs nightly on main
    # (.github/workflows/nightly.yml). The target is two minutes: over it, a warning, not a
    # failure.
    base="${CHORUS_GATE_BASE:-$(git merge-base origin/main HEAD 2> /dev/null || echo HEAD)}"
    plan="$(bash tools/changed.sh "$base")" || { echo "gate: tools/changed.sh failed"; exit 1; }
    mapfile -t crates < <(printf '%s\n' "$plan" | awk '$1 == "crate" { print $2 }')
    mapfile -t steps < <(printf '%s\n' "$plan" | awk '$1 == "step" { print $2 }')
    mapfile -t libs < <(printf '%s\n' "$plan" | awk '$1 == "crate" && $3 == "lib" { print $2 }')
    pkgs=()
    for c in "${crates[@]}"; do pkgs+=(-p "$c"); done
    docpkgs=()
    for c in "${libs[@]}"; do docpkgs+=(-p "$c"); done
    printf 'gate: changed since %s: %s\n' "$(git rev-parse --short "$base")" \
        "$(printf '%s\n' "$plan" | awk '{ print ($1 == "crate" || $1 == "step" ? $2 : $1) }' | paste -sd' ' -)" |
        tee -a "$LOG/summary.txt"
    [ -n "$plan" ] || echo "gate: nothing to build or test (no crate, web/, integrations/, firmware/ or gate step script change)" | tee -a "$LOG/summary.txt"
    # CHORUS_TEST_PART (above). The tests are worth splitting only where chorus-server's are among
    # them: its wall-clock group runs one test at a time and is most of the run.
    partition=()
    if [ -n "${CHORUS_TEST_PART:-}" ] && printf '%s\n' "${crates[@]}" | grep -qx chorus-server; then
        partition=(--partition "slice:$CHORUS_TEST_PART")
        echo "gate: tests: slice $CHORUS_TEST_PART" | tee -a "$LOG/summary.txt"
    fi
    if [ "$PART" -gt 1 ]; then
        # The other parts' tests and nothing else: part 1 runs every other step.
        [ "${#partition[@]}" -gt 0 ] || crates=()
        libs=() docpkgs=() steps=() plan=""
    fi
    if [ "${#crates[@]}" -gt 0 ] && [ "$PART" -eq 1 ]; then
        script_step fmt
        step clippy       cargo clippy "${pkgs[@]}" --all-targets --locked -- -D warnings
    fi
    stop_if_cheap_steps_failed ha-test web-test web-build firmware-check firmware-sanitize test "${steps[@]}"
    if printf '%s\n' "$plan" | grep -qx ha; then
        script_step ha-test
    fi
    if printf '%s\n' "$plan" | grep -qx web; then
        script_step web-test
        script_step web-build
    fi
    if printf '%s\n' "$plan" | grep -qx firmware; then
        script_step firmware-check
        script_step firmware-sanitize
    fi
    if [ "${#crates[@]}" -gt 0 ]; then
        changed_tests() {
            local rc=0
            MISE_TRUSTED_CONFIG_PATHS="$ROOT" \
                mise exec "aqua:nextest-rs/nextest/cargo-nextest@$NEXTEST_VERSION" -- \
                cargo nextest run "${pkgs[@]}" "${partition[@]}" --locked --no-tests=pass || rc=1
            if [ "${#docpkgs[@]}" -gt 0 ]; then
                cargo test --doc "${docpkgs[@]}" --locked || rc=1
            fi
            return "$rc"
        }
        step test         changed_tests
        # How many tests ran: a green step prints nothing else, and the parts' counts have to add up.
        sed 's/\x1b\[[0-9;]*m//g' "$LOG/test.log" | grep -E '^ *Summary \[' | sed 's/^ */gate: tests: /' |
            tee -a "$LOG/summary.txt"
    fi
    # A changed gate step script: that step, and the steps it needs before it (tools/changed.sh).
    # Over the two-minute target as most are, it warns like any other slow run.
    for s in "${steps[@]}"; do
        script_step "$s"
    done
    T1=$(date +%s.%N)
    took="$(elapsed "$T0" "$T1")"
    if awk -v t="$took" 'BEGIN { exit !(t > 120) }'; then
        msg="the changed-only gate took ${took}s, over its two-minute target"
        if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::warning::$msg"; else echo "gate: WARNING: $msg"; fi
    fi
fi

if [ "$MODE" = full ]; then
    # The verdict part first holds the other parts' logs to the list; one run has no parts to hold.
    [ "$GATE_PART" != "$VERDICT_PART" ] || step parts parts_ran_every_step
    mapfile -t todo < <(full_steps | awk -v p="$GATE_PART" 'p == "" || $2 == p { print $1 }')
    mapfile -t cheap < <(full_steps | awk -v p="$CHEAP_PART" '$2 == p { print $1 }')
    # The cheap steps lead the list, so in a run that has them the stop comes once they are done.
    if [ "${todo[0]}" = "${cheap[0]}" ]; then
        for s in "${cheap[@]}"; do script_step "$s"; done
        todo=("${todo[@]:${#cheap[@]}}")
        [ "${#todo[@]}" -eq 0 ] || stop_if_cheap_steps_failed "${todo[@]}"
    fi
    for s in "${todo[@]}"; do script_step "$s"; done
fi

T1=$(date +%s.%N)
if [ "${#FAILED[@]}" -eq 0 ]; then
    printf 'gate: PASS, wall-clock %ss\n' "$(elapsed "$T0" "$T1")" | tee -a "$LOG/summary.txt"
    exit 0
fi
printf 'gate: FAIL (%s), wall-clock %ss\n' "${FAILED[*]}" "$(elapsed "$T0" "$T1")" | tee -a "$LOG/summary.txt"
exit 1
