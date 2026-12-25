//! The corrections that a player writes on the stick.
//!
//! Each device has three small files. Each one has all of its corrections, one after the other, with a checksum over the
//! whole file and one for each correction. To add one, the device finds the newest good file and leaves it alone. It
//! writes the whole of another file again, waits until it is safe, and then does the same with the third.
//!
//! Why not add to the end of one file? The new record would share a block of the disk with the ones before it, so a
//! power cut in the middle of that block could take older corrections with it. And the length of the file is in the
//! folder, so a record can be on the disk while the folder says that the file ends before it. Here a power cut can only
//! hurt files that aren't needed yet. When `add` is done, each correction is on the stick twice, so one damaged file
//! loses nothing. A stick that lies about what is safe can only spoil the two new files. The one from before is whole.
//!
//! A correction takes at most 253 bytes, and mostly about 75. With 1,000 of them, that is 75 KB for each file and each
//! time.
//!
//! The order of the writes and flushes is the one that 7,886 power cuts proved. Don't change it without cutting the
//! power again.

use crate::bytes::{self, LONGEST, SHORTEST, VERSION};
use crate::disk::{self, NEWER, unread};
use crate::{Problem, possible};
use decks_stick::{FOLDER, Ready};
use decks_types::{Correction, Device};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

/// What was on the stick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Corrections {
    /// Of all devices, in no particular order.
    pub all: Vec<Correction>,
    /// How many pieces could not be read. The owner must be told when it isn't 0.
    pub damaged: usize,
    /// All devices that have files here, also when nothing in them can be read any more.
    pub devices: Vec<Device>,
}

/// Adds one. When it returns `Ok`, the correction survives a power cut. A device only ever touches its own files. One
/// that no deck could use is refused (rule C9).
pub fn add(stick: &Ready, correction: &Correction) -> Result<(), Problem> {
    possible(correction)?;
    stick.make_folder("")?;
    let device = correction.stamp.by;
    let mut now = Now::read(&stick.top().join(FOLDER), device)?.complete()?;
    // The same one again, for example because the first try gave an error at the end: once is enough.
    if !now.list.contains(correction) {
        now.list.push(correction.clone());
    }
    now.write(stick, device)
}

/// Reads those of all devices. It never writes. No corrections at all is not a problem. Files of a newer version are
/// one: what the owner said there must not be left out in silence.
pub fn read(top: &Path) -> Result<Corrections, Problem> {
    let mut found = Corrections::default();
    let Some(folder) = disk::folder(top)? else { return Ok(found) };
    let mut devices = BTreeSet::new();
    for file in std::fs::read_dir(&folder).map_err(unread)? {
        let name = file.map_err(unread)?.file_name();
        devices.extend(name.to_str().and_then(device_of));
    }
    for device in devices {
        let now = Now::read(&folder, device)?;
        found.all.extend(now.list);
        found.damaged += now.lost as usize;
        found.devices.push(device);
    }
    Ok(found)
}

/// Takes these off the stick. Only a Mac does this, for the ones that rule N3 allows. All others stay. The damaged ones
/// of this device are forgotten too, so the owner must have been told about them before (rule N4).
pub fn clear(stick: &Ready, device: Device, known: &[Correction]) -> Result<(), Problem> {
    let Some(folder) = disk::folder(stick.top())? else { return Ok(()) };
    let mut now = Now::read(&folder, device)?.complete()?;
    let before = now.list.len();
    now.list.retain(|correction| !known.contains(correction));
    if now.list.len() == before && now.lost == 0 {
        return Ok(());
    }
    now.lost = 0;
    now.write(stick, device)
}

const MARK: [u8; 8] = *b"DJDECKSC";
/// `MARK`, the version, the turn, how many corrections are lost, how many follow, the checksum of those, and one of all
/// this. Each later version must keep this shape: see [`VERSION`].
const HEAD: usize = 8 + 4 + 8 + 4 + 4 + 32 + SUM;
/// A short checksum: the first 8 bytes of a long one.
const SUM: usize = 8;
/// Before each correction: how many bytes it takes, in 2 bytes, and its checksum.
const BEFORE: usize = 2 + SUM;
const FILES: usize = 3;
/// Nobody makes 60,000 corrections before the stick is back at the Mac. A file that is longer is damaged, and must not
/// fill the memory of the player.
const LONGEST_FILE: usize = 16 << 20;

