# The Rust sound chain in silence after music: processor cost before and after

Date: 2026-12-29
Source: host
Build measured: `9a850a27b9363eb4bad4e4834466655e67d8ca88`
Build note: "before" is the commit above, a commit of `main`. "After" is that commit with the change
of ADR 0347 as it was first written: a look for a finished decay once per block of 240 frames, and a
limit of 1e-20. The change as committed looks every 256 frames for 1e-30 and was not measured again.
Timing evidence: none. These are processor times on a shared x86-64 development host. Nothing here
says when a sample reaches a speaker, and only a `hardware` report is timing evidence (BRIEF.md
section 3.1 rule 3).

## What was measured

`crates/dsp`'s chain called directly, one thread, blocks of 240 frames at 48 kHz: one second of
synthetic music, 20 seconds of zeros, then the measurement. Thread processor time in microseconds
per second of audio, median (lowest to highest), the two builds taking turns. The machine was busy
(load near 60 on 40 processors, Intel Xeon E5-2680 v4, 4 of them for these runs). rustc 1.98.1, the
release profile. The chain is stereo, with no crossover or subwoofer. "Everything on" is 8 EQ bands,
bass +3 dB, treble -2 dB and loudness; the other rows have the one setting they name.

| settings, in silence | before | after | ratio of medians |
|---|---|---|---|
| everything on | 331,619 (315,227 to 364,395) | 15,755 (14,550 to 17,265) | 21 |
| loudness | 60,013 (58,670 to 64,105) | 11,147 (8,793 to 11,940) | 5.4 |
| bass +3 dB | 32,834 (30,538 to 35,056) | 11,053 (10,719 to 11,795) | 3.0 |
| flat (no filter runs) | 10,893 (10,551 to 11,247) | 11,342 (10,480 to 11,830) | ranges overlap |
| everything on, while music plays | 15,609 (14,268 to 16,210) | 15,923 (13,626 to 17,273) | ranges overlap |

## That it is the subnormal numbers

- With everything on, all 48 states (12 filters for each of two channels, two states each) are normal
  numbers one second after the music, all are subnormal at two seconds, and all still are at twenty.
- The unchanged code, with the processor told to read subnormals as zero or to write them as zero
  (either is enough), takes 15,500 to 15,700 on the first row. Settings with no subnormal state do
  not change by it.

ARM was not measured, and neither was the ESP32-S3: nothing here is a claim about either.
