//! Draws the waveform of a track. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod bands;

use deck_core::Track;

/// Goes up when a drawing can change.
pub const VERSION: u32 = 1;

/// Columns for each second of music. It divides 44,100, 48,000, 88,200, 96,000 and 192,000.
pub const PER_SECOND: u32 = 150;

/// What is drawn at one place. 255 is full volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Column {
    /// The loudest number, left or right.
    pub peak: u8,
    /// The loudest number of the low, middle and high sounds.
    pub low: u8,
    pub mid: u8,
    pub high: u8,
}

/// The whole drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wave {
    pub rate: u32,
    /// The length of the track, in frames.
    pub frames: u64,
    pub columns: Vec<Column>,
}

/// These bytes aren't a waveform, or something in them has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged;

/// Draws a finished track.
pub fn draw(track: &Track) -> Wave {
    let rate = track.rate();
    let frames = track.len().unwrap_or(track.decoded());
    let count = (u128::from(frames) * u128::from(PER_SECOND)).div_ceil(u128::from(rate)) as usize;
    let mut columns = Vec::with_capacity(count);
    // The first frame after column `n`.
    let end = |n: usize| ((n as u128 + 1) * u128::from(rate) / u128::from(PER_SECOND)) as u64;
    let mut loudest = [0.0_f32; 4];
    let mut place = 0;
    let finish = |loudest: &mut [f32; 4]| {
        let [peak, low, mid, high] = std::mem::take(loudest).map(|x| (255.0 * f64::from(x)).round().min(255.0) as u8);
        Column { peak, low, mid, high }
    };
    bands::each(track, frames, |[l, r], [low, mid, high]| {
        // At fewer than 150 frames per second, some columns have none.
        while place >= end(columns.len()) {
            columns.push(finish(&mut loudest));
        }
        for (old, new) in loudest.iter_mut().zip([l.abs().max(r.abs()), low, mid, high]) {
            *old = old.max(new);
        }
        place += 1;
    });
    while columns.len() < count {
        columns.push(finish(&mut loudest));
    }
    Wave { rate, frames, columns }
}

/// The first bytes, with the version of the format at the end. The version of the drawing is [`VERSION`]: an older
/// drawing can still be read.
const START: [u8; 8] = *b"deckwav1";
/// The start, the rate and the length.
const HEAD: usize = START.len() + 4 + 8;
/// The checksum at the end, over all bytes before it.
const CHECK: usize = 16;

impl Wave {
    /// The whole track in this many columns, for the small drawing. Fewer when the track has fewer columns.
    pub fn overview(&self, width: usize) -> Vec<Column> {
        let all = self.columns.len();
        let width = width.min(all);
        let edge = |n: usize| (n as u128 * all as u128 / width as u128) as usize;
        (0..width).map(|n| self.columns[edge(n)..edge(n + 1)].iter().fold(Column::default(), louder)).collect()
    }

    /// Four bytes for each column, one after the other. Numbers have their smallest byte first.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEAD + 4 * self.columns.len() + CHECK);
        bytes.extend(START);
        bytes.extend(self.rate.to_le_bytes());
        bytes.extend(self.frames.to_le_bytes());
        bytes.extend(self.columns.iter().flat_map(|c| [c.peak, c.low, c.mid, c.high]));
        let check = check(&bytes);
        bytes.extend(check);
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Wave, Damaged> {
        let (inside, end) = bytes.split_last_chunk::<CHECK>().ok_or(Damaged)?;
        let (head, columns) = inside.split_first_chunk::<HEAD>().ok_or(Damaged)?;
        let (columns, rest) = columns.as_chunks::<4>();
        if !head.starts_with(&START) || !rest.is_empty() || check(inside) != *end {
            return Err(Damaged);
        }
        let number = |from: &[u8]| from.iter().rev().fold(0, |sum, &byte| sum << 8 | u64::from(byte));
        Ok(Wave {
            rate: number(&head[8..12]) as u32,
            frames: number(&head[12..20]),
            columns: columns.iter().map(|&[peak, low, mid, high]| Column { peak, low, mid, high }).collect(),
        })
    }
}

fn louder(a: Column, b: &Column) -> Column {
    Column { peak: a.peak.max(b.peak), low: a.low.max(b.low), mid: a.mid.max(b.mid), high: a.high.max(b.high) }
}

fn check(bytes: &[u8]) -> [u8; CHECK] {
    let mut check = [0; CHECK];
    blake3::Hasher::new().update(bytes).finalize_xof().fill(&mut check);
    check
}
