#!/usr/bin/env bash
# The endpoint's host suites under AddressSanitizer and UndefinedBehaviorSanitizer:
# the run half of `make -f firmware/Makefile sanitize`, which builds them with
# SANITIZE=1 in a directory of its own and names them here (gate step
# firmware-sanitize). Their verdicts on the plain build are `firmware-check`'s; what
# this adds is that a read past a buffer, a leak or undefined arithmetic on the way
# to a right verdict is red too.
#
#   1. Every object of the build is instrumented: a unit compiled without the flags
#      would pass here with nothing looking at it.
#   2. The canary (sanitizer_canary.c): a planted fault per detector, and each has to
#      end the program with that detector's report. So a flag lost, or a host where
#      a detector does not work, is red by name.
#   3. Every suite, side by side: none is graded on time or shares a file.
#   4. The session binary against a real chorus-server on loopback
#      (identity-session.sh): firmware/src/session.c, which reads what a server
#      sends, has no suite of its own. Its reports go to files, because a script that
#      starts the endpoint may expect it to exit non-zero.
#
#   BUILD=<the sanitizer build's directory> bash firmware/tests/sanitized.sh <suite>...

set -euo pipefail

FW="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=../../tools/lib.sh
source "$FW/../tools/lib.sh"

BUILD="${BUILD:?the sanitizer build directory}"
[ "$#" -gt 0 ] || { say "FAIL sanitized.sh was given no suite to run"; exit 2; }

# UBSan reads its own variable even where AddressSanitizer is linked beside it.
OPTIONS="halt_on_error=1:abort_on_error=0:print_stacktrace=1"
export ASAN_OPTIONS="$OPTIONS:detect_leaks=1:detect_stack_use_after_return=1:strict_string_checks=1"
export UBSAN_OPTIONS="$OPTIONS"
REPORT='runtime error: |ERROR: (Address|Leak)Sanitizer'

LOGS="$BUILD/logs"
rm -rf "$LOGS"
mkdir -p "$LOGS"
# What is red, said where it is found and again at the end: the gate shows a red step's last lines.
RED=()
red() {
    say "FAIL $1"
    RED+=("$1")
}

# --- 1. every object is instrumented ------------------------------------------

mapfile -t objects < <(find "$BUILD" -name '*.o' | sort)
bare="$(comm -23 <(printf '%s\n' "${objects[@]}") \
    <(nm -A -u "${objects[@]}" | sed -n 's/^\(.*\.o\):.* __asan_init$/\1/p' | sort -u))"
if [ -z "$bare" ]; then
    say "pass every one of the ${#objects[@]} objects is instrumented"
else
    red "compiled without the sanitizers: $(printf '%s' "$bare" | sed "s|^$BUILD/||" | paste -sd' ' -)"
fi

# --- 2. the canary -------------------------------------------------------------

# canary <fault> <the report it has to end with>
canary() {
    local rc=0 log="$LOGS/canary-$1.log"
    "$BUILD/sanitizer_canary" "$1" 16 > "$log" 2>&1 || rc=$?
    if [ "$rc" -ne 0 ] && grep -qF -- "$2" "$log"; then
        say "pass a planted $1 goes red: $(grep -m 1 -F -- "$2" "$log" | sed 's/^[=0-9]*//')"
    else
        red "a planted $1 did not go red (exit $rc, no '$2'): $(tail -n 1 "$log")"
    fi
}
rc=0
"$BUILD/sanitizer_canary" none 16 > "$LOGS/canary-none.log" 2>&1 || rc=$?
if [ "$rc" -eq 0 ]; then
    say "pass the canary with no fault runs to its end"
else
    red "the canary with no fault exits $rc: $(tail -n 3 "$LOGS/canary-none.log")"
fi
canary heap-read 'ERROR: AddressSanitizer: heap-buffer-overflow'
canary leak 'ERROR: LeakSanitizer: detected memory leaks'
canary signed-overflow 'runtime error: signed integer overflow'
canary float-cast 'is outside the range of representable values'

# --- 3. the suites -------------------------------------------------------------

# One suite, into its own log; its exit status beside it.
suite() {
    local rc=0 args=()
    # The decoders' suite has libopus's own judge check what it wrote.
    [ "$1" != test_codec ] || args=("$BUILD/opus_compare")
    CHORUS_CODEC_OUT="$BUILD/codec-out" "$BUILD/$1" "${args[@]}" > "$LOGS/$1.log" 2>&1 || rc=$?
    echo "$rc" > "$LOGS/$1.rc"
}
at_once="$(nproc)"
for s in "$@"; do
    while [ "$(jobs -rp | wc -l)" -ge "$at_once" ]; do wait -n || true; done
    suite "$s" &
done
wait
for s in "$@"; do
    rc="$(cat "$LOGS/$s.rc" 2> /dev/null || echo "none: it was killed")"
    if [ "$rc" = 0 ]; then
        say "pass $(tail -n 1 "$LOGS/$s.log")"
        continue
    fi
    if grep -q -E "$REPORT" "$LOGS/$s.log"; then
        red "$s (exit $rc): $(grep -m 1 -E "$REPORT" "$LOGS/$s.log")"
        grep -m 1 -A 30 -E "$REPORT" "$LOGS/$s.log" | tail -n +2 | sed 's/^/    /'
    else
        red "$s (exit $rc), with no sanitizer report"
        { grep '^FAIL ' "$LOGS/$s.log" || tail -n 15 "$LOGS/$s.log"; } | sed 's/^/    /'
    fi
done

# --- 4. the session over a real socket -------------------------------------------

say ""
export ASAN_OPTIONS="$ASAN_OPTIONS:log_path=$LOGS/session-report"
export UBSAN_OPTIONS="$UBSAN_OPTIONS:log_path=$LOGS/session-report"
BUILD="$BUILD" bash "$FW/tests/identity-session.sh" || red "the session on loopback did not hold (above)"
for report in "$LOGS"/session-report*; do
    [ -f "$report" ] || continue
    red "the session: $(grep -m 1 -E "$REPORT" "$report" || echo "a report with no headline")"
    head -n 40 "$report" | sed 's/^/    /'
done

say ""
if [ "${#RED[@]}" -eq 0 ]; then
    say "firmware-sanitize: PASS, $# suites and a real session with no report"
    exit 0
fi
say "firmware-sanitize: ${#RED[@]} failed:"
printf '  %s\n' "${RED[@]}"
exit 1
