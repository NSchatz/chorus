# A bare `make` prints this help and builds nothing: `make check` is the whole workspace's build and
# tests, which a development host does not run (CLAUDE.md; CI is the gate, ADR 0140).
.DEFAULT_GOAL := help

help:
	@echo 'chorus: CI is the gate (docs/decisions/0140-ci-is-the-gate.md). On a development host run'
	@echo 'one crate'"'"'s focused test or one conventions check:'
	@echo '  cargo test -p <crate> --test <name>     one test target of one crate'
	@echo '  bash tools/conventions/check-<rule>.sh  one conventions check (make gate-fast runs them all)'
	@echo 'What CI runs: make gate-quick (pull requests), make gate-full (nightly on main).'
	@echo 'Every target (most have a comment above them in the Makefile):'
	@sed -n 's/^\([a-z][a-z0-9-]*\):.*/\1/p' $(firstword $(MAKEFILE_LIST)) | sort -u | paste -sd' ' - | fold -s -w 98 | sed -e 's/ *$$//' -e 's/^/  /'

.PHONY: help

# The command heavy targets (the gate, its tiers, the images, the firmware build, the endpoint
# packages, the web build, the house simulation, check, build, test) run under, and the
# one a release runs under: empty, a plain run, unless a machine sets them (for example
# BUILD_RUNNER='slot run --class gate --'). CI leaves both empty.
BUILD_RUNNER ?=
RELEASE_RUNNER ?=

# The ESP-IDF environment `make gate` sources when IDF_PATH is unset: the
# rootless install this repository is built with (ESP-IDF v6.1 under /cache,
# see firmware/config/endpoint.conf). Point it elsewhere for another install.
CHORUS_IDF_ENV ?= /cache/esp/chorus-idf-v6.1-export.sh
export CHORUS_IDF_ENV

# The gate: every check a change passes before it merges, each step timed
# (tools/gate.sh says what it runs). CI is the gate (ADR 0140): a development host
# runs one crate's focused test or one conventions check, not this. gate-fast is the
# conventions checks alone (tools/conventions/), for docs-only changes.
gate: tools-executable
	$(BUILD_RUNNER) bash tools/gate.sh full

gate-fast: tools-executable
	$(BUILD_RUNNER) bash tools/gate.sh fast

# The pull request's gate (.github/workflows/ci.yml): the conventions checks, then only what the
# change touches since CHORUS_GATE_BASE (default: its merge base with origin/main), as
# tools/changed.sh maps it. Two minutes is the target; over it, a warning.
gate-changed: tools-executable
	$(BUILD_RUNNER) bash tools/gate.sh changed

# The standard target names the workflows call (ci.yml, nightly.yml). chorus has no host gate
# (CI is the gate), so these are aliases: gate-quick is gate-changed against the merge base with
# origin/main, unless CHORUS_GATE_BASE is already set, as ci.yml sets it; gate-full is gate, all of
# it in one run, or the one part CHORUS_GATE_PART names, as the workflows run it.
# tools/gate-targets-test.sh holds both.
gate-quick: tools-executable
	CHORUS_GATE_BASE="$${CHORUS_GATE_BASE:-$$(git merge-base origin/main HEAD)}" $(BUILD_RUNNER) bash tools/gate.sh changed

gate-full: tools-executable
	$(BUILD_RUNNER) bash tools/gate.sh full

# The gate tiers: tier-fast is the conventions checks, fmt, clippy and the test runs, without the
# separate build, firmware, verify and image steps (tools/gate.sh says which); tier-full is the
# gate itself. gate and gate-fast keep their meaning.
tier-fast: tools-executable
	$(BUILD_RUNNER) bash tools/gate.sh tier-fast

tier-full: gate

.PHONY: tier-fast tier-full

# The chorus-server OCI image as a tarball, built with no container daemon, and
# its test: unpacked, `--help` run, the control plane read back (tools/image.sh).
image: tools-executable
	$(BUILD_RUNNER) bash tools/image.sh

# The chorus-soloist OCI image (one Spotify Soloist receiver: PipeWire, WirePlumber and
# chorus-soloistd on a digest-pinned Debian base, the packages pinned by sha256 in
# deploy/soloist/debian-packages.pins), built with no container daemon, and its test: unpacked,
# the image's own PipeWire supervised and played through (tools/soloist-image.sh). It holds no
# Soloist file. Needs no network once its cache (/cache/chorus-soloist-image) is warm.
soloist-image: tools-executable
	$(BUILD_RUNNER) bash tools/soloist-image.sh

