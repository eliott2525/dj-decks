//! A pretend sound card on the real clock: four outputs, and nothing in. It has room for two blocks. While one plays, the
//! thread wakes up to make the next, and has as long as one block lasts.

use crate::clock::{Clock, nanos};
use crate::hands::Known;
use crate::tape::Tape;
use mixer_live::{LiveMixer, Nanos, Shared};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The room and the headphones, left and right.
pub const OUTS: usize = 4;

/// When nothing ran for this long, the whole program stood still: it was frozen, or got no processor. A hand can have moved a
/// slider meanwhile. The clock doesn't count the time in which the computer itself sleeps, so that isn't noticed.
const STOOD_STILL: Nanos = 100_000_000;

/// What the card tells others.
#[derive(Debug, Default)]
pub struct Told {
    /// Blocks that weren't ready in time.
    pub late: AtomicU64,
    /// Blocks for which there was no time at all.
    pub left_out: AtomicU64,
    /// Blocks of silence, because nobody knew where the controls are.
    pub closed: AtomicU64,
    /// Whether the mixer may be heard now.
    pub open: AtomicBool,
}

/// Decides whether the mixer may be heard. After a start and after a standstill, it may not until the controls have said again
/// where they are. Otherwise a slider that was closed in the meantime would still let its track through.
#[derive(Debug)]
struct Gate {
    /// When the program woke up, as long as the controls haven't said anything since.
    woke: Option<Nanos>,
    last: Nanos,
}

impl Gate {
    fn new(now: Nanos) -> Self {
        Self { woke: Some(now), last: now }
    }

    /// Whether the block that is made now may be heard, and whether it is the first one that may.
    fn look(&mut self, now: Nanos, known: Nanos) -> (bool, bool) {
        if now.saturating_sub(self.last) > STOOD_STILL {
            self.woke = Some(now);
        }
        self.last = now;
        let opens = self.woke.take_if(|woke| known > *woke).is_some();
        (self.woke.is_none(), opens)
    }

    /// Whether a block that was begun at the last look came in time to be heard.
    fn is_fresh(&self, now: Nanos) -> bool {
        now.saturating_sub(self.last) <= STOOD_STILL
    }
}

pub struct Card {
    pub mixer: LiveMixer,
    pub shared: Arc<Shared>,
    pub known: Arc<Known>,
    pub told: Arc<Told>,
    pub clock: Clock,
    pub rate: u32,
    pub block: usize,
    pub tape: Option<Tape>,
}

impl Card {
    /// Asks for one block after the other, for as long as the program runs.
    pub fn play(mut self) {
        let block = self.block as u64;
        let mut out = vec![0.0; self.block * OUTS];
        let start = self.clock.now();
        let mut gate = Gate::new(start);
        let moment = |block_number: u64| start.saturating_add(nanos(block_number * block, self.rate));
        let mut number = 0;
        loop {
            self.clock.sleep_until(moment(number));
            let now = self.clock.now();
            // The block before has played to its end. A real card goes on with the first one that can still be in time.
            let mut left_out = 0;
            while now >= moment(number + 1) {
                number += 1;
                left_out += 1;
            }
            self.told.left_out.fetch_add(left_out, Ordering::Relaxed);
            let (open, first) = gate.look(now, self.known.at());
            self.told.open.store(open, Ordering::Relaxed);
            if let Some(woke) = gate.woke {
                self.known.ask(woke);
            }
            if first {
                // Everything from before is old, and the outputs rise from silence.
                self.shared.card_gone();
            }
            if open {
                self.mixer.fill(&[], 0, &mut out, OUTS, now);
                if !gate.is_fresh(self.clock.now()) {
                    // It was frozen in the middle of this block.
                    out.fill(0.0);
                }
            } else {
                out.fill(0.0);
                self.told.closed.fetch_add(1, Ordering::Relaxed);
            }
            if self.clock.now() > moment(number + 1) {
                self.told.late.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(tape) = &self.tape {
                // The moment at which the card gets it. For a block that was frozen halfway, that is after it woke up.
                tape.write([number, self.clock.now(), block, u64::from(open)], &out);
            }
            number += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Nanos = 1_000_000;

    #[test]
    fn nothing_is_heard_before_the_controls_are_known() {
        let mut gate = Gate::new(0);
        assert_eq!(gate.look(3 * MS, 0), (false, false));
        assert_eq!(gate.look(6 * MS, 0), (false, false));
        assert_eq!(gate.look(9 * MS, 7 * MS), (true, true));
        assert_eq!(gate.look(12 * MS, 7 * MS), (true, false), "a hand that rests needs no news");
    }

    #[test]
    fn after_a_standstill_the_controls_are_read_again() {
        let mut gate = Gate::new(0);
        assert_eq!(gate.look(3 * MS, 2 * MS), (true, true));
        // Late, but not that late.
        assert_eq!(gate.look(103 * MS, 2 * MS), (true, false));
        assert_eq!(gate.look(3103 * MS, 102 * MS), (false, false), "it was frozen for 3 s");
        // Read before it woke up: a slider that was closed meanwhile isn't in it.
        assert_eq!(gate.look(3106 * MS, 3103 * MS), (false, false));
        assert_eq!(gate.look(3109 * MS, 3104 * MS), (true, true));
    }

    #[test]
    fn a_block_that_was_frozen_halfway_isnt_heard() {
        let mut gate = Gate::new(0);
        gate.look(3 * MS, 2 * MS);
        assert!(gate.is_fresh(5 * MS));
        assert!(!gate.is_fresh(2000 * MS));
    }
}
