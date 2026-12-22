#!/usr/bin/env bash
# What a change touches, for the changed-only gate (`make gate-changed`, tools/gate.sh changed):
# the files that differ from BASE (committed, staged, unstaged and untracked), mapped to what
# has to be checked. Prints one line per area:
#   crate <package> <lib|bin>  a workspace crate the change touches, one that depends on such a
#                              crate through normal or build dependencies, however far, or one
#                              whose tests use any of those (a dev-dependency, from
#                              `cargo metadata`); `lib` when it has a library target (and so
#                              documentation tests). A dev-dependency is not followed further:
#                              it reaches its own package's tests and nothing that uses the
#                              package
#   web | ha | firmware        the app (web/, which also touches chorus-server, the crate that
#                              embeds web/dist), the Home Assistant integration (integrations/),
#                              the ESP32-S3 endpoint (firmware/)
# A file under fixtures/, config/ or third_party/, or a root .conf, touches every crate and tree
# that names its path. A test that reads a file of a tree its manifest does not name is
# followed by hand (READ BY TESTS below), and selects its own crate alone, not what depends on
# it. The workspace manifest, the lock file, the toolchain pin and the nextest
# configuration touch every crate.
#   step <name>                a full-gate step (tools/gate.sh) whose own script changed, with the
#                              steps it needs before it (P15, decided by the owner 2026-12-21;
#                              docs/decisions/0276-a-pull-request-runs-the-steps-its-scripts-
#                              feed.md), one line each, in the full gate's order:
#     tools/image.sh, tools/zig-musl-cc.sh, deploy/compose.yaml
#                                                image
#     tools/build-dir.sh, tools/soloist-image.sh, tools/soloist-image-test.py,
#     tools/soloist-lists.py, deploy/soloist/*
#                                                image soloist-image soloist-lists
#                                                (soloist-lists reads both images' trees)
#     tools/qemu-boot-run.sh                     build firmware-esp32s3-qemu qemu-boot
#     tools/qemu/*, tools/qemu-env.sh            build firmware-esp32s3-qemu qemu-boot ota-qemu
#     tools/ota-qemu-run.sh, tools/firmware-stage.sh
#                                                build firmware-esp32s3-qemu ota-qemu
#     tools/endpoint-package.sh                  endpoint-packages
#   (tools/web.sh prints `web`, as web/ does, without chorus-server's tests.)
# Anything else (other docs and tools, workflows) prints nothing: the conventions checks, which the
# changed-only gate always runs, are what hold those. tools/gate.sh, tools/changed.sh,
# tools/lib.sh and tools/firmware-image.sh feed nearly every step; their test is the full gate,
# which a pull request labelled `full-gate` runs (.github/workflows/ci.yml).
#
#   tools/changed.sh BASE
#   tools/changed.sh --steps BASE   the step lines only, with no cargo (ci.yml's plan step)
#   tools/changed.sh --rust BASE    `rust` when the change touches any crate, nothing when it
#                                   does not, with no cargo (ci.yml's plan step again)
set -u
cd "$(dirname "$0")/.." || exit 2
only=""
case "${1:-}" in
    --steps | --rust)
        only="${1#--}"
        shift
        ;;
esac
base="${1:?usage: tools/changed.sh [--steps | --rust] BASE}"

# A git that fails must not read as a change that touches nothing: ci.yml skips tests on that.
if ! listed="$(git diff --name-only "$base"...HEAD && git diff --name-only HEAD &&
    git ls-files --others --exclude-standard)"; then
    echo "tools/changed.sh: git could not list what differs from $base" >&2
    exit 1
fi
mapfile -t files < <(printf '%s\n' "$listed" | sed '/^$/d' | sort -u)