# The Debian source packages of the chorus-soloist image (ADR 0241): every .dsc of
# deploy/soloist/debian-sources.pins and every file it lists, fetched from snapshot.debian.org,
# held to their sha256 and put in one tar the release attaches (tools/soloist-sources.sh). Fetch
# and hash only; no source file is opened. Needs no network once its cache is warm.
soloist-sources: tools-executable
	bash tools/soloist-sources.sh

# What chorus ships, listed, and held to "no Soloist file and no fake Soloist in an image or a
# release" (docs/conventions.md rule 24). Reads the trees `make image` and `make soloist-image`
# left; builds nothing and refuses by name without them. LISTS_ARGS=--full prints every Debian
# package with its sha256.
soloist-lists: tools-executable
	python3 tools/soloist-lists.py $(LISTS_ARGS)

.PHONY: soloist-image soloist-lists soloist-sources

# The Home Assistant integration (goal 18; integrations/homeassistant, docs/home-assistant.md).
# ha-test: the pinned Python and the hash-locked harness synced into a virtual environment
# outside the repository, then ruff, mypy --strict and pytest under the pinned Home Assistant
# test harness with coverage held above 95 % (the config flow at 100 %); it prints its
# wall-clock. HA_TEST_ARGS narrows the run (`make ha-test HA_TEST_ARGS="-k announce"`): pytest
# alone with those arguments, no ruff, no mypy and no coverage threshold, ending with
# `ha-test: NARROWED PASS`; only the whole run prints `ha-test: PASS` and is gate evidence.
# A missing uv fails both targets, under CI too: no step here ends in a green SKIPPED.
# CHORUS_SERVER_BIN=<a built chorus-server> also runs tests/test_live_server.py against the
# real server; without it that file is skipped by name. Gate step `ha-test`.
# ha-hassfest: Home Assistant's own hassfest over the integration, as a core integration in a
# throwaway worktree of the pinned core checkout (so quality_scale.yaml is graded), a proof
# that it was graded, and as a custom integration. Gate step `ha-hassfest` (full tier).
ha-test: tools-executable
	bash tools/ha-test.sh $(HA_TEST_ARGS)

ha-hassfest: tools-executable
	bash tools/ha-hassfest.sh

# The integration against the real chorus-server on loopback, alone:
# `CHORUS_SERVER_BIN=<a built chorus-server> make ha-live`, ending with `ha-live: PASS`.
# Without the variable the test is skipped by name, visibly (pytest prints the reason and the
# run ends with `ha-live: SKIPPED`); under CI (CI=true) and in the gate that is a failure.
ha-live: tools-executable
	bash tools/ha-test.sh --live

.PHONY: ha-test ha-hassfest ha-live

# The app under web/ (Lit 3 elements bundled by esbuild; the ADR of the web app stack), with the
# pinned node and pnpm of mise.toml. Both targets first install the locked packages with
# install scripts off (tools/web.sh).
# web-test: the unit tests under `node --test` with happy-dom as the DOM: no browser. Gate step
# `web-test`.
# web-build: web/src into web/dist, the committed output chorus-server embeds. Deterministic:
# run it after changing web/src and commit web/dist with the change. Gate step `web-build`
# rebuilds and fails when web/dist differs from what is committed.
# web-smoke: the one browser test (web/smoke/app.spec.js): Playwright's headless Chromium loads
# the app from a real chorus-server through a fake login and asserts rendered text and no
# Content-Security-Policy violation; its other tests are the phone layout, the desktop layout,
# the breakpoint between them and kiosk mode. Run as
# `CHORUS_SERVER_BIN=<a built chorus-server> make web-smoke`, ending with `web-smoke: PASS`.
# Without CHORUS_SERVER_BIN it is skipped by name (the run ends with `web-smoke: SKIPPED`);
# under CI (CI=true) and in the gate that is a failure. Gate step `web-smoke`, after the build.
# web-live: the live test (web/live/rooms.live.js): the app's elements and state layer, in node
# under happy-dom with no browser, against a real chorus-server with two rooms, one of them with
# a bonded set: they render both rooms and the bond, a volume change and a mute made through
# them appear in the server's /api/state, and another client's change appears in them.
# `CHORUS_SERVER_BIN=<a built chorus-server> make web-live`, ending with `web-live: PASS`.
# Without CHORUS_SERVER_BIN it is skipped by name (the run ends with `web-live: SKIPPED`);
# under CI (CI=true) and in the gate that is a failure. Gate step `web-live`, after the build.
# web-smoke-install: download the Chromium build the pinned @playwright/test names, once
# (`bash tools/web.sh smoke-install --with-deps` adds its system libraries where there is root).
web-test: tools-executable
	bash tools/web.sh test

