//! The reverb. The rules are 60, 61, 66 and 67 in `mixer/SPEC.md`.
//!
//! The sound goes through two parts:
//!
//! 1. **The spreader** turns one click into thousands of small ones within 50 ms. It is three rounds of the same thing: 16
//!    copies wait for different times, and are then mixed into each other. Nothing goes round in it, so it can't ring.
//! 2. **The room** is a feedback delay network (Jot and Chaigne, 1991): 32 delay lines, whose ends are mixed and go back
//!    into their starts. The mix keeps the energy exactly. Each line then takes away as many dB as its own time asks for,
//!    so all of them die at the same speed, and no note rings longer than its neighbours.
//!
//! **Why it can't grow:** the mix is a Hadamard matrix divided by the root of its size. What comes out has the same energy
//! as what went in. The only other things on the way round are a volume below 1 and a filter that is an average of its
//! input and its last output, which is never above 1 at any frequency. So each round has less energy than the one before.
//!
//! Nothing in it moves by itself. A note that is held comes back as a steady note.

use crate::Wide;
use crate::follow::Ramp;
use crate::math::{exp2, sin_cos, warp};
use crate::section::{Section, Tuning};

/// How many frames are calculated at once. No delay is shorter, so nothing comes back within one piece.
const PIECE: usize = 16;
/// How many copies the spreader makes, and how many lines the room has. Both are powers of two: the mix needs that.
const COPIES: usize = 16;
const LINES: usize = 32;

/// The time to -60 dB, in seconds, at length 0, and how many times it doubles on the way to 1: from 0.4 to 8 s.
const SHORTEST: f64 = 0.4;
const DOUBLINGS: f64 = 4.321_928_094_887_363;

/// The shortest and the longest wait in each round of the spreader and in the room, in seconds.
const ROUNDS: [[f64; 2]; 3] = [[0.0016, 0.008], [0.0016, 0.016], [0.0016, 0.030]];
const ROOM: [f64; 2] = [0.035, 0.140];

/// Kicks stay dry: below this, less and less goes in, by 12 dB per octave. In Hz.
const BASS: f64 = 250.0;
/// Above this too. It also makes the reverb sound the same at every rate.
const AIR: f64 = 12_000.0;

/// High notes die sooner. At this frequency a line takes away more dB than the bass loses, by this part of them. Above it,
/// that part grows with the square of the frequency, as it does in air.
const TREBLE: f64 = 2_000.0;
const SOONER: f64 = 0.08;
/// So that the asked time is right in the middle of 500 Hz to 2 kHz, the bass takes a little longer.
const LOW: f64 = 0.96;

/// Makes the reverb of a steady noise as loud as the noise itself, at every length. Measured with noise that has the same
/// energy in each octave.
const LOUDNESS: f64 = 1.4;

/// Below this, what goes round becomes 0. It is -240 dB. The mixer's own limit for this is lower, but then the longest reverb
/// would need more than a minute to end.
const QUIET: f64 = 1e-12;
/// Nothing as loud as this can come out of the mixer's channels. If it does, it is damaged and counts as silence.
const DAMAGED: f64 = 1e6;

/// The root of 1 divided by the number of lines: what the mix of the room needs to keep the energy.
const EVEN: f64 = 0.176_776_695_296_636_9;

/// One piece of sound for each copy or line.
type Rows<const N: usize> = [[f64; PIECE]; N];

/// A memory that gives each number back after a fixed number of frames.
#[derive(Debug, Clone)]
struct Line {
    memory: Vec<f64>,
    at: usize,
}

impl Line {
    fn new(frames: usize) -> Self {
        Self { memory: vec![0.0; frames.max(PIECE)], at: 0 }
    }

    /// Copies what comes out next.
    #[inline]
    fn look(&self, row: &mut [f64]) {
        let (start, end) = self.memory.split_at_checked(self.at).unwrap_or_default();
        let (first, rest) = row.split_at_mut_checked(end.len().min(row.len())).unwrap_or_default();
        first.iter_mut().zip(end).for_each(|(x, m)| *x = *m);
        rest.iter_mut().zip(start).for_each(|(x, m)| *x = *m);
    }

