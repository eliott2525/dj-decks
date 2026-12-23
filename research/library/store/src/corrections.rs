//! The corrections that a player writes on the stick.

use crate::Problem;
use library_types::{Correction, Device};
use std::path::Path;

/// What was on the stick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Corrections {
    /// Of all devices, in no particular order.
    pub all: Vec<Correction>,
    /// How many pieces could not be read. The owner must be told when it isn't 0.
    pub damaged: usize,
}

/// Adds one. When it returns `Ok`, the correction survives a power cut. A device only ever touches its own.
pub fn add(stick: &Path, correction: &Correction) -> Result<(), Problem> {
    let _ = (stick, correction);
    unimplemented!()
}

/// Reads those of all devices. It never writes. No corrections at all is not a problem.
pub fn read(stick: &Path) -> Result<Corrections, Problem> {
    let _ = stick;
    unimplemented!()
}

/// Takes away what the Mac has put into its library. Only the Mac does this, and only after [`crate::Shelf::publish`].
/// Corrections that aren't in `known` stay.
pub fn clear(stick: &Path, device: Device, known: &[Correction]) -> Result<(), Problem> {
    let _ = (stick, device, known);
    unimplemented!()
}
