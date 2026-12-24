//! Listens to a track with Beat This!, an AI model that hears the beats and the first beat of each bar.
//!
//! It only says how likely a beat is, 50 times a second. Where the beats are exactly is the work of `beat-finder`.
//!
//! The model comes from JKU Linz (<https://github.com/CPJKU/beat_this>, MIT licence), as a file for any program from
//! <https://github.com/danigb/beat-this-rs>. It is too big for this repository, so it is looked for next to the
//! program.
#![forbid(unsafe_code)]

mod picture;
mod resample;

use beat_finder::Heard;
use deck_core::Track;
pub use picture::PER_SECOND;
use picture::{BANDS, Picture};
use rten::{RunOptions, ThreadPool, ValueView};
use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The model hears this many columns of the picture at once: 15 seconds. It was trained with 30, but it hears the beats
/// as well in 15, and then it needs less time and memory.
const PIECE: usize = 750;
/// What the model says about the first and the last columns of a piece is not good enough to use.
const EDGE: usize = 6;

/// How many threads work on it, when nobody says anything else. The rest of the computer stays free for the sound and the
/// window.
const THREADS: usize = 2;

/// The model, ready to listen.
pub struct Model {
    model: rten::Model,
    threads: Arc<ThreadPool>,
}

impl Model {
    /// Reads the file of the model.
    pub fn open(file: &Path) -> Result<Model, String> {
        Model::open_with(file, THREADS)
    }

    /// The same for a program that plays no sound: so many threads work on it, for all tracks together.
    pub fn open_with(file: &Path, threads: usize) -> Result<Model, String> {
        let model = rten::Model::load_file(file).map_err(|err| err.to_string())?;
        if (model.input_ids().len(), model.output_ids().len()) != (1, 2) {
            return Err("this is another model".into());
        }
        Ok(Model { model, threads: Arc::new(ThreadPool::with_num_threads(threads.max(1))) })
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
            let [beat, first] = self.run(&input).map_err(|err| err.to_string())?;
            let now = (PIECE - 2 * EDGE).min(length - start);
            heard.beat[start..start + now].copy_from_slice(&beat[EDGE..EDGE + now]);
            heard.first[start..start + now].copy_from_slice(&first[EDGE..EDGE + now]);
            start += now;
        }
        Ok(Some(heard))
    }

    fn run(&self, piece: &[f32]) -> Result<[Vec<f32>; 2], Box<dyn Error>> {
        let input = ValueView::from_shape(&[1, PIECE, BANDS], piece)?;
        let options = RunOptions::default().with_thread_pool(Some(Arc::clone(&self.threads)));
        let inputs = vec![(self.model.input_ids()[0], input.into())];
        let out = self.model.run(inputs, self.model.output_ids(), Some(options))?;
        let mut lists = Vec::new();
        for value in out {
            let (_, list) = value.into_shape_vec::<f32, 2>()?;
            if list.len() != PIECE {
                return Err("this is another model".into());
            }
            lists.push(list);
        }
        lists.try_into().map_err(|_| "this is another model".into())
    }
}
