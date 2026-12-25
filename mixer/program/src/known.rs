//! Whether the mixer knows where the hands are: what the card asks, and who answers (rule 117 of `mixer/SPEC.md`).
//!
//! The card asks with the moment at which it woke up, and stays closed until an answer is from after it. Two may answer: a
//! script or a person who types, and the board behind the real knobs. As soon as that board has said where its knobs stand,
//! only its thread opens the card. A script can't know that somebody closed a real slider.

use mixer_live::Nanos;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct Known {
    woke: AtomicU64,
    script: AtomicU64,
    /// 0: no board has ever said where its knobs stand.
    board: AtomicU64,
}

impl Known {
    /// The card needs to know where the controls are after this moment.
    pub fn ask(&self, woke: Nanos) {
        self.woke.store(woke, Ordering::Release);
    }

    /// The moment of the last question, or 0.
    pub fn asked(&self) -> Nanos {
        self.woke.load(Ordering::Acquire)
    }

    /// The controls are where the hands had them at this moment, or later. 0 as long as nobody has said it.
    pub fn at(&self) -> Nanos {
        match self.board.load(Ordering::Acquire) {
            0 => self.script.load(Ordering::Acquire),
            moment => moment,
        }
    }

    /// A script says so.
    pub fn set(&self, moment: Nanos) {
        self.script.store(moment, Ordering::Release);
    }

    /// Whether the last question has its answer, so that the mixer can be heard.
    pub fn is_open(&self) -> bool {
        self.at() > self.asked()
    }

    /// The board is there and knows its knobs. From now on, a script opens nothing. What it has opened stays open.
    pub fn meets_board(&self) {
        let script = self.script.load(Ordering::Acquire).max(1);
        let _ = self.board.compare_exchange(0, script, Ordering::AcqRel, Ordering::Acquire);
    }

    pub fn has_board(&self) -> bool {
        self.board.load(Ordering::Acquire) > 0
    }

    /// The question that the board hasn't answered yet.
    pub fn asks_board(&self) -> Option<Nanos> {
        let asked = self.asked();
        (asked > self.board.load(Ordering::Acquire)).then_some(asked)
    }

    /// The thread of the board says so. Before that, every control has to be where its knob is.
    pub fn set_by_board(&self, moment: Nanos) {
        self.board.store(moment.max(1), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_opens_nothing_once_a_board_is_known() {
        let known = Known::default();
        known.ask(100);
        assert_eq!((known.at(), known.asks_board(), known.is_open()), (0, Some(100), false));
        known.set(150);
        assert_eq!((known.at(), known.is_open()), (150, true));
        known.meets_board();
        assert_eq!((known.at(), known.asks_board()), (150, None), "the script has opened it, and the music goes on");
        known.ask(200);
        known.set(250);
        assert!(!known.is_open(), "only the board knows its sliders");
        known.set_by_board(260);
        assert_eq!((known.at(), known.asks_board()), (260, None));
        known.meets_board();
        assert_eq!(known.at(), 260);
    }
}