web-build: tools-executable
	$(BUILD_RUNNER) bash tools/web.sh build

web-live: tools-executable
	bash tools/web.sh live

web-smoke: tools-executable
	bash tools/web.sh smoke

web-smoke-install: tools-executable
	bash tools/web.sh smoke-install

.PHONY: web-test web-build web-live web-smoke web-smoke-install

# Regenerate fixtures/decode (goal 16): one short file per settled input format with what a
# reference decoder made of it. Never run by the gate. REFDEC is a conda-forge prefix holding
# the pinned reference programs (ffmpeg, lame, mpg123, flac, opusdec, sndfile-convert);
# fixtures/README.md has the install command and the pins, and the script refuses a prefix
# that does not match them.
REFDEC ?= /cache/opt/chorus-refdec
decode-fixtures:
	python3 tools/decode-fixtures/generate.py --prefix "$(REFDEC)"

.PHONY: decode-fixtures

# The Linux endpoint package: one .deb per architecture (arm64, amd64), cross-built
# rootless with zig and cargo-zigbuild at the glibc floor, and checked (readelf,
# dpkg-deb, systemd-analyze verify of the unit). ARCHES="amd64" builds one
# (tools/endpoint-package.sh; docs/linux-endpoint.md installs it).
endpoint-packages: tools-executable
	$(BUILD_RUNNER) bash tools/endpoint-package.sh $(ARCHES)

# The next unfinished step of a release (tools/release-next.sh; docs/release.md says how one is
# cut): the release pull request, or the tag and the workflow it starts. Safe to run again. The
# script exits 0 done, 1 failed, 3 waiting; make says "Error 3" and exits 2 itself. VERSION is
# only for 1.0.0. release-status only reads, and fails while a release is unfinished.
release: tools-executable
	@bash tools/release-next.sh $(VERSION)

release-status: tools-executable
	@bash tools/release-next.sh --status

# A published release, checked from outside: make release-verify VERSION=x.y.z
# (tools/release-verify.sh). Only reads.
release-verify: tools-executable
	@bash tools/release-verify.sh $(VERSION)

# The artifacts of one release into dist/v<x.y.z>/, built and checked (tools/release.sh), of
# Cargo.toml's version. Publishes nothing. release.yml runs it, and so does a dry run.
# It takes no ESP-IDF path from this file: CHORUS_IDF_ENV's default above is one
# machine's, so it is dropped here and tools/release.sh refuses by name when nobody set it.
release-dry: CHORUS_IDF_ENV := $(if $(filter file,$(origin CHORUS_IDF_ENV)),,$(CHORUS_IDF_ENV))
release-dry: tools-executable
	$(RELEASE_RUNNER) bash tools/release.sh $(VERSION)

.PHONY: release-dry release-status release-verify

# check, build and test: the whole workspace's build and tests, which CI runs and a development
# host does not (CLAUDE.md); the host's loop is `make one ARGS='-p <crate> --test <name>'`.
check:
	$(BUILD_RUNNER) cargo build --workspace --all-targets
	$(BUILD_RUNNER) cargo test --workspace

build:
	$(BUILD_RUNNER) cargo build --workspace --all-targets

test:
	$(BUILD_RUNNER) cargo test --workspace

probe:
	cargo run --quiet --release --example probe -p chorus-alsa -- null

# make one ARGS="..." runs a single test target, for a tighter loop.
one:
	cargo test $(ARGS)

