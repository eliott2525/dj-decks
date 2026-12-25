//! The way of one song from its bytes to the deck, with pretend sticks: slow ones, ones that hang, and ones that give errors.
//! What is chosen on a real folder is in `load.rs` and `stick.rs`.

mod common;

use common::{RATE, wav};
use deck_catalogue::Song;
use deck_load::{Bytes, Expected, Identity, Load};
use deck_shelf::{Brought, Coming, Later, Listener, Step};
use decks_types::Grid;
use decks_wave::Wave;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NEVER: u64 = u64::MAX;
const BPM: f64 = 126.0;

/// A stick with one file.
struct Stick {
    file: Vec<u8>,
    /// Megabytes in a second.
    speed: u64,
    /// The first reading after so many bytes takes so long.
    hangs: (u64, Duration),
    /// After so many bytes, each reading gives an error.
    breaks: u64,
    given: AtomicU64,
    closed: AtomicBool,
}

struct Open(Arc<Stick>, bool);

impl Bytes for Open {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.0.file.len() as u64)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        let stick = &self.0;
        let given = stick.given.load(SeqCst);
        if given >= stick.hangs.0 && !std::mem::replace(&mut self.1, true) {
            std::thread::sleep(stick.hangs.1);
        }
        if given >= stick.breaks {
            return Err(io::Error::other("the stick is gone"));
        }
        let count = to.len().min(stick.file.len() - place as usize).min((stick.breaks - given) as usize);
        std::thread::sleep(Duration::from_micros(count as u64 / stick.speed));
        to[..count].copy_from_slice(&stick.file[place as usize..][..count]);
        stick.given.fetch_add(count as u64, SeqCst);
        Ok(count)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.closed.store(true, SeqCst);
    }
}

impl Stick {
    fn new(seconds: f64, speed: u64) -> Stick {
        Stick {
            file: wav(seconds, BPM, 0.3, RATE),
            speed,
            hangs: (NEVER, Duration::ZERO),
            breaks: NEVER,
            given: 0.into(),
            closed: false.into(),
        }
    }

    /// The song on it, as the library knows it. It has no waveform.
    fn coming(self: &Arc<Stick>) -> Coming {
        let sum = *blake3::hash(&self.file).as_bytes().first_chunk().unwrap();
        let own = self.clone();
        Coming {
            load: Load::from(move || Ok(Open(own, false)), Some(Expected { size: self.file.len() as u64, sum })),
            song: Song { title: "A".into(), ..Song::default() },
            cover: None,
            grid: Some(Grid { bpm: BPM, first: 0.3, bar: true }),
            wave: Later::never(),
            tags: Later::never(),
            art: Later::never(),
            same: Later::never(),
        }
    }
}

/// What was told, and when.
struct Ear {
    begun: Instant,
    steps: Mutex<Vec<(Duration, Step)>>,
    begins: Mutex<Option<Duration>>,
    read: Mutex<Option<Identity>>,
    /// Another song is on the deck after this.
    until: Duration,
    /// Another song is chosen after this.
    followed: Duration,
}

impl Listener for Ear {
    fn wanted(&self) -> bool {
        self.begun.elapsed() < self.until
    }

    fn is_followed(&self) -> bool {
        self.begun.elapsed() > self.followed
    }

    fn begins(&self) {
        *self.begins.lock().unwrap() = Some(self.begun.elapsed());
    }

    fn tell(&self, step: Step) -> bool {
        self.steps.lock().unwrap().push((self.begun.elapsed(), step));
        true
    }

    fn read(&self, identity: Identity) {
        *self.read.lock().unwrap() = Some(identity);
    }
}

impl Ear {
    fn new(until: Duration) -> Ear {
        let begun = Instant::now();
        let steps = Mutex::default();
        Ear { begun, steps, begins: Mutex::default(), read: Mutex::default(), until, followed: Duration::MAX }
    }

    /// One letter for each step, without the waveforms that grow.
    fn story(&self) -> String {
        let letter = |step: &Step| match step {
            Step::Open(open) if open.beats.is_some() => "Open+beats ",
            Step::Open(_) => "Open ",
            Step::Wave(_) => "",
            Step::Cover(_) => "Cover ",
            Step::Names(_) => "Names ",
            Step::NoRoom(_) => "Waits ",
            Step::Beats { .. } => "Beats ",
            Step::End { whole: true } => "Whole ",
            Step::End { whole: false } => "Cut ",
            Step::Refused { .. } => "Refused ",
        };
        self.steps.lock().unwrap().iter().map(|(_, step)| letter(step)).collect::<String>().trim().into()
    }

