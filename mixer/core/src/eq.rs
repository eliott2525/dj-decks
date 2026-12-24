//! The three EQ knobs: bass, middle and treble.
//!
//! Usual ways to do this cut the sound into three parts and add them up again. Even with all knobs in the middle, the sum
//! isn't the sound that came in: its waves have moved against each other. This EQ starts from the other side. It is one
//! filter whose lower part depends on the knobs, while its memory doesn't. With the knobs in the middle, both parts are
//! the same, and exactly the sound that came in comes out.
//!
//! In the words of filter design: a Butterworth low shelf and high shelf of order 4 and a band stop of order 8, whose
//! zeros move and whose poles stay. The rules are 20 to 26 in `mixer/SPEC.md`.

use crate::follow::{Follow, Ramp};
use crate::math::warp;
use crate::section::{Section, Tuning};
use crate::{Wide, step_frames};

/// Where bass becomes middle, and middle becomes treble, in Hz.
pub(crate) const BASS: f64 = 200.0;
pub(crate) const TREBLE: f64 = 2_500.0;

/// Twice the cosine of an eighth and of three eighths of a half turn: the damping of the two halves of a Butterworth filter
/// of order 4.
const DAMP: [f64; 2] = [1.847_759_065_022_573_5, 0.765_366_864_730_179_5];

/// When two parts are both off, their ratio means nothing. A little on both sides makes it go to 1 without a jump. The
/// little one is for a shelf, the bigger one for the band.
const SHELF: f64 = 0.2;
const BAND: f64 = 0.4;

/// The time of the followers behind the calculation in [`Eq::step`], in milliseconds. A hand moves without a corner, but
/// where one part gets louder than another, the calculation makes a new one.
const AFTER_MS: f64 = 0.7;

/// How loud a part is next to a louder one. The little number on both sides is there only while the louder one is far down
/// itself. Next to a part that isn't turned down, a knob gives exactly what it says.
fn share(part: f64, of: f64, little: f64) -> f64 {
    let down = (1.0 - of).max(0.0);
    let little = little * (down * down * down) * (down * down * down);
    (part + little) / (of + little)
}

/// One shelf: what is under the edge gets another volume than what is over it.
#[derive(Debug, Clone)]
struct Shelf {
    tunings: [Tuning; 2],
    sections: [Section; 2],
    /// For each section: how much of the sound itself, of what is around the edge, and of what is under it.
    parts: [[Ramp; 3]; 2],
}

impl Shelf {
    fn new(hz: f64, rate: f64) -> Self {
        let w = warp(hz, rate);
        Self {
            tunings: DAMP.map(|d| Tuning::new(w, d)),
            sections: [Section::default(); 2],
            parts: [[Ramp::at(1.0), Ramp::at(0.0), Ramp::at(0.0)]; 2],
        }
    }

    /// `under` and `over` are fourth roots of the volumes on both sides of the edge.
    fn aim(&mut self, under: f64, over: f64, frames: usize) {
        for ((parts, section), damp) in self.parts.iter_mut().zip(&mut self.sections).zip(DAMP) {
            let [dry, around, low] = parts;
            dry.aim(over * over, frames);
            around.aim(damp * over * (under - over), frames);
            low.aim(under * under - over * over, frames);
            section.rest();
        }
    }

    #[inline]
    fn run(&mut self, sound: &mut [Wide]) {
        for ((parts, section), &tuning) in self.parts.iter_mut().zip(&mut self.sections).zip(&self.tunings) {
            let [dry, around, low] = parts;
            for x in sound.iter_mut() {
                let (b, l) = section.take(*x, tuning);
                let (d, k, u) = (dry.next(), around.next(), low.next());
                *x = [x[0] * d + b[0] * k + l[0] * u, x[1] * d + b[1] * k + l[1] * u];
            }
        }
    }
}

/// Everything between the two edges gets another volume.
#[derive(Debug, Clone)]
struct Middle {
    halves: [Half; 2],
}

