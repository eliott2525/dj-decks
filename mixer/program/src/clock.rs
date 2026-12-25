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

/// How long so many frames last.
pub fn nanos(frames: u64, rate: u32) -> Nanos {
    let nanos = u128::from(frames) * 1_000_000_000 / u128::from(rate.max(1));
    Nanos::try_from(nanos).unwrap_or(Nanos::MAX)
}
