//! Whether a song fits into the memory of this computer, where all of it is while it plays (rule D12 of `screen/SPEC.md`).

use crate::os;
use deck_core::{Frame, Track};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// Samples a second that a music file can have. A damaged one can say 4 billion.
const RATES: RangeInclusive<u32> = 4_000..=768_000;
/// So much of the start of a file is looked at.
pub const START: usize = 4096;

/// The memory of a computer, and the tracks that are in it. A program has one for all its songs.
#[derive(Debug)]
pub struct Room {
    memory: u64,
    /// Each with the frames that it needs.
    tracks: Mutex<Vec<(Weak<Track>, u64)>>,
}

impl Room {
    pub fn new(memory: u64) -> Room {
        Room { memory, tracks: Mutex::default() }
    }

    /// That of this computer.
    pub fn here() -> Arc<Room> {
        static HERE: OnceLock<Arc<Room>> = OnceLock::new();
        Arc::clone(HERE.get_or_init(|| {
            os::give_songs_back();
            Arc::new(Room::new(memory()))
        }))
    }

    /// Two songs of a third each always fit: the one that plays and the one that comes. The rest of the program and the
    /// computer need the last third.
    pub fn most_frames(&self) -> u64 {
        self.memory / 3 / size_of::<Frame>() as u64
    }

    /// Whether this track fits beside all the others that are still in memory. From then on, it counts too. A song that
    /// left the deck stays until the last one lets go of it, and whoever looks for its beats holds it for seconds.
    pub fn takes(&self, track: &Arc<Track>, frames: u64) -> bool {
        let mut tracks = self.tracks.lock().unwrap_or_else(PoisonError::into_inner);
        let mut others = 0_u64;
        tracks.retain(|(other, needs)| {
            let Some(other) = other.upgrade() else { return false };
            others = others.saturating_add(other.len().unwrap_or_else(|| other.decoded().max(*needs)));
            true
        });
        let fits = others.saturating_add(frames) <= 2 * self.most_frames();
        if fits {
            tracks.push((Arc::downgrade(track), frames));
        }
        fits
    }
}

/// How many frames this song needs, or why it can't be on a deck of this computer. `length` is that of the file, and
/// `start` its first bytes. When the length of the track is `guessed`, or not known, only a file that is too long at its
/// shortest is refused. Any other ends at the third when it gets there (`Memory::stop_at`).
pub fn needs(track: &Track, guessed: bool, length: u64, start: &[u8], room: &Room) -> Result<u64, String> {
    let rate = track.rate();
    if !RATES.contains(&rate) {
        return Err(format!("it says that it has {rate} samples a second"));
    }
    let (frames, least) = match track.expected_len() {
        // A damaged head can promise any length, and a small file has room for it.
        Some(says) if !guessed => {
            let frames = says.min(at_most(rate, length, start));
            (frames, frames)
        }
        says => {
            let frames = says.unwrap_or_else(|| roughly(rate, length, start));
            (frames, frames.min(at_least(rate, length, start)))
        }
    };
    if least > room.most_frames() {
        return Err(format!(
            "it is {} minutes long, and this computer has no room for that",
            frames / u64::from(rate) / 60
        ));
    }
    Ok(frames.min(room.most_frames()))
}

/// The music in a file of this length is at least so long, in frames.
fn at_least(rate: u32, length: u64, start: &[u8]) -> u64 {
    if start.starts_with(b"RIFF") {
        // Its length isn't a guess.
        u64::MAX
    } else if start.starts_with(b"fLaC") {
        // 32 bits for both sides, and nothing of it packed.
        length / 8
    } else {
        // 320 kilobits a second: an MP3 has no more, and who would pack an AAC with more?
        in_frames(rate, length, 40_000)
    }
}

/// No music is longer than this in a file of this length, in frames. When some is, it still ends at the third
/// (`Memory::stop_at`).
fn at_most(rate: u32, length: u64, start: &[u8]) -> u64 {
    let a_second = if let Some(frame) = frame_bytes(start) {
        return length / frame;
    } else if start.starts_with(b"RIFF") || start.starts_with(b"FORM") {
        return u64::MAX;
    } else if start.starts_with(b"fLaC") {
        // A tenth of 16 bits for both sides. Music is packed to about a half.
        u64::from(rate) * 4 / 10
    } else if rate >= 32_000 {
        // 32 kilobits a second: an MP3 has no fewer.
        4_000
    } else {
        // The slow rates of an MP3 go down to 8.
        1_000
    };
    in_frames(rate, length, a_second)
}