/// Two sections side by side. What they give is added to the sound.
#[derive(Debug, Clone)]
struct Half {
    tunings: [Tuning; 2],
    sections: [Section; 2],
    /// For each section, how much of [around, under] it gives when the root of the volume moves by 1, and when its square
    /// does. Calculated once.
    shares: [[[f64; 2]; 2]; 2],
    parts: [[Ramp; 2]; 2],
}

impl Half {
    /// `from` and `to` are the edges, as [`warp`] gives them.
    fn new(from: f64, to: f64, damp: f64) -> Self {
        // A filter of order 2 around 0 becomes a band when its frequency s is replaced by (s² + v) / (width s). Its place
        // without the band, S² + damp S + 1, has two solutions, e and its mirror image. Each gives two of the four
        // solutions of the band, from s² - e width s + v = 0.
        let (width, v) = (to - from, from * to);
        let e = [-0.5 * damp, (1.0 - 0.25 * damp * damp).sqrt()];
        let b = [e[0] * width, e[1] * width];
        // The root of b² - 4v.
        let q = [b[0] * b[0] - b[1] * b[1] - 4.0 * v, 2.0 * b[0] * b[1]];
        let size = (q[0] * q[0] + q[1] * q[1]).sqrt();
        let root = [(0.5 * (size + q[0])).max(0.0).sqrt(), (0.5 * (size - q[0])).max(0.0).sqrt()];
        let root = if q[1] < 0.0 { [root[0], -root[1]] } else { root };
        // Each solution and its mirror image make s² + u s + w².
        let pair = |sign: f64| {
            let s = [0.5 * (b[0] + sign * root[0]), 0.5 * (b[1] + sign * root[1])];
            (-2.0 * s[0], s[0] * s[0] + s[1] * s[1])
        };
        let ((u1, v1), (u2, v2)) = (pair(1.0), pair(-1.0));
        // What the band adds to the sound is (a - 1) damp width s (s² + v) + (a² - 1) width² s², over the product of the
        // two. Here each of these is written as a sum over one of them each.
        let split = |p: [f64; 4]| {
            let [p3, p2, p1, p0] = p;
            let rows = [[1.0, 0.0, 1.0, 0.0, p3], [u2, 1.0, u1, 1.0, p2], [v2, u2, v1, u1, p1], [0.0, v2, 0.0, v1, p0]];
            solve(rows)
        };
        let once = split([damp * width, 0.0, damp * width * v, 0.0]);
        let twice = split([0.0, width * width, 0.0, 0.0]);
        let (w1, w2) = (v1.sqrt(), v2.sqrt());
        let scale = |[a1, b1, a2, b2]: [f64; 4]| [[a1 / w1, b1 / v1], [a2 / w2, b2 / v2]];
        let (once, twice) = (scale(once), scale(twice));
        Self {
            tunings: [Tuning::new(w1, u1 / w1), Tuning::new(w2, u2 / w2)],
            sections: [Section::default(); 2],
            shares: [[once[0], twice[0]], [once[1], twice[1]]],
            parts: [[Ramp::at(0.0); 2]; 2],
        }
    }

    /// `root` is the fourth root of the volume between the edges.
    fn aim(&mut self, root: f64, frames: usize) {
        let (once, twice) = (root - 1.0, root * root - 1.0);
        for ((parts, section), [first, second]) in self.parts.iter_mut().zip(&mut self.sections).zip(&self.shares) {
            for ((part, a), b) in parts.iter_mut().zip(first).zip(second) {
                part.aim(once * a + twice * b, frames);
            }
            section.rest();
        }
    }

