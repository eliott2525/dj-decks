//! What can't be made with real files: a disk that fails for a moment, and hours of music. A fake decoder does it.

use super::*;
use crate::load::Unpacked;
use crate::{Answer, identify};
use deck_core::{Frame, SILENCE, Track};
use deck_decode::Outcome;
use decks_types::Damage;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

struct Nothing;

impl Analyser for Nothing {
    fn name(&self) -> &str {
        "nothing"
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, _: &Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
        Ok(Some(Answer::Key { key: None, doubt: false }))
    }
}

/// A WAV of 0.1 seconds with other sound for each number.
fn file(folder: &str, number: i16) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("analyse batch {folder} {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut wav = b"RIFF\xec\x44\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data".to_vec();
    wav.extend((4410 * 4_u32).to_le_bytes());
    wav.extend([number; 4410 * 2].iter().flat_map(|x| x.to_le_bytes()));
    let size = wav.len() as u32 - 8;
    wav[4..8].copy_from_slice(&size.to_le_bytes());
    let file = folder.join(format!("{number}.wav"));
    std::fs::write(&file, wav).unwrap();
    file
}

fn remove(file: &Path) {
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

fn job(file: &Path, seconds: f64) -> Job {
    let id = identify(file).unwrap().id;
    Job { id, files: vec![file.into()], seconds, missing: vec![0], alone: false }
}

fn news(unpack: &Unpack, jobs: &[Job], analyser: &dyn Analyser, threads: usize) -> Vec<News> {
    let mut all = Vec::new();
    let mut tell = |news| {
        all.push(news);
        Ok::<_, ()>(())
    };
    run_with(unpack, jobs, &[analyser], threads, &AtomicBool::new(false), &mut tell).unwrap();
    all
}

/// Rule A8. The decoder says that the file stops, but the file is whole: the disk failed for a moment. Then the song
/// waits, and half of it is never answered. When the file itself is damaged, it is so each time, and that is told.
#[test]
fn a_disk_that_fails_for_a_moment_is_no_damaged_file() {
    let file = file("disk", 100);
    let job = job(&file, 0.1);
    let track = |frames: usize, damaged, cut| {
        let frames: Vec<Frame> = vec![SILENCE; frames];
        Unpacked::Track(Track::from_frames(44_100, &frames), Outcome { damaged, cut })
    };
    let try_ = |answers: [&dyn Fn() -> Unpacked; 2]| {
        let answers = answers.map(|answer| Mutex::new(answer()).into_inner().unwrap());
        let answers = Mutex::new(answers.into_iter());
        let fake =
            move |_: &Path, _: f64, _: &mut Place, _: &Halt| answers.lock().unwrap().next().expect("two are enough");
        news(&fake, std::slice::from_ref(&job), &Nothing, 1)
    };
    let whole = || track(4410, 0, false);
    let cut = || track(2000, 0, true);
    let quietly_cut = || track(2000, 0, false);
    let silent = || track(4410, 900, false);
    let broken = || Unpacked::Broken("It broke.".into());
    let gone = || Unpacked::Unreadable("The disk is gone.".into());

    let not_now = |news: &[News], text: &str| matches!(news, [News::Begun(_), News::NotNow(_, why), News::Ended(_, true)] if why.contains(text));
    for first in [&cut as &dyn Fn() -> Unpacked, &quietly_cut, &silent, &broken] {
        for second in [&whole as &dyn Fn() -> Unpacked, &gone, &|| track(2500, 0, true)] {
            let news = try_([first, second]);
            assert!(not_now(&news, "didn't give the whole file"), "{news:?}");
        }
    }
    assert!(not_now(&try_([&gone, &whole]), "The disk is gone."));

    let damage = |both: &dyn Fn() -> Unpacked| match try_([both, both])[..] {
        [News::Begun(_), News::Unpacked(_, damage), News::Answer(_, 0, Ok(_)), News::Ended(_, true)] => damage,
        ref news => panic!("{news:?}"),
    };
    assert_eq!(damage(&cut), Damage { silent: 0.0, cut: true });
    assert_eq!(damage(&silent), Damage { silent: 900.0 / 44_100.0, cut: false });
    assert_eq!(damage(&whole), Damage::default());
    assert!(matches!(&try_([&broken, &broken])[1], News::Answer(_, 0, Err(why)) if why == "It broke."));
    remove(&file);
}

/// At most 1 GiB of sound at once, also with files that turn out to be larger than usual. A longer one is alone.
#[test]
fn the_sound_in_memory_has_a_limit() {
    // Minutes, and frames per second.
    let lengths = [(6.0, 48e3), (6.0, 44.1e3), (120.0, 44.1e3), (6.0, 96e3), (30.0, 96e3), (6.0, 192e3), (1.0, 8e3)];
    let list: Vec<(f64, f64)> = (0..42).map(|n| lengths[n % 7]).collect();
    let files: Vec<PathBuf> = (0..42).map(|n| file("memory", n + 1)).collect();
    let jobs: Vec<Job> = files.iter().zip(&list).map(|(file, (minutes, _))| job(file, 60.0 * minutes)).collect();
    let need = |n: usize| (list[n].0 * 60.0 * list[n].1 * 8.0) as u64;
    let place_of = |file: &Path| files.iter().position(|other| other == file).unwrap();
    // The bytes and the number of songs that are inside now, and the most of both.
    let inside = Mutex::new((0_u64, 0_usize, 0_u64, 0_usize));

    struct Slow<'a>(&'a Mutex<(u64, usize, u64, usize)>, &'a (dyn Fn(usize) -> u64 + Sync));
    impl Analyser for Slow<'_> {
        fn name(&self) -> &str {
            "slow"
        }
        fn version(&self) -> u32 {
            1
        }
        fn run(&self, track: &Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
            std::thread::sleep(Duration::from_millis(5));
            let mut first = [SILENCE];
            track.read(0, &mut first);
            let mut inside = self.0.lock().unwrap();
            inside.0 -= (self.1)((first[0][0] * 32768.0).round() as usize - 1);
            inside.1 -= 1;
            Ok(Some(Answer::Key { key: None, doubt: false }))
        }
    }

    let fake = |file: &Path, seconds: f64, place: &mut Place, halt: &Halt| {
        let n = place_of(file);
        let bytes = bytes(seconds, list[n].1);
        assert!(place.has(bytes) || place.wait_for(bytes, halt));
        let mut inside = inside.lock().unwrap();
        inside.0 += need(n);
        inside.1 += 1;
        assert!(inside.0 <= MEMORY || inside.1 == 1, "{} bytes in {} songs", inside.0, inside.1);
        (inside.2, inside.3) = (inside.2.max(inside.0), inside.3.max(inside.1));
        drop(inside);
        let (track, outcome) = deck_decode::open(file).unwrap().wait();
        Unpacked::Track(track, outcome)
    };
    let all = news(&fake, &jobs, &Slow(&inside, &need), 12);
    assert_eq!(all.iter().filter(|news| matches!(news, News::Answer(_, _, Ok(_)))).count(), 42, "{all:?}");
    let (bytes, songs, _, most) = *inside.lock().unwrap();
    assert_eq!((bytes, songs), (0, 0));
    assert!(most > 1, "the short ones run together");
    remove(&files[0]);
}

