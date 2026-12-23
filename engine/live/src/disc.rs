//! A disc with weight, as plain maths (rule 70a of `engine/SPEC.md`).
//!
//! A push gives it a speed. From there its speed goes in a straight line to the speed of the deck, as with friction.
//! Speeds count in normal speeds, times in seconds, and ways in seconds of music. Below 0 is backwards.

/// The least that a push must be away from the speed of the deck, and from standing still. Slower than that, nothing
/// turns.
pub const PUSH: f64 = 1.5;

/// A harder push than this counts as this one.
pub const PUSH_MAX: f64 = 12.0;

/// How long the disc goes on turning after a push.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weight {
    /// Nothing turns: the hand lets go, and that is all.
    Off,
    /// A push that is 5 away from the speed of the deck takes 0.4 s.
    Light,
    /// The same push takes 1 s.
    #[default]
    Middle,
    /// The same push takes 2 s.
    Heavy,
}

impl Weight {
    /// How much speed the disc loses in a second.
    fn slowing(self) -> Option<f64> {
        match self {
            Weight::Off => None,
            Weight::Light => Some(5.0 / 0.4),
            Weight::Middle => Some(5.0),
            Weight::Heavy => Some(5.0 / 2.0),
        }
    }
}

/// A turning disc, from one moment on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Disc {
    speed: f64,
    to: f64,
    slowing: f64,
}

impl Disc {
    /// The disc after a push at `speed`, on a deck that goes at `to` without a hand. `None` if the push is too slow.
    pub(crate) fn push(weight: Weight, speed: f64, to: f64) -> Option<Disc> {
        let slowing = weight.slowing()?;
        // Not a number fails here too.
        ((speed - to).abs() >= PUSH && speed.abs() >= PUSH).then(|| Disc {
            speed: speed.clamp(-PUSH_MAX, PUSH_MAX),
            to,
            slowing,
        })
    }

    /// The speed that the disc goes to.
    pub(crate) fn to(&self) -> f64 {
        self.to
    }

    /// How long it takes to get to the speed of the deck.
    pub(crate) fn time(&self) -> f64 {
        (self.speed - self.to).abs() / self.slowing
    }

    /// The speed after `time`.
    pub(crate) fn speed_after(&self, time: f64) -> f64 {
        if time < self.time() { self.speed + self.change() * time } else { self.to }
    }

    /// The way gone after `time`. Once it has the speed of the deck, the disc keeps it.
    pub(crate) fn way_after(&self, time: f64) -> f64 {
        let slowed = time.min(self.time());
        slowed * (self.speed + 0.5 * self.change() * slowed) + self.to * (time - slowed)
    }

    /// The same disc after `time`, when the deck gets another speed.
    pub(crate) fn turn_to(&self, time: f64, to: f64) -> Disc {
        Disc { speed: self.speed_after(time), to, ..*self }
    }

    /// When it has gone `way` for the first time. `None` if it never gets there.
    pub(crate) fn time_to(&self, way: f64) -> Option<f64> {
        let slows = self.time();
        // `change / 2 × t² + speed × t = way`, solved without taking two numbers that are almost the same apart.
        let root = (self.speed * self.speed + 2.0 * self.change() * way).sqrt();
        let sum = self.speed + root.copysign(self.speed);
        let slowing = [2.0 * way / sum, -sum / self.change()];
        // Not a number fails here too.
        let first = slowing.into_iter().filter(|t| (0.0..=slows).contains(t)).min_by(f64::total_cmp);
        // After that, it goes at the speed of the deck.
        first.or_else(|| Some(slows + (way - self.way_after(slows)) / self.to).filter(|t| t.is_finite() && *t >= slows))
    }

