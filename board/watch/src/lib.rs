//! What the button board does: it looks at its contacts 10,000 times a second, and tells the player what changed. The chip
//! itself isn't in here, so the same code runs in the tests with pretended contacts. The words are in `../SPEC.md`.
#![no_std]
#![forbid(unsafe_code)]

mod angle;
mod board;
mod contact;
pub mod pins;
mod slider;
mod turn;

pub use angle::{Angle, Sensor, TURN};
pub use board::{BLINK, Board, HEARTBEAT, Looks, NO_ORDERS, SETTLE, WHEEL_BEAT, WHEEL_STEP};
pub use contact::{CLOSE_BY, Contact, FIRST_SIGN, Look, PAUSE, PAUSE_KNOB, SURE};
pub use slider::Slider;
pub use turn::{Click, Knob};

/// The time between two looks, in microseconds.
pub const LOOK: u32 = 100;
