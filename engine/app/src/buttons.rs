//! Turns keys into presses.

use deck_core::Press;

/// The keys that do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Play and pause.
    Space,
    /// Cue, held or tapped.
    C,
    /// Quantize, on and off.
    Q,
}

/// Which keys are down, and whether quantize is on.
#[derive(Debug, Default)]
pub struct Buttons {}

impl Buttons {
    /// Nothing is down. Quantize starts off, as in a new deck.
    pub fn new() -> Buttons {
        todo!()
    }

    /// A key went down. `None` when it was down already: a computer repeats a key that is held.
    pub fn down(&mut self, key: Key) -> Option<Press> {
        todo!()
    }

    /// A key came up. Only Cue does something then. `None` when it wasn't down.
    pub fn up(&mut self, key: Key) -> Option<Press> {
        todo!()
    }

    /// The window lost the keyboard, so we won't hear about keys that come up from now on. All keys count as up: a held
    /// Cue is released.
    pub fn focus_lost(&mut self) -> Option<Press> {
        todo!()
    }

    /// Whether quantize is on.
    pub fn quantize(&self) -> bool {
        todo!()
    }
}
