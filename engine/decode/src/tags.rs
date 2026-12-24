//! Finds where the sound ends in a file that has no end of its own.
//!
//! An MP3 is a row of packets, and programs put titles and pictures after the last one. The reader would go on looking
//! for packets in there, and a picture can look like one. A FLAC has no tags at its end by its own rules, but old
//! programs put some there, and then the reader left out the last packet.

use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

/// Kinds of files that say themselves where their sound is.
fn has_an_end(head: &[u8]) -> bool {
    [b"RIFF", b"FORM"].iter().any(|start| head.starts_with(*start)) || head.get(4..8) == Some(b"ftyp")
}

/// The place after the last byte that can be sound, and leaves the file at its start.
pub(crate) fn sound_end(file: &mut impl MediaSource) -> io::Result<u64> {
    let length = file.byte_len().ok_or(io::ErrorKind::Unsupported)?;
    let head = read_at(file, 0, length)?;
    let end = if has_an_end(&head) { length } else { before_tags(file, length, head.starts_with(b"fLaC"))? };
    file.seek(SeekFrom::Start(0))?;
    Ok(end)
}

/// Whether the title, the artist, the album, the year and the comment of an ID3v1 tag are text. The last two bytes of the
/// comment can be a 0 and the number of the track.
fn is_text(tag: &[u8; 128]) -> bool {
    tag[3..125].iter().all(|sign| matches!(sign, 0 | b'\t' | b'\n' | b'\r' | b' '..=b'~' | 128..))
}

/// Where the tags at the end begin: ID3v1, ID3v2, APE and Lyrics3, in any order. A FLAC has no tags there by its own
/// rules, so the three letters TAG can as well be sound. Then the rest has to look like a tag too.
fn before_tags(file: &mut impl MediaSource, length: u64, is_flac: bool) -> io::Result<u64> {
    let mut end = length;
    loop {
        let mut last = [0; 128];
        let known = end.min(128) as usize;
        file.seek(SeekFrom::Start(end - known as u64))?;
        file.read_exact(&mut last[128 - known..])?;
        let number = |from: usize| u32::from_le_bytes([last[from], last[from + 1], last[from + 2], last[from + 3]]);
        // The size, and how the first bytes begin when that size is right.
        let (size, starts): (u64, fn(&[u8; 12]) -> bool) = if last.starts_with(b"TAG") && (!is_flac || is_text(&last)) {
            (128, |_| true)
        } else if last[96..].starts_with(b"APETAGEX") {
            let size = u64::from(number(108));
            if number(116) >> 31 == 1 {
                (size + 32, |first| first.starts_with(b"APETAGEX"))
            } else {
                // Without a head, it begins with an entry: its size, 4 bytes of flags, and its name. An empty tag is
                // only its end.
                (size, |first| matches!(first[8], b' '..=b'~') || first.starts_with(b"APETAGEX"))
            }
        } else if last[118..].starts_with(b"3DI") {
            let size = last[124..].iter().fold(0, |sum, byte| sum << 7 | u64::from(byte & 0x7f));
            (size + 20, |first| first.starts_with(b"ID3"))
        } else if last.ends_with(b"LYRICS200") {
            let size = std::str::from_utf8(&last[113..119]).ok().and_then(|text| text.parse::<u64>().ok());
            (size.map_or(0, |size| size + 15), |first| first.starts_with(b"LYRICSBEGIN"))
        } else {
            return Ok(end);
        };
        // A wrong size must never cut off music.
        if size == 0 || size >= end || !starts(&read_at(file, end - size, end)?) {
            return Ok(end);
        }
        end -= size;
    }
}

/// The 12 bytes from this place on. What lies after `end` is 0.
fn read_at(file: &mut impl MediaSource, place: u64, end: u64) -> io::Result<[u8; 12]> {
    let mut bytes = [0; 12];
    let there = (end - place).min(12) as usize;
    file.seek(SeekFrom::Start(place))?;
    file.read_exact(&mut bytes[..there])?;
    Ok(bytes)
}

/// The first bytes of a file, as if it ended there.
pub(crate) struct Until<S> {
    file: S,
    end: u64,
    place: u64,
}

impl<S: MediaSource> Until<S> {
    /// The file must be at its start.
    pub(crate) fn new(file: S, end: u64) -> Until<S> {
        Until { file, end, place: 0 }
    }
}

impl<S: MediaSource> Read for Until<S> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_sub(self.place).min(to.len() as u64) as usize;
        let got = self.file.read(&mut to[..left])?;
        self.place += got as u64;
        Ok(got)
    }
}

impl<S: MediaSource> Seek for Until<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::End(back) => SeekFrom::Start(self.end.saturating_add_signed(back)),
            other => other,
        };
        self.place = self.file.seek(to)?;
        Ok(self.place)
    }
}

impl<S: MediaSource> MediaSource for Until<S> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.end)
    }
}
