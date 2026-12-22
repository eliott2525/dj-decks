//! Counts the blocks that the card left out because nothing was ready.
//!
//! A card says for each block when it leaves the speaker. Without a hole, the next block leaves exactly when this one
//! ends. When the card leaves a block out, its times jump ahead. But they also jump when headphones with a longer delay
//! come in, and then nothing is missing. The delay tells the two apart: it is the time between waking us up and the
//! moment the block leaves. After a hole it is the same as before. With new headphones it has grown by the whole jump.

use crate::Nanos;
use crate::clock::MAX_CARD_DELAY_NS;

/// A jump longer than this is a sleep of the computer.
const SLEEP_NS: f64 = 2e9;
/// The card's times may be this much off without being a jump, in parts of a block and in nanoseconds.
const TOLERANCE: f64 = 0.25;
const TOLERANCE_NS: f64 = 250_000.0;
/// So many blocks must agree before a jump counts. A card sometimes gives one or two wrong times.
const SURE: u32 = 4;
/// The thread wakes up a little late, each time by another amount. The longest delay among so many blocks is the real one.
const DELAYS: usize = 32;
/// After so many blocks without a possible time, the old times say nothing any more.
const LOST: u32 = 100;

/// A jump that isn't sure yet.
#[derive(Debug, Clone, Copy)]
struct Jump {
    /// How far the card's times went ahead. Below zero when they went back.
    by: f64,
    /// When the next block leaves, if the jump is real.
    next: f64,
    /// Blocks that agree with it.
    blocks: u32,
    longest_delay: f64,
    /// The length of the shorter block of the two around the jump.
    unit: f64,
    /// The block before the jump was already counted as late: it made this hole.
    after_late: bool,
    /// When the first block after the jump woke up.
    woke: Nanos,
}

/// What one block showed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Seen {
    /// Blocks that the card left out some moments ago. Now we are sure.
    pub left_out: u64,
    /// When the first block after those left-out blocks woke up.
    pub hole_at: Option<Nanos>,
    /// The moment this block leaves, when we can believe it. A block that is ready later than this is late.
    pub leaves: Option<Nanos>,
}

#[derive(Debug)]
pub(crate) struct Holes {
    ns_per_frame: f64,
    origin: Nanos,
    /// When the next block leaves if nothing jumps. `None` as long as we don't know.
    next: Option<f64>,
    last_length: f64,
    without_time: u32,
    delays: [f64; DELAYS],
    delay_at: usize,
    jump: Option<Jump>,
}

impl Holes {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            ns_per_frame: 1e9 / f64::from(rate.max(1)),
            origin: 0,
            next: None,
            last_length: 0.0,
            without_time: 0,
            delays: [0.0; DELAYS],
            delay_at: 0,
            jump: None,
        }
    }

    /// One block, with the time the card gave for it. `after_late` says that the block before was counted as late.
    pub(crate) fn block(&mut self, woke: Nanos, leaves: Option<Nanos>, frames: u64, after_late: bool) -> Seen {
        let length = frames as f64 * self.ns_per_frame;
        let last_length = std::mem::replace(&mut self.last_length, length);
        let tolerance = (length.min(last_length) * TOLERANCE).max(TOLERANCE_NS);
        let in_line = |t: Nanos| self.next.is_some_and(|next| (since(t, self.origin) - next).abs() <= tolerance);
        // A block can't leave before we are asked for it, unless we woke up after its moment. Then it is in line.
        let possible = |t: &Nanos| (woke..=woke.saturating_add(MAX_CARD_DELAY_NS)).contains(t) || in_line(*t);
        let Some(leaves) = leaves.filter(possible) else {
            self.without_time += 1;
            if self.without_time > LOST {
                (self.next, self.jump) = (None, None);
            }
            self.next = self.next.map(|next| next + length);
            self.jump = self.jump.map(|jump| Jump { next: jump.next + length, ..jump });
            return Seen::default();
        };
        self.without_time = 0;
        let delay = since(leaves, woke);
        let Some(next) = self.next else {
            self.origin = leaves;
            self.next = Some(length);
            self.delays = [delay; DELAYS];
            return Seen { left_out: 0, hole_at: None, leaves: Some(leaves) };
        };
        let at = since(leaves, self.origin);
        let unit = length.min(last_length);

        if (at - next).abs() <= tolerance {
            self.jump = None;
            self.next = Some(at + length);
            self.remember(delay);
            return Seen { left_out: 0, hole_at: None, leaves: Some(leaves) };
        }
        let new = |by| Jump { by, next: at + length, blocks: 1, longest_delay: delay, unit, after_late, woke };
        let (jump, sure) = match self.jump {
            // The first block after a jump, or one more time that fits nothing.
            None => (new(at - next), None),
            Some(old) if at < old.next - tolerance => (new(at - next), None),
            // The card jumps ahead once more. So the jump before was real, and it counts now.
            Some(old) if at > old.next + tolerance => (new(at - old.next), Some(old)),
            Some(old) => {
                let longest_delay = old.longest_delay.max(delay);
                (Jump { next: at + length, blocks: old.blocks + 1, longest_delay, ..old }, None)
            }
        };
        if let Some(old) = sure {
            // From here on, the place before the new jump is the one to compare with.
            self.next = Some(at - jump.by + length);
            self.jump = Some(jump);
            let left_out = self.count(old);
            return Seen { left_out, hole_at: (left_out > 0).then_some(old.woke), leaves: None };
        }
        if jump.blocks >= SURE {
            self.next = Some(jump.next);
            self.jump = None;
            let left_out = self.count(jump);
            return Seen { left_out, hole_at: (left_out > 0).then_some(jump.woke), leaves: Some(leaves) };
        }
        self.next = Some(next + length);
        self.jump = Some(jump);
        Seen::default()
    }

    /// The jump is real. Was it a hole, or only another delay?
    fn count(&mut self, jump: Jump) -> u64 {
        let usual = self.delays.iter().copied().fold(f64::MIN, f64::max);
        let longer = (jump.longest_delay - usual).max(0.0);
        if jump.by < 0.0 || longer > jump.unit * TOLERANCE {
            self.delays = [jump.longest_delay; DELAYS];
        }
        let missing = jump.by - longer;
        if missing <= 0.0 || missing > SLEEP_NS {
            return 0;
        }
        let blocks = (missing / jump.unit.max(1.0)).round() as u64;
        blocks.saturating_sub(u64::from(jump.after_late))
    }

    fn remember(&mut self, delay: f64) {
        if let Some(slot) = self.delays.get_mut(self.delay_at) {
            *slot = delay;
        }
        self.delay_at = (self.delay_at + 1) % DELAYS;
    }
}

fn since(time: Nanos, start: Nanos) -> f64 {
    (i128::from(time) - i128::from(start)) as f64
}
