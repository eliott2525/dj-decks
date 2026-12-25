use deck_catalogue::{Cover, Key, Song, SongId};
use deck_core::{Beats, State, Status};
use decks_wave::Wave;
use std::sync::Arc;

/// Everything that is true at the moment of one picture.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    /// Nanoseconds, from any moment on. It never goes back.
    pub now: u64,
    /// Days since 1 January 1970, for when a song was added.
    pub today: u32,
    /// The number of this player.
    pub player: u8,
    pub deck: Deck,
    /// The player next to this one, when there is one.
    pub other: Option<Other>,
    /// The program can ask the owner for a folder: it runs in a window.
    pub can_open: bool,
    /// Something is wrong with the button board or the source: these words, for a moment or as long as they are true.
    pub fault: Option<Arc<str>>,
    /// No sound card plays, so nobody hears the deck.
    pub silent: bool,
}

/// The deck, as the engine tells it.
#[derive(Debug, Clone, Default)]
pub struct Deck {
    /// What the deck said last.
    pub status: Status,
    /// What is heard now: where the line of now stands.
    pub state: State,
    /// It plays, or something that was pressed can still start it, whatever is heard now.
    pub plays: bool,
    /// In track frames.
    pub place: f64,
    /// The track that is heard. `None`: the deck is empty.
    pub on: Option<Arc<OnDeck>>,
    /// The song that was chosen and can't sound yet (rule D2).
    pub coming: Option<Song>,
    /// The last song that was chosen can't be played, and why (rule D3). It goes away by itself.
    pub refused: Option<(Song, Arc<str>)>,
    /// What the jump buttons jump, in beats.
    pub jump: f64,
}

/// One track on the deck.
#[derive(Debug, Clone, Default)]
pub struct OnDeck {
    /// Another number for each track that lands on the deck, also when it is the same song.
    pub load: u64,
    /// Its place in the lists. `None` when the source isn't there any more.
    pub id: Option<SongId>,
    /// With the BPM and the key that count for the deck. A BPM that was found while it was loaded is in here too.
    pub song: Song,
    pub cover: Option<Cover>,
    /// Frames in a second.
    pub rate: u32,
    /// How long it is, in frames. While it is being read, how long it says it is.
    pub frames: u64,
    /// How many of them were read. Fewer than `frames` when the file is cut.
    pub read: u64,
    pub bars: Option<Bars>,
    /// Grows while it is being read. A new one is another `Arc`.
    pub wave: Option<Arc<Wave>>,
}

/// The beats of a track.
#[derive(Debug, Clone)]
pub struct Bars {
    pub beats: Arc<Beats>,
    /// The number in `beats` of the first beat of a bar, 0 to 3. `None`: nobody knows the bars (rule W4).
    pub first: Option<u32>,
}

/// What the screen shows of the other player. It comes over the cable in a later chapter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Other {
    pub player: u8,
    /// Beats since the first beat of a bar, with a fraction.
    pub beat: f64,
    /// As it is heard.
    pub bpm: f64,
    pub key: Option<Key>,
    pub playing: bool,
    /// It is the one that this player follows.
    pub master: bool,
}

impl Scene {
    /// It is heard, or it will be in a moment: a song that is loaded now takes a track away that was started (rule Q2).
    pub fn playing(&self) -> bool {
        self.deck.plays || matches!(self.deck.state, State::Playing | State::Previewing)
    }

    /// The BPM that is heard, with the tempo in it.
    pub fn bpm(&self) -> Option<f64> {
        Some(self.deck.on.as_ref()?.song.bpm? * (1.0 + self.deck.status.tempo))
    }

    /// This player is the one that the other follows. Alone, it always is (rule W15).
    pub fn master(&self) -> bool {
        !self.other.is_some_and(|other| other.master)
    }

    /// The key that others must go with.
    pub fn master_key(&self) -> Option<Key> {
        match self.other {
            Some(other) if other.master => other.key,
            _ => self.deck.on.as_ref()?.song.key,
        }
    }

    /// The tempo that others must go with.
    pub fn master_bpm(&self) -> Option<f64> {
        match self.other {
            Some(other) if other.master => Some(other.bpm),
            _ => self.bpm(),
        }
    }
}

impl OnDeck {
    /// The frame where the part ends that was read, when more of the track should come. `None`: all of it is there. A file
    /// can be a little shorter than it says, and that is no missing part (rule W18).
    pub fn ends(&self) -> Option<u64> {
        (self.frames.saturating_sub(self.read) > u64::from(self.rate) / 2).then_some(self.read)
    }

    /// Seconds of the track at normal speed.
    pub fn seconds(&self) -> f64 {
        if self.rate == 0 { 0.0 } else { self.frames as f64 / f64::from(self.rate) }
    }
}
