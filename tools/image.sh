#!/usr/bin/env bash
# `make image`: the chorus-server OCI image, built with no container daemon, and
# its test.
#
# A static (musl) chorus-server goes onto a digest-pinned distroless base with
# umoci, and the OCI layout is written as one tarball. The test then unpacks the
# tarball the way a runtime would (umoci unpack, rootless), runs the unpacked
# binary's `--help`, and starts it with the control plane on loopback and reads
# `GET /api/state` back, so the image is shown to hold a server that serves.
#
# Nothing is pushed from here: CI pushes (docs/release.md).
#
# Tools (rootless, pinned): crane 0.22.1 (aqua:google/go-containerregistry) and
# umoci 0.6.0 (aqua:opencontainers/umoci), run through mise; the Rust toolchain
# and its musl target from rust-toolchain.toml; and zig (the `core:zig` pin of
# mise.toml) as the C compiler for that target.
#
# The server links C since goal 16: libopus, for Ogg Opus (crates/decode,
# crates/opus-sys). zig compiles those units against musl's headers through
# tools/zig-musl-cc.sh; the link is still rustc's own over its self-contained
# musl, so the binary stays what it was, a static position-independent
# executable, which the test below holds (docs/decisions/0122-the-server-decoders.md).
#
# Output: CHORUS_IMAGE_OUT (default target/image/chorus-server-oci.tar).

set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd)"

# gcr.io/distroless/static-debian12:nonroot, the multi-platform index digest,
# resolved with `crane digest` on 2026-09-29 and again on 2026-09-30 (unchanged).
BASE_REF="gcr.io/distroless/static-debian12"
BASE_DIGEST="sha256:afa5c872c891853ca7fcf1f12c3edb23f7eeef36189728842dd51042ff57f7ab"
CRANE=(mise exec aqua:google/go-containerregistry@0.22.1 -- crane)
UMOCI=(mise exec aqua:opencontainers/umoci@0.6.0 -- umoci)
TARGET=x86_64-unknown-linux-musl
pin() { sed -n "s|^\"$1\" = \"\(.*\)\"$|\1|p" mise.toml; }
ZIG_VERSION="$(pin core:zig)"
[ -n "$ZIG_VERSION" ] || { echo "image: mise.toml pins no core:zig"; exit 2; }

TD="${CARGO_TARGET_DIR:-$ROOT/target}"
OUT="${CHORUS_IMAGE_OUT:-$TD/image/chorus-server-oci.tar}"
# What the build itself writes (the musl target directory, zig's cache, the staged tree, the
# Dockerfile's build context and its check) is read by nothing afterwards: it goes where
# tools/build-dir.sh says (the tmpfs when it fits, else the lane's shared directory), never
# into a directory of this worktree's own. The tarball and the pulled base stay under $TD.
# shellcheck source=tools/build-dir.sh
. "$ROOT/tools/build-dir.sh"
BD="$(throwaway_build_dir image)"
mkdir -p "$BD"
echo "image: build directory $BD"
WORK="$BD/image/work"
BASE_CACHE="${CHORUS_IMAGE_BASE_CACHE:-$TD/image/base-${BASE_DIGEST#sha256:}}"

# Every timestamp in the image is the commit's, so two builds of one commit
# differ only where umoci itself is not reproducible.
EPOCH="$(git log -1 --format=%ct)"
CREATED="$(date -u -d "@$EPOCH" +%Y-%m-%dT%H:%M:%SZ)"
REVISION="$(git rev-parse HEAD)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"

# The C compiler of the musl target (the `cc` crate reads this variable), and
# what makes its output the same from one build to the next.
export CHORUS_ZIG_VERSION="$ZIG_VERSION"
export CC_x86_64_unknown_linux_musl="$ROOT/tools/zig-musl-cc.sh"
export SOURCE_DATE_EPOCH="$EPOCH"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$BD/zig-cache}"

