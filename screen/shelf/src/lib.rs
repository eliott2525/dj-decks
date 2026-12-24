//! Reads the stick or the folder on threads of its own, and tells what it found when there is something to tell. Nobody
//! waits for it. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

use deck_catalogue::{Cover, News, Song, SongId};
use deck_core::{Beats, Track};
use decks_wave::Wave;
use std::{path::PathBuf, sync::Arc};

/// Where to look for music.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A stick, or a folder that our Mac app wrote: it holds a folder `DECKS`.
    Stick(PathBuf),
    /// Files that nobody prepared.
    Folder(PathBuf),
    /// The first stick with a folder `DECKS` that is put in under one of these folders, and the next one when it goes.
    Watch(Vec<PathBuf>),
}

/// One question to load a song. Each has another number, and a later one is higher.
pub type Ticket = u64;

/// What the shelf tells.
#[derive(Debug, Clone)]
pub enum Told {
    /// For the screen: hand it to `Face::tell`.
    News(News),
    /// For the deck.
    Load { ticket: Ticket, step: Step },
}

/// How the loading of a song goes. `Open` comes first and once, or `Refused` comes in its place.
#[derive(Debug, Clone)]
pub enum Step {
    /// The first second is there: it can go on the deck (rule D6).
    Open(Opened),
    /// More of the waveform. Each holds all of it so far.
    Wave(Arc<Wave>),
    /// Beats that were found after `Open` (rule D8).
    Beats { bpm: f64, beats: Arc<Beats> },
    /// The whole file was read. `whole` is false when it was cut or damaged, or the stick went.
    End { whole: bool },
    /// It can't be played (rule D3).
    Refused { why: String },
}

/// A track that can go on the deck.
#[derive(Debug, Clone)]
pub struct Opened {
    /// Grows while it is being read.
    pub track: Arc<Track>,
    pub song: Song,
    pub cover: Option<Cover>,
    pub beats: Option<Arc<Beats>>,
    /// The number in `beats` of the first beat of a bar, 0 to 3.
    pub first: Option<u32>,
    pub wave: Option<Arc<Wave>>,
}

/// The source of the music. Dropping it ends its threads, without waiting for a slow stick.
pub struct Shelf {}

impl Shelf {
    /// `wake` is called, from any thread, each time that something is there for [`Shelf::told`]. It must be quick.
    pub fn new(place: Option<Place>, wake: impl Fn() + Send + Sync + 'static) -> Shelf {
        let _ = (place, Box::new(wake) as Box<dyn Fn() + Send + Sync>);
        Shelf {}
    }

    /// Another source. What was asked of the old one is forgotten, except a track that is being loaded: it goes on.
    pub fn open(&mut self, place: Option<Place>) {
        let _ = place;
    }

    /// What there is to tell since the last time, in order. It never waits.
    pub fn told(&mut self) -> Vec<Told> {
        Vec::new()
    }

    /// Asks for a cover, or a small waveform. The newest question is answered first, and very old ones may be forgotten.
    pub fn cover(&self, song: SongId) {
        let _ = song;
    }

    pub fn small(&self, song: SongId) {
        let _ = song;
    }

    /// Loads a song. An older one that is still being read is dropped (rule D5).
    pub fn load(&mut self, song: SongId) -> Ticket {
        let _ = song;
        0
    }

    /// Nothing is being read and nothing waits, for a test.
    pub fn quiet(&self) -> bool {
        true
    }
}
