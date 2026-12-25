//! The board behind the knobs and sliders of the mixer. It speaks as the button board of the player does, with a message of
//! its own. The words are in `../../../MIXER.md`.

mod message;
mod news;

pub use message::{AGE_MAX, Change, Choice, KEPT, KIND, KNOBS, Key, Knob, Level, Message, Orders, PLACES};
pub use news::{Fault, News};
