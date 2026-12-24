//! Three files that hold the last libraries of a stick, each one complete and with a checksum over all of it.
//!
//! A new library is written over the worst of the three, and never over the newest good one. So there is nothing to
//! rename and nothing to delete, and it doesn't matter in which order the disk writes the blocks of the new one: until
//! all of them are there, its checksum is wrong and the library before it counts.
//!
//! Which one is the newest is read in the files themselves. Each has a *turn*, a number that goes up by one with each
//! writing. A small fourth file, the *note*, says which turn was finished last. Without it, nobody would see that the
//! newest file is missing. A wrong note never changes which library is read, only whether it is called an older one.
//!
//! The names have at most 8 and 3 signs, all large. On FAT32, such a name takes one entry of 32 bytes in the folder.
//! Longer ones take several, and a power cut can come between them.
//!
//! The order of the writes and flushes in [`write`] is the one that 7,886 power cuts proved. Don't change it without
//! cutting the power again.

use crate::bytes::{self, VERSION};
use crate::disk::{NEWER, folder, start_of, unread};
use crate::{Problem, Read};
use decks_stick::{FOLDER, Ready};
use decks_types::Library;
use std::path::{Path, PathBuf};

pub const COPIES: usize = 3;
const NAMES: [&str; COPIES] = ["LIBRARY.1", "LIBRARY.2", "LIBRARY.3"];
const NOTE: &str = "LIBRARY.NR";
/// How long the seal at the start of a file is. Each later version must keep its shape: see [`VERSION`].
const SEAL: usize = 68;
const MARK: [u8; 8] = *b"DJDECKSL";

/// What stands before the content: `MARK`, the version, the turn, the length of the content, its checksum, and a
/// checksum of these.
#[derive(Clone, Copy)]
struct Seal {
    version: u32,
    turn: u64,
    length: u64,
    sum: [u8; 32],
}

impl Seal {
    fn of(turn: u64, content: &[u8]) -> Seal {
        Seal { version: VERSION, turn, length: content.len() as u64, sum: *blake3::hash(content).as_bytes() }
    }

    fn to_bytes(self) -> Vec<u8> {
        let mut to = MARK.to_vec();
        bytes::put_u32(&mut to, self.version);
        bytes::put_u64(&mut to, self.turn);
        bytes::put_u64(&mut to, self.length);
        to.extend(self.sum);
        let sum = blake3::hash(&to);
        to.extend(&sum.as_bytes()[..8]);
        to
    }

    /// `None` when it was damaged.
    fn from_bytes(start: &[u8]) -> Option<Seal> {
        let mut from = bytes::From(start);
        from.array::<8>()?;
        let seal = Seal { version: from.u32()?, turn: from.u64()?, length: from.u64()?, sum: from.array()? };
        (start.get(..SEAL)? == seal.to_bytes()).then_some(seal)
    }
}

/// What is in the folder.
struct Found {
    /// The place and the seal of each file with a good seal, from the newest to the oldest. Its content can be bad.
    sealed: Vec<(usize, Seal)>,
    /// At least one of the three files is there.
    any: bool,
    /// At least one of them has something in it.
    filled: bool,
    /// At least one that has something in it has a bad seal. Nobody knows its turn.
    unknown: bool,
    note: Note,
    /// Something is there and the disk doesn't give it to us. It can be good, so nothing may be written over it.
    unread: Option<std::io::Error>,
}

enum Note {
    Missing,
    Damaged,
    /// The turn that was finished last. 0 before the first one.
    Turn(u64),
}

/// A complete copy.
struct Good {
    place: usize,
    turn: u64,
    library: Library,
}

/// Reads only the start of each file. Files of a newer version are a problem, whatever else is there.
fn look(folder: &Path) -> Result<Found, Problem> {
    let mut found =
        Found { sealed: Vec::new(), any: false, filled: false, unknown: false, note: Note::Missing, unread: None };
    for (place, name) in NAMES.iter().enumerate() {
        let (start, length) = match start_of(&folder.join(name), SEAL) {
            Ok(Some(start)) => start,
            Ok(None) => continue,
            Err(err) => {
                (found.any, found.filled, found.unknown) = (true, true, true);
                found.unread = Some(err);
                continue;
            }
        };
        found.any = true;
        found.filled |= length > 0;
        match Seal::from_bytes(&start) {
            Some(seal) => found.sealed.push((place, known(seal)?)),
            None => found.unknown |= length > 0,
        }
    }
    found.sealed.sort_by_key(|(_, seal)| std::cmp::Reverse(seal.turn));
    match start_of(&folder.join(NOTE), SEAL) {
        Ok(None) => {}
        Ok(Some((start, length))) => {
            let seal = Seal::from_bytes(&start).map(known).transpose()?;
            let good = seal.filter(|seal| seal.length == 0 && length == SEAL as u64);
            found.note = good.map_or(Note::Damaged, |seal| Note::Turn(seal.turn));
        }
        Err(err) => {
            found.note = Note::Damaged;
            found.unread = Some(err);
        }
    }
    Ok(found)
}

/// Only a seal with a good checksum comes here, so a larger version is never damage.
fn known(seal: Seal) -> Result<Seal, Problem> {
    if seal.version > VERSION { Err(Problem::Stick(NEWER.into())) } else { Ok(seal) }
}

impl Found {
    /// The largest turn that anything here speaks of.
    fn last_turn(&self) -> u64 {
        let note = if let Note::Turn(turn) = self.note { turn } else { 0 };
        self.sealed.first().map_or(0, |(_, seal)| seal.turn).max(note)
    }

