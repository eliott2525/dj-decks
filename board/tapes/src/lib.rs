//! Pretended hands on the button board, and the messages that come out. The hands are made up here. Everything after them
//! is the real code of the board, so a tape holds exactly what a real board would have said to the same contacts.

pub mod drawing;
pub mod mixer;
mod scenes;
mod stage;
mod tape;
pub mod uf2;
mod words;

pub use scenes::{Scene, scenes};
pub use stage::{Dice, Stage, Truth};
pub use tape::{Line, Listen, Tape, Told, play};
pub use words::{news_line, story};