    fn at(&self, wanted: impl Fn(&Step) -> bool) -> Duration {
        self.steps.lock().unwrap().iter().find(|(_, step)| wanted(step)).unwrap().0
    }
}

fn bring(coming: Coming) -> (Ear, Option<Brought>) {
    let ear = Ear::new(Duration::MAX);
    let brought = coming.bring(&ear);
    (ear, brought)
}

fn empty_wave() -> Option<Wave> {
    Some(decks_wave::draw(&deck_core::Track::from_frames(RATE, &[[0.1; 2]; 1000])))
}

#[test]
fn the_beats_wait_for_the_last_byte_and_the_sound_doesnt() {
    // 60 seconds are 10.6 MB.
    let stick = Arc::new(Stick::new(60.0, 10));
    let (ear, brought) = bring(stick.coming());
    let brought = brought.unwrap();
    assert!(brought.same && !brought.wave);
    assert_eq!(ear.story().split(' ').next(), Some("Open"));
    assert!(ear.story().contains("Beats") && ear.story().contains("Whole"), "{}", ear.story());
    let (open, beats) = (ear.at(|s| matches!(s, Step::Open(_))), ear.at(|s| matches!(s, Step::Beats { .. })));
    println!("open after {open:?}, beats after {beats:?}");
    assert!(open < Duration::from_millis(400) && beats > Duration::from_millis(1000));
    // Every byte came once.
    assert_eq!(stick.given.load(SeqCst), stick.file.len() as u64);
}

#[test]
fn a_stick_that_hangs_in_the_middle_only_makes_the_rest_late() {
    let mut stick = Stick::new(60.0, 50);
    stick.hangs = (3 << 20, Duration::from_secs(5));
    let (ear, brought) = bring(Arc::new(stick).coming());
    assert!(brought.unwrap().same);
    assert_eq!(ear.story().split(' ').next(), Some("Open"));
    assert!(ear.story().contains("Beats") && ear.story().contains("Whole"), "{}", ear.story());
    assert!(ear.at(|s| matches!(s, Step::Open(_))) < Duration::from_secs(1));
    assert!(ear.at(|s| matches!(s, Step::End { .. })) > Duration::from_secs(5));
}

#[test]
fn an_error_in_the_middle_leaves_what_was_read_without_beats() {
    let mut stick = Stick::new(60.0, 50);
    stick.breaks = 5 << 20;
    let (ear, brought) = bring(Arc::new(stick).coming());
    let brought = brought.unwrap();
    assert!(!brought.same && *ear.read.lock().unwrap() == Some(Identity::Unknown));
    assert_eq!(ear.story(), "Open Cut");
    let seconds = brought.track.decoded() as f64 / f64::from(RATE);
    assert!((27.0..30.0).contains(&seconds), "{seconds}");
}

#[test]
fn an_error_before_the_first_second_never_opens() {
    for breaks in [0, 44, 100_000, 170_000] {
        let mut stick = Stick::new(60.0, 1000);
        stick.breaks = breaks;
        let (ear, brought) = bring(Arc::new(stick).coming());
        assert!(brought.is_none() && ear.begins.lock().unwrap().is_none());
        assert_eq!(ear.story(), "Refused", "after {breaks} bytes");
    }
}

#[test]
fn less_than_a_second_of_music_is_a_song() {
    let (ear, brought) = bring(Arc::new(Stick::new(0.9, 1000)).coming());
    assert!(brought.unwrap().same);
    // Two beats of 126 fit into 0.9 seconds.
    assert!(
        ["Open+beats Whole", "Open Beats Whole", "Open Whole Beats"].contains(&ear.story().as_str()),
        "{}",
        ear.story()
    );
}

#[test]
fn nobody_waits_for_a_stick_that_hangs_when_another_song_is_chosen() {
    for at in [0, 3 << 20] {
        let mut stick = Stick::new(60.0, 50);
        stick.hangs = (at, Duration::from_secs(3));
        let stick = Arc::new(stick);
        let ear = Ear::new(Duration::from_millis(500));
        assert!(stick.coming().bring(&ear).is_none());
        assert!(ear.begun.elapsed() < Duration::from_millis(700), "{:?}", ear.begun.elapsed());
        // The answer to the reading that hung is the last thing that it takes from the stick.
        let given = stick.given.load(SeqCst);
        std::thread::sleep(Duration::from_secs(4));
        assert!(stick.closed.load(SeqCst));
        assert!(stick.given.load(SeqCst) <= given + (1 << 18));
    }
}

