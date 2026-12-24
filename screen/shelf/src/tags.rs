//! The tags of a file that nobody prepared. They can be wrong in any way (rule F2).

use crate::folder::tidy;
use deck_catalogue::{Key, Song};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::well_known::METADATA_ID_ID3V1;
use symphonia::core::meta::{MetadataOptions, MetadataReader, MetadataRevision, StandardTag, Tag};
use symphonia::default::meta::Id3v2Reader;

/// Tags in a WAV are never larger than this, with all pictures.
const LARGEST: u64 = 32 << 20;
/// No track is longer than a day.
const DAY: f64 = 86_400.0;

/// What a file says about itself. Empty when it doesn't.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    title: String,
    artist: String,
    album: String,
    genre: String,
    bpm: Option<f64>,
    key: Option<Key>,
    seconds: Option<f64>,
}

impl Tags {
    /// What the file doesn't say stays as it is.
    pub fn write_into(self, song: &mut Song) {
        for (from, to) in [
            (self.title, &mut song.title),
            (self.artist, &mut song.artist),
            (self.album, &mut song.album),
            (self.genre, &mut song.genre),
        ] {
            if !from.is_empty() {
                *to = from;
            }
        }
        song.bpm = self.bpm.or(song.bpm);
        song.key = self.key.or(song.key);
        song.seconds = self.seconds.unwrap_or(song.seconds);
    }

    /// The first one of each kind counts.
    fn text(&mut self, field: Field, text: &str) {
        let place = match field {
            Field::Title => &mut self.title,
            Field::Artist => &mut self.artist,
            Field::Album => &mut self.album,
            Field::Genre => &mut self.genre,
            Field::Bpm => {
                // A few programs write a comma.
                let bpm = text.trim_matches(|c: char| c.is_whitespace() || c == '\0').replace(',', ".").parse();
                self.bpm = self.bpm.or(bpm.ok().filter(|bpm| (20.0..=999.0).contains(bpm)));
                return;
            }
            Field::Key => {
                self.key = self.key.or_else(|| key(tidy(text).as_str()));
                return;
            }
        };
        if place.is_empty() {
            *place = tidy(text);
        }
    }