/// The files of a device. The names have 8 and 2 signs, for the reason in [`crate::copies`].
fn files(device: Device) -> [String; FILES] {
    ["C1", "C2", "C3"].map(|ending| format!("{:08X}.{ending}", device.0))
}

/// The device that this file belongs to. Other programs leave files here too: macOS makes one named `._0000002A.C1`.
fn device_of(name: &str) -> Option<Device> {
    let name = name.to_ascii_uppercase();
    let (number, ending) = name.split_once('.')?;
    let ok = number.len() == 8 && number.bytes().all(|b| b.is_ascii_hexdigit()) && ["C1", "C2", "C3"].contains(&ending);
    ok.then(|| u32::from_str_radix(number, 16).ok()).flatten().map(Device)
}

fn short_sum(bytes: &[u8]) -> [u8; SUM] {
    *blake3::hash(bytes).as_bytes().first_chunk().unwrap_or(&[0; SUM])
}

/// The start of a file.
#[derive(Clone, Copy)]
struct Head {
    /// Goes up by one with each change. The two new files have the same.
    turn: u64,
    /// How many corrections were lost, and are in no file any more.
    lost: u32,
    /// How many corrections follow.
    count: u32,
}

/// One file, as far as it can be read.
#[derive(Default)]
struct Piece {
    there: bool,
    /// There is more in it than a start.
    filled: bool,
    /// `None` when the start is damaged.
    head: Option<Head>,
    /// All of it is good.
    whole: bool,
    /// Each correction in it that is good.
    list: Vec<Correction>,
}

fn to_bytes(head: Head, list: &[Correction]) -> Vec<u8> {
    let mut rest = Vec::new();
    for correction in list {
        let mut one = Vec::new();
        bytes::put_correction(&mut one, correction);
        rest.extend((one.len() as u16).to_le_bytes());
        rest.extend(short_sum(&one));
        rest.extend(one);
    }
    let mut file = MARK.to_vec();
    bytes::put_u32(&mut file, VERSION);
    bytes::put_u64(&mut file, head.turn);
    bytes::put_u32(&mut file, head.lost);
    bytes::put_u32(&mut file, head.count);
    file.extend(blake3::hash(&rest).as_bytes());
    let sum = short_sum(&file);
    file.extend(sum);
    file.extend(rest);
    file
}

/// Fails when the file was written by a newer version.
fn from_bytes(file: &[u8]) -> Result<Piece, Problem> {
    let mut piece = Piece { there: true, filled: file.len() > HEAD, ..Piece::default() };
    let Some((head, mut rest)) = file.split_at_checked(HEAD) else { return Ok(piece) };
    if let Some((version, head, sum)) = read_head(head) {
        if version > VERSION {
            return Err(Problem::Stick(NEWER.into()));
        }
        piece.head = Some(head);
        piece.whole = sum == *blake3::hash(rest).as_bytes();
    }
    // Where a length is damaged, the next correction is looked for one byte later, and so on.
    while !rest.is_empty() {
        if let Some((correction, length)) = record(rest) {
            piece.list.push(correction);
            rest = &rest[length..];
        } else {
            rest = &rest[1..];
        }
    }
    Ok(piece)
}

fn read_head(bytes: &[u8]) -> Option<(u32, Head, [u8; 32])> {
    let (start, sum) = bytes.split_last_chunk::<SUM>()?;
    let mut from = bytes::From(start.strip_prefix(&MARK)?);
    let version = from.u32()?;
    let head = Head { turn: from.u64()?, lost: from.u32()?, count: from.u32()? };
    (*sum == short_sum(start)).then_some((version, head, from.array()?))
}

/// The correction at the start of these bytes, and how many bytes it takes. One that no deck could use counts as
/// damaged (rule C9).
fn record(bytes: &[u8]) -> Option<(Correction, usize)> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    let (sum, rest) = rest.split_first_chunk::<SUM>()?;
    let length = usize::from(u16::from_le_bytes(*length));
    if !(SHORTEST..=LONGEST).contains(&length) {
        return None;
    }
    let one = rest.get(..length)?;
    let mut from = bytes::From(one);
    let correction = from.correction()?;
    let good = from.0.is_empty() && *sum == short_sum(one) && possible(&correction).is_ok();
    good.then_some((correction, BEFORE + length))
}

/// A whole file, or a little more than the longest one that we would write.
fn bytes_of(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = Vec::new();
    std::fs::File::open(path)?.take(LONGEST_FILE as u64 + 1).read_to_end(&mut file)?;
    Ok(file)
}