    #[inline]
    fn run(&mut self, sound: &mut [Wide]) {
        let [one, two] = &mut self.sections;
        let [[a1, b1], [a2, b2]] = &mut self.parts;
        let [t1, t2] = self.tunings;
        for x in sound.iter_mut() {
            let (around1, under1) = one.take(*x, t1);
            let (around2, under2) = two.take(*x, t2);
            let (a1, b1, a2, b2) = (a1.next(), b1.next(), a2.next(), b2.next());
            *x = [
                x[0] + around1[0] * a1 + under1[0] * b1 + around2[0] * a2 + under2[0] * b2,
                x[1] + around1[1] * a1 + under1[1] * b1 + around2[1] * a2 + under2[1] * b2,
            ];
        }
    }
}

/// Four equations with four unknowns. Runs only when the mixer is made.
#[allow(clippy::indexing_slicing)] // every index is below the fixed sizes
fn solve(mut m: [[f64; 5]; 4]) -> [f64; 4] {
    for i in 0..4 {
        let best = (i..4).max_by(|&a, &b| m[a][i].abs().total_cmp(&m[b][i].abs())).unwrap_or(i);
        m.swap(i, best);
        let row = m[i];
        for (j, other) in m.iter_mut().enumerate() {
            if j != i {
                let f = other[i] / row[i];
                for (o, r) in other.iter_mut().zip(row) {
                    *o -= f * r;
                }
            }
        }
    }
    [m[0][4] / m[0][0], m[1][4] / m[1][1], m[2][4] / m[2][2], m[3][4] / m[3][3]]
}

/// The EQ of one channel.
#[derive(Debug, Clone)]
pub(crate) struct Eq {
    bass: Shelf,
    treble: Shelf,
    middle: Middle,
    volume: Ramp,
    /// Behind the six numbers that [`Eq::step`] calculates.
    after: [Follow; 6],
}

impl Eq {
    pub(crate) fn new(rate: u32) -> Self {
        let after = Follow::new(1.0, AFTER_MS, step_frames(rate) as f64 / f64::from(rate));
        let rate = f64::from(rate);
        let (from, to) = (warp(BASS, rate), warp(TREBLE, rate));
        Self {
            bass: Shelf::new(BASS, rate),
            treble: Shelf::new(TREBLE, rate),
            middle: Middle { halves: DAMP.map(|d| Half::new(from, to, d)) },
            volume: Ramp::at(1.0),
            after: std::array::from_fn(|_| after.clone()),
        }
    }

