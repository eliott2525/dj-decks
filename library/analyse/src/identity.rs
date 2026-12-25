//! Who a file is: a hash of the packed sound inside it. Nothing is decoded.
//!
//! The hash covers the kind of packing, the sample rate, the number of channels, how much silence the decoder leaves out
//! at the start, and then all packed sound. When all of these are the same, our decoder gives the same first frame.
//! So a grid that belongs to an id never moves against the sound, as long as the decoder is the same.

use deck_decode::Problem;
use decks_types::AudioId;
use std::fs::File;
use std::io::{self, Cursor, ErrorKind, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioCodecId;
use symphonia::core::codecs::audio::well_known::*;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::well_known::METADATA_ID_ID3V1;
use symphonia::core::meta::{Metadata, MetadataOptions, MetadataReader, MetadataRevision, StandardTag};
use symphonia::default::meta::Id3v2Reader;

/// Who a file is, and what its tags say.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub id: AudioId,
    /// The name of the file without its ending, when there is no title.
    pub title: String,
    /// Empty when the file doesn't say.
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub seconds: f64,
}

/// Goes into each hash. When it changes, every song becomes another one, and all corrections lose their song.
const WHAT: &[u8] = b"dj-decks packed sound 1";

const NO_MUSIC: &str = "This isn't music, or it is a kind of music file that we don't read.";
/// The sample rates of real music, with room on both sides. Wrong bytes can say anything, and then a waveform or a change
/// of the rate would need more memory than there is.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=768_000;
const NO_SOUND: &str = "There is no sound in this file.";

/// Reads a whole file without decoding it. It never writes into it.
pub fn identify(file: &Path) -> Result<Identity, String> {
    // A damaged file must not stop the search through a folder.
    catch_unwind(AssertUnwindSafe(|| read(file))).unwrap_or_else(|_| Err("This file is damaged.".into()))
}

fn read(path: &Path) -> Result<Identity, String> {
    let cant = |err: io::Error| format!("This file can't be read: {err}.");
    let mut file = File::open(path).map_err(cant)?;
    let length = read_all(&mut file).map_err(cant)?;
    if length == 0 {
        return Err("This file is empty.".into());
    }
    // The decoder says itself which sound it plays and what it leaves out, so that both are always the same.
    let edges = deck_decode::edges(path).map_err(|problem| match problem {
        Problem::Unreadable(why) => format!("This file can't be read: {why}."),
        Problem::Unknown(Some(kind)) => format!("This is a kind of music file that we don't read: {kind}."),
        Problem::Unknown(None) => NO_MUSIC.into(),
        Problem::Empty => NO_SOUND.into(),
    })?;

    let mut identity = Identity {
        id: AudioId([0; 16]),
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        genre: String::new(),
        seconds: 0.0,
    };
    let mut start = [0; 4];
    let is_flac = file.seek(SeekFrom::Start(0)).and_then(|_| file.read_exact(&mut start)).is_ok() && start == *b"fLaC";
    let _ = read_wave_tags(&mut file, length, &mut identity);
    file.seek(SeekFrom::Start(0)).map_err(cant)?;
    let source = |file| deck_decode::source(file).map_err(cant);
    // Tags after the sound are read too, but nothing in them counts as sound.
    let tags_follow = edges.end < length;
    let mut whole = open(if tags_follow { Box::new(file) } else { source(file)? })?;
    read_tags(whole.metadata(), tags_follow || !is_flac, &mut identity);
    if identity.title.is_empty() {
        identity.title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }
    let mut sound = if tags_follow { open(source(File::open(path).map_err(cant)?)?)? } else { whole };

    let track = sound.tracks().iter().find(|track| track.id == edges.track).ok_or(NO_SOUND)?;
    let Some(CodecParameters::Audio(params)) = &track.codec_params else { return Err(NO_SOUND.into()) };
    let (track_id, time_base) = (track.id, track.time_base);
    let rate = params.sample_rate.filter(|rate| *rate > 0).ok_or("This file doesn't say its sample rate.")?;
    if !RATES.contains(&rate) {
        return Err(format!("This file is damaged: it says that it has {rate} samples in a second."));
    }
    let seconds = |ticks: u64| match time_base {
        Some(base) => ticks as f64 * f64::from(base.numer.get()) / f64::from(base.denom.get()),
        None => ticks as f64 / f64::from(rate),
    };

    let mut hash = blake3::Hasher::new();
    hash.update(WHAT);
    hash.update(packing(params.codec).ok_or("This is a kind of music file that we don't read.")?.as_bytes());
    hash.update(&rate.to_le_bytes());
    hash.update(&(params.channels.as_ref().map_or(0, |c| c.count()) as u32).to_le_bytes());
    hash.update(&edges.delay.to_le_bytes());
    let (mut ticks, mut bytes) = (0, 0);
    loop {
        match sound.next_packet() {
            Ok(Some(packet)) if packet.track_id == track_id => {
                hash.update(&packet.data);
                bytes += packet.data.len();
                ticks += packet.dur.get();
            }
            Ok(Some(_)) | Err(Error::ResetRequired) => {}
            Ok(None) => break,
            // The disk has a problem. The sound that we have isn't all of it, so this would be the wrong song.
            Err(Error::IoError(err)) if err.kind() != ErrorKind::UnexpectedEof => return Err(cant(err)),
            // The file stops early or is damaged here. The decoder stops here too.
            Err(_) => break,
        }
    }
    if bytes == 0 {
        return Err(NO_SOUND.into());
    }
    hash.finalize_xof().fill(&mut identity.id.0);
    let left = seconds(ticks) - edges.delay as f64 / f64::from(rate);
    identity.seconds = match edges.frames {
        Some(frames) => left.min(frames as f64 / f64::from(rate)),
        None => left - edges.padding as f64 / f64::from(rate),
    }
    .max(0.0);
    Ok(identity)
}

