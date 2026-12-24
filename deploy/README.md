# deploy

The container the chorus server runs in, and the contract the host grants it.

## The files, and why the image is not useful alone

`Dockerfile` builds the server. `run-server.sh` and `compose.yaml` grant it a
real-time priority ceiling and a locked-memory allowance. A Dockerfile cannot
grant either: they arrive per container, on the run command or in the compose
service, which is why the scheduling contract lives beside the image rather
than inside it.

Both run the deployable shape (R14, decided 2026-09-29 by the owner, K24, K34):
host networking, so multicast DNS can work at all and endpoints reach the audio
port with no NAT hop; the control plane on port 4020; the zone state persisted
at `/var/lib/chorus`; `rtprio` 20, `memlock` 384 MiB and one CPU.

- `run-server.sh` passes `--advertise`, which `CHORUS_ADVERTISE=0` turns off on
  a host where another responder holds UDP 5353 (audit L-3).
- `compose.yaml` leaves `--advertise` off, because it was written for a host
  whose mDNS reflector holds UDP 5353, where the server would refuse by name
  (exit 9); endpoints use their static fallback address.

No production host runs chorus today: the owner's homelab repo carried a copy of
`compose.yaml` and removed it on 2026-11-18. A deploy there is again a PR to that
repo, in its own conventions (a bind mount instead of the named volume, the
control plane bound to the proxy bridge only, a healthcheck, the image pinned by
digest), which the owner merges and applies (K28). Nothing here deploys anything.

## Identity and adoption (protocol v2)

Every audio connection is an encrypted protocol v2 session. The server keeps its
long-term key and the endpoints it has adopted beside the zone state:
`/var/lib/chorus/server.key` (created on first start, mode 0600, never logged)
and `/var/lib/chorus/adopted-endpoints`. Both deployments pass `--state-file`,
whose directory is the identity directory unless `--identity-dir <dir>` says
otherwise, so the named volume (or a bind mount in its place) keeps the server's
key and every pin across restarts and image upgrades. `--server-id <id>` (default
`chorus-server`) is the id endpoints pin that key to. A server with no
`--identity-dir` and no `--state-file` refuses to start (exit 2) unless it is
given `--ephemeral-identity`, which is for tests and throwaway runs only.

An endpoint presenting a different key under an id already adopted is refused
and logged as `endpoint key changed id=<id> pinned=<fp> offered=<fp>; refused`;
a protocol v1 endpoint is refused as `client refused ... reason=protocol-v1`.

`adopted-endpoints` holds one line per speaker. When a line of it cannot be read
the server does not start (exit 2) and says which file, which line and why: no
line is skipped, because a speaker whose line is gone is adopted afresh under
whatever key it shows next. Correct that line, or delete it when that is what you
want, and start the server again.

A Linux endpoint (`chorus-client`) needs `--identity-dir <dir>` (its
`endpoint.key` and the server pins in `server-pins`) and a stable
`--endpoint-id` (default: its `--endpoint` name), because the server pins the
endpoint's key to that id. `--ephemeral-identity` is the same escape hatch for
tests.

## Announcements from a home automation (off by default)

The control API's `announce` command plays a short clip (spoken text, a
doorbell) in a room or a group and then puts back what was playing
(`docs/control-plane.md`, "Announcements"). It fetches a URL, so it is held to
the address the operator names: `--announce-origin <scheme://host[:port]>`,
repeatable, is the list of origins a clip may come from, and it should be the
home automation's own address and nothing else, for example
`--announce-origin http://homeassistant.example:8123`. Only a URL with that
scheme, host and port is fetched, and a redirect out of it fails the fetch.
Neither compose file passes the flag: with no origin every `announce` is
refused by name. It also needs `--players <n>` (and `--slots`), because a clip
plays through a network media player; `deploy/compose.yaml` carries the lines,
commented out. `GET /api/server` on the control port lists the origins in
force (`announce_origins`) beside the server's stable `id`.

