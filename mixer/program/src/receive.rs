//! What happens with the pieces of one player, whoever reads them.

use mixer_core::Frame;
use mixer_live::{Feed, Nanos, WrongRate};

/// One player and its way into the mixer.
#[derive(Debug)]
pub struct Receiver {
    feed: Feed,
    rate: u32,
    expected: Option<u64>,
}

impl Receiver {
    pub fn new(feed: Feed) -> Self {
        Self { feed, rate: 0, expected: None }
    }

    /// A connection begins.
    pub fn begin(&mut self, rate: u32) -> Result<(), WrongRate> {
        (self.rate, self.expected) = (rate, None);
        self.feed.start(rate)
    }

    /// The next piece, the number of its first frame, and when it was there. Says whether pieces are missing before it. What
    /// comes then doesn't follow what was there, so the old sound ends first.
    pub fn piece(&mut self, number: u64, sound: &[Frame], now: Nanos) -> bool {
        let jump = self.expected.is_some_and(|expected| expected != number);
        if jump {
            let _ = self.feed.start(self.rate);
        }
        self.expected = Some(number.wrapping_add(sound.len() as u64));
        self.feed.push(sound, now);
        jump
    }

    /// The connection is over.
    pub fn end(&mut self) {
        self.feed.stop();
    }

    /// Frames that were thrown away, because there was no room for them.
    pub fn lost(&self) -> u64 {
        self.feed.lost()
    }
}
