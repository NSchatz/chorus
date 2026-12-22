# Releases

A chorus release is a `v<x.y.z>` tag on a squash-merge commit of `main` plus a GitHub
release on NSchatz/chorus with its artifacts attached (K41). Versions are SemVer `0.x`
until the program's finale says otherwise. The same workflow pushes the images to ghcr.io,
`.github/workflows/release.yml` (below; CI publishing them was decided by the owner 2026-10-06).

## What a release carries

| Artifact | What it is | Built by |
|---|---|---|
| `chorus-server-v<ver>-x86_64-unknown-linux-musl` | the static server binary (C, for libopus, compiled by the pinned zig through `tools/zig-musl-cc.sh`) | `cargo build --release --locked --target x86_64-unknown-linux-musl`, as `tools/image.sh` runs it |
| `chorus-server-v<ver>-oci.tar` | the server as an OCI image layout tarball on a digest-pinned distroless base, tested unpacked (`--help`, `GET /api/state`, `chorusctl rooms list`) | `tools/image.sh` |
| `chorus-soloist-v<ver>-oci.tar` | one Spotify Soloist receiver as an OCI image layout tarball: PipeWire, WirePlumber and `chorus-soloistd` on a digest-pinned `debian:trixie-slim`, the Debian packages pinned by sha256; tested unpacked. **It holds no Soloist file** (`docs/soloist.md`) | `tools/soloist-image.sh` |
| `chorus-soloist-v<ver>-NOTICES.md` | that image's third-party notices: each Debian package, its version, and the Debian source package that is its source (the file the image carries at `/usr/share/doc/chorus/THIRD-PARTY-NOTICES.md`) | `tools/soloist-image.sh` |
| `chorus-soloist-v<ver>-debian-sources.tar` | the source of that image's Debian packages: each Debian source package's `.dsc` and every file it lists, flat, with a `SHA256SUMS` (below) | `tools/soloist-sources.sh` |
| `chorus-endpoint-esp32s3-v<ver>.bin` | the ESP32-S3 endpoint application image | `tools/firmware-image.sh` (ESP-IDF at the pin in `firmware/config/endpoint.conf`, then the eFuse and image guard) |
| `chorus-endpoint-esp32s3-v<ver>.tar.gz` | the bootloader, partition table, application and `flasher_args.json` (offsets and flash flags) | the same build |
| `chorus-endpoint-devkitc-s3-louderhat-wired-v<ver>.tar.gz` | the same endpoint for the first bench prototype's boards (`firmware/boards/devkitc-s3-louderhat-wired.conf`), with the `flash_args` esptool reads, so that the bench needs no ESP-IDF (`docs/first-sound.md`) | `tools/firmware-image.sh` with that profile |
| `chorus-endpoint_<ver>_arm64.deb`, `chorus-endpoint_<ver>_amd64.deb` | the Linux endpoint package: `chorus-client`, its systemd unit, `/etc/chorus/client.conf`, real-time limits and `chorus-verify-host`, for glibc 2.36 and later (goal 10; `docs/linux-endpoint.md`) | `tools/endpoint-package.sh` (cross-built rootless with zig and cargo-zigbuild; readelf, dpkg-deb and `systemd-analyze verify` checks) |
| `<crate>-<ver>.crate` | the source of each MPL-2.0 crate a shipped binary links (the twelve Symphonia crates in `chorus-server`, four of them also in `chorus-client`), checked against `Cargo.lock`'s checksum | `tools/release.sh` (below) |
| `SHA256SUMS` | sha256 of every artifact | `tools/release.sh` |

Later releases add more firmware targets as the program builds them.

`bash tools/release.sh --list` prints exactly these names for the workspace's version and
builds nothing; a release refuses to finish unless its directory holds exactly that list, and
`make soloist-lists` (a gate step) reads it and fails if any name is a Soloist file or the fake
Soloist (conventions rule 24).

## Cutting one

