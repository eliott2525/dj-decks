//! Songs from pretend sticks: slow ones, ones that are pulled out, and ones whose files change while they are read.

use deck_bench::tracks::places;
use deck_load::{Bytes, Expected, Identity, Load, Step, Told};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;

/// A stereo WAV with 32-bit floats, in which each frame says its place.
fn wav(first: u64, frames: usize) -> Vec<u8> {
    let sound = places(first, frames);
    let bytes = frames as u32 * 8;
    let mut file = Vec::with_capacity(bytes as usize + 44);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend([3u16, 2].iter().flat_map(|n| n.to_le_bytes()));
    file.extend([RATE, RATE * 8].iter().flat_map(|n| n.to_le_bytes()));
    file.extend([8u16, 32].iter().flat_map(|n| n.to_le_bytes()));
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend(sound.as_flattened().iter().flat_map(|n| n.to_le_bytes()));
    file
}

fn known(file: &[u8]) -> Option<Expected> {
    let sum = *blake3::hash(file).as_bytes().first_chunk().unwrap();
    Some(Expected { size: file.len() as u64, sum })
}

/// What a pretend stick does, for all its readings.
#[derive(Default)]
struct Stick {
    file: Mutex<Vec<u8>>,
    /// Nanoseconds for each byte.
    slow: AtomicU64,
    /// From this many bytes on, each reading fails.
    pulled: AtomicU64,
    hangs: AtomicBool,
    read: AtomicU64,
    closed: AtomicBool,
}

struct Open(Arc<Stick>);

impl Stick {
    fn new(file: &[u8]) -> Arc<Stick> {
        Arc::new(Stick { file: Mutex::new(file.to_vec()), pulled: u64::MAX.into(), ..Stick::default() })
    }

    /// Megabytes in a second.
    fn at_speed(self: Arc<Stick>, speed: f64) -> Arc<Stick> {
        self.slow.store((1000.0 / speed) as u64, Ordering::SeqCst);
        self
    }

    fn load(self: &Arc<Stick>, expected: Option<Expected>) -> Load {
        let own = Arc::clone(self);
        Load::from(move || Ok(Open(own)), expected)
    }
}

impl Bytes for Open {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.0.file.lock().unwrap().len() as u64)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        let stick = &self.0;
        std::thread::sleep(Duration::from_nanos(stick.slow.load(Ordering::SeqCst) * to.len() as u64));
        while stick.hangs.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if stick.read.fetch_add(to.len() as u64, Ordering::SeqCst) >= stick.pulled.load(Ordering::SeqCst) {
            return Err(io::Error::other("the stick is gone"));
        }
        let file = stick.file.lock().unwrap();
        let rest = file.get(place as usize..).unwrap_or_default();
        let count = rest.len().min(to.len());
        to[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::SeqCst);
    }
}

