//! Sound in a file: writes it while it plays, and compares two such files bit for bit.

use deck_core::{Frame, SILENCE};
use rtrb::Consumer;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const HEADER: u32 = 44;
/// A WAV file counts its bytes with 32 bits: 6 hours at 48 kHz are too long.
pub const MOST_FRAMES: u64 = (u32::MAX - HEADER) as u64 / 8;

/// A WAV file of 32-bit floats, left and right.
pub struct Writer {
    file: BufWriter<File>,
    frames: u64,
}

impl Writer {
    pub fn create(path: &Path, rate: u32) -> Result<Writer, String> {
        let start = || {
            let mut writer = Writer { file: BufWriter::new(File::create(path)?), frames: 0 };
            writer.header(rate)?;
            Ok(writer)
        };
        start().map_err(|err: std::io::Error| format!("can't write '{}': {err}", path.display()))
    }

    fn header(&mut self, rate: u32) -> std::io::Result<()> {
        let mut header = Vec::with_capacity(HEADER as usize);
        header.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        header.extend_from_slice(&16_u32.to_le_bytes());
        // Floats, two sides.
        header.extend_from_slice(&[3, 0, 2, 0]);
        header.extend_from_slice(&rate.to_le_bytes());
        header.extend_from_slice(&(rate * 8).to_le_bytes());
        header.extend_from_slice(&[8, 0, 32, 0]);
        header.extend_from_slice(b"data\0\0\0\0");
        self.file.write_all(&header)
    }

    /// Stops at the longest length that such a file can have.
    pub fn write(&mut self, sound: &[Frame]) -> std::io::Result<()> {
        let room = usize::try_from(MOST_FRAMES - self.frames).unwrap_or(usize::MAX);
        let sound = &sound[..sound.len().min(room)];
        for sample in sound.as_flattened() {
            self.file.write_all(&sample.to_le_bytes())?;
        }
        self.frames += sound.len() as u64;
        Ok(())
    }

    /// Writes the length at the start of the file. Returns how many frames it holds.
    pub fn finish(mut self) -> std::io::Result<u64> {
        let bytes = (self.frames * 8) as u32;
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&(bytes + HEADER - 8).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(HEADER as u64 - 4))?;
        self.file.write_all(&bytes.to_le_bytes())?;
        self.file.flush()?;
        Ok(self.frames)
    }
}

pub fn not_saved(err: &std::io::Error) -> String {
    format!("the sound couldn't be saved: {err}")
}

/// Saves on a thread of its own, so that the thread of the sound never waits for the disk.
pub struct Tape {
    thread: JoinHandle<std::io::Result<u64>>,
    done: Arc<AtomicBool>,
}

impl Tape {
    pub fn start(mut writer: Writer, mut from: Consumer<Frame>) -> Tape {
        let done = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&done);
        let thread = std::thread::spawn(move || {
            let mut piece = vec![SILENCE; 4096];
            loop {
                // First this, then the sound: what came before the end is never left out.
                let last = over.load(Ordering::Acquire);
                let (sound, _) = from.pop_partial_slice(&mut piece);
                match sound.len() {
                    0 if last => return writer.finish(),
                    0 => std::thread::sleep(Duration::from_millis(20)),
                    _ => writer.write(sound)?,
                }
            }
        });
        Tape { thread, done }
    }

    /// Waits until everything is in the file.
    pub fn finish(self) -> Result<u64, String> {
        self.done.store(true, Ordering::Release);
        let result = self.thread.join().map_err(|_| "saving the sound stopped".to_string())?;
        result.map_err(|err| not_saved(&err))
    }
}

/// An open file that `--save` wrote.
struct Reader {
    file: BufReader<File>,
    rate: u32,
    frames: u64,
}

impl Reader {
    fn open(path: &Path) -> Result<Reader, String> {
        let name = path.display();
        let file = File::open(path).map_err(|err| format!("can't read '{name}': {err}"))?;
        let bytes = file.metadata().map_err(|err| format!("can't read '{name}': {err}"))?.len();
        let mut file = BufReader::new(file);
        let mut head = [0; HEADER as usize];
        let ours = |head: &[u8; HEADER as usize]| {
            head.starts_with(b"RIFF")
                && head[8..24] == *b"WAVEfmt \x10\0\0\0\x03\0\x02\0"
                && head[32..40] == *b"\x08\0\x20\0data"
        };
        if file.read_exact(&mut head).is_err() || !ours(&head) {
            return Err(format!("'{name}' isn't a sound that '--save' wrote (a WAV file of 32-bit floats)"));
        }
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let data = number(40);
        if bytes != u64::from(HEADER) + u64::from(data) || !data.is_multiple_of(8) {
            return Err(format!("'{name}' isn't complete: it was cut, or the program that wrote it was stopped"));
        }
        Ok(Reader { file, rate: number(24), frames: u64::from(data) / 8 })
    }

