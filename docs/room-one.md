# Room one: phone apps and Spotify into the first speaker

What comes after `docs/first-sound.md`: the same prototype and the same computer, but as a room
that people play music in. Phone apps come first, because they need nothing new. Spotify is second
and needs two things only its owner can fetch.

Nothing below has been run with a real speaker or a real phone app.

## 1. The server, as a house

It needs a release after v0.3.0 (`--source silence` is new). On the computer of the first
session, which has to stay on while music plays:

```
./chorus-server-v*-x86_64-unknown-linux-musl --listen 0.0.0.0:4010 --control-listen 0.0.0.0:4020 \
    --zone living --slots 1 --players 1 --upnp --source silence --serve-forever \
    --identity-dir ~/.local/state/chorus-bench/identity \
    --state-file ~/.local/state/chorus-bench/zones.state \
    --allow-non-realtime --allow-unlocked-memory
```

- **The same identity directory as before**: the speaker knows this server by it.
- `--zone living` makes one room. Rooms are read from here at the **first start only**; after that
  the state file holds them. For more rooms, name them all before the first start (one `--zone`
  each, and `--slots` as many), or stop the server, delete `zones.state` and set the rooms up again.
- `--source` is what a room hears while nothing plays in it. `tone` here would be a hum all day.
- A firewall must let in TCP 4010 (speakers), 4020 (the app) and 4030 (phone apps), and UDP 1900
  (how phone apps find the room). There is no login: keep it to the home network.
- **Have the router always give this computer the same address** (a "DHCP reservation"): the speaker
  keeps it, and so does the app on a phone. If it changed anyway, open the app at the new address,
  and type `server ADDRESS:4010` with it on the speaker's console, as in the first session.

## 2. Put the speaker in the room, quietly

Open `http://ADDRESS:4020/app/` on a phone or computer, with the server's address.

1. **Turn the room down first.** A new room starts at 100 %. Set it to about 20 % on its card.
2. Open "Speakers". The prototype is listed as new and "Connected"; if it is not, use its console
   as in the first session (`server ADDRESS:4010`). Give it a name, and choose the room.
3. "Rename", on the room's card on the home screen, calls the room what the household calls it.
4. "Limits", on the room's card, holds the loudest it may ever play. Set it once the speaker has
   been heard at a level that is loud enough.

## 3. Play from a phone app

Any app that plays to a UPnP or DLNA "renderer" on the same Wi-Fi, for example BubbleUPnP on
Android. In its list of players, choose the room's name, then play something stored on the phone.
Which apps work well is `ASSUMED` until they are tried (`docs/upnp.md`).

What to look at: the music starts within a few seconds; the app's volume moves the room's; the
title shows on the room's card; pause, next and stop work; the phone can be locked and the music
goes on.

If the room is not in the app's list: the phone and the computer are on the same network (not a
guest one), UDP 1900 and TCP 4030 are open, and the Wi-Fi does not keep its devices apart
("client isolation").

## 4. Spotify

Spotify's own receiver program, Soloist, does the playing. chorus runs it and never ships it. The
owner supplies:

1. **An API key for Soloist**, made in Spotify's developer pages with a Premium account
   ([getting started](https://developer.spotify.com/documentation/soloist/tutorials/getting-started)).
   It is personal and secret: it goes into one file on the server's computer and nowhere else.
2. **The Soloist program** for that computer, downloaded from the same pages. Each build stops
   working after 90 days at the latest and has to be replaced; chorus warns from 14 days before.
3. **A computer with Docker and a network cable.** Each receiver needs an address of its own on
   the home network, which Wi-Fi usually refuses.

First do steps 1 to 4 of `docs/soloist.md`, "Running the receivers" (the network, the directories,
the program and the key). The server then runs as a container beside the receiver. Stop the one of
section 1, and take its rooms, its identity and the speaker's along, or the speaker refuses the
new server:

```
sudo install -d -o 65532 -g 65532 -m 700 /srv/chorus/state
sudo cp ~/.local/state/chorus-bench/zones.state ~/.local/state/chorus-bench/identity/server.key \
    ~/.local/state/chorus-bench/identity/adopted-endpoints /srv/chorus/state/
sudo chown -R 65532:65532 /srv/chorus/state
```

Save this as `room-one.compose.yaml` in a checkout of the release. It keeps the phone apps of
section 3, which the repository's own compose files leave off:

```yaml
services:
  chorus-server:
    volumes:
      - type: bind
        source: /srv/chorus/state
        target: /var/lib/chorus
    command: [--listen, "0.0.0.0:4010", --control-listen, "0.0.0.0:4020",
      --state-file, /var/lib/chorus/zones.state, --source, silence, --serve-forever,
      --slots, "1", --players, "1", --upnp,
      --soloist-dir, /run/chorus/soloist, --soloist-receivers, "1"]
```

Then, with the release's version for `VERSION`, without its `v` (`--slots` above is the number of
rooms):

```
export CHORUS_IMAGE=ghcr.io/nschatz/chorus-server:VERSION
export CHORUS_SOLOIST_IMAGE=ghcr.io/nschatz/chorus-soloist:VERSION
export CHORUS_SOLOIST_RECEIVERS=1
docker compose -f deploy/soloist/compose.yaml up -d
docker compose -f deploy/compose.yaml -f deploy/soloist/server.compose.yaml \
    -f room-one.compose.yaml up -d
```

The room and the speaker must show in the app as before.

Then the room's name shows in the Spotify app's list of devices.