## The names it is opened by

The control port answers a request only when it is addressed to this server by a
name that can be its own (`docs/control-plane.md`, "What a request must be
addressed to"). Nothing has to be set for:

- its IP addresses, `localhost`, its `.local` name, a machine's or a container's
  short name, and the names a home router or DNS server gives out under `.lan`,
  `.home.arpa`, `.internal`, `.home` or `.localdomain`;
- a reverse proxy in front of it (Traefik, Caddy, nginx) with a public name of
  its own, on port 80 or 443, or on any port for a browser when it speaks
  `https`;
- Home Assistant, Prometheus, `chorusctl` and the healthcheck, which reach it by
  one of those.

A public DNS name that leads straight to the control port, such as
`http://nas.example.net:4020/app/`, has to be given: the browser shows a
sentence that says so (`421`), and the log has
`control request refused name=nas.example.net`. Start the server with
`--control-host nas.example.net`, once for each such name, and only for names
whose DNS records are yours. A name a router makes up under a public ending, such
as `chorus.fritz.box:4020`, is refused too, and its records are not yours: use
the IP address or the `.local` name instead. `--control-host` is also for a
container's name with its network or namespace after a dot (`chorus.media`), for
the public name of a proxy that speaks plain HTTP on another port than 80, and
for a program that is not a browser behind an `https` proxy on another port than
443.

Two things to get right in front of it:

- **A container on a bridge network** publishes the control port under the
  number the server listens on: `--control-listen 0.0.0.0:80` with `80:80`, not
  `80:4020`. The server tells a proxy's requests by the port, and it knows only
  the one it listens on. The audio port too: a Linux speaker with `--control`
  looks for it under the number after `--listen`. The files here use host
  networking, where the two are the same.
- **A reverse proxy** gets a rule for the one name it serves chorus under (a
  `Host` rule in Traefik, a site address in Caddy, `server_name` in nginx) and
  not a rule for every name. In nginx `server_name` alone is not such a rule: a
  name that no block has goes to the first `server` block of the port. So give
  the port a default server that answers nothing as well:
  `server { listen 80 default_server; return 444; }`.

## The healthcheck

The released image is distroless: no shell and no curl. `chorus-server
--health-check <addr:port>` is the probe a compose `healthcheck:` runs instead:
it starts nothing, sends `GET /api/state` to the control plane, and exits 0 on
a 200 answer and 1 otherwise (Docker's healthcheck contract). `make image`
runs it against the unpacked image, both ways.

## chorusctl in the image

Both images carry `chorusctl` (`docs/chorusctl.md`) beside the server, with
`CHORUS_SERVER=127.0.0.1:4020` set, the control port of the image's own
command. `docker exec` runs it in the server's own network namespace, so the
loopback address reaches the server whatever the network mode:
`docker exec <container> chorusctl rooms list`. `deploy/run-server.sh`
sets it to the port it chose; another run that moves the control port sets
`CHORUS_SERVER` too, or passes `--server`.
`make image` runs `chorusctl rooms list` against the unpacked server.

## The daemonless image (`make image`)

`make image` builds the same server as an OCI image tarball without a container
daemon (`tools/image.sh`): a static musl `chorus-server` on the digest-pinned
`gcr.io/distroless/static-debian12:nonroot`, assembled with umoci, written to
`target/image/chorus-server-oci.tar`. Its test unpacks the tarball rootless,
runs `chorus-server --help`, starts the unpacked server and reads
`GET /api/state` back, and checks that this Dockerfile's build context compiles.
The build pushes nothing; CI publishes the images (`docs/release.md`,
ADR 0222).

## The Soloist receiver image (`make soloist-image`) and its compose file

`soloist/` is the second image and its reference deployment: one Spotify Soloist receiver
per container (PipeWire, WirePlumber and `chorus-soloistd`), run as a pool of identical
replicas beside chorus-server. `docs/soloist.md` ("The image" and "Running the receivers")
is the page; `docs/decisions/0131-the-chorus-soloist-image.md` is the record. In short:

- `make soloist-image` (`tools/soloist-image.sh`) builds
  `target/image/chorus-soloist-oci.tar` with no container daemon: the digest-pinned
  `debian:trixie-20260918-slim`, the 60 Debian packages of `soloist/debian-packages.pins`
  fetched from snapshot.debian.org and held to their sha256, and a static `chorus-soloistd`.
  Its test unpacks the tarball and runs the image's own PipeWire and WirePlumber under the
  image's supervisor. Warm, it needs no network.
- **The image holds no Spotify software.** Soloist is proprietary: the owner places the
  binary and the API key on the host, and `soloist/compose.yaml` mounts both read-only.
  `make soloist-lists` holds both images and the release to that (conventions rule 24).
- `soloist/compose.yaml` is the reference form: `deploy.replicas`, an external macvlan
  network (named, not defined here), the receiver directory shared with chorus-server,
  `read_only`, `cap_drop: [ALL]`, `no-new-privileges`, limits per receiver, and the
  image's own `--health-check`.
- `soloist/server.compose.yaml` is the server's half, an override of `compose.yaml` that a
  host running the receivers adds (`-f compose.yaml -f soloist/server.compose.yaml`): the
  receiver directory mounted, and `--slots`, `--soloist-dir` and `--soloist-receivers` on the
  command. Without it the server runs no Soloist code. `make image` holds the override's
  command to `compose.yaml`'s and starts the image's server with those flags.
- `soloist/THIRD-PARTY-NOTICES.md` is the head of the notices the image carries; the build
  appends the package table.

## What the server does with what it is granted

- Reads `RLIMIT_RTPRIO` and asks for a priority no greater than it. Never more.
- Applies `RLIMIT_RTTIME` to itself before any real-time thread does audio
  work, so the bound is in force from the first instruction rather than from
  whenever the process got round to it.
- Reads `RLIMIT_MEMLOCK`, and either locks its audio-path memory or says why it
  did not.
- Reports all of it, and compares the report against `/proc/self/task` so that
  a thread running real-time without being reported is a hard failure rather
  than a surprise.

## How much locked memory to grant

`ulimits: memlock: 402653184` in a compose file, or `--ulimit memlock=402653184`
on a run command: 384 MiB. **A compose file of your own needs it too.** With too
little the server does not start: its log ends in `failed to spawn thread` and
`Resource temporarily unavailable`, and Docker starts it again, for ever.

The server locks everything it maps, and that is mostly its threads' stacks, 2 MiB
each. It makes every thread at its start, two for each speaker it has a place for
(`--max-clients`), so a small house needs about 50 MiB, each further speaker 4 MiB,
and the largest setup the documentation sizes (8 rooms, 16 Spotify receivers, phone
apps, 32 speakers) about 270 MiB. The grant is a ceiling: what the server does not
map is not taken. `docs/proposals/P11-concurrent-streams.md` chose the number, and
`make image` holds the compose files to it: it starts the server in those shapes and
fails when less than a quarter of the grant would be left.

## What it does when the host grants nothing

Exits non-zero, naming the limit it read and what it wanted. That is the
point: a server that quietly ran as an ordinary process while the deployment
believed it had a real-time policy would be worse than one that refused, and
the failure would only show up as occasional audible glitches.

Two escapes exist, both explicit, and both make every subsequent status report
say so:

- `--allow-non-realtime` starts without a real-time policy.
- `--allow-unlocked-memory` starts without locked memory.

## The base image pins, and how to move one

Both `FROM` lines in `Dockerfile` carry a tag AND the digest that tag resolved
to. The tag is what a human reads; the digest is what actually resolves, and it
is the only half that makes two builds of this file the same build. chorus's own
pinning rule replaces the retired umbrella clauses (K18, R13).

| stage | tag | digest | resolved |
|---|---|---|---|
| build | `docker.io/library/rust:1.98.1-slim-bookworm` | `sha256:ff521445a372125ed4f76e1453a1f8098f2d05332d1601d30db1c1f62757e730` | 2026-09-30 (goal 2, B-16) |
| runtime | `docker.io/library/debian:bookworm-slim` | `sha256:88200866dfff7ea7f5cbcb6ec7c8a701889efe6fe859fe64d6990e4b07ea4171` | 2026-09-08 |

Each digest is the multi-architecture index digest the tag resolved to, which is
what a `FROM` line takes.

To re-resolve either one, ask the registry what the tag points at TODAY and put
the answer in `Dockerfile`. The two commands, exactly:

```
curl -fsSL https://hub.docker.com/v2/namespaces/library/repositories/rust/tags/1.98.1-slim-bookworm | jq -r .digest
curl -fsSL https://hub.docker.com/v2/namespaces/library/repositories/debian/tags/bookworm-slim | jq -r .digest
```

Either one, from a machine with a Docker daemon and no `jq`:

```
docker buildx imagetools inspect docker.io/library/rust:1.98.1-slim-bookworm --format '{{.Manifest.Digest}}'
docker buildx imagetools inspect docker.io/library/debian:bookworm-slim --format '{{.Manifest.Digest}}'
```

Check by eye that the new value has both halves: the umbrella-derived pinning
check that used to confirm it was retired on 2026-09-30 (K18, R13).

### What each pin costs, said out loud

`rust:1.98.1-slim-bookworm` is a patch-version tag; whether its publisher
re-pushes it is not checked here (ASSUMED that it may), so the digest is what
keeps two builds the same, and moving it is a deliberate change.

`bookworm-slim` is a ROLLING tag. Its publisher moved it on 2026-08-25 and will
move it again, which is precisely why the digest and not the tag is the
reference here - and it is also the cost, because pinning it freezes Debian's
security refreshes at that date until someone moves this pin on purpose. That is
the trade digest pinning accepts in exchange for a build that reproduces, and this
section is the mitigation: moving the pin is the two commands above, not an
archaeology exercise.

There is no scheduled job watching these for rot, deliberately. A stale pin
shows up when a build fails, and the failure names the pin; `docs/pins.md`
records, at each release, how far behind each base digest is.

## The action pins

Every workflow in `.github/workflows/` pins each action it uses to a 40-hex
SHA (`check-pins.sh`): `actions/checkout`, `jdx/mise-action`,
`Swatinem/rust-cache`, `actions/upload-artifact` and `actions/download-artifact`.
`docs/pins.md` says which release each is and how far behind it is. The first,
`actions/checkout`, is pinned to the commit
`11d5960a326750d5838078e36cf38b85af677262`, with `# v4` beside it so a reader
can tell which release that is. The `v4` tag is moved by its publisher
under every consumer that wrote `@v4`; when this pin was taken it resolved to a
commit dated 2026-07-16 that had changed the fork-checkout guard. To move it:

```
curl -fsSL https://api.github.com/repos/actions/checkout/commits/v4 | jq -r .sha
```

## Not deployed here

This tree does not deploy onto anyone's production host and does not touch any
inventory, service definition, reverse proxy or secret. It is the container's
own scheduling contract, runnable on any Linux host that can hand a container
an `rtprio` ceiling. A homelab deploy is a PR in the owner's homelab repo that agents
never merge (K28), and there is none today; releases and the registry push are in `docs/release.md`. See `docs/sound-2.md` for which half of the phase's
outcome that leaves for later.

## Checking the contract holds

```
./deploy/run-server.sh &          # in a container with the limits granted
./tools/host-contract.sh          # inside that container
./tools/spin-test.sh              # inside that container
```

Both entry points exit non-zero naming the missing prerequisite when the host
granted no real-time priority, rather than reporting themselves green.
