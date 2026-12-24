# chorusctl

`chorusctl` is the command line over the chorus control API (`docs/control-plane.md`): rooms,
groups, volume, sound, bonded sets, inputs, alarms, sleep timers, quiet hours, announcements,
stored sources, Spotify receivers, endpoints and firmware updates, from a terminal or a script. It
is a thin client. It keeps no state, decides nothing the server decides, and every command it sends is one
message of the control catalog, byte for byte the vector under `fixtures/control` for the same
arguments (`crates/ctl/tests/commands.rs` holds it to that).

It is the crate `crates/ctl` (package `chorus-ctl`, binary `chorusctl`); the decision record is
`docs/decisions/0114-chorusctl.md`.

```sh
cargo build --release -p chorus-ctl        # target/release/chorusctl
export CHORUS_SERVER=127.0.0.1:8080        # the server's --control-listen address
chorusctl rooms list
chorusctl volume set kitchen 0.350
chorusctl --json groups list
```

The server's images carry it too, with `CHORUS_SERVER` set to the image's own control port
(`deploy/README.md`, "chorusctl in the image"), so a deployed server needs no build:

```sh
docker exec <container> chorusctl rooms list
```

## The server address

`--server <host:port>` is the address the server was given as `--control-listen`. When the flag
is absent the `CHORUS_SERVER` variable supplies it, and the flag wins when both are set. There is
no built-in default, because the control plane has no default port: with neither, `chorusctl`
exits 1 saying so. `http://host:port/` is accepted and read as `host:port`; anything else with a
scheme or a path is a usage error (there is no TLS and no path prefix to speak).

`chorusctl` talks to the control port directly: plain HTTP with no login and no token, because
the control plane itself has no authentication (`docs/control-plane.md`). From another machine it is
`chorusctl --server 192.0.2.10:8080 rooms list`, with the server's own address in place of the
documentation one.

`--timeout <seconds>` (1 to 60, default 5) bounds the whole exchange: connecting, sending and
reading the answer. The default is the server's own bound on a request (`REQUEST_DEADLINE` in
`crates/server/src/control/http.rs`).

## Grammar

```text
chorusctl [--server <host:port>] [--json] [--timeout <seconds>] <noun> <verb> [args]
```

- Flags are `--flag value` or `--flag=value` and may stand anywhere on the line.
- The first two words are the noun and the verb; the rest are the verb's operands.
- A word that starts with a dash and a digit is an operand, so `volume step kitchen -50` works.
  Any other operand that starts with a dash goes after a bare `--`:
  `chorusctl rooms name kitchen -- -1-`.
- A name with a space is one shell word: `chorusctl rooms name kitchen "The Kitchen"`.
- An unknown flag, noun or verb is a usage error that names the closest valid one. A flag that
  does not apply to the verb is a usage error too; nothing is silently ignored.
- `chorusctl --help` prints everything below; `chorusctl <noun> --help` (or
  `chorusctl help <noun>`) prints one noun's verbs with an example of each. Both come from the
  one table in `crates/ctl/src/grammar.rs`, which the parser reads too.

This is `chorusctl --help`, and a test (`crates/ctl/tests/docs.rs`) fails if this page and the
program disagree:

