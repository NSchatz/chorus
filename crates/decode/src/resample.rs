//! Sample rate conversion: a windowed-sinc polyphase resampler.
//!
//! The method is bandlimited interpolation as Julius O. Smith describes it in
//! "Digital Audio Resampling Home Page"
//! (<https://ccrma.stanford.edu/~jos/resample/>, the pages "Theory of Ideal
//! Bandlimited Interpolation" and "Implementation", read 2026-10-03): an output
//! sample at time `t` is the sum over input samples `x[n]` of `x[n] h(t - n)`,
//! where `h` is the ideal lowpass (a sinc) cut to finite length by a Kaiser
//! window; when the rate goes down the same filter is stretched so that its
//! cutoff follows the lower of the two rates (Smith: "the lowpass cutoff must
//! be placed below half the new lower sampling rate", and the kernel becomes
//! `min{1, Fs'/Fs} sinc(min{Fs, Fs'} t)`). The Kaiser window and its Bessel
//! series are as Smith's "Spectral Audio Signal Processing" gives them, "Kaiser
//! Window" (<https://ccrma.stanford.edu/~jos/sasp/Kaiser_Window.html>, read
//! 2026-10-03). The two design estimates used to pick the window's shape and
//! the transition width (`beta = 0.1102 (A - 8.7)` and
//! `width = (A - 7.95) / (14.36 taps)`) are Kaiser's empirical formulas,
//! `ASSUMED` from memory and not re-read; nothing rests on them, because the
//! result is measured: the tests in `tests/resampler_quality.rs` and
//! `docs/measurements/resampler-quality.md` hold the figures.
//!
//! The rates chorus meets are in rational ratios, so the filter is stored as
//! one row of taps per output phase (a polyphase filter): for 44.1 to 48 kHz
//! there are 160 phases. A ratio with more than [`MAX_EXACT_PHASES`] phases
//! uses that many rows and interpolates linearly between neighbouring rows,
//! Smith's table-with-interpolation form.
//!
//! No clock is read here: time is counted in frames.

/// Zero crossings of the sinc kept on each side, in samples of the lower rate.
const ZERO_CROSSINGS: usize = 96;
/// The stopband attenuation the Kaiser window is designed for, in dB.
const DESIGN_ATTENUATION_DB: f64 = 110.0;
/// A ratio with more output phases than this interpolates between rows.
const MAX_EXACT_PHASES: u64 = 1024;

/// A resampler for one stream of interleaved frames.
///
/// The output is aligned with the input: output frame `k` is the input at time
/// `k * from / to` frames, and `n` input frames give exactly
/// `ceil(n * to / from)` output frames once [`Resampler::flush`] has run. So
/// nothing needs trimming, and a track's length after resampling is known
/// before it is decoded.
pub struct Resampler {
    channels: usize,
    /// Output phases per input frame (`to / gcd`).
    l: u64,
    /// Phase steps per output frame (`from / gcd`).
    m: u64,
    /// Taps on each side of the centre, in input frames.
    half: usize,
    /// Rows in `table`, not counting the one extra row at phase 1.
    rows: usize,
    /// `rows + 1` rows of `2 * half` taps.
    table: Vec<f32>,
    /// Input frames not yet consumed. Frame `start` is input frame
    /// `position - half + 1`; before the first input that is silence.
    buf: Vec<f64>,
    /// The interpolated taps of the output in the making.
    between: Vec<f64>,
    start: usize,
    /// The phase of the next output, in `1/l` of an input frame.
    frac: u64,
    /// The input frame the next output falls in.
    position: u64,
    /// Input frames taken since the start or the last flush.
    taken: u64,
    passthrough: bool,
    to: u32,
    from: u32,
}

impl Resampler {
    /// The lowest rate, on either side, the resampler is built and measured for.
    pub const MIN_RATE: u32 = 8_000;
    /// The highest rate, on either side.
    pub const MAX_RATE: u32 = 192_000;

