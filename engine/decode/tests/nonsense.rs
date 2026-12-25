//! Heads with numbers that make no sense: too many channels, lengths that no file has, and any byte that is another one.
//! A file like that is refused, or plays what is in it. It never stops the program, hangs, or fills the memory.
#![allow(unsafe_code)]
use deck_core::{Frame, SILENCE, Track};
use deck_decode::{Outcome, Problem, open_from};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

const MP3: &[u8] = include_bytes!("made/clicks.mp3");
const AAC: &[u8] = include_bytes!("made/clicks.aac");
const M4A: &[u8] = include_bytes!("made/clicks.m4a");
const ALAC: &[u8] = include_bytes!("made/lossless.m4a");
const FLAC: &[u8] = include_bytes!("made/clicks.flac");
const AIFF: &[u8] = include_bytes!("files/aiff_s16.aiff");
const WAV: &[u8] = include_bytes!("files/wav_s16.wav");

/// Counts the memory that this program asked for: now, and the most since it started.
struct Counted;
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static MEMORY: Counted = Counted;

fn more(bytes: usize) {
    MOST.fetch_max(NOW.fetch_add(bytes, Ordering::Relaxed) + bytes, Ordering::Relaxed);
}

// SAFETY: the memory comes from the system, exactly as asked, and only numbers are counted beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, what: Layout) -> *mut u8 {
        more(what.size());
        unsafe { System.alloc(what) }
    }
    unsafe fn alloc_zeroed(&self, what: Layout) -> *mut u8 {
        more(what.size());
        unsafe { System.alloc_zeroed(what) }
    }
    unsafe fn dealloc(&self, at: *mut u8, what: Layout) {
        NOW.fetch_sub(what.size(), Ordering::Relaxed);
        unsafe { System.dealloc(at, what) }
    }
    unsafe fn realloc(&self, at: *mut u8, what: Layout, size: usize) -> *mut u8 {
        more(size);
        NOW.fetch_sub(what.size(), Ordering::Relaxed);
        unsafe { System.realloc(at, what, size) }
    }
}

fn read(bytes: Vec<u8>) -> Result<(Arc<Track>, Outcome), Problem> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(open_from(Cursor::new(bytes)).map(|job| job.wait())));
    receive.recv_timeout(Duration::from_secs(30)).expect("it stopped, or it goes on for ever")
}

