//! The reserve of one player. One thread writes into it and the callback of the mixer's card reads. Neither waits.

use crate::Nanos;
use mixer_core::{Frame, LOUDEST};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

fn pack(frame: Frame) -> u64 {
    let [l, r] = frame.map(|x| u64::from(clean(x).to_bits()));
    (l << 32) | r
}

fn unpack(bits: u64) -> Frame {
    [f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32)]
}

/// One bad number would spoil the 48 around it, so it goes out here. The mixer has the same limits (rule 10).
pub(crate) fn clean(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 }
}

/// Frames are counted since the reserve exists, and stay in their place for one round.
#[derive(Debug)]
pub(crate) struct Reserve {
    frames: Box<[AtomicU64]>,
    written: AtomicU64,
    /// The count and the moment of the last piece in one number, so that they always belong together: the low 32 bits of
    /// the count, and the low 32 bits of the microseconds.
    mark: AtomicU64,
    /// The first frame of the newest stream. What is before it belongs to a stream that is over.
    start: AtomicU64,
    /// The first frame that the reader still needs.
    needed: AtomicU64,
    open: AtomicBool,
    lost: AtomicU64,
    longest: AtomicU64,
    /// The rate of a player that was refused, or 0.
    refused: AtomicU32,
}

/// What the reader finds at one moment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    pub(crate) written: u64,
    pub(crate) start: u64,
    pub(crate) open: bool,
    pub(crate) refused: u32,
    /// When the last piece of them arrived, in microseconds.
    moment: u32,
}

impl Look {
    /// How many frames the player has sent by `now`, counting between two pieces as well. The second number says how many
    /// of them are only counted. It is below 0 when the piece came after `now`.
    pub(crate) fn sent(&self, now: Nanos, rate: u32) -> (f64, f64) {
        let micros = ((now / 1000) as u32).wrapping_sub(self.moment) as i32;
        let since = f64::from(micros) * f64::from(rate) / 1e6;
        (self.written as f64, since)
    }
}

impl Reserve {
    /// `frames` is a power of two.
    pub(crate) fn new(frames: usize) -> Self {
        Self {
            frames: (0..frames.next_power_of_two()).map(|_| AtomicU64::new(0)).collect(),
            written: AtomicU64::new(0),
            mark: AtomicU64::new(0),
            start: AtomicU64::new(0),
            needed: AtomicU64::new(0),
            open: AtomicBool::new(false),
            lost: AtomicU64::new(0),
            longest: AtomicU64::new(0),
            refused: AtomicU32::new(0),
        }
    }

    fn place(&self, frame: u64) -> Option<&AtomicU64> {
        self.frames.get(frame as usize & (self.frames.len() - 1))
    }

    pub(crate) fn look(&self) -> Look {
        // In this order: each one was written before the one that is read first.
        let mark = self.mark.load(Ordering::Acquire);
        let written = self.written.load(Ordering::Acquire);
        let start = self.start.load(Ordering::Acquire);
        // A piece counts from the moment when its mark is there too. So everything in a look belongs together, and the same
        // two numbers always give the same sound.
        let behind = (written as u32).wrapping_sub((mark >> 32) as u32);
        Look {
            written: written.saturating_sub(u64::from(behind)),
            start,
            open: self.open.load(Ordering::Relaxed),
            refused: self.refused.load(Ordering::Relaxed),
            moment: mark as u32,
        }
    }

    /// Copies frames that were written and are still needed.
    pub(crate) fn copy(&self, from: u64, to: &mut [Frame]) {
        for (i, to) in to.iter_mut().enumerate() {
            *to = self.place(from + i as u64).map_or([0.0; 2], |x| unpack(x.load(Ordering::Relaxed)));
        }
    }

    /// Nothing before this frame is read any more.
    pub(crate) fn release(&self, before: u64) {
        self.needed.store(before, Ordering::Release);
    }

    pub(crate) fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }

    pub(crate) fn longest(&self) -> usize {
        self.longest.load(Ordering::Relaxed) as usize
    }
}

/// The player sends at another rate than the mixer works with. Its stream stays closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrongRate {
    pub player: u32,
    pub mixer: u32,
}

impl fmt::Display for WrongRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the player sends {} frames per second, and the mixer needs {}", self.player, self.mixer)
    }
}

impl std::error::Error for WrongRate {}

/// The end of a player's thread. Nothing here waits, reserves memory or asks the system, so a card's callback may use it.
#[derive(Debug)]
pub struct Feed {
    pub(crate) reserve: Arc<Reserve>,
    pub(crate) rate: u32,
    pub(crate) at: u64,
}

