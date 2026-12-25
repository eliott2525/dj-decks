//! The board behind the knobs and sliders of the mixer. It speaks as the button board of the player does, with a message of
//! its own. The words are in `../../../MIXER.md`.

mod message;
mod news;
mod reader;

pub use crate::Change;
pub use message::{AGE_MAX, Choice, KEPT, KIND, KNOBS, Key, Knob, Level, Message, Orders, PLACES};
pub use news::{Fault, News};
pub use reader::Reader;
