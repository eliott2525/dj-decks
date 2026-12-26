use crate::{Catalogue, SongId};
use decks_wave::Column;
use std::sync::Arc;

/// Where the music comes from, and how that goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Source {
    /// Nothing is there.
    #[default]
    None,
    /// It is being read. `songs` were found so far.
    Reading {
        name: String,
        kind: SourceKind,
        songs: usize,
    },
    Ready {
        name: String,
        kind: SourceKind,
    },
    /// It was pulled out, or the other player has none. The songs can still be looked at, but no new one can be loaded.
    Gone {
        name: String,
        kind: SourceKind,
    },
    /// The other player doesn't answer: the cable is out, or that player is off. Nobody knows which. Everything else is as
    /// with [`Source::Gone`].
    Silent {
        name: String,
        kind: SourceKind,
    },
    /// It is there, and can't be read. `why` is one short sentence for the screen.
    Unreadable {
        name: String,
        kind: SourceKind,
        why: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceKind {
    /// A stick or folder that our Mac app wrote, with a folder `DECKS`.
    #[default]
    Prepared,
    /// Files that nobody prepared.
    Folder,
    /// The stick in another player, which has this number.
    Player(u8),
}

impl Source {
    /// Its name and its kind, to tell whether it is another one. A source that can't be read has them too.
    pub fn named(&self) -> Option<(&str, SourceKind)> {
        match self {
            Source::None => None,
            Source::Reading { name, kind, .. }
            | Source::Ready { name, kind }
            | Source::Gone { name, kind }
            | Source::Silent { name, kind }
            | Source::Unreadable { name, kind, .. } => Some((name, *kind)),
        }
    }

    /// It was there, or should be, and isn't now. Its songs can still be looked at (rule N3).
    pub fn is_away(&self) -> bool {
        matches!(self, Source::Gone { .. } | Source::Silent { .. })
    }
}

/// A square picture in rows of red, green, blue and cover, without gaps.
#[derive(Clone, PartialEq, Eq)]
pub struct Square {
    pub side: u16,
    pub rgba: Arc<[u8]>,
}

impl std::fmt::Debug for Square {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Square({})", self.side)
    }
}

/// The picture of a song in two sizes: one for the details, and one for a row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub big: Square,
    pub small: Square,
}

/// What the screen hears about the source. It comes when it comes: the screen never waits for it.
#[derive(Debug, Clone)]
pub enum News {
    Source(Source),
    /// All songs, or more of them than before. Songs that were there keep their [`SongId`].
    Songs(Arc<Catalogue>),
    /// The cover that was asked for. `None`: this song has none that can be shown.
    Cover {
        song: SongId,
        cover: Option<Cover>,
    },
    /// The small waveform for a row, 64 columns or fewer. `None`: nobody has drawn it yet.
    Small {
        song: SongId,
        columns: Option<Arc<[Column]>>,
    },
}
