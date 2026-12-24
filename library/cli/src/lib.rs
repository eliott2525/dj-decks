//! Writes the library of the Mac on a stick, and takes the corrections of the players back. The window for the Mac can use
//! this too: the command `decks-library` only adds words around it. The rules are in `../SPEC.md`, "The stick" and
//! "Corrections on the stick".
#![forbid(unsafe_code)]

use decks_home::Home;
use decks_store::{Checked, Filled, How, Load, Ready, Step};
use decks_types::{AudioId, Correction, Device, Library, Song};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<decks_home::Problem> for Problem {
    fn from(problem: decks_home::Problem) -> Problem {
        Problem(problem.0)
    }
}

impl From<decks_stick::Problem> for Problem {
    fn from(problem: decks_stick::Problem) -> Problem {
        Problem(problem.0)
    }
}

impl From<decks_store::Problem> for Problem {
    fn from(problem: decks_store::Problem) -> Problem {
        Problem(problem.to_string())
    }
}

/// What the owner wants on the stick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wish {
    /// Only the songs of these playlists. `None`: all songs.
    pub playlists: Option<Vec<String>>,
    /// Read all music on the stick first, and write again what is damaged.
    pub repair_files: bool,
    /// Go on when most songs of the stick would go away. See [`write_stick`].
    pub remove_songs: bool,
    /// The songs that the owner has seen on a list of those that go. Then these may go, however many they are, and any other
    /// one stops the writing.
    pub may_go: Option<Vec<AudioId>>,
    /// All or nothing (rule S10a): what a player finds on the stick now stays until everything new is there.
    pub whole: bool,
    /// So many bytes stay free. A folder on a computer shares its disk with everything else there.
    pub leave: u64,
}

/// What happens while a stick is written.
#[derive(Debug, PartialEq)]
pub enum Now<'a> {
    /// This was read from the stick.
    Took(&'a Took),
    /// These songs are on the stick and will go. It comes before the first change, so that nobody loses the names when
    /// the writing ends in the middle (rule S11a).
    Going(&'a [&'a Song]),
    /// Every file on the stick is read, before the writing.
    Reading {
        done: usize,
        of: usize,
    },
    Filling(Step<'a>),
    /// The stick was taken off and mounted again, and is read again: this many songs of all.
    Checking {
        done: usize,
        of: usize,
    },
}

/// What the stick had to tell.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Took {
    /// The library that was on it. `None` when it had none.
    pub library: Option<Library>,
    /// The newest library was damaged, and this is the one before it. Or all of them were damaged.
    pub damaged: bool,
    /// Corrections that are new for this Mac.
    pub new: Vec<Correction>,
    /// Everything that the players wrote on it.
    pub notes: Vec<Correction>,
    /// Corrections that nobody can read any more.
    pub lost: usize,
    /// The devices that wrote any of these.
    pub devices: Vec<Device>,
}

/// What a stick has now.
#[derive(Debug)]
pub struct Wrote {
    pub took: Took,
    pub filled: Filled,
    /// Songs whose file on the Mac is gone or holds other music now, so they aren't on the stick.
    pub left_out: Vec<AudioId>,
    /// Songs that the library on the stick had before, and that the present one doesn't have, also after a stop.
    pub went: Vec<AudioId>,
    /// What was found when the stick was read again. `None` after a stop.
    pub checked: Option<Checked>,
    /// The stick gave back the library that was written, and everything that it names. When the one from before stays:
    /// that one, and its music.
    pub all_there: bool,
    /// The stick, still mounted.
    pub stick: Ready,
}

/// Takes all corrections that are on the stick (rules N1 and N2). It only reads, so the stick needs no repair.
pub fn take_from_stick(home: &mut Home, top: &Path) -> Result<Took, Problem> {
    let (library, damaged) = match decks_store::read(top) {
        Ok(read) => (Some(read.library), read.older),
        Err(decks_store::Problem::Nothing) => (None, false),
        Err(decks_store::Problem::Damaged(_)) => (None, true),
        // Not there, not readable now, or written by a newer version: nothing may happen to it.
        Err(problem) => return Err(problem.into()),
    };
    let notes = decks_store::corrections::read(top)?;
    let said = library.iter().flat_map(|library| &library.corrections).chain(&notes.all);
    let new = home.take(&said.cloned().collect::<Vec<_>>())?;
    Ok(Took { library, damaged, new, notes: notes.all, lost: notes.damaged, devices: notes.devices })
}

