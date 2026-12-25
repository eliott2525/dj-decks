//! The message between the button board and the player, and the rules for reading it. The words are in `../SPEC.md`.
//!
//! The board uses [`Message::write`] and [`Orders::read`]. The player gives everything that comes over the cable to a
//! [`Reader`], and gets [`News`] back: which button went down, when, and what went wrong. Nothing in here knows about USB,
//! files, threads or a clock.
#![no_std]
#![forbid(unsafe_code)]

mod button;
mod clock;
mod message;
pub mod mixer;
mod news;
mod reader;

pub use button::{Button, Buttons};
pub use message::{AGE_MAX, Change, Flags, KEPT, Message, Orders, SIZE, Unreadable, VERSION};
pub use news::{Away, Counts, Fault, News, Why};
pub use reader::{Reader, SETTLE, SILENT, TAKE_OVER, TEMPO_STEP, TOO_LATE, TRACKS_APART};