    fn take(&mut self, from: &MetadataRevision) {
        for tag in &from.media.tags {
            if let Some((field, text)) = field(tag) {
                self.text(field, &text);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Artist,
    Album,
    Genre,
    Bpm,
    Key,
}

fn field(tag: &Tag) -> Option<(Field, String)> {
    let (field, text) = match &tag.std {
        Some(StandardTag::TrackTitle(text)) => (Field::Title, text.to_string()),
        Some(StandardTag::Artist(text)) => (Field::Artist, text.to_string()),
        Some(StandardTag::Album(text)) => (Field::Album, text.to_string()),
        Some(StandardTag::Genre(text)) => (Field::Genre, text.to_string()),
        Some(StandardTag::InitialKey(text)) => (Field::Key, text.to_string()),
        // As it was written: the ready number has no place for 126.5.
        _ => match tag.raw.key.rsplit(':').next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "tbpm" | "tbp" | "bpm" | "tmpo" | "tempo" => (Field::Bpm, tag.raw.value.to_string()),
            "tkey" | "tke" | "key" | "initialkey" | "initial key" => (Field::Key, tag.raw.value.to_string()),
            _ => return None,
        },
    };
    Some((field, text))
}

/// `8A`, `Am` and the like, and also the other wheel that some programs use: `1m` is A minor, and `1d` is C major.
fn key(text: &str) -> Option<Key> {
    let other = || {
        let (number, letter) = text.split_at_checked(text.len().checked_sub(1)?)?;
        let number = number.parse::<u8>().ok().filter(|number| (1..=12).contains(number))?;
        let letter = match letter {
            "m" => 'A',
            "d" => 'B',
            _ => return None,
        };
        Key::parse(&format!("{}{letter}", (number + 6) % 12 + 1))
    };
    Key::parse(text).or_else(other)
}

/// `None` when it isn't music, or can't be read.
pub fn read(path: &Path) -> Option<Tags> {
    // A pipe could let us wait for ever.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut tags = Tags::default();
    let mut file = File::open(path).ok()?;
    let _ = wave_tags(&mut file, &mut tags);
    file.seek(SeekFrom::Start(0)).ok()?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let (options, meta) = (FormatOptions::default(), MetadataOptions::default());
    let mut format = symphonia::default::get_probe().probe(&Hint::new(), stream, options, meta).ok()?;

    let mut all = format.metadata();
    let mut found = Vec::new();
    loop {
        found.extend(all.current().cloned());
        if all.pop().is_none() {
            break;
        }
    }
    // The newest first, and the oldest kind last: it has only 30 letters.
    let oldest = |tags: &&MetadataRevision| tags.info.metadata == METADATA_ID_ID3V1;
    found.iter().rev().filter(|tags| !oldest(tags)).for_each(|from| tags.take(from));
    found.iter().filter(oldest).for_each(|from| tags.take(from));

    let track = format.default_track(TrackType::Audio)?;
    let rate = track.codec_params.as_ref().and_then(|params| params.audio()).and_then(|audio| audio.sample_rate);
    let seconds = match (track.num_frames, rate, track.duration, track.time_base) {
        (Some(frames), Some(rate), ..) if rate > 0 => Some(frames as f64 / f64::from(rate)),
        (_, _, Some(ticks), Some(base)) => {
            Some(ticks.get() as f64 * f64::from(base.numer.get()) / f64::from(base.denom.get()))
        }
        _ => None,
    };
    tags.seconds = seconds.filter(|seconds| *seconds > 0.0 && *seconds <= DAY);
    Some(tags)
}

/// Symphonia forgets the names in a WAV, and doesn't look behind the sound, where most programs put them.
fn wave_tags(file: &mut File, tags: &mut Tags) -> std::io::Result<()> {
    let length = file.metadata()?.len();
    let mut start = [0; 12];
    file.read_exact(&mut start)?;
    if !start.starts_with(b"RIFF") || !start.ends_with(b"WAVE") {
        return Ok(());
    }
    let mut place = 12;
    let mut names = Vec::new();
    // No real file has more pieces.
    for _ in 0..1000 {
        if place + 8 > length {
            break;
        }
        let mut head = [0; 8];
        file.seek(SeekFrom::Start(place))?;
        file.read_exact(&mut head)?;
        let [name @ .., a, b, c, d] = head;
        let size = u64::from(u32::from_le_bytes([a, b, c, d]));
        if matches!(&name, b"LIST" | b"id3 " | b"ID3 ") && size < LARGEST && place + 8 + size <= length {
            let mut inside = vec![0; size as usize];
            file.read_exact(&mut inside)?;
            if &name == b"LIST" {
                names = inside;
            } else {
                let stream = MediaSourceStream::new(Box::new(Cursor::new(inside)), Default::default());
                let read = Id3v2Reader::try_new(stream, MetadataOptions::default()).and_then(|mut all| all.read_all());
                read.iter().for_each(|all| tags.take(&all.revision));
            }
        }
        place += 8 + size + size % 2;
    }
    if let Some(list) = names.strip_prefix(b"INFO") {
        short_names(list, tags);
    }
    Ok(())
}

fn short_names(mut list: &[u8], tags: &mut Tags) {
    while let Some((head, rest)) = list.split_first_chunk::<8>() {
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(text) = rest.get(..size) else { return };
        let field = match &head[..4] {
            b"INAM" => Some(Field::Title),
            b"IART" => Some(Field::Artist),
            b"IPRD" => Some(Field::Album),
            b"IGNR" => Some(Field::Genre),
            _ => None,
        };
        if let Some(field) = field {
            tags.text(field, String::from_utf8_lossy(text).trim_end_matches('\0'));
        }
        list = rest.get(size + size % 2..).unwrap_or_default();
    }
}