echo "image: building chorus-server for $TARGET (C by zig $ZIG_VERSION)"
CARGO_TARGET_DIR="$BD" cargo build --release --locked --target "$TARGET" -p chorus-server --bins
# The wakeup-jitter probe rides along for the owner's production run inside the
# deployed container (docs/measurements/host-wakeup-jitter.md, "Next"); it never
# runs unless invoked.
CARGO_TARGET_DIR="$BD" cargo build --release --locked --target "$TARGET" -p chorus-hostprobe --bin chorus-wakeup-probe
# The command line over the control API (docs/chorusctl.md), so a deployed
# server is driven from inside its own container: `docker exec <c> chorusctl
# rooms list`, against CHORUS_SERVER, which the image's config sets below.
CARGO_TARGET_DIR="$BD" cargo build --release --locked --target "$TARGET" -p chorus-ctl --bin chorusctl
# The host contract's own tests under the image's libc: musl stubs some calls glibc
# implements (sched_setscheduler fails with ENOSYS there, docs/decisions/0225), and the
# workspace suite runs on glibc only.
echo "image: chorus-hostctl's tests on $TARGET"
CARGO_TARGET_DIR="$BD" cargo test --release --locked --target "$TARGET" -p chorus-hostctl

# A cache without its index.json is incomplete and is pulled again. CI's Rust build cache
# restores this directory with every file removed and every directory kept (rust-cache v2.9.2,
# MIT, src/cleanup.ts cleanTargetDir, read 2026-10-09), so the stale tree goes first: `mv` into
# an existing directory would nest the pull inside it (the nightly run of 2026-10-08).
if [ ! -f "$BASE_CACHE/index.json" ]; then
    echo "image: pulling $BASE_REF@$BASE_DIGEST"
    rm -rf "$BASE_CACHE.tmp" "$BASE_CACHE"
    "${CRANE[@]}" pull --format=oci --platform linux/amd64 "$BASE_REF@$BASE_DIGEST" "$BASE_CACHE.tmp"
    mv -T "$BASE_CACHE.tmp" "$BASE_CACHE"
fi

rm -rf "$WORK"
mkdir -p "$WORK" "$(dirname "$OUT")"
cp -r "$BASE_CACHE" "$WORK/layout"
# umoci addresses a manifest by its ref name, which crane does not write.
python3 - "$WORK/layout/index.json" <<'EOF'
import json, sys
p = sys.argv[1]
index = json.load(open(p))
assert len(index["manifests"]) == 1, "expected one platform manifest"
index["manifests"][0].setdefault("annotations", {})["org.opencontainers.image.ref.name"] = "base"
json.dump(index, open(p, "w"))
EOF

STAGE="$WORK/stage"
mkdir -p "$STAGE/usr/local/bin" "$STAGE/etc/chorus"
install -m 0755 "$BD/$TARGET/release/chorus-server" "$STAGE/usr/local/bin/chorus-server"
install -m 0755 "$BD/$TARGET/release/chorus-rt-spin" "$STAGE/usr/local/bin/chorus-rt-spin"
install -m 0755 "$BD/$TARGET/release/chorus-wakeup-probe" "$STAGE/usr/local/bin/chorus-wakeup-probe"
install -m 0755 "$BD/$TARGET/release/chorusctl" "$STAGE/usr/local/bin/chorusctl"
install -m 0644 config/verification.conf "$STAGE/etc/chorus/verification.conf"
# The notices the binary's third-party code asks for (libopus: BSD-3-Clause,
# reproduced; Symphonia: MPL-2.0, where its source is), with the exact crates
# and versions this build links.
MPL_CRATES="$(cargo tree --locked -e normal -p chorus-server --prefix none --format '{p}|{l}' --target "$TARGET" |
    awk -F'|' '$2 ~ /MPL-2.0/ {split($1, a, " "); print a[1] " " substr(a[2], 2)}' | LC_ALL=C sort -u)"
