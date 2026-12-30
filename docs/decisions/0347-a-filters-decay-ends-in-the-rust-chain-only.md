# 0347: the Rust sound chain ends a filter's decay at 1e-30, and the C chain does not; the shared fixtures hold the two to each other down to 1e-12

- Status: accepted, 2026-12-29
- Decided by: the owner, who was asked and accepted this as an exception to conventions rule 9,
  over giving the C chain the same step
- Recorded by: the pull request that adds it
- Implemented in: `crates/dsp/src/chain.rs` (`Chain::settle`, `SETTLE_EVERY`),
  `crates/dsp/src/biquad.rs` (`SETTLED`), `crossover.rs`, `compressor.rs`;
  `fixtures/dsp/chain-silence-after-music.txt`, from `tools/dsp-fixtures/generate.py`
- Measured in: `docs/measurements/dsp-chain-in-silence-host.md`

## Context

A recursive filter that is given silence after music decays towards zero and never gets there. In
`f32` its state shrinks into the subnormal numbers (below 1.2e-38) and stays at one of them for good,
because each step rounds back to where it was. On the x86-64 host that was measured every operation
on such a number takes a slow path: a chain with 8 EQ bands, bass, treble and loudness costs
more than twenty times as much in silence as with music, from about two seconds after the music
until the next sound. A Linux speaker on that kind of processor therefore works hardest when its
room is silent.

The firmware's chain has the same states. The ESP32-S3's processor family handles subnormals in
hardware, by its vendor's instruction set summary, and no slow path is documented for it. Ending the
decay there would cost instructions on every block (1 to 2.5 % of the path, counted in the
emulator) for a gain nobody has shown.

ADR 0082 says both cores run the same operations in the same order, and conventions rule 9 says a
behaviour change changes a fixture and never a constant in one language only. This change adds a
constant to the Rust core only. The owner accepted that exception for this one step; the rule stands
for everything else.

## Decision

1. **The Rust chain looks every 256 frames for a decay that is over.** A filter whose two states are
   both under 1e-30 is set to zero, and so is the night compressor's smoothed gain (in dB). 1e-30 is
   600 dB below full scale and still a normal `f32`. ASSUMED. The first version said 1e-20, and
   that can move a 24-bit sample: with eight 20 Hz filters in a row at 352.8 kHz and above the
   first is over while the last still plays (up to 2e-6 apart at 384 kHz and Q 10).
2. **The frames are counted over the stream, not per call**, so the output does not depend on the
   block size. The shared fixtures' readers hold that bit for bit, and a version that looked once per
   call failed it.
3. **The C chain stays as it is.** The two chains are the same operations until a state falls under
   1e-30. What they play after that was compared as the Rust chain against itself without this step:
   within 1e-12, and the same 24-bit samples, for four kinds of speaker at 48 kHz and for eight
   20 Hz filters at 96 to 384 kHz. That is a set of cases, the hardest found, and not a proof.
4. **The difference has a fixture.** `chain-silence-after-music.txt` runs half a second of music and
   half a second of silence through room EQ, tone, loudness, speech and night, and holds both cores
   to silence within 1e-12 at the end. The other fixtures' tolerances (1e-6 for the golden samples)
   need no change and got none.

## Not chosen

- **The same step in the C chain.** It would keep the two identical, and it is written and tested (it
  adds 12 to 15 instructions per frame in the emulator). The owner chose the
  recorded difference instead. If a chip is ever shown to be slow on these numbers, this is the way
  back to one algorithm: point 3 then falls.
- **Telling the processor to treat subnormals as zero.** It has the same effect and needs `unsafe`
  code for every kind of processor, in a crate that forbids it.
- **Adding a tiny constant or noise to the input.** It changes the output of a flat chain, which is
  its input bit for bit.
- **Stopping the chain in silence.** The delay and the limiter would have to be drained and filled
  again, with a way to be wrong at every start.

## What was read

In this repository, on 2026-12-29: ADR 0082, 0085 and 0086, `docs/dsp.md`, `docs/conventions.md`
rules 9 and 11, `crates/dsp`, `firmware/src/dsp.c`. Cadence, "Xtensa ISA Summary for all Xtensa LX
Processors" (2022), section 4.3.11.2, read 2026-12-29 from a third party's copy, because the
vendor's site refused the download: denormalized numbers are "implemented in hardware". It gives no
cycle counts.
