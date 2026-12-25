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

/// A number that goes from step to step without a corner.
///
/// Straight lines from one step to the next would have a corner at each step. In a volume that moves fast, these corners
/// are a quiet tone of 3,000 Hz: as many as there are steps in a second. So each step is a piece of a parabola. It starts
/// and ends halfway between two targets and has the same slope there as its neighbour. That costs half a step of time.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Ramp {
    now: f64,
    by: f64,
    bend: f64,
    /// Where the last step was told to go.
    last: f64,
    /// Where it ended: halfway between its target and the one before.
    end: f64,
}

impl Ramp {
    pub(crate) fn at(value: f64) -> Self {
        Self { now: value, by: 0.0, bend: 0.0, last: value, end: value }
    }

    /// Starts a step of `frames` frames. It goes halfway from the last target to this one, so a new number is reached one
    /// step later. A number that stays is exactly the same in each frame.
    pub(crate) fn aim(&mut self, to: f64, frames: usize) {
        let part = 1.0 / frames as f64;
        let (from, corner) = (self.end, self.last);
        self.end = 0.5 * (corner + to);
        self.last = to;
        let curve = ((from - corner) + (self.end - corner)) * part * part;
        self.now = from;
        self.by = 2.0 * (corner - from) * part + curve;
        self.bend = 2.0 * curve;
    }

    /// The number for the next frame.
    #[inline(always)]
    pub(crate) fn next(&mut self) -> f64 {
        let now = self.now;
        self.now += self.by;
        self.by += self.bend;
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
        for _ in 0..2 {
            r.aim(0.7, 16);
            for _ in 0..16 {
                r.next();
            }
        }
        r.aim(0.7, 16);
        assert!((0..16).all(|_| r.next() == 0.7));
    }

    #[test]
    fn a_ramp_has_no_corner_and_never_overshoots() {
        let mut r = Ramp::at(0.0);
        let mut way = Vec::new();
        for to in [0.0, 1.0, 1.0, 0.2, 0.2, 0.2] {
            r.aim(to, 16);
            way.extend((0..16).map(|_| r.next()));
        }
        assert!(way.iter().all(|x| (-1e-12..=1.0 + 1e-12).contains(x)));
        // From one frame to the next, the slope changes by no more than the bend of the steepest piece.
        for w in way.windows(3) {
            assert!((w[2] - 2.0 * w[1] + w[0]).abs() < 1.01 / 256.0);
        }
    }
}