    /// Puts something new in its place, and goes on.
    #[inline]
    fn put(&mut self, row: &[f64]) {
        let (start, end) = self.memory.split_at_mut_checked(self.at).unwrap_or_default();
        let (first, rest) = row.split_at_checked(end.len().min(row.len())).unwrap_or_default();
        self.at = if first.len() < end.len() { self.at + first.len() } else { rest.len() };
        end.iter_mut().zip(first).for_each(|(m, x)| *m = *x);
        start.iter_mut().zip(rest).for_each(|(m, x)| *m = *x);
    }
}

/// The nearest prime number. Two different primes have no common part, so the echoes of two lines never fall on one another
/// again and again.
fn prime(near: f64) -> usize {
    let is_prime = |n: usize| n > 1 && (2..).take_while(|d| d * d <= n).all(|d| !n.is_multiple_of(d));
    let near = near.round() as usize;
    (0..near).flat_map(|d| [near - d, near + d]).find(|&n| is_prime(n)).unwrap_or(near)
}

/// `N` lines with waits from `from` to `to` seconds. The way between them is cut into `N` parts, each longer than the one
/// before by the same factor, and each line has a place of its own inside its part, so that there is no pattern to hear. The
/// place comes from the golden ratio. `stride` is odd and shuffles the lines.
fn lines<const N: usize>([from, to]: [f64; 2], stride: usize, rate: f64) -> [Line; N] {
    let doublings = (to / from).log2();
    // The same on every computer, as in the filter.
    let doublings = (doublings * 65_536.0).round() / 65_536.0;
    std::array::from_fn(|i| {
        let part = (i * stride + stride / 2) % N;
        let inside = (part as f64 * 0.618_033_988_749_895).fract();
        Line::new(prime(from * exp2(doublings * (part as f64 + inside) / N as f64) * rate))
    })
}

/// Plus or minus, for line `i`. This is the sequence of Rudin and Shapiro. It is as different as possible from every row of the
/// mix. A sum with a sign that the mix also uses would hear one single line.
fn sign(i: usize) -> f64 {
    if (i & (i >> 1)).count_ones().is_multiple_of(2) { 1.0 } else { -1.0 }
}

/// Mixes all rows into each other: each result is the sum of all rows, with signs that differ from result to result. The
/// energy becomes `N` times as much, exactly.
#[inline]
fn mix<const N: usize>(rows: &mut Rows<N>) {
    let mut half = N / 2;
    while half > 0 {
        for both in rows.chunks_exact_mut(2 * half) {
            let (a, b) = both.split_at_mut_checked(half).unwrap_or_default();
            for (a, b) in a.iter_mut().zip(b) {
                for (x, y) in a.iter_mut().zip(b) {
                    (*x, *y) = (*x + *y, *x - *y);
                }
            }
        }
        half /= 2;
    }
}

/// What a line loses on each way through it.
#[derive(Debug, Clone, Copy, Default)]
struct Loss {
    /// How much of the new number and how much of its last output makes the next output. Their sum is below 1.
    new: Ramp,
    last: Ramp,
    out: f64,
    /// What it takes away in the bass, and how much more at [`TREBLE`], for a reverb of 1 second. As powers of 1/e.
    bass: f64,
    treble: f64,
}

impl Loss {
    #[inline(always)]
    fn take(&mut self, x: f64) -> f64 {
        let out = self.new.next() * x + self.last.next() * self.out;
        self.out = if out.abs() < QUIET { 0.0 } else { out };
        self.out
    }
}

