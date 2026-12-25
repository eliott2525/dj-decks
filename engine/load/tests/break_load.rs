//! Tries to break the loading of one song: bad moments to stop, and files that aren't what they say.
#![cfg(target_os = "linux")]

use deck_bench::tracks::places;
use deck_load::{Bytes, Expected, Identity, Load, Step, Told};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const RATE: usize = 44_100;

/// One test after the other, because some count the threads of the whole program.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A stereo WAV with 32-bit floats, in which each frame says its place.
fn wav(frames: usize) -> Vec<u8> {
    wav_at(RATE, frames)
}

fn wav_at(rate: usize, frames: usize) -> Vec<u8> {
    let bytes = frames as u32 * 8;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
    file.extend([rate as u32, rate as u32 * 8].iter().flat_map(|n| n.to_le_bytes()));
    file.extend(b"\x08\0\x20\0data");
    file.extend(bytes.to_le_bytes());
    file.extend(places(0, frames).as_flattened().iter().flat_map(|n| n.to_le_bytes()));
    file
}

fn known(file: &[u8]) -> Option<Expected> {
    Some(Expected { size: file.len() as u64, sum: *blake3::hash(file).as_bytes().first_chunk().unwrap() })
}

/// A file in memory that says some length, waits before each reading, and is gone after so many bytes.
struct Pretend {
    file: Arc<Vec<u8>>,
    says: u64,
    wait: Duration,
    gone: u64,
    given: u64,
    readings: Arc<AtomicU64>,
}

impl Pretend {
    fn new(file: Vec<u8>) -> Pretend {
        let says = file.len() as u64;
        Pretend { file: Arc::new(file), says, wait: Duration::ZERO, gone: u64::MAX, given: 0, readings: Arc::default() }
    }

    fn load(self, expected: Option<Expected>) -> Load {
        Load::from(move || Ok(self), expected)
    }
}

impl Bytes for Pretend {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.says)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        self.readings.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.wait);
        if self.given >= self.gone {
            return Err(io::Error::other("the stick is gone"));
        }
        let rest = self.file.get(place as usize..).unwrap_or_default();
        // Never as much as was asked for, as some sticks do.
        let count = rest.len().min(to.len()).min(65_537);
        to[..count].copy_from_slice(&rest[..count]);
        self.given += count as u64;
        Ok(count)
    }
}

