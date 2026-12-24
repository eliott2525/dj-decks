//! Made-up songs, as files of several kinds. For all but the MP3, we know every number in the file without the decoder,
//! so a mistake of the decoder can't hide.

use crate::dice::Dice;
use deck_core::{Frame, SILENCE, Track};
use decks_types::Grid;
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Wav16,
    Wav24,
    WavFloat,
    Aiff16,
    Flac16,
    Mp3,
}

impl Kind {
    fn ending(self) -> &'static str {
        match self {
            Kind::Wav16 | Kind::Wav24 | Kind::WavFloat => "wav",
            Kind::Aiff16 => "aiff",
            Kind::Flac16 => "flac",
            Kind::Mp3 => "mp3",
        }
    }
}

/// A song in a file of the Mac, and what must come out of it.
#[derive(Debug, Clone)]
pub struct Song {
    pub name: String,
    pub kind: Kind,
    pub file: PathBuf,
    /// The true beats, which the pretend analysis finds.
    pub grid: Grid,
    /// The sound, never read from a stick.
    pub sound: Arc<Track>,
}

impl Song {
    pub fn frames(&self) -> u64 {
        self.sound.len().unwrap_or(0)
    }
}

/// The songs of a night, with lengths from 20 seconds to `longest`. They are written into `folder`.
pub fn make(folder: &Path, seed: u64, longest: f64) -> Vec<Song> {
    use Kind::*;
    let all = [
        (Wav16, 44_100, 1.0),
        (Flac16, 44_100, 0.8),
        (Aiff16, 48_000, 0.7),
        (Mp3, 44_100, 0.9),
        (Wav24, 48_000, 0.5),
        (Flac16, 48_000, 0.4),
        (WavFloat, 44_100, 0.3),
        (Wav16, 48_000, 0.2),
        (Mp3, 44_100, 0.25),
        (Wav24, 96_000, 0.15),
    ];
    let mut dice = Dice::new(seed);
    all.iter()
        .enumerate()
        .map(|(at, &(kind, rate, part))| {
            let name = format!("{at:02} {kind:?} {rate}");
            let file = folder.join(format!("{name}.{}", kind.ending()));
            // No two songs are equally long: the pretend analysis knows them by their length.
            let seconds = (longest * part).max(20.0) + at as f64 * 0.37;
            let grid = Grid { bpm: dice.between(88.0, 176.0), first: dice.between(0.0, 0.6), bar: true };
            let sound = if kind == Mp3 {
                std::fs::write(&file, mp3(seconds)).unwrap();
                // Nobody can say what an MP3 holds without a decoder. So this one is read once, before the night.
                let (track, _) = deck_decode::open(&file).unwrap().wait();
                Track::from_frames(track.rate(), &frames(&track))
            } else {
                let (bytes, frames) = write(kind, rate, &play(&mut dice, rate, seconds, &grid));
                std::fs::write(&file, bytes).unwrap();
                Track::from_frames(rate, &frames)
            };
            Song { name, kind, file, grid, sound }
        })
        .collect()
}

/// All frames of a track.
pub fn frames(track: &Track) -> Vec<Frame> {
    let mut all = vec![SILENCE; track.len().unwrap_or(0) as usize];
    assert_eq!(track.read(0, &mut all), 0, "a part of a finished track is missing");
    all
}

/// A kick on each beat, a note that changes with each bar, and a little noise. It is never silent for long, and no piece
/// of it comes twice.
fn play(dice: &mut Dice, rate: u32, seconds: f64, grid: &Grid) -> Vec<[f64; 2]> {
    let gap = 60.0 / grid.bpm;
    let notes: Vec<f64> = (0..64).map(|_| 110.0 * 2f64.powf(dice.below(24) as f64 / 12.0)).collect();
    (0..(seconds * f64::from(rate)) as u64)
        .map(|n| {
            let time = n as f64 / f64::from(rate);
            let beat = (time - grid.first) / gap;
            let since = beat.rem_euclid(1.0) * gap;
            let kick = 0.5 * (-since * 25.0).exp() * (TAU * 55.0 * since).sin();
            let note = 0.2 * (TAU * notes[(beat.max(0.0) / 4.0) as usize % 64] * time).sin();
            let noise = dice.between(-0.02, 0.02);
            [kick + note + noise, kick - note + noise]
        })
        .collect()
}