dirs=()
tests=()
all=0
web=0
ha=0
firmware=0
steps=()
for f in "${files[@]}"; do
    # READ BY TESTS: files the tests of another tree open by path.
    case "$f" in
        crates/client-linux/src/sync.rs) firmware=1 ;;               # firmware/tests/test_playout.c
        crates/server/src/metrics.rs) ha=1 ;;                        # tests/aiochorus/test_metrics.py
        docs/chorusctl.md) tests+=(chorus-ctl) ;;                    # tests/docs.rs
        docs/mqtt.md) tests+=(chorus-mqtt) ;;                        # tests/payloads.rs
        docs/measurements/low-latency-budget-sim.md | docs/measurements/latency-growth-sim.md)
            tests+=(chorus-sync) ;;                                  # tests/{lowlat_budget,latency_growth}.rs
        docs/measurements/rig3-*.md) tests+=(chorus-measure) ;;      # tests/report_shape.rs
        deploy/endpoint/chorus-client.service) tests+=(chorus-client-linux) ;; # endpoint_package_config.rs
        docs/control-page.md) dirs+=(crates/server) ;;               # control/mod.rs embeds it
        docs/control-plane.md | docs/chimes.md | docs/decisions/0103-*) web=1 ;; # web/test
    esac
    # A gate step's own script: that step and the steps it needs before it (the table above).
    case "$f" in
        tools/image.sh | tools/zig-musl-cc.sh | deploy/compose.yaml)
            steps+=(image) ;;
        tools/build-dir.sh | tools/soloist-image.sh | tools/soloist-image-test.py | \
            tools/soloist-lists.py | deploy/soloist/*)
            steps+=(image soloist-image soloist-lists) ;;
        tools/qemu-boot-run.sh)
            steps+=(build firmware-esp32s3-qemu qemu-boot) ;;
        tools/qemu/* | tools/qemu-env.sh)
            steps+=(build firmware-esp32s3-qemu qemu-boot ota-qemu) ;;
        tools/ota-qemu-run.sh | tools/firmware-stage.sh)
            steps+=(build firmware-esp32s3-qemu ota-qemu) ;;
        tools/endpoint-package.sh)
            steps+=(endpoint-packages) ;;
        tools/web.sh) web=1 ;;
    esac
    case "$f" in
        Cargo.toml | Cargo.lock | rust-toolchain.toml | .config/nextest.toml) all=1 ;;
        crates/*/*)
            d="${f#crates/}"
            dirs+=("crates/${d%%/*}")
            # crates/audio-path/src/scan.rs reads the source of every crate.
            [[ "$f" != *.rs ]] || tests+=(chorus-audio-path)
            ;;
        # chorus-server embeds web/dist (crates/server/build.rs) and its tests read it.
        web/*) web=1; dirs+=("crates/server") ;;
        integrations/*) ha=1 ;;
        # crates/protocol/tests/firmware_session.rs builds the endpoint from firmware/ and holds
        # a session with it.
        firmware/*) firmware=1; tests+=(chorus-protocol) ;;
        fixtures/* | config/* | third_party/* | *.conf)
            # The path's first two components (fixtures/dsp, config/sync.conf), as the
            # code names them.
            key="$(printf '%s' "$f" | cut -d/ -f1-2)"
            grep_rc=0
            hits="$(git grep -l -F -- "$key" -- crates firmware web integrations)" || grep_rc=$?
            # 1 is no match; more is an error.
            if [ "$grep_rc" -gt 1 ]; then
                echo "tools/changed.sh: git grep for $key failed (exit $grep_rc)" >&2
                exit 1
            fi
            while IFS= read -r hit; do
                case "$hit" in
                    crates/*) d="${hit#crates/}"; dirs+=("crates/${d%%/*}") ;;
                    firmware/*) firmware=1; tests+=(chorus-protocol) ;;
                    web/*) web=1 ;;
                    integrations/*) ha=1 ;;
                esac
            done <<< "$hits"
            ;;
    esac
done

if [ "$only" = rust ]; then
    if [ "$all" = 1 ] || [ "${#dirs[@]}" -gt 0 ] || [ "${#tests[@]}" -gt 0 ]; then echo rust; fi
    exit 0
fi

# The steps once each, in the full gate's order.
for s in build firmware-esp32s3-qemu qemu-boot ota-qemu image soloist-image soloist-lists \
    endpoint-packages; do
    for want in "${steps[@]}"; do
        if [ "$want" = "$s" ]; then
            echo "step $s"
            break
        fi
    done
done
[ "$only" = steps ] && exit 0
[ "$web" = 1 ] && echo web
[ "$ha" = 1 ] && echo ha
[ "$firmware" = 1 ] && echo firmware
[ "$all" = 0 ] && [ "${#dirs[@]}" -eq 0 ] && [ "${#tests[@]}" -eq 0 ] && exit 0

cargo metadata --no-deps --format-version 1 --locked |
    CHANGED_ALL="$all" CHANGED_DIRS="${dirs[*]:-}" CHANGED_TESTS="${tests[*]:-}" ROOT="$(pwd)" python3 -c '
import json, os, sys
meta = json.load(sys.stdin)
root = os.environ["ROOT"]
pkgs = {p["name"]: p for p in meta["packages"]}
def rel(p):
    return os.path.relpath(os.path.dirname(p["manifest_path"]), root)
touched = set(os.environ["CHANGED_DIRS"].split())
want = set(pkgs) if os.environ["CHANGED_ALL"] == "1" else {n for n, p in pkgs.items() if rel(p) in touched}
users = {n: set() for n in pkgs}
testers = {n: set() for n in pkgs}
for n, p in pkgs.items():
    for d in p["dependencies"]:
        if d["name"] in pkgs:
            (testers if d["kind"] == "dev" else users)[d["name"]].add(n)
todo = list(want)
while todo:
    for u in users[todo.pop()]:
        if u not in want:
            want.add(u)
            todo.append(u)
want |= {t for n in want for t in testers[n]}
# Read by its tests alone, so nothing that depends on it can differ.
want |= set(os.environ["CHANGED_TESTS"].split())
for n in sorted(want):
    lib = any("lib" in t["kind"] or "rlib" in t["kind"] for t in pkgs[n]["targets"])
    print("crate", n, "lib" if lib else "bin")
'