/// e to the power of `-x`, for `x` from 0 to 4. It is made for many numbers at once, and there are 64 of them in each step.
#[inline(always)]
fn fall(x: f64) -> f64 {
    // The series for a sixteenth of the way, four times squared. What is left out is below 1e-11.
    const PARTS: [f64; 9] = [9.0, 8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0];
    let x = x * -0.0625;
    let sum = PARTS.iter().fold(1.0, |sum, k| 1.0 + sum * x * (1.0 / k));
    let sum = sum * sum;
    let sum = sum * sum;
    let sum = sum * sum;
    sum * sum
}

/// The reverb for both sides.
#[derive(Debug, Clone)]
pub(crate) struct Reverb {
    bass: Section,
    air: Section,
    tunings: [Tuning; 2],
    fill: Ramp,
    rounds: [[Line; COPIES]; 3],
    room: [Line; LINES],
    losses: [Loss; LINES],
    /// How strongly the filter of a line works at [`TREBLE`].
    bend: f64,
}

impl Reverb {
    /// Reserves all of its memory, for this rate.
    pub(crate) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        let room: [Line; LINES] = lines(ROOM, 13, rate);
        let [first, second, third] = ROUNDS;
        let per_db = std::f64::consts::LN_10 / 20.0;
        let losses = std::array::from_fn(|i| {
            let seconds = room.get(i).map_or(0.0, |l| l.memory.len() as f64) / rate;
            let lost = 60.0 * seconds * per_db;
            Loss { bass: LOW * lost, treble: 2.0 * SOONER * lost, ..Loss::default() }
        });
        let (sin, _) = sin_cos(std::f64::consts::PI * TREBLE / rate);
        let mut reverb = Self {
            bass: Section::default(),
            air: Section::default(),
            tunings: [BASS, AIR].map(|hz| Tuning::new(warp(hz, rate), std::f64::consts::SQRT_2)),
            fill: Ramp::default(),
            rounds: [lines(first, 3, rate), lines(second, 5, rate), lines(third, 11, rate)],
            room,
            losses,
            bend: 1.0 / (sin * sin),
        };
        reverb.step(0.5, 1);
        reverb
    }

    /// Starts a step of `frames` frames. `length` goes from 0 to 1.
    pub(crate) fn step(&mut self, length: f64, frames: usize) {
        let frames = frames.max(1);
        let per_second = exp2(-DOUBLINGS * length.clamp(0.0, 1.0)) / SHORTEST;
        let mut left = 0.0;
        for loss in &mut self.losses {
            let volume = fall(loss.bass * per_second);
            // An average of the new number and the last output. This is how much of the last output gives the wanted loss.
            let root = (1.0 + (1.0 / fall(loss.treble * per_second) - 1.0) * self.bend).sqrt();
            let last = (root - 1.0) / (root + 1.0);
            loss.new.aim(volume * (1.0 - last), frames);
            loss.last.aim(last, frames);
            left += volume * volume;
        }
        // A longer reverb adds up more sound. So less goes in, and a steady noise stays as loud. This changes only what goes
        // in: what is already inside keeps its volume.
        let lost = 1.0 - left / LINES as f64;
        // The three mixes of the spreader make it 64 times louder.
        self.fill.aim(lost.sqrt() * (LOUDNESS / 64.0), frames);
        self.bass.rest();
        self.air.rest();
    }

    /// Takes what goes into the reverb and leaves only what comes back in its place, without the sound itself.
    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        for piece in sound.chunks_mut(PIECE) {
            self.piece(piece);
        }
    }

    fn piece(&mut self, sound: &mut [Wide]) {
        let n = sound.len();
        let [bass, air] = self.tunings;
        let mut going = [[0.0; PIECE]; 2];
        let [left, right] = &mut going;
        for ((x, l), r) in sound.iter_mut().zip(left).zip(right) {
            let clean = x.map(|n| if n.abs() < DAMAGED { n } else { 0.0 });
            let (around, under) = self.bass.take(clean, bass);
            let damp = std::f64::consts::SQRT_2;
            let over = [clean[0] - damp * around[0] - under[0], clean[1] - damp * around[1] - under[1]];
            let (_, under) = self.air.take(over, air);
            let fill = self.fill.next();
            (*l, *r) = (under[0] * fill, under[1] * fill);
            *x = [0.0; 2];
        }

        let mut copies: Rows<COPIES> = [[0.0; PIECE]; COPIES];
        for (i, both) in copies.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            for (copy, from) in both.iter_mut().zip(&going) {
                copy.iter_mut().zip(from).for_each(|(c, f)| *c = f * sign(i));
            }
        }
        for round in &mut self.rounds {
            for (copy, line) in copies.iter_mut().zip(round) {
                let new = *copy;
                line.look(copy.get_mut(..n).unwrap_or_default());
                line.put(new.get(..n).unwrap_or_default());
            }
            mix(&mut copies);
        }
        let mut heard = [[0.0; PIECE]; 2];
        // The ears hear the spreader too, so the reverb starts at once.
        for (i, copy) in copies.iter().enumerate() {
            hear(&mut heard, copy, i, EVEN * std::f64::consts::SQRT_2);
        }

        // What each line gets now depends only on what comes out of all of them. So this first looks at the ends, then fills
        // the starts.
        let mut rows: Rows<LINES> = [[0.0; PIECE]; LINES];
        for (row, line) in rows.iter_mut().zip(&self.room) {
            line.look(row.get_mut(..n).unwrap_or_default());
        }
        // Four lines at a time, because a processor would wait for each result of a single one.
        for (rows, losses) in rows.as_chunks_mut::<4>().0.iter_mut().zip(self.losses.as_chunks_mut::<4>().0) {
            let mut now = *losses;
            let [a, b, c, d] = rows;
            for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d).take(n) {
                let [la, lb, lc, ld] = &mut now;
                (*a, *b, *c, *d) = (la.take(*a), lb.take(*b), lc.take(*c), ld.take(*d));
            }
            *losses = now;
        }
        for (i, row) in rows.iter().enumerate() {
            hear(&mut heard, row, i, EVEN);
        }
        let [same, opposite] = &heard;
        for ((x, s), o) in sound.iter_mut().zip(same).zip(opposite) {
            *x = [s + o, s - o];
        }
        mix(&mut rows);
        for ((row, line), copy) in rows.iter_mut().zip(&mut self.room).zip(copies.iter().cycle()) {
            row.iter_mut().zip(copy).for_each(|(x, c)| *x = *x * EVEN + c);
            line.put(row.get(..n).unwrap_or_default());
        }
    }
}