[ -n "$MPL_CRATES" ] || { echo "image: no MPL-2.0 crate found, but chorus-server links Symphonia"; exit 2; }
mkdir -p "$STAGE/usr/share/doc/chorus"
install -m 0644 third_party/opus/COPYING "$STAGE/usr/share/doc/chorus/libopus-COPYING"
# The wake-word model compiled into the server (Apache-2.0): its licence and NOTICE.
install -m 0644 third_party/wakeword/LICENSE "$STAGE/usr/share/doc/chorus/wakeword-LICENSE"
install -m 0644 third_party/wakeword/NOTICE "$STAGE/usr/share/doc/chorus/wakeword-NOTICE"
{
    cat deploy/THIRD-PARTY-NOTICES.md
    while read -r name ver; do
        echo "- \`$name\` $ver: https://crates.io/crates/$name/$ver"
    done <<< "$MPL_CRATES"
} > "$STAGE/usr/share/doc/chorus/THIRD-PARTY-NOTICES.md"
chmod 0644 "$STAGE/usr/share/doc/chorus/THIRD-PARTY-NOTICES.md"
# The zone state directory. A rootless insert records every file as root's, and
# the image runs as 65532, so the directory is world-writable with the sticky
# bit (as /tmp is) rather than owned; a mounted volume takes its place in a run.
mkdir -p "$STAGE/var/lib/chorus"
chmod 1777 "$STAGE/var/lib/chorus"
find "$STAGE" -exec touch -h -d "@$EPOCH" {} +

L="$WORK/layout"
"${UMOCI[@]}" insert --rootless --image "$L:base" --tag chorus-server \
    --history.created "$CREATED" --history.created_by "tools/image.sh" "$STAGE" /
# The default run is the deployable shape (B-15): audio on 4010, the control
# plane on 4020, zones persisted under /var/lib/chorus. Host networking and the
# real-time limits are the run's to grant; deploy/run-server.sh grants them.
"${UMOCI[@]}" config --image "$L:chorus-server" --created "$CREATED" \
    --history.created "$CREATED" --history.created_by "tools/image.sh" \
    --config.entrypoint /usr/local/bin/chorus-server \
    --clear config.cmd \
    --config.cmd --listen --config.cmd 0.0.0.0:4010 \
    --config.cmd --control-listen --config.cmd 0.0.0.0:4020 \
    --config.cmd --state-file --config.cmd /var/lib/chorus/zones.state \
    --config.cmd --source --config.cmd silence \
    --config.cmd --serve-forever \
    --config.env CHORUS_SERVER=127.0.0.1:4020 \
    --config.exposedports 4010/tcp --config.exposedports 4020/tcp \
    --config.volume /var/lib/chorus \
    --config.user 65532:65532 \
    --config.label "org.opencontainers.image.title=chorus-server" \
    --config.label "org.opencontainers.image.version=$VERSION" \
    --config.label "org.opencontainers.image.revision=$REVISION" \
    --config.label "org.opencontainers.image.base.name=$BASE_REF@$BASE_DIGEST"
"${UMOCI[@]}" rm --image "$L:base"
"${UMOCI[@]}" gc --layout "$L"

(cd "$L" && tar --sort=name --mtime="@$EPOCH" --owner=0 --group=0 --numeric-owner \
    -cf "$OUT" oci-layout index.json blobs)
echo "image: $OUT, $(du -k "$OUT" | cut -f1) KiB, sha256 $(sha256sum "$OUT" | cut -d' ' -f1)"

# --- the test ------------------------------------------------------------------

# deploy/Dockerfile's build context, staged from its COPY lines, must compile on
# its own (B-14: it once lacked docs/, which the server includes at build time).
# No daemon is needed to show that: the same paths, the same cargo command.
CTX="$WORK/docker-context"
mkdir -p "$CTX"
sed -n 's/^COPY \([^-][^ ]*\) \(.*\)$/\1 \2/p' deploy/Dockerfile | while read -r src dst; do
    mkdir -p "$CTX/$(dirname "${dst#./}")"
    cp -r "$src" "$CTX/${dst#./}"
done
cp rust-toolchain.toml "$CTX/"   # the Dockerfile's base is the same pinned release
echo "image test: the Dockerfile's build context: $(cd "$CTX" && find . -maxdepth 1 -mindepth 1 | sort | tr '\n' ' ')"
(cd "$CTX" && CARGO_TARGET_DIR="$BD/docker-context-target" cargo check --locked --workspace --bins --quiet)
echo "image test: the Dockerfile's build context compiles"

T="$WORK/test"
mkdir -p "$T/layout"
tar -xf "$OUT" -C "$T/layout"
"${UMOCI[@]}" unpack --rootless --image "$T/layout:chorus-server" "$T/bundle" > /dev/null
BIN="$T/bundle/rootfs/usr/local/bin/chorus-server"
python3 - "$T/bundle/config.json" <<'EOF'
import json, sys
c = json.load(open(sys.argv[1]))
args = c["process"]["args"]
assert args[0] == "/usr/local/bin/chorus-server", args
assert "--control-listen" in args, args
env = c["process"]["env"]
assert "CHORUS_SERVER=127.0.0.1:4020" in env, env
print("image test: entrypoint and command:", " ".join(args))
EOF

# The binary is what it was before it linked C: static, position-independent,
# asking the system for no loader and no library.
ELF_TYPE="$(readelf -h "$BIN" | sed -n 's/^ *Type: *//p')"
case "$ELF_TYPE" in
    DYN*) ;;
    *) echo "image test: FAIL: chorus-server is '$ELF_TYPE', not a position-independent executable"; exit 1 ;;