| Target | Does |
|---|---|
| `make release` | the next unfinished step; safe to run again at any point |
| `make release-status` | only reads: the newest version, each step done or missing; fails while a release is unfinished, naming the missing step |
| `make release-dry` | builds and checks every artifact into `dist/v<ver>/`, publishes nothing; what CI runs |
| `make release-verify VERSION=<x.y.z>` | only reads: checks a published release from outside (below) |

Each pull request that changes what a user gets brings a fragment ([`changes/README.md`](../changes/README.md)).
A release turns them into a version. `make release` (`tools/release-next.sh`) runs from a clean
checkout of a commit on `main`, and does one of these:

1. **Fragments wait and no release is under way:** it computes the version from their kinds,
   writes `CHANGELOG.md` and the version files (`Cargo.toml`, `Cargo.lock`,
   `firmware/src/session.c`) on the branch `release/v<ver>`, opens the release pull request and
   stops. The wording may be edited there. A fragment that reaches `main` while it is open would
   ship uncounted, so the pull request's check then fails: close it, delete its branch
   (`gh pr close <n> --delete-branch`) and run `make release` again, which counts it.
2. **The release pull request is merged:** it checks that the full gate is green on that pull
   request's commit on `main` ("Which run counts", below), pushes the annotated tag `v<ver>` on
   that commit (the one GitHub says it was
   merged at, the last of a rebase merge), wherever `main` is by then, and follows the workflow the tag starts to its end.
   Then it checks the release from outside. The full gate is not started for you: when it has not
   run on that commit, the step stops and prints the command.
3. **Nothing waits:** it checks the newest release from outside.

### When a version is stuck

The full gate is red on its commit; or its tagged build failed; or its commit cannot be tagged (it
still holds fragments, or the tag on origin is not the one `make release` would have made). Then
`make release` exits 1 with what failed, and does nothing else until one of these is done:

- **Try again.** Run the gate again on that commit, or the build's failed jobs
  (`gh run rerun <run id> --failed`), then `make release`. This does not help a commit that cannot
  be tagged.
- **Give the version up**, by asking for the next one by name: `make release VERSION=<next>`, with
  the version it prints, or 1.0.0. Nothing else gives a version up. It is refused when the version
  is published, when `release.yml` is still running on its tag, and when either cannot be read.

Giving v0.3.0 up opens the release pull request of v0.3.1 (or v0.4.0: the waiting fragments count
from the lost number, and a fix of `main` may be among them). `CHANGELOG.md` then has no section
for v0.3.0: the new one begins "v0.3.0 was never released; its changes are here." and holds both
versions' changes. The number is not used again; its tag, and an image already pushed, stay.

- **To undo it before the merge**, close that pull request with its branch
  (`gh pr close <n> --delete-branch`): `make release` goes on with v0.3.0.
- **After the merge it cannot be undone.** `tools/release-tag-check.sh` reads `main`'s
  `CHANGELOG.md` just before the images are pushed and again just before the release is published,
  so a run of v0.3.0 started again by hand publishes nothing.
- Were v0.3.0 published while the pull request was still open, `make release` refuses to go on with it, and says
  to close it. Were it merged all the same, v0.3.1 is not tagged: give it up too, and the next
  section says that v0.3.0 was released after all.

Do not revert a release's pull request: `CHANGELOG.md` only goes forward, and the check refuses it.

`tools/release-next.sh` exits 0 when done or when there is nothing to do, 1 when a step failed,
and 3 when it waits: for the pull request, the full gate or a run. `make` itself exits 2 for both
of the last two, after printing `Error 1` or `Error 3`; a script that needs to tell them apart
runs `bash tools/release-next.sh`.

The version: a `fix` raises z of x.y.z, a `feature` y, and a `major` x, or y while x is 0. 1.0.0
is the owner's choice, and only `make release VERSION=1.0.0` makes it.

### What the tag starts

CI builds and publishes (ADR 0235): `.github/workflows/release.yml` runs `make release-dry` on a
GitHub runner with the pinned toolchains, as `nightly.yml` provisions them, pushes the images and
creates the release. Nothing is built on a workstation or the agent host.