```text
usage: chorusctl [--server <host:port>] [--json] [--timeout <seconds>] <noun> <verb> [args]

chorusctl drives a chorus server through its control API.

rooms: the rooms (the catalog's zones)
  list                every room: group, volume, mute, limit, speakers present
  show <room>         one room in full
  name <room> <name>  give a room its display name

groups: what plays together: live groups and saved groups
  list                                  the groups that exist now, and the saved groups
  join <room> <target>                  put a room into the group a room or a group is in
  leave <room>                          take a room out of its group; it plays alone
  save <group> <name> <room> <room>...  save, or replace, a named group of two or more rooms
  delete <group>                        forget a saved group; its rooms stay where they are
  take <target> [--source <source>]     play in a room, a saved group or a live group, alone

volume: volume, mute and limit of a room, or the volume of a group
  get <room> | --group <group>             the volume now
  set (<room> | --group <group>) <volume>  set it: 0 to 1, at most three decimals (0.350)
  step (<room> | --group <group>) <step>   move it by signed thousandths, -1000 to 1000 (-50)
  mute <room>                              mute a room
  unmute <room>                            unmute a room
  limit <room> <limit>                     set a room's maximum volume, written as a volume

sound: how a room sounds: tone, night mode, speech, the sub and the A/V trim
  get <room>                         a room's sound settings now
  set <room> (<setting> <value>)...  bass, treble (-10 to 10), loudness, night, speech (on, off), tv-upmix (off, ambient)
  reset <room>                       put what 'sound set' changes back to the defaults: flat, loudness on
  sub <room> (<setting> <value>)...  crossover (40 to 200 Hz), level (-12.00 to 6.00 dB), polarity (normal, inverted)
  av-trim <room> <ms>                play TV sound later, or earlier when negative: -100 to 200 ms, 0 for none

bonds: bonded sets: a room's speakers, each playing one channel
  list                             every room's bonded set
  set <room> <endpoint>:<role>...  bond a room's endpoints, replacing its set; roles: FL FR FC LFE SL SR BL BR
  clear <room>                     dissolve a room's bonded set

inputs: the line inputs endpoints offer
  list                         every input offered now, and the groups playing it
  select <input> <target>      play an input (<endpoint>/<input>) in a room or a group
  labels                       every labelled input: its name and its role
  label <input> <role> <name>  name an input and say what is wired to it: line-in or streamer
  unlabel <input>              remove an input's label

alarms: the alarms: set, stop, snooze and delete them
  list                                                       every alarm: when, where, what it plays, and if it rings or snoozes
  set <id> <target> <time> <days> <source> <volume> [flags]  make an alarm, or replace the one with this id
  stop <id>                                                  stop an alarm that is ringing, and clear its snooze
  snooze <id> [<minutes>]                                    snooze a ringing alarm, 1 to 1440 minutes; default 9
  delete <id>                                                delete an alarm

sleep: sleep timers: a room or a group goes quiet after some minutes
  list                    every sleep timer and the time left
  set <target> <minutes>  start a timer, or replace the target's, 1 to 720 minutes
  cancel <target>         cancel a target's timer

quiet: quiet hours: weekly windows that cap a room's volume
  list                                          every window, and if it caps its room now
  set <room> (<days> <start>-<end> <limit>)...  replace a room's windows
  clear <room>                                  remove a room's windows
  off <room>                                    switch a room's quiet hours off and keep its windows
  on <room>                                     switch a room's quiet hours on again

announcements: short clips played over a room's or a group's music
  list                                     the announcements playing and the last that ended, and how
  play <target> <url> [--volume <volume>]  play a clip from an origin the server allows (its --announce-origin)

sources: the stored sources an alarm can play (stored:<id>)
  list                              every stored source: kind, name, value
  store <id> <kind> <name> <value>  store a stream URL (kind url) or a Spotify URI (kind spotify)
  forget <id>                       forget a stored source no alarm plays

endpoints: the adopted speakers and the endpoints attached to rooms
  list                              every speaker and endpoint, and any changed key
  show <id>                         one speaker or endpoint in full
  name <speaker> <name>             name an adopted speaker
  room <speaker> (<room> | --none)  assign a speaker to a room, or to none
  forget <speaker>                  forget a speaker and its pinned key; it is adopted afresh

soloist: the Spotify Soloist receivers: their build's expiry, and playback
  status                    every receiver, the build, its expiry warning, targets with no receiver
  restart                   have every receiver read its Soloist binary again and start again
  pause <room or group>     pause what the room's or group's Spotify receiver is playing
  resume <room or group>    carry on after a pause
  next <room or group>      the next track
  previous <room or group>  the previous track, or the start of this one

updates: firmware images staged on the server, and installs
  list                                           the staged images and the server's verdict on each
  status                                         what each speaker runs, and its install's progress
  install (<speaker> | --all) <image> [--force]  install a staged image, if the server allows it
  cancel <speaker>                               abandon a speaker's install that is not yet verified
  rescan                                         have the server read its firmware directory again

flags:
  --server <host:port>  the server's control address (its --control-listen); default: $CHORUS_SERVER
  --json                print the server's own JSON; an error is one JSON object on stderr
  --timeout <seconds>   how long to wait for the server, 1 to 60; default 5
  --help                this text; after a noun, that noun's verbs (also -h, and 'help <noun>')
  --group <group>       volume get, set, step: act on a group instead of a room
  --source <source>     groups take: stream, none, line-in:<endpoint>/<input>, chime:<name> or player:<id>
  --none                endpoints room: take the speaker out of every room
  --all                 updates install: every present speaker of the image's board not running it
  --force               updates install: install even the version the speaker already runs
  --ramp <seconds>      alarms set: seconds from silence to the volume, 0 to 600; default 30
  --duration <minutes>  alarms set: minutes it plays, 0 to 720, 0 until stopped; default 60
  --off                 alarms set: keep the alarm but do not let it ring
  --volume <volume>     announcements play: the volume for the clip; default: the rooms' own

exit codes:
  0  ok: the command was applied, or the state was read and printed
  1  usage: the command line is not valid; nothing was sent
  2  unreachable: no answer from a chorus server: connect, timeout or a bad HTTP answer
  3  refused: the server answered and refused (its `error` or `refused` message)
  4  not-found: the server answered; what a read verb named is not in its state

The grammar, the --json shapes and the exit codes: docs/chorusctl.md
```

