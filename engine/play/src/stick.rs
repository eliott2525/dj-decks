//! Finds a song on a stick that the Mac has written, and what is known about its beats. It only reads, and what the
//! library says counts. The rules are in `../../../library/SPEC.md`.

use crate::grid::{Grid, Source};
use crate::script::short;
use crate::times::rounded;
use deck_load::{Expected, Identity};
use decks_store::search::{Ask, Memory};
use decks_types::{Field, Library, Shown, Song, settle};
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The number of our decoder: the same as `decks_analyse::DECODER`, which can't be used here because it brings the AI
/// model with it. `library/cli/tests/player.rs` fails when the two differ.
const DECODER: u32 = 1;

/// A list shows at most this many songs, and a question at most the second number.
const MOST_LISTED: usize = 100;
const MOST_ASKED: usize = 10;

const UNUSABLE: &str =
    "The beats are known, but the deck can't use them: none is inside the track, or they are too close to each other";

/// Why the deck gets no beats from the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Without {
    NotPrepared,
    NoneFound,
    OwnerSaysNone,
    FileChanged,
    FileUnreadable,
    /// The library has beats, and the deck can't use them in this track.
    Unusable,
    /// The whole file was compared after the run, or after the song had left the deck.
    NotInTime,
}

impl Without {
    fn name(self) -> &'static str {
        match self {
            Without::NotPrepared => "not_prepared",
            Without::NoneFound => "none_found",
            Without::OwnerSaysNone => "owner_says_none",
            Without::FileChanged => "file_changed",
            Without::FileUnreadable => "file_unreadable",
            Without::Unusable => "unusable",
            Without::NotInTime => "not_in_time",
        }
    }

    /// One or two sentences, without the last full stop.
    fn text(self) -> &'static str {
        match self {
            Without::NotPrepared => "The Mac hasn't looked for the beats of this song yet",
            Without::NoneFound => "The Mac found no steady beat in this song",
            Without::OwnerSaysNone => "You said that this song has no steady beat",
            Without::FileChanged => {
                "The music on the stick isn't what the Mac wrote there: it is damaged, or another track. Its beats could be \
                 wrong, and 'decks-library write STICK --repair-files' brings the right file back"
            }
            Without::FileUnreadable => {
                "The music on the stick can't be read to its end, so nobody knows whether the beats belong to it"
            }
            Without::Unusable => UNUSABLE,
            Without::NotInTime => {
                "The whole file has to be compared first, and that came after the run was over, or after another song took its \
                 place"
            }
        }
    }
}

impl Checked {
    /// What to say when the file isn't the one that the Mac wrote, or when nobody can know.
    pub fn not_right(&self) -> Option<&'static str> {
        self.without.filter(|why| matches!(why, Without::FileChanged | Without::FileUnreadable)).map(Without::text)
    }
}

/// What to say about a file that isn't the one that the Mac wrote.
pub fn changed() -> &'static str {
    Without::FileChanged.text()
}

/// Where a song of a stick is.
#[derive(Debug, Clone)]
pub struct Place {
    pub file: PathBuf,
    /// For the screen, and never for the JSON.
    pub title: String,
}

/// One song of a stick.
#[derive(Debug, Clone)]
pub struct Chosen {
    pub place: Place,
    /// Its number in the list of the stick.
    pub at: usize,
    /// The file that the Mac has written.
    pub expected: Expected,
    /// What the library says. It only counts when the file is what the Mac wrote.
    grid: Result<Grid, Without>,
    /// Two devices said different things about the beats.
    disagreement: bool,
    older: bool,
    lost: usize,
    library_ms: f64,
}

/// A song that was compared with the library.
#[derive(Debug)]
pub struct Checked {
    pub grid: Option<Grid>,
    /// Two devices said different things about the beats.
    disagreement: bool,
    /// Why there are no beats from the library.
    without: Option<Without>,
    /// The newest library or a correction can't be read, and nobody knows what it said.
    damaged: bool,
    /// What the owner should know before the song plays, whoever says where the beats are.
    notes: Vec<String>,
    /// "whole", "changed", "unreadable" or "not_finished".
    file: &'static str,
    json: Value,
}

