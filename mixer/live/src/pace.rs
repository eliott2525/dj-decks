//! How much faster or slower a player is read, so that its reserve stays at the line.

/// The most that the speed changes: 1 part in 1,000, which is 1.7 hundredths of a semitone. The clocks of two devices differ
/// by much less.
pub const FASTEST: f64 = 1e-3;

/// How quickly it answers, per second. After a change of the clock it needs about 10 seconds.
const QUICK: f64 = 0.5;

/// The reserve is looked at through a follower of this many seconds, because pieces come a little early or late.
const CALM: f64 = 0.2;

#[derive(Debug, Clone, Default)]
pub(crate) struct Pace {
    /// What it has learned about the clock. It stays while the player is gone.
    clock: f64,
    far: f64,
    now: f64,
}

impl Pace {
    /// The player starts at the line.
    pub(crate) fn begin(&mut self) {
        self.far = 0.0;
        self.now = self.clock;
    }

    /// How much faster than 1 to read. Below 0 is slower.
    pub(crate) fn now(&self) -> f64 {
        self.now
    }

    /// The reserve is `far` frames above the line, and the next block lasts for `seconds`.
    pub(crate) fn see(&mut self, far: f64, seconds: f64, rate: u32) {
        if !far.is_finite() {
            return;
        }
        let rate = f64::from(rate);
        self.far += (far - self.far) * seconds / (CALM + seconds);
        let clock = (self.clock + QUICK * QUICK / rate * self.far * seconds).clamp(-FASTEST, FASTEST);
        let wish = clock + 2.0 * QUICK / rate * self.far;
        self.now = wish.clamp(-FASTEST, FASTEST);
        // At its limit the speed says nothing about the clock. Learning from it would go too far, and seconds later the
        // reserve would be too small.
        if self.now == wish {
            self.clock = clock;
        }
    }
}
