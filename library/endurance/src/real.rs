//! The same evening on the real clock, but without a sound card. One thread asks for sound at the pace of a card, while
//! the other one reads the stick, opens good and bad files, and pulls the stick out.
//!
//! Here the sound can't be compared with a twin, because two threads never meet at the same frame twice. So the hands only
//! do what never makes a deck silent, and each silence is a hole. The MP3s have short silences of their own, so for them it
//! has to be longer than those.

use crate::deck::{SECOND, engine};
use crate::dice::Dice;
use crate::hurt;
use crate::look;
use crate::songs::frames;
use crate::world::{Folder, Mac, Reader, Stick, correct};
use deck_core::{Beats, Loaded, Press, SILENCE, Track};
use deck_live::Nanos;
use decks_store::{Notebook, Ready};
use decks_types::Grid;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// Silence for longer than this is a hole, in a song that has no silence of its own.
const HOLE: u64 = RATE as u64 / 50;
/// The sound may never be this late, in milliseconds. A real card has room for a few milliseconds only, but this machine
/// is shared, and sometimes stands still by itself. So this finds a deck that waits for something, and no late block.
const LATEST: f64 = 250.0;
/// How long the deck may take to answer, on a machine that stands still for a moment.
const ANSWER: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub seed: u64,
    pub seconds: f64,
    /// Sound that was made, in seconds. The same as `seconds`, or the machine didn't keep up.
    pub sound: f64,
    pub counts: BTreeMap<&'static str, usize>,
    /// The deck's own count of blocks that came too late. A shared machine makes some by itself.
    pub late_blocks: u64,
    /// The slowest block against its length.
    pub slowest: f64,
    /// How long a block was ready after its moment, in milliseconds: the longest of all.
    pub latest_ms: f64,
    pub missing: u64,
    pub holes: u64,
    /// In which songs they were.
    pub silent: Vec<String>,
    /// Until a song could be played, and until it was in memory, in milliseconds: the longest of all.
    pub first_ms: f64,
    pub whole_ms: f64,
    /// The most memory in the first and in the second half, in MB.
    pub memory: [f64; 2],
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seed = self.seed;
        writeln!(f, "On the real clock, seed {seed}, without a sound card, {RATE} Hz in blocks of {BLOCK} frames:")?;
        writeln!(f, "  {:.1} minutes of sound in {:.1} real minutes", self.sound / 60.0, self.seconds / 60.0)?;
        self.counts.iter().try_for_each(|(what, count)| writeln!(f, "  {count:6} {what}"))?;
        writeln!(f, "  {} holes, {} frames that weren't decoded in time", self.holes, self.missing)?;
        self.silent.iter().try_for_each(|song| writeln!(f, "         {song}"))?;
        writeln!(f, "  {} late blocks, and the slowest took {:.2} of its time", self.late_blocks, self.slowest)?;
        writeln!(f, "  the latest block was ready {:.1} ms after its moment", self.latest_ms)?;
        let (first, whole) = (self.first_ms, self.whole_ms);
        writeln!(
            f,
            "  the longest wait for a song to be ready: {first:.0} ms, and to be whole in memory: {whole:.0} ms"
        )?;
        writeln!(f, "  the most memory in each half: {:.0} and {:.0} MB", self.memory[0], self.memory[1])
    }
}

/// What the two threads tell each other.
#[derive(Default)]
struct Shared {
    over: AtomicBool,
    /// A song should be heard now.
    must_sound: AtomicBool,
    /// The song on the deck, how long it may be silent, in frames, and how often each song was silent for longer.
    song: AtomicUsize,
    quiet: AtomicU64,
    holes: Vec<AtomicU64>,
    blocks: AtomicU64,
    latest_ns: AtomicU64,
}

/// The longest silence of a song, in frames of the card.
fn silence(track: &Track) -> f64 {
    let (mut now, mut longest) = (0u32, 0u32);
    for frame in frames(track) {
        now = if frame == SILENCE { now + 1 } else { 0 };
        longest = longest.max(now);
    }
    f64::from(longest) * f64::from(RATE) / f64::from(track.rate())
}

