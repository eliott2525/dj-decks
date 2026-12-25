//! The parts of `deck-mixer` that don't care whether the clock is a real one. The program uses them, and so do the sets of
//! two hours in `three/sets`, which run in calculated time. [`knobs`] is the board behind the real knobs, and [`measure`] finds
//! out where the ends of a real knob are.
#![forbid(unsafe_code)]

pub mod desk;
#[cfg(unix)]
pub mod knobs;
pub mod known;
pub mod measure;
pub mod receive;
pub mod tape;
pub mod wire;

/// The room and the headphones, left and right.
pub const OUTS: usize = 4;