impl Checked {
    /// What the file on the stick is, in one word.
    pub fn file(&self) -> &'static str {
        self.file
    }

    /// The library has beats, but the deck can't use them.
    pub fn unusable(&mut self) {
        self.grid = None;
        self.without = Some(Without::Unusable);
    }

    pub fn why_no_grid(&self) -> Option<&'static str> {
        self.without.map(Without::text)
    }

    /// It is certain that nobody has said anything about the beats of this song, and the file is the one that the Mac
    /// wrote. Only then may the player look for them itself. What the Mac didn't find with the same finder isn't there,
    /// and what the owner said, or still has to choose, comes first. It could also be in what is damaged on the stick.
    pub fn is_unprepared(&self) -> bool {
        self.without == Some(Without::NotPrepared) && !self.disagreement && !self.damaged
    }

    /// What to say about the song and its beats. `grid` is what the deck got. `unusable` when there were beats, from the
    /// library or from the options, and the deck can't use them.
    pub fn text(&self, title: &str, grid: Option<&Grid>, unusable: bool) -> String {
        let beats = match (grid, self.why_no_grid()) {
            (Some(grid), _) => grid.text(),
            (None, Some(why)) if !unusable => format!("none. {why}"),
            (None, _) => format!("none. {UNUSABLE}"),
        };
        let mut notes = self.notes.clone();
        // Rule C7 of the library: nothing is ever chosen in silence.
        if self.disagreement && !grid.is_some_and(|grid| grid.doubts.contains(&"disagreement")) {
            notes.push(
                "About the beats of this song, two devices said different things, and you haven't chosen yet".into(),
            );
        }
        let file = matches!(self.without, Some(Without::FileChanged | Without::FileUnreadable));
        // Beats from the options play with any file, and then nothing else says that it is a wrong one.
        if let (true, Some(_), Some(why)) = (file, grid, self.why_no_grid()) {
            notes.push(why.into());
        }
        let notes: String = notes.iter().map(|note| format!("Note:  {note}.\n")).collect();
        format!("Song:  {title}\nBeats: {beats}.\n{notes}")
    }

    /// For the report. Nothing in it says which song it is.
    pub fn json(&self) -> Value {
        let mut json = self.json.clone();
        json["why_no_grid"] = json!(self.without.map(Without::name));
        json
    }
}

/// What a stick says about all of its songs.
#[derive(Debug)]
pub struct Shelf {
    top: PathBuf,
    library: Library,
    /// One for each song, in the same order.
    shown: Vec<Shown>,
    older: bool,
    lost: usize,
    /// How long it took to read the library, in milliseconds.
    took_ms: f64,
}

impl Shelf {
    pub fn open(top: &Path) -> Result<Shelf, String> {
        let begun = Instant::now();
        // The whole path, because a folder can have the name of a track that we make up.
        let top = top.canonicalize().map_err(|err| match err.kind() {
            ErrorKind::NotFound => format!("there is no stick at '{}'", top.display()),
            _ => format!("can't read the stick at '{}': {err}", top.display()),
        })?;
        let problem = |problem| format!("can't use the stick at '{}': {problem}", top.display());
        let read = decks_store::read(&top).map_err(problem)?;
        // What a player has said since the Mac wrote the library.
        let newer = decks_store::corrections::read(&top).map_err(problem)?;
        let settled = settle(read.library.corrections.iter().chain(&newer.all));
        let said = |song: &Song, field: Field| settled.get(&(song.id, field));
        let shown = read.library.songs.iter().map(|song| song.shown(|field| said(song, field), DECODER)).collect();
        let took_ms = begun.elapsed().as_secs_f64() * 1000.0;
        Ok(Shelf { top, library: read.library, shown, older: read.older, lost: newer.damaged, took_ms })
    }

    /// Our folder on the stick. Nothing may be written there.
    pub fn top(&self) -> &Path {
        &self.top
    }

    pub fn folder(&self) -> PathBuf {
        self.top.join(decks_stick::FOLDER)
    }

    /// `said` is the beginning of the number of a song, or words that only one song has.
    pub fn choose(&self, said: &str) -> Result<Chosen, String> {
        let begun = Instant::now();
        let at = self.one(said)?;
        let library_ms = self.took_ms + begun.elapsed().as_secs_f64() * 1000.0;
        Ok(Chosen { library_ms, ..self.song(at) })
    }

