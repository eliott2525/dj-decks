//! Finds the packed picture in a music file. It jumps over the music and reads only what it needs: the tags in front, and
//! the picture that counts. Every length in the file can be a lie, so each one is held against the length of the file.

use crate::MOST_BYTES;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// A file has at most this many pieces that we look at. Real ones have a few hundred.
const MOST_PIECES: usize = 20_000;
/// Words in front of the picture are never longer than this: its kind, and what somebody wrote about it.
const MOST_WORDS: u64 = 64 << 10;
/// Kinds of pictures have the same numbers in MP3 and in FLAC. 3 is the front cover.
const FRONT: u32 = 3;

/// The bytes of the cover, as they are in the file. It isn't sure that they are a picture.
pub fn packed(file: &Path) -> Option<Vec<u8>> {
    // Something that isn't a file, such as a pipe, could let us wait for ever.
    let about = std::fs::metadata(file).ok().filter(|about| about.is_file())?;
    let mut look = Look::new(Box::new(BufReader::with_capacity(4096, File::open(file).ok()?)), about.len());
    look.start(0);
    look.take()
}

/// Takes away the zeros that some programs put behind each `ff`, so that no player takes a picture for music.
fn plain(mut bytes: Vec<u8>) -> Vec<u8> {
    let mut last = 0;
    bytes.retain(|byte| std::mem::replace(&mut last, *byte) != 0xff || *byte != 0);
    bytes
}

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

struct Look {
    file: Box<dyn Source>,
    end: u64,
    pieces: usize,
    found: Option<Found>,
    /// The picture itself, when it isn't in the file as it should be.
    ready: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct Found {
    front: bool,
    from: u64,
    length: u64,
    /// Every `ff` has a `00` after it, that doesn't belong to the picture.
    escaped: bool,
}

impl Look {
    fn new(file: Box<dyn Source>, end: u64) -> Look {
        Look { file, end, pieces: 0, found: None, ready: None }
    }

    fn take(mut self) -> Option<Vec<u8>> {
        let found = self.found?;
        if self.ready.is_some() {
            return self.ready;
        }
        let bytes = self.bytes(found.from, found.length)?;
        Some(if found.escaped { plain(bytes) } else { bytes })
    }

    /// So many bytes from here, when the file has them.
    fn bytes(&mut self, from: u64, length: u64) -> Option<Vec<u8>> {
        if from.checked_add(length)? > self.end || length > MOST_BYTES as u64 {
            return None;
        }
        self.file.seek(SeekFrom::Start(from)).ok()?;
        let mut bytes = Vec::new();
        self.file.by_ref().take(length).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == length).then_some(bytes)
    }

    fn head<const N: usize>(&mut self, from: u64) -> Option<[u8; N]> {
        self.bytes(from, N as u64)?.try_into().ok()
    }

    /// Another piece. `None` when there were too many.
    fn piece(&mut self) -> Option<()> {
        self.pieces += 1;
        (self.pieces <= MOST_PIECES).then_some(())
    }

    /// The front cover is the best one. Of others, the first one counts.
    fn picture(&mut self, new: Found) {
        let better = self.found.is_none_or(|had| new.front && !had.front);
        let there = new.length > 0 && new.from.saturating_add(new.length) <= self.end;
        if better && there && new.length <= MOST_BYTES as u64 {
            self.found = Some(new);
            self.ready = None;
        }
    }

    fn done(&self) -> bool {
        self.found.is_some_and(|found| found.front)
    }

    /// What begins here says what kind of file it is.
    fn start(&mut self, at: u64) -> Option<()> {
        let head: [u8; 12] = self.head(at)?;
        match head {
            [b'I', b'D', b'3', ..] => {
                let end = self.id3(at);
                // Some programs put these tags in front of a FLAC, and other tags after each other in front of an MP3.
                self.piece()?;
                if !self.done() { self.start(end?) } else { None }
            }
            [b'f', b'L', b'a', b'C', ..] => self.flac(at + 4),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => self.chunks(at + 12, u32::from_le_bytes),
            [b'F', b'O', b'R', b'M', _, _, _, _, b'A', b'I', b'F', b'F' | b'C'] => {
                self.chunks(at + 12, u32::from_be_bytes)
            }
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => {
                self.atoms(at, self.end, &[*b"moov", *b"udta", *b"meta", *b"ilst"])
            }
            _ => None,
        }
    }

