//! Takes the disk away while one thread searches and another one reads and publishes.

use crate::Options;
use crate::dice::Dice;
use crate::disk::{self, Lab, Loop, Mapped, Mounted, SIZE};
use crate::judge::{self, Class};
use crate::ways::{self, Way};
use crate::work::{Expect, correction};
use library_store::search::Memory;
use library_store::{Ask, Problem, Search, made_up};
use library_types::Library;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum How {
    /// Every read and write fails. The disk is unmounted like that, and comes back later.
    Pulled,
    /// Every read and write fails for a short time, and the same mount goes on.
    Glitch,
    /// Only the writes fail for a short time (`dm-flakey`).
    NoWrites,
}

/// What was promised so far. Each library has its own number, and so has each correction.
#[derive(Default)]
struct Promise {
    library: Option<u64>,
    /// Those that were tried after it, and gave an error.
    tried: Vec<u64>,
    must: Vec<u64>,
    may: Vec<u64>,
    /// The disk was already going away when the last library got its `Ok`.
    late: bool,
    /// What went wrong, in the words of the owner's message.
    problems: BTreeMap<String, usize>,
    /// Everything that was done, in short.
    events: Vec<String>,
    next: u64,
}

struct Player<'a> {
    way: &'a Way,
    bases: Vec<Library>,
    stick: &'a Path,
    /// The disk is going away, or it is gone.
    going: AtomicBool,
    /// After the first error, nothing more is written until the stick was out and in again.
    careful: bool,
    promise: Mutex<Promise>,
}

impl Player<'_> {
    fn library(&self, number: u64) -> Library {
        Library { number, ..self.bases[number as usize % self.bases.len()].clone() }
    }

    fn note(promise: &mut Promise, what: &str, problem: &Problem) {
        // Numbers of one try would make every text another one.
        *promise.problems.entry(format!("{what}: {problem:?}")).or_default() += 1;
    }

    /// Publishes one library, adds one correction and reads all of it. True when all three said `Ok`.
    fn turn(&self) -> bool {
        let mut now = self.promise.lock().unwrap();
        now.next += 1;
        let number = now.next;
        let published = self.way.shelf.publish(self.stick, &self.library(number));
        let gone = if self.going.load(SeqCst) { ", disk away" } else { "" };
        let short = |problem: Option<&Problem>| problem.map_or("Ok".into(), |problem| format!("{problem:?}"));
        now.events.push(format!("publish {number}: {}{gone}", short(published.as_ref().err())));
        match &published {
            Ok(()) => (now.library, now.tried, now.late) = (Some(number), Vec::new(), self.going.load(SeqCst)),
            Err(problem) => {
                now.tried.push(number);
                Player::note(&mut now, "publish", problem);
            }
        }
        if self.careful && published.is_err() {
            return false;
        }
        let added = self.way.notes.add(self.stick, &correction(number, 1));
        now.events.push(format!("add {number}: {}{gone}", short(added.as_ref().err())));
        match &added {
            Ok(()) => now.must.push(number),
            Err(problem) => {
                now.may.push(number);
                Player::note(&mut now, "add", problem);
            }
        }
        let read = self.way.shelf.read(self.stick);
        if let Err(problem) = &read {
            Player::note(&mut now, "read", problem);
        }
        let notes = self.way.notes.read(self.stick);
        if let Err(problem) = &notes {
            Player::note(&mut now, "read corrections", problem);
        }
        published.is_ok() && added.is_ok() && read.is_ok() && notes.is_ok()
    }

    /// Looks at the stick, and says what is wrong.
    fn check(&self, stick: &Path) -> (Class, String) {
        let now = self.promise.lock().unwrap();
        let numbers: Vec<u64> = now.library.into_iter().chain(now.tried.iter().copied()).collect();
        let libraries: Vec<Library> = numbers.iter().map(|number| self.library(*number)).collect();
        let all = |numbers: &[u64]| numbers.iter().map(|number| correction(*number, 1)).collect();
        let read = judge::look(
            self.way,
            stick,
            &Expect { last: Some(0), must: all(&now.must), may: all(&now.may), ..Expect::default() },
            &libraries,
        );
        // A library that gave an error can be there or not. Both are right.
        let library = match read.which {
            Some(_) => (Class::Right, String::new()),
            None => read.library,
        };
        let mut worst = if library.0 >= read.corrections.0 { library } else { read.corrections };
        if worst.0 == Class::Broken {
            let got = match self.way.shelf.read(stick) {
                Ok(read) => {
                    let whole = read.library == self.library(read.library.number);
                    if whole && now.library.is_some_and(|promised| read.library.number < promised) {
                        let told = if read.older { "and it says so" } else { "without a word" };
                        worst.1 = format!("the promised library is gone. An older one is given, {told}");
                    }
                    format!("gives {}, older {}, whole {whole}", read.library.number, read.older)
                }
                Err(problem) => format!("{problem:?}"),
            };
            let (first, last) = (now.tried.first(), now.tried.last());
            println!(
                "    {}: promised {:?} (while the disk went away: {}), then tried {first:?} to {last:?}. It {got}.",
                worst.1, now.library, now.late
            );
            for (name, content) in files(stick) {
                match content {
                    // The copies have their turn in the bytes 8 to 15, and ours then begin with the number.
                    Ok(content) => {
                        let number = |at: usize| Some(u64::from_le_bytes(content.get(at..at + 8)?.try_into().ok()?));
                        println!("      {name}: {} bytes, {:?}, {:?}", content.len(), number(8), number(64));
                    }
                    Err(err) => println!("      {name}: {err}"),
                }
            }
            now.events.iter().rev().take(14).rev().for_each(|event| println!("      {event}"));
        }
        worst
    }
}