esac
if readelf -d "$BIN" | grep -q NEEDED; then
    echo "image test: FAIL: chorus-server needs a shared library"; exit 1
fi
if readelf -lW "$BIN" | grep -q INTERP; then
    echo "image test: FAIL: chorus-server asks for a program interpreter"; exit 1
fi
STRIPPED="$T/chorus-server.stripped"
strip -o "$STRIPPED" "$BIN"
echo "image test: chorus-server is a static PIE (no NEEDED, no INTERP): $(stat -c %s "$BIN") bytes, $(stat -c %s "$STRIPPED") stripped"

# The notices are in the image, and name every MPL-2.0 crate the binary links.
DOC="$T/bundle/rootfs/usr/share/doc/chorus"
cmp -s third_party/opus/COPYING "$DOC/libopus-COPYING" ||
    { echo "image test: FAIL: the image does not carry libopus's COPYING"; exit 1; }
for notice in LICENSE NOTICE; do
    cmp -s "third_party/wakeword/$notice" "$DOC/wakeword-$notice" ||
        { echo "image test: FAIL: the image does not carry the wake-word model's $notice"; exit 1; }
done
while read -r name ver; do
    grep -qF "https://crates.io/crates/$name/$ver" "$DOC/THIRD-PARTY-NOTICES.md" ||
        { echo "image test: FAIL: the notices do not say where $name $ver's source is"; exit 1; }
done <<< "$MPL_CRATES"
echo "image test: notices: libopus-COPYING and THIRD-PARTY-NOTICES.md ($(printf '%s\n' "$MPL_CRATES" | wc -l) MPL-2.0 crates named)"

echo "image test: $ (unpacked rootfs)/usr/local/bin/chorus-server --help"
"$BIN" --help | tee "$T/help.txt" | head -n 5
grep -q '^usage: chorus-server' "$T/help.txt"

# The unpacked server, started the way the image's command starts it but on
# loopback, and without the real-time grants no test machine gives. The ports
# are picked free and then released, so another process can take one first;
# a start that loses that race is retried on new ports, three times at most.
# The sockets are closed before the ports are printed: printed first, the
# server could start while this python still held them, and lose every retry.
free_ports() {
    python3 -c '
import socket
s = [socket.socket() for _ in range(2)]
for x in s: x.bind(("127.0.0.1", 0))
ports = [x.getsockname()[1] for x in s]
for x in s: x.close()
print(*ports, flush=True)'
}
# What the deploy files grant has to hold what the server maps. It locks all of that, now and
# later (mlockall(2)), so past RLIMIT_MEMLOCK the next thread's stack is refused, and a container
# that restarts `unless-stopped` never comes up. The kernel counts the whole of VmSize, which a
# server that locks nothing shows as well. A quarter of the grant stays free for what is mapped
# once music plays.
MEMLOCK="$(sed -n 's/^      memlock: \([0-9]*\)$/\1/p' deploy/compose.yaml)"
[ -n "$MEMLOCK" ] || { echo "image test: FAIL: deploy/compose.yaml grants no memlock"; exit 1; }
grep -qxF "MEMLOCK=\"\${CHORUS_MEMLOCK:-$MEMLOCK}\"" deploy/run-server.sh ||
    { echo "image test: FAIL: deploy/run-server.sh does not grant the memlock of deploy/compose.yaml, $MEMLOCK"; exit 1; }