    /// WAV and AIFF: named pieces, and the tags of an MP3 in one of them.
    fn chunks(&mut self, mut at: u64, number: fn([u8; 4]) -> u32) -> Option<()> {
        while !self.done() {
            self.piece()?;
            let [a, b, c, d, w, x, y, z]: [u8; 8] = self.head(at)?;
            let size = u64::from(number([w, x, y, z]));
            if [a, b, c, d].eq_ignore_ascii_case(b"id3 ") {
                self.id3(at + 8);
            }
            at = at.checked_add(8 + size + size % 2)?;
        }
        None
    }

    fn flac(&mut self, mut at: u64) -> Option<()> {
        while !self.done() {
            self.piece()?;
            let [kind, a, b, c]: [u8; 4] = self.head(at)?;
            let size = u64::from(u32::from_be_bytes([0, a, b, c]));
            if kind & 0x7f == 6 {
                self.flac_picture(at + 4, size);
            }
            if kind & 0x80 != 0 {
                break;
            }
            at = at.checked_add(4 + size)?;
        }
        None
    }

    /// The kind, the length of its type and the type, the length of its description and the description, four numbers about
    /// its size, and then its length and the picture.
    fn flac_picture(&mut self, at: u64, size: u64) -> Option<()> {
        let number = |look: &mut Look, at: u64| look.head(at).map(u32::from_be_bytes);
        let kind = number(self, at)?;
        let words = at + 8 + u64::from(number(self, at + 4)?);
        let numbers = words + 4 + u64::from(number(self, words)?);
        let length = u64::from(number(self, numbers + 16)?);
        let from = numbers + 20;
        // Some programs write a wrong length for a picture of more than 16 MB. Those are too large for us in any case.
        if from + length <= at + size {
            self.picture(Found { front: kind == FRONT, from, length, escaped: false });
        }
        Some(())
    }

    /// Goes through these named pieces, one inside the other, to the picture of an M4A.
    fn atoms(&mut self, mut at: u64, end: u64, path: &[[u8; 4]]) -> Option<()> {
        while at < end && self.found.is_none() {
            self.piece()?;
            let [a, b, c, d, name @ ..]: [u8; 8] = self.head(at)?;
            let (size, inside) = match u32::from_be_bytes([a, b, c, d]) {
                0 => (end - at, at + 8),
                1 => (u64::from_be_bytes(self.head(at + 8)?), at + 16),
                size => (u64::from(size), at + 8),
            };
            let next = at.checked_add(size.max(8))?.min(end);
            match path {
                [first, rest @ ..] if *first == name => {
                    // `meta` has four bytes in front of what is inside. In files of some programs it hasn't.
                    let plain = name != *b"meta" || self.head::<8>(inside).is_some_and(|head| head[4..] == *b"hdlr");
                    self.atoms(if plain { inside } else { inside + 4 }, next, rest);
                }
                [] if name == *b"covr" => {
                    self.atoms(inside, next, &[*b"data"]);
                }
                _ => {}
            }
            if path == [*b"data"] && name == *b"data" {
                // Four bytes for the type and four for the language.
                let from = inside + 8;
                self.picture(Found { front: true, from, length: next.saturating_sub(from), escaped: false });
            }
            at = next;
        }
        None
    }

    /// The tags of an MP3. Gives where they end.
    fn id3(&mut self, at: u64) -> Option<u64> {
        let [_, _, _, version, _, flags, size @ ..]: [u8; 10] = self.head(at)?;
        let (from, size) = (at + 10, u64::from(seven(size)));
        // In the older versions, all of the tags are escaped together. The lengths in them are those from before.
        if flags & 0x80 != 0 && version < 4 {
            let inside = plain(self.bytes(from, size)?);
            let mut look = Look::new(Box::new(Cursor::new(inside)), size);
            look.end = look.file.seek(SeekFrom::End(0)).ok()?;
            look.frames(0, look.end, version, flags);
            if let Some(found) = look.found {
                // It has another place here, so only its bytes count.
                self.picture(Found { from, length: 1, ..found });
                self.ready = look.take();
            }
        } else {
            self.frames(from, from + size, version, flags);
        }
        Some(from + size + if flags & 0x10 != 0 { 10 } else { 0 })
    }