# Every verification that needs no device and no privilege and answers in
# seconds. This is what CI runs beside the suite. The one no-device verification
# that is NOT here is verify-control-determinism, which is minutes of repeated
# runs by design; it has its own target and its own CI step so that a red build
# says the determinism claim broke rather than "the verifications".
verify: tools-executable
	bash tools/refusals.sh
	bash tools/unrun-checks-are-visibly-unrun.sh
	bash tools/measure/capture-refusals.sh
	bash tools/wireless-expectations-check.sh
	bash tools/bench/e2e-test.sh
	bash tools/gate-targets-test.sh
	bash tools/changes-test.sh
	bash tools/open-pr-test.sh
	bash tools/release-path-test.sh
	bash tools/release-next-test.sh
	bash tools/full-gate-green-test.sh
	bash tools/nextest-timeout-test.sh
	bash tools/test-goals-retired.sh

# The control-plane thread-population checks, run over and over on one build,
# plus two starved runs that must go red naming the busy-worker refusal. Those
# checks take workers from a fixed pool to grade AC-12, so one green run of them
# is one scheduling and not a determinism claim; the repetition count is
# committed in config/verification.conf. Needs no device, no privilege and no
# network. It is MINUTES rather than seconds, which is why it is its own target
# and its own CI step rather than part of `make verify`.
verify-control-determinism: tools-executable
	bash tools/control-determinism.sh