/// Reads every byte once, and gives their number. A disk that fails anywhere is noticed here. Later it could look like
/// the end of the file, or like a tag that isn't there, and the file would be taken for another song. The system keeps
/// what it read, so the rest hardly touches the disk.
fn read_all(file: &mut File) -> io::Result<u64> {
    let mut length = 0;
    let mut piece = vec![0; 1 << 18];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return Ok(length),
            Ok(more) => length += more as u64,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}

fn open(source: Box<dyn MediaSource>) -> Result<Box<dyn FormatReader>, String> {
    let stream = MediaSourceStream::new(source, Default::default());
    let (options, tags) = (FormatOptions::default(), MetadataOptions::default());
    symphonia::default::get_probe().probe(&Hint::new(), stream, options, tags).map_err(|err| match err {
        Error::IoError(err) if err.kind() != ErrorKind::UnexpectedEof => format!("This file can't be read: {err}."),
        _ => NO_MUSIC.into(),
    })
}

/// Our own name for each kind of packing. Symphonia's numbers could change with its next version, and every id with
/// them.
fn packing(codec: AudioCodecId) -> Option<&'static str> {
    Some(match codec {
        CODEC_ID_MP1 => "mp1",
        CODEC_ID_MP2 => "mp2",
        CODEC_ID_MP3 => "mp3",
        CODEC_ID_AAC => "aac",
        CODEC_ID_ALAC => "alac",
        CODEC_ID_FLAC => "flac",
        CODEC_ID_PCM_U8 => "u8",
        CODEC_ID_PCM_S8 => "s8",
        CODEC_ID_PCM_S16LE => "s16le",
        CODEC_ID_PCM_S16BE => "s16be",
        CODEC_ID_PCM_S24LE => "s24le",
        CODEC_ID_PCM_S24BE => "s24be",
        CODEC_ID_PCM_S32LE => "s32le",
        CODEC_ID_PCM_S32BE => "s32be",
        CODEC_ID_PCM_F32LE => "f32le",
        CODEC_ID_PCM_F32BE => "f32be",
        CODEC_ID_PCM_F64LE => "f64le",
        CODEC_ID_PCM_F64BE => "f64be",
        CODEC_ID_PCM_ALAW => "alaw",
        CODEC_ID_PCM_MULAW => "mulaw",
        _ => return None,
    })
}