    /// A resampler from `from` Hz to `to` Hz for `channels` interleaved
    /// channels.
    ///
    /// # Panics
    ///
    /// When a rate is outside [`Resampler::MIN_RATE`]`..=`[`Resampler::MAX_RATE`]
    /// or `channels` is zero: the caller checks a rate it read from a file
    /// before it asks for a resampler.
    pub fn new(from: u32, to: u32, channels: u16) -> Resampler {
        let range = Self::MIN_RATE..=Self::MAX_RATE;
        assert!(
            range.contains(&from) && range.contains(&to),
            "resampler rates must be within 8000..=192000 Hz, got {from} to {to}"
        );
        assert!(channels > 0, "a resampler needs at least one channel");
        let g = gcd(u64::from(from), u64::from(to));
        let l = u64::from(to) / g;
        let m = u64::from(from) / g;
        let ratio = f64::from(to) / f64::from(from);
        let low = ratio.min(1.0);
        let half = (ZERO_CROSSINGS as f64 / low).ceil() as usize;
        let taps = 2 * half;
        let rows = l.min(MAX_EXACT_PHASES) as usize;
        let passthrough = from == to;
        let mut table = Vec::new();
        if !passthrough {
            // Kaiser's design: the shape for the wanted attenuation, and the
            // transition width this length buys, in cycles per input frame.
            let beta = 0.1102 * (DESIGN_ATTENUATION_DB - 8.7);
            let transition = (DESIGN_ATTENUATION_DB - 7.95) / (14.36 * taps as f64);
            // The stopband starts at the lower rate's Nyquist frequency, so
            // nothing above it folds back; the passband ends one transition
            // width below.
            let cutoff = 0.5 * low - transition / 2.0;
            let i0_beta = bessel_i0(beta);
            table.reserve((rows + 1) * taps);
            for row in 0..=rows {
                let phase = row as f64 / rows as f64;
                let at = table.len();
                let mut sum = 0.0f64;
                for j in 0..taps {
                    // The distance from the output instant to input frame j of the window.
                    let t = phase + (half as f64 - 1.0) - j as f64;
                    let x = t / half as f64;
                    let h = if x.abs() >= 1.0 {
                        0.0
                    } else {
                        let window = bessel_i0(beta * (1.0 - x * x).sqrt()) / i0_beta;
                        2.0 * cutoff * sinc(2.0 * cutoff * t) * window
                    };
                    sum += h;
                    table.push(h as f32);
                }
                // Unity gain at 0 Hz in every phase.
                for h in &mut table[at..] {
                    *h = (f64::from(*h) / sum) as f32;
                }
            }
        }
        let channels = usize::from(channels);
        let mut resampler = Resampler {
            channels,
            l,
            m,
            half,
            rows,
            table,
            buf: Vec::new(),
            between: Vec::with_capacity(taps),
            start: 0,
            frac: 0,
            position: 0,
            taken: 0,
            passthrough,
            to,
            from,
        };
        resampler.reset();
        resampler
    }

    fn reset(&mut self) {
        self.buf.clear();
        // The frames before the first input are silence.
        self.buf.resize((self.half - 1) * self.channels, 0.0);
        self.start = 0;
        self.frac = 0;
        self.position = 0;
        self.taken = 0;
    }