    /// All songs, in the order of the list.
    pub fn all(&self) -> impl Iterator<Item = Chosen> {
        (0..self.library.songs.len()).map(|at| self.song(at))
    }

    /// The song so many places after this one in the list, or before it. After the last one comes the first.
    pub fn beside(&self, at: usize, by: isize) -> Chosen {
        self.song((at as isize + by).rem_euclid(self.library.songs.len() as isize) as usize)
    }

    fn song(&self, at: usize) -> Chosen {
        let song = &self.library.songs[at];
        Chosen {
            place: Place { file: decks_store::music(&self.top, song), title: name(song) },
            at,
            expected: Expected { size: song.size, sum: song.sum },
            grid: self.grid(at),
            disagreement: self.shown[at].grid_disagrees,
            older: self.older,
            lost: self.lost,
            library_ms: 0.0,
        }
    }

    /// The songs with all these words, in the order of a list.
    fn with_words(&self, words: &str) -> Result<Vec<usize>, String> {
        let memory = Memory::new(&self.library, &self.shown).map_err(|problem| problem.to_string())?;
        let ask = Ask { words: words.into(), limit: usize::MAX, ..Ask::default() };
        Ok(memory.find(&ask).songs.into_iter().map(|at| at as usize).collect())
    }

    /// The song with this beginning of its number, or with words that no other song has.
    fn one(&self, said: &str) -> Result<usize, String> {
        let number = said.trim().to_lowercase();
        let is_number = number.len() >= 4 && number.bytes().all(|sign| sign.is_ascii_hexdigit());
        let mut fit: Vec<usize> = Vec::new();
        if is_number {
            let starts = |at: &usize| self.library.songs[*at].id.to_string().starts_with(&number);
            fit = (0..self.library.songs.len()).filter(starts).collect();
        }
        // "1999" can be a title, and at the same time the beginning of the number of another song.
        if !(is_number && number.len() == 32) && !decks_store::words(said).is_empty() {
            let more = self.with_words(said)?;
            fit.extend(more.into_iter().filter(|at| !fit.contains(at)).collect::<Vec<_>>());
        }
        match fit[..] {
            [] => Err(format!("no song on the stick fits '{}'. 'deck-play find STICK' lists them", short(said))),
            [one] => Ok(one),
            _ => {
                let lines: String =
                    fit.iter().take(MOST_ASKED).map(|&at| format!("\n  {}", self.line(at, true))).collect();
                let more = if fit.len() > MOST_ASKED { "\n  ..." } else { "" };
                let count = fit.len();
                Err(format!("{count} songs fit '{}'. Give the number of the one you mean:{lines}{more}", short(said)))
            }
        }
    }

    fn doubts(&self, at: usize) -> Vec<&'static str> {
        let shown = &self.shown[at];
        // What the Mac found with another decoder can begin at another moment here.
        let decoder = shown.grid_other_decoder || (!shown.grid_by_owner && self.library.decoder != DECODER);
        let all = [
            (shown.beats_doubt, "beats"),
            (shown.bar_doubt, "bar"),
            (decoder && shown.grid.is_some(), "decoder"),
            (shown.grid_disagrees, "disagreement"),
        ];
        all.into_iter().filter(|(yes, _)| *yes).map(|(_, name)| name).collect()
    }

    fn grid(&self, at: usize) -> Result<Grid, Without> {
        let shown = &self.shown[at];
        let from = if shown.grid_by_owner { Source::Owner } else { Source::Program };
        match shown.grid {
            Some(grid) => Ok(Grid { bpm: grid.bpm, first: grid.first, bar: grid.bar, from, doubts: self.doubts(at) }),
            None if shown.grid_by_owner => Err(Without::OwnerSaysNone),
            // The finder always has a doubt when it finds nothing. Without an answer there is none.
            None if shown.beats_doubt => Err(Without::NoneFound),
            None => Err(Without::NotPrepared),
        }
    }

    /// One line of a list: the number, the tempo, and the name.
    fn line(&self, at: usize, whole: bool) -> String {
        let song = &self.library.songs[at];
        let id = song.id.to_string();
        let number = if whole { &id } else { &id[..8] };
        let tempo = match self.grid(at) {
            Ok(grid) => {
                let mark = match (grid.from == Source::Owner, grid.doubts.is_empty()) {
                    (true, true) => "* ",
                    (true, false) => "*?",
                    (false, true) => "  ",
                    (false, false) => "? ",
                };
                format!("{:.2}{mark}", grid.bpm)
            }
            Err(_) if self.shown[at].grid_disagrees => "-? ".into(),
            Err(_) => "-  ".into(),
        };
        let seconds = song.seconds.max(0.0) as u64;
        format!("{number}  {tempo:>9} {:>3}:{:02}  {}", seconds / 60, seconds % 60, name(song))
    }
}

