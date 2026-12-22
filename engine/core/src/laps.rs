//! How far each lap of a loop lies behind the straight place, with the rest that is carried on (rules 30, 76 and 77 of
//! `engine/SPEC.md`).
//!
//! The *straight place* is where the track would be if it never jumped. Everything here is a whole number of track frames
//! behind it, so a deck at normal speed plays the exact numbers of the file.

use crate::Loop;

/// A place this close to the start of a lap is on it. Calculating with fractions is never exact.
const HAIR: f64 = 1e-6;

/// The nearest whole number, and the higher one when `x` is exactly between two (rules 30, 77 and 78).
pub(crate) fn whole(x: f64) -> i64 {
    // `(x + 0.5).floor()` rounds the sum first, and can be one too high just below a half.
    let below = x.floor();
    (below as i64).saturating_add(i64::from(x - below >= 0.5))
}

/// `O(lap)` of rule 77: how many track frames lap `lap` lies behind lap 0, of a loop of `length` frames.
fn behind(length: f64, rest: f64, lap: u64) -> i64 {
    whole(lap as f64 * length + rest)
}

/// The rest at lap `lap` (rule 77): what rounding it to whole frames left. From -0.5 to just below 0.5.
fn left(length: f64, rest: f64, lap: u64) -> f64 {
    let exact = lap as f64 * length + rest;
    exact - whole(exact) as f64
}

/// The last lap that has begun at `place`, a place on lap 0: the biggest `k` whose `O(k)` doesn't take it before the start
/// of the loop. It takes the same time after two laps and after a million.
fn last_begun(lp: &Loop, rest: f64, place: f64) -> u64 {
    let gone = place - lp.start as f64;
    // Written so that a number that isn't one gives lap 0.
    if !(lp.length >= 1.0 && gone >= 0.0) {
        return 0;
    }
    // Rounding moves a lap by half a frame at most, so the real one is this one or one next to it.
    let mut lap = ((gone + 0.5 - rest) / lp.length).floor().clamp(0.0, (u64::MAX / 2) as f64) as u64;
    for _ in 0..8 {
        if behind(lp.length, rest, lap.saturating_add(1)) as f64 <= gone {
            lap = lap.saturating_add(1);
        } else if lap > 0 && behind(lp.length, rest, lap) as f64 > gone {
            lap -= 1;
        } else {
            break;
        }
    }
    lap
}

/// Where something that goes round a loop is: the deck, the ghost of slip, or its place in the loop. Without a loop, it
/// stays in lap 0.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Laps {
    /// How many track frames lap 0 lies behind the straight place. Below 0 after a jump forwards.
    pub base: i64,
    pub lap: u64,
    /// The fraction of rule 77. It is 0 at a start.
    pub rest: f64,
}

impl Laps {
    /// Straight on, `base` frames behind the straight place.
    pub fn straight(base: i64) -> Laps {
        Laps { base, lap: 0, rest: 0.0 }
    }

    /// The same laps, seen from lap 0.
    pub fn from_zero(self) -> Laps {
        Laps { lap: 0, ..self }
    }

    /// Where lap `lap` of the loop begins, as a place on lap 0.
    pub fn start_of(&self, lp: &Loop, lap: u64) -> f64 {
        lp.start as f64 + behind(lp.length, self.rest, lap) as f64
    }

    /// The last lap that has begun at `place`, a place on lap 0.
    pub fn last_begun(&self, lp: &Loop, place: f64) -> u64 {
        last_begun(lp, self.rest, place)
    }

    /// How many track frames the lap that plays lies behind the straight place, in a loop of `length` frames.
    pub fn behind(&self, length: f64) -> i64 {
        self.base.saturating_add(behind(length, self.rest, self.lap))
    }

    /// The same for any lap.
    pub fn behind_at(&self, length: f64, lap: u64) -> i64 {
        self.base.saturating_add(behind(length, self.rest, lap))
    }

    /// The straight place at which the next lap begins (rule 30).
    #[cfg(test)]
    pub fn next_at(&self, lp: &Loop) -> f64 {
        lp.start as f64 + self.behind_at(lp.length, self.lap.saturating_add(1)) as f64
    }

    /// Goes to the last lap that has begun by the time the straight place is `straight`. Never back to an earlier one.
    pub fn turn(&mut self, straight: f64, lp: &Loop) {
        self.lap = self.lap.max(last_begun(lp, self.rest, straight - self.base as f64 + HAIR));
    }

    /// The laps count from 0 again without a start, from the lap that plays. That is also what the end of a loop does. The
    /// place stays, and the rest goes on (rule 77).
    pub fn count_again(&mut self, length: f64) {
        *self = Laps { base: self.behind(length), lap: 0, rest: left(length, self.rest, self.lap) };
    }

    /// The loop gets another size (rule 76). The laps count from 0 again. A place at the first frame of the next lap or
    /// after it goes back by whole laps of the new size. Gives how many frames that was: 0 when the place stays.
    pub fn resize(&mut self, straight: f64, old: f64, new: &Loop) -> i64 {
        self.count_again(old);
        let before = self.base;
        self.lap = last_begun(new, self.rest, straight - self.base as f64 + HAIR);
        self.count_again(new.length);
        self.base - before
    }