tools-executable:
	chmod +x tools/*.sh tools/measure/*.sh tools/bench/*.sh

# The verifications that need an environment. Each one exits non-zero naming
# its missing prerequisite rather than reporting green. All four run even when
# one fails, because on a real device each writes its own bench report (and with
# CHORUS_BENCH_PR=1 opens its own PR, a FAIL included); the target still exits
# non-zero if any did.
verify-device: tools-executable
	@rc=0; for s in stream-end-and-loss start-fill-and-log-shape delay-log-shape overflow-run; do \
		echo "bash tools/$$s.sh"; bash tools/$$s.sh || rc=1; \
	done; exit $$rc

verify-host: tools-executable
	bash tools/host-contract.sh
	bash tools/spin-test.sh

# PRODUCT-6's control plane, end to end: a real server, real endpoints and real
# control subscribers on real sockets. Needs a playback device that OPENS; the
# ALSA `null` device is enough, because what is graded is which stream an
# endpoint is on and what every subscriber was told, not the value of any
# reported delay.
verify-control: tools-executable
	bash tools/control-plane-run.sh

# AC-3: four endpoints attached and playing, the server SIGKILLed and replaced,
# every one back to advancing its played-frame counter with no operator action.
verify-restart-storm: tools-executable
	bash tools/restart-storm-run.sh

# AC-4: three days of wall clock and the RIG-3 capture rig. NOT PASSED in this
# repository; this target exits non-zero naming both. What stands beside it is
# the MODELLED 72 hours in `cargo test -p chorus-client-linux --test soak_72h`,
# which docs/verification-record.md labels a modelled result and not a
# measurement.
verify-soak: tools-executable
	bash tools/soak-run.sh

# Goal 11's house soak: one --slots 8 server, eight rooms, ten endpoints on ALSA
# `null`, a seeded command load for CHORUS_HOUSE_SOAK_SECONDS (default 3600), graded
# and written to docs/measurements/house-soak-8-rooms.md. A host software soak, not a
# hardware measurement and not timing evidence; not in `make gate` (an hour). Callers
# run it with nothing else heavy beside it. See docs/house-soak.md and tools/house-soak-run.sh.
verify-house-soak: tools-executable
	bash tools/house-soak-run.sh

# What K concurrent independent streams cost chorus-server in CPU and memory on this host
# (P11, K76): the release server with 16 rooms, 16 players and its UPnP renderers, a
# scripted control point playing each settled format on K of them, and a /proc sampler.
# A host measurement that prints its report's inputs
# (docs/measurements/concurrent-streams-host.md), not a check and not in `make gate`;
# nothing else heavy runs beside it. CHORUS_STREAMS_MODE picks formats, idle or decoders.
concurrent-streams: tools-executable
	bash tools/concurrent-streams-run.sh

.PHONY: concurrent-streams

# The live multicast half of AC-2. Whether multicast reaches a container and
# crosses this network's VLANs is an open question, which is why the endpoint
# has a static fallback; this runs the live exchange where it can and refuses
# by name where it cannot. The packet-graded half needs none of it and is in
# `make check`.
verify-mdns: tools-executable
	bash tools/mdns-live-run.sh

# The same live exchange for the C endpoint (goal 14): the firmware's own
# DNS-SD browse (firmware/src/discovery.c), in the host session binary over a
# POSIX socket, against a real `chorus-server --advertise`; then its fallbacks
# in order, and finding a server that appeared after it started. Refuses by
# name where the link carries no multicast. The packet-graded half is in
# `make firmware-check` (the gate), which needs no network.
verify-endpoint-mdns: tools-executable
	bash tools/endpoint-mdns-live-run.sh

# Goal 15, line A's lint: a real scrape of chorus-server's /metrics (taken by
# the line-A test, crates/server/tests/metrics_scrape.rs) is clean under
# `promtool check metrics`. promtool is pinned in mise.toml; where it is absent
# or another version the target refuses by name, never passes. Not in the gate:
# the gate holds the format in the server's own tests.
verify-metrics: tools-executable
	bash tools/verify-metrics.sh

# The other half of AC-2's fallback sentence: "connects to the configured static
# address AND PLAYS". Needs a playback device that opens and no multicast at
# all; the browse returning nothing is the antecedent, and a browse that cannot
# run at all makes this refuse by name rather than pass on an easier case.
verify-discovery-fallback: tools-executable
	bash tools/discovery-fallback-run.sh

# The measurement run that needs two endpoints, an audio interface and real
# loudspeakers. Beside verify-device because it follows the same rule: it exits
# non-zero naming its missing prerequisite rather than reporting green.
verify-measure-device: tools-executable
	bash tools/measure/capture-run.sh

# SYNC-4's AC-1: an hour of two wired endpoints playing one grouped stream,
# measured by the rig. Needs a second endpoint on top of everything
# verify-measure-device needs, and refuses by name without one. AC-1 is NOT
# passed in this repository and docs/verification-record.md says so.
verify-sync-hour: tools-executable
	bash tools/sync-hour-run.sh

# Regenerate the committed measurement fixtures from their committed
# parameters. `cargo test -p chorus-measure --test report_shape` asserts the
# result is byte-identical to what is committed, so this target is for changing
# a fixture's parameters and never for making a red assertion green.
measure-fixtures:
	cargo run --quiet -p chorus-measure --bin chorus-measure -- fixtures

# Regenerate the committed sync cross-check vectors from the committed
# scenarios. Same rule as measure-fixtures, and for the same reason:
# `cargo test -p chorus-sync --test crosscheck_vectors` asserts the result is
# byte-identical to what is committed, and firmware/tests/test_sync.c holds the
# C endpoint to the same files. This target is for changing a scenario and
# never for making a red assertion green.
sync-vectors:
	cargo run --quiet -p chorus-sync --bin chorus-sync-vectors

# The house-scale simulation report (docs/decisions/0048-the-house-scale-simulation.md). A simulation,
# never timing evidence; it names the commit it was built from, which has to be
# on main for docs/measurements/ to accept it.
sim-house:
	$(BUILD_RUNNER) cargo run --release --quiet -p chorus-sync --bin chorus-sim-house -- \
		--build "$$(git rev-parse HEAD)" --out docs/measurements/sim-house-8-rooms.md

# Regenerate the committed DNS-SD packet vectors from their committed
# parameters. Same rule again: `cargo test -p chorus-discovery --test
# dnssd_vectors` asserts the result is byte-identical to what is committed, so
# this target is for changing a fixture's parameters and never for making a red
# assertion green.
discovery-vectors:
	cargo run --quiet -p chorus-discovery --bin chorus-discovery-vectors

# Regenerate the generated UPnP golden vectors (fixtures/README.md, upnp/): the
# device description and the three service descriptions, written from the
# tables in crates/upnp/src/description.rs. `cargo test -p chorus-upnp` asserts
# the result is byte-identical to what is committed; the hand-written vectors
# beside them are not touched.
upnp-vectors:
	cargo run --quiet --locked -p chorus-upnp --bin chorus-upnp-vectors -- fixtures/upnp

.PHONY: upnp-vectors

# Regenerate the committed time zone fixtures from the host's tz database
# (fixtures/README.md, schedule/). A different tzdata is a reviewed diff:
# `cargo test -p chorus-schedule` must still agree with the zdump listing the
# same run writes, and a changed expectation is a changed rule, never drift.
schedule-fixtures: tools-executable
	bash tools/schedule-fixtures.sh

.PHONY: schedule-fixtures

# Regenerate the room-correction fixture recordings from their parameters
# (fixtures/README.md, roomfit/). `cargo test -p chorus-dsp --test roomfit`
# asserts the result is byte-identical to what is committed, so this target is
# for changing a fixture's parameters and never for making a red assertion green.
roomfit-fixtures:
	cargo run --quiet -p chorus-dsp --example roomfit_fixtures -- fixtures/roomfit

.PHONY: roomfit-fixtures

# Regenerate the room_volume sequence the real server sends over every volume
# path (fixtures/README.md, volume/), from a run of the test that captures it.
# The same test, run without this, asserts the run reproduces the committed
# file byte for byte, and firmware/tests/test_volume.c holds the C endpoint to
# it. For changing a step of that test, never for making a red assertion green.
volume-sequence:
	CHORUS_WRITE_FIXTURES=1 cargo test --quiet -p chorus-server --test limits_hold_for_every_volume_path

.PHONY: volume-sequence

# --- the ESP32-S3 endpoint ---------------------------------------------------
#
# The endpoint's host build and every verification of it that needs no device.
# Needs a C compiler and this workspace's own cargo; no ESP-IDF, no ESP32-S3,
# no amplifier, no privilege. What genuinely needs hardware lives behind
# tools/endpoint-rig-run.sh and refuses by name.
#
# Every binary is built first, CHORUS_FIRMWARE_JOBS compiles at a time (each
# unit is its own object, so they do not depend on one another); the checks then
# run one after another, exactly as before, against binaries that are current.
CHORUS_FIRMWARE_JOBS ?= 8
firmware-check: tools-executable
	$(BUILD_RUNNER) $(MAKE) -j$(CHORUS_FIRMWARE_JOBS) -f firmware/Makefile all
	$(BUILD_RUNNER) $(MAKE) -f firmware/Makefile check

# The same host suites a second time, built with AddressSanitizer and
# UndefinedBehaviorSanitizer in firmware/build/sanitize, and one session against a real
# chorus-server (firmware/tests/sanitized.sh; gate step firmware-sanitize).
firmware-sanitize: tools-executable
	$(BUILD_RUNNER) $(MAKE) -j$(CHORUS_FIRMWARE_JOBS) -f firmware/Makefile sanitize

# The image build. Refuses by name without the ESP-IDF toolchain and the
# version firmware/config/endpoint.conf declares, and emits no partial image.
firmware-image: tools-executable
	$(BUILD_RUNNER) bash tools/firmware-image.sh

# Guardrail 2 over a BUILT image: the configuration the build generated and
# what the app and the bootloader actually link (audit A-15, A-16). Needs the
# exported ESP-IDF environment and a build directory:
#   make firmware-image-guard FIRMWARE_BUILD_DIR=<the idf.py -B directory>
# Its self-test, which needs neither, runs in firmware-safety-scans.
FIRMWARE_BUILD_DIR ?= firmware/build/image
firmware-image-guard: tools-executable
	bash tools/firmware-image-guard.sh $(FIRMWARE_BUILD_DIR)

# The endpoint image booted in the pinned emulator against a real server (goal
# 14, docs/decisions/0109-*): adopted under its stored identity, and the same
# speaker after a reboot. Source: simulation, never timing evidence. Refuses by
# name without the pinned emulator (make qemu-env installs it, rootless) and
# without ESP-IDF. The full gate runs it in CI.
qemu-env: tools-executable
	bash tools/qemu-env.sh install

qemu-boot: tools-executable
	bash tools/qemu-boot-run.sh

# A firmware update under the emulator (goal 14, line B, docs/decisions/0111-*):
# the server's explicit install of a good image (confirmed) and of a bad one
# (rolled back by the bootloader). Source: simulation. Same prerequisites and
# lock as qemu-boot.
ota-qemu: tools-executable
	bash tools/ota-qemu-run.sh

# Flash the built image: the owner's act at the bench. tools/firmware-flash.sh
# refuses unless the owner set the owner-at-bench variable on their own command
# line (docs/bench-packet.md); this target never sets it. PORT names the board.
firmware-flash: tools-executable
	bash tools/firmware-flash.sh $(if $(PORT),--port $(PORT))

# Parts of `make firmware-check`, each on its own.
firmware-golden-vectors:
	$(MAKE) -f firmware/Makefile golden-vectors

firmware-sync-scenarios:
	$(MAKE) -f firmware/Makefile sync-scenarios

firmware-safety-scans:
	$(MAKE) -f firmware/Makefile safety-scans

# chorus#WIFI-7's host-gradable half: the power save mode the endpoint SETS
# rather than inherits, the readback, the two ways that mode can fail to be in
# effect, and the refusal to join on a credential this repository does not have.
# Named separately so a red CI build says the wireless bring-up broke rather
# than "the endpoint". Also run by `make firmware-check`.
firmware-wireless:
	$(MAKE) -f firmware/Makefile wireless

# AC-1 and AC-3: an ESP32-S3 endpoint playing a grouped stream beside a Linux
# endpoint, measured by the RIG-3 rig, and the produced sample rate measured
# rather than read back from the configuration. NEITHER IS PASSED HERE. This
# target exits non-zero naming its missing prerequisite; see
# docs/verification-record.md, which quotes the refusal.
verify-endpoint-rig: tools-executable
	bash tools/endpoint-rig-run.sh

# chorus#WIFI-7's AC-2 and AC-3: a Wi-Fi endpoint measured with modem sleep
# disabled and again with the platform default left in place, beside a second
# endpoint in another room, captured by the RIG-3 rig. NEITHER IS PASSED HERE.
# This target exits non-zero naming its missing prerequisite; see
# docs/verification-record.md, which quotes the refusal. What stands beside it
# with no radio present is the report shape and the arithmetic, graded against
# committed MODELLED series by `cargo test -p chorus-measure --test
# report_shape`, which those series and every report written from them label as
# modelled and not as a measurement.
verify-wireless: tools-executable
	bash tools/wireless-characterization-run.sh

# The saved reports over the committed fixtures, which is what puts a file in
# docs/measurements/. Needs no device and no privilege.
measure-fixture-reports: tools-executable
	bash tools/measure/fixture-reports.sh

ten-minute-run: tools-executable
	bash tools/ten-minute-run.sh

# The same ten minutes on the ALSA `null` device, labelled host / ALSA null: the
# continuity half (zero underruns, no rate change, the buffer under its
# ceiling). The delay bounds are NOT GRADED and the ten-minute criterion is not
# passed by it; see tools/ten-minute-run.sh.
ten-minute-run-null: tools-executable
	CHORUS_CLIENT_DEVICE=null CHORUS_TEN_MINUTE_NULL=1 bash tools/ten-minute-run.sh

# `make gate`'s ALSA `null` step: stream-end-and-loss, the restart storm and the line-in probe on
# `null`, finding a rootless libasound when the system has none
# (CHORUS_ALSA_PREFIX, default /cache/opt/chorus-alsa). See tools/alsa-null-run.sh.
verify-alsa-null: tools-executable
	bash tools/alsa-null-run.sh

# The device-class checks that do not depend on the delay a device reports, run
# against the ALSA `null` device. See docs/sound-2.md for what `null` can and
# cannot stand in for.
verify-null-device: tools-executable
	CHORUS_CLIENT_DEVICE=null bash tools/stream-end-and-loss.sh
	CHORUS_CLIENT_DEVICE=null bash tools/start-fill-and-log-shape.sh
 \
	.PHONY: release image endpoint-packages build check discovery-vectors firmware-check firmware-golden-vectors  \
	firmware-flash firmware-image firmware-image-guard firmware-safety-scans firmware-sanitize firmware-sync-scenarios  \
	firmware-wireless gate gate-fast gate-full gate-quick measure-fixture-reports measure-fixtures one  \
	ota-qemu probe qemu-boot qemu-env sim-house sync-vectors ten-minute-run ten-minute-run-null test tools-executable verify verify-alsa-null verify-control  \
	verify-control-determinism verify-device verify-discovery-fallback  \
	verify-endpoint-mdns verify-endpoint-rig verify-host verify-mdns verify-measure-device verify-metrics  \
	verify-house-soak verify-null-device verify-restart-storm verify-soak verify-sync-hour  \
	verify-wireless 
