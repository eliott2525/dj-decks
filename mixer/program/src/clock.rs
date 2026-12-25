//! The one clock of this program.

use mixer_live::Nanos;
use std::time::{Duration, Instant};

/// Counts from the start of the program, and never jumps back. It goes on while the program is frozen.
#[derive(Debug, Clone, Copy)]
pub struct Clock(Instant);

impl Clock {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    pub fn now(self) -> Nanos {
        Nanos::try_from(self.0.elapsed().as_nanos()).unwrap_or(Nanos::MAX)
    }

    /// Returns at once when the moment is over.
    pub fn sleep_until(self, moment: Nanos) {
        std::thread::sleep(Duration::from_nanos(moment.saturating_sub(self.now())));
    }
}

/// How long so many frames last for a card whose clock is `drift` millionths too fast.
pub fn nanos(frames: u64, rate: u32, drift: i32) -> Nanos {
    let millionths = u128::from(1_000_000_u32.saturating_add_signed(drift).max(1));
    let nanos = u128::from(frames) * 1_000_000_000_000_000 / (u128::from(rate.max(1)) * millionths);
    Nanos::try_from(nanos).unwrap_or(Nanos::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_that_is_too_fast_has_shorter_seconds() {
        assert_eq!(nanos(48_000, 48_000, 0), 1_000_000_000);
        assert_eq!(nanos(48_000 * 7200, 48_000, 100), 7_199_280_071_992);
        assert_eq!(nanos(48_000, 48_000, -100), 1_000_100_010);
    }
}
