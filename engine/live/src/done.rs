use deck_core::ROOM;
use std::collections::VecDeque;

/// Knows how many presses the deck has done (rule 22a). A press can wait in the deck for much longer than usual: after a
/// very long block, or while the times of the card are unsure. No time and no number of blocks tells when it was done.
#[derive(Debug)]
pub(crate) struct Done {
    /// The presses that the deck took and hasn't done yet, in order: the frame, and the number of the press.
    waiting: VecDeque<(u64, u64)>,
    taken: u64,
    done: u64,
}

impl Done {
    /// All memory is reserved here.
    pub(crate) fn new() -> Done {
        Done { waiting: VecDeque::with_capacity(ROOM), taken: 0, done: 0 }
    }

    /// The deck took the next press, for the frame `at`.
    pub(crate) fn took(&mut self, at: u64) {
        self.taken = self.taken.saturating_add(1);
        let (at, press) = (self.waiting.back().map_or(at, |last| last.0.max(at)), self.taken);
        // A deck can have more room than it must have. Then the last two count as done together, never too early.
        if self.waiting.len() >= ROOM
            && let Some(last) = self.waiting.back_mut()
        {
            *last = (at, press);
        } else {
            self.waiting.push_back((at, press));
        }
    }

    /// The deck has made each frame before this one.
    pub(crate) fn made(&mut self, frame: u64) {
        while let Some((_, press)) = self.waiting.pop_front_if(|(at, _)| *at < frame) {
            self.done = press;
        }
    }

    /// The deck did at once all that it held (rule 26).
    pub(crate) fn all(&mut self) {
        self.waiting.clear();
        self.done = self.taken;
    }

    /// How many presses the deck has done, since the start.
    pub(crate) fn count(&self) -> u64 {
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_is_done_when_its_frame_was_made() {
        let mut done = Done::new();
        done.took(10);
        // An earlier frame than the press before it counts as the same one (rule 3).
        done.took(5);
        done.took(20);
        for (frame, count) in [(0, 0), (6, 0), (10, 0), (11, 2), (20, 2), (21, 3), (500, 3)] {
            done.made(frame);
            assert_eq!(done.count(), count, "at {frame}");
        }
        done.took(600);
        done.all();
        assert_eq!(done.count(), 4);
        done.made(700);
        assert_eq!(done.count(), 4);
    }

    #[test]
    fn a_deck_with_more_room_is_never_ahead_of_itself() {
        let mut done = Done::new();
        for press in 0..2 * ROOM as u64 {
            done.took(100 + press);
        }
        assert_eq!(done.waiting.len(), ROOM);
        done.made(100 + ROOM as u64);
        assert_eq!(done.count(), ROOM as u64 - 1);
        done.made(100 + 2 * ROOM as u64 - 1);
        assert_eq!(done.count(), ROOM as u64 - 1);
        done.made(100 + 2 * ROOM as u64);
        assert_eq!(done.count(), 2 * ROOM as u64);
    }
}