grep -A 1 -e '--memlock-wanted-bytes' deploy/compose.yaml | grep -qF "\"$MEMLOCK\"" ||
    { echo "image test: FAIL: deploy/compose.yaml's --memlock-wanted-bytes is not the memlock it grants, $MEMLOCK"; exit 1; }
fits_memlock() { # <pid> <what runs>
    local kib threads
    kib="$(sed -n 's/^VmSize:[^0-9]*\([0-9]*\) kB$/\1/p' "/proc/$1/status")"
    threads="$(sed -n 's/^Threads:[^0-9]*//p' "/proc/$1/status")"
    if [ "$((kib * 1024))" -gt "$((MEMLOCK * 3 / 4))" ]; then
        echo "image test: FAIL: $2 maps $kib KiB with $threads threads: more than three quarters of the $((MEMLOCK / 1024)) KiB of locked memory the deploy files grant"
        exit 1
    fi
    echo "image test: $2 maps $kib KiB with $threads threads; the deploy files grant $((MEMLOCK / 1024)) KiB of locked memory"
}
STATE=""
PID=""
trap 'if [ -n "$PID" ]; then kill "$PID" 2>/dev/null || true; fi' EXIT
for attempt in 1 2 3; do
    read -r AUDIO CONTROL < <(free_ports)
    "$BIN" --listen "127.0.0.1:$AUDIO" --control-listen "127.0.0.1:$CONTROL" \
        --state-file "$T/zones.state" --zone kitchen --source tone --serve-forever \
        --allow-non-realtime --no-lock-memory > "$T/server.log" 2>&1 &
    PID=$!
    for _ in $(seq 1 50); do
        if STATE="$(curl -fsS "http://127.0.0.1:$CONTROL/api/state" 2>/dev/null)"; then
            break
        fi
        kill -0 "$PID" 2>/dev/null || break
        sleep 0.1
    done
    if printf '%s' "$STATE" | grep -q kitchen; then
        break
    fi
    kill "$PID" 2>/dev/null || true
    wait "$PID" 2>/dev/null || true
    if ! grep -q 'Address in use' "$T/server.log"; then
        break
    fi
    echo "image test: attempt $attempt lost a port race, retrying on new ports"
done
if ! printf '%s' "$STATE" | grep -q kitchen; then
    echo "image test: FAIL: GET /api/state did not name the declared zone"
    cat "$T/server.log"
    exit 1
fi
echo "image test: GET /api/state -> $(printf '%s' "$STATE" | head -c 160)"
fits_memlock "$PID" "the plain server"
# chorusctl in the image answers from the running server: the room it lists
# is the zone the server was started with.
CTL="$T/bundle/rootfs/usr/local/bin/chorusctl"
ROOMS="$(CHORUS_SERVER="127.0.0.1:$CONTROL" "$CTL" rooms list)" ||
    { echo "image test: FAIL: chorusctl rooms list failed against the running server"; exit 1; }
printf '%s\n' "$ROOMS" | grep -q kitchen ||
    { echo "image test: FAIL: chorusctl rooms list did not name the declared zone: $ROOMS"; exit 1; }
echo "image test: chorusctl rooms list -> $(printf '%s' "$ROOMS" | tr '\n' ' ' | head -c 160)"
# The healthcheck a compose file runs (the image has no shell): healthy against
# the running server, unhealthy against a port nothing listens on.
"$BIN" --health-check "127.0.0.1:$CONTROL"
read -r DEAD _ < <(free_ports)
if "$BIN" --health-check "127.0.0.1:$DEAD"; then
    echo "image test: FAIL: --health-check reported a dead port healthy"
    exit 1
