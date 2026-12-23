//! The three analysers that we have.

use crate::{Analyser, Answer};
use beat_finder::Bar;
use deck_core::Track;
use library_types::Grid;

/// The beat finder has no number of its own. This one goes up when its answers can change.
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

    fn run(&self, track: &Track) -> Result<Answer, String> {
        if track.rate() < SLOWEST {
            return Err(format!("The file says that it has only {} samples per second.", track.rate()));
        }
        Ok((self.run)(track))
    }
}

/// The tempo and the beats, from the engine's beat finder, without the AI model.
pub fn beats() -> Box<dyn Analyser> {
    let run = |track: &Track| match beat_finder::find(track) {
        Some(found) => Answer::Grid {
            grid: Some(Grid {
                bpm: found.bpm,
                first: found.first.max(0.0),
                bar: matches!(found.bar, Bar::Sure | Bar::Unsure),
            }),
            doubt: found.sure < SURE || found.bar == Bar::Unsure,
        },
        // The finder says nothing when it isn't sure enough. So this is a doubt too.
        None => Answer::Grid { grid: None, doubt: true },
    };
    Box::new(Simple { name: "beats", version: BEATS, run })
}

pub fn key() -> Box<dyn Analyser> {
    let run = |track: &Track| match library_key::find(track) {
        Some(found) => Answer::Key { key: Some(found.key), doubt: found.sure < library_key::SURE },
        // There are no notes in it.
        None => Answer::Key { key: None, doubt: false },
    };
    Box::new(Simple { name: "key", version: library_key::VERSION, run })
}

pub fn wave() -> Box<dyn Analyser> {
    let run = |track: &Track| Answer::Wave(library_wave::draw(track).to_bytes());
    Box::new(Simple { name: "wave", version: library_wave::VERSION, run })
}