    /// Takes `input` (whole interleaved frames; a trailing partial frame is
    /// ignored) and appends to `out` every output frame it now has the input
    /// for. The last [`Resampler::delay_frames`] of output wait for more input
    /// or for [`Resampler::flush`].
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let whole = input.len() / self.channels * self.channels;
        let input = &input[..whole];
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        self.buf.extend(input.iter().map(|x| f64::from(*x)));
        self.taken += (whole / self.channels) as u64;
        self.run(out, u64::MAX);
    }

    /// Appends the output frames still owed for the input taken so far, as if
    /// silence followed, and starts over: the next input is a new stream.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        if self.passthrough {
            return;
        }
        let silence = self.buf.len() + self.half * self.channels;
        self.buf.resize(silence, 0.0);
        self.run(out, self.taken);
        self.reset();
    }

    /// How many output frames lag the input: [`Resampler::process`] has
    /// emitted every output frame except about this many, which need input not
    /// yet given. It is a latency only; the output is not shifted in time.
    pub fn delay_frames(&self) -> usize {
        if self.passthrough {
            return 0;
        }
        (self.half as u64 * u64::from(self.to)).div_ceil(u64::from(self.from)) as usize
    }

    /// Emits outputs while their whole window is buffered and they fall in an
    /// input frame before `end`.
    fn run(&mut self, out: &mut Vec<f32>, end: u64) {
        match self.channels {
            1 => self.run_of::<1>(out, end),
            2 => self.run_of::<2>(out, end),
            6 => self.run_of::<6>(out, end),
            8 => self.run_of::<8>(out, end),
            _ => self.run_any(out, end),
        }
        // Forget the input no output needs any more.
        let consumed = self.start.min(self.buf.len() / self.channels);
        self.buf.drain(..consumed * self.channels);
        self.start -= consumed;
    }

    /// The next output's window (its first frame) and phase, and the step past
    /// it; `None` when its whole window is not buffered yet or it falls in an
    /// input frame at or after `end`.
    fn next(&mut self, end: u64) -> Option<(usize, u64)> {
        if self.position >= end || self.buf.len() / self.channels - self.start < 2 * self.half {
            return None;
        }
        let at = (self.start, self.frac);
        self.frac += self.m;
        let advance = self.frac / self.l;
        self.frac %= self.l;
        self.position += advance;
        self.start += advance as usize;
        Some(at)
    }

    /// Between two stored phases: the taps interpolated linearly.
    fn between(&self, frac: u64) -> impl Iterator<Item = f64> + '_ {
        let taps = 2 * self.half;
        let scaled = frac * self.rows as u64;
        let index = (scaled / self.l) as usize;
        let weight = (scaled % self.l) as f64 / self.l as f64;
        let lower = &self.table[index * taps..][..taps];
        let upper = &self.table[(index + 1) * taps..][..taps];
        lower
            .iter()
            .zip(upper)
            .map(move |(a, b)| f64::from(*a) + weight * (f64::from(*b) - f64::from(*a)))
    }

    /// [`Resampler::run`] for the channel counts a house plays. A sum of
    /// floats cannot be reordered without changing its last bits, so each
    /// stays in tap order; what goes side by side is whole sums, a frame's
    /// channels and, at an exact ratio, four outputs.
    fn run_of<const C: usize>(&mut self, out: &mut Vec<f32>, end: u64) {
        let taps = 2 * self.half;
        let exact = self.rows as u64 == self.l;
        let mut between = std::mem::take(&mut self.between);
        while let Some(first) = self.next(end) {
            let mut at = [first; 4];
            let mut n = 1;
            while exact && n < at.len() {
                match self.next(end) {
                    Some(next) => at[n] = next,
                    None => break,
                }
                n += 1;
            }
            let window = |start: usize| self.buf[start * C..(start + taps) * C].as_chunks().0;
            let row = |frac: u64| &self.table[frac as usize * taps..][..taps];
            if n == at.len() {
                let sums = four::<C>(at.map(|(s, _)| window(s)), at.map(|(_, f)| row(f)));
                out.extend(sums.as_flattened().iter().map(|x| *x as f32));
            } else if exact {
                for (start, frac) in &at[..n] {
                    out.extend(one::<C, _>(window(*start), row(*frac)).map(|x| x as f32));
                }
            } else {
                between.clear();
                between.extend(self.between(first.1));
                out.extend(one::<C, _>(window(first.0), &between).map(|x| x as f32));
            }
        }
        self.between = between;
    }

    /// [`Resampler::run`] for any other channel count.
    fn run_any(&mut self, out: &mut Vec<f32>, end: u64) {
        let ch = self.channels;
        let taps = 2 * self.half;
        let exact = self.rows as u64 == self.l;
        let mut row = std::mem::take(&mut self.between);
        while let Some((start, frac)) = self.next(end) {
            row.clear();
            if exact {
                let stored = &self.table[frac as usize * taps..][..taps];
                row.extend(stored.iter().map(|h| f64::from(*h)));
            } else {
                row.extend(self.between(frac));
            }
            let window = &self.buf[start * ch..(start + taps) * ch];
            for c in 0..ch {
                let mut acc = 0.0f64;
                for (frame, h) in window.chunks_exact(ch).zip(&row) {
                    acc += frame[c] * h;
                }
                out.push(acc as f32);
            }
        }
        self.between = row;
    }
}