/// A file can have several kinds of tags. Later ones win, except the oldest kind, which has only 30 letters. `oldest`:
/// whether what looks like that one is no sound.
fn read_tags(mut all: Metadata, oldest: bool, to: &mut Identity) {
    loop {
        let revision = all.current().filter(|revision| oldest || revision.info.metadata != METADATA_ID_ID3V1);
        revision.into_iter().for_each(|revision| take_tags(revision, to));
        if all.pop().is_none() {
            return;
        }
    }
}

fn take_tags(from: &MetadataRevision, to: &mut Identity) {
    // The first one of each kind wins, so it comes last here.
    for tag in from.media.tags.iter().rev() {
        let (place, text) = match &tag.std {
            Some(StandardTag::TrackTitle(text)) => (&mut to.title, text),
            Some(StandardTag::Artist(text)) => (&mut to.artist, text),
            Some(StandardTag::Album(text)) => (&mut to.album, text),
            Some(StandardTag::Genre(text)) => (&mut to.genre, text),
            _ => continue,
        };
        let text = plain(text);
        if !text.is_empty() && (place.is_empty() || from.info.metadata != METADATA_ID_ID3V1) {
            *place = text.into();
        }
    }
}

fn plain(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\0')
}

/// The tags of a WAV. Symphonia 0.6.1 reads the list `INFO` and forgets it, and doesn't look behind the sound, where
/// most programs put their ID3 tags. Damage in the tags is no reason to refuse the music.
fn read_wave_tags(file: &mut File, length: u64, to: &mut Identity) -> io::Result<()> {
    let mut start = [0; 4];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut start)?;
    if start != *b"RIFF" {
        return Ok(());
    }
    let mut place = 12;
    while place + 8 <= length {
        let mut head = [0; 8];
        file.seek(SeekFrom::Start(place))?;
        file.read_exact(&mut head)?;
        let size = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        let tags = matches!(&head[..4], b"LIST" | b"id3 " | b"ID3 ");
        if tags && size < LARGEST_TAGS && place + 8 + size <= length {
            let mut inside = vec![0; size as usize];
            file.read_exact(&mut inside)?;
            if let Some(list) = inside.strip_prefix(b"INFO") {
                read_info(list, to);
            } else if &head[..4] != b"LIST" {
                let stream = MediaSourceStream::new(Box::new(Cursor::new(inside)), Default::default());
                let read = Id3v2Reader::try_new(stream, MetadataOptions::default()).and_then(|mut r| r.read_all());
                read.iter().for_each(|tags| take_tags(&tags.revision, to));
            }
        }
        place += 8 + size + size % 2;
    }
    Ok(())
}

/// Tags in a WAV are never larger than this, with all pictures.
const LARGEST_TAGS: u64 = 1 << 26;

fn read_info(mut list: &[u8], to: &mut Identity) {
    while let Some((head, rest)) = list.split_first_chunk::<8>() {
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(text) = rest.get(..size) else { return };
        let place = match &head[..4] {
            b"INAM" => Some(&mut to.title),
            b"IART" => Some(&mut to.artist),
            b"IPRD" => Some(&mut to.album),
            b"IGNR" => Some(&mut to.genre),
            _ => None,
        };
        let text = String::from_utf8_lossy(text);
        if let Some(place) = place.filter(|place| place.is_empty()) {
            *place = plain(&text).into();
        }
        list = rest.get(size + size % 2..).unwrap_or_default();
    }
}
