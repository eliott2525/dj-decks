//! Three files that hold the last versions of something, each one complete and with a checksum over all of it.
//!
//! A new version is written over the worst of the three, and never over the newest good one. So there is nothing to
//! rename and nothing to delete, and it doesn't matter in which order the disk writes the blocks of the new version:
//! until all of them are there, its checksum is wrong and the version before it counts.
//!
//! Which one is the newest is read in the files themselves. Each has a *turn*, a number that goes up by one with each
//! writing. A small fourth file, the *note*, says which turn was finished last. Without it, nobody would see that the
//! newest file is missing. A wrong note never changes which version is read, only whether it is called an older one.
//!
//! The names have at most 8 and 3 signs, all large. On FAT32, such a name takes one entry of 32 bytes in the folder.
//! Longer ones take several, and a power cut can come between them.

use crate::disk::{make_folder, start_of, stick_problem, write_over};
use crate::{Problem, bytes, disk};
use std::path::{Path, PathBuf};

const COPIES: usize = 3;
/// How long the seal at the start of a file is.
const SEAL: usize = 64;
const MARK: [u8; 8] = *b"DJDECKS1";

/// What stands before the content: `MARK`, the turn, the length of the content, its checksum, and a checksum of these.
#[derive(Clone, Copy)]
struct Seal {
    turn: u64,
    length: u64,
    sum: [u8; 32],
}

impl Seal {
    fn of(turn: u64, content: &[u8]) -> Seal {
        Seal { turn, length: content.len() as u64, sum: *blake3::hash(content).as_bytes() }
    }

    fn to_bytes(self) -> Vec<u8> {
        let mut to = MARK.to_vec();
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
        let seal = Seal { turn: from.u64()?, length: from.u64()?, sum: from.array()? };
        (start.get(..SEAL)? == seal.to_bytes()).then_some(seal)
    }
}

