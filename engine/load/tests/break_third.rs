//! A third attack on the loading of one song: how much of a very long file is in memory.
#![cfg(target_os = "linux")]

use deck_load::{Bytes, Load, Step};
use std::io;
use std::time::Duration;

/// A WAV with 2 channels and 64-bit floats after a piece of `gap` bytes that no decoder knows, with the same byte everywhere.
struct Made {
    head: Vec<u8>,
    data: (u64, [u8; 8]),
    length: u64,
}

impl Made {
    fn new(gap: u32, sound: u32) -> Made {
        let mut head = b"RIFF".to_vec();
        head.extend((gap + sound + 44).to_le_bytes());
        head.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
        head.extend([44_100_u32, 44_100 * 16].iter().flat_map(|n| n.to_le_bytes()));
        head.extend(b"\x10\0\x40\0junk");
        head.extend(gap.to_le_bytes());
        let mut data = *b"data\0\0\0\0";
        data[4..].copy_from_slice(&sound.to_le_bytes());
        Made { head, data: (44 + u64::from(gap), data), length: u64::from(gap) + u64::from(sound) + 52 }
    }
}

impl Bytes for Made {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.length)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        let count = self.length.saturating_sub(place).min(to.len() as u64) as usize;
        to[..count].fill(1);
        for (from, bytes) in [(0, &self.head[..]), (self.data.0, &self.data.1[..])] {
            for (at, byte) in bytes.iter().enumerate() {
                if let Some(to) = (from + at as u64).checked_sub(place).and_then(|at| to[..count].get_mut(at as usize))
                {
                    *to = *byte;
                }
            }
        }
        Ok(count)
    }
}

/// The memory of this program without the sound of the track, at most, in MB.
fn most_memory(gap: u32, sound: u32) -> u64 {
    let mut load = Load::from(move || Ok(Made::new(gap, sound)), None);
    let (mut track, mut most) = (None, 0);
    let (mut read, mut end) = (false, false);
    while !(read && end) {
        while let Some(told) = load.turn() {
            match told.step {
                Step::Open(open) => track = Some(open),
                Step::Refused(why) => panic!("{why}"),
                Step::NoRoom(_) => {}
                Step::Read { sum, .. } => read = sum.is_some(),
                Step::End(_) => end = true,
            }
        }
        // The track first, so that the rest is never too much.
        let decoded = track.as_ref().map_or(0, |track| track.decoded() * 8);
        let pages = std::fs::read_to_string("/proc/self/statm").unwrap();
        let pages: u64 = pages.split(' ').nth(1).unwrap().parse().unwrap();
        most = most.max((pages * 4096).saturating_sub(decoded) / 1_000_000);
        std::thread::sleep(Duration::from_millis(1));
    }
    most
}

#[test]
fn no_more_than_256_mb_of_a_file_are_in_memory() {
    let without = most_memory(16, 900_000_000);
    let with = most_memory(1_000_000_000, 1_200_000_000);
    // The system gives memory back in its own time, so this only sees when far too much is there. The test beside
    // `memory.rs` counts exactly.
    println!("without a gap {without} MB, with one {with} MB");
    assert!(with < without + 250, "without a gap {without} MB, with one {with} MB");
}