    /// The change of speed in a second.
    fn change(&self) -> f64 {
        if self.speed > self.to { -self.slowing } else { self.slowing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEIGHTS: [(Weight, f64); 3] = [(Weight::Light, 0.4), (Weight::Middle, 1.0), (Weight::Heavy, 2.0)];

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn a_push_that_is_5_away_takes_the_time_of_its_weight() {
        for (weight, time) in WEIGHTS {
            // Forwards and backwards, on a deck that plays, is paused, or plays 4% faster.
            for to in [1.0, 0.0, 1.04] {
                for away in [5.0, -5.0] {
                    let disc = Disc::push(weight, to + away, to).expect("turns");
                    assert!(close(disc.time(), time), "{weight:?} {to} {away}");
                    // Half of the time takes away half of the difference.
                    assert!(close(disc.speed_after(time / 2.0), to + away / 2.0));
                    assert!(close(disc.way_after(time), (to + away / 2.0) * time));
                    assert!(close(disc.way_after(time / 2.0), (to + away * 0.75) * time / 2.0));
                    // After that, the speed of the deck.
                    assert_eq!(disc.speed_after(time + 1.0), to);
                    assert!(close(disc.way_after(time + 1.0), (to + away / 2.0) * time + to));
                }
            }
        }
    }

    #[test]
    fn twice_as_hard_takes_twice_as_long() {
        for (weight, time) in WEIGHTS {
            for to in [1.0, 0.0] {
                let disc = Disc::push(weight, to + 10.0, to).expect("turns");
                assert!(close(disc.time(), 2.0 * time), "{weight:?} {to}");
            }
        }
    }

    #[test]
    fn a_slow_push_turns_nothing_and_a_very_hard_one_counts_as_12() {
        for (weight, _) in WEIGHTS {
            for (speed, to) in [(1.49, 0.0), (-1.49, 0.0), (2.49, 1.0), (-0.49, 1.0), (1.0, 1.0), (0.0, 1.0)] {
                assert!(Disc::push(weight, speed, to).is_none(), "{speed} to {to}");
            }
            for (speed, to) in [(1.5, 0.0), (-1.5, 0.0), (2.5, 1.0), (-0.5, 1.0)] {
                assert!(Disc::push(weight, speed, to).is_some(), "{speed} to {to}");
            }
            for (speed, most) in [(40.0, 12.0), (-40.0, -12.0), (f64::INFINITY, 12.0)] {
                assert_eq!(Disc::push(weight, speed, 1.0).expect("turns").speed_after(0.0), most);
            }
            assert!(Disc::push(weight, f64::NAN, 1.0).is_none());
        }
        assert!(Disc::push(Weight::Off, 12.0, 1.0).is_none());
    }

    #[test]
    fn another_speed_of_the_deck_changes_no_place_and_no_speed_at_that_moment() {
        for (weight, _) in WEIGHTS {
            let disc = Disc::push(weight, 6.0, 1.0).expect("turns");
            let half = disc.time() / 2.0;
            let paused = disc.turn_to(half, 0.0);
            assert_eq!(paused.speed_after(0.0), disc.speed_after(half));
            // It loses speed as fast as before, so 1 more takes a fifth of the time of 5.
            assert!(close(half + paused.time(), disc.time() * 1.2));
            // It had stopped at the speed of the deck, and starts to lose speed again.
            let late = disc.turn_to(disc.time() + 3.0, 0.0);
            assert!(close(late.time(), disc.time() / 5.0));
            // To a higher speed, it gets faster.
            let faster = disc.turn_to(disc.time(), 1.1);
            assert!(faster.speed_after(faster.time() / 2.0) > 1.0);
            assert_eq!(faster.speed_after(faster.time()), 1.1);
        }
    }

    #[test]
    fn a_push_must_be_away_from_the_deck_and_from_standing_still() {
        for (speed, to, turns) in [
            (2.6, 1.0, true),
            (2.4, 1.0, false),
            (1.6, 0.0, true),
            (-1.6, 1.0, true),
            (-1.4, 1.0, false),
            (-0.5, 1.0, false),
        ] {
            assert_eq!(Disc::push(Weight::Middle, speed, to).is_some(), turns, "{speed} on {to}");
        }
    }

    #[test]
    fn it_knows_when_it_has_gone_a_way() {
        for (weight, _) in WEIGHTS {
            for (speed, to) in [(6.0, 1.0), (-5.0, 1.0), (5.0, 0.0), (-12.0, 0.0), (-3.0, 0.9), (12.0, 1.16)] {
                let disc = Disc::push(weight, speed, to).unwrap();
                for i in 1..200 {
                    let time = f64::from(i) * 0.03;
                    let way = disc.way_after(time);
                    let first = disc.time_to(way).unwrap();
                    assert!(first <= time + 1e-6, "{weight:?} {speed} to {to}: {first} after {time}");
                    assert!((disc.way_after(first) - way).abs() < 1e-9);
                }
                // Backwards on a deck that stands still, it stops somewhere.
                if to == 0.0 {
                    assert_eq!(disc.time_to(speed * 100.0), None);
                    assert_eq!(disc.time_to(-speed), None);
                }
            }
        }
        // A disc that turns round never gets further back than that.
        let disc = Disc::push(Weight::Middle, -5.0, 1.0).unwrap();
        assert!(disc.time_to(-2.49).unwrap() < 1.0);
        assert!(disc.time_to(-2.51).is_none());
    }
}
