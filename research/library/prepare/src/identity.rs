//! Who a file is: a hash of the packed sound inside it. Nothing is decoded.
//!
//! The hash covers the kind of packing, the sample rate, the number of channels, how much silence the decoder leaves out
//! at the start, and then all packed sound. When all of these are the same, our decoder gives the same first frame.
//! So a grid that belongs to an id never moves against the sound, as long as the decoder is the same.

// The engine's own code, so that both always leave out the same silence. See the note on what chapter 3 should do.
#[rustfmt::skip]
#[path = "../../../../engine/decode/src/mp4.rs"]
mod mp4;
#[rustfmt::skip]
#[path = "../../../../engine/decode/src/wave.rs"]
mod wave_file;

use library_types::AudioId;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::*;
use symphonia::core::codecs::audio::{AudioCodecId, AudioCodecParameters};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::well_known::FORMAT_ID_ISOMP4;
use symphonia::core::formats::{FormatOptions, FormatReader, Track, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, StandardTag};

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

/// Reads a whole file without decoding it.
pub fn identify(file: &Path) -> Result<Identity, String> {
    // A damaged file must not stop the search through a folder.
    catch_unwind(AssertUnwindSafe(|| read(file))).unwrap_or_else(|_| Err("This file is damaged.".into()))
}

fn read(path: &Path) -> Result<Identity, String> {
    let cant = |err: io::Error| format!("This file can't be read: {err}.");
    let mut file = File::open(path).map_err(cant)?;
    let length = file.metadata().map_err(cant)?.len();
    if length == 0 {
        return Err("This file is empty.".into());
    }
    let mut head = [0; 12];
    let got = file.read(&mut head).map_err(cant)?;
    file.seek(SeekFrom::Start(0)).map_err(cant)?;
    let boxes = got == 12 && head[4..8] == *b"ftyp";
    let edits = mp4::sniff_mp4_edits(&mut file);
    if boxes && edits.is_none() {
        return Err("This M4A isn't complete. Copy or download it again.".into());
    }
    let framed = boxes || [b"RIFF", b"FORM", b"fLaC"].iter().any(|start| head.starts_with(*start));
    // An MP3 has no end of its own. The reader would look for sound in the tags after it, and find some in a picture.
    let end = if framed { length } else { before_tags(&mut file, length).map_err(cant)? };

    let mut whole = open(wave_file::PatchedWav::wrap_if_zero_sized(file))?;
    let mut identity = Identity {
        id: AudioId([0; 16]),
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        genre: String::new(),
        seconds: 0.0,
    };
    let itunes =
        if whole.format_info().format == FORMAT_ID_ISOMP4 { mp4::parse_itunsmpb(whole.metadata()) } else { None };
    read_tags(whole.as_mut(), &mut identity);
    if identity.title.is_empty() {
        identity.title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }

    let mut sound = if end == length { whole } else { open(Box::new(Until::new(path, end).map_err(cant)?))? };
    let (track, params) = sound_track(sound.as_ref()).ok_or("There is no sound in this file.")?;
    let (track_id, time_base) = (track.id, track.time_base);
    let rate = params.sample_rate.ok_or("This file doesn't say its sample rate.")?;
    let seconds = |ticks: u64| match time_base {
        Some(base) => ticks as f64 * f64::from(base.numer.get()) / f64::from(base.denom.get()),
        None => ticks as f64 / f64::from(rate),
    };
    // The same choice as in `deck_decode`.
    let trim = if boxes {
        let frames = track.num_frames.or(track.duration.map(|d| (seconds(d.get()) * f64::from(rate)).round() as u64));
        let edits = edits.unwrap_or_default();
        let frames = frames.filter(|&n| n > 0 && !edits.fragmented);
        itunes.or_else(|| edits.trim_for(track.id, rate, params.codec == CODEC_ID_AAC, frames)).unwrap_or_default()
    } else {
        let [delay, padding] = [track.delay, track.padding].map(|n| u64::from(n.unwrap_or(0)));
        mp4::Mp4Trim { delay, valid_frames: None, padding }
    };

    let mut hash = blake3::Hasher::new();
    hash.update(WHAT);
    hash.update(packing(params.codec).ok_or("This is a kind of music file that we don't read.")?.as_bytes());
    hash.update(&rate.to_le_bytes());
    hash.update(&(params.channels.as_ref().map_or(0, |c| c.count()) as u32).to_le_bytes());
    hash.update(&trim.delay.to_le_bytes());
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
        return Err("There is no sound in this file.".into());
    }
    hash.finalize_xof().fill(&mut identity.id.0);
    let left = seconds(ticks) - trim.delay as f64 / f64::from(rate);
    identity.seconds = match trim.valid_frames {
        Some(frames) => left.min(frames as f64 / f64::from(rate)),
        None => left - trim.padding as f64 / f64::from(rate),
    }
    .max(0.0);
    Ok(identity)
}

