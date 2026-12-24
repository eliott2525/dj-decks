//! How loud each of the four inputs is, and the factor that makes left and right equal.

use crate::reserve::clean;

/// The most that one input can be turned up: 12 dB. More than that belongs on the knob of the sound card.
pub const MOST_TRIM: f32 = 4.0;

/// From here on a sound card has probably cut the top of the wave off.
const FULL: f32 = 0.999;

/// Below this, an input counts as silent: -60 dB.
const SILENT: f32 = 0.001;

/// One of the four inputs.
#[derive(Debug, Clone)]
pub(crate) struct Level {
    now: f32,
    /// What is left of the level after one frame: 20 dB less in 1.7 seconds, as the other lights (rule 83).
    fall: f32,
    trim: f32,
    step: f32,
    full: u64,
    /// Frames since the last one that wasn't silent.
    quiet: u64,
}

impl Level {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        Self { now: 0.0, fall: 10.0_f32.powf(-1.0 / (1.7 * rate)), trim: 1.0, step: 100.0 / rate, full: 0, quiet: 0 }
    }

    /// The card is back, and the light forgets the sound from before.
    pub(crate) fn rest(&mut self) {
        (self.now, self.quiet) = (0.0, 0);
    }

    /// One number on its way in. The factor follows its knob: from 0 to 1 it needs 10 ms. At exactly 1 it changes no bit.
    pub(crate) fn pass(&mut self, x: f32, trim: f32) -> f32 {
        let x = clean(x);
        if x.abs() >= FULL {
            self.full = self.full.saturating_add(1);
        }
        self.trim =
            if self.trim < trim { (self.trim + self.step).min(trim) } else { (self.trim - self.step).max(trim) };
        let x = x * self.trim;
        self.now = (self.now * self.fall).max(x.abs());
        self.quiet = if x.abs() < SILENT { self.quiet.saturating_add(1) } else { 0 };
        x
    }

    pub(crate) fn now(&self) -> f32 {
        if self.now < 1e-6 { 0.0 } else { self.now }
    }

    /// For how many frames it has been silent.
    pub(crate) fn quiet(&self) -> u64 {
        self.quiet
    }

    /// How many numbers came in at full volume.
    pub(crate) fn full(&self) -> u64 {
        self.full
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_one_it_changes_no_bit_and_shows_the_peak() {
        let mut it = Level::new(48_000);
        for x in [0.1, -0.7, 0.33, 1e-30, 0.0] {
            assert_eq!(it.pass(x, 1.0).to_bits(), x.to_bits());
        }
        assert!((it.now() - 0.7).abs() < 1e-4);
        for _ in 0..81_600 {
            it.pass(0.0, 1.0);
        }
        assert!((it.now() / 0.07 - 1.0).abs() < 0.02, "20 dB in 1.7 s, and it is {}", it.now());
    }

    #[test]
    fn a_trim_has_no_step() {
        let mut it = Level::new(48_000);
        let mut last = it.pass(0.5, 1.0);
        for _ in 0..2_000 {
            let x = it.pass(0.5, MOST_TRIM);
            assert!((x - last).abs() < 0.0011 + 1e-6);
            last = x;
        }
        assert_eq!(last, 2.0);
        assert_eq!(it.pass(f32::NAN, MOST_TRIM), 0.0);
        assert_eq!(it.full(), 0);
        it.pass(-1.0, 1.0);
        assert_eq!(it.full(), 1);
        // After a rest nothing is left of it, except the count.
        // -60 dB, also when the factor is still on its way down from 4.
        it.pass(0.0002, 1.0);
        assert_eq!(it.quiet(), 1);
        it.rest();
        assert_eq!((it.now(), it.quiet(), it.full()), (0.0, 0, 1));
    }
}
