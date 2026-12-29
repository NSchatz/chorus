# JSON strings, the resampler, the wake word's sums and the app's repaints: cost before and after

Date: 2026-12-29
Source: host
Build measured: `9a850a27b9363eb4bad4e4834466655e67d8ca88`
Build note: "before" is the commit above, a commit of `main`. "After" for the Rust
crates is that commit with this report's changes to `crates/control/src/json.rs`,
`crates/decode/src/resample.rs` and `crates/wakeword/src/interp.rs`, and with changes to
`crates/dsp` that none of these rows call. "After" for the app is that commit with `web/src/keep.js`
and its callers, without the fix to `web/src/api.js`. Neither had a commit of its own in this
history.
Timing evidence: none. These are processor times and counts on a shared x86-64 development host.
Nothing here says when a sample reaches a speaker, and only a `hardware` report is timing evidence
(BRIEF.md section 3.1 rule 3).

## How

The crates were called directly, one thread, thread processor time, the two builds taking turns.
Every figure is a median (lowest to highest). The machine was busy (load near 60 on 40 processors,
Intel Xeon E5-2680 v4, 4 of them for these runs), so where the ranges overlap the ratio is a
direction and not a figure. rustc 1.98.1, the release profile.

## The Rust crates

| work | before | after | ratio of medians |
|---|---|---|---|
| read a state of 4 rooms, 2.5 kB, us | 247 (147 to 252) | 37 (28 to 49) | 6.7 |
| read a state of 16 rooms, 10 kB, us | 2,172 (1,325 to 2,450) | 194 (152 to 210) | 11.2 |
| read a state of 64 rooms, 40 kB, us | 29,904 (18,315 to 36,492) | 846 (760 to 961) | 35 |
| resample 44.1 to 48 kHz, stereo, us per second of audio | 32,920 (24,327 to 36,663) | 11,096 (8,657 to 15,222) | 3.0 |
| resample 96 to 48 kHz, stereo | 67,310 (56,513 to 70,538) | 25,728 (15,122 to 27,917) | 2.6 |
| resample 44.1 to 48 kHz, mono | 17,614 (13,287 to 19,752) | 10,186 (7,433 to 11,211) | 1.7 |
| resample 44.1 to 48 kHz, six channels | 93,923 (64,046 to 104,781) | 24,057 (16,418 to 25,633) | 3.9 |
| wake word on speech, us per second of audio | 4,720 (3,785 to 6,716) | 2,389 (1,820 to 3,461) | 2.0 |
| wake word on music | 4,541 (3,381 to 6,569) | 2,348 (1,819 to 3,474) | 1.9, ranges overlap |

The states and the resampler's signals are synthetic; the speech and music are
`fixtures/wakeword`. Every output was the same bytes before and after.

Reading a string checked the rest of the whole document as UTF-8 for each of its characters, so the
cost grew with the square of the document. It is copied in runs now, and grows with its length.

## The app

Counted in the unit tests' simulated DOM: how many elements paint for one change of a room's
volume, and the processor time per state message, 6 rounds.

| rooms | paints before | paints after | ms before | ms after |
|---|---|---|---|---|
| 4 | 12 | 4 | 0.79 (0.77 to 0.98) | 0.61 (0.53 to 0.63) |
| 8 | 21 | 4 | 1.48 (1.41 to 1.79) | 1.23 (0.96 to 1.36) |
| 16 | 39 | 4 | not timed | not timed |
| 32 | 75 | 4 | 8.43 (7.19 to 9.61) | 3.43 (2.46 to 3.94) |

At 4 and 8 rooms the difference is smaller than this host settles. A simulated DOM has no layout
and no paint, so a browser's own figures are not here.
