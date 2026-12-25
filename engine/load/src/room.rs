//! Whether a song fits into the memory of this computer, where all of it is while it plays (rule D12 of `screen/SPEC.md`).

use deck_core::{Frame, Track};
use std::ops::RangeInclusive;
use std::sync::OnceLock;

/// Samples a second that a music file can have. A damaged one can say 4 billion.
const RATES: RangeInclusive<u32> = 4_000..=768_000;
/// So much of the start of a file is looked at.
pub const START: usize = 4096;

/// Why this song can't be on a deck of a computer with so much memory. `length` is that of the file, and `start` its first
/// bytes.
pub fn too_much(track: &Track, length: u64, start: &[u8], memory: u64) -> Option<String> {
    let rate = track.rate();
    if !RATES.contains(&rate) {
        return Some(format!("it says that it has {rate} samples a second"));
    }
    let frames = track.expected_len().unwrap_or_else(|| roughly(rate, length, start));
    (frames > most_frames(memory)).then(|| {
        format!("it is {} minutes long, and this computer has no room for that", frames / u64::from(rate) / 60)
    })
}

/// The track before it is there too for a moment, and the rest of the program and the computer need the third part.
pub fn most_frames(memory: u64) -> u64 {
    memory / 3 / size_of::<Frame>() as u64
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
    let a_second = packed.filter(|bytes| *bytes > 0).unwrap_or(16_000);
    (u128::from(length) * u128::from(rate) / u128::from(a_second)) as u64
}

/// The memory of this computer, in bytes.
pub fn memory() -> u64 {
    static MEMORY: OnceLock<u64> = OnceLock::new();
    /// As much as our player has, when the computer doesn't say.
    const USUAL: u64 = 4 << 30;
    *MEMORY.get_or_init(|| {
        let said = if cfg!(target_os = "macos") {
            let asked = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output();
            asked.ok().and_then(|told| String::from_utf8(told.stdout).ok()?.trim().parse().ok())
        } else {
            std::fs::read_to_string("/proc/meminfo").ok().and_then(|told| {
                let kilobytes = told.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
                kilobytes.trim().trim_end_matches("kB").trim().parse::<u64>().ok()?.checked_mul(1024)
            })
        };
        said.filter(|bytes| *bytes > 0).unwrap_or(USUAL)
    })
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
            too_much(&track, length, start, memory)
        }
    }

    #[test]
    fn a_song_that_would_fill_the_memory_is_refused() {
        let minutes = |minutes: u64| says(48_000, Some(minutes * 60 * 48_000))(1, b"", PLAYER);
        assert_eq!(minutes(6), None);
        assert_eq!(minutes(60), None);
        assert_eq!(minutes(600).unwrap(), "it is 600 minutes long, and this computer has no room for that");
        assert!(says(48_000, Some(u64::MAX))(1, b"", PLAYER).is_some());
        for rate in [1, 3_999, 768_001, u32::MAX] {
            assert!(says(rate, Some(10))(1, b"", PLAYER).unwrap().contains("samples a second"), "{rate}");
        }
        assert!(memory() > 256 << 20);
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
        assert!(unknown(100 * 60 * 16_000, b"\xff\xfb", PLAYER).is_some());
        assert_eq!(unknown(50 * 60 * 88_200, b"fLaC", PLAYER), None);
        assert!(unknown(100 * 60 * 88_200, b"fLaC", PLAYER).is_some());
    }
}
