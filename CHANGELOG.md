# Changelog

What each release changes for whoever runs it. The newest version is the first heading below, and
every other place that states chorus's version is held to it. A release's pull request writes this
file from the fragments in [`changes/`](changes/README.md); no other one edits it. The files, the
image digests and the licences are on each
[GitHub release](https://github.com/NSchatz/chorus/releases).

Up to v0.2.0 every release is a development snapshot: when it was released, nothing in it had been
heard, flashed or deployed, and every hardware criterion in `docs/verification-record.md` was NOT
PASSED. The sections of v0.1.0 and v0.2.0 were written afterwards, from their release notes.

## v0.3.0 (2026-12-22)

### Features

- A ringing alarm can be snoozed, for 9 minutes by default: `alarm_snooze` on the control plane, and a Snooze button in the app.
- `chorusctl` has an `alarms` noun that lists, sets, stops, snoozes and deletes alarms.
- The server images carry `chorusctl`, pointed at their own control port.
- An OpenHome source shows the label given to its input.
- New ESP32-S3 board profiles for the two-way speaker and for the subwoofer on a PCM5102A line DAC; neither has run on a board.
- A release attaches the source of every Debian package in the `chorus-soloist` image.
- The app can rename a room from its card.
- The app can save a playing group under a name, and delete a saved one after asking; a group that an alarm or an autoplay rule uses is not offered for deletion, and the app says which uses it.
- The app has an Inputs page, where an input is named and marked as a line-in or a network streamer.
- `chorusctl sound` shows and sets a room's bass, treble, loudness, night mode, speech enhancement, TV upmix, sub and A/V trim.
- `chorusctl bonds` lists, sets and clears a room's bonded set.
- `chorusctl sleep` lists, sets and cancels sleep timers.
- `chorusctl quiet` lists, sets and clears a room's quiet hours, and switches them off and on.
- `chorusctl announcements` plays a clip in a room or a group and lists how the last ones ended.
- The release carries firmware for the first prototype speaker (an ESP32-S3-DevKitC-1, a Louder Raspberry Hat Plus and a W5500 module), and a guide from the parts to the first sound.

### Fixes

- An alarm whose line-in refuses or does not answer its start rings the fallback chime instead of staying silent.
- A late echo of the alarm's own volume ramp from a Soloist receiver no longer ends the alarm as if a person had changed the volume.
- Malformed HTTP responses, HLS playlists and discovery messages that could crash the reader or hold it up are refused.
- The Home Assistant integration is tested against Home Assistant 2026.10.2, and its config flow uses that version's validation library.
- A `--rate`, `--channels`, `--rt-priority`, `--rate-skew-ppm` or `--chunk-us` too large for the server is refused by name at start. Before, `--rate 4295015296` was cut to 48000 without a word, and others could overflow later.
- A very long `--soloist-grace` no longer stops the Soloist receivers when a group is dissolved.
- A web stream or file whose server sends the end of its response a byte at a time ends on time. Before, the player could be held there for hours.
- Stopping or skipping a web stream takes effect promptly even when its server keeps sending data very slowly.
- Deleting a saved group that an alarm or an autoplay rule still uses is refused, and the answer names what uses it. Before, the server stopped saving its settings to disk.
- A speaker that connects just as a stream ends plays the next one. Before, it could stay connected and silent until another speaker joined.
- A speaker that connects in the last instant of a stream, too late to hear any of it, plays the next one. Before, it could stay connected and silent until another speaker joined.
- A page or app that connects just as something changes no longer shows an older state for a moment after the current one.
- Muting a saved group from a UPnP or OpenHome app mutes the rooms that are playing in it now. Before, it muted a room that had left the group and missed one that had joined.
- `--rttime-us 18446744073709551615` is refused at start, by the server and by a Linux speaker that asks for real-time priority. The kernel reads that number as "no limit", so it removed the guard that stops a runaway real-time thread.
- When two things change at the same moment, every app and page ends up showing the house as it is. Before, one could keep showing the older state until the next change.
- The volume limit an OpenHome app is given for a saved group follows the rooms that are playing in it now, also after a room has left or joined. Before, the app could be refused a volume that was allowed.
- An alarm or announcement that is dismissed just as its sound ends no longer stops what someone casts to a room right after it.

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