/// The names of the files, for example `LIBRARY`.
pub struct Copies(pub &'static str);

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

/// The newest good copy.
pub struct Good {
    place: usize,
    turn: u64,
    /// Something here speaks of a newer one, or both the note and the seal of another copy are lost, so that nobody can
    /// know.
    pub older: bool,
}

impl Copies {
    fn file(&self, folder: &Path, place: usize) -> PathBuf {
        folder.join(format!("{}.{}", self.0, place + 1))
    }

    fn note(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.NR", self.0))
    }

    /// Reads only the start of each file.
    fn look(&self, folder: &Path) -> Found {
        let mut found =
            Found { sealed: Vec::new(), any: false, filled: false, unknown: false, note: Note::Missing, unread: None };
        for place in 0..COPIES {
            let (start, length) = match start_of(&self.file(folder, place), SEAL) {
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
                Some(seal) => found.sealed.push((place, seal)),
                None => found.unknown |= length > 0,
            }
        }
        found.sealed.sort_by_key(|(_, seal)| std::cmp::Reverse(seal.turn));
        match start_of(&self.note(folder), SEAL) {
            Ok(None) => {}
            Ok(Some((start, length))) => {
                let good = Seal::from_bytes(&start).filter(|seal| seal.length == 0 && length == SEAL as u64);
                found.note = good.map_or(Note::Damaged, |seal| Note::Turn(seal.turn));
            }
            Err(err) => {
                found.note = Note::Damaged;
                found.unread = Some(err);
            }
        }
        found
    }

    /// The newest one whose content is good too. `fits` says whether the content makes sense.
    fn newest(&self, folder: &Path, found: &mut Found, fits: &mut dyn FnMut(&[u8]) -> bool) -> Option<Good> {
        let last = found.last_turn();
        // One write that breaks off can't damage both: the note is only written when the copy is finished.
        let unsure = found.unknown && !matches!(found.note, Note::Turn(_));
        let unread = &mut found.unread;
        found.sealed.iter().find_map(|&(place, seal)| {
            let path = self.file(folder, place);
            let mut refused = |err| *unread = Some(err);
            // A wrong length says that it is damaged without reading all of it.
            if std::fs::metadata(&path).map_err(&mut refused).ok()?.len() != seal.length.checked_add(SEAL as u64)? {
                return None;
            }
            let file = std::fs::read(path).map_err(&mut refused).ok()?;
            let content = file.get(SEAL..)?;
            let good = blake3::hash(content) == seal.sum && fits(content);
            good.then_some(Good { place, turn: seal.turn, older: seal.turn < last || unsure })
        })
    }

    /// Finds the newest good one, and gives its content to `fits`. It never writes.
    pub fn read(&self, stick: &Path, fits: &mut dyn FnMut(&[u8]) -> bool) -> Result<Good, Problem> {
        let folder = disk::folder(stick)?.ok_or(Problem::Nothing)?;
        let mut found = self.look(&folder);
        if let Some(good) = self.newest(&folder, &mut found, fits) {
            return Ok(good);
        }
        // Nothing good. Was there ever a finished one?
        match found.note {
            // The first one was never finished.
            Note::Turn(0) => Err(Problem::Nothing),
            // Not even begun: the first thing that we write is the note.
            Note::Missing | Note::Damaged if !found.any => Err(Problem::Nothing),
            Note::Missing if !found.filled => Err(Problem::Nothing),
            _ => {
                // When the stick was pulled out while we were reading, no file can be read either.
                disk::folder(stick)?;
                std::fs::read_dir(&folder).map_err(|err| stick_problem("read", err))?;
                Err(Problem::Damaged("No complete copy of the library is left on the stick.".into()))
            }
        }
    }

    /// Writes a new version. When it returns `Ok`, this one is the newest, also after a power cut.
    pub fn write(&self, stick: &Path, content: &[u8]) -> Result<(), Problem> {
        let folder = make_folder(stick)?;
        let problem = |err| stick_problem("written", err);
        let mut found = self.look(&folder);
        let newest = self.newest(&folder, &mut found, &mut |_| true);
        // A disk can refuse to read for a moment. If we took the file for a damaged one, we would write over a good one.
        if let Some(err) = found.unread {
            return Err(stick_problem("read", err));
        }
        if !found.any && !matches!(found.note, Note::Turn(_)) {
            // Turn 0: "nothing was finished yet". So a first version that isn't finished is never taken for a library
            // that was lost.
            write_over(&self.note(&folder), &[&Seal::of(0, &[]).to_bytes()]).map_err(problem)?;
        }
        let keep = newest.as_ref().map(|good| good.place);
        let turn = found.last_turn() + 1;

        // Over the worst one: first those without a good seal, then the ones that say they are newer than the newest
        // good one, because those are damaged, and then the oldest.
        let worst = (0..COPIES).filter(|&place| Some(place) != keep).min_by_key(|&place| {
            let said = found.sealed.iter().find(|(at, _)| *at == place).map(|(_, seal)| seal.turn);
            match said {
                None => (0, 0),
                Some(turn) if newest.as_ref().is_none_or(|good| turn > good.turn) => (1, turn),
                Some(turn) => (2, turn),
            }
        });
        let path = self.file(&folder, worst.unwrap_or(0));
        if let Err(err) = write_over(&path, &[&Seal::of(turn, content).to_bytes(), content]) {
            // Makes it empty, so that it doesn't look like a newer library that was lost. It can fail when the stick
            // is gone, and that does no harm.
            let _ = write_over(&path, &[]);
            return Err(problem(err));
        }
        // From here on the new version is safe. The note only helps to see later that it is missing, so a problem with
        // the note doesn't make the new version less true.
        let _ = write_over(&self.note(&folder), &[&Seal::of(turn, &[]).to_bytes()]);
        Ok(())
    }
}

impl Found {
    /// The largest turn that anything here speaks of.
    fn last_turn(&self) -> u64 {
        let note = if let Note::Turn(turn) = self.note { turn } else { 0 };
        self.sealed.first().map_or(0, |(_, seal)| seal.turn).max(note)
    }
}
