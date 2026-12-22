/// Where the hand on the wheel is, at one moment (rules 55 to 60 of `engine/SPEC.md`).
///
/// It holds a total and never a difference, so a report that is lost or comes twice does no harm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hand {
    /// Which touch this is. Each touch has a higher number than the one before, starting from 1.
    pub touch: u64,
    /// The output frame at which the hand is there, moved by the fixed delay of the presses (rule 2).
    pub at: u64,
    /// How far the hand has gone since this touch began, in seconds of music at normal speed. Below 0 is backwards.
    /// Fractions of a step count. More than [`GONE_MAX`] either way counts as that much. A report whose value isn't a
    /// number is ignored.
    pub gone: f64,
    /// The hand is on the wheel. `false` is the release, and still carries how far the hand has gone.
    pub on: bool,
}

/// The furthest that one touch can go, in seconds of music.
pub const GONE_MAX: f64 = 100_000.0;

/// How far the edge of the wheel wants the track moved, at one moment (rules 84 to 86 of `engine/SPEC.md`).
///
/// A turn of the edge is a distance: the same turn moves the track by the same way, fast or slow. How much track one turn
/// is worth is the business of whoever sends it, and [`NUDGE`] is where we start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nudge {
    /// The output frame at which the edge is there, moved by the fixed delay of the presses (rule 2).
    pub at: u64,
    /// The whole way since the deck was made, in seconds of music at normal speed. Below 0 is backwards. It never starts
    /// again from 0. More than [`GONE_MAX`] either way counts as that much. A report whose value isn't a number is ignored.
    pub gone: f64,
}

/// How far the edge moves the track, against a hand that turns the wheel as far on its top. A quarter turn of a CDJ wheel
/// is 22 ms. The owner's hand decides the final value.
pub const NUDGE: f64 = 0.05;

/// The most that the edge can change the speed, either way. 1 is normal speed. What is more than that is lost (rule 85).
pub const NUDGE_MAX: f64 = 0.5;

/// Reports of the hand that a deck can always keep waiting, and as many of the edge. A wheel can send one each millisecond.
pub const HAND_ROOM: usize = 1000;

/// What the engine must know about the thing the hand is on. Both times are in milliseconds.
///
/// The hand is always heard `gap` plus half of `smooth` later, on top of the delay of a press (rule 57).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wheel {
    /// Between two reports that are at most this far apart, the hand goes in a straight line (rule 56).
    /// From 0.5 to 50: a value outside counts as the nearest one inside, and
    /// one that isn't a number as the one of [`Wheel::TRACKPAD`].
    pub gap: f64,
    /// The sound follows the average of the path over this time, in which the middle counts most (rule 57). From 0 to 50,
    /// like `gap`.
    pub smooth: f64,
}

impl Wheel {
    /// A trackpad or a mouse, which reports every 8 to 16.7 ms. Heard 24 ms later.
    pub const TRACKPAD: Wheel = Wheel { gap: 17.0, smooth: 14.0 };
    /// A real wheel, which reports every 1 ms. Heard 4.5 ms later.
    pub const JOG: Wheel = Wheel { gap: 1.5, smooth: 6.0 };
}

impl Default for Wheel {
    fn default() -> Wheel {
        Wheel::TRACKPAD
    }
}

/// A way from 0 to 1 without a corner, for `x` from 0 to 1. Below it is 0 and above it is 1.
///
/// Its slope is `30 x² (1 - x)²`. The slope and its own rate of change are 0 at both ends. The hand on the wheel needs it
/// three times: for the average of its path, for touch and release, and for the volume (rules 57, 59 and 61).
#[inline]
pub fn soft(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (10.0 + x * (6.0 * x - 15.0))
}

/// How long the deck's own speed takes to get to 0 when the hand comes, in milliseconds (rule 59).
pub const TOUCH_MS: f64 = 10.0;

/// How long the deck's own speed takes to get back to the tempo when the hand goes, in milliseconds (rule 59).
pub const RELEASE_MS: f64 = TOUCH_MS;

/// How long the speed of a hand that lets go while it moves takes to get to 0, in milliseconds, on every device
/// (rule 57).
pub const REST_MS: f64 = 20.0;

/// Under the hand, the volume is full from this speed on. 1 is normal speed (rule 61).
pub const HAND_SLOW: f64 = 0.6;

/// Up to this speed the filter keeps every false note out, and the volume is full (rules 61 and 62).
pub const HAND_FAST: f64 = 8.0;

/// From this speed on, the hand is silent (rule 61).
pub const HAND_SILENT: f64 = 16.0;

/// The volume under the hand at a speed, forwards or backwards. 1 is normal speed (rule 61).
///
/// 0 at a standstill, 1 between [`HAND_SLOW`] and [`HAND_FAST`], and 0 again from [`HAND_SILENT`] on. The slope and its
/// rate of change are 0 at both ends of the rise and of the fall, so a hand that turns round or trembles doesn't click.
/// A record gets quieter as it turns slower too.
#[inline]
pub fn hand_volume(speed: f64) -> f64 {
    let speed = speed.abs();
    if speed <= HAND_FAST {
        soft(speed / HAND_SLOW)
    } else if speed < HAND_SILENT {
        1.0 - soft((speed - HAND_FAST) / (HAND_SILENT - HAND_FAST))
    } else {
        // Also when the speed isn't a number.
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_follows_the_speed_the_same_in_both_directions() {
        for (speed, volume) in [(0.0, 0.0), (HAND_SLOW, 1.0), (1.0, 1.0), (HAND_FAST, 1.0), (12.0, 0.5), (16.0, 0.0)] {
            assert!((hand_volume(speed) - volume).abs() < 1e-12, "{speed}");
            assert!((hand_volume(-speed) - volume).abs() < 1e-12, "-{speed}");
        }
        for speed in [100.0, f64::INFINITY, f64::NAN] {
            assert_eq!(hand_volume(speed), 0.0, "{speed}");
        }
    }

    #[test]
    fn the_volume_never_jumps() {
        let mut before = hand_volume(-20.0);
        for i in 1..=40_000 {
            let now = hand_volume(-20.0 + f64::from(i) * 0.001);
            assert!((now - before).abs() <= 0.006, "at {i}");
            before = now;
        }
    }

    #[test]
    fn a_wheel_is_heard_within_the_time_the_spec_allows() {
        for (wheel, most) in [(Wheel::TRACKPAD, 24.0), (Wheel::JOG, 5.0), (Wheel::default(), 24.0)] {
            assert!(wheel.gap + wheel.smooth / 2.0 <= most, "{wheel:?}");
        }
    }
}