The tag starts `release.yml` and nothing else. Its jobs run in this order, each only when
every one before it succeeded:

| Job | Token | Does |
|---|---|---|
| `gate` | read-only | `tools/full-gate-green.sh` refuses unless the full gate is green on the tagged commit |
| `build` | read-only | `make release-dry VERSION=<ver>` on the tagged commit. `tools/release.sh` refuses by name on a dirty tree, a commit not on `origin/main`, a version that differs from `Cargo.toml`, no ESP-IDF environment named (`CHORUS_IDF_ENV` or `IDF_PATH`; the job sets the first), or an ESP-IDF that is not the pinned one, and holds `dist/v<ver>/` to `tools/release.sh --list`; the directory is the workflow artifact `chorus-v<ver>` |
| `images` | `packages: write` | `tools/push-images.sh` pushes the two image tarballs of that directory, the very ones the build tested, as `ghcr.io/nschatz/chorus-server:<ver>` and `ghcr.io/nschatz/chorus-soloist:<ver>` |
| `release` | `contents: write` | `tools/publish-release.sh` creates the GitHub release: `NOTES.md` and the pushed `image@digest` lines as the notes, every other file attached. It stays a draft until it holds exactly those files by sha256 |

Just before the images are pushed, and again just before the release is published,
`tools/release-tag-check.sh` reads the tag from origin and refuses if it no longer names the
built commit, or cannot be read. The two jobs that can write run no build script. The GitHub release comes last, so it exists
only when every step before it worked.

If a job failed, finish the same run with `gh run rerun <run id> --failed`; `make release` then follows it. That keeps the build's
files (30 days, as long as GitHub re-runs a run), and each job does only what is missing: an
image whose tag the registry has with the same digest is done, one it has with another digest
is refused and never replaced, a draft is completed, and a published release that already
holds these files is left alone. `gh workflow run release.yml --ref v<ver> -f dry-run=false`
runs the whole path for the tag again with a new build; if an image is public already and the
new build's digest differs, it refuses. When the tagged commit itself is wrong, fix forward on
`main` with a new version and tag.

A dry run of `main`'s tip in CI builds the release with `Cargo.toml`'s version and uploads
`dist/v<ver>/` as the workflow artifact `chorus-v<ver>`, publishing nothing:

```
gh workflow run release.yml --ref main -f dry-run=true
```

### Checking one from outside

`make release-verify VERSION=<x.y.z>` (`tools/release-verify.sh`) fetches what anyone would, and
builds nothing: the tag on origin is annotated and on the commit the notes name; the release is
published, and holds exactly the files `SHA256SUMS` names; each fetched file matches it; each
image in ghcr.io, asked for with no login, has the digest of its attached tarball and of the
notes; and the notes say how to go back. v0.1.0 and v0.2.0 were cut before the notes said all of
that: the check prints what theirs lack as a `note` and holds the rest. The notes of v0.2.0 also
say that its `chorus-soloist` image is in no registry. That is wrong: `ghcr.io/nschatz/chorus-soloist:0.2.0`
is there, with the digest of the attached tarball. The Debian sources attached
to v0.2.0 afterwards are held to the digest that decision 0241 records.

### Which run counts as the green full gate

A run of `nightly.yml`, scheduled or by hand, whose head commit is exactly the released commit.
The newest such run decides, by when it last started (a re-run counts as its new result), and it
must have succeeded, and so must each of its parts: a job `make gate-full: <part>`, with its
`make gate-full` step run, for every part `bash tools/gate.sh parts` names, and no other. Nothing
else counts:

- a run of `ci.yml` on a push to `main` is the changed-only gate;
- a pull request labelled `full-gate` runs the full gate on GitHub's test merge of the branch,
  which is not the commit the squash merge makes;
- a green run on an earlier or a later commit says nothing certain about this one;
- a `nightly.yml` run by hand with `soak_step` runs no gate, and is passed over once its soak passed or
  failed; a run cancelled or lost midway is not, and refuses like any run that is not green;
