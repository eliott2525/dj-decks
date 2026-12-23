//! Listens to a track with Beat This!, an AI model that hears the beats and the first beat of each bar.
//!
//! It only says how likely a beat is, 50 times a second. Where the beats are exactly is the work of `beat-finder`.
//!
//! The model comes from JKU Linz (<https://github.com/CPJKU/beat_this>, MIT licence), as a file for any program from
//! <https://github.com/danigb/beat-this-rs>. It is too big for this repository, so it is looked for next to the program.
#![forbid(unsafe_code)]

mod picture;
mod resample;

use beat_finder::Heard;
use deck_core::Track;
pub use picture::PER_SECOND;
use picture::{BANDS, Picture};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tract_onnx::prelude::*;

/// The model hears this many columns of the picture at once: 30 seconds. It was trained that way.
const PIECE: usize = 1500;
/// What the model says about the first and the last columns of a piece is not good enough to use.
const EDGE: usize = 6;

/// The model, ready to listen.
pub struct Model {
    plan: Arc<TypedRunnableModel>,
}

impl Model {
    /// Reads the file of the model. This takes a moment.
    pub fn open(file: &Path) -> Result<Model, String> {
        let plan = || -> TractResult<_> {
            tract_onnx::onnx()
                .model_for_path(file)?
                .with_input_fact(0, f32::fact([1, PIECE, BANDS]).into())?
                .into_optimized()?
                .into_runnable()
        };
        Ok(Model { plan: plan().map_err(|err| format!("{err:#}"))? })
    }

    /// Listens to a whole track. `Ok(None)` when `stop` became true on the way.
    pub fn listen(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Heard>, String> {
        let picture = Picture::of(&resample::mono(track));
        let length = picture.columns();
        let mut heard = Heard { rate: PER_SECOND, beat: vec![-10.0; length], first: vec![-10.0; length] };
        // The pieces overlap, so that only their good columns count. Before the start and after the end is silence.
        let mut start = 0;
        while start < length {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let input = picture.piece(start as i64 - EDGE as i64, PIECE);
            let [beat, first] = self.run(&input).map_err(|err| format!("{err:#}"))?;
            let now = (PIECE - 2 * EDGE).min(length - start);
            heard.beat[start..start + now].copy_from_slice(&beat[EDGE..EDGE + now]);
            heard.first[start..start + now].copy_from_slice(&first[EDGE..EDGE + now]);
            start += now;
        }
        Ok(Some(heard))
    }

    fn run(&self, piece: &[f32]) -> TractResult<[Vec<f32>; 2]> {
        let input = Tensor::from_shape(&[1, PIECE, BANDS], piece)?;
        let out = self.plan.run(tvec!(input.into()))?;
        let list =
            |i: usize| -> TractResult<Vec<f32>> { Ok(out[i].to_plain_array_view::<f32>()?.iter().copied().collect()) };
        Ok([list(0)?, list(1)?])
    }
}
