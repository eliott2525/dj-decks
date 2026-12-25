//! A second attack on the loading of one song: long files with a gap, and files that become shorter.
#![cfg(target_os = "linux")]

use deck_load::{Bytes, Load, Step};
use std::io;
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;

/// A WAV with 2 channels and 32-bit floats, all silent, after a piece of `gap` bytes that no decoder knows. It is made while
/// it is read. After `there` bytes, it ends, whatever it said.
struct Silence {
    head: Vec<u8>,
    says: u64,
    there: u64,
    wait: Duration,
}

impl Silence {
    fn new(gap: u32, sound: u32) -> Silence {
        let mut head = b"RIFF".to_vec();
        head.extend((gap + sound + 44).to_le_bytes());
        head.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
        head.extend([RATE, RATE * 8].iter().flat_map(|n| n.to_le_bytes()));
        head.extend(b"\x08\0\x20\0junk");
        head.extend(gap.to_le_bytes());
        let says = u64::from(gap) + u64::from(sound) + 52;
        Silence { head, says, there: says, wait: Duration::ZERO }
    }

    fn data(&self, sound: u32, gap: u32) -> (u64, [u8; 8]) {
        let mut data = *b"data\0\0\0\0";
        data[4..].copy_from_slice(&sound.to_le_bytes());
        (44 + u64::from(gap), data)
    }
}

struct Made {
    file: Silence,
    data: (u64, [u8; 8]),
}

impl Bytes for Made {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.file.says)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(self.file.wait);
        let count = self.file.there.saturating_sub(place).min(to.len() as u64) as usize;
        // `to` is silent already.
        for (from, bytes) in [(0, &self.file.head[..]), (self.data.0, &self.data.1[..])] {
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

fn load(gap: u32, sound: u32, change: impl FnOnce(&mut Silence)) -> Load {
    let mut file = Silence::new(gap, sound);
    let data = file.data(sound, gap);
    change(&mut file);
    Load::from(move || Ok(Made { file, data }), None)
}

/// When `End` and `Read` came. The track is dropped at `Open` unless `End` still has to come.
fn ends(mut load: Load, limit: Duration) -> (Option<Duration>, Option<Duration>) {
    let (begun, mut track, mut end, mut read) = (Instant::now(), None, None, None);
    while begun.elapsed() < limit && (end.is_none() || read.is_none()) {
        match load.turn() {
            None => std::thread::sleep(Duration::from_millis(1)),
            Some(told) => match told.step {
                Step::Open(open) => track = Some(open),
                Step::End(_) => end = Some(told.after),
                Step::Read { .. } => read = Some(told.after),
                Step::Refused(why) => panic!("{why}"),
                Step::NoRoom(_) => {}
            },
        }
    }
    drop(track);
    (end, read)
}

/// "`Read` always follows, once."
#[test]
fn a_long_file_with_a_gap_before_the_sound_is_read_to_its_end() {
    const MB: u32 = 1 << 20;
    // Without a gap, and with a short file, it works.
    for (gap, sound) in [(0, 320 * MB), (100 * MB, 100 * MB), (700 * MB, 320 * MB)] {
        let (end, read) =
            ends(load(gap, sound, |file| file.wait = Duration::from_micros(300)), Duration::from_secs(20));
        println!("gap {} MB: decoded after {end:?}, read after {read:?}", gap / MB);
        assert!(
            end.is_some() && read.is_some(),
            "a gap of {} MB: decoded after {end:?}, read after {read:?}",
            gap / MB
        );
    }
}

/// `Open`: "The first second is there, or all that is in the file if that is less".
#[test]
fn a_recording_without_a_length_that_is_cut_off_while_it_is_read_never_opens_with_a_piece() {
    // A recorder that crashed leaves 0 as the length of the sound. Then the end of the file is the end of the sound.
    let mut file = Silence::new(0, 0);
    file.says = 20 * u64::from(RATE) * 8;
    file.there = u64::from(RATE) * 4;
    let mut load = Load::from(move || Ok(Made { data: file.data(0, 0), file }), None);
    let begun = Instant::now();
    loop {
        assert!(begun.elapsed() < Duration::from_secs(20));
        match load.turn().map(|told| told.step) {
            Some(Step::Refused(why)) => return println!("{why}"),
            Some(Step::Open(track)) => {
                std::thread::sleep(Duration::from_millis(200));
                panic!("it opens with {} frames, and no more ever come", track.decoded());
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}