/// Rule A6: a song that waits for memory doesn't begin after a stop.
#[test]
fn stop_reaches_a_song_that_waits_for_memory() {
    let files = [file("waits", 1), file("waits", 2)];
    let jobs = files.each_ref().map(|file| job(file, 7200.0));
    let stop = AtomicBool::new(false);
    struct Waits(AtomicUsize);
    impl Analyser for Waits {
        fn name(&self) -> &str {
            "waits"
        }
        fn version(&self) -> u32 {
            1
        }
        fn run(&self, _: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(None)
        }
    }
    let waits = Waits(AtomicUsize::new(0));
    let mut all = Vec::new();
    let mut tell = |news| {
        if matches!(news, News::Unpacked(..)) {
            stop.store(true, Ordering::Relaxed);
        }
        all.push(news);
        Ok::<_, ()>(())
    };
    let start = Instant::now();
    run_with(&unpack, &jobs, &[&waits], 2, &stop, &mut tell).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    let id = jobs[0].id;
    assert_eq!(all, [News::Begun(id), News::Unpacked(id, Damage::default()), News::Ended(id, false)]);
    // The stop can come before the first song gets to it.
    assert!(waits.0.into_inner() <= 1);
    remove(&files[0]);
}

/// Numbers in a file can be anything.
#[test]
fn wild_lengths_dont_break_the_count() {
    assert_eq!(bytes(1.0, 48_000.0), 384_000);
    assert_eq!([bytes(f64::NAN, 1.0), bytes(-5.0, 1.0)], [0, 0]);
    assert_eq!([bytes(f64::INFINITY, 1.0), bytes(1e300, 1e9)], [MEMORY + 1; 2]);
}
