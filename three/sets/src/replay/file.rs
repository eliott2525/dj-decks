//! One file that `deck-mixer --save` writes, read entry by entry, also while it still grows.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Four whole numbers of 64 bits come before each entry.
const HEAD: usize = 32;
/// So many bytes are read in one go.
const SOME: usize = 1 << 18;
/// So many bytes stay on the disk behind the place that is read, and around the first difference.
const KEEP: u64 = 16 << 20;
/// No entry has more frames than this. A greater count means that the file is damaged.
const MOST: u64 = 1 << 16;

#[derive(Debug)]
pub struct Entries {
    file: File,
    name: String,
    /// How many bytes one of the counted things has.
    width: usize,
    bytes: Vec<u8>,
    /// The next entry begins here in `bytes`, and there in the file.
    from: usize,
    at: u64,
    /// Whether what was read is given back to the disk, and until where it was.
    give_back: bool,
    given: u64,
    hold: Option<u64>,
}

impl Entries {
    /// `None` when the file isn't there yet.
    pub fn open(path: &Path, width: usize, give_back: bool) -> Result<Option<Entries>, String> {
        let name = path.display().to_string();
        let file = match File::options().read(true).write(give_back).open(path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("can't read '{name}': {err}")),
        };
        Ok(Some(Entries { file, name, width, bytes: Vec::new(), from: 0, at: 0, give_back, given: 0, hold: None }))
    }

    /// The four numbers of the next entry, or `None` when it isn't there as a whole.
    pub fn peek(&mut self) -> Result<Option<[u64; 4]>, String> {
        loop {
            let there = &self.bytes[self.from..];
            let mut wants = HEAD;
            if let Some(head) = there.first_chunk::<HEAD>() {
                let mut numbers = [0; 4];
                for (number, bytes) in numbers.iter_mut().zip(head.as_chunks::<8>().0) {
                    *number = u64::from_le_bytes(*bytes);
                }
                if numbers[2] > MOST {
                    return Err(format!("'{}' is damaged at byte {}: a count of {}", self.name, self.at, numbers[2]));
                }
                wants = HEAD + numbers[2] as usize * self.width;
                if there.len() >= wants {
                    return Ok(Some(numbers));
                }
            }
            if !self.more(wants)? {
                return Ok(None);
            }
        }
    }

    /// Reads on. False when there is nothing more now.
    fn more(&mut self, wants: usize) -> Result<bool, String> {
        self.bytes.drain(..self.from);
        self.from = 0;
        let old = self.bytes.len();
        self.bytes.resize(old + wants.max(SOME), 0);
        let read = loop {
            match self.file.read(&mut self.bytes[old..]) {
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => (),
                other => break other,
            }
        };
        let read = read.map_err(|err| format!("can't read '{}': {err}", self.name))?;
        self.bytes.truncate(old + read);
        Ok(read > 0)
    }

    /// What follows the four numbers. Only right after `peek` has given them.
    pub fn body(&self, count: u64) -> &[u8] {
        let from = self.from + HEAD;
        &self.bytes[from..from + count as usize * self.width]
    }

    /// Goes to the next entry.
    pub fn next(&mut self, count: u64) -> Result<(), String> {
        let whole = HEAD + count as usize * self.width;
        self.from += whole;
        self.at += whole as u64;
        if self.give_back && self.at >= self.given + 2 * KEEP {
            self.give()?;
        }
        Ok(())
    }

    /// Takes the room of what was read away from the file. Its length and everything after it stay as they are.
    fn give(&mut self) -> Result<(), String> {
        use rustix::fs::{FallocateFlags, fallocate};
        let until = (self.at - KEEP) / 4096 * 4096;
        if self.hold.is_none_or(|hold| until + KEEP < hold || self.given > hold + KEEP) {
            let how = FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE;
            fallocate(&self.file, how, self.given, until - self.given)
                .map_err(|err| format!("can't give the room of '{}' back: {err}", self.name))?;
        }
        self.given = until;
        Ok(())
    }

    /// Something was wrong here, so somebody wants to look at this place later.
    pub fn hold(&mut self) {
        self.hold.get_or_insert(self.at);
    }

    /// How many bytes are there after the place that is read.
    pub fn ahead(&self) -> Result<u64, String> {
        let about = self.file.metadata().map_err(|err| format!("can't look at '{}': {err}", self.name))?;
        Ok(about.len().saturating_sub(self.at))
    }
}