## Every noun and verb

"Sends" is the catalog message type, as `docs/control-plane.md` defines it. A verb that sends
nothing reads `GET /api/state`. The wire word for a room is `zone`.

### rooms

| Command | Sends | `--json` prints |
|---|---|---|
| `rooms list` | (reads) | the state's `zones` array |
| `rooms show <room>` | (reads) | that room's object from `zones` |
| `rooms name <room> <name>` | `name` | the state message |

`rooms list` has a last column, `PLAYING`, only when some room's group is playing one of the
server's network media players and the server has said what (goal 16): the title and the artist
where they are known, and `(paused)` or `(buffering)` when it is not playing. A house with no
player prints the table without it.

### groups

| Command | Sends | `--json` prints |
|---|---|---|
| `groups list` | (reads) | `{"groups":[...],"saved_groups":[...]}`, both arrays as the state has them |
| `groups join <room> <target>` | `join` | the state message |
| `groups leave <room>` | `ungroup` | the state message |
| `groups save <group> <name> <room> <room>...` | `group_save` | the state message |
| `groups delete <group>` | `group_delete` | the state message |
| `groups take <target> [--source <source>]` | `take` | the state message |

`groups delete` is refused while an alarm or an autoplay rule targets the group; the refusal names
each one.

A target is a room, a saved group or a group that exists now. A source is `stream`, `none`,
`line-in:<endpoint>/<input>`, `chime:<name>` or (goal 16) `player:<id>`, one of the server's
network media players (`--players`); without `--source` the target keeps what its group played.

### volume

| Command | Sends | `--json` prints |
|---|---|---|
| `volume get <room>` | (reads) | that room's object from `zones` |
| `volume get --group <group>` | (reads) | that group's object from `groups` |
| `volume set <room> <volume>` | `volume` | the state message |
| `volume set --group <group> <volume>` | `group_volume` | the state message |
| `volume step <room> <step>` | `volume_step` | the state message |
| `volume step --group <group> <step>` | `group_volume_step` | the state message |
| `volume mute <room>` | `mute` (`muted` true) | the state message |
| `volume unmute <room>` | `mute` (`muted` false) | the state message |
| `volume limit <room> <limit>` | `limit` | the state message |

