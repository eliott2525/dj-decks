//! The library on a USB stick, the corrections of the players, and the search. The player uses this crate too. The rules
//! are in `../SPEC.md`.
//!
//! Reading takes the top folder of the stick. Writing takes a [`Ready`], which only a repair gives. After an error of
//! [`Problem::Stick`] while writing, nothing more can be written with the same [`Ready`] (rule S5).
//!
//! What is in the folder `DECKS`:
//!
//! | File | Holds |
//! |---|---|
//! | `LIBRARY.1`, `.2`, `.3`, `.NR` | The last three libraries, and a note about the newest |
//! | `0000002A.C1`, `.C2`, `.C3` | The corrections of the device with this number |
//! | `MUSIC/3F/Artist - Title [3fa9c04d].mp3` | Music |
//! | `WAVES/3F/3fa9c04d(...).WVF` or `.WV2` | A waveform |
#![forbid(unsafe_code)]

mod bytes;
mod check;
mod copies;
pub mod corrections;
mod disk;
mod fill;
mod fold;
pub mod made_up;
mod names;
mod notebook;
pub mod search;

pub use check::{Checked, Wrong, check};
pub use decks_stick::Ready;
pub use fill::{Filled, How, LONGEST, Load, Step, fill, fill_again, fill_as, fill_limited, fill_whole, waits};
pub use fold::words;
pub use notebook::Notebook;

use decks_types::{AudioId, Correction, Library, MOST_REPLACED, Song};
use std::io::{ErrorKind, Read as _};
use std::path::{Component, Path, PathBuf};

/// Why something didn't work. The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is no library on this stick.
    Nothing,
    /// There is one, but no complete copy of it is left.
    Damaged(String),
    /// The stick can't be read or written, for example because it is gone or full, or because a newer version of this
    /// program wrote it.
    Stick(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Nothing => f.write_str("There is no library on this stick."),
            Problem::Damaged(text) | Problem::Stick(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Problem {}

/// What was on a stick.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub library: Library,
    /// A newer copy was damaged or not finished, and this is the one before it. The owner must be told.
    pub older: bool,
}

/// Reads and checks the library. It never writes, and needs no repair.
pub fn read(top: &Path) -> Result<Read, Problem> {
    copies::read(top)
}

/// Makes the stick hold this library instead of the one before. When it returns `Ok`, it survives a power cut.
///
/// The music and the waveforms must be there already: [`fill`] does all of it in the right order.
pub fn publish(stick: &Ready, library: &Library) -> Result<(), Problem> {
    if library.stick == 0 || library.number == 0 {
        return Err(Problem::Stick("This library has no number, so it can't go on a stick.".into()));
    }
    let bad_key = |song: &Song| song.found_key.is_some_and(|key| key.tonic >= 12);
    if let Some(song) = library.songs.iter().find(|song| bad_key(song)) {
        return Err(Problem::Stick(format!("The key of {} is no key that exists.", song.title)));
    }
    library.corrections.iter().try_for_each(possible)?;
    copies::write(stick, &bytes::library_to(library))
}

/// Rule C9.
fn possible(correction: &Correction) -> Result<(), Problem> {
    if correction.what.possible() && correction.replaces.len() <= MOST_REPLACED {
        return Ok(());
    }
    Err(Problem::Stick("This correction isn't possible: no deck could use it.".into()))
}

/// Where the music of a song is. Always inside the stick, whatever the library says.
pub fn music(top: &Path, song: &Song) -> PathBuf {
    let inside = Path::new(&song.place).components().filter(|part| matches!(part, Component::Normal(_)));
    inside.fold(top.to_path_buf(), |path, part| path.join(part))
}

/// The bytes of the waveform of a song, or `None` when the stick has none. `decks_wave` checks them.
///
/// There are two files only when a newer drawing was just written. After a power cut, one of them can be unfinished, or
/// FAT32 can't read it before the repair. Then the other one counts.
pub fn wave(top: &Path, id: AudioId) -> Result<Option<Vec<u8>>, Problem> {
    let Some(folder) = disk::folder(top)? else { return Ok(None) };
    let (mut found, mut unread) = (Vec::new(), None);
    for place in names::waves(id) {
        // Longer than a whole day of music is no waveform, and must not fill the memory.
        const LONGEST: u64 = 64 << 20;
        let mut bytes = Vec::new();
        match std::fs::File::open(folder.join(place)).and_then(|file| file.take(LONGEST).read_to_end(&mut bytes)) {
            Ok(_) => found.push(bytes),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => unread = Some(disk::unread(err)),
        }
    }
    let alone = found.len() == 1 && unread.is_none();
    let whole = found.iter().position(|bytes| alone || decks_wave::Wave::from_bytes(bytes).is_ok());
    match (whole, unread) {
        (Some(whole), _) => Ok(Some(found.swap_remove(whole))),
        (None, Some(problem)) => Err(problem),
        // All of them are damaged, or there is none.
        (None, None) => Ok(found.into_iter().next()),
    }
}