/// How many bytes a frame has at least in a WAV or an AIFF, when its sound isn't packed and the start says so.
fn frame_bytes(start: &[u8]) -> Option<u64> {
    let place = |name: &[u8; 4]| start.windows(4).position(|four| four == name).map(|at| at + 8);
    let bytes = if start.starts_with(b"RIFF") {
        let format = start.get(place(b"fmt ")?..)?;
        let number = |at: usize| Some(u16::from_le_bytes(format.get(at..at + 2)?.try_into().ok()?));
        // Whole numbers, broken ones, the two of telephones, and a longer head with one of these.
        matches!(number(0)?, 1 | 3 | 6 | 7 | 0xfffe).then_some(number(12)?)?
    } else if start.starts_with(b"FORM") {
        let common = start.get(place(b"COMM")?..)?;
        let number = |at: usize| Some(u16::from_be_bytes(common.get(at..at + 2)?.try_into().ok()?));
        // An AIFC can say 16 bits and have 8.
        let sample = if start.get(8..12)? == b"AIFF" { number(6)?.div_ceil(8) } else { 1 };
        number(0)?.checked_mul(sample)?
    } else {
        return None;
    };
    Some(u64::from(bytes)).filter(|bytes| *bytes > 0)
}

fn in_frames(rate: u32, length: u64, bytes_a_second: u64) -> u64 {
    u64::try_from(u128::from(length) * u128::from(rate) / u128::from(bytes_a_second)).unwrap_or(u64::MAX)
}

/// The length of a file that doesn't say it, in frames.
fn roughly(rate: u32, length: u64, start: &[u8]) -> u64 {
    let packed = if start.starts_with(b"RIFF") {
        // Nobody packs a WAV: a frame has as many bytes as it says. A recorder that crashed left no length in it.
        let format = start.windows(4).position(|name| name == b"fmt ").and_then(|at| start.get(at + 20..at + 22));
        format.and_then(|size| Some(u64::from(rate) * u64::from(u16::from_le_bytes(size.try_into().ok()?))))
    } else if start.starts_with(b"fLaC") {
        // Half of what it packs.
        Some(u64::from(rate) * 2)
    } else {
        None
    };
    // An MP3 or AAC has at least about 16 kB a second.
    in_frames(rate, length, packed.filter(|bytes| *bytes > 0).unwrap_or(16_000))
}

/// The memory of this computer, in bytes, or less when this program may not have all of it.
fn memory() -> u64 {
    /// As much as our player has, when the computer doesn't say.
    const USUAL: u64 = 4 << 30;
    let said = if cfg!(target_os = "macos") {
        let asked = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output();
        asked.ok().and_then(|told| String::from_utf8(told.stdout).ok()?.trim().parse().ok())
    } else {
        std::fs::read_to_string("/proc/meminfo").ok().and_then(|told| {
            let kilobytes = told.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
            kilobytes.trim().trim_end_matches("kB").trim().parse::<u64>().ok()?.checked_mul(1024)
        })
    };
    said.filter(|bytes| *bytes > 0).unwrap_or(USUAL).min(limit().unwrap_or(u64::MAX))
}