A volume is the catalog's amplitude factor: 0 to 1 with at most three decimals (`0.350`, `1`,
`0`). `chorusctl` refuses anything else as a usage error instead of rounding it. A step is whole
thousandths, -1000 to 1000. A volume above a room's limit is not an error: the server clamps it,
and the line printed is what the room has now. Mute and limit are per room; the catalog has no
group mute.

### sound

| Command | Sends | `--json` prints |
|---|---|---|
| `sound get <room>` | (reads) | that room's object from `zones` |
| `sound set <room> (<setting> <value>)...` | `sound` | the state message |
| `sound reset <room>` | `sound` with every setting at its default | the state message |
| `sound sub <room> (<setting> <value>)...` | `bass_management` | the state message |
| `sound av-trim <room> <ms>` | `av_trim` | the state message |

`sound set` and `sound sub` change the settings the line names and leave the others alone:
`chorusctl sound set living bass 3 night on`.

| Verb | Setting | Values |
|---|---|---|
| `sound set` | `bass`, `treble` | whole dB, -10 to 10 |
| `sound set` | `loudness`, `night`, `speech` | `on` or `off` |
| `sound set` | `tv-upmix`: what a theater set's surrounds play from a stereo stream | `off` or `ambient` |
| `sound sub` | `crossover` | whole Hz, 40 to 200 |
| `sound sub` | `level` | dB, -12.00 to 6.00, at most two decimals |
| `sound sub` | `polarity` | `normal` or `inverted` |

`sound reset` is flat tone, loudness on and the rest off; it leaves the sub and the A/V trim
alone. The sub's settings are kept in a room whose bonded set has no `LFE` member and take effect
when it gets one; `sound get` says when there is none. The A/V trim moves a room's TV sound later
(positive) or earlier, -100 to 200 ms, and `0` clears it. Room correction (`room_eq`) has no verb:
its filters come from a measurement, which the app makes.

### bonds

| Command | Sends | `--json` prints |
|---|---|---|
| `bonds list` | (reads) | `[{"id":...,"bond":[...]}]`, one object a room, `bond` empty for none |
| `bonds set <room> <endpoint>:<role>...` | `bond` | the state message |
| `bonds clear <room>` | `unbond` | the state message |

A bonded set is a room's own wired endpoints, each playing one channel:
`chorusctl bonds set living endpoint-a:FL endpoint-b:FR endpoint-c:LFE`. `bonds set` replaces the
whole set. The server refuses a set that is not a layout it has, naming the layouts, and an
endpoint that is not the room's or not wired. Clearing a room with no set is not an error.

### inputs

| Command | Sends | `--json` prints |
|---|---|---|
| `inputs list` | (reads) | the state's `inputs` array |
| `inputs select <input> <target>` | `take` with `source` `line-in:<input>` | the state message |
| `inputs labels` | (reads) | the state's `input_labels` array (empty when none) |
| `inputs label <input> <role> <name>` | `input_label` | the state message |
| `inputs unlabel <input>` | `input_label` with an empty `name` and `role` `line-in` | the state message |

An input is `<endpoint>/<input>`, as `inputs list` prints it. `inputs select` is
`groups take <target> --source line-in:<input>` under the noun a person looks for it under.
`groups take <target> --source stream` goes back to the configured stream. An input may play in
any number of groups at once (goal 17): selecting it for a second target shares it, and
`inputs list` shows every group playing it.

A label (goal 17, `docs/inputs.md`) names an input and says what is wired to it. The role is
`line-in` or `streamer`: a `streamer` is a bought network streamer on that input, which plays
into its endpoint's room when its signal appears and shows its name as what the room is playing.
A label is kept whether or not the input is offered now.

### alarms

