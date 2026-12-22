//! Runs a deck in real time: the window on one side, the sound card on the other.
//!
//! It turns the moment of a press into output frames, hands the presses over without ever waiting, tells the window what
//! the owner is hearing now, and counts what came too late. It knows no window and no sound card: a test can be both.
//!
//! The [`Player`] follows the rules for the code that makes sound in `engine/SPEC.md`: no memory reserved or freed, no
//! lock, no system call, no panic. The clock it is given is the only exception.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

use deck_core::{Deck, Frame, Press, State, Status};

/// A moment on the computer's clock, in nanoseconds. Presses and the sound card use the same clock.
pub type Nanos = u64;

/// Puts a deck between the window and the sound card. The [`Remote`] stays with the window. The [`Player`] goes into the
/// sound card's callback. They talk through queues that never wait.
pub fn connect<D: Deck>(deck: D, rate: u32) -> (Remote, Player<D>) {
    todo!()
}

/// The sound card's side: turns the times of presses into output frames, runs the deck and watches the clock.
#[derive(Debug)]
pub struct Player<D> {
    deck: D,
}

/// The window's side.
#[derive(Debug)]
pub struct Remote {}

/// What the window can show.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Report {
    /// What the deck said after the newest block.
    pub status: Status,
    /// What was leaving the speaker at the moment asked for. Behind `status` by the delay of the sound card.
    pub heard: Heard,
    /// Blocks that took longer than the time they last. Each one can be a hole in the sound.
    pub late_blocks: u64,
    /// The slowest block so far, against the time it lasts. 1.0 is late.
    pub slowest: f64,
    /// Presses that arrived after the moment they should have taken effect.
    pub late_presses: u64,
    /// The time from a press to its effect in the speaker, in seconds, as it is now.
    pub delay: f64,
}

/// What the owner hears. Exact where a block begins. Inside a block in which something was pressed or loaded, it can be
/// off by that one block, because the deck says where it stands once for each block.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Heard {
    pub state: State,
    /// In track frames.
    pub position: f64,
    /// Which track it belongs to, as in [`Status::track`].
    pub track: u64,
}

impl<D: Deck> Player<D> {
    /// The sound card asks for the next `out.len()` frames.
    ///
    /// `clock` gives the time now. It is asked once at the beginning, and once at the end to know how long it took.
    /// `leaves` is when the card says the first of these frames will leave the speaker. Cards can be wrong about it:
    /// a time that is more than 10% of the block before away from what the blocks before it announced is not believed
    /// until 4 blocks in a row agree with each other, and until then the old one goes on. A time before now, or more than
    /// half a second ahead, never is. `None` when the card doesn't say. Then the sound is taken to leave one block after
    /// it was asked for.
    ///
    /// Blocks can have any size, and change size at any time.
    pub fn fill(&mut self, out: &mut [Frame], leaves: Option<Nanos>, clock: impl Fn() -> Nanos) {
        todo!()
    }

    /// The sound card changed, or its rate. Never called during a block. Presses the deck still holds take effect
    /// at once. Presses that are still on their way carry a time and not a frame, so they get their frame with the new card.
    pub fn set_rate(&mut self, rate: u32) {
        todo!()
    }
}

impl Remote {
    /// The owner pressed something at the moment `when`. Nothing is ever lost: when the queue is full, the press waits
    /// here, in order, and goes with the next call of [`Remote::press`] or [`Remote::report`]. Both also free the tracks that
    /// came back, so a window that isn't drawn doesn't keep them.
    pub fn press(&mut self, press: Press, when: Nanos) {
        todo!()
    }

    /// The newest report, for what is heard at the moment `now`. Also sends the presses that wait and frees the tracks
    /// that came back, so the window calls it each time it draws.
    pub fn report(&mut self, now: Nanos) -> Report {
        todo!()
    }
}
