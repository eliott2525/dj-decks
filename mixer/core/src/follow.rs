//! How a volume follows the hand.

use crate::math::exp;

/// A control that runs after the hand, without a corner. It looks once per step.
///
/// Three equal followers sit behind each other. The first runs after the hand, the second after the first, the third
/// after the second. One alone would start with a corner, and a corner in a volume is a click.
#[derive(Debug, Clone)]
pub(crate) struct Follow {
    to: f64,
    behind: [f64; 3],
    pull: f64,
}

/// Closer than this, the control has arrived. The rest of the way is one jump of less than -110 dB, and from then on the
/// number is exactly the one that the hand gave.
const ARRIVED: f64 = 1e-6;

impl Follow {
    /// `ms` is the time of one of the three followers. After 3 times that, half of the way is done, after 9 times all but 1%.
    pub(crate) fn new(at: f64, ms: f64, step_seconds: f64) -> Self {
        Self { to: at, behind: [at; 3], pull: 1.0 - exp(-step_seconds * 1000.0 / ms) }
    }

    pub(crate) fn go(&mut self, to: f64) {
        self.to = to;
    }

    /// Is there at once.
    pub(crate) fn jump(&mut self, to: f64) {
        self.to = to;
        self.behind = [to; 3];
    }

    /// One step further. Gives where the control is at the end of it.
    pub(crate) fn step(&mut self) -> f64 {
        let mut ahead = self.to;
        for b in &mut self.behind {
            *b += (ahead - *b) * self.pull;
            ahead = *b;
        }
        if self.behind.iter().all(|b| (self.to - b).abs() < ARRIVED) {
            self.behind = [self.to; 3];
            return self.to;
        }
        ahead
    }
}

/// A number that goes in a straight line from one step to the next.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Ramp {
    now: f64,
    by: f64,
    end: f64,
}

impl Ramp {
    pub(crate) fn at(value: f64) -> Self {
        Self { now: value, by: 0.0, end: value }
    }

    /// Starts a step of `frames` frames that ends at `to`. A number that stays is exactly the same in each frame.
    pub(crate) fn aim(&mut self, to: f64, frames: usize) {
        self.now = self.end;
        self.by = (to - self.end) / frames as f64;
        self.end = to;
    }

    /// The number for the next frame.
    #[inline(always)]
    pub(crate) fn next(&mut self) -> f64 {
        let now = self.now;
        self.now += self.by;
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_arrives_exactly_and_never_overshoots() {
        let mut f = Follow::new(0.0, 1.5, 16.0 / 48_000.0);
        f.go(0.7);
        let (mut last, mut steps) = (0.0, 0);
        while last != 0.7 {
            let now = f.step();
            assert!(now >= last && now <= 0.7);
            (last, steps) = (now, steps + 1);
            assert!(steps < 200);
        }
        assert_eq!(f.step(), 0.7);
    }

    #[test]
    fn a_ramp_that_stays_is_exact() {
        let mut r = Ramp::at(0.3);
        r.aim(0.7, 16);
        for _ in 0..16 {
            r.next();
        }
        r.aim(0.7, 16);
        assert!((0..16).all(|_| r.next() == 0.7));
    }
}