/// One tap added to a frame's sums.
#[inline(always)]
fn add<const C: usize>(mut acc: [f64; C], frame: &[f64; C], h: f64) -> [f64; C] {
    for (acc, x) in acc.iter_mut().zip(frame) {
        *acc += x * h;
    }
    acc
}

/// The windowed sums of one output frame.
fn one<const C: usize, H: Copy + Into<f64>>(window: &[[f64; C]], row: &[H]) -> [f64; C] {
    window
        .iter()
        .zip(row)
        .fold([0.0; C], |acc, (frame, h)| add(acc, frame, (*h).into()))
}

/// The windowed sums of four output frames, each over its own window and row,
/// all of one length.
fn four<const C: usize>(window: [&[[f64; C]]; 4], row: [&[f32]; 4]) -> [[f64; C]; 4] {
    let taps = row[0].len();
    let [w0, w1, w2, w3] = window.map(|w| &w[..taps]);
    let [r0, r1, r2, r3] = row.map(|r| &r[..taps]);
    let [mut a, mut b, mut c, mut d] = [[0.0; C]; 4];
    for t in 0..taps {
        a = add(a, &w0[t], f64::from(r0[t]));
        b = add(b, &w1[t], f64::from(r1[t]));
        c = add(c, &w2[t], f64::from(r2[t]));
        d = add(d, &w3[t], f64::from(r3[t]));
    }
    [a, b, c, d]
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// The zeroth-order modified Bessel function of the first kind, by its power
/// series: the sum over k of ((x/2)^k / k!)^2.
fn bessel_i0(x: f64) -> f64 {
    let half = x / 2.0;
    let mut term = 1.0f64;
    let mut sum = 1.0f64;
    for k in 1..200 {
        term *= half / k as f64;
        let add = term * term;
        sum += add;
        if add < sum * 1e-18 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, frames: usize, channels: usize) -> Vec<f32> {
        let mut v = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            let s = (2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin() * 0.5;
            for c in 0..channels {
                v.push(if c % 2 == 0 { s as f32 } else { -s as f32 });
            }
        }
        v
    }

    #[test]
    fn bessel_i0_matches_known_values() {
        // I0(0) = 1; I0(1) = 1.2660658777520084 (Abramowitz and Stegun table 9.8, ASSUMED from
        // memory; the series itself is the definition and converges to it).
        assert!((bessel_i0(0.0) - 1.0).abs() < 1e-15);
        assert!((bessel_i0(1.0) - 1.266_065_877_752_008_4).abs() < 1e-12);
    }

    #[test]
    fn the_output_length_is_exact_for_every_chunking() {
        for (from, to) in [
            (44_100, 48_000),
            (96_000, 48_000),
            (48_000, 44_100),
            (8_000, 48_000),
            (44_100, 47_999),
        ] {
            for frames in [1usize, 441, 1000, 4410] {
                let input = tone(from, 440.0, frames, 2);
                let mut whole = Vec::new();
                let mut r = Resampler::new(from, to, 2);
                r.process(&input, &mut whole);
                r.flush(&mut whole);
                let want = (frames as u64 * u64::from(to)).div_ceil(u64::from(from)) as usize;
                assert_eq!(whole.len() / 2, want, "{from} to {to}, {frames} frames");
                // In chunks of 7 frames: the same samples, bit for bit.
                let mut chunked = Vec::new();
                for chunk in input.chunks(14) {
                    r.process(chunk, &mut chunked);
                }
                r.flush(&mut chunked);
                assert_eq!(chunked, whole, "{from} to {to}, {frames} frames, chunked");
            }
        }
    }

    /// Several outputs and all of a frame's channels are summed side by side.
    /// Each stays the sum of its own window in tap order: here it is worked
    /// out that way, one output and one channel at a time, and the bits are
    /// the same, for the channel counts with a loop of their own and others.
    #[test]
    fn every_output_is_its_own_window_summed_in_order() {
        for (from, to) in [
            (44_100, 48_000),
            (96_000, 48_000),
            (48_000, 44_100),
            (44_100, 47_999),
        ] {
            for channels in [1usize, 2, 3, 6, 8] {
                let frames = 700;
                let mut seed = 1u32;
                let input: Vec<f32> = (0..frames * channels)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        seed as i32 as f32 / 2_147_483_648.0
                    })
                    .collect();
                let mut r = Resampler::new(from, to, channels as u16);
                let mut got = Vec::new();
                for chunk in input.chunks(97 * channels) {
                    r.process(chunk, &mut got);
                }
                r.flush(&mut got);

                let taps = 2 * r.half;
                let mut want = Vec::new();
                for k in 0.. {
                    let (position, phase) = (k * r.m / r.l, k * r.m % r.l);
                    if position >= frames as u64 {
                        break;
                    }
                    let scaled = phase * r.rows as u64;
                    let row = (scaled / r.l) as usize * taps;
                    let weight = (scaled % r.l) as f64 / r.l as f64;
                    for c in 0..channels {
                        let mut acc = 0.0f64;
                        for j in 0..taps {
                            // Outside the input there is silence.
                            let x = (position as usize + j + 1)
                                .checked_sub(r.half)
                                .and_then(|frame| input.get(frame * channels + c))
                                .map_or(0.0, |x| f64::from(*x));
                            let lower = f64::from(r.table[row + j]);
                            let upper = f64::from(r.table[row + taps + j]);
                            acc += x * (lower + weight * (upper - lower));
                        }
                        want.push(acc as f32);
                    }
                }
                assert_eq!(got.len(), want.len(), "{from} to {to}, {channels} channels");
                for (i, (got, want)) in got.iter().zip(&want).enumerate() {
                    assert_eq!(
                        got.to_bits(),
                        want.to_bits(),
                        "{from} to {to}, {channels} channels, sample {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn process_holds_back_no_more_than_the_stated_delay() {
        let mut r = Resampler::new(44_100, 48_000, 1);
        let mut out = Vec::new();
        r.process(&tone(44_100, 1000.0, 4410, 1), &mut out);
        let total = 4800;
        assert!(
            out.len() <= total && total - out.len() <= r.delay_frames() + 1,
            "{} of {total}",
            out.len()
        );
    }

    #[test]
    fn equal_rates_pass_through_untouched() {
        let mut r = Resampler::new(48_000, 48_000, 2);
        let input = tone(48_000, 997.0, 100, 2);
        let mut out = Vec::new();
        r.process(&input, &mut out);
        r.flush(&mut out);
        assert_eq!(out, input);
        assert_eq!(r.delay_frames(), 0);
    }

    #[test]
    fn channels_stay_separate() {
        let mut r = Resampler::new(48_000, 44_100, 2);
        let mut input = Vec::new();
        for i in 0..4800 {
            input.push(
                (2.0 * std::f64::consts::PI * 1000.0 * f64::from(i) / 48_000.0).sin() as f32 * 0.5,
            );
            input.push(0.0);
        }
        let mut out = Vec::new();
        r.process(&input, &mut out);
        r.flush(&mut out);
        assert!(out.as_chunks::<2>().0.iter().all(|f| f[1] == 0.0));
        assert!(out.as_chunks::<2>().0.iter().any(|f| f[0].abs() > 0.4));
    }

    #[test]
    #[should_panic(expected = "resampler rates must be within")]
    fn a_rate_outside_the_range_is_refused_loudly() {
        let _ = Resampler::new(4_000, 48_000, 2);
    }
}
