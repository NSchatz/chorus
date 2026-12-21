#!/usr/bin/env bash
# One emulator step run again and again, to catch a rare guest panic with its
# backtrace decoded: the nightly workflow's by-hand soak (its `soak_step` and
# `soak_runs` inputs), never part of the gate. It stops at the first run that
# fails, whose logs (and backtraces.log, decoded by tools/qemu/lib.sh) stay in
# target/gate/<step>/ for the workflow to upload; every run before it passed.
# Source: simulation; a count of passes is not timing evidence.
#
# Needs what the step itself needs (the pinned emulator, ESP-IDF, each loaded
# by the step's own script); the images are built by the first run and rebuilt
# incrementally after it. CI only: it builds images, which this repository
# never does on a developer's machine. CHORUS_SOAK_SECONDS bounds the soak.
#
#   bash tools/qemu-soak.sh <qemu-boot|ota-qemu> <runs>

source "$(dirname "$0")/lib.sh"

STEP="${1:?usage: bash tools/qemu-soak.sh <qemu-boot|ota-qemu> <runs>}"
RUNS="${2:?usage: bash tools/qemu-soak.sh <qemu-boot|ota-qemu> <runs>}"
case "$STEP" in
    qemu-boot | ota-qemu) ;;
    *) note "qemu-soak: the step is qemu-boot or ota-qemu, not '$STEP'"; exit 2 ;;
esac
case "$RUNS" in
    '' | *[!0-9]*) note "qemu-soak: runs is a positive whole number, not '$RUNS'"; exit 2 ;;
esac
if [ "$RUNS" -lt 1 ]; then
    note "qemu-soak: runs is at least 1"
    exit 2
fi

# A bound on the whole soak (ASSUMED, not a measurement): under GitHub's
# 6-hour job limit, so a long soak still ends by itself and its logs upload.
DEADLINE=$(($(date +%s) + ${CHORUS_SOAK_SECONDS:-18000}))

OUT="$TARGET_DIR/gate/$STEP"
mkdir -p "$TARGET_DIR/gate"
SUMMARY="$TARGET_DIR/gate/soak.log"
: > "$SUMMARY"

i=0
while [ "$i" -lt "$RUNS" ]; do
    if [ "$(date +%s)" -ge "$DEADLINE" ]; then
        say "soak: out of time after $i passing runs of $RUNS; a failure is rarer than 1 in $i on this runner" |
            tee -a "$SUMMARY"
        exit 0
    fi
    i=$((i + 1))
    start=$(date +%s)
    if CHORUS_QEMU_OUT="$OUT" bash "$REPO_ROOT/tools/$STEP-run.sh" \
        > "$TARGET_DIR/gate/$STEP.log" 2>&1; then
        say "soak: $STEP run $i of $RUNS passed ($(($(date +%s) - start)) s)" | tee -a "$SUMMARY"
        continue
    fi
    say "soak: $STEP run $i of $RUNS FAILED ($(($(date +%s) - start)) s), after $((i - 1)) passes" |
        tee -a "$SUMMARY"
    tail -n 40 "$TARGET_DIR/gate/$STEP.log"
    if [ -s "$OUT/backtraces.log" ]; then
        say "--- $OUT/backtraces.log"
        cat "$OUT/backtraces.log"
    else
        say "soak: no backtrace was printed (not a panic, or the console was cut off)"
    fi
    exit 1
done
say "soak: $STEP passed all $RUNS runs; a failure is rarer than 1 in $RUNS on this runner" |
    tee -a "$SUMMARY"
