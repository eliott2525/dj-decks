//! The mixer behind its gate: what the card gets for each block, and when it gets nothing.

use crate::OUTS;
use mixer_live::{LiveMixer, Nanos, Shared};
use std::sync::Arc;

/// When nothing ran for this long, the whole program stood still: it was frozen, or got no processor. A hand can have moved a
/// slider meanwhile. The clock doesn't count the time in which the computer itself sleeps, so that isn't noticed.
pub const STOOD_STILL: Nanos = 100_000_000;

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

/// What happened in one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Made {
    /// The mixer may be heard. Otherwise the block is silent, and the mixer didn't run.
    pub open: bool,
    /// It is the first one that may, so everything from before was thrown away.
    pub first: bool,
    /// The program stood still in the middle of this block, so it was made silent.
    pub stale: bool,
}

/// The mixer, its gate, and nothing that waits.
#[derive(Debug)]
pub struct Desk {
    pub mixer: LiveMixer,
    shared: Arc<Shared>,
    gate: Gate,
}

impl Desk {
    pub fn new(mixer: LiveMixer, now: Nanos) -> Self {
        Self { shared: mixer.shared(), mixer, gate: Gate::new(now) }
    }

    /// Makes the block that the card asks for at `now`. `known` is the last moment for which the controls have said where they
    /// are. `after` tells the time when the block is made.
    pub fn block(&mut self, out: &mut [f32], now: Nanos, known: Nanos, after: impl FnOnce() -> Nanos) -> Made {
        let (open, first) = self.gate.look(now, known);
        let mut made = Made { open, first, stale: false };
        if first {
            // Everything from before is old, and the outputs rise from silence.
            self.shared.card_gone();
        }
        if open {
            self.mixer.fill(&[], 0, out, OUTS, now);
            made.stale = !self.gate.is_fresh(after());
        }
        if !open || made.stale {
            out.fill(0.0);
        }
        made
    }

    /// The controls have to say where they are after this moment, before anything is heard.
    pub fn asks(&self) -> Option<Nanos> {
        self.gate.woke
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