    /// The place moves by `distance` frames, forwards or backwards, and the laps go on (rules 72 and 79).
    pub fn jump(&mut self, distance: i64) {
        self.base = self.base.saturating_sub(distance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looping(start: u64, length: f64) -> Loop {
        Loop { start, length }
    }

    /// 4 beats at 128 beats a minute and 44.1 kHz.
    const ODD: f64 = 82_687.5;

    #[test]
    fn a_half_goes_up_and_just_below_it_goes_down() {
        for (x, to) in [(0.5, 1), (0.499_999_999_999_999_94, 0), (-0.5, 0), (-0.500_001, -1), (2.5, 3), (7.0, 7)] {
            assert_eq!(whole(x), to, "{x}");
        }
    }

    #[test]
    fn the_last_lap_is_the_one_that_counting_finds() {
        for length in [1.0, 1.3, 441.0, 441.4, 689.0625, 20_671.875, ODD] {
            for rest in [-0.5, -0.2, 0.0, 0.3, 0.499] {
                let lp = looping(1000, length);
                for i in 0..4000 {
                    let place = 900.0 + f64::from(i) * length / 97.0;
                    let mut lap = 0;
                    while place - behind(length, rest, lap + 1) as f64 >= 1000.0 - HAIR {
                        lap += 1;
                    }
                    assert_eq!(last_begun(&lp, rest, place + HAIR), lap, "{place} in {length} with {rest}");
                }
            }
        }
    }

    #[test]
    fn the_last_lap_is_found_far_away_too() {
        let lp = looping(100, 441.37);
        for lap in [0, 1, 2, 10, 99, 1_000, 100_000] {
            let edge = Laps::default().start_of(&lp, lap);
            assert_eq!((last_begun(&lp, 0.0, edge), last_begun(&lp, 0.0, edge + 0.99)), (lap, lap));
            if lap > 0 {
                assert_eq!(last_begun(&lp, 0.0, edge - 1e-6), lap - 1);
            }
        }
    }

    #[test]
    fn a_lap_begins_exactly_on_the_start() {
        let lp = looping(5000, ODD);
        let mut laps = Laps { base: -300, ..Laps::default() };
        for lap in 1..200 {
            let next = laps.next_at(&lp);
            laps.turn(next - 1.0, &lp);
            assert_eq!(laps.lap, lap - 1);
            laps.turn(next, &lp);
            assert_eq!(laps.lap, lap);
            assert_eq!(next - laps.behind(ODD) as f64, 5000.0);
        }
    }

    /// Rule 77: loops one after the other, each played twice, are as far behind as they are long together. The old rule 30
    /// lost half a frame at each.
    #[test]
    fn a_hundred_loops_dont_add_up_to_anything() {
        let mut laps = Laps::default();
        for i in 1..=100 {
            laps.lap = 1;
            laps.count_again(ODD);
            let exact = f64::from(i) * ODD;
            assert!((laps.base as f64 - exact).abs() <= 0.5, "after {i}: {} for {exact}", laps.base);
            assert!((laps.base as f64 + laps.rest - exact).abs() < 1e-6);
        }
    }

    #[test]
    fn a_new_size_keeps_the_place_or_goes_back_by_whole_laps() {
        let (old, half) = (looping(1000, 800.0), looping(1000, 400.0));
        for (gone, back) in [(0.0, 0), (399.0, 0), (400.0, 400), (799.0, 400)] {
            // Lap 3 plays.
            let mut laps = Laps { base: 0, lap: 3, rest: 0.0 };
            let straight = 1000.0 + 2400.0 + gone;
            assert_eq!(laps.resize(straight, old.length, &half), back, "{gone}");
            assert_eq!((laps.lap, straight - laps.behind(half.length) as f64), (0, 1000.0 + gone - back as f64));
        }
        // Twice as long: the place stays, and the next lap begins at the new end.
        let mut laps = Laps { base: 0, lap: 3, rest: 0.0 };
        assert_eq!(laps.resize(3500.0, 800.0, &looping(1000, 1600.0)), 0);
        assert_eq!(laps.next_at(&looping(1000, 1600.0)), 2400.0 + 1000.0 + 1600.0);
    }

    /// Down from 16 beats to 1/32 and up again, with a few laps between, many times: the deck stays on the beat.
    #[test]
    fn halving_and_doubling_never_drifts() {
        let beat = ODD / 4.0;
        let sizes = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125, 0.0625, 0.25, 1.0, 4.0];
        let mut laps = Laps::default();
        let mut straight = 5000.0;
        let mut length = 16.0 * beat;
        for i in 0..1400 {
            let new = looping(4000, sizes[i % sizes.len()] * beat);
            laps.resize(straight, length, &new);
            length = new.length;
            straight += 1234.0 + i as f64;
            laps.turn(straight, &new);
            let behind = (laps.behind(length) as f64 + left(length, laps.rest, laps.lap)) / (beat / 32.0);
            assert!((behind - behind.round()).abs() < 1e-6, "{behind} after {i}");
            let place = straight - laps.behind(length) as f64;
            assert!((4000.0 - HAIR..4001.0 + length).contains(&place), "{place} after {i}");
        }
        assert!(laps.behind(length) > 100_000);
    }

    #[test]
    fn a_jump_moves_the_place_and_not_the_laps() {
        let mut laps = Laps { base: 100, lap: 2, rest: 0.25 };
        let before = laps.behind(ODD);
        laps.jump(5000);
        assert_eq!((laps.behind(ODD), laps.lap, laps.rest), (before - 5000, 2, 0.25));
    }

    #[test]
    fn numbers_that_make_no_sense_stay_in_lap_0() {
        for (length, place) in [(0.0, 5000.0), (f64::NAN, 5000.0), (100.0, f64::NAN), (0.5, 5000.0)] {
            assert_eq!(last_begun(&looping(0, length), 0.0, place), 0);
        }
    }
}