fn open(source: Box<dyn MediaSource>) -> Result<Box<dyn FormatReader>, String> {
    let stream = MediaSourceStream::new(source, Default::default());
    let (options, tags) = (FormatOptions::default(), MetadataOptions::default());
    symphonia::default::get_probe().probe(&Hint::new(), stream, options, tags).map_err(|err| match err {
        Error::IoError(err) if err.kind() != ErrorKind::UnexpectedEof => format!("This file can't be read: {err}."),
        _ => "This isn't music, or it is a kind of music file that we don't read.".into(),
    })
}

fn sound_track(format: &dyn FormatReader) -> Option<(&Track, &AudioCodecParameters)> {
    let track = format.default_track(TrackType::Audio);
    let track = track.or_else(|| format.tracks().iter().find(|t| t.track_type() == Some(TrackType::Audio)))?;
    match &track.codec_params {
        Some(CodecParameters::Audio(params)) => Some((track, params)),
        _ => None,
    }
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

/// A file can have several kinds of tags. The ones at the end come first and are the older kind, so later ones win.
fn read_tags(format: &mut dyn FormatReader, to: &mut Identity) {
    let mut all = format.metadata();
    loop {
        for tag in all.current().iter().flat_map(|revision| &revision.media.tags).rev() {
            let (place, text) = match &tag.std {
                Some(StandardTag::TrackTitle(text)) => (&mut to.title, text),
                Some(StandardTag::Artist(text)) => (&mut to.artist, text),
                Some(StandardTag::Album(text)) => (&mut to.album, text),
                Some(StandardTag::Genre(text)) => (&mut to.genre, text),
                _ => continue,
            };
            let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if !text.is_empty() {
                *place = text.into();
            }
        }
        if all.pop().is_none() {
            return;
        }
    }
}

/// Where the sound ends, when tags follow it: ID3v1, ID3v2 at the end, APE and Lyrics3, in any order.
fn before_tags(file: &mut File, length: u64) -> io::Result<u64> {
    let mut end = length;
    loop {
        let mut last = [0; 128];
        let known = end.min(128) as usize;
        file.seek(SeekFrom::Start(end - known as u64))?;
        file.read_exact(&mut last[128 - known..])?;
        let number = |from: usize| u32::from_le_bytes([last[from], last[from + 1], last[from + 2], last[from + 3]]);
        let size = if last.starts_with(b"TAG") {
            128
        } else if last[96..].starts_with(b"APETAGEX") {
            let head = if number(116) >> 31 == 1 { 32 } else { 0 };
            u64::from(number(108)) + head
        } else if last[118..].starts_with(b"3DI") {
            last[124..].iter().fold(0, |sum, byte| sum << 7 | u64::from(byte & 0x7f)) + 20
        } else if last.ends_with(b"LYRICS200") {
            let size = std::str::from_utf8(&last[113..119]).ok().and_then(|text| text.parse::<u64>().ok());
            size.map_or(0, |size| size + 15)
        } else {
            0
        };
        if size == 0 || size >= end {
            file.seek(SeekFrom::Start(0))?;
            return Ok(end);
        }
        end -= size;
    }
}

/// The first bytes of a file, as if it ended there.
struct Until {
    file: File,
    end: u64,
    place: u64,
}

impl Until {
    fn new(path: &Path, end: u64) -> io::Result<Until> {
        Ok(Until { file: File::open(path)?, end, place: 0 })
    }
}

impl Read for Until {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_sub(self.place).min(to.len() as u64) as usize;
        let got = self.file.read(&mut to[..left])?;
        self.place += got as u64;
        Ok(got)
    }
}

impl Seek for Until {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::End(back) => SeekFrom::Start(self.end.saturating_add_signed(back)),
            other => other,
        };
        self.place = self.file.seek(to)?;
        Ok(self.place)
    }
}

impl MediaSource for Until {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.end)
    }
}