/// The bytes of a file, and the numbers that the decoder must give for it.
fn write(kind: Kind, rate: u32, sound: &[[f64; 2]]) -> (Vec<u8>, Vec<Frame>) {
    let steps = if kind == Kind::Wav24 { 8_388_608.0 } else { 32_768.0 };
    let whole = |x: f64| (x * (steps - 1.0)).round() as i32;
    let back = |x: f64| (f64::from(whole(x)) / steps) as f32;
    let frames = sound.iter().map(|f| if kind == Kind::WavFloat { f.map(|x| x as f32) } else { f.map(back) }).collect();
    let all = sound.as_flattened().iter();
    let bytes = match kind {
        Kind::Wav16 => wav(rate, 1, 16, &all.flat_map(|x| (whole(*x) as i16).to_le_bytes()).collect::<Vec<_>>()),
        Kind::Wav24 => {
            wav(rate, 1, 24, &all.flat_map(|x| whole(*x).to_le_bytes().into_iter().take(3)).collect::<Vec<_>>())
        }
        Kind::WavFloat => wav(rate, 3, 32, &all.flat_map(|x| (*x as f32).to_le_bytes()).collect::<Vec<_>>()),
        Kind::Aiff16 => aiff(rate, &all.flat_map(|x| (whole(*x) as i16).to_be_bytes()).collect::<Vec<_>>()),
        Kind::Flac16 => flac(rate, &sound.iter().map(|f| f.map(|x| whole(x) as i16)).collect::<Vec<_>>()),
        Kind::Mp3 => unreachable!("an MP3 is put together by `mp3`"),
    };
    (bytes, frames)
}

pub fn wav(rate: u32, format: u16, bits: u16, data: &[u8]) -> Vec<u8> {
    let frame = 2 * bits / 8;
    let mut to = b"RIFF".to_vec();
    to.extend((36 + data.len() as u32).to_le_bytes());
    to.extend(b"WAVEfmt ");
    to.extend(16u32.to_le_bytes());
    to.extend([format, 2].into_iter().flat_map(u16::to_le_bytes));
    to.extend([rate, rate * u32::from(frame)].into_iter().flat_map(u32::to_le_bytes));
    to.extend([frame, bits].into_iter().flat_map(u16::to_le_bytes));
    to.extend(b"data");
    to.extend((data.len() as u32).to_le_bytes());
    to.extend(data);
    to
}

fn aiff(rate: u32, data: &[u8]) -> Vec<u8> {
    let mut to = b"FORM".to_vec();
    to.extend((46 + data.len() as u32).to_be_bytes());
    to.extend(b"AIFFCOMM");
    to.extend(18u32.to_be_bytes());
    to.extend(2u16.to_be_bytes());
    to.extend((data.len() as u32 / 4).to_be_bytes());
    to.extend(16u16.to_be_bytes());
    // The rate, as a number of 80 bits.
    let up = rate.leading_zeros();
    to.extend((16_383 + 31 - up as u16).to_be_bytes());
    to.extend((u64::from(rate << up) << 32).to_be_bytes());
    to.extend(b"SSND");
    to.extend((8 + data.len() as u32).to_be_bytes());
    to.extend([0; 8]);
    to.extend(data);
    to
}

/// A FLAC file that packs nothing: each piece holds its numbers as they are. It has the checksums of a real one.
fn flac(rate: u32, sound: &[[i16; 2]]) -> Vec<u8> {
    const PIECE: usize = 4096;
    let mut to = b"fLaC\x80\x00\x00\x22".to_vec();
    to.extend([PIECE as u16; 2].into_iter().flat_map(u16::to_be_bytes));
    to.extend([0; 6]);
    // 20 bits for the rate, 3 for the channels less one, 5 for the bits less one, 36 for the length.
    to.extend(((u64::from(rate) << 44) | (1 << 41) | (15 << 36) | sound.len() as u64).to_be_bytes());
    to.extend([0; 16]);
    for (number, piece) in sound.chunks(PIECE).enumerate() {
        let begin = to.len();
        // The length of the piece is in 16 bits after the number. The rate is the one of the file.
        to.extend([0xFF, 0xF8, 0x70, 0x18]);
        // The number of the piece, written like a letter in UTF-8.
        let letter = char::from_u32(number as u32).expect("the song is too long for this small writer");
        to.extend(letter.encode_utf8(&mut [0; 4]).as_bytes());
        to.extend((piece.len() as u16 - 1).to_be_bytes());
        to.push(checksum(&to[begin..], 8, 0x07) as u8);
        for side in 0..2 {
            to.push(0x02);
            to.extend(piece.iter().flat_map(|frame| frame[side].to_be_bytes()));
        }
        let sum = checksum(&to[begin..], 16, 0x8005);
        to.extend(sum.to_be_bytes());
    }
    to
}

fn checksum(bytes: &[u8], bits: u32, poly: u16) -> u16 {
    let (top, mask) = (1u16 << (bits - 1), u16::MAX >> (16 - bits));
    bytes.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ (u16::from(*byte) << (bits - 8)), |sum, _| {
            (if sum & top == 0 { sum << 1 } else { (sum << 1) ^ poly }) & mask
        })
    })
}

/// The half second of the decoder's own MP3, again and again.
fn mp3(seconds: f64) -> Vec<u8> {
    let short = include_bytes!("../../../engine/decode/tests/files/mp3_noxing.mp3");
    // An ID3 tag says its length in 4 times 7 bits.
    let tag = if short.starts_with(b"ID3") {
        short[6..10].iter().fold(0, |all, x| (all << 7) | usize::from(*x)) + 10
    } else {
        0
    };
    short[tag..].repeat((seconds * 2.0).ceil() as usize)
}
