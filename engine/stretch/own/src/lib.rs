//! A grain machine that we write ourselves. It competes with two others in step 3, and the bench picks one.
#![forbid(unsafe_code)]

use deck_core::Stretch;

/// Makes one for a sound card that runs at `rate`. Everything it will ever need is reserved here.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    todo!("a grain machine for {rate} frames a second")
}
