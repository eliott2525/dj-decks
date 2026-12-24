//! The three analysers that we have.

use crate::{Analyser, Answer};
use beat_finder::Bar;
use deck_core::Track;
use decks_types::{Grid, Key};
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// The usual name of the file with the AI model.
pub const MODEL: &str = "beat_this.onnx";

/// The beat finder has no number of its own. This one goes up when its answers can change. See [`beats`].
const BEATS: u32 = 1;
/// Below this, the beats are a doubt. The same number as in the test window.
const SURE: f64 = 0.8;
/// No music has fewer frames per second. A damaged file can say anything.
const SLOWEST: u32 = 4_000;

struct Simple {
    name: &'static str,
    version: u32,
    run: fn(&Track) -> Answer,
}

impl Analyser for Simple {
    fn name(&self) -> &str {
        self.name
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn run(&self, track: &Track, _stop: &AtomicBool) -> Result<Option<Answer>, String> {
        if track.rate() < SLOWEST {
            return Err(format!("The file says that it has only {} samples per second.", track.rate()));
        }
        Ok(Some((self.run)(track)))
    }
}

/// The tempo and the beats, from the engine's beat finder. With the file of the AI model it also finds the first beat of
/// the bar.
pub fn beats(model: Option<&Path>) -> Result<Box<dyn Analyser>, String> {
    let _ = (model, Bar::Unknown, SURE, BEATS, None::<Grid>);
    todo!()
}

pub fn key() -> Box<dyn Analyser> {
    let run = |track: &Track| match library_key::find(track) {
        Some(found) => {
            // The key team has its own type. Only its two numbers cross over.
            let key = Key::new(found.key.tonic, found.key.minor);
            Answer::Key { key: Some(key), doubt: found.sure < library_key::SURE }
        }
        // There are no notes in it.
        None => Answer::Key { key: None, doubt: false },
    };
    Box::new(Simple { name: "key", version: library_key::VERSION, run })
}

pub fn wave() -> Box<dyn Analyser> {
    let run = |track: &Track| Answer::Wave(decks_wave::draw(track).to_bytes());
    Box::new(Simple { name: "wave", version: decks_wave::VERSION, run })
}
