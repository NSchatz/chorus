# 0338: a room nobody has set yet starts at 20 % volume, in the server itself, and `--new-room-volume` chooses another; a saved room keeps its own

- Status: decided, 2026-12-24
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/control/src/catalog.rs` (`Volume::NEW_ROOM`),
  `crates/server/src/config.rs` (`new_room_volume`), `crates/server/src/control/mod.rs`
  (`new_room`, `initial_state`), `docs/control-plane.md`, `docs/room-one.md`, `deploy/README.md`

## Context

A room started at `1.000` until somebody set it, and what it then plays at is decided by what is
behind the speaker, which the server cannot know. On the amplifier board of `docs/first-sound.md`
the image holds the analog gain at the part's lowest setting (`amp_analog_gain_db`,
`firmware/config/endpoint.conf`), but a line output or a computer's sound card plays full scale
into whatever amplifier, at whatever setting, it is plugged into. `docs/room-one.md` therefore
opened with "Turn the room down first", and nothing said it again for the second room, or for a
server typed by hand.

## Decision

- **`0.200`**, which is 14 dB below full scale (`docs/decisions/0016`: the volume is an amplitude
  factor). ASSUMED, not measured: quiet enough to be no surprise and loud enough to be heard, and
  the level `docs/first-sound.md` plays the first song at. Somebody turns it up; nobody is there
  yet to turn it down.
- **In the server, not in the deploy files.** A server started by hand gets it too.
  `--new-room-volume <0-1>` chooses another volume; `1` gives what a new room had before.
- **One constructor.** `new_room` in `crates/server/src/control/mod.rs` makes every room the server
  makes. The room model's own `Zone::new` stays at full scale: it is a room with nothing set.
- **A saved room is never touched.** The volume is used only where a room is made: a state file,
  if there is one, is the whole set of rooms (0018) and carries each one's volume, so a room saved
  at `1.000` comes back at `1.000` whatever the option says. Nothing tells "never set" from "set to
  1.000" inside a file, and nothing needs to.
- **Without a saved house, every start is a new one.** A server with no `--state-file` starts each
  room at 20 % every time, where it was at 100 % every time. So does a house whose file was never
  written because nothing in it was ever changed.

The end to end tests and two of the runs in `tools/` were written for rooms at full scale. They say
so now (`--new-room-volume 1`, in one place for the tests), and what they check is unchanged.

## Not chosen

- **The option in the deploy files and full scale in the server**, as `--source silence` was done:
  the server typed by hand, which is what `docs/room-one.md` starts with, would still be the loud
  one.
- **A new room under a limit of 20 %**: a limit is a promise about the loudest a room may ever play,
  and one nobody set would read as a fault when the slider stops.
- **Rooms already saved at `1.000` turned down once**: a volume somebody may have chosen is not the
  server's to change.

## What was read

2026-12-24: 0016, 0018, 0074, `docs/first-sound.md`, `docs/room-one.md`,
`firmware/config/endpoint.conf`, and this repository's `crates/control/src/zones.rs`,
`crates/control/src/persist.rs` and `crates/server/src/control/mod.rs`. No outside source.
