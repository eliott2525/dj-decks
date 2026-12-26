//! A pretend sound card on the real clock: four outputs, and nothing in. It has room for two blocks. While one plays, the
//! thread wakes up to make the next, and has as long as one block lasts.

use crate::clock::{Clock, nanos};
use crate::hands::Known;
use mixer_live::{Nanos, Shared};
use mixer_program::OUTS;
use mixer_program::desk::Desk;
use mixer_program::tape::{GONE, NOTICED, Tape, flags};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// Whether somebody has pulled the pretend card out.
pub const THERE: u8 = 0;
/// The driver says so.
pub const OUT: u8 = 1;
/// Nobody says anything. It only stops asking.
pub const STALLED: u8 = 2;

/// What the card tells others.
#[derive(Debug, Default)]
pub struct Told {
    /// Blocks that weren't ready in time.
    pub late: AtomicU64,
    /// Blocks for which there was no time at all.
    pub left_out: AtomicU64,
    /// Those of both kinds that would have been ready if the computer had woken up the thread in time. It is raised before the
    /// other two, and read after them.
    pub overslept: AtomicU64,
    /// Blocks of silence, because nobody knew where the controls are.
    pub closed: AtomicU64,
    /// Whether the mixer may be heard now.
    pub open: AtomicBool,
    /// [`THERE`], [`OUT`] or [`STALLED`]. Whoever tests this program sets it.
    pub card: AtomicU8,
}

/// What a test wants to look at later.
pub struct Tapes {
    pub out: Tape,
    pub desk: Tape,
    pub turns: Tape,
    /// Where each control was in the last entry of `turns`.
    told: Vec<u32>,
}

impl Tapes {
    pub fn new(out: Tape, desk: Tape, turns: Tape) -> Self {
        Self { out, desk, turns, told: Vec::new() }
    }
}

pub struct Card {
    pub desk: Desk,
    pub shared: Arc<Shared>,
    pub known: Arc<Known>,
    pub told: Arc<Told>,
    pub clock: Clock,
    pub rate: u32,
    pub block: usize,
    /// How much too fast its clock is, in millionths.
    pub drift: i32,
    /// Frames that each player has lost for want of room.
    pub lost: [Arc<AtomicU64>; 2],
    pub tapes: Option<Tapes>,
}

/// Whether the computer alone is the reason that a block wasn't ready. The thread was `asleep` before its moment came, was
/// `woken` so much later, and then needed less time than that to make it.
fn overslept(asleep: bool, woken: Nanos, making: Nanos) -> bool {
    asleep && woken > making
}

impl Card {
    /// Asks for one block after the other, for as long as the program runs.
    pub fn play(mut self) {
        let block = self.block as u64;
        let mut out = vec![0.0; self.block * OUTS];
        let start = self.clock.now();
        let moment = |block_number: u64| start.saturating_add(nanos(block_number * block, self.rate, self.drift));
        let mut number = 0;
        // What the card was at the last block, and whether the driver has said something since.
        let (mut was, mut gone) = (THERE, 0);
        loop {
            let asleep = self.clock.now() < moment(number);
            self.clock.sleep_until(moment(number));
            let now = self.clock.now();
            // The block before has played to its end. A real card goes on with the first one that can still be in time.
            let mut left_out = 0;
            while now >= moment(number + 1) {
                number += 1;
                left_out += 1;
            }
            let card = self.told.card.load(Ordering::Relaxed);
            if card != THERE {
                if card == OUT && was != OUT {
                    self.shared.card_gone();
                    gone = GONE;
                }
                was = card;
                number += 1;
                continue;
            }
            was = card;
            if asleep {
                self.told.overslept.fetch_add(left_out, Ordering::Relaxed);
            }
            self.told.left_out.fetch_add(left_out, Ordering::Release);
            let made = self.desk.block(&mut out, now, self.known.at(), || self.clock.now());
            self.told.open.store(made.open, Ordering::Relaxed);
            if let Some(woke) = self.desk.asks() {
                self.known.ask(woke);
            }
            if !made.open {
                self.told.closed.fetch_add(1, Ordering::Relaxed);
            }
            let ready = self.clock.now();
            if ready > moment(number + 1) {
                if overslept(asleep, now.saturating_sub(moment(number)), ready.saturating_sub(now)) {
                    self.told.overslept.fetch_add(1, Ordering::Relaxed);
                }
                self.told.late.fetch_add(1, Ordering::Release);
            }
            if let Some(tapes) = &mut self.tapes {
                if made.open {
                    // Not before the first block that was heard, because until then no control was read.
                    tapes.told.resize(self.desk.mixer.told().count(), f32::NAN.to_bits());
                    for (place, ((_, value), told)) in self.desk.mixer.told().zip(&mut tapes.told).enumerate() {
                        if value.to_bits() != *told {
                            *told = value.to_bits();
                            tapes.turns.numbers([number, place as u64, 0, u64::from(*told)], &[]);
                        }
                    }
                }
                let [a, b] = self.desk.mixer.noticed();
                let lost = self.lost.each_ref().map(|lost| lost.load(Ordering::Relaxed));
                let noticed = [a[0], a[1], b[0], b[1], lost[0], lost[1], 0, 0];
                tapes.desk.numbers([number, now, NOTICED as u64, flags(made) | gone], &noticed);
                // The moment at which the card gets it. For a block that was frozen halfway, that is after it woke up.
                tapes.out.write([number, self.clock.now(), block, u64::from(made.open)], &out);
            }
            if made.open {
                gone = 0;
            }
            number += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_computer_is_the_reason_only_when_it_took_more_time_than_the_block() {
        // A block lasts 2.67 ms. The thread was woken up 2.6 ms late, and made it in 0.1 ms.
        assert!(overslept(true, 2_600_000, 100_000));
        // It was woken up nearly in time and needed 2.4 ms, whatever the reason.
        assert!(!overslept(true, 310_000, 2_400_000));
        // The block before took so long that it had no time to sleep.
        assert!(!overslept(false, 2_600_000, 100_000));
    }
}