fn wav(channels: u16, bits: u16, float: bool, promised: u32, data: &[u8]) -> Vec<u8> {
    let mut file = b"RIFF".to_vec();
    file.extend(promised.saturating_add(36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0");
    file.extend([if float { 3 } else { 1 }, channels].iter().flat_map(|n| n.to_le_bytes()));
    file.extend([44_100_u32, 176_400].iter().flat_map(|n| n.to_le_bytes()));
    file.extend([4, bits].iter().flat_map(|n| n.to_le_bytes()));
    file.extend(b"data");
    file.extend(promised.to_le_bytes());
    file.extend(data);
    file
}

fn aiff(channels: u16, bits: u16, promised: u32, data: &[u8]) -> Vec<u8> {
    let mut file = b"FORM".to_vec();
    file.extend((promised.saturating_add(46)).to_be_bytes());
    file.extend(b"AIFFCOMM\0\0\0\x12");
    file.extend(channels.to_be_bytes());
    file.extend([0, 0, 0x10, 0]);
    file.extend(bits.to_be_bytes());
    file.extend(b"\x40\x0e\xac\x44\0\0\0\0\0\0SSND");
    file.extend(promised.saturating_add(8).to_be_bytes());
    file.extend([0; 8]);
    file.extend(data);
    file
}

/// Symphonia calculates the bytes of a frame in 16 bits: 65,535 channels of 16 bits have 65,534 then, and 32,769 have 2.
/// A build for tests stops at that. A release build refuses the WAV for another reason, and played a wrong piece of the AIFF.
#[test]
fn more_channels_than_any_music_has_are_refused() {
    let data = vec![1; 400_000];
    let all = data.len() as u32;
    for channels in [256, 1000, 16_384, 16_385, 21_846, 32_767, 32_768, 32_769, 65_535] {
        for bits in [8, 16, 24, 32] {
            let told = [wav(channels, bits, false, all, &data), aiff(channels, bits, all, &data)].map(read);
            for (told, kind) in told.into_iter().zip(["WAV", "AIFF"]) {
                assert!(matches!(told, Err(Problem::Unknown(_))), "{kind}, {channels} channels, {bits} bits: {told:?}");
            }
        }
        assert!(read(wav(channels, 32, true, all, &data)).is_err());
    }
    for (channels, file) in [1, 2, 8, 26]
        .map(|channels| (channels, wav(channels, 16, false, all, &data)))
        .into_iter()
        .chain([1, 2, 8, 64, 255].map(|channels| (channels, aiff(channels, 16, all, &data))))
    {
        let (track, _) = read(file).unwrap_or_else(|why| panic!("{channels} channels: {why}"));
        assert_eq!(track.len(), Some(data.len() as u64 / 2 / u64::from(channels)), "{channels} channels");
    }
}

/// The size of the whole file says nothing about the sound. A program that adds 36 to the largest number writes 35 there.
#[test]
fn a_wrong_size_of_the_whole_file_keeps_nobody_from_its_sound() {
    let data = vec![1; 44_100 * 4];
    let all = data.len() as u32;
    let whole = read(aiff(2, 16, all, &data)).unwrap().0;
    for size in [0, 4, 35, 1000, all, 0x7fff_ffff, u32::MAX] {
        let mut files = [wav(2, 16, false, all, &data), aiff(2, 16, all, &data)];
        files[0][4..8].copy_from_slice(&size.to_le_bytes());
        files[1][4..8].copy_from_slice(&size.to_be_bytes());
        for file in files {
            let (track, outcome) = read(file).unwrap_or_else(|why| panic!("{size}: {why}"));
            assert_eq!((track.len(), outcome), (whole.len(), Outcome::default()), "{size}");
            let mut first: [Frame; 64] = [SILENCE; 64];
            track.read(0, &mut first);
            assert!(first.iter().flatten().all(|n| *n == 257.0 / 32_768.0), "{size}: {first:?}");
        }
    }
}

/// Rule D9 of `screen/SPEC.md`: a download that stopped plays as far as it goes.
#[test]
fn an_aiff_that_is_cut_plays_what_is_there() {
    let whole = read(AIFF.to_vec()).unwrap().0;
    let mut all = vec![SILENCE; whole.decoded() as usize];
    whole.read(0, &mut all);
    for length in [AIFF.len() / 2, AIFF.len() / 2 + 1, AIFF.len() - 4] {
        let (track, outcome) = read(AIFF[..length].to_vec()).unwrap_or_else(|why| panic!("{length}: {why}"));
        let there = track.decoded() as usize;
        assert!(
            outcome.cut && there >= (length - 100) / 4 && there < all.len(),
            "{length} bytes: {track:?} {outcome:?}"
        );
        let mut some = vec![SILENCE; there];
        track.read(0, &mut some);
        assert!(some == all[..there], "{length}");
    }
    for length in 0..60 {
        let told = read(AIFF[..length].to_vec());
        assert!(told.is_err() || told.is_ok_and(|(track, _)| track.decoded() < 4), "{length}");
    }
}

/// A program that sends its sound to another one can't go back to write the sizes, and neither can a recorder that crashed. All
/// of the sound is there, and nothing is cut.
#[test]
fn a_file_without_its_sizes_plays_whole() {
    let frames = 44_100_u32;
    let sound: Vec<u8> = (0..frames * 2).flat_map(|n| ((n * 37 % 20_000) as i16 + 1).to_be_bytes()).collect();
    let bytes = frames * 4;
    // The frames, the size of the sound and the size of all, as an AIFF says them.
    let aiff = |frames: u32, sound_size: u32, all: u32| {
        let mut file = aiff(2, 16, 0, &sound);
        file[4..8].copy_from_slice(&all.to_be_bytes());
        file[22..26].copy_from_slice(&frames.to_be_bytes());
        file[42..46].copy_from_slice(&sound_size.to_be_bytes());
        file
    };
    let wav = |size: u32, all: u32| {
        let mut file = wav(2, 16, false, size, &sound);
        file[4..8].copy_from_slice(&all.to_le_bytes());
        file
    };
    let (sox, hour) = (0x7f00_0000_u32, 3600 * 44_100 * 4_u32);
    for (name, file, cut) in [
        ("AIFF, right", aiff(frames, 8 + bytes, 46 + bytes), false),
        ("AIFF, 0", aiff(0, 0, 0), false),
        ("AIFF, 0, with its frames", aiff(frames, 0, 0), false),
        ("AIFF, as without sound", aiff(0, 8, 46), false),
        ("AIFF, from SoX", aiff(sox / 4, 8 + sox, 46 + sox), false),
        ("AIFF, from SoX with 24 bits", aiff(sox / 6, 8 + sox / 6 * 6, 46 + sox / 6 * 6), false),
        ("AIFF, all bits", aiff(u32::MAX, u32::MAX, u32::MAX), false),
        ("AIFF, twice as long", aiff(2 * frames, 8 + 2 * bytes, 46 + 2 * bytes), true),
        ("AIFF, an hour", aiff(hour / 4, 8 + hour, 46 + hour), true),
        ("WAV, right", wav(bytes, 36 + bytes), false),
        ("WAV, 0", wav(0, 0), false),
        ("WAV, as without sound", wav(0, 36), false),
        ("WAV, the size of an AIFF from SoX", wav(sox, 36 + sox), false),
        ("WAV, from SoX", wav(0x7fff_f000, 0x7fff_f024), false),
        ("WAV, all bits", wav(u32::MAX, u32::MAX), false),
        ("WAV, an hour", wav(hour, 36 + hour), true),
    ] {
        let (track, outcome) = read(file).unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!((track.decoded(), outcome.cut), (u64::from(frames), cut), "{name}");
    }
    // One that has no sound, and a tag after it.
    let mut empty = aiff(0, 8, 46 + 20);
    empty.truncate(54);
    empty.extend(b"ANNO\0\0\0\x0cabcdefghijkl");
    assert!(read(empty).is_err());
}

/// Each byte of each head, with the values that break most: nothing, all, and the largest number with a sign and after it.
#[test]
fn any_byte_of_a_head_can_be_wrong() {
    // Four files at a time. One takes 8 MB at most, and a small file that takes much more would push a song out of memory.
    const MOST_FOR_FOUR: usize = 64 << 20;
    // In a program of its own, so a memory that is full can't stop the other tests, and so only this one is counted. The
    // limit of Linux is only for that. It says nothing about the memory that is used: it also counts the 64 MB of addresses
    // that glibc reserves for each thread, over 1 GB here, and a thread that doesn't fit any more fails the test.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DECK_LIMITED_TEST").is_none() {
        let status = std::process::Command::new("sh")
            .args(["-c", r#"ulimit -v 4000000 && exec "$1" --exact "$2" --nocapture"#, "sh"])
            .arg(std::env::current_exe().unwrap())
            .arg(std::thread::current().name().unwrap())
            .env("DECK_LIMITED_TEST", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    // Symphonia may stop with an error in a build for tests. One line for each would fill the log.
    let tells = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        if std::thread::current().name() != Some("deck-decode") {
            tells(why);
        }
    }));
    let sounds =
        [("MP3", MP3), ("AAC", AAC), ("M4A", M4A), ("ALAC", ALAC), ("FLAC", FLAC), ("AIFF", AIFF), ("WAV", WAV)];
    let mut wrong = Vec::new();
    for (name, sound) in sounds {
        // The head of an M4A can stand at its end.
        let table = sound.windows(4).position(|four| four == b"moov").filter(|_| sound[4..8] == *b"ftyp");
        let places: Vec<usize> = (0..200).chain(table.into_iter().flat_map(|at| at..at + 1200)).collect();
        let (plays, refused, next) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let (places, longest) = (&places, sound.len() as u64 * 64 + 4_000_000);
        let found: Vec<String> = std::thread::scope(|scope| {
            let work = || {
                let mut wrong = Vec::new();
                while let Some(at) = places.get(next.fetch_add(1, Ordering::Relaxed)) {
                    // One byte alone, and four of them, as in a length.
                    for (bytes, value) in [(1, 0), (1, 0x7f), (1, 0x80), (1, 0xff), (4, 0), (4, 0x7f), (4, 0xff)] {
                        let mut file = sound.to_vec();
                        let end = (at + bytes).min(file.len());
                        let Some(part) = file.get_mut(*at..end) else { continue };
                        part.fill(value);
                        match read(file) {
                            Ok((track, _)) => {
                                plays.fetch_add(1, Ordering::Relaxed);
                                let mut some: [Frame; 64] = [SILENCE; 64];
                                track.read(0, &mut some);
                                if track.decoded() > longest {
                                    wrong.push(format!("{name}: {bytes} x {value} at {at}: {track:?}"));
                                }
                            }
                            Err(_) => _ = refused.fetch_add(1, Ordering::Relaxed),
                        }
                    }
                }
                wrong
            };
            let threads: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
            threads.into_iter().flat_map(|thread| thread.join().expect("it goes on")).collect()
        });
        println!("{name}: {plays:?} play, {refused:?} are refused");
        wrong.extend(found);
    }
    let most = MOST.load(Ordering::Relaxed);
    println!("at most {} kB for four files", most >> 10);
    assert!(most < MOST_FOR_FOUR, "{most} bytes");
    assert!(wrong.is_empty(), "{wrong:#?}");
}