/// Writes the songs, playlists and corrections of the Mac on a stick that was repaired just now. The order is that of the
/// rules: take the corrections, fill the stick, clear what an older library had already, take the stick off, read it
/// again.
///
/// It stops before anything is written when a song on the stick would go away because its folder isn't there now: perhaps
/// a disk isn't connected. It also stops when more than half of the songs would go away. Unless the wish says that this
/// is right.
pub fn write_stick(
    home: &mut Home,
    stick: Ready,
    wish: &Wish,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Now),
) -> Result<Wrote, Problem> {
    let _busy = home.busy()?;
    // Otherwise old files would be taken away that are the owner's own music.
    if let Some(folder) = music_inside(home, stick.top())? {
        return Err(Problem(format!(
            "{} is a music folder of your library, and it is inside the folder that is written. Take it out of the \
             library first, or write somewhere else. Nothing was written.",
            folder.display()
        )));
    }
    let took = take_from_stick(home, stick.top())?;
    tell(Now::Took(&took));
    let pack = home.pack(wish.playlists.as_deref())?;
    let before = took.library.as_ref();
    let going = before.map_or(Vec::new(), |library| going(library, &pack.library));
    if let Some(before) = before.filter(|_| !wish.remove_songs) {
        let away = going.iter().filter(|song| pack.away.contains(&song.id)).count();
        let unseen = |may: &Vec<AudioId>| going.iter().any(|song| !may.contains(&song.id));
        if away == 0 && wish.may_go.as_ref().is_some_and(unseen) {
            return Err(Problem("Other songs would go now than those that you saw. Nothing was written.".into()));
        }
        let why = if away > 0 {
            "because the folder with their music isn't there now"
        } else {
            "because they aren't in what you want to write"
        };
        if away > 0 || wish.may_go.is_none() && 2 * going.len() > before.songs.len() {
            return Err(Problem(format!(
                "{} of the {} songs on this stick would be taken away, {why}. Is the disk with the music connected? \
                 Nothing was written. If it is right, add --remove-songs.",
                if away > 0 { away } else { going.len() },
                before.songs.len()
            )));
        }
    }
    // Nobody can read which songs are on the stick, so nobody would notice.
    if before.is_none() && took.damaged && !pack.away.is_empty() && !wish.remove_songs {
        return Err(Problem(format!(
            "The library on the stick is damaged, and the folder with the music of {} songs isn't there now. Connect its \
             disk first. Nothing was written. If it is right without them, add --remove-songs.",
            pack.away.len()
        )));
    }
    if pack.files.is_empty() {
        return Err(Problem(
            "There are no songs to write. Look through a folder first: decks-library prepare FOLDER".into(),
        ));
    }
    if !going.is_empty() {
        tell(Now::Going(&going));
    }

    let mut wrong = Vec::new();
    if wish.repair_files && before.is_some() {
        let seen = decks_store::check(stick.top(), true, stop, &mut |done, of| tell(Now::Reading { done, of }))?;
        wrong = seen.wrong();
    }
    let last = before.map_or(Ok(None), |library| home.stick_number(library.stick))?.unwrap_or(0);
    let left_out = pack.left_out;
    let load = Load {
        library: pack.library,
        files: pack.files,
        wave: &|id| home.wave(id).ok().flatten(),
        still: &|id, file| home.still(id, file),
        last,
    };
    let how = How { wrong: &wrong, whole: wish.whole, leave: wish.leave, limit: None };
    let filled = decks_store::fill_as(&stick, &load, how, stop, &mut |step| tell(Now::Filling(step)))?;
    // After a stop at the very start, there can still be no library at all.
    if filled.library.number > 0 {
        home.wrote(filled.library.stick, filled.library.number)?;
    }

    // The owner has heard of the lost ones, because `tell` came first (rule N4).
    // When the library from before stays, it is the only one that has them, so they stay too (rule N3).
    if let Some(before) = before.filter(|_| !filled.stopped && !filled.old_stays) {
        let known = home.taken(before, &took.notes)?;
        for &device in &took.devices {
            decks_store::corrections::clear(&stick, device, &known)?;
        }
    }

    let went = before.map_or(Vec::new(), |library| self::going(library, &filled.library));
    let went = went.iter().map(|song| song.id).collect();
    let stick = stick.again()?;
    if filled.stopped {
        return Ok(Wrote { took, filled, left_out, went, checked: None, all_there: true, stick });
    }
    let checked = decks_store::check(stick.top(), false, stop, &mut |done, of| tell(Now::Checking { done, of }))?;
    // What stays can have an older mark or damaged corrections, as it had before. They are only cleared when it goes.
    let good = if filled.old_stays { checked.music.is_empty() } else { checked.is_good() };
    let all_there = good && same(&checked.read.library, &filled.library);
    Ok(Wrote { took, filled, left_out, went, checked: Some(checked), all_there, stick })
}

/// A music folder of the owner in our own folder on the stick.
pub fn music_inside(home: &Home, top: &Path) -> Result<Option<PathBuf>, Problem> {
    let Ok(ours) = top.join(decks_stick::FOLDER).canonicalize() else { return Ok(None) };
    let inside = |folder: &PathBuf| folder.canonicalize().is_ok_and(|folder| folder.starts_with(&ours));
    Ok(home.folders()?.into_iter().find(inside))
}

/// The songs of the old library that aren't in the new one.
fn going<'a>(old: &'a Library, new: &Library) -> Vec<&'a Song> {
    let new: BTreeSet<AudioId> = new.songs.iter().map(|song| song.id).collect();
    old.songs.iter().filter(|song| !new.contains(&song.id)).collect()
}

fn same(a: &Library, b: &Library) -> bool {
    (a.stick, a.number) == (b.stick, b.number) && a.songs.len() == b.songs.len()
}