/// What a device has said, from all of its files.
struct Now {
    list: Vec<Correction>,
    /// How many corrections were lost, now or earlier.
    lost: u32,
    turn: u64,
    /// The file that must not be touched, because the others aren't as good.
    keep: usize,
    /// At least one of the files is there.
    there: bool,
    /// The disk didn't give us one of the files. It can be good.
    unread: Option<Problem>,
}

impl Now {
    fn read(folder: &Path, device: Device) -> Result<Now, Problem> {
        let mut pieces: [Piece; FILES] = Default::default();
        let mut hidden = None;
        for (piece, name) in pieces.iter_mut().zip(files(device)) {
            match bytes_of(&folder.join(name)) {
                Ok(file) => *piece = from_bytes(&file)?,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    // Only this file is damaged, or the whole stick is gone. Then its folder can't be read either.
                    let problem = unread(err);
                    if std::fs::read_dir(folder).is_err() {
                        return Err(problem);
                    }
                    hidden = Some(problem);
                    *piece = Piece { there: true, filled: true, ..Piece::default() };
                }
            }
        }
        let turn = |piece: &Piece| piece.head.map_or(0, |head| head.turn);
        let there = pieces.iter().any(|piece| piece.there);
        let last = pieces.iter().map(turn).max().unwrap_or(0);
        // The newest whole one. Without a whole one, the one with the most good corrections.
        let newest = (0..FILES).filter(|&i| pieces[i].whole).max_by_key(|&i| turn(&pieces[i]));
        let keep = newest.or((0..FILES).max_by_key(|&i| pieces[i].list.len())).unwrap_or(0);
        let mut list = pieces[keep].list.clone();
        // A whole file has all that it says, unless one of them is impossible.
        let missing =
            |piece: &Piece| piece.head.map_or(0, |h| h.lost + h.count.saturating_sub(piece.list.len() as u32));
        let mut lost =
            if pieces[keep].whole { missing(&pieces[keep]) } else { pieces[keep].head.map_or(0, |h| h.lost) };

        // Damaged files that can have something newer. One of them next to a whole file is an `add` that was never
        // finished, or a file whose twin is good. Two of them, or no whole file, mean that something can be lost.
        let from = newest.map(|i| turn(&pieces[i]));
        let newer = |piece: &&Piece| piece.filled && !piece.whole && piece.head.is_none_or(|h| Some(h.turn) > from);
        let newer: Vec<&Piece> = pieces.iter().filter(newer).collect();
        if newer.len() > usize::from(newest.is_some()) {
            // Take each correction that is still good in one of them.
            for correction in newer.iter().flat_map(|piece| &piece.list) {
                if !list.contains(correction) {
                    list.push(correction.clone());
                }
            }
            let head = newer.iter().filter_map(|piece| piece.head).max_by_key(|head| head.turn);
            // Without any good start, nobody knows how many there were. Then it is at least one.
            lost = head.map_or(lost + 1, |head| head.lost + head.count.saturating_sub(list.len() as u32));
        }
        Ok(Now { list, lost, turn: last, keep, there, unread: hidden })
    }

    /// Before any writing. A disk can refuse to read for a moment, and then we would write over a good file.
    fn complete(self) -> Result<Now, Problem> {
        match self.unread {
            Some(problem) => Err(problem),
            None => Ok(self),
        }
    }

    fn write(&self, stick: &Ready, device: Device) -> Result<(), Problem> {
        let files = files(device);
        let head = Head { turn: self.turn + 1, lost: self.lost, count: self.list.len() as u32 };
        let content = to_bytes(head, &self.list);
        if content.len() > LONGEST_FILE {
            return Err(Problem::Stick(
                "There are too many corrections on this stick. Put it into the Mac, which takes them over.".into(),
            ));
        }
        if !self.there {
            // An empty one first. So a power cut in the very first `add` leaves a file that says: nothing was here.
            let empty = to_bytes(Head { turn: 0, lost: 0, count: 0 }, &[]);
            stick.write_over(&files[self.keep], &[&empty])?;
        }
        stick.write_over(&files[(self.keep + 1) % FILES], &[&content])?;
        // Now it is safe, whatever happens to the second one. The next `add` writes that one again if this fails.
        let _ = stick.write_over(&files[(self.keep + 2) % FILES], &[&content]);
        Ok(())
    }
}