| Command | Sends | `--json` prints |
|---|---|---|
| `alarms list` | (reads) | the state's `alarms` array (empty when none) |
| `alarms set <id> <target> <time> <days> <source> <volume> [--ramp <seconds>] [--duration <minutes>] [--off]` | `alarm_set` | the state message |
| `alarms stop <id>` | `alarm_stop` | the state message |
| `alarms snooze <id> [<minutes>]` | `alarm_snooze` | the state message |
| `alarms delete <id>` | `alarm_delete` | the state message |

`alarms set` makes an alarm or replaces the whole of the one with that id, clearing its snooze:
what the line does not say is the default, not what the alarm had. The target is a room or a saved
group, the time is `HH:MM` in the server's time zone (its `--tz`), and the days are names in week
order (`mon,wed,fri`), `daily`, or `once` for the next time it is that time. The source is
`stream`, `chime:<name>`, `line-in:<endpoint>/<input>` or `stored:<id>` (`sources`, below); the
catalog also takes `none` and `player:<id>`, and an alarm on either rings the fallback chime. The
defaults are the app's: `--ramp 30`, `--duration 60`. `--duration 0` plays until stopped, and
`--off` keeps the alarm without letting it ring.

`alarms list` says what each alarm is doing now: `ringing`, `snoozed 5 min` (the minutes left,
rounded up), `on` or `off`. `alarms snooze` with no minutes leaves the length to the server, 9
minutes (ADR 0281). The server answers a snooze before its schedule has recorded it, so the verb
prints no list and its `--json` state does not show the snooze yet; `alarms list` a moment later
does. Stopping or snoozing an alarm that is not ringing is not an error; an id no alarm has is the
server's refusal (exit 3).

### sleep

| Command | Sends | `--json` prints |
|---|---|---|
| `sleep list` | (reads) | the state's `sleep` array (empty when none) |
| `sleep set <target> <minutes>` | `sleep` | the state message |
| `sleep cancel <target>` | `sleep` with `minutes` 0 | the state message |

A target is a room or a group that exists now, and has one timer: setting it again replaces it.
`sleep list` shows the minutes asked for and the minutes left, rounded up. Cancelling a target
with no timer is not an error.

### quiet

| Command | Sends | `--json` prints |
|---|---|---|
| `quiet list` | (reads) | `[{"id":...,"quiet":[...],"quiet_enabled":...}]`, one object a room |
| `quiet set <room> (<days> <start>-<end> <limit>)...` | `quiet_hours` | the state message |
| `quiet clear <room>` | `quiet_hours` with no windows | the state message |
| `quiet off <room>` | `quiet_hours_enabled` (`enabled` false) | the state message |
| `quiet on <room>` | `quiet_hours_enabled` (`enabled` true) | the state message |

A window caps the room's volume at its limit every week between its times. The days it starts on
are names in week order (`mon,wed,fri`) or `daily`, the times are `HH:MM` in the server's time
zone, and one that ends before it starts runs past midnight. `quiet set` replaces every window the
room had, so a room with two is written with both:
`chorusctl quiet set bedroom mon,tue,wed,thu,fri 22:00-07:00 0.250 sat,sun 13:00-15:00 0.400`.
A room has at most 8.

`quiet off` keeps the windows and lets none of them cap the room until `quiet on`. `quiet set` and
`quiet clear` do not change that switch. `quiet list` says of each window that it is `active`
(capping the room now), `on` or `off`.

### announcements

| Command | Sends | `--json` prints |
|---|---|---|
| `announcements list` | (reads) | the state's `announcements` array (empty when none) |
| `announcements play <target> <url> [--volume <volume>]` | `announce` | the state message, with `announcement`, this one's number |

`announcements play` plays a clip over what a room, a saved group or a live group is playing, and
the music comes back after it. The server plays a URL only from an origin it was started with
(`--announce-origin`) and refuses any other, naming the ones it has. `--volume` is for the clip
alone; the rooms get their own volume back. The server answers before it has fetched the clip, so
`announcements list` is where a failure shows: `playing`, `finished`, `failed` or `displaced`, and
the reason, for those playing and the last eight that ended. The catalog has no command that stops
one.

