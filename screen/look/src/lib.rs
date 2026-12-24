//! What the parts of the screen share: what is true now, what comes in, what they ask for, the colours and the icons. The
//! rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

pub mod card;
pub mod icons;
pub mod parts;
mod scene;
mod seen;
pub mod theme;
mod touch;

pub use scene::{Bars, Deck, OnDeck, Other, Scene};
pub use seen::{ListSeen, Open, QuestionSeen, Screen, Seen};
pub use touch::Keys;

use deck_catalogue::SongId;
use deck_controls::{Act, Button};

/// What a finger or a mouse does on the glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finger {
    Down,
    Move,
    Up,
    /// The finger was taken away by the system. It does what is needed to end, and presses nothing.
    Cancel,
}

/// What comes to the screen. Buttons that work on the sound never come here: they go to the deck at once (rule P1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    /// One of the buttons for which [`Button::is_sound`] is false, down (`true`) or up.
    Button(Button, bool),
    /// The big knob: steps, clockwise is above 0, and how many steps a second the hand makes.
    Turn { steps: i32, rate: f32 },
    /// In steps of the panel. One finger at a time: the program leaves out the others.
    Touch(Finger, f32, f32),
}

/// What the screen asks the program to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wish {
    /// A key on the glass that works on the sound.
    Sound(Act),
    /// Put this song on the deck. The question was already answered.
    Load(SongId),
    /// The screen shows this song, or will soon, and has no cover for it. The answer is [`News::Cover`].
    Cover(SongId),
    /// The same for the small waveform. The answer is [`News::Small`].
    Small(SongId),
    /// Ask the owner for a folder of music. Only when [`Scene::can_open`].
    Open,
}

/// Where to go after an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Stay,
    Wave,
}
