//! The filter with one knob. Left takes the treble away, right takes the bass away.
//!
//! It is two filters behind each other, one for each side of the knob. The one that isn't used rests at the end of what
//! we hear and changes no bit. The rules are 30 to 36 in `mixer/SPEC.md`.

use crate::Wide;
use crate::follow::Ramp;
use crate::math::{exp2, soft, warp};
use crate::section::{Section, Tuning};

/// Where the treble filter starts and ends, in Hz.
const LEFT: [f64; 2] = [20_000.0, 80.0];
/// Where the bass filter starts and ends, in Hz.
const RIGHT: [f64; 2] = [20.0, 10_000.0];
/// The first part of the way: the filter fades in at its start, where nearly nobody hears it. Only then does it move.
const FADE: f64 = 0.08;
/// Where the resonance is fully there.
const LIFTED: f64 = 0.3;

#[derive(Debug, Clone)]
struct Side {
    section: Section,
    from: f64,
    /// How many times the frequency doubles on the way.
    way: f64,
    rate: f64,
    w: Ramp,
    damp: Ramp,
    /// The square root of the volume of what the filter takes away: 1 at rest, 0 when it works.
    left_over: Ramp,
}

impl Side {
    fn new([from, to]: [f64; 2], rate: f64) -> Self {
        let from = from.min(0.45 * rate);
        let way = (to / from).log2();
        // Exact on every computer: a system that rounds the last digit of a logarithm differently gives the same number here.
        let way = (way * 65_536.0).round() / 65_536.0;
        Self {
            section: Section::default(),
            from,
            way,
            rate,
            w: Ramp::at(warp(from, rate)),
            damp: Ramp::at(std::f64::consts::SQRT_2),
            left_over: Ramp::at(1.0),
        }
    }

    /// `place` goes from 0, at rest, to 1. `peak` is the resonance when it is fully there.
    fn step(&mut self, place: f64, peak: f64, frames: usize) {
        let moved = ((place - FADE) / (1.0 - FADE)).max(0.0);
        self.w.aim(warp(self.from * exp2(self.way * moved), self.rate), frames);
        let flat = std::f64::consts::SQRT_2;
        let lift = soft((place - FADE) / (LIFTED - FADE));
        self.damp.aim(flat + (1.0 / peak - flat) * lift, frames);
        self.left_over.aim(1.0 - soft(place / FADE), frames);
        self.section.rest();
    }
}

/// The filter of one channel.
#[derive(Debug, Clone)]
pub(crate) struct Filter {
    treble: Side,
    bass: Side,
}

impl Filter {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        Self { treble: Side::new(LEFT, rate), bass: Side::new(RIGHT, rate) }
    }

    /// Starts a step. `place` goes from -1 to 1, and 0 is off. `resonance` goes from 0 to 1.
    pub(crate) fn step(&mut self, place: f64, resonance: f64, frames: usize) {
        // From no lift at all to +12 dB.
        let peak = std::f64::consts::FRAC_1_SQRT_2 * exp2(2.5 * resonance);
        self.treble.step((-place).max(0.0), peak, frames);
        self.bass.step(place.max(0.0), peak, frames);
    }

    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        let s = &mut self.treble;
        for x in sound.iter_mut() {
            let (w, damp, over) = (s.w.next(), s.damp.next(), s.left_over.next());
            let (around, under) = s.section.take(*x, Tuning::new(w, damp));
            let (d, k, u) = (over * over, damp * over * (1.0 - over), 1.0 - over * over);
            *x = [x[0] * d + around[0] * k + under[0] * u, x[1] * d + around[1] * k + under[1] * u];
        }
        let s = &mut self.bass;
        for x in sound.iter_mut() {
            let (w, damp, below) = (s.w.next(), s.damp.next(), s.left_over.next());
            let (around, under) = s.section.take(*x, Tuning::new(w, damp));
            let (k, u) = (damp * (below - 1.0), below * below - 1.0);
            *x = [x[0] + around[0] * k + under[0] * u, x[1] + around[1] * k + under[1] * u];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_changes_no_bit() {
        let mut f = Filter::new(48_000);
        for n in 0..200 {
            f.step(0.0, 0.4, 16);
            let before: [Wide; 16] = std::array::from_fn(|i| [((n * 16 + i) as f64 * 0.37).sin() * 0.9, -0.3]);
            let mut sound = before;
            f.run(&mut sound);
            assert_eq!(sound, before);
        }
    }

    /// How loud a note of this frequency comes out, in dB.
    fn level(place: f64, resonance: f64, hz: f64, rate: u32) -> f64 {
        let mut f = Filter::new(rate);
        let (mut most, steps) = (0.0f64, rate as usize / 16);
        for n in 0..steps {
            f.step(place, resonance, 16);
            let note = |i: usize| ((n * 16 + i) as f64 * std::f64::consts::TAU * hz / f64::from(rate)).sin();
            let mut sound: [Wide; 16] = std::array::from_fn(|i| [note(i); 2]);
            f.run(&mut sound);
            if n > steps / 2 {
                most = sound.iter().fold(most, |m, x| m.max(x[0].abs()));
            }
        }
        20.0 * most.max(1e-12).log10()
    }

    #[test]
    fn both_ends_take_their_part_away() {
        for rate in [44_100, 96_000] {
            // Two octaves away from the edge, 24 dB are gone.
            assert!((level(-1.0, 0.0, 320.0, rate) + 24.0).abs() < 1.0);
            assert!((level(-1.0, 0.0, 40.0, rate)).abs() < 1.0);
            assert!(level(1.0, 0.0, 100.0, rate) < -75.0);
            // The edge itself carries the resonance.
            assert!((level(-1.0, 0.4, 80.0, rate) - 3.0).abs() < 0.3);
            assert!((level(-1.0, 1.0, 80.0, rate) - 12.0).abs() < 0.3);
        }
    }
}