/// Adds line `i` to what the ears hear. Both hear half of the lines with the same sign, and half with opposite signs, so
/// that the left and the right have nothing in common. `heard` holds these two halves.
#[inline]
fn hear([same, opposite]: &mut [[f64; PIECE]; 2], row: &[f64; PIECE], i: usize, volume: f64) {
    let half = if i.count_ones().is_multiple_of(2) { same } else { opposite };
    let volume = sign(i) * volume;
    half.iter_mut().zip(row).for_each(|(h, r)| *h += r * volume);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::follow::Follow;
    use crate::step_frames;

    const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

    /// What comes back from a sound, at one length.
    fn back(rate: u32, length: f64, seconds: f64, sound: impl Fn(usize) -> Wide) -> Vec<Wide> {
        let mut reverb = Reverb::new(rate);
        let mut all: Vec<Wide> = (0..(seconds * f64::from(rate)) as usize).map(sound).collect();
        for step in all.chunks_mut(step_frames(rate)) {
            reverb.step(length, step_frames(rate));
            reverb.run(step);
        }
        all
    }

    fn click(i: usize) -> Wide {
        if i == 0 { [1.0; 2] } else { [0.0; 2] }
    }

    /// Two noises that have nothing in common, between -1 and 1.
    fn noise(i: usize) -> Wide {
        [1u64, 2].map(|side| {
            let mut n = (2 * i as u64 + side).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        })
    }

    /// Only what lies around one frequency, about an octave wide.
    fn around(sound: &[Wide], hz: f64, rate: u32) -> Vec<Wide> {
        let damp = 0.7;
        let (tuning, mut one, mut two) =
            (Tuning::new(warp(hz, f64::from(rate)), damp), Section::default(), Section::default());
        let narrow = |x: Wide| two.take(one.take(x, tuning).0.map(|n| n * damp), tuning).0.map(|n| n * damp);
        sound.iter().copied().map(narrow).collect()
    }

    fn energy(sound: &[Wide]) -> f64 {
        sound.iter().map(|x| x[0] * x[0] + x[1] * x[1]).sum()
    }

    fn db(energy: f64) -> f64 {
        10.0 * energy.max(1e-300).log10()
    }

    /// The time to -60 dB, from the straight part between -5 and -25 dB of what is still to come (Schroeder, 1965).
    fn time(sound: &[Wide], rate: u32) -> f64 {
        let piece = rate as usize / 1000;
        let mut left: Vec<f64> = sound.chunks(piece).map(energy).collect();
        for i in (1..left.len()).rev() {
            left[i - 1] += left[i];
        }
        let line: Vec<(f64, f64)> = left
            .iter()
            .enumerate()
            .map(|(i, e)| ((i * piece) as f64 / f64::from(rate), db(e / left[0])))
            .filter(|(_, d)| (-25.0..-5.0).contains(d))
            .collect();
        let n = line.len() as f64;
        let (t, d) = line.iter().fold((0.0, 0.0), |m, x| (m.0 + x.0 / n, m.1 + x.1 / n));
        let (up, down) =
            line.iter().fold((0.0, 0.0), |s, x| (s.0 + (x.0 - t) * (x.1 - d), s.1 + (x.0 - t) * (x.0 - t)));
        -60.0 * down / up
    }

    #[test]
    fn it_lasts_as_long_as_asked_and_is_dense_at_every_rate() {
        for rate in RATES {
            for (length, asked) in [(0.0, 0.4), (0.5, 1.789), (1.0, 8.0)] {
                let sound = back(rate, length, 0.6 * asked + 0.1, click);
                for hz in [500.0, 1_000.0, 2_000.0] {
                    let is = time(&around(&sound, hz, rate), rate);
                    assert!((is / asked - 1.0).abs() < 0.1, "{is} s and not {asked} at {hz} Hz, {rate}");
                }
                let high = time(&around(&sound, 8_000.0, rate), rate) / asked;
                assert!((0.4..0.85).contains(&high), "treble {high} at {rate}");
                // Echo density (Abel and Huang, 2006): how many numbers are further out than the usual distance, against
                // the same share in pure noise. A window of 20 ms, 80 ms after the click.
                let window = rate as usize / 50;
                let part = &sound[rate as usize * 7 / 100..][..window];
                let weight = |i: usize| 1.0 - (std::f64::consts::TAU * (i as f64 + 0.5) / window as f64).cos();
                for side in 0..2 {
                    let usual = part.iter().enumerate().map(|(i, x)| weight(i) * x[side] * x[side]).sum::<f64>();
                    let usual = (usual / window as f64).sqrt();
                    let out = part.iter().enumerate().filter(|(_, x)| x[side].abs() > usual);
                    let density = out.map(|(i, _)| weight(i)).sum::<f64>() / window as f64 / 0.317_310_508;
                    assert!(density > 0.9, "density {density} at length {length}, {rate}, side {side}");
                }
                let start = sound.iter().position(|x| x[0].abs() > 0.001).unwrap();
                assert!(start < rate as usize / 100, "it starts after {start} frames at {rate}");
            }
        }
    }

    #[test]
    fn it_is_as_loud_as_the_sound_at_every_length() {
        let rate = 48_000;
        for (length, seconds) in [(0.0, 2.0), (0.25, 2.5), (0.5, 3.5), (0.75, 5.0), (1.0, 9.0)] {
            let sound = around(&back(rate, length, seconds, noise), 1_000.0, rate);
            let dry: Vec<Wide> = (0..sound.len()).map(noise).collect();
            let from = sound.len() - rate as usize;
            let level = db(energy(&sound[from..]) / energy(&around(&dry, 1_000.0, rate)[from..]));
            // A noise with equal parts of all octaves comes back at 0 dB. As its bass stays outside, the middle is louder.
            assert!((level - 2.8).abs() < 1.0, "{level} dB at length {length}");
        }
    }

    #[test]
    fn one_side_comes_back_on_both_and_they_differ() {
        for rate in [44_100, 192_000] {
            for (length, side) in [(0.0, 0), (0.5, 1), (1.0, 0)] {
                let mut only = [0.0; 2];
                only[side] = 1.0;
                let sound = back(rate, length, 0.5, |i| if i == 0 { only } else { [0.0; 2] });
                let late = &sound[rate as usize / 10..];
                let sums =
                    late.iter().fold([0.0; 3], |s, x| [s[0] + x[0] * x[0], s[1] + x[1] * x[1], s[2] + x[0] * x[1]]);
                assert!(db(sums[0] / sums[1]).abs() < 1.5, "{} dB", db(sums[0] / sums[1]));
                let same = sums[2] / (sums[0] * sums[1]).sqrt();
                assert!(same.abs() < 0.3, "left and right are {same} the same at length {length}, {rate}");
            }
        }
    }

    #[test]
    fn pieces_of_any_size_give_the_same_bits() {
        for rate in [48_000, 96_000, 192_000] {
            let frames = step_frames(rate);
            let (mut whole, mut cut) = (Reverb::new(rate), Reverb::new(rate));
            let sizes = [1, 5, 64, 16, 2, 31, 17];
            let mut size = sizes.iter().cycle();
            for step in 0..rate as usize / 2 / frames {
                let length = (step as f64 * 0.01).sin().abs();
                let mut a: Vec<Wide> = (0..frames).map(|i| noise(step * frames + i)).collect();
                let mut b = a.clone();
                whole.step(length, frames);
                whole.run(&mut a);
                cut.step(length, frames);
                let mut rest = &mut b[..];
                while !rest.is_empty() {
                    let (now, later) = rest.split_at_mut((*size.next().unwrap()).min(rest.len()));
                    cut.run(now);
                    rest = later;
                }
                assert!(a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }

    #[test]
    fn nothing_in_gives_nothing_out_and_a_loud_sound_ends() {
        assert!(back(48_000, 1.0, 1.0, |_| [0.0; 2]).iter().all(|x| *x == [0.0; 2]));
        // 39 dB over full volume: the loudest that two channels can send.
        let sound = back(48_000, 1.0, 41.0, |i| if i < 48_000 { noise(i).map(|x| x * 90.0) } else { [0.0; 2] });
        let last = sound.iter().rposition(|x| *x != [0.0; 2]).unwrap();
        assert!(last < 40 * 48_000, "it ends after {} s", last as f64 / 48_000.0 - 1.0);
        assert!(sound.iter().flatten().all(|x| x.is_finite() && x.abs() < 1_000.0));
    }

    #[test]
    fn the_mix_keeps_the_energy() {
        let mut rows: Rows<LINES> = std::array::from_fn(|i| std::array::from_fn(|k| noise(i * PIECE + k)[0]));
        let total = |rows: &Rows<LINES>| rows.iter().flatten().map(|x| x * x).sum::<f64>();
        let before = total(&rows);
        mix(&mut rows);
        assert!((total(&rows) * EVEN * EVEN / before - 1.0).abs() < 1e-14);
    }

    /// All energy inside the lines.
    fn inside(reverb: &Reverb) -> f64 {
        reverb.room.iter().flat_map(|l| &l.memory).map(|x| x * x).sum()
    }

    #[test]
    fn it_never_grows_even_when_the_length_jumps_all_the_time() {
        for rate in RATES {
            let frames = step_frames(rate);
            for way in 0..3 {
                let mut reverb = Reverb::new(rate);
                let mut last = f64::INFINITY;
                for step in 0..rate as usize * 2 / 3 / frames {
                    let length = match way {
                        0 => 1.0,
                        1 => (step % 2) as f64,
                        _ => noise(step)[0].abs(),
                    };
                    reverb.step(length, frames);
                    let loud = step < rate as usize / 3 / frames;
                    let mut sound = [[0.0; 2]; 64];
                    if loud {
                        sound = std::array::from_fn(|i| noise(step * 64 + i).map(|x| x * 8.0));
                    }
                    reverb.run(&mut sound[..frames]);
                    // After 60 ms of silence the spreader is empty too.
                    if step % 64 == 0 && step > rate as usize * 2 / 5 / frames {
                        let now = inside(&reverb);
                        assert!(now > 0.0 && now < last, "{now} after {last} at {rate}");
                        last = now;
                    }
                }
            }
        }
    }

    #[test]
    fn losses_stay_below_one_at_every_length() {
        for rate in RATES {
            let mut reverb = Reverb::new(rate);
            for i in 0..=1000 {
                reverb.step(f64::from(i) / 1000.0, 1);
                // The numbers at the end of this step are the ones at the start of the next.
                let mut next = reverb.clone();
                next.step(0.0, 1);
                for loss in &mut next.losses {
                    let (new, last) = (loss.new.next(), loss.last.next());
                    // What the filter leaves of its loudest note, which is the lowest.
                    let most = new / (1.0 - last);
                    assert!(new > 0.0 && (0.0..1.0).contains(&last) && most < 0.98, "{new} and {last}");
                }
            }
        }
        for i in 0..=400 {
            let x = f64::from(i) / 100.0;
            assert!((fall(x) / (-x).exp() - 1.0).abs() < 1e-11);
        }
    }

    #[test]
    fn a_moving_length_makes_no_click() {
        // A note of 300 Hz, while the length goes from end to end and back in 50 ms each. What appears above 3 kHz was
        // made by the move.
        let rate = 48_000;
        let mut reverb = Reverb::new(rate);
        let mut hand = Follow::new(0.0, 1.5, 16.0 / 48_000.0);
        let tuning = Tuning::new(warp(3_000.0, 48_000.0), std::f64::consts::SQRT_2);
        let mut over = [Section::default(); 3];
        let (mut note, mut new) = (0.0f64, 0.0f64);
        for step in 0..6_000 {
            let moved = f64::from((step - 3_000).max(0)) / 150.0;
            let there = moved % 2.0;
            hand.go(if moved > 8.0 { 0.0 } else { there.min(2.0 - there) });
            reverb.step(hand.step(), 16);
            let mut sound: [Wide; 16] = std::array::from_fn(|i| {
                [(f64::from(step * 16 + i as i32) * std::f64::consts::TAU * 300.0 / 48_000.0).sin(); 2]
            });
            reverb.run(&mut sound);
            for mut x in sound {
                note = if step > 2_000 { note.max(x[0].abs()) } else { note };
                for section in &mut over {
                    let (around, under) = section.take(x, tuning);
                    x = std::array::from_fn(|i| x[i] - std::f64::consts::SQRT_2 * around[i] - under[i]);
                }
                new = if step > 2_900 { new.max(x[0].abs()).max(x[1].abs()) } else { new };
            }
        }
        assert!(note > 0.1, "the note is there: {note}");
        assert!(20.0 * new.log10() < -80.0, "{} dB", 20.0 * new.log10());
    }

    #[test]
    fn a_damaged_number_does_no_harm() {
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, 1e-310, -0.0];
        let sound = back(44_100, 0.5, 0.5, |i| [bad[i % bad.len()], bad[(i / 7) % bad.len()]]);
        assert!(sound.iter().flatten().all(|x| x.is_finite()));
        let mut reverb = Reverb::new(44_100);
        for length in bad {
            reverb.step(length, 0);
            let mut sound = [[0.5; 2]; 64];
            reverb.run(&mut sound);
            assert!(sound.iter().flatten().all(|x| x.is_finite()));
        }
    }
}