fi
# The decoders in the image's own binary run (goal 16): one fixture of every
# settled format, staged beside the test and not in the image, decoded by the
# unpacked server. libopus here is the zig-compiled build, not the host build
# the crate's own tests run. Lossless formats and Opus (integer arithmetic)
# must give the fixture's hash; MP3 and Vorbis (floating point) its frame count.
M="$T/media"
mkdir -p "$M"
field() { sed -n "s/^$2 = //p" "fixtures/decode/$1.fields"; }
for name in wav-tone44-s16 flac-sweep48-s24 alac-tone44-s16-moov-first alac-sweep48-s24-moov-last \
    mp3-tone44 vorbis-tone44 opus-tone44 opus-sweep48; do
    file="$(field "$name" file)"
    cp "fixtures/decode/$file" "$M/$file"
    line="$("$BIN" --probe-media "$M/$file")"
    want="codec=$(field "$name" codec) rate=$(field "$name" sample_rate_hz) channels=$(field "$name" channels)"
    hash="$(field "$name" decode_f32_fnv1a64)"
    case "$line" in
        *"probe-media: $want bits="*" frames=$(field "$name" frames) "*) ;;
        *) echo "image test: FAIL: --probe-media $file: $line (wanted $want, $(field "$name" frames) frames)"; exit 1 ;;
    esac
    if [ -n "$hash" ]; then
        case "$line" in
            *" pcm_f32_fnv1a64=$hash") ;;
            *) echo "image test: FAIL: --probe-media $file: $line (wanted the exact decode $hash)"; exit 1 ;;
        esac
    fi
    echo "image test: --probe-media $file -> ${line#chorus-server: probe-media: }"
done
for name in aac-in-mp4 aac-adts; do
    file="$(field "$name" file)"
    cp "fixtures/decode/$file" "$M/$file"
    if "$BIN" --probe-media "$M/$file" > "$T/aac.out" 2> "$T/aac.err"; then
        echo "image test: FAIL: --probe-media decoded $file, which is AAC"; exit 1
    fi
    grep -qx "chorus-server: probe-media refused: $(field "$name" refusal)" "$T/aac.err" ||
        { echo "image test: FAIL: $file was refused, but not by name: $(cat "$T/aac.err")"; exit 1; }
    echo "image test: --probe-media $file -> $(cat "$T/aac.err")"
done

# The UPnP AV media renderers in the image's own binary (goal 16, docs/upnp.md):
# a second server with --upnp, everything on loopback (its discovery socket on
# an ephemeral port and its notifications to a loopback port, so no multicast
# and no port 1900), and the kitchen's device description read over HTTP.
UPNP_DIR="$T/upnp"
mkdir -p "$UPNP_DIR"
read -r UPNP_AUDIO UPNP_NOTIFY < <(free_ports)
"$BIN" --listen "127.0.0.1:$UPNP_AUDIO" --control-listen 127.0.0.1:0 \
    --state-file "$UPNP_DIR/zones.state" --zone kitchen --source tone --serve-forever \
    --slots 1 --players 1 --upnp --upnp-listen 127.0.0.1:0 --upnp-ssdp-port 0 \
    --upnp-ssdp-group "127.0.0.1:$UPNP_NOTIFY" \
    --allow-non-realtime --no-lock-memory > "$UPNP_DIR/server.log" 2>&1 &
UPNP_PID=$!
SOL_PID=""
BIG_PID=""
stop_servers() {
    if [ -n "$PID" ]; then kill "$PID" 2>/dev/null || true; fi
    if [ -n "$UPNP_PID" ]; then kill "$UPNP_PID" 2>/dev/null || true; fi
    if [ -n "$SOL_PID" ]; then kill "$SOL_PID" 2>/dev/null || true; fi
    if [ -n "$BIG_PID" ]; then kill "$BIG_PID" 2>/dev/null || true; fi
}
trap stop_servers EXIT
UPNP_HTTP=""
UPNP_UDN=""
for _ in $(seq 1 100); do
    UPNP_HTTP="$(sed -n 's/.*upnp renderers listening on=\([^ ]*\).*/\1/p' "$UPNP_DIR/server.log" | head -n 1)"
    UPNP_UDN="$(sed -n 's/.*upnp renderer appeared target=room:kitchen udn=\([^ ]*\).*/\1/p' "$UPNP_DIR/server.log" | head -n 1)"
    if [ -n "$UPNP_HTTP" ] && [ -n "$UPNP_UDN" ]; then
        break
    fi
    kill -0 "$UPNP_PID" 2>/dev/null || break
    sleep 0.1
done
if [ -z "$UPNP_HTTP" ] || [ -z "$UPNP_UDN" ]; then
    echo "image test: FAIL: the server with --upnp did not announce a renderer for the kitchen"
    cat "$UPNP_DIR/server.log"
    exit 1
