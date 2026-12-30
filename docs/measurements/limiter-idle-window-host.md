# The limiter without a search of an idle window: processor cost before and after

Date: 2026-12-29
Source: host
Build measured: `9a850a27b9363eb4bad4e4834466655e67d8ca88`
Build note: "before" is the commit above, a commit of `main`. "After" is that commit with this
report's own change to `crates/dsp/src/limiter.rs`, `firmware/src/dsp.c` and
`firmware/include/chorus/dsp.h` and nothing else; it had no commit of its own in this history.
Timing evidence: none. The first table is processor time on a shared x86-64 development host, the
second a count of instructions in an emulator. Neither ran on a speaker, neither says when a sample
reaches one, and only a `hardware` report is timing evidence (BRIEF.md section 3.1 rule 3).

## What changed

The limiter keeps one required gain per frame of its look-ahead (97 at 48 kHz) and looked at all of
them on every frame. While none is below unity no ramp can pull the gain down, so both cores now
skip the search then. The Rust core also takes the search, when there is one, eight frames at a
time; the C core runs it in two pieces with no wrap to test.

## The Rust chain, on the host

The whole chain of `crates/dsp`, thread processor time in microseconds per second of audio at
48 kHz, blocks of 240 frames, synthetic input. Median (lowest to highest) of rounds in which the two
builds took turns. The machine was busy (load near 60 on 40 processors), so the ranges matter.

```
cpu        Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz, shared; the runs had 4 processors
compiler   rustc 1.98.1, the release profile
```

| signal and settings | before | after | ratio of medians |
|---|---|---|---|
| stereo, flat, never over the ceiling | 11,101 (10,108 to 11,860) | 3,382 (2,728 to 3,642) | 3.28 |
| stereo, 8 EQ bands with bass, treble and loudness, never over the ceiling | 15,609 (14,268 to 16,210) | 8,325 (5,427 to 8,774) | 1.88 |
| stereo, the same with night mode and speech | 19,323 (19,083 to 20,124) | 11,668 (8,201 to 12,172) | 1.66 |
| 5.1 to stereo, 8 EQ bands with bass, treble and loudness | 24,675 (20,973 to 26,263) | 16,810 (10,914 to 17,659) | 1.47 |

## The C core, in the emulator

Instructions per frame of the whole playout path of a wired speaker (16-bit stereo in, 24-bit slots
out, 48 kHz), the C units built with ESP-IDF v6.1's compiler at the image's own `-Og` and run in the
pinned Espressif emulator, counted over 960 frames from its instruction trace.

| settings and signal | before | after |
|---|---|---|
| flat, noise | 2,068.6 | 1,011.6 |
| tone at +10 dB, loud: the limiter reduces all the time | 2,227.5 | 1,783.2 |

A count of instructions is a lower bound on cycles: it holds no cache miss, no flash wait and no
stall. The limiter's own worst case is the second row, a loud room that is always searched. It is
not the dearest path: with every sound setting on, noise took 3,451.6 instructions before this
change, and what it takes after it was not counted alone.

## Same samples

Both cores give the bits they gave before. 27 signals (1, 2 and 6 channels; quiet, loud, exactly at
the ceiling, subnormal, 1e30, infinity, not a number) at 5 look-aheads went through both cores
before and after: one result per case. So did the 618,464 frames that `firmware/tests/test_dsp.c`
sends through a limiter from `fixtures/dsp`. The tests that stay in the repository are
`skipping_an_idle_window_changes_no_bit_of_the_gain` (`crates/dsp/src/limiter.rs`) and
`test_limiter_skips_only_idle_windows` (`firmware/tests/test_dsp.c`): the same signal in both, each
against a limiter that never skips.
