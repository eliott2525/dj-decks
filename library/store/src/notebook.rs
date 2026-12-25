//! What a player remembers on its own disk: which number it has, and its largest count. Rules C5 to C9.

use crate::bytes::{self, VERSION};
use crate::{Problem, corrections, possible};
use decks_stick::Ready;
use decks_types::{AudioId, Correction, Device, Library, Stamp, What, settle};
use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const MARK: [u8; 8] = *b"DJDECKSN";
const FILE: &str = "NOTEBOOK";

/// Only one program can have it open. It lets go of it when it ends, also when it is killed.
#[derive(Debug)]
pub struct Notebook {
    folder: PathBuf,
    device: Device,
    /// The largest count that was saved. It can be larger than the largest one that was used.
    count: u64,
    lock: File,
}

/// Closing the file isn't enough: a program that this one starts at the same moment has it open too, for a moment.
impl Drop for Notebook {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

fn problem(what: &str, err: impl std::fmt::Display) -> Problem {
    Problem::Stick(format!("The memory of this player can't be {what}: {err}."))
}

impl Notebook {
    /// Opens the one in this folder, on the player's own disk. When there is none, or when it is damaged, the player
    /// takes a new number by chance and begins again: nobody can know which counts it has used.
    pub fn open(folder: &Path) -> Result<Notebook, Problem> {
        std::fs::create_dir_all(folder).map_err(|err| problem("written", err))?;
        let lock = File::create(folder.join("NOTEBOOK.LOCK")).map_err(|err| problem("written", err))?;
        lock.try_lock().map_err(|err| match err {
            TryLockError::WouldBlock => problem("used", "another program is using it"),
            TryLockError::Error(err) => problem("used", err),
        })?;
        let bytes = match std::fs::read(folder.join(FILE)) {
            Err(err) if err.kind() == ErrorKind::NotFound => Vec::new(),
            // For a moment, perhaps. A new number now would be no harm, but it would throw a good memory away.
            bytes => bytes.map_err(|err| problem("read", err))?,
        };
        if let Some((version, device, count)) = from_bytes(&bytes) {
            if version > VERSION {
                return Err(problem("used", "a newer version of this program wrote it. Please update this one"));
            }
            return Ok(Notebook { folder: folder.into(), device, count, lock });
        }
        let new = Notebook { folder: folder.into(), device: Device(by_chance()? as u32), count: 0, lock };
        new.save()?;
        Ok(new)
    }

    pub fn device(&self) -> Device {
        self.device
    }

    /// Makes a correction and adds it to the stick. It replaces all that this player can see: what is in the library,
    /// what is in `newer`, and what is on the stick now. `decoder` is the number of our decoder.
    ///
    /// The new count is saved before it is used. After an error, this count is never used again.
    pub fn correct(
        &mut self,
        stick: &Ready,
        library: &Library,
        newer: &[Correction],
        id: AudioId,
        what: What,
        decoder: u32,
    ) -> Result<Correction, Problem> {
        let mut new =
            Correction { id, what, stamp: Stamp { count: 0, by: self.device }, replaces: Vec::new(), decoder };
        possible(&new)?;
        let now = corrections::read(stick.top())?.all;
        let seen = || library.corrections.iter().chain(newer).chain(&now);
        if let Some(heads) = settle(seen().filter(|one| one.id == id)).get(&(id, what.field())) {
            new.replaces = heads.stamps();
        }
        let largest = seen().map(|one| one.stamp.count).max().unwrap_or(0).max(self.count);
        self.count = largest.checked_add(1).ok_or_else(|| problem("used", "its count is at the end"))?;
        self.save()?;
        new.stamp.count = self.count;
        corrections::add(stick, &new)?;
        Ok(new)
    }

    /// Writes a new file and gives it the name of the old one. On the disk of the player (ext4), that is one step: after
    /// a power cut, the old one is there or the new one.
    fn save(&self) -> Result<(), Problem> {
        let new = self.folder.join("NOTEBOOK.NEW");
        let write = || {
            let mut file = File::create(&new)?;
            file.write_all(&to_bytes(VERSION, self.device, self.count))?;
            file.sync_all()?;
            std::fs::rename(&new, self.folder.join(FILE))?;
            File::open(&self.folder)?.sync_all()
        };
        write().map_err(|err| problem("written", err))
    }
}

/// The mark, the version, the device, the count, and a checksum.
fn to_bytes(version: u32, device: Device, count: u64) -> Vec<u8> {
    let mut to = MARK.to_vec();
    bytes::put_u32(&mut to, version);
    bytes::put_u32(&mut to, device.0);
    bytes::put_u64(&mut to, count);
    let sum = blake3::hash(&to);
    to.extend(&sum.as_bytes()[..8]);
    to
}

fn from_bytes(file: &[u8]) -> Option<(u32, Device, u64)> {
    let mut from = bytes::From(file.strip_prefix(&MARK)?);
    let (version, device, count) = (from.u32()?, Device(from.u32()?), from.u64()?);
    (file == to_bytes(version, device, count)).then_some((version, device, count))
}

/// A number by chance, and never 0.
pub fn by_chance() -> Result<u64, Problem> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes)
        .map_err(|err| Problem::Stick(format!("This computer gives no random numbers: {err}.")))?;
    Ok(u64::from_le_bytes(bytes).max(1))
}