fi
DESC="$(curl -fsS "http://$UPNP_HTTP/upnp/$UPNP_UDN/desc.xml")"
printf '%s' "$DESC" | grep -q 'urn:schemas-upnp-org:device:MediaRenderer:1' ||
    { echo "image test: FAIL: the description is not a MediaRenderer:1: $DESC"; exit 1; }
printf '%s' "$DESC" | grep -q "<UDN>uuid:$UPNP_UDN</UDN>" ||
    { echo "image test: FAIL: the description does not carry the UDN $UPNP_UDN"; exit 1; }
echo "image test: --upnp: GET http://$UPNP_HTTP/upnp/$UPNP_UDN/desc.xml -> MediaRenderer:1, $(printf '%s' "$DESC" | sed -n 's/.*<friendlyName>\(.*\)<\/friendlyName>.*/friendlyName \1/p')"
kill "$UPNP_PID" 2>/dev/null || true
wait "$UPNP_PID" 2>/dev/null || true
UPNP_PID=""

# The Soloist receivers' flags (goal 17, docs/soloist.md): the override a host
# with receivers adds, deploy/soloist/server.compose.yaml, restates the command
# of deploy/compose.yaml (Compose replaces a command whole), so the two are held
# to each other here: the override is the base's command plus --slots,
# --soloist-dir and --soloist-receivers, and nothing else. Then the image's own
# server is started with exactly those added flags (the directory a scratch one,
# with no receiver container: a receiver that has not started is not an error),
# and refuses by exit code 11 a receiver directory that is not there.
SOLOIST_FLAGS="$(python3 - deploy/compose.yaml deploy/soloist/server.compose.yaml <<'EOF'
import re, sys

def command(path):
    items, on = [], False
    for line in open(path):
        if re.match(r"^    command:\s*$", line):
            on = True
        elif on and re.match(r"^      - ", line):
            value = line[8:].strip().strip('"')
            items.append(re.sub(r"^\$\{[A-Z_]+:-(.*)\}$", r"\1", value))
        elif on and not re.match(r"^\s*(#.*)?$", line):
            on = False
    return items

base, over = command(sys.argv[1]), command(sys.argv[2])
added = [(i, over[i + 1]) for i, flag in enumerate(over) if flag in ("--slots", "--soloist-dir", "--soloist-receivers")]
rest = [x for i, x in enumerate(over) if not any(i in (at, at + 1) for at, _ in added)]
if not base or rest != base or len(added) != 3:
    sys.exit("image test: FAIL: deploy/soloist/server.compose.yaml's command is not deploy/compose.yaml's plus --slots, --soloist-dir and --soloist-receivers:\n  base     %s\n  override %s" % (base, over))
print(" ".join("%s %s" % (over[at], value) for at, value in added))
EOF
)"
SOL_DIR="$T/soloist"
mkdir -p "$SOL_DIR/receivers"
# shellcheck disable=SC2086 # the flags are words: --slots 4 --soloist-dir <dir> --soloist-receivers 4
set -- ${SOLOIST_FLAGS/\/run\/chorus\/soloist/$SOL_DIR/receivers}
SOL_STATE=""
for attempt in 1 2 3; do
    read -r SOL_AUDIO SOL_CONTROL < <(free_ports)
    "$BIN" --listen "127.0.0.1:$SOL_AUDIO" --control-listen "127.0.0.1:$SOL_CONTROL" \
        --state-file "$SOL_DIR/zones.state" --zone kitchen --source tone --serve-forever \
        "$@" --allow-non-realtime --no-lock-memory > "$SOL_DIR/server.log" 2>&1 &
    SOL_PID=$!
    for _ in $(seq 1 50); do
        if SOL_STATE="$(curl -fsS "http://127.0.0.1:$SOL_CONTROL/api/state" 2>/dev/null)"; then
            break
        fi
        kill -0 "$SOL_PID" 2>/dev/null || break
        sleep 0.1
    done
    if printf '%s' "$SOL_STATE" | grep -q kitchen || ! grep -q 'Address in use' "$SOL_DIR/server.log"; then
        break
    fi
    kill "$SOL_PID" 2>/dev/null || true
    wait "$SOL_PID" 2>/dev/null || true
    echo "image test: attempt $attempt lost a port race, retrying on new ports"