impl Feed {
    /// A stream begins: the player is there, or there again. What is left of an earlier one fades out and is thrown away.
    pub fn start(&mut self, rate: u32) -> Result<(), WrongRate> {
        if rate != self.rate {
            self.stop();
            self.reserve.refused.store(rate, Ordering::Relaxed);
            return Err(WrongRate { player: rate, mixer: self.rate });
        }
        self.reserve.refused.store(0, Ordering::Relaxed);
        self.reserve.start.store(self.at, Ordering::Release);
        self.reserve.open.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// The next frames, and the moment when the last of them arrived. Before [`Feed::start`], and when the mixer hasn't read
    /// for so long that they don't fit, the whole piece is lost and counted. The stream then begins again after it.
    pub fn push(&mut self, sound: &[Frame], now: Nanos) {
        if sound.is_empty() {
            return;
        }
        let r = &self.reserve;
        let n = sound.len() as u64;
        r.longest.fetch_max(n, Ordering::Relaxed);
        let used = self.at.saturating_sub(r.needed.load(Ordering::Acquire));
        if !r.open.load(Ordering::Relaxed) || used + n > r.frames.len() as u64 {
            r.lost.fetch_add(n, Ordering::Relaxed);
            r.start.store(self.at, Ordering::Release);
            return;
        }
        for (i, &x) in sound.iter().enumerate() {
            if let Some(place) = r.place(self.at + i as u64) {
                place.store(pack(x), Ordering::Relaxed);
            }
        }
        self.at += n;
        r.written.store(self.at, Ordering::Release);
        r.mark.store((u64::from(self.at as u32) << 32) | u64::from((now / 1000) as u32), Ordering::Release);
    }

    /// The device or the connection says that the player is gone. What has arrived is still used, for the fade.
    pub fn stop(&mut self) {
        self.reserve.open.store(false, Ordering::Relaxed);
    }

    /// Frames that were thrown away, because there was no room for them or no stream.
    pub fn lost(&self) -> u64 {
        self.reserve.lost()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One thread writes and another one reads, as fast as they can. Every frame arrives once, whole and in its order.
    #[test]
    #[allow(clippy::disallowed_methods)]
    fn two_threads_lose_nothing_and_mix_nothing_up() {
        const ALL: u64 = 2_000_000;
        let reserve = Arc::new(Reserve::new(1024));
        let mut feed = Feed { reserve: reserve.clone(), rate: 48_000, at: 0 };
        feed.start(48_000).unwrap();
        let number = |i: u64| [(i % 8_000_000) as f32 / 1e6, -((i % 8_000_000) as f32) / 1e6];
        let writer = std::thread::spawn(move || {
            let mut piece = Vec::new();
            while feed.at < ALL {
                let n = 1 + feed.at % 131;
                piece.clear();
                piece.extend((0..n).map(|i| number(feed.at + i)));
                let before = feed.at;
                while feed.at == before {
                    // A full reserve refuses the piece, and it is sent again.
                    feed.push(&piece, feed.at * 1000);
                    std::hint::spin_loop();
                }
            }
        });
        let (mut done, mut block) = (0, [[0.0; 2]; 97]);
        while done < ALL {
            let look = reserve.look();
            assert!((done..=done + 1024).contains(&look.written));
            let n = (look.written - done).min(97) as usize;
            reserve.copy(done, &mut block[..n]);
            for (i, x) in block[..n].iter().enumerate() {
                assert_eq!(*x, number(done + i as u64), "frame {}", done + i as u64);
            }
            done += n as u64;
            reserve.release(done);
        }
        writer.join().unwrap();
    }

    #[test]
    fn a_full_reserve_loses_the_new_piece_and_begins_again() {
        let reserve = Arc::new(Reserve::new(256));
        let mut feed = Feed { reserve: reserve.clone(), rate: 48_000, at: 0 };
        feed.push(&[[1.0; 2]; 10], 0);
        assert_eq!((feed.lost(), reserve.look().written), (10, 0), "no stream yet");
        assert!(feed.start(44_100).is_err());
        feed.start(48_000).unwrap();
        for _ in 0..3 {
            feed.push(&[[1.0; 2]; 100], 0);
        }
        let look = reserve.look();
        assert_eq!((feed.lost(), look.written, look.start), (110, 200, 200));
        reserve.release(200);
        feed.push(&[[0.5; 2]; 100], 0);
        let look = reserve.look();
        assert_eq!((look.written, look.start), (300, 200));
        drop(feed);
        assert!(!reserve.look().open);
    }

    #[test]
    fn the_moment_and_the_count_belong_together_also_when_they_go_round() {
        let reserve = Arc::new(Reserve::new(256));
        // Both counters are just before the end of their 32 bits.
        let at = u64::from(u32::MAX) - 50;
        reserve.release(at);
        let mut feed = Feed { reserve: reserve.clone(), rate: 48_000, at };
        feed.start(48_000).unwrap();
        let now = (u64::from(u32::MAX) - 100) * 1000;
        feed.push(&[[0.0; 2]; 100], now);
        let (count, since) = reserve.look().sent(now + 1_000_000, 48_000);
        assert_eq!(count, (at + 100) as f64);
        assert!((since - 48.0).abs() < 0.1, "{since}");
        assert!((reserve.look().sent(now - 1_000_000, 48_000).1 + 48.0).abs() < 0.1);
    }

    #[test]
    fn bad_numbers_stay_outside() {
        assert_eq!(unpack(pack([f32::NAN, f32::INFINITY])), [0.0, 0.0]);
        assert_eq!(unpack(pack([-100.0, 0.25])), [-LOUDEST, 0.25]);
    }
}