#[track_caller]
fn soon(what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(20), "it never happens: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// All steps, until both threads have ended.
#[track_caller]
fn all(load: &mut Load) -> Vec<Told> {
    let mut told = Vec::new();
    soon("all steps", || {
        told.extend(std::iter::from_fn(|| load.turn()));
        let has = |step: fn(&Step) -> bool| told.iter().any(|told: &Told| step(&told.step));
        has(|step| matches!(step, Step::Read { .. }))
            && (has(|step| matches!(step, Step::Refused(_))) || has(|step| matches!(step, Step::End(_))))
    });
    told
}

fn identity(told: &[Told]) -> Identity {
    let mut all = told.iter().filter_map(|told| match told.step {
        Step::Read { identity, .. } => Some(identity),
        _ => None,
    });
    let only = all.next().unwrap();
    assert!(all.next().is_none(), "`Read` comes twice: {told:?}");
    only
}

/// How many threads of loads and decoders there are now.
fn threads() -> usize {
    let names = fs::read_dir("/proc/self/task").unwrap().flatten();
    names
        .filter(|task| fs::read_to_string(task.path().join("comm")).is_ok_and(|name| name.starts_with("deck-")))
        .count()
}

struct File(PathBuf);

impl File {
    fn new(content: &[u8]) -> File {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("break-load-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
        let path = std::env::temp_dir().join(name);
        fs::write(&path, content).unwrap();
        File(path)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// "The first second is there, or the whole song if it is shorter". A stick that is gone gives neither.
#[test]
fn a_song_whose_first_second_never_came_never_opens() {
    let _alone = alone();
    // One second is 353 kB with 44,100 frames in a second, and 768 kB with 96,000.
    for (rate, bytes) in [(RATE, 340_000), (96_000, 600_000)] {
        let file = wav_at(rate, 20 * rate);
        let mut pretend = Pretend::new(file.clone());
        pretend.gone = bytes;
        pretend.wait = Duration::from_millis(3);
        let told = all(&mut pretend.load(known(&file)));
        let Step::Open(track) = &told[0].step else { continue };
        let there = track.decoded() as f64 / rate as f64;
        assert!(there >= 1.0, "it opens with {there:.2} s of a song of 20 s at {rate}, and nothing more ever comes");
    }
}

#[test]
fn a_load_that_is_dropped_at_any_moment_leaves_no_thread() {
    let _alone = alone();
    let file = wav(10 * RATE);
    for after in 0..60 {
        let mut pretend = Pretend::new(file.clone());
        pretend.wait = Duration::from_micros(300);
        let mut load = pretend.load(known(&file));
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_micros(500 * after) {
            // Some hear about each step, and others never ask.
            if after % 2 == 0 {
                drop(load.turn());
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        drop(load);
        soon("the end of the threads", || threads() == 0);
    }
}

#[test]
fn the_steps_always_come_in_their_order_and_once() {
    let _alone = alone();
    for frames in [0, 1, 100, 16_384, RATE - 1, RATE, RATE + 1, 32_763, 32_762, 3 * RATE] {
        let file = wav(frames);
        for _ in 0..20 {
            let told = all(&mut Pretend::new(file.clone()).load(known(&file)));
            assert_eq!(identity(&told), Identity::Same);
            match &told[0].step {
                Step::Open(track) => {
                    assert_eq!((track.len().or(Some(frames as u64)), told.len()), (Some(frames as u64), 3), "{told:?}");
                }
                Step::Refused(_) => assert_eq!((frames, told.len()), (0, 2), "{told:?}"),
                _ => panic!("{told:?}"),
            }
        }
    }
}

#[test]
fn a_file_that_grows_or_shrinks_while_it_is_read_is_only_the_same_when_its_bytes_are() {
    let _alone = alone();
    let file = wav(2 * RATE);
    let long: Vec<u8> = [&file[..], &[7; 300_000]].concat();
    // It has grown, and the first bytes are still what the Mac wrote. The decoder never gets the others.
    let mut grown = Pretend::new(long);
    grown.says = file.len() as u64;
    let told = all(&mut grown.load(known(&file)));
    assert_eq!(identity(&told), Identity::Same);
    let Step::Open(track) = &told[0].step else { panic!("{told:?}") };
    assert_eq!(track.len(), Some(2 * RATE as u64));
    let mut shrunk = Pretend::new(file[..file.len() - 9].to_vec());
    shrunk.says = file.len() as u64;
    assert_eq!(identity(&all(&mut shrunk.load(known(&file)))), Identity::Unknown);
}

#[test]
fn folders_and_empty_files_are_refused() {
    let _alone = alone();
    let empty = File::new(b"");
    for path in [std::env::temp_dir(), empty.0.clone(), "/dev/null".into()] {
        let told = all(&mut Load::start(&path, None));
        assert!(matches!(told[0].step, Step::Refused(_)), "{path:?}: {told:?}");
    }
}

/// It would only take the stick away from the song that somebody chooses next.
#[test]
fn a_song_that_was_refused_is_not_read_to_its_end() {
    let _alone = alone();
    // A download that stopped: it says that 100 MB of sound come, and what tells how it is packed never comes.
    let mut file = b"\0\0\0\x14ftypM4A \0\0\0\0M4A \x7f\0\0\0mdat".to_vec();
    file.resize(20 << 20, 0);
    let mut pretend = Pretend::new(file);
    pretend.wait = Duration::from_micros(500);
    let readings = Arc::clone(&pretend.readings);
    // Nobody has said what to expect, so its checksum is no use to anybody.
    let mut load = pretend.load(None);
    let mut first = None;
    soon("the first step", || {
        first = load.turn();
        first.is_some()
    });
    assert!(matches!(first.unwrap().step, Step::Refused(_)));
    std::thread::sleep(Duration::from_millis(50));
    let before = readings.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    let after = readings.load(Ordering::SeqCst);
    assert_eq!(before, after, "it still reads the stick, long after it was refused");
}

/// A damaged stick can say any length. Runs itself again, because this ends the whole program.
#[test]
fn a_file_that_says_a_wild_length_is_only_refused() {
    let _alone = alone();
    const AGAIN: &str = "BREAK_LOAD_WILD";
    if std::env::var_os(AGAIN).is_some() {
        let mut wild = Pretend::new(wav(2 * RATE));
        wild.says = 1 << 62;
        all(&mut wild.load(None));
        return;
    }
    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", "a_file_that_says_a_wild_length_is_only_refused"]).env(AGAIN, "1");
    let done = again.output().unwrap();
    assert!(done.status.success(), "{}: {}", done.status, String::from_utf8_lossy(&done.stderr));
}

/// The thread that presses the buttons drops it. 200 MB are given back at that moment, by another thread.
#[test]
fn dropping_a_load_never_waits_for_the_memory_of_the_file() {
    let _alone = alone();
    // Silence with 16 bits. Only its head is really on the disk.
    let bytes = 200_000_000_u32;
    let mut head = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data".to_vec();
    head[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    head.extend(bytes.to_le_bytes());
    let file = File::new(&head);
    fs::File::options().write(true).open(&file.0).unwrap().set_len(u64::from(bytes) + 44).unwrap();
    let mut took = Vec::new();
    for _ in 0..5 {
        let mut load = Load::start(&file.0, None);
        let mut track = None;
        loop {
            match load.turn().map(|told| told.step) {
                Some(Step::Open(open)) => track = Some(open),
                Some(Step::End(_)) => break,
                _ => std::thread::sleep(Duration::from_micros(50)),
            }
        }
        let begun = Instant::now();
        drop(load);
        took.push(begun.elapsed());
        drop(track);
    }
    // Other work on the computer can hold up one of them, so the middle one of the five counts.
    // When the decoder still freed the memory while it held the lock, the middle one took 7 ms.
    took.sort();
    assert!(took[2] < Duration::from_millis(2), "it took {took:?}");
}

/// A mistake in the code that reads must not leave anybody waiting.
#[test]
fn a_thread_that_stops_with_an_error_still_ends_the_song() {
    struct Panics(Pretend, u64);
    impl Bytes for Panics {
        fn length(&mut self) -> io::Result<u64> {
            assert!(self.1 > 0, "on purpose");
            self.0.length()
        }
        fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
            assert!(self.0.given < self.1, "on purpose");
            self.0.read_at(place, to)
        }
    }
    let _alone = alone();
    let file = wav(20 * RATE);
    for (from, opens) in [(0, false), (100_000, false), (3_000_000, true)] {
        let mut pretend = Pretend::new(file.clone());
        // The decoder needs a moment to ask for the end of the file.
        pretend.wait = Duration::from_millis(5);
        let panics = Panics(pretend, from);
        let told = all(&mut Load::from(move || Ok(panics), known(&file)));
        assert_eq!(matches!(told[0].step, Step::Open(_)), opens, "after {from} bytes: {told:?}");
        assert_eq!(identity(&told), Identity::Unknown);
        if opens {
            assert!(told.iter().any(|told| matches!(&told.step, Step::End(outcome) if outcome.cut)), "{told:?}");
        }
    }
}