done
if ! printf '%s' "$SOL_STATE" | grep -q kitchen || ! kill -0 "$SOL_PID" 2>/dev/null; then
    echo "image test: FAIL: the server did not serve with the override's flags: $*"
    cat "$SOL_DIR/server.log"
    exit 1
fi
fits_memlock "$SOL_PID" "the server with the override's flags"
kill "$SOL_PID" 2>/dev/null || true
wait "$SOL_PID" 2>/dev/null || true
SOL_PID=""
SOL_RC=0
timeout 30 "$BIN" --listen 127.0.0.1:0 --control-listen 127.0.0.1:0 --state-file "$SOL_DIR/none.state" \
    --zone kitchen --source tone --serve-forever --slots 1 --soloist-dir "$SOL_DIR/absent" \
    --soloist-receivers 1 --allow-non-realtime --no-lock-memory > "$SOL_DIR/absent.log" 2>&1 || SOL_RC=$?
[ "$SOL_RC" -eq 11 ] ||
    { echo "image test: FAIL: a receiver directory that is not there gave exit $SOL_RC, not 11"; cat "$SOL_DIR/absent.log"; exit 1; }
echo "image test: the override's command is the base's plus: $SOLOIST_FLAGS; the image's server serves with them (GET /api/state), and exits 11 without the receiver directory"

# The largest house the documentation sizes (docs/proposals/P11-concurrent-streams.md: 8 streams
# with their players, 16 receivers, phone apps), with 32 speakers. On a CI runner, whose sudo can
# raise the limit as Docker does, its memory is really locked; elsewhere only its size is held.
BIG="$T/largest"
mkdir -p "$BIG/receivers"
LOCK=(--no-lock-memory)
if [ "${CI:-}" = true ] && sudo -n prlimit --pid $$ --memlock="$MEMLOCK:$MEMLOCK"; then
    LOCK=(--memlock-wanted-bytes "$MEMLOCK")
fi
ROOMS=()
for n in 1 2 3 4 5 6 7 8; do ROOMS+=(--zone "room$n"); done
"$BIN" --listen 127.0.0.1:0 --control-listen 127.0.0.1:0 --state-file "$BIG/zones.state" \
    "${ROOMS[@]}" --source silence --serve-forever --max-clients 32 --slots 8 --players 8 \
    --upnp --upnp-listen 127.0.0.1:0 --upnp-ssdp-port 0 --upnp-ssdp-group "127.0.0.1:$UPNP_NOTIFY" \
    --soloist-dir "$BIG/receivers" --soloist-receivers 16 \
    --allow-non-realtime "${LOCK[@]}" > "$BIG/server.log" 2>&1 &
BIG_PID=$!
for _ in $(seq 1 100); do
    if grep -q 'chorus-server: listening on=' "$BIG/server.log"; then
        break
    fi
    kill -0 "$BIG_PID" 2>/dev/null || break
    sleep 0.1
done
if ! grep -q 'chorus-server: listening on=' "$BIG/server.log" || ! kill -0 "$BIG_PID" 2>/dev/null; then
    echo "image test: FAIL: the largest house's server did not start (${LOCK[*]})"
    tail -n 20 "$BIG/server.log"
    exit 1
fi
fits_memlock "$BIG_PID" "the largest house's server"
if [ "${LOCK[0]}" != --no-lock-memory ]; then
    grep -q 'listening on=.* memory=locked ' "$BIG/server.log" ||
        { echo "image test: FAIL: the largest house's server did not lock its memory"; tail -n 20 "$BIG/server.log"; exit 1; }
    echo "image test: it serves with its memory locked: $(tr -s '[:blank:]' ' ' < "/proc/$BIG_PID/status" | grep '^VmLck')"
fi
kill "$BIG_PID" 2>/dev/null || true
wait "$BIG_PID" 2>/dev/null || true
BIG_PID=""

# The probe the owner runs in the deployed container: present, static, and it runs.
PROBE="$T/bundle/rootfs/usr/local/bin/chorus-wakeup-probe"
"$PROBE" --period-us 5000 --seconds 1 > "$T/probe.txt"
grep -q '^count  *200$' "$T/probe.txt"
echo "image test: chorus-wakeup-probe ran: $(grep '^lateness_us' "$T/probe.txt")"
echo "image test: PASS"
