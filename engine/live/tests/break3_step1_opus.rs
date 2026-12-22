//! Third attack on step 1: the count of late blocks. The owner plays for 30 minutes and looks at this one number, so it
//! may not stay at 0 when the card had nothing to play, and it may not grow when nothing was wrong.

use deck_core::{Deck, Frame, Loaded, SILENCE, Stamped, State, Status};
use deck_live::{Nanos, Player, connect};

const RATE: u64 = 48_000;
/// The work for one block, far below its length.
const WORK: Nanos = 200_000;

/// A deck that only counts its frames.
struct Quiet(u64);

impl Deck for Quiet {
    fn press(&mut self, _stamp: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.0 += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.0, state: State::Playing, position: self.0 as f64, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

/// One block: when the thread woke up, and when the card says that the block leaves.
fn block(player: &mut Player<Quiet>, size: u64, woke: Nanos, leaves: Nanos) {
    let mut out = [SILENCE; 2048];
    let calls = std::cell::Cell::new(0);
    player.fill(&mut out[..size as usize], Some(leaves), || woke + WORK * calls.replace(calls.get() + 1).min(1));
}

/// Plays `count` blocks on a card with 10 ms of its own delay. For each block, `card` gives how late the thread wakes up,
/// and how many blocks the card left out just before. Gives the count of late blocks.
fn late_blocks(size: u64, count: u64, card: impl Fn(u64) -> (Nanos, u64)) -> u64 {
    let length = size * 1_000_000_000 / RATE;
    let (mut remote, mut player) = connect(Quiet(0), RATE as u32);
    let mut asked = 1_000_000_000;
    for i in 0..count {
        let (wakes_late, left_out) = card(i);
        asked += length * (1 + left_out);
        block(&mut player, size, asked + wakes_late, asked + length + 10_000_000);
    }
    remote.report(asked).late_blocks
}

/// SPEC.md: a block is late "when the card jumped ahead because nothing was ready". This is how a computer that is busy
/// makes a hole. The thread of the card wakes up almost one block too late, so the card finds nothing ready for the next
/// block and leaves it out. After that all is as before. The card's own times jump by a whole block, and the owner
/// hears the hole, so the count can't stay at 0. It must not matter how late the thread was before the hole.
#[test]
fn a_hole_after_a_thread_that_wakes_late_is_counted() {
    let mut missed = Vec::new();
    for size in [128, 256, 512] {
        let length = size * 1_000_000_000 / RATE;
        for percent in [0, 25, 60, 80, 100] {
            let late = late_blocks(size, 60, |i| match i {
                20 => (length * percent / 100, 0),
                21 => (0, 1),
                _ => (0, 0),
            });
            if late == 0 {
                missed.push((size, percent));
            }
        }
    }
    assert!(missed.is_empty(), "holes with a count of 0, as (block, how late in %): {missed:?}");
}

/// The same promise for sound that stutters: the card leaves out one block in three, for 2, 5 and 20 seconds. The longer
/// it lasts, the worse it sounds, so the count can't go back to 0 for the longer ones.
#[test]
fn a_long_stutter_is_counted() {
    let counts = [400, 1000, 4000].map(|end| late_blocks(256, end + 50, |i| (0, u64::from(i < end && i % 3 == 2))));
    assert!(counts.iter().all(|&late| late > 0), "{counts:?}");
}

/// The other direction. Nothing is wrong here: each block is ready before its moment and the card leaves nothing out. But
/// the thread wakes up at any moment of the block, the card's times are up to 50 us wrong, its clock is 0.05% off, and
/// the blocks change in size. The count stays 0, also for the first blocks after the card opens and after a change of card.
#[test]
fn a_nervous_but_healthy_card_counts_nothing() {
    let mut dice = 88_172_645_463_325_252_u64;
    let mut below = |n: u64| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        dice % n
    };
    for night in 0..60 {
        let (mut remote, mut player) = connect(Quiet(0), RATE as u32);
        let frame_ns = 1e9 / RATE as f64 * if night % 2 == 0 { 1.0005 } else { 0.9995 };
        let mut start = 1_000_000_000;
        for _card in 0..4 {
            let delay = 1_000_000 + below(200_000_000);
            let mut frame = 0;
            for _ in 0..500 {
                let size = if night % 3 == 0 { 256 } else { 64 + below(1000) };
                let length = (size as f64 * frame_ns) as u64;
                // The card asks one block of the biggest size and its own delay before the block leaves.
                let asked = start + (frame as f64 * frame_ns) as u64;
                let (woke, leaves) = (asked + below(length * 9 / 10), asked + 22_200_000 + delay);
                block(&mut player, size, woke, leaves + below(100_000) - 50_000);
                frame += size;
            }
            assert_eq!(remote.report(start).late_blocks, 0, "night {night}");
            // The next card opens half a second later.
            start += (frame as f64 * frame_ns) as u64 + 500_000_000;
            player.set_rate(RATE as u32);
        }
    }
}
