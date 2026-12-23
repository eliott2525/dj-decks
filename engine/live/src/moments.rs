//! The output frames at which the deck can jump: where a press, a touch or a release takes effect (rules 72 and 90).

/// How many moments can wait. More than that in one delay is more than fingers can do. What finds no room is forgotten:
/// then only the screen is less exact, for one block.
const ROOM: usize = 64;

#[derive(Debug)]
pub(crate) struct Moments {
    waiting: [Option<u64>; ROOM],
}

impl Moments {
    pub(crate) fn new() -> Moments {
        Moments { waiting: [None; ROOM] }
    }

    pub(crate) fn add(&mut self, at: u64) {
        if self.waiting.contains(&Some(at)) {
            return;
        }
        if let Some(free) = self.waiting.iter_mut().find(|slot| slot.is_none()) {
            *free = Some(at);
        }
    }

    /// The first moment from `from` on and before `end`.
    pub(crate) fn first_in(&self, from: u64, end: u64) -> Option<u64> {
        self.waiting.iter().flatten().copied().filter(|at| (from..end).contains(at)).min()
    }

    pub(crate) fn forget_before(&mut self, frame: u64) {
        for slot in &mut self.waiting {
            if slot.is_some_and(|at| at < frame) {
                *slot = None;
            }
        }
    }
}
