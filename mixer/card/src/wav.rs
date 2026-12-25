//! Sound files: what the card played and heard, and the notes for the two players.

use crate::tone::{Gate, PITCHES, wave};
use crate::worker::TRACKS;
use crate::{RATE, factor};
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// The names of the tracks in a file that [`Tape`] writes, in their order.
pub const NAMES: &str =
    "outputs 1 to 4 as the card got them, inputs 1 to 4, and what the mixer would play on outputs 1 to 4";

/// The most bytes of sound that such a file can hold.
const MOST: u64 = 0xffff_0000;

fn head(to: &mut impl Write, kind: u16, bytes: u16, tracks: u16, data: u32) -> io::Result<()> {
    let frame = bytes * tracks;
    to.write_all(b"RIFF")?;
    to.write_all(&(data + 36).to_le_bytes())?;
    to.write_all(b"WAVEfmt ")?;
    to.write_all(&16_u32.to_le_bytes())?;
    for x in [kind, tracks] {
        to.write_all(&x.to_le_bytes())?;
    }
    for x in [RATE, RATE * u32::from(frame)] {
        to.write_all(&x.to_le_bytes())?;
    }
    for x in [frame, bytes * 8] {
        to.write_all(&x.to_le_bytes())?;
    }
    to.write_all(b"data")?;
    to.write_all(&data.to_le_bytes())
}

/// Writes everything down while it runs.
pub struct Tape {
    to: BufWriter<File>,
    bytes: u64,
}

impl Tape {
    pub fn new(path: &Path) -> io::Result<Self> {
        let mut to = BufWriter::new(File::create(path)?);
        head(&mut to, 3, 4, TRACKS as u16, 0)?;
        Ok(Self { to, bytes: 0 })
    }

    /// False when the file is full: after two hours or so.
    pub fn add(&mut self, numbers: &[f32]) -> io::Result<bool> {
        if self.bytes + 4 * numbers.len() as u64 > MOST {
            return Ok(false);
        }
        for x in numbers {
            self.to.write_all(&x.to_le_bytes())?;
        }
        self.bytes += 4 * numbers.len() as u64;
        Ok(true)
    }

    /// Writes how long it is. Without this, a player shows an empty file.
    pub fn end(mut self) -> io::Result<()> {
        self.to.seek(SeekFrom::Start(0))?;
        head(&mut self.to, 3, 4, TRACKS as u16, self.bytes as u32)?;
        self.to.flush()
    }
}

/// One file with a note for a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteFile {
    pub name: &'static str,
    /// 0 for player A, 1 for the other one. Each has a pitch of its own.
    pub player: usize,
    /// In dB below the loudest that a file can hold. None is silence.
    pub sides: [Option<f64>; 2],
    pub seconds: u32,
}

const fn file(name: &'static str, player: usize, sides: [Option<f64>; 2], seconds: u32) -> NoteFile {
    NoteFile { name, player, sides, seconds }
}

/// Every file that the checks of the players need: for each player, left and right alone, at the loudest and 20 dB below
/// it, and both sides quiet for the checks in which something is pulled out.
pub const NOTES: [[NoteFile; 5]; 2] = [
    [
        file("a-left.wav", 0, [Some(0.0), None], 60),
        file("a-left-quiet.wav", 0, [Some(-20.0), None], 60),
        file("a-right.wav", 0, [None, Some(0.0)], 60),
        file("a-right-quiet.wav", 0, [None, Some(-20.0)], 60),
        file("a-both-quiet.wav", 0, [Some(-20.0), Some(-20.0)], 600),
    ],
    [
        file("b-left.wav", 1, [Some(0.0), None], 60),
        file("b-left-quiet.wav", 1, [Some(-20.0), None], 60),
        file("b-right.wav", 1, [None, Some(0.0)], 60),
        file("b-right-quiet.wav", 1, [None, Some(-20.0)], 60),
        file("b-both-quiet.wav", 1, [Some(-20.0), Some(-20.0)], 600),
    ],
];

impl NoteFile {
    /// Writes it into a folder, with 16 bits. The note rises and falls softly.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        let mut to = BufWriter::new(File::create(folder.join(self.name))?);
        let frames = u64::from(self.seconds * RATE);
        head(&mut to, 1, 2, 2, frames as u32 * 4)?;
        let mut gate = Gate::default();
        gate.open();
        let sides = self.sides.map(|s| s.map_or(0.0, factor));
        for i in 0..frames {
            if i + u64::from(RATE) / 10 == frames {
                gate.close();
            }
            let x = wave(PITCHES[self.player], i) * gate.next() * 32_767.0;
            for side in sides {
                to.write_all(&((x * side).round() as i16).to_le_bytes())?;
            }
        }
        to.flush()
    }
}
