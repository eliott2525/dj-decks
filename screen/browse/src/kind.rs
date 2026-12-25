use deck_catalogue::{By, Group};
use deck_look::icons;
use deck_paint::Icon;

/// The kinds of lists, as they stand on the left (rule L1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Track,
    Artist,
    Bpm,
    Key,
    Playlist,
    Matching,
    History,
    Added,
}

impl Kind {
    pub const ALL: [Kind; 8] =
        [Kind::Track, Kind::Artist, Kind::Bpm, Kind::Key, Kind::Playlist, Kind::Matching, Kind::History, Kind::Added];

    pub fn words(self) -> &'static str {
        match self {
            Kind::Track => "Track",
            Kind::Artist => "Artist",
            Kind::Bpm => "BPM",
            Kind::Key => "Key",
            Kind::Playlist => "Playlist",
            Kind::Matching => "Matching",
            Kind::History => "History",
            Kind::Added => "Added",
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Kind::Track => &icons::NOTE,
            Kind::Artist => &icons::ARTIST,
            Kind::Bpm => &icons::BPM,
            Kind::Key => &icons::KEY,
            Kind::Playlist => &icons::PLAYLIST,
            Kind::Matching => &icons::MATCHING,
            Kind::History => &icons::HISTORY,
            Kind::Added => &icons::ADDED,
        }
    }

    /// The names that this kind shows first. Without them, the songs come at once.
    pub fn group(self) -> Option<Group> {
        match self {
            Kind::Artist => Some(Group::Artist),
            Kind::Bpm => Some(Group::Bpm),
            Kind::Key => Some(Group::Key),
            Kind::Playlist => Some(Group::Playlist),
            Kind::Track | Kind::Matching | Kind::History | Kind::Added => None,
        }
    }

    /// The order it begins with. `None`: the order that the list has by itself.
    pub fn by(self) -> Option<By> {
        match self {
            Kind::Track | Kind::Artist | Kind::Bpm => Some(By::Title),
            Kind::Key | Kind::Matching => Some(By::Bpm),
            // As on a CDJ: a playlist is in the order that its owner gave it.
            Kind::Playlist | Kind::History => None,
            Kind::Added => Some(By::Added),
        }
    }
}
