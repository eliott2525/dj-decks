//! What the board behind the mixer's knobs does: it looks at everything 10,000 times a second, and tells the mixer what
//! changed. The chip itself isn't in here, so the same code runs in the tests with pretended hands. The words are in
//! `../MIXER.md`. A button and the TIME knob are read exactly as on the button board of the player.
#![no_std]
#![forbid(unsafe_code)]

mod board;
mod converter;
mod display;
mod lights;
pub mod pins;
mod place;
mod switch;

pub use board::{BLINK, Board, HEARTBEAT, Looks, MOVING_BEAT, NO_ORDERS, SETTLE};
pub use board_watch::LOOK;
pub use converter::{BACK, Converters, GROUND_WAY, LOST, MIDDLE, MIDDLE_WAY, OFF, Round};
pub use display::{ADDRESS, Byte, Display, STRIPS, TIRED, WIDTH};
pub use lights::{COLUMN, LIMITER, ROOM_FROM, STEP, STRIP_FROM, columns};
pub use place::{BAND, CALM, CUT, Place, REST, SLOW};
pub use switch::{HOLD, MOST, NEAR, NOWHERE, Switch, nominal};