#[test]
fn what_is_nearly_there_comes_with_the_sound_and_nobody_waits_for_the_rest() {
    let after = |ms: u64| {
        let stick = Arc::new(Stick::new(20.0, 10));
        let mut coming = stick.coming();
        coming.wave = Later::new("wave", move || {
            std::thread::sleep(Duration::from_millis(ms));
            empty_wave()
        });
        let (ear, brought) = bring(coming);
        let with = ear.steps.lock().unwrap().iter().any(|(_, s)| matches!(s, Step::Open(open) if open.wave.is_some()));
        let waited = ear.at(|s| matches!(s, Step::Open(_))) - ear.begins.lock().unwrap().unwrap();
        (with, waited, brought.unwrap().wave, ear.begun.elapsed())
    };
    let (with, _, wave, _) = after(10);
    assert!(with && wave);
    let (with, waited, wave, _) = after(200);
    assert!(!with && wave && waited < Duration::from_millis(80), "{waited:?}");
    // There is nothing to wait for.
    let mut coming = Arc::new(Stick::new(60.0, 10)).coming();
    coming.grid = None;
    let (ear, _) = bring(coming);
    let waited = ear.at(|s| matches!(s, Step::Open(_))) - ear.begins.lock().unwrap().unwrap();
    assert!(waited < Duration::from_millis(20), "{waited:?}");
    // It never comes. All of the song is there after 0.4 s, and its waveform can be drawn here a second later.
    let (with, waited, wave, took) = after(20_000);
    assert!(
        !with && !wave && waited < Duration::from_millis(80) && took < Duration::from_secs(3),
        "{waited:?} {took:?}"
    );
}

#[test]
fn a_mistake_beside_the_sound_costs_only_what_it_was_about() {
    let stick = Arc::new(Stick::new(20.0, 1000));
    let mut coming = stick.coming();
    coming.wave = Later::new("wave", || panic!("on purpose"));
    coming.art = Later::new("art", || panic!("on purpose"));
    coming.same = Later::new("same", || panic!("on purpose"));
    let (ear, brought) = bring(coming);
    let brought = brought.unwrap();
    assert!(brought.same && !brought.wave && ear.story().contains("Whole"), "{}", ear.story());
}

#[test]
fn somebody_else_can_know_sooner_that_it_is_the_right_file() {
    let stick = Arc::new(Stick::new(60.0, 10));
    let mut coming = stick.coming();
    coming.same = Later::new("same", || Some(true));
    let (ear, brought) = bring(coming);
    assert!(brought.unwrap().same);
    // Once, although this player finds out too.
    assert_eq!(ear.story().matches("eats").count(), 1, "{}", ear.story());
    let beats = ear.at(|s| matches!(s, Step::Beats { .. }) || matches!(s, Step::Open(open) if open.beats.is_some()));
    assert!(beats < Duration::from_millis(600), "{beats:?}");
}

#[test]
fn the_rest_of_a_song_waits_a_moment_for_its_waveform() {
    let stick = Arc::new(Stick::new(60.0, 10));
    let (mut coming, own) = (stick.coming(), stick.clone());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let saw = seen.clone();
    coming.wave = Later::new("wave", move || {
        for _ in 0..2 {
            // What was on its way still comes.
            std::thread::sleep(Duration::from_millis(40));
            saw.lock().unwrap().push(own.given.load(SeqCst));
        }
        std::thread::sleep(Duration::from_millis(120));
        saw.lock().unwrap().push(own.given.load(SeqCst));
        empty_wave()
    });
    assert!(bring(coming).1.unwrap().same);
    let seen = seen.lock().unwrap();
    assert!(seen[0] == seen[1] && seen[1] < seen[2], "{seen:?}");
}

#[test]
fn a_song_on_the_deck_lets_the_next_one_go_first_for_half_a_second() {
    let stick = Arc::new(Stick::new(60.0, 10));
    let mut ear = Ear::new(Duration::MAX);
    ear.followed = Duration::from_millis(300);
    let (coming, own) = (stick.coming(), stick.clone());
    let watch = std::thread::spawn(move || {
        [400, 300, 500].map(|after| {
            std::thread::sleep(Duration::from_millis(after));
            own.given.load(SeqCst)
        })
    });
    // All of it still comes, also when the other song never does.
    assert!(coming.bring(&ear).unwrap().same);
    let [first, second, third] = watch.join().unwrap();
    assert!(first == second && second < third, "{first} {second} {third}");
}