fn files(stick: &Path) -> Vec<(String, std::io::Result<Vec<u8>>)> {
    let Ok(folder) = std::fs::read_dir(stick.join("DECKS")) else { return Vec::new() };
    let mut all: Vec<_> = folder
        .flatten()
        .filter(|file| !file.file_name().to_string_lossy().contains(".C"))
        .map(|file| (file.file_name().to_string_lossy().into_owned(), std::fs::read(file.path())))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// Searches without a break, and gives the longest time for one search.
fn search(memory: &Memory, right: &library_store::Hits, ask: &Ask, stop: &AtomicBool, count: &AtomicUsize) -> Duration {
    let mut longest = Duration::ZERO;
    while !stop.load(SeqCst) {
        let start = Instant::now();
        assert_eq!(memory.find(ask).as_ref(), Ok(right), "the search gave something else");
        longest = longest.max(start.elapsed());
        count.fetch_add(1, SeqCst);
    }
    longest
}

/// Says that something is over when it goes away.
struct End<'a>(&'a AtomicBool);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}

pub fn pulled(options: &Options) -> bool {
    let (way, format, seed) = (ways::way(options.way()), options.format(), options.number("seed", 1) as u64);
    let lab = Lab::new();
    let image = lab.file("disk");
    disk::empty(&image, SIZE);
    disk::format(&image, format);
    let data = Loop::new(&image);
    let sectors = data.sectors();
    let good = format!("0 {sectors} linear {} 0", data.device);
    let mapped = Mapped::new("pulled", &[&data], &good);
    let place = lab.place("stick");

    let songs = options.number("songs", 300);
    let bases: Vec<Library> = (0..4).map(|i| made_up::library(seed + i, songs * (1 + i as usize))).collect();
    let memory = Memory::new(&bases[3], &bases[3].shown(&[])).unwrap();
    let ask = Ask { words: "a".into(), limit: 50, ..Ask::default() };
    let right = memory.find(&ask).unwrap();
    let careful = options.get("careful") == Some("yes");
    // Each time that the stick comes back, it is repaired before anything is written.
    let always = options.get("repair") == Some("yes");
    let player =
        Player { way: &way, bases, stick: &place, going: AtomicBool::new(false), careful, promise: Mutex::default() };

    let mut dice = Dice(seed);
    let mode = if careful { "stops at the first error" } else { "tries again and again" };
    let mode = if always { format!("{mode}, always repaired") } else { mode.into() };
    let mut hurt = 0;
    let mut result: BTreeMap<How, BTreeMap<(Class, String), usize>> = BTreeMap::new();
    let (mut longest_turn, mut longest_search, mut never_again) = (Duration::ZERO, Duration::ZERO, 0);
    let mut stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
    assert!(player.turn(), "The first turn must work: {:?}", player.promise.lock().unwrap().problems);
    // A hang must end the test, not the patience of a person.
    let last = Mutex::new(Instant::now());
    let over = AtomicBool::new(false);
    let good_end = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                if last.lock().unwrap().elapsed() > Duration::from_secs(90) {
                    eprintln!("HANGS for more than 90 seconds.");
                    std::process::exit(3);
                }
            }
        });
        // Also when something here panics: the watcher must end, or nobody would see why.
        let _end = End(&over);
        for round in 0..options.number("rounds", 60) {
            *last.lock().unwrap() = Instant::now();
            let how = [How::Pulled, How::Glitch, How::NoWrites][round % 3];
            let bad = match how {
                How::NoWrites => format!("0 {sectors} flakey {} 0 0 3600 1 error_writes", data.device),
                _ => format!("0 {sectors} error"),
            };
            let (stop, away, searched) = (AtomicBool::new(false), AtomicBool::new(false), AtomicUsize::new(0));
            let (turns, searches) = std::thread::scope(|scope| {
                let searching = scope.spawn(|| search(&memory, &right, &ask, &stop, &searched));
                let working = scope.spawn(|| {
                    let (mut longest, mut failed) = (Duration::ZERO, 0);
                    // It goes on until something has failed twice, so that it also works with a stick that is gone.
                    while !stop.load(SeqCst) && failed < 2 {
                        let start = Instant::now();
                        let fine = player.turn();
                        if careful && !fine {
                            break;
                        }
                        longest = longest.max(start.elapsed());
                        failed += usize::from(!fine && away.load(SeqCst));
                    }
                    longest
                });
                let _end = End(&stop);
                std::thread::sleep(Duration::from_micros(dice.below(60_000) as u64));
                player.going.store(true, SeqCst);
                mapped.change(&bad);
                away.store(true, SeqCst);
                let before = searched.load(SeqCst);
                std::thread::sleep(Duration::from_millis(100));
                assert!(searched.load(SeqCst) > before, "the search stopped with the stick");
                stop.store(true, SeqCst);
                (working.join(), searching.join())
            });
            let mut add = |what: (Class, String)| *result.entry(how).or_default().entry(what).or_default() += 1;
            match (turns, searches) {
                (Ok(turn), Ok(search)) => {
                    longest_turn = longest_turn.max(turn);
                    longest_search = longest_search.max(search);
                }
                (Err(cause), _) | (_, Err(cause)) => {
                    add((Class::Broken, format!("panic: {}", judge::panic_text(&*cause))));
                    return false;
                }
            }
            if how == How::Pulled {
                drop(stick.take());
                player.going.store(false, SeqCst);
            } else {
                mapped.change(&good);
                player.going.store(false, SeqCst);
                // The same mount goes on, and we see whether it can write again.
                let again = careful || (0..3).any(|_| player.turn());
                never_again += usize::from(!again);
                drop(stick.take());
            }
            player.promise.lock().unwrap().events.push(format!("round {round}, {how:?}, out"));
            mapped.again(&good);
            let state = disk::diagnose(&image, format);
            let signs = ["corrupted", "Contains a free cluster", "share clusters", "cluster chain length"];
            hurt += usize::from(signs.iter().any(|sign| state.contains(sign)));
            // What the disk itself has, seen by a new mount.
            stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
            let seen = player.check(&place);
            let mut bad = seen.0 == Class::Broken;
            if bad {
                println!("    Round {round}, {how:?}. {}", state.replace('\n', "\n      "));
            }
            add(seen);
            // Can it be used again, as it is or after a repair?
            if always || !player.turn() {
                drop(stick.take());
                let text = mapped.repair(format);
                mapped.again(&good);
                player.promise.lock().unwrap().events.push("repaired".into());
                stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
                let after = player.check(&place);
                bad |= after.0 == Class::Broken;
                let works = player.turn();
                bad |= !works;
                add(match (after.0, works) {
                    (Class::Broken, _) => (Class::Broken, format!("after a repair: {}", after.1)),
                    (_, true) if always => (after.0, format!("after the repair. {}", after.1)),
                    (_, true) => (Class::Shown, "can only be written after a repair".into()),
                    (_, false) => (Class::Shown, format!("can't be written, even after a repair: {text}")),
                });
            }
            // After a loss we begin to count again, so that one loss isn't counted in each later round.
            if bad {
                drop(stick.take());
                mapped.renew(format);
                mapped.again(&good);
                stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
                let mut now = player.promise.lock().unwrap();
                (now.library, now.tried, now.must, now.may) = (None, vec![], vec![], vec![]);
                drop(now);
                player.turn();
            }
        }
        true
    });
    drop(stick);
    let mut fine = good_end;
    for (how, all) in &result {
        for ((class, text), count) in all {
            println!("| {}, {}, {mode} | {how:?} | {count} | {class:?} {text} |", options.way(), format.name());
            // Without a repair before the next write, the disk can spoil files (rule 27a). Then we only count.
            fine &= *class < Class::Broken || !always;
        }
    }
    println!(
        "    Longest: {longest_turn:?} for a turn, {longest_search:?} for a search. \
         {never_again} times the same mount couldn't write any more."
    );
    println!("    {hurt} times the file system itself was damaged when the stick came back.");
    for (text, count) in &player.promise.lock().unwrap().problems {
        println!("    {count} times: {text}");
    }
    good_end && (fine || options.way() != "own-copies")
}
