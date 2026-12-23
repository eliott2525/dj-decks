//! The three analysers that we have.

use crate::Analyser;

/// The tempo and the beats, from the engine's beat finder, without the AI model.
pub fn beats() -> Box<dyn Analyser> {
    unimplemented!()
}

pub fn key() -> Box<dyn Analyser> {
    unimplemented!()
}

pub fn wave() -> Box<dyn Analyser> {
    unimplemented!()
}
