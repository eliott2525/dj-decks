//! The parts of the test window that need no window and no sound card, so that they can be tested everywhere.
#![forbid(unsafe_code)]

pub mod beats_file;
pub mod buttons;
pub mod shape;

use deck_core::Frame;

/// The last thing before the sound card: nothing louder than full volume, and nothing that isn't a number. Everything
/// else goes through bit for bit.
pub fn protect(out: &mut [Frame]) {
    todo!()
}