/// The next step. Nothing here takes long.
#[track_caller]
fn next(load: &mut Load) -> Told {
    let begun = Instant::now();
    loop {
        if let Some(told) = load.turn() {
            return told;
        }
        assert!(begun.elapsed() < Duration::from_secs(30), "it never happens");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// All the steps up to the last one.
#[track_caller]
fn all(load: &mut Load) -> Vec<Told> {
    let mut told = vec![next(load)];
    let more = if matches!(told[0].step, Step::Open(_)) { 2 } else { 1 };
    told.extend((0..more).map(|_| next(load)));
    told
}

fn identity(told: &[Told]) -> Identity {
    told.iter()
        .find_map(|told| if let Step::Read { identity, .. } = told.step { Some(identity) } else { None })
        .unwrap()
}

#[track_caller]
fn track(told: &[Told]) -> Arc<deck_core::Track> {
    let Step::Open(track) = &told[0].step else { panic!("{told:?}") };
    Arc::clone(track)
}

/// The track plays `file`, from its start to its end.
#[track_caller]
fn assert_plays(track: &deck_core::Track, first: u64, frames: usize) {
    assert_eq!(track.len(), Some(frames as u64));
    let mut sound = vec![[0.0; 2]; frames];
    assert_eq!(track.read(0, &mut sound), 0);
    assert!(sound == places(first, frames), "another sound");
}

#[test]
fn it_plays_after_the_first_second_and_says_later_whether_it_is_the_right_file() {
    let frames = 20 * RATE as usize;
    let file = wav(0, frames);
    // 7 MB at 10 MB/s.
    let stick = Stick::new(&file).at_speed(10.0);
    let mut load = stick.load(known(&file));
    let told = all(&mut load);
    assert_eq!(identity(&told), Identity::Same);
    assert!(matches!(&told[0].step, Step::Open(_)));
    let whole = told.iter().map(|told| told.after).max().unwrap();
    assert!(whole >= Duration::from_millis(700), "{whole:?}");
    assert!(told[0].after * 3 < whole, "{:?} {whole:?}", told[0].after);
    assert_plays(&track(&told), 0, frames);
    // Each byte once, also those that the decoder wanted first.
    assert_eq!(stick.read.load(Ordering::SeqCst), file.len() as u64);
    assert!(stick.closed.load(Ordering::SeqCst));
}

#[test]
fn another_file_of_the_same_length_is_never_the_right_one() {
    let (right, other) = (wav(0, 200_000), wav(7_000_000, 200_000));
    assert_eq!(right.len(), other.len());
    let told = all(&mut Stick::new(&other).load(known(&right)));
    assert_eq!(identity(&told), Identity::Other);
    assert_plays(&track(&told), 7_000_000, 200_000);
    // One byte more, or one other byte at the very end.
    let mut longer = right.clone();
    longer.push(0);
    let mut last = right.clone();
    *last.last_mut().unwrap() ^= 1;
    for wrong in [longer, last] {
        assert_eq!(identity(&all(&mut Stick::new(&wrong).load(known(&right)))), Identity::Other);
    }
    assert_eq!(identity(&all(&mut Stick::new(&right).load(None))), Identity::Unknown);
}

/// Whatever is heard, the answer is about that sound.
#[test]
fn a_file_that_is_exchanged_while_it_loads_cant_fool_the_checksum() {
    let frames = 600_000;
    let (right, other) = (wav(0, frames), wav(7_000_000, frames));
    for (before, after) in [(&right, &other), (&other, &right)] {
        for wait in [0, 5, 20, 40, 80] {
            let stick = Stick::new(before).at_speed(50.0);
            let mut load = stick.load(known(&right));
            std::thread::sleep(Duration::from_millis(wait));
            stick.file.lock().unwrap().clone_from(after);
            let told = all(&mut load);
            let track = track(&told);
            let mut sound = vec![[0.0; 2]; frames];
            track.read(0, &mut sound);
            assert_eq!(identity(&told) == Identity::Same, sound == places(0, frames), "{wait} ms");
        }
    }
}

#[test]
fn a_stick_that_is_pulled_out_leaves_what_was_read() {
    let frames = 20 * RATE as usize;
    let file = wav(0, frames);
    let stick = Stick::new(&file).at_speed(50.0);
    stick.pulled.store(3 << 20, Ordering::SeqCst);
    let mut load = stick.load(known(&file));
    let told = all(&mut load);
    assert_eq!(identity(&told), Identity::Unknown);
    assert!(told.iter().any(|told| matches!(&told.step, Step::End(outcome) if outcome.cut)), "{told:?}");
    let track = track(&told);
    let there = track.len().unwrap() as usize;
    assert!((there as i64 - (3 << 20) / 8).abs() < 40_000, "{there}");
    assert_plays(&track, 0, there);
}

#[test]
fn a_song_that_cant_be_opened_says_why_and_never_opens() {
    let missing = Load::start("/nowhere/at/all.wav".as_ref(), None);
    let stick = Stick::new(&wav(0, 200_000));
    stick.pulled.store(0, Ordering::SeqCst);
    let text = Stick::new(b"This isn't music, and it never was. It is only a text, and long enough.");
    for (mut load, says) in
        [(missing, "cannot read file"), (stick.load(None), "the stick is gone"), (text.load(None), "not a supported")]
    {
        let told = all(&mut load);
        let Step::Refused(why) = &told[0].step else { panic!("{told:?}") };
        assert!(why.contains(says), "{why}");
        assert_eq!(identity(&told), Identity::Unknown);
    }
}

#[test]
fn a_stick_that_hangs_keeps_nobody_waiting() {
    let stick = Stick::new(&wav(0, 200_000));
    stick.hangs.store(true, Ordering::SeqCst);
    let begun = Instant::now();
    let mut load = stick.load(None);
    for _ in 0..1000 {
        assert!(load.turn().is_none());
    }
    drop(load);
    assert!(begun.elapsed() < Duration::from_millis(200), "{:?}", begun.elapsed());
    stick.hangs.store(false, Ordering::SeqCst);
    soon(|| stick.closed.load(Ordering::SeqCst));
}

#[track_caller]
fn soon(done: impl Fn() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(30), "it never happens");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_song_that_nobody_wants_any_more_is_not_read_to_its_end() {
    // 40 MB at 20 MB/s.
    let file = wav(0, 5_000_000);
    let before = Stick::new(&file).at_speed(20.0);
    drop(before.load(None));
    soon(|| before.closed.load(Ordering::SeqCst));
    // While it plays, the rest comes, also when nobody asks about it.
    let playing = Stick::new(&file).at_speed(20.0);
    let mut load = playing.load(None);
    let Step::Open(track) = next(&mut load).step else { panic!() };
    drop(load);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!playing.closed.load(Ordering::SeqCst));
    drop(track);
    soon(|| playing.closed.load(Ordering::SeqCst));
    for stick in [before, playing] {
        assert!(stick.read.load(Ordering::SeqCst) < file.len() as u64 / 2);
    }
}