    fn frames(&mut self, mut at: u64, end: u64, version: u8, flags: u8) -> Option<()> {
        if flags & 0x40 != 0 && version > 2 {
            let more: [u8; 4] = self.head(at)?;
            at += if version == 3 { 4 + u64::from(u32::from_be_bytes(more)) } else { u64::from(seven(more)) };
        }
        let long = if version == 2 { 6 } else { 10 };
        while at + long < end && !self.done() {
            self.piece()?;
            let (picture, size, flags) = if version == 2 {
                let [a, b, c, x, y, z]: [u8; 6] = self.head(at)?;
                ([a, b, c] == *b"PIC", u32::from_be_bytes([0, x, y, z]), 0)
            } else {
                let [a, b, c, d, w, x, y, z, _, flags]: [u8; 10] = self.head(at)?;
                let size = [w, x, y, z];
                // Version 4 writes 7 bits in each byte. Some programs forget that. Then the next frame isn't where it should be.
                let (small, plain) = (seven(size), u32::from_be_bytes(size));
                let wrong = version == 4 && small != plain && !self.frame_at(at + 10 + u64::from(small), end);
                let size = if version == 4 && !(wrong && self.frame_at(at + 10 + u64::from(plain), end)) {
                    small
                } else {
                    plain
                };
                if a == 0 {
                    // The rest is empty.
                    break;
                }
                ([a, b, c, d] == *b"APIC", size, if version == 4 { flags } else { u8::from(flags & 0xc0 != 0) << 3 })
            };
            let (from, size) = (at + long, u64::from(size));
            // Packed or secret ones are left out.
            if picture && size > 0 && from + size <= end && flags & 0x0c == 0 {
                // Version 4 can say the length again in front.
                let more = if flags & 1 != 0 { 4 } else { 0 };
                self.id3_picture(from + more, size.saturating_sub(more), version, flags & 2 != 0);
            }
            at = from + size;
        }
        None
    }

    /// A frame begins here, or the tags end.
    fn frame_at(&mut self, at: u64, end: u64) -> bool {
        let name = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
        at == end || at < end && self.head::<4>(at).is_some_and(|head| head == [0; 4] || head.into_iter().all(name))
    }

    /// How the words are written, the type, the kind, a description, and then the picture.
    fn id3_picture(&mut self, from: u64, size: u64, version: u8, escaped: bool) -> Option<()> {
        let words = self.bytes(from, size.min(MOST_WORDS))?;
        let written = *words.first()?;
        let after_type = if version == 2 { 4 } else { 2 + words.get(1..)?.iter().position(|byte| *byte == 0)? };
        let kind = *words.get(after_type)?;
        let description = words.get(after_type + 1..)?;
        // Letters of two bytes end with two zeros.
        let length = if matches!(written, 1 | 2) {
            2 * description.as_chunks::<2>().0.iter().position(|two| *two == [0, 0])? + 2
        } else {
            description.iter().position(|byte| *byte == 0)? + 1
        };
        // With escaped bytes, a description can be a byte longer than it was. A picture has one of two beginnings, so it is
        // found a little later too.
        let mut before = after_type + 1 + length;
        if escaped {
            let begins = |place: &usize| {
                words.get(*place..).is_some_and(|rest| {
                    rest.starts_with(&[0xff, 0xd8])
                        || rest.starts_with(b"\x89PNG")
                        || rest.starts_with(&[0xff, 0, 0xd8])
                })
            };
            before = (before..before + 8).find(begins).unwrap_or(before);
        }
        let length = size.checked_sub(before as u64)?;
        self.picture(Found { front: u32::from(kind) == FRONT, from: from + before as u64, length, escaped });
        Some(())
    }
}

/// A number with 7 bits in each byte.
fn seven(bytes: [u8; 4]) -> u32 {
    bytes.into_iter().fold(0, |sum, byte| sum << 7 | u32::from(byte & 0x7f))
}
