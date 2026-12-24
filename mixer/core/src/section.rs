//! The small filter that all others are made of.

use crate::Wide;

/// Below this, a number that a filter remembers becomes 0. It is -500 dB, and a processor is slow with numbers that are
/// much smaller still. That way silence in soon gives exact silence out.
pub(crate) const NOTHING: f64 = 1e-25;

/// Two memories, left and right. From one sound it gives two: what lies around a frequency, and what lies under it.
/// What lies over it is the rest. Every filter of the mixer adds these three up in some way.
///
/// It is the filter with two integrators that hold their value over half a frame (Zavalishin, "The Art of VA Filter
/// Design", chapter 4). It stays calm while its frequency moves.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Section {
    one: Wide,
    two: Wide,
}

/// What a [`Section`] calculates with, for one frequency.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tuning {
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Tuning {
    /// `w` comes from [`crate::math::warp`]. `damp` is 1 divided by the resonance.
    #[inline(always)]
    pub(crate) fn new(w: f64, damp: f64) -> Self {
        let a1 = 1.0 / (1.0 + w * (w + damp));
        Self { a1, a2: w * a1, a3: w * w * a1 }
    }
}

impl Section {
    /// Takes one frame. Gives what lies around the frequency and what lies under it.
    #[inline(always)]
    pub(crate) fn take(&mut self, x: Wide, t: Tuning) -> (Wide, Wide) {
        let [xl, xr] = x;
        let ([l1, r1], [l2, r2]) = (self.one, self.two);
        let (dl, dr) = (xl - l2, xr - r2);
        let around = [t.a1 * l1 + t.a2 * dl, t.a1 * r1 + t.a2 * dr];
        let under = [l2 + t.a2 * l1 + t.a3 * dl, r2 + t.a2 * r1 + t.a3 * dr];
        self.one = [2.0 * around[0] - l1, 2.0 * around[1] - r1];
        self.two = [2.0 * under[0] - l2, 2.0 * under[1] - r2];
        (around, under)
    }

    /// Forgets what nobody can hear. Once per step.
    pub(crate) fn rest(&mut self) {
        for n in self.one.iter_mut().chain(&mut self.two) {
            if n.abs() < NOTHING {
                *n = 0.0;
            }
        }
    }
}