/// The artist and the title, or what there is of them. Without anything that a terminal would obey, and without signs
/// that nobody sees or that turn the direction of the text around.
fn name(song: &Song) -> String {
    let parts = [&song.artist, &song.title].map(|text| {
        let hidden = |sign: &char| {
            matches!(*sign, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        };
        let seen = text.chars().filter(|sign| !hidden(sign));
        let plain: String = seen.map(|sign| if sign.is_control() { ' ' } else { sign }).collect();
        plain.trim().to_string()
    });
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    if parts.is_empty() { "(no name)".into() } else { parts.join(" - ") }
}

/// The lines for `deck-play find`.
pub fn find(top: &Path, words: &str) -> Result<String, String> {
    let shelf = Shelf::open(top)?;
    let songs = shelf.with_words(words)?;
    let mut text: String = warnings(shelf.older, shelf.lost).iter().map(|note| format!("Note: {note}.\n")).collect();
    text.extend(songs.iter().take(MOST_LISTED).map(|&at| format!("{}\n", shelf.line(at, false))));
    let count = if songs.len() == 1 { "1 song".into() } else { format!("{} songs", songs.len()) };
    let more =
        if songs.len() > MOST_LISTED { format!(", and the first {MOST_LISTED} are shown") } else { String::new() };
    Ok(format!("{text}{count}{more}. ? is a doubt, and * is your own word.\n"))
}

/// What is wrong with the whole stick. The owner must hear it. Without the last full stop.
fn warnings(older: bool, lost: usize) -> Vec<String> {
    let mut notes = Vec::new();
    if older {
        notes.push("The newest library on the stick is damaged. This is the one before it".into());
    }
    if lost > 0 {
        let corrections = if lost == 1 { "correction" } else { "corrections" };
        notes.push(format!("{lost} {corrections} of a player on this stick can't be read any more"));
    }
    notes
}

impl Chosen {
    /// Why the library has no beats for it, whatever is in the file.
    pub fn why_no_grid(&self) -> Option<&'static str> {
        self.grid.as_ref().err().map(|why| why.text())
    }

    /// Why the music can't be played, with what helps against it.
    pub fn cant_play(&self, err: &str, identity: Identity) -> String {
        let help = if identity == Identity::Other { format!(". {}", changed()) } else { String::new() };
        format!("'{}' on the stick: {err}{help}", self.place.title)
    }

    /// Beats that belong to another sound are worse than none, and two tracks can have the same length. `read` says what
    /// the whole file is, and after how many milliseconds that was known. `None` when it still isn't. `in_time` when the
    /// deck can still get the beats.
    pub fn check(self, read: Option<(Identity, f64)>, in_time: bool) -> Checked {
        let (state, grid) = match read {
            Some((Identity::Same, _)) if in_time => ("whole", self.grid),
            Some((Identity::Same, _)) => ("whole", self.grid.and(Err(Without::NotInTime))),
            Some((Identity::Other, _)) => ("changed", Err(Without::FileChanged)),
            Some((Identity::Unknown, _)) => ("unreadable", Err(Without::FileUnreadable)),
            None => ("not_finished", self.grid.and(Err(Without::NotInTime))),
        };
        let without = grid.as_ref().err().copied();
        let json = json!({
            "older": self.older,
            "lost_corrections": self.lost,
            "file": state,
            "disagreement": self.disagreement,
            "library_ms": rounded(self.library_ms),
            "check_ms": read.map(|(_, millis)| rounded(millis)),
        });
        Checked {
            grid: grid.ok(),
            disagreement: self.disagreement,
            without,
            damaged: self.older || self.lost > 0,
            notes: warnings(self.older, self.lost),
            file: state,
            json,
        }
    }
}