### sources

| Command | Sends | `--json` prints |
|---|---|---|
| `sources list` | (reads) | the state's `stored_sources` array (empty when none) |
| `sources store <id> <kind> <name> <value>` | `source_store` | the state message |
| `sources forget <id>` | `source_forget` | the state message |

A stored source (goal 17, `docs/inputs.md`) is something an ALARM can play, named once and
referred to as `stored:<id>` in an alarm's `source`. The kind is `url` (an `http://` or
`https://` stream URL, at most 2048 bytes) or `spotify`
(`spotify:<track|album|playlist|episode>:<id>`). chorusctl refuses a value that is not one of
those before sending anything (usage, exit 1); whether the server may fetch a URL is its fetch
policy's to say when the alarm rings. There is no verb that plays a stored source in a room: only
an alarm does (brief section 4.8), and a `groups take --source stored:<id>` is the server's
refusal. `sources forget` is refused while an alarm plays the source.

### soloist

| Command | Sends | `--json` prints |
|---|---|---|
| `soloist status` | (reads) | the state's `soloist` member (`null` on a server that runs no receiver) |
| `soloist restart` | `soloist_restart` | the state message |
| `soloist pause <room or group>` | `playback` | the state message |
| `soloist resume <room or group>` | `playback` | the state message |
| `soloist next <room or group>` | `playback` | the state message |
| `soloist previous <room or group>` | `playback` | the state message |

The Spotify Soloist receivers (goal 17, `docs/soloist.md`). `soloist status` prints the expiry
warning first when there is one (`warning: Soloist build expires in 10 days`, or `warning: Soloist
build expired`), then the build and its days left, every receiver with its state, target and
Spotify Connect device name, and the targets the pool had no receiver for. `soloist restart` is
what the owner runs after replacing the Soloist binary: every receiver's supervisor reads the
binary again, clears `expired` and starts again. The four playback verbs go to the receiver the
room's or group's formed group is playing now, and are the server's refusal for a room that plays
anything else. On a server started without `--soloist-receivers`, `status` says so and the others
are refused (`no-receivers`).

### endpoints

| Command | Sends | `--json` prints |
|---|---|---|
| `endpoints list` | (reads) | `{"endpoints":[...],"speakers":[...],"key_changes":[...]}` |
| `endpoints show <id>` | (reads) | `{"endpoint":<object or null>,"speaker":<object or null>}` |
| `endpoints name <speaker> <name>` | `speaker_name` | the state message |
| `endpoints room <speaker> <room>` | `speaker_room` | the state message |
| `endpoints room <speaker> --none` | `speaker_room` with `room` null | the state message |
| `endpoints forget <speaker>` | `speaker_forget` | the state message |

`speakers` are the adopted speakers, `endpoints` are the endpoints attached to rooms with their
link, and `key_changes` are speakers whose offered key differs from the pinned one. The server
leaves `speakers` and `key_changes` out of its state when they are empty; `endpoints list --json`
always has all three, as empty arrays then. `endpoints forget` is the catalog's only way past a
changed key: the speaker's next session is adopted afresh.

### updates

| Command | Sends | `--json` prints |
|---|---|---|
| `updates list` | (reads) | the state's `firmware.images` array (empty when there is none) |
| `updates status` | (reads) | the `speakers` objects that carry a `firmware` member |
| `updates install <speaker> <image> [--force]` | `firmware_install` | the state message |
| `updates install --all <image> [--force]` | `firmware_install` with `all` true | the state message |
| `updates cancel <speaker>` | `firmware_cancel` | the state message |
| `updates rescan` | `firmware_rescan` | the state message |