- a run from before the gate had parts (one job, `make gate-full (nightly)`) cannot show them and
  refuses. A tag on a commit that old is judged by that commit's own copy of the script.

`tools/full-gate-green.sh <sha>` answers it (`GH_REPO=NSchatz/chorus`, read-only, so it can be
asked before tagging), and refuses by name when there is no run, one is in progress, the newest
is red, or GitHub answers with an error. A dry run asks too, and only warns.

When `main` has moved on, the full gate runs on the release commit from a branch that names it,
which `make release` prints: `git push origin <sha>:refs/heads/gate/v<ver>`, then
`gh workflow run nightly.yml --ref gate/v<ver>`; delete the branch afterwards. If a tag was pushed
by hand and its commit has no green run, the release stops before it builds.

## Going back

Never delete, move or replace a tag, a release or an image, a bad one included: something may
already pin it. Going back is pinning the previous version, and the fix is a new version.

- **Server and receivers**: set the stack's `image:` to the previous release's `image@digest`.
  Releases after v0.2.0 list both in their notes; for v0.2.0,
  `crane digest ghcr.io/nschatz/<image>:<ver>` prints it.
- **The server's state**: copy the state file before an update. A server refuses to start on a
  state file with a section or field it does not know (`crates/control/src/persist.rs`), so an
  older one may need the copy taken before the update.
- **Linux endpoints**: install the previous release's `.deb`.
- **ESP32-S3 speakers**: install the previous release's image; no build has anti-rollback
  (`docs/firmware-updates.md`).

Each of these on a real host or speaker is the owner's action.

## Releases so far

[`CHANGELOG.md`](../CHANGELOG.md) lists them, newest first, and its first heading is chorus's
version (conventions rule 28). Each one's tag names its commit, and so do its notes.

## Source of MPL-licensed dependencies (P9)

MPL-2.0 requires that the source of the MPL-covered files be available to whoever
receives a binary that contains them. chorus's rule: every release whose binaries
contain an MPL-2.0 dependency (Symphonia, from goal 16, by its ADR) says in its notes,
per such crate, its name, version and the exact source location (the crate's
`https://crates.io/crates/<name>/<version>` download, whose checksum is in `Cargo.lock`),
and attaches the crate's source tarball as `<name>-<version>.crate` beside the binaries,
so the release is complete on its own. `tools/release.sh` counts the external crates in
`Cargo.lock` and says so in the notes. v0.1.0 carried no MPL source. From the first release
with the Linux endpoint packages (goal 10), `chorus-client` links Symphonia's FLAC crates
(ADR 0044), so `tools/release.sh` finds every MPL-2.0 crate in the shipped binaries with
`cargo tree`, copies each `.crate` from the local registry cache (or fetches it from
`https://static.crates.io/crates/<name>/<name>-<ver>.crate`), refuses unless its sha256 is
the checksum `Cargo.lock` pins, and lists each in the notes.

Since goal 16 the server links Symphonia too (MP3, FLAC, Vorbis, ALAC and WAV decoding;
`docs/decoders.md`, ADR 0122): twelve MPL-2.0 crates in all, which the same `cargo tree` query
finds, so the release attaches twelve `.crate` files. The image says where that source is
itself: `/usr/share/doc/chorus/THIRD-PARTY-NOTICES.md` names each crate and version with its
crates.io location, and `/usr/share/doc/chorus/libopus-COPYING` reproduces libopus's
BSD-3-Clause licence, which a binary distribution must carry; `make image` checks both.

The endpoint packages also say it on the device: `/usr/share/doc/chorus-endpoint/copyright`
lists every crate linked into the packaged binaries with its licence and reproduces the
libopus, MIT and Apache-2.0 texts.

## The Debian packages in the Soloist receiver image