pub fn real(seed: u64, seconds: f64, longest: f64) -> Result<Report, String> {
    let folder = Folder::new("real");
    let mut dice = Dice::new(seed);
    let mut mac = Mac::new(&folder, seed, longest);
    let stick = Stick::new(&folder);
    mac.write(Ready::test_folder(stick.top()).map_err(|problem| problem.0)?)?;
    let unplayable = hurt::unplayable(&folder.make("others"), &mac.songs, &mut dice);
    let mut book = Notebook::open(&folder.0.join("player")).map_err(|problem| problem.to_string())?;
    let mut truth: Vec<Grid> = mac.songs.iter().map(|song| song.grid).collect();

    let (mut remote, mut player) = deck_live::connect(engine(RATE), RATE);
    let holes = mac.songs.iter().map(|_| AtomicU64::new(0)).collect();
    let shared = Shared { holes, quiet: AtomicU64::new(HOLE), ..Shared::default() };
    // Two of its silences can meet, at the end of a loop or in a jump, and the slowest tempo makes them longer.
    let quiet: Vec<u64> = mac.songs.iter().map(|song| HOLE + (2.0 * silence(&song.sound) / 0.84) as u64).collect();
    let begin = Instant::now();
    let clock = move || SECOND + begin.elapsed().as_nanos() as Nanos;
    let mut report = Report { seed, ..Report::default() };
    let done = std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut out = [SILENCE; BLOCK];
            let mut silent = 0;
            for number in 0.. {
                if shared.over.load(Ordering::Relaxed) {
                    return;
                }
                let due = Duration::from_nanos((number * BLOCK as u64) * SECOND / u64::from(RATE));
                std::thread::sleep(due.saturating_sub(begin.elapsed()));
                // Two blocks are in the card.
                let leaves = SECOND + (number + 2) * BLOCK as u64 * SECOND / u64::from(RATE);
                player.fill(&mut out, Some(leaves), clock);
                let late = begin.elapsed().saturating_sub(due).as_nanos() as u64;
                shared.latest_ns.fetch_max(late, Ordering::Relaxed);
                let quiet = out.iter().all(|frame| *frame == SILENCE) && shared.must_sound.load(Ordering::Relaxed);
                silent = if quiet { silent + BLOCK as u64 } else { 0 };
                // Each hole counts once.
                let hole = shared.quiet.load(Ordering::Relaxed);
                if (hole..hole + BLOCK as u64).contains(&silent) {
                    shared.holes[shared.song.load(Ordering::Relaxed)].fetch_add(1, Ordering::Relaxed);
                }
                shared.blocks.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut evening = || -> Result<(), String> {
            let mut count = |what| *report.counts.entry(what).or_default() += 1;
            let mut loads = 0;
            while begin.elapsed().as_secs_f64() < seconds {
                let song = dice.below(mac.songs.len());
                let reader = Reader::new(stick.top())?;
                let (on_stick, shown) = reader.song(mac.ids[song])?;
                if shown.grid != Some(truth[song]) {
                    return Err(format!("the grid of {} is lost: {shown:?}", mac.songs[song].name));
                }
                let opening = Instant::now();
                let opened = deck_decode::open(&decks_store::music(stick.top(), on_stick));
                let opened = opened.map_err(|problem| format!("a good song can't be opened: {problem}"))?;
                report.first_ms = report.first_ms.max(opening.elapsed().as_secs_f64() * 1e3);
                let rate = opened.track.rate();
                let frames = (on_stick.seconds * f64::from(rate)).round() as u64;
                let beats = Beats::steady(truth[song].bpm, truth[song].first, rate, frames);

                shared.must_sound.store(false, Ordering::Relaxed);
                let off = [Press::Slip(false), Press::Bend(0.0), Press::CueDown, Press::CueUp];
                off.into_iter().for_each(|press| remote.press(press, clock()));
                remote.press(Press::Load(Loaded { track: opened.track.clone(), beats: beats.into() }), clock());
                loads += 1;
                std::thread::sleep(Duration::from_millis(100));
                remote.press(Press::Play, clock());
                let mut status = deck_core::Status::default();
                let starts = look::until(ANSWER, || {
                    status = remote.report(clock()).status;
                    status.track == loads && status.state == deck_core::State::Playing
                });
                if !starts {
                    return Err(format!("the new song doesn't start: {status:?}"));
                }
                // The start rises from silence.
                std::thread::sleep(Duration::from_millis(100));
                shared.song.store(song, Ordering::Relaxed);
                shared.quiet.store(quiet[song], Ordering::Relaxed);
                shared.must_sound.store(true, Ordering::Relaxed);
                count("songs put on the deck");
                opened.wait();
                report.whole_ms = report.whole_ms.max(opening.elapsed().as_secs_f64() * 1e3);

                // The shortest song has 20 seconds. The jumps forward aren't longer than those back.
                let until = Instant::now() + Duration::from_secs_f64(dice.between(2.0, 12.0));
                while Instant::now() < until {
                    std::thread::sleep(Duration::from_secs_f64(dice.between(0.01, 0.8)));
                    match dice.below(12) {
                        0 => remote.press(Press::Tempo(dice.between(-0.16, 0.16)), clock()),
                        1 => remote.press(Press::KeyLock(dice.often(0.7)), clock()),
                        2 => remote.press(Press::LoopBeats(dice.one(&[0.5, 1.0, 2.0, 4.0])), clock()),
                        3 => remote.press(Press::LoopExit, clock()),
                        4 => remote.press(Press::Jump(dice.one(&[-4.0, -1.0, 1.0])), clock()),
                        5 | 6 if stick.is_in() => {
                            let any = dice.below(mac.songs.len());
                            let grid = Grid { first: dice.between(0.0, 0.6), ..truth[any] };
                            let ready = Ready::test_folder(stick.top()).map_err(|problem| problem.0)?;
                            correct(&mut book, &ready, mac.ids[any], grid)?;
                            truth[any] = grid;
                            count("corrections");
                        }
                        7 | 8 => {
                            let (what, file) = &unplayable[dice.below(unplayable.len())];
                            if deck_decode::open(file).is_ok() {
                                return Err(format!("{what} was opened"));
                            }
                            count("files refused");
                        }
                        9 | 10 => {
                            for _ in 0..1 + dice.below(4) {
                                drop(deck_decode::open(&mac.songs[dice.below(mac.songs.len())].file));
                                count("loads given up");
                            }
                        }
                        _ if stick.is_in() => {
                            stick.pull();
                            count("times the stick was pulled out");
                        }
                        _ => {
                            stick.plug();
                            count("times the stick came back");
                        }
                    }
                    report.missing = remote.report(clock()).status.missing;
                }
                if !stick.is_in() {
                    stick.plug();
                    count("times the stick came back");
                }
                let half = usize::from(begin.elapsed().as_secs_f64() > seconds / 2.0);
                report.memory[half] = report.memory[half].max(look::memory_mb().unwrap_or(0.0));
            }
            Ok(())
        };
        let done = evening();
        shared.over.store(true, Ordering::Relaxed);
        done
    });
    report.seconds = begin.elapsed().as_secs_f64();
    let last = remote.report(clock());
    (report.late_blocks, report.slowest) = (last.late_blocks, last.slowest);
    report.missing = last.status.missing;
    for ((song, holes), quiet) in mac.songs.iter().zip(shared.holes).zip(&quiet) {
        let (holes, ms) = (holes.into_inner(), quiet * 1000 / u64::from(RATE));
        report.holes += holes;
        if holes > 0 {
            report.silent.push(format!("{holes} in {}, each longer than {ms} ms", song.name));
        }
    }
    report.sound = (shared.blocks.into_inner() * BLOCK as u64) as f64 / f64::from(RATE);
    report.latest_ms = shared.latest_ns.into_inner() as f64 / 1e6;
    done.map_err(|why| format!("{why}\n{report}"))?;
    if report.latest_ms > LATEST || report.sound < report.seconds - 1.0 {
        return Err(format!("the sound came too late:\n{report}"));
    }
    if report.missing > 0 || report.holes > 0 {
        return Err(format!("the sound had holes:\n{report}"));
    }
    if seconds > 200.0 && report.memory[1] > 1.2 * report.memory[0] + 30.0 {
        return Err(format!("the memory grows:\n{report}"));
    }
    Ok(report)
}
