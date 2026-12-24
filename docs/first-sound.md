# First sound: the shortest way from nothing to a speaker that plays

One prototype wired from three bought boards, one passive speaker, and any Linux computer as the
server. It answers one question: does the endpoint play in a real room? The measuring gear, the
two Raspberry Pis and the lab supply of P4's list (`docs/proposals/P4-bench-purchase.md`) belong
to later sessions (`docs/bench-packet.md`) and nothing here needs them.

Nothing below has been run on hardware. The wiring is the board profile
`firmware/boards/devkitc-s3-louderhat-wired.conf`, `ASSUMED` until this session. Buying and
flashing are the owner's.

## What to buy

Prices read 2026-12-22, before shipping and tax. "Snippet" is a price from a search result, not
from the shop's own page: look again in the cart. The supply's plug is the size the amplifier's
seller sells an adapter in for these boards; confirm it on the page or with the seller.

| Part | Pick | Price | Read | What it is for |
|---|---|---|---|---|
| Amplifier board | [Louder Raspberry Hat Plus, 1X, TAS5825M](https://www.elecrow.com/louder-raspberry-hat-plus.html) (also on [Tindie](https://www.tindie.com/products/sonocotta/louder-raspberry-hat-plus/)) | $25.00 | page | turns the digital sound into power for the speaker |
| Controller board | [ESP32-S3 N16R8, headers soldered](https://shillehtek.com/products/esp32-s3-n16r8-development-board-pre-soldered-headers) | $12.99 | snippet | runs the chorus endpoint |
| Network module | [WIZnet WIZ850io](https://www.digikey.com/en/products/detail/wiznet/WIZ850IO/8789619) | $20.02 | snippet | the Ethernet jack |
| Power supply | [12 V 5 A, 5.5 x 2.5 mm plug, centre positive](https://www.parts-express.com/12-VDC-5A-Switching-Power-Supply-with-2.5-x-5.5mm-Plug-120-056) | $19.98 | snippet | feeds the amplifier board |
| Jumper leads | Adafruit [female-female](https://www.adafruit.com/product/1951) and [female-male](https://www.adafruit.com/product/1953), 20 each | $3.90 | page | the wiring; no soldering |
| USB cable | [USB-A to USB-C, with data wires](https://www.adafruit.com/product/4474) | $4.95 | page | loads the firmware and carries the console |
| Resistors | [4.7 kohm, 25 pack](https://www.adafruit.com/product/2783) | $0.75 | page | only if the amplifier does not answer (below) |
| **Total** | | **$87.59** | | |
| Multimeter, if there is none | [AstroAI AM33D](https://app.astroai.com/products/astroai-am33d-digital-multimeter-2000-counts-with-dc-ac-voltmeter-and-ohm-volt-amp-meter-measures-voltage-current-resistance-tests-live-wire-continuity), or any other | $18.99 | snippet | **needed**: two checks below protect the boards |

Also needed: a passive speaker of 4 to 8 ohms with its wire, an Ethernet cable, and a Linux
computer (x86-64) on the same network.

**Before paying:**

1. **Order the amplifier board first, and look at its shipping.** It ships from Poland. Neither
   shop's page shows a US shipping price, and Tindie showed no US rate at all. If shipping is out
   of proportion, buy nothing else yet: every other part is chosen around this board.
2. **The controller board must say N16R8 or N8R8** (the R8 is memory the firmware needs) and have
   its pins soldered. A pack of three on Amazon was $18.99 in October; its pins may be loose.
3. **The network module's pins** are not stated to be soldered. Ask, or choose another W5500
   module that shows soldered pins and has INT and RST.

## Get the files

From the newest [chorus release](https://github.com/NSchatz/chorus/releases) after v0.2.0:

- `chorus-server-v<ver>-x86_64-unknown-linux-musl`
- `chorus-endpoint-devkitc-s3-louderhat-wired-v<ver>.tar.gz` (v0.2.0 has none)

and [uv](https://docs.astral.sh/uv/), which runs the two small tools below without installing them.

```
mkdir -p endpoint && tar -xzf chorus-endpoint-devkitc-s3-louderhat-wired-v*.tar.gz -C endpoint
chmod +x chorus-server-v*-x86_64-unknown-linux-musl
```

## 1. Check the amplifier board alone, with the meter

Nothing is connected to it yet but, in the third check, its supply.

1. **Polarity and position, unpowered.** No page read states the jack's polarity. With the meter on
   continuity, hold one probe on the part of the board's power jack that meets the **outside** of
   the plug, and touch the four corner pins of the 40-pin header in turn. Exactly one must beep
   steadily (a short chirp does not count): it is pin 39 (GND). If the jack's **centre** pin beeps with a corner instead, or nothing does, stop:
   this supply is not known to be safe for the board.
2. **Count the pins.** The header has two rows of 20. Pin 39's row holds the odd numbers: 1 is at
   the row's other end. The even numbers are across from them: 2 across from 1, 40 across from 39.
   Mark pin 1.
3. **5 V and 3.3 V, powered.** Plug the 12 V supply in. Against pin 39, pin 2 must read about 5 V;
   if it does not, unplug it and stop. Then measure pin 1, beside it, without
   letting the probe touch both, and write it down. About 3.3 V: leave
   pin 1 unconnected. About 0 V: step 4 has one more lead. Anything else: stop.

Unplug the supply.

## 2. Load the firmware

The controller board alone, on USB. If it has two USB ports, use the one marked **UART** or
**COM**: the console answers only there. The port appears as `/dev/ttyACM0` or `/dev/ttyUSB0`
(`ls /dev/ttyACM* /dev/ttyUSB*`); use that name for `PORT`. "Permission denied" means the account
is not in the group that owns it (`uucp` on Arch, `dialout` on Debian).

```
uvx esptool --chip esp32s3 --port PORT flash-id
(cd endpoint && uvx esptool --chip esp32s3 --port PORT write-flash "@flash_args")
```

The first command only reads: it must name an ESP32-S3, 8 MB of PSRAM, and 8 MB of flash or more.
Never run `espefuse`.

Watch it start (leave with `Ctrl+]`; press the board's reset button to see it from the top):

```
uvx --from pyserial pyserial-miniterm PORT 115200
```

It names the board profile `devkitc-s3-louderhat-wired`, then says the amplifier did not answer.
That is right: there is none yet. Unplug the USB cable.

## 3. Wire the network module (female-female leads)

| Network module | Controller board |
|---|---|
| 3V3 (either) | 3V3 |
| GND | GND |
| MOSI | 11 |
| MISO | 13 |
| SCLK | 12 |
| SCNn (chip select) | 10 |
| INTn | 6 |
| RSTn | 5 |

Go by the names printed on the module. Plug in its Ethernet cable.

## 4. Wire the amplifier board (female-male leads)

| Amplifier header pin | Controller board |
|---|---|
| 6 (GND) | GND |
| 12 (bit clock) | 14 |
| 35 (word select) | 15 |
| 40 (data) | 16 |
| 3 (I2C data) | 8 |
| 5 (I2C clock) | 9 |
| 7 (power-down) | 17 |
| 1 (3.3 V) | 3V3, **only** if it read about 0 V in step 1 |

Pins 2 and 4 (5 V) stay empty. The shops' pages print one pin number for both word select and
data; the pins here are from the maker's README (`docs/bench-packet.md`, S7).

The speaker's two wires go to the two terminals of **one** channel, plus and minus. Never join a
speaker wire to GND or to the other channel: both terminals of a channel carry the signal.

## 5. Start the server and point the speaker at it

On the computer (its address: `ip -4 addr`; a firewall must let TCP port 4010 in):

```
mkdir -p -m 700 ~/.local/state/chorus-bench/identity
./chorus-server-v*-x86_64-unknown-linux-musl --listen 0.0.0.0:4010 --source tone --serve-forever \
    --identity-dir ~/.local/state/chorus-bench/identity \
    --allow-non-realtime --allow-unlocked-memory
```

Keep that directory, and never use `--ephemeral-identity` with a real speaker: the speaker
remembers the server's key and refuses a server that comes back with another. (To make it forget,
`uvx esptool --port PORT erase-flash`, load the firmware again, and empty the directory.)

Power the amplifier board **first**, then plug in USB, so the amplifier is awake when the
controller looks for it: the amplifier and the network module are looked for once, at start. Open
the console again (step 2). With both found, the start-up text ends with one line on the memory
that is left, like this one (the numbers are worked out from the image, no board has printed them
yet; anything from 50000 to 90000 free is as expected):

```
I (4310) chorus-memory: everything is started: internal RAM free 70000 bytes, largest block 31000, lowest so far 70000; external RAM free 8000000 bytes
```

Copy that line down whatever it says. Then type, with the computer's address:

```
server ADDRESS:4010
```

It answers `server set=...`, and within seconds a **quiet, steady tone** comes out of the speaker.
That is the first sound. `status` then shows `amp=ok` and `audio=running`.

## 6. Play a song

Stop the server with `Ctrl+C`, turn any music file into plain samples, quietly the first time, and
start the same command with `--source song.pcm` in place of `--source tone`:

```
ffmpeg -i SONG -filter:a volume=0.2 -f s16le -ar 48000 -ac 2 song.pcm
```

The song plays once; start the server again to hear it again. Raise `volume` in small steps. The
speaker finds the server again by itself.

## If it stays silent

After any change to the wiring: unplug both, wire, 12 V on, USB in (or the reset button), then type
`server ADDRESS:4010` again.

| What the console says | Look at |
|---|---|
| nothing at all | the other USB port; a cable without data wires |
| `status` still answers `error status reason=no-telemetry` a minute after the start | the amplifier or the network module was not found at start. Press reset and read the start-up text: it names which |
| `chorus-memory` says that it is less internal RAM than this firmware keeps free, or any line says `no internal RAM` or `no external RAM` | not the wiring: the firmware. Keep the whole start-up text |
| `amplifier-did-not-answer`, or any other `amplifier-` text, at the start | 12 V on **before** USB? The leads on pins 3, 5, 6 and 7; pin 1's 3.3 V. Then the resistors: one from 3V3 to pin 3's lead, one from 3V3 to pin 5's (a Raspberry Pi has these built in, the controller board only weak ones); a small breadboard joins them |
| the network module is named | step 3's wiring, then the Ethernet cable |
| `status` shows `link=down` or `connecting` | the address, the firewall, the Ethernet cable: `link` is the connection to the server |
| `server-key-changed` | the server's identity directory changed, or the speaker met another chorus server first; make it forget (above), then press reset |
| `audio=running`, no sound | the speaker's two wires are on one channel; pins 12, 35 and 40; any amplifier fault in the console's text (`status` keeps saying `amp=ok`) |

The speaker also looks for a chorus server by itself. Have no other one running on the network.

Smoke, heat or a smell: pull the 12 V supply first, then USB.

## Afterwards

Say what happened, with the console's text (leave out any line with a `MAC:`). The unattended
version with ten server restarts is `tools/embedded5-bringup-run.sh` (`docs/bench-packet.md`,
S7.3). It takes the server's identity from the same directory, so the speaker accepts it.

The next step, music from phones and Spotify into this speaker's room, is `docs/room-one.md`.