/// What `ulimit -v` allows. Linux only: nobody can set it on a Mac.
fn limit() -> Option<u64> {
    let limits = std::fs::read_to_string("/proc/self/limits").ok()?;
    limits.lines().find_map(|line| line.strip_prefix("Max address space"))?.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: u64 = 4 << 30;

    fn says(rate: u32, frames: Option<u64>) -> impl Fn(u64, &[u8], u64) -> Option<String> {
        let (writer, track) = Track::new(rate, frames);
        move |length, start, memory| {
            // Without its writer, it would be finished, and empty.
            let _open = &writer;
            needs(&track, false, length, start, &Room::new(memory)).err()
        }
    }

    #[test]
    fn a_song_that_would_fill_the_memory_is_refused() {
        // An MP3 of 320 kilobits a second.
        let minutes = |minutes: u64| says(48_000, Some(minutes * 60 * 48_000))(minutes * 60 * 40_000, b"", PLAYER);
        assert_eq!(minutes(6), None);
        assert_eq!(minutes(60), None);
        assert_eq!(minutes(600).unwrap(), "it is 600 minutes long, and this computer has no room for that");
        assert!(says(48_000, Some(u64::MAX))(u64::MAX, b"", PLAYER).is_some());
        for rate in [1, 3_999, 768_001, u32::MAX] {
            assert!(says(rate, Some(10))(1, b"", PLAYER).unwrap().contains("samples a second"), "{rate}");
        }
        assert!(memory() > 256 << 20);
    }

    #[test]
    fn a_third_long_song_has_to_wait_for_the_first_one() {
        let room = Room::new(PLAYER);
        let hour = 3600 * 44_100;
        let songs: Vec<_> = (0..4).map(|_| Track::new(44_100, Some(hour))).collect();
        assert!(room.takes(&songs[0].1, hour) && room.takes(&songs[1].1, hour));
        assert!(!room.takes(&songs[2].1, hour));
        // A short one still fits beside them.
        assert!(room.takes(&songs[3].1, 60 * 44_100));
        let mut songs = songs.into_iter();
        let (first, second, third) = (songs.next().unwrap(), songs.next().unwrap(), songs.next().unwrap());
        // Nobody holds the first one any more.
        drop(first);
        assert!(room.takes(&third.1, hour));
        let another = Track::new(44_100, Some(hour));
        assert!(!room.takes(&another.1, hour));
        // The second one was stopped, so it only needs what it has.
        second.0.finish();
        assert!(room.takes(&another.1, hour));
    }

    #[test]
    fn a_small_file_that_promises_hours_has_room() {
        let hours = |rate: u32, hours: u64| says(rate, Some(hours * 3600 * u64::from(rate)));
        // 5 minutes of an MP3 with 320 kilobits a second, and of a FLAC.
        assert_eq!(hours(44_100, 13)(300 * 40_000, b"ID3", PLAYER), None);
        assert_eq!(hours(44_100, 13)(300 * 100_000, b"fLaC", PLAYER), None);
        // Three hours that are true: a talk in an MP3 with 32 kilobits, one at a slow rate with 16, and a quiet FLAC.
        assert!(hours(44_100, 3)(3 * 3600 * 4_000, b"ID3", PLAYER).unwrap().contains("180 minutes"));
        assert!(hours(24_000, 3)(3 * 3600 * 2_000, b"ID3", PLAYER).unwrap().contains("180 minutes"));
        assert!(hours(44_100, 3)(3 * 3600 * 30_000, b"fLaC", PLAYER).unwrap().contains("180 minutes"));
    }

    #[test]
    fn sound_that_isnt_packed_is_never_longer_than_its_file() {
        // Two sides with 16 bits, and what a WAV and an AIFF say about them.
        let wav =
            |kind: u8| [b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".as_slice(), &[kind, 0, 2, 0], &[0; 8], &[4, 0]].concat();
        let aiff = |name: &[u8]| [b"FORM\0\0\0\0", name, b"COMM\0\0\0\x12\0\x02\0\0\0\0\0\x10"].concat();
        let day = says(44_100, Some(24 * 3600 * 44_100));
        let minutes = |minutes: u64| minutes * 60 * 44_100 * 4;
        for start in [wav(1), wav(3), aiff(b"AIFF")] {
            assert_eq!(at_most(44_100, minutes(5), &start), 5 * 60 * 44_100);
            assert_eq!(day(minutes(60), &start, PLAYER), None);
            assert!(day(minutes(70), &start, PLAYER).unwrap().contains("70 minutes"));
        }
        // It can have one byte for each side.
        assert_eq!(at_most(44_100, minutes(5), &aiff(b"AIFC")), 10 * 60 * 44_100);
        // Packed, without sides, or cut.
        let mut none = wav(1);
        none.truncate(32);
        none.extend([0, 0]);
        for start in [wav(0x11), none, wav(1)[..30].to_vec(), aiff(b"AIFF")[..24].to_vec(), b"RIFF".to_vec()] {
            assert!(day(minutes(5), &start, PLAYER).is_some(), "{start:?}");
        }
    }

    #[test]
    fn a_file_that_doesnt_say_its_length_has_one_by_its_size() {
        let unknown = says(44_100, None);
        // A WAV with 24-bit samples, and a piece before its format: 6 bytes for each frame.
        let mut wav = b"RIFF\0\0\0\0WAVEJUNK\x04\0\0\0abcdfmt \x10\0\0\0\x01\0\x02\0".to_vec();
        wav.extend([44_100_u32, 44_100 * 6].iter().flat_map(|n| n.to_le_bytes()));
        wav.extend([6, 0, 24, 0]);
        let minute = 60 * 44_100 * 6;
        assert_eq!(unknown(60 * minute, &wav, PLAYER), None);
        assert!(unknown(120 * minute, &wav, PLAYER).unwrap().contains("120 minutes"));
        // Numbers that make no sense, and a piece that is cut.
        let end = wav.len() - 4;
        wav[end..end + 2].fill(0);
        assert!(unknown(u64::MAX, &wav, PLAYER).is_some());
        assert_eq!(unknown(1000, &wav[..end + 1], PLAYER), None);

        assert_eq!(unknown(30 * 60 * 16_000, b"\xff\xfb", PLAYER), None);
        // Two hours, or only 48 minutes with many more bits. Four hours are too long with any.
        assert_eq!(unknown(120 * 60 * 16_000, b"\xff\xfb", PLAYER), None);
        assert!(unknown(240 * 60 * 16_000, b"\xff\xfb", PLAYER).unwrap().contains("240 minutes"));
        assert_eq!(unknown(100 * 60 * 88_200, b"fLaC", PLAYER), None);
        assert!(unknown(300 * 60 * 88_200, b"fLaC", PLAYER).is_some());
    }
}