    fn next(&mut self) -> std::io::Result<[f32; 2]> {
        let mut bytes = [0; 8];
        self.file.read_exact(&mut bytes)?;
        let [a, b, c, d, e, f, g, h] = bytes;
        Ok([f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h])])
    }
}

/// How two sounds differ.
#[derive(Debug, Default, PartialEq)]
pub struct Difference {
    pub rate: u32,
    pub frames: u64,
    /// Frames in which at least one bit is different.
    pub different: u64,
    pub first: u64,
    /// The biggest difference, where 1 is full volume, and its frame.
    pub biggest: (f64, u64),
    /// The mean loudness of the difference over the whole length.
    pub mean: f64,
    /// Frames in which a value isn't a number, and the other one isn't the same.
    pub not_numbers: u64,
}

/// `Err` when they can't be compared.
pub fn compare(a: &Path, b: &Path) -> Result<Difference, String> {
    let (mut left, mut right) = (Reader::open(a)?, Reader::open(b)?);
    if left.rate != right.rate {
        return Err(format!("the rates are different: {} and {} Hz", left.rate, right.rate));
    }
    if left.frames != right.frames {
        return Err(format!("the lengths are different: {} and {} frames", left.frames, right.frames));
    }
    let mut found = Difference { rate: left.rate, frames: left.frames, ..Difference::default() };
    let mut sum = 0.0;
    for frame in 0..left.frames {
        let read = |reader: &mut Reader| reader.next().map_err(|err| format!("can't read the sound: {err}"));
        let (x, y) = (read(&mut left)?, read(&mut right)?);
        if x.map(f32::to_bits) == y.map(f32::to_bits) {
            continue;
        }
        if found.different == 0 {
            found.first = frame;
        }
        found.different += 1;
        for (x, y) in x.into_iter().zip(y) {
            let by = (f64::from(x) - f64::from(y)).abs();
            if by.is_finite() {
                sum += by * by;
                if by > found.biggest.0 {
                    found.biggest = (by, frame);
                }
            } else if x.to_bits() != y.to_bits() {
                found.not_numbers += 1;
            }
        }
    }
    found.mean = (sum / (left.frames.max(1) * 2) as f64).sqrt();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_comes_back_and_differences_are_found() {
        let folder = std::env::temp_dir().join(format!("deck-play-wav-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, rate: u32, sound: &[Frame]| {
            let path = folder.join(name);
            let mut writer = Writer::create(&path, rate).unwrap();
            writer.write(sound).unwrap();
            assert_eq!(writer.finish().unwrap(), sound.len() as u64);
            path
        };
        let sound = [[0.5, -0.5], [0.0, 1.0], [f32::NAN, 0.25], [0.1, 0.2]];
        let mut other = sound;
        other[1][0] = 0.1;
        other[3][1] = 0.7;
        let (a, b) = (write("a.wav", 48_000, &sound), write("b.wav", 48_000, &other));
        assert_eq!(compare(&a, &a).unwrap().different, 0);
        let found = compare(&a, &b).unwrap();
        assert_eq!((found.different, found.first, found.biggest.1, found.not_numbers), (2, 1, 3, 0));
        assert!((found.biggest.0 - 0.5).abs() < 1e-6 && (found.mean - (0.26_f64 / 8.0).sqrt()).abs() < 1e-6);

        // The usual reader of the project reads the same numbers.
        let (track, _) = deck_decode::open(&b).unwrap().wait();
        let mut back = [SILENCE; 2];
        track.read(0, &mut back);
        assert_eq!((track.rate(), track.len(), back), (48_000, Some(4), [other[0], other[1]]));

        assert!(compare(&a, &write("c.wav", 44_100, &sound)).is_err());
        assert!(compare(&a, &write("d.wav", 48_000, &sound[..3])).is_err());
        std::fs::write(folder.join("e.wav"), b"RIFF").unwrap();
        assert!(compare(&a, &folder.join("e.wav")).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
