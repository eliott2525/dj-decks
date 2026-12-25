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

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_live::{Blocks, input};

    /// Pieces that are missing end the old sound, and the new one begins from silence. Otherwise two sounds that don't belong
    /// together would touch each other.
    #[test]
    fn a_hole_ends_the_old_sound() {
        let plays = |hole: u64| {
            let blocks = Blocks { piece: 256, card: 128, late: 480 };
            let (feed, mut inlet) = input(48_000, blocks);
            let mut receiver = Receiver::new(feed);
            receiver.begin(48_000).unwrap();
            let mut all = Vec::new();
            for block in 0..200_u64 {
                let now = block * 128 * 1_000_000_000 / 48_000;
                if block.is_multiple_of(2) {
                    let after = block >= 100;
                    let number = block * 128 + if after { hole } else { 0 };
                    let jumps = receiver.piece(number, &[[if after { -0.5 } else { 0.5 }; 2]; 256], now);
                    assert_eq!(jumps, block == 100 && hole > 0);
                }
                let mut out = [[0.0; 2]; 128];
                inlet.read(&mut out, now);
                all.extend(out.map(|x| x[0]));
            }
            (inlet.stops(), all)
        };
        assert_eq!(plays(0).0, 0);
        let (stops, all) = plays(256);
        assert_eq!(stops, 1);
        let last = all.iter().rposition(|x| *x > 0.0).unwrap();
        assert!(all[last] < 0.01 && all[last + 1] == 0.0, "{} and {}", all[last], all[last + 1]);
    }
}