    /// Starts a step. Each number is the fourth root of the volume of one part: 1 is unchanged, 0 is off.
    pub(crate) fn step(&mut self, low: f64, mid: f64, high: f64, frames: usize) {
        // The two shelves carry everything but a valley: a middle that is quieter than both of its neighbours. `floor` is
        // the middle with the valley filled up to the lower neighbour. The band then digs the valley.
        let floor = mid.max(low.min(high));
        let (bass, treble) = (low.max(floor), high.max(floor));
        // The volume of the loudest part. The filters only ever take away.
        let top = low.max(mid).max(high);
        let mut now = [
            share(low, bass, SHELF),
            share(floor, bass, SHELF),
            share(floor, treble, SHELF),
            share(high, treble, SHELF),
            share(mid, floor, BAND),
            top,
        ];
        for (n, after) in now.iter_mut().zip(&mut self.after) {
            after.go(*n);
            *n = after.step();
        }
        let [under_bass, over_bass, under_treble, over_treble, band, top] = now;
        self.bass.aim(under_bass, over_bass, frames);
        self.treble.aim(under_treble, over_treble, frames);
        for half in &mut self.middle.halves {
            half.aim(band, frames);
        }
        self.volume.aim(top * top * top * top, frames);
    }

    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        // The treble comes first. When the bass is off and the middle opens, this shelf already keeps the bass away from the
        // next one, whose numbers move fast then. A fast volume on a loud bass note would be a click.
        self.treble.run(sound);
        self.bass.run(sound);
        for half in &mut self.middle.halves {
            half.run(sound);
        }
        for x in sound.iter_mut() {
            let v = self.volume.next();
            *x = [x[0] * v, x[1] * v];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// The volume at some frequencies, in dB, from the answer to one single number.
    fn curve(roots: [f64; 3], rate: u32, hz: &[f64]) -> Vec<f64> {
        let mut eq = Eq::new(rate);
        for _ in 0..200 {
            eq.step(roots[0], roots[1], roots[2], 16);
            eq.run(&mut [[0.0; 2]; 16]);
        }
        let mut sums = vec![[0.0f64; 2]; hz.len()];
        for n in 0..rate as usize / 16 {
            eq.step(roots[0], roots[1], roots[2], 16);
            let mut sound = [[0.0; 2]; 16];
            if n == 0 {
                sound[0] = [1.0; 2];
            }
            eq.run(&mut sound);
            for (sum, hz) in sums.iter_mut().zip(hz) {
                for (i, x) in sound.iter().enumerate() {
                    let turn = TAU * hz / f64::from(rate) * (n * 16 + i) as f64;
                    sum[0] += x[0] * turn.cos();
                    sum[1] -= x[0] * turn.sin();
                }
            }
        }
        sums.iter().map(|s| 10.0 * (s[0] * s[0] + s[1] * s[1]).max(1e-30).log10()).collect()
    }

    #[test]
    fn the_middle_changes_no_bit() {
        let mut eq = Eq::new(44_100);
        for n in 0..200 {
            eq.step(1.0, 1.0, 1.0, 16);
            let before: [Wide; 16] = std::array::from_fn(|i| [((n * 16 + i) as f64 * 0.37).sin() * 0.9, 0.3]);
            let mut sound = before;
            eq.run(&mut sound);
            assert_eq!(sound, before);
        }
    }

    #[test]
    fn it_is_the_filter_that_was_calculated() {
        let hz = [50.0, 100.0, 200.0, 400.0, 707.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0];
        for rate in [44_100, 48_000, 96_000, 192_000] {
            // From the calculation with ideal filters. The highest ones are lower on a digital filter near half its rate.
            let near = |roots, expected: [f64; 9]| {
                for ((got, want), hz) in curve(roots, rate, &hz).into_iter().zip(expected).zip(hz) {
                    let close = if hz > 4_000.0 { 0.15 * want.abs() + 0.3 } else { 0.4 };
                    assert!((got - want).abs() < close, "{roots:?} at {hz} Hz and {rate}: {got:.1}, not {want}");
                }
            };
            near([0.0, 1.0, 1.0], [-48.2, -24.1, -3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            near([1.0, 1.0, 0.0], [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -3.0, -24.1, -48.2]);
            near([1.0, 0.0, 0.0], [0.0, 0.0, -3.0, -24.1, -43.9, -55.9, -87.8, -111.8, -133.0]);
        }
    }

    #[test]
    fn half_way_is_exactly_half_way() {
        // Each part in its own middle. The neighbours are open, half open, or off.
        for half in [0.5, 0.25] {
            let want = 80.0 * f64::log10(half);
            for other in [1.0, 0.5] {
                let near = |roots, hz: f64| {
                    let got = curve(roots, 48_000, &[hz])[0];
                    assert!((got - want).abs() < 0.1 || other == 0.5 && (got - want).abs() < 0.5, "{roots:?}: {got}");
                };
                near([half, other, other], 20.0);
                near([other, half, other], 707.0);
                near([other, other, half], 18_000.0);
            }
        }
    }

    #[test]
    fn all_three_off_is_silence() {
        let mut eq = Eq::new(48_000);
        for _ in 0..200 {
            eq.step(0.0, 0.0, 0.0, 16);
            eq.run(&mut [[0.5; 2]; 16]);
        }
        let mut sound = [[0.5; 2]; 16];
        eq.step(0.0, 0.0, 0.0, 16);
        eq.run(&mut sound);
        assert!(sound.iter().flatten().all(|&x| x == 0.0));
    }
}