The `chorus-soloist` image is chorus's own static `chorus-soloistd` beside unmodified Debian
binary packages (PipeWire, WirePlumber and what they depend on), some under the LGPL. chorus
links none of them. The image carries each package's Debian copyright file and a notices file
naming every package, its version and its Debian source package at the snapshot.debian.org
timestamp the binary came from; the release attaches that notices file as
`chorus-soloist-v<ver>-NOTICES.md`. The owner decided on 2026-10-07 that a release also attaches
the Debian source packages of every package in the image, verified against their `.dsc` files,
v0.2.0 included (`docs/decisions/0241-the-soloist-image-attaches-its-debian-sources.md`, which
supersedes ADR 0131 item 9's open point), so the LGPL and GPL source is offered from the same
place as the image.

So every release that carries the image attaches `chorus-soloist-v<ver>-debian-sources.tar`.
`deploy/soloist/debian-sources.pins` names, for each of the 47 source packages the binary pins
name, its `.dsc` at the same snapshot with the `.dsc`'s sha256 and size (`check-pins.sh` holds
the two files to the same set of source packages). `tools/soloist-sources.sh` (`make
soloist-sources`, release step 2c) fetches each `.dsc`, checks it, then fetches every file its
`Checksums-Sha256` field lists and checks each against it; a mismatch or a missing file fails
the release. It reads only that field: no source file is unpacked or opened (BRIEF.md 3.1). The
tar is uncompressed and flat, with a `SHA256SUMS` (154 source files, 47 of them `.dsc`, about 246 MB
at the `20260918T000000Z` pins, most of it gcc-14's and libmysofa's), and the same pins give
the same bytes. The
notices, in the image and as `chorus-soloist-v<ver>-NOTICES.md`, name this asset of the
release of the image's version as the source, and keep the snapshot.debian.org pointer; the
release notes say the same.

v0.2.0 was released before this step existed, so its tar was built and attached afterwards by
CI, not by a workstation or the agent host: its binary pins are identical to `main`'s, and
`release.yml`'s `sources-for` input, on `main`, checks that, builds the tar and attaches it to
the existing release (`gh release upload`, which refuses to replace an asset):

```
gh workflow run release.yml --ref main -f sources-for=v0.2.0 -f dry-run=false
```

The v0.2.0 image itself, and `ghcr.io/nschatz/chorus-soloist:0.2.0`, carry the notices of
before: the snapshot pointer only. Its source is the v0.2.0 release's
`chorus-soloist-v0.2.0-debian-sources.tar`.

## Pushing the images to a registry

CI pushes them (decided by the owner 2026-10-06, ADR 0222), with `tools/push-images.sh` in a job
that builds nothing. It unpacks each tarball `make image` and `make soloist-image` made to its OCI
layout and pushes it unchanged with `crane` (the tool
`tools/image.sh` pins, `aqua:google/go-containerregistry` 0.22.1), so the manifest digest the
build prints is the digest the registry serves ("If the PATH is a directory, it will be read as
an OCI image layout", crane push reference,
https://github.com/google/go-containerregistry/blob/main/cmd/crane/doc/crane_push.md, read
2026-09-30). It authenticates with the job's own `GITHUB_TOKEN` (`packages: write`); no personal
registry credential exists here and none is created (K4, K41).

Before pushing anything it asks the registry about both tags. A tag that is there with the same
digest is done, one with another digest refuses, and so does any answer other than a digest or
"no such manifest". A version is never pushed over.

- A release's images are pushed by `release.yml`, after the whole build (above).
- By hand, for a commit on `main` that has no release (a homelab pin such as `g17-a835a5f`),
  `publish-images.yml` builds and pushes both:

  ```
  gh workflow run publish-images.yml -f ref=<sha> -f tag=<tag> \
      -f server-digest=<pinned digest> -f soloist-digest=<pinned digest>
  ```

  A release's version (`x.y.z` or `vx.y.z`) is refused as `tag`: `release.yml` alone publishes
  one, after its gate. With the digests given, the run fails before pushing anything if a build differs from them.
  The job summary lists each pushed image as `<repo>:<tag>@<digest>`; a deployment pins
  `image:` to that digest.

The registry packages are the owner's: a package is private when first pushed, so the host
either logs in (`docker login ghcr.io` with a read-only packages token) or the owner makes the
package public once in its GitHub settings.