    /// The copies whose content is good too, at most `most`, from the newest to the oldest.
    fn good(&mut self, folder: &Path, most: usize) -> Vec<Good> {
        let mut all = Vec::new();
        for &(place, seal) in &self.sealed {
            if all.len() == most {
                break;
            }
            match open(&folder.join(NAMES[place]), seal) {
                Ok(Some(library)) => all.push(Good { place, turn: seal.turn, library }),
                Ok(None) => {}
                Err(err) => self.unread = Some(err),
            }
        }
        all
    }
}

/// `None` when the content isn't what the seal says.
fn open(path: &Path, seal: Seal) -> std::io::Result<Option<Library>> {
    // A wrong length says that it is damaged without reading all of it.
    if seal.version != VERSION || Some(std::fs::metadata(path)?.len()) != seal.length.checked_add(SEAL as u64) {
        return Ok(None);
    }
    let file = std::fs::read(path)?;
    let content = file.get(SEAL..).filter(|content| blake3::hash(content) == seal.sum);
    Ok(content.and_then(bytes::library_from))
}

/// Finds the newest good one. It never writes.
pub fn read(top: &Path) -> Result<Read, Problem> {
    let folder = folder(top)?.ok_or(Problem::Nothing)?;
    let mut found = look(&folder)?;
    if let Some(good) = found.good(&folder, 1).pop() {
        // Something here speaks of a newer one. Or both the note and the seal of another copy are lost, so that nobody
        // can know: one write that breaks off can't damage both, because the note is only written after the copy.
        let unsure = found.unknown && !matches!(found.note, Note::Turn(_));
        return Ok(Read { library: good.library, older: good.turn < found.last_turn() || unsure });
    }
    none(top, &folder, found)
}

/// Nothing good is there. Was there ever a finished one?
fn none<T>(top: &Path, inside: &Path, found: Found) -> Result<T, Problem> {
    // A file that can't be read for a moment isn't a damaged one.
    if let Some(err) = found.unread {
        return Err(unread(err));
    }
    match found.note {
        // The first one was never finished.
        Note::Turn(0) => Err(Problem::Nothing),
        // Not even begun: the first thing that we write is the note.
        Note::Missing | Note::Damaged if !found.any => Err(Problem::Nothing),
        Note::Missing if !found.filled => Err(Problem::Nothing),
        _ => {
            // When the stick was pulled out while we were reading, no file can be read either.
            folder(top)?;
            std::fs::read_dir(inside).map_err(unread)?;
            Err(Problem::Damaged("No complete copy of the library is left on the stick.".into()))
        }
    }
}

/// Every library that can still be read, from the newest to the oldest. A file that one of them names must stay. No
/// good copy at all gives an empty list. A copy that can't be read for a moment is a problem: it can name files too.
pub fn all(top: &Path) -> Result<Vec<Library>, Problem> {
    let Some(folder) = folder(top)? else { return Ok(Vec::new()) };
    let mut found = look(&folder)?;
    let good = found.good(&folder, COPIES);
    match found.unread {
        Some(err) => Err(unread(err)),
        None => Ok(good.into_iter().map(|good| good.library).collect()),
    }
}

/// How long the three files are now. 0 for one that isn't there.
pub fn sizes(top: &Path) -> [u64; COPIES] {
    NAMES.map(|name| std::fs::metadata(top.join(FOLDER).join(name)).map_or(0, |about| about.len()))
}

/// Writes a new library. When it returns `Ok`, this one is the newest, also after a power cut.
pub fn write(stick: &Ready, content: &[u8]) -> Result<(), Problem> {
    stick.make_folder("")?;
    let folder: PathBuf = stick.top().join(FOLDER);
    let mut found = look(&folder)?;
    let newest = found.good(&folder, 1).pop().map(|good| (good.place, good.turn));
    // A disk can refuse to read for a moment. If we took the file for a damaged one, we would write over a good one.
    if let Some(err) = found.unread {
        return Err(unread(err));
    }
    if !found.any && !matches!(found.note, Note::Turn(_)) {
        // Turn 0: "nothing was finished yet". So a first library that isn't finished is never taken for one that was
        // lost.
        stick.write_over(NOTE, &[&Seal::of(0, &[]).to_bytes()])?;
    }
    let turn = found.last_turn() + 1;

    // Over the worst one: first those without a good seal, then the ones that say they are newer than the newest good
    // one, because those are damaged, and then the oldest.
    let worst = (0..COPIES).filter(|&place| newest.is_none_or(|(keep, _)| place != keep)).min_by_key(|&place| {
        let said = found.sealed.iter().find(|(at, _)| *at == place).map(|(_, seal)| seal.turn);
        match said {
            None => (0, 0),
            Some(turn) if newest.is_none_or(|(_, good)| turn > good) => (1, turn),
            Some(turn) => (2, turn),
        }
    });
    // After an error, the half file stays: nothing more may be written then. `read` calls the library before it an
    // older one, which is a warning too much and no harm.
    stick.write_over(NAMES[worst.unwrap_or(0)], &[&Seal::of(turn, content).to_bytes(), content])?;
    // From here on the new library is safe. The note only helps to see later that it is missing, so a problem with the
    // note doesn't make the new library less true. `Ready` remembers the error, and nothing more is written.
    let _ = stick.write_over(NOTE, &[&Seal::of(turn, &[]).to_bytes()]);
    Ok(())
}
