# The ESP32-S3 sound path by run and by width: instructions and bytes, before and after

Date: 2026-12-29
Source: host
Build measured: `9a850a27b9363eb4bad4e4834466655e67d8ca88`
Build note: "before" is the commit above, a commit of `main`. "After" is that commit with the
limiter's change (`limiter-idle-window-host.md`) and this report's own: `firmware/src/dsp.c`,
`endpoint_dsp.c`, `playout.c` and `volume.c`, and for the sizes the bounds in
`firmware/main/CMakeLists.txt`. It had no commit of its own in this history.
Timing evidence: none. These are counts of instructions in an emulator and sizes of objects. No
speaker ran this, and only a `hardware` report is timing evidence (BRIEF.md section 3.1 rule 3).

## How it was counted

The C units of a wired speaker's playout path (a 20 ms chunk of 16-bit stereo in, four fills of 240
frames out, 24-bit slots, 48 kHz), built with ESP-IDF v6.1's compiler at the image's own `-Og` and
run in the pinned Espressif emulator over 960 frames, one line of its trace per instruction.

## Instructions per frame

| settings and signal | before | after, with the limiter's change |
|---|---|---|
| gain only, no sound chain, noise | 406.7 | 95.7 |
| flat chain, noise | 2,068.6 | 485.9 |
| everything on (loudness, night, speech, tone, 8 EQ bands), noise | 3,451.6 | 1,402.2 |
| everything on, loud | 3,307.0 | 1,322.0 |
| tone at +10 dB, loud: the limiter reduces all the time | 2,227.5 | 1,189.6 |

Each change alone: samples converted by slot width take the flat chain from 2,068.6 to 1,656.7, and
filters run over 32 frames at a time take everything-on from 3,451.6 to 2,871.1.

A count is a lower bound on cycles: it holds no cache miss, no flash wait and no stall. At 48 kHz
the third row is 165.7 million instructions a second before and 67.3 million after, against the
160 million cycles a second of one core at its default clock. That says the settings are worth
timing on a board (`dsp-cost all-on`, `docs/bench-packet.md` S6); it is not a timing.

## Bytes

`chorus_endpoint_dsp_t`, compiled for the ESP32-S3: 76,024 bytes with the library's bounds and
47,392 with the image's (2 outputs, a 192-frame look-ahead). The image keeps one, in internal RAM.

## Same samples

The written slots hash the same before and after over 480,000 frames of each of 5 settings with 2
signals, two of them with the limiter reducing in every chunk.
