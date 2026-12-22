# Changelog

What each release changes for whoever runs it. The newest version is the first heading below, and
every other place that states chorus's version is held to it. A release's pull request writes this
file from the fragments in [`changes/`](changes/README.md); no other one edits it. The files, the
image digests and the licences are on each
[GitHub release](https://github.com/NSchatz/chorus/releases).

Up to v0.2.0 every release is a development snapshot: when it was released, nothing in it had been
heard, flashed or deployed, and every hardware criterion in `docs/verification-record.md` was NOT
PASSED. The sections of v0.1.0 and v0.2.0 were written afterwards, from their release notes.

## v0.2.0 (2026-10-06)

### Features

- The Linux endpoint is a Debian package, for arm64 and amd64 with glibc 2.36 or later: `chorus-client`, its systemd unit, its configuration file, real-time limits and `chorus-verify-host`.
- A second image, `chorus-soloist`, holds one Spotify Soloist receiver: PipeWire, WirePlumber and `chorus-soloistd`. It holds no Spotify software; whoever runs it mounts their own binary and API key.
- Both images are on ghcr.io, as `chorus-server:0.2.0` and `chorus-soloist:0.2.0`. The published release notes say of the second that it is in no registry; they are wrong there.
- The server and the Linux endpoint link the Symphonia decoders and libopus; the release attaches the source of each MPL-2.0 crate.
- The ESP32-S3 endpoint image is built with ESP-IDF v6.1. Its release notes say it is not yet a working speaker.

## v0.1.0 (2026-09-30)

### Features

- The first release: the server as a static Linux binary (x86_64) and as an OCI image tarball, in no registry.
- The ESP32-S3 endpoint image, built with ESP-IDF v5.3.6, with its bootloader and partition table. It is not yet a working speaker: it has no I2S playout path.