`updates install` sends the catalog's `firmware_install` to the server and does nothing else.
Whether an image goes to a speaker is the server's decision: it installs only a staged, verified
image of the speaker's board, and its sender refuses a transfer to a peer that is not loopback
(`owner-not-at-bench`) unless the owner, at the bench, started the server with
`CHORUS_OWNER_AT_BENCH` set to `1` (`docs/firmware-updates.md`, `docs/conventions.md` rule 20).
`chorusctl` never reads or sets `CHORUS_OWNER_AT_BENCH` and has no flag that reaches around the
server. An accepted `install` means the server took the request; `updates status` shows what
became of it (`STATE`, `REASON`, `RECEIVED`).

## Output

Without `--json`, a read verb prints a table or `key: value` lines, and a mutating verb prints the
part of the new state it changed (the room, the groups, the speaker, the images), or `ok` when
that part no longer holds what it named. That form is for a person and is not a contract: columns
may be added.

With `--json`, stdout is one line of JSON and it is the contract for scripts:

- A read verb prints the part of the state in the tables above. The part is cut out of the
  server's state message and written back as the server wrote it: the same member order and the
  same digits (`0.350` stays `0.350`, never `0.35`). Where the part is one value of the state it
  is a substring of what `GET /api/state` returned.
- A mutating verb prints the whole state message the server answered with, as received.
- The shapes follow the catalog (`docs/control-plane.md`): a new catalog member appears in
  `--json` output without a change here, so read by key and ignore members you do not know.

An error is never on stdout. Without `--json` it is two lines on stderr, what is wrong and what to
do. With `--json` it is one JSON object on stderr:

| Exit | Object |
|---|---|
| 1 | `{"error":"usage","exit":1,"detail":"...","hint":"..."}` |
| 2 | `{"error":"unreachable","exit":2,"detail":"...","server":"host:port"}` |
| 3 | `{"error":"refused","exit":3,"detail":"<the server's words>","status":400,"field":"zone"}` |
| 4 | `{"error":"not-found","exit":4,"detail":"..."}` |

For a refusal, `detail` and `field` are the server's own (`field` is empty when the server names
none) and `status` is the HTTP status it answered with.

## Exit codes

| Code | Name | Meaning |
|---|---|---|
| 0 | ok | the command was applied, or the state was read and printed |
| 1 | usage | the command line is not valid; nothing was sent |
| 2 | unreachable | no answer from a chorus server: connect, timeout or a bad HTTP answer |
| 3 | refused | the server answered and refused (its `error` or `refused` message) |
| 4 | not-found | the server answered; what a read verb named is not in its state |

- 1 also covers no server being named. A usage error never opens a connection.
- 2 covers a name that does not resolve, a refused connection, no answer within `--timeout`, an
  answer that is not HTTP, a body shorter than its `Content-Length`, and an HTTP answer whose
  body is not a control catalog message (a proxy's error page, some other service on that port).
- 3 is any answer that is the catalog's `error` or `refused`, whatever its HTTP status: a command
  the state refuses (400), a name the server does not answer to (421), a catalog version it does
  not implement (426), a busy server (503). Nothing was applied.
- 4 is only for the read verbs that name one thing (`rooms show`, `volume get`, `sound get`,
  `endpoints show`): the server answered and its state has no such room, group, speaker or
  endpoint. A mutating verb that names something unknown is the server's refusal, exit 3.

## How it is tested

- `crates/ctl/tests/commands.rs`: every command sent is byte-equal to its vector under
  `fixtures/control` (the arguments come from the vector's `.fields`), and every message type the
  table says a verb sends has such a case.
- `crates/ctl/tests/output.rs`: the listings and the `--json` output, from the state vectors.
- `crates/ctl/tests/exit_codes.rs`: each exit code, against an in-process fake server on loopback
  replaying the vectors' bytes.
- `crates/server/tests/chorusctl.rs`: the real `chorus-server` binary driven through eight
  of the nouns; `crates/server/tests/soloist_receivers.rs` drives the `soloist` verbs against real
  receiver supervisors and the fake Soloist.

```sh
cargo test -p chorus-ctl
cargo test -p chorus-server --test chorusctl
```
