//! Takes the disk away while the Mac or a player writes on it, in each step of the day.

use crate::Options;
use crate::cuts::{PANIC, catch, fresh};
use crate::day::{Day, Story, World};
use crate::dice::Dice;
use crate::disk::{self, Lab, Loop, Mapped, Mounted};
use crate::judge::{self, Class, Expect, New, Seen};
use crate::ways;
use decks_stick::Ready;
use decks_types::{Library, Song};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum How {
    /// Every read and write fails from now on. The disk is unmounted like that, and comes back later.
    Pulled,
    /// Every read and write fails for a short time, and the same mount goes on.
    Glitch,
    /// Only the writes fail for a short time (`dm-flakey`).
    NoWrites,
}

/// The place of the story on the disk, as it is now.
fn look(story: &Story, stick: &Mounted) -> Seen {
    let last = story.now.library.map(|at| &story.libraries[at]);
    let new = if story.now.next { New::Unknown } else { New::No };
    let expect =
        Expect { last, new, must: &story.now.must, trying: story.now.trying, unfinished: story.now.unfinished };
    judge::look(story.day, story.way, &stick.place, &expect)
}

pub fn pulled(options: &Options) -> bool {
    let (way, format, seed) = (ways::way(options.way()), options.format(), options.number("seed", 1) as u64);
    let repair = options.get("repair") == Some("yes");
    let lab = Lab::new();
    let day = Day::new(seed, &lab.file("music"));
    let image = fresh(&lab, format, "disk");
    let data = Loop::new(&image);
    let sectors = data.sectors();
    let good = format!("0 {sectors} linear {} 0", data.device);
    let error = format!("0 {sectors} error");
    let no_writes = format!("0 {sectors} flakey {} 0 0 3600 1 error_writes", data.device);
    let mapped = Mapped::new("pulled", &[&data], &good);
    let place = lab.place("stick");
    let mount = || Mounted::mapped(&mapped, &place, format);
    let books = lab.file("books");
    let story_of = |world, now: &_, seen: &Seen| Story::new(&day, &*way, world, &books).goes_on(now, seen);

    let mut dice = Dice(seed);
    let mut result: BTreeMap<How, BTreeMap<(Class, String), usize>> = BTreeMap::new();
    // How long each step takes when nobody pulls the stick out.
    let mut usual = Vec::new();
    let (mut longest, mut errors, mut hurt, mut again) = (Duration::ZERO, 0, 0, 0);
    let mut story = Story::new(&day, &*way, World::new(), &books);
    for _ in &day.steps {
        let stick = mount().unwrap();
        let begin = Instant::now();
        story.step(&Ready::test_folder(&stick.place).unwrap()).unwrap();
        usual.push(begin.elapsed());
    }
    // A hang must end the test, not the patience of a person.
    let last = Mutex::new(Instant::now());
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                if last.lock().unwrap().elapsed() > Duration::from_secs(90) {
                    eprintln!("HANGS for more than 90 seconds.");
                    std::process::exit(3);
                }
            }
        });
        let _end = End(&over);
        for round in 0..options.number("rounds", 60) {
            *last.lock().unwrap() = Instant::now();
            if story.now.step == day.steps.len() {
                // The next day on the same stick.
                story.now.step = 0;
            }
            let step = story.now.step;
            // Three ways and an even number of steps, so each step gets each of them on some day.
            let how = [How::Pulled, How::Glitch, How::NoWrites][round % 3];
            let wait = usual[step].mul_f64(dice.below(1100) as f64 / 1000.0);
            let short = Duration::from_millis(5 + dice.below(60) as u64);
            let stick = mount().unwrap();
            let (begin, away) = (Instant::now(), Mutex::new(Vec::new()));
            let done = std::thread::scope(|scope| {
                let (mapped, good, bad) = (&mapped, &good, if how == How::NoWrites { &no_writes } else { &error });
                let away = &away;
                scope.spawn(move || {
                    let now = || away.lock().unwrap().push(begin.elapsed());
                    std::thread::sleep(wait);
                    now();
                    mapped.change(bad);
                    now();
                    if how != How::Pulled {
                        std::thread::sleep(short);
                        now();
                        mapped.change(good);
                        now();
                    }
                });
                // The error comes from `Ready`, and it writes nothing more (S5).
                catch(|| story.step(&Ready::test_folder(&stick.place).map_err(|problem| problem.0)?))
            });
            longest = longest.max(begin.elapsed());
            errors += usize::from(done.is_err());
            drop(stick);
            mapped.again(&good);
            let state = disk::diagnose(&image, format);
            let signs = ["corrupted", "Contains a free cluster", "share clusters", "cluster chain length"];
            hurt += usize::from(signs.iter().any(|sign| state.contains(sign)));

            let at = |time: &Instant| time.saturating_duration_since(begin);
            let said: Vec<String> = story.said.iter().map(|(time, text)| format!("{:?} {text}", at(time))).collect();
            let mut add = |seen: &Seen, when: &str| {
                let mut worst = seen.all().into_iter().max_by_key(|(_, one)| one.0).unwrap();
                let one = worst.1.clone();
                worst.1 = &one;
                let text =
                    if one.0 == Class::Right { "all is there".into() } else { format!("{}: {}", worst.0, one.1) };
                *result.entry(how).or_default().entry((one.0, format!("{when}{text}"))).or_default() += 1;
                if one.0 == Class::Broken {
                    println!("    Round {round}, step {step}, {how:?} after {wait:?}: {when}{text}. It said {done:?}.");
                    println!("      {}", state.replace('\n', "\n      "));
                    println!("      The disk went and came at {:?}. What `fill` said:", away.lock().unwrap());
                    said.iter().for_each(|text| println!("        {text}"));
                    if let Some(library) = &seen.read {
                        let one = |song: &Song| Library { songs: vec![song.clone()], ..Library::default() };
                        let bad = |song: &&Song| judge::music_of(&day, &place, &one(song)).0 != Class::Right;
                        let bad: Vec<_> = library.songs.iter().filter(bad).map(|song| (&song.title, song.id)).collect();
                        println!("      Library {} of {} songs. Wrong: {bad:?}", library.number, library.songs.len());
                    }
                    println!("      {}", disk::kernel().replace('\n', "\n      "));
                }
                one.0 == Class::Broken
            };
            let mut lost = false;
            if let Err(text) = &done
                && text.starts_with(PANIC)
            {
                lost |= add(&Seen::only(Class::Broken, text.clone()), "");
            }
            let mut stick = mount().unwrap();
            let mut seen = look(&story, &stick);
            lost |= add(&seen, "as it is: ");
            if repair {
                drop(stick);
                let text = mapped.repair(format);
                mapped.again(&good);
                stick = mount().unwrap();
                seen = look(&story, &stick);
                if !text.is_empty() {
                    seen = Seen::only(Class::Broken, format!("no repair: {text}"));
                }
                lost |= add(&seen, "after the repair: ");
            }
            // The step again, or what is left of the day. This time nobody pulls the stick out.
            story = story_of(story.world_now(), &story.now, &seen);
            // After a loss too: the next write has to bring everything back from the Mac.
            if story.now.step == step && (!lost || repair && seen.read.is_some()) {
                again += 1;
                let when = if lost { "after a loss, and the same step again: " } else { "after the same step again: " };
                let done = catch(|| story.step(&Ready::test_folder(&stick.place).map_err(|problem| problem.0)?));
                drop(stick);
                stick = mount().unwrap();
                let seen = match done {
                    Ok(()) => look(&story, &stick),
                    Err(text) => Seen::only(Class::Broken, format!("the step can't be done again: {text}")),
                };
                lost |= add(&seen, when);
            }
            drop(stick);
            // After a loss we begin with a new disk, so that one loss isn't counted in each later round.
            if lost {
                mapped.renew(format);
                mapped.again(&good);
                story = Story::new(&day, &*way, World::new(), &books);
            }
        }
    });
    let mode = if repair { "always repaired" } else { "never repaired" };
    let mut fine = true;
    println!("| way, format | how | times | what is there |");
    for (how, all) in &result {
        for ((class, text), count) in all {
            println!("| {}, {}, {mode} | {how:?} | {count} | {class:?}, {text} |", options.way(), format.name());
            // Without a repair before the next write, the disk can spoil files (S4). Then we only count, but not panics.
            fine &= *class < Class::Broken || !repair && !text.contains(PANIC);
        }
    }
    println!("    The usual time of a step: {:?} for the longest.", usual.iter().max());
    println!("    {errors} steps gave an error, {again} steps were done again. The longest took {longest:?}.");
    println!("    {hurt} times the file system itself was damaged when the stick came back.");
    fine || !ways::is_right(options.way())
}

/// Every folder and every file is read once. Errors are expected.
fn read_all(folder: &Path) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match file.file_type() {
            Ok(kind) if kind.is_dir() => read_all(&file.path()),
            _ => drop(std::fs::read(file.path())),
        }
    }
}

/// Nobody writes anything. The disk can't be read for a short time, while all of it is read. Is it still right then?
/// With `mount=ro`, it is mounted only for reading.
pub fn reading(options: &Options) -> bool {
    let (way, format, seed) = (ways::way(options.way()), options.format(), options.number("seed", 1) as u64);
    let closed = options.get("mount") == Some("ro");
    let lab = Lab::new();
    let day = Day::new(seed, &lab.file("music"));
    let image = fresh(&lab, format, "disk");
    let data = Loop::new(&image);
    let good = format!("0 {} linear {} 0", data.sectors(), data.device);
    let error = format!("0 {} error", data.sectors());
    let mapped = Mapped::new("reading", &[&data], &good);
    let place = lab.place("stick");
    let mut story = Story::new(&day, &*way, World::new(), &lab.file("books"));
    // The day up to the step with the most songs.
    let stick = Mounted::mapped(&mapped, &place, format).unwrap();
    (0..8).for_each(|_| story.step(&Ready::test_folder(&stick.place).unwrap()).unwrap());
    drop(stick);
    let (whole, before) = (std::fs::read(&image).unwrap(), disk::lost_folders());

    let (mut dice, rounds) = (Dice(seed), options.number("rounds", 300));
    let (mut changed, mut broken, mut lost, mut missing) = (0, 0, BTreeMap::<String, usize>::new(), 0);
    for _ in 0..rounds {
        let mount = if closed { Mounted::mapped_closed } else { Mounted::mapped };
        let stick = mount(&mapped, &place, format).unwrap();
        let (wait, short) = (Duration::from_micros(dice.below(8000) as u64), Duration::from_millis(5));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(wait);
                mapped.change(&error);
                std::thread::sleep(short);
                mapped.change(&good);
            });
            // Not the large file of the owner: it takes longer than the disk is away.
            read_all(&stick.place.join("DECKS"));
        });
        drop(stick);
        mapped.again(&good);
        let wrong = mapped.repair(format);
        let stick = Mounted::mapped_closed(&mapped, &place, format).unwrap();
        let seen = look(&story, &stick);
        if seen.worst() == Class::Broken {
            let names = &story.libraries[story.now.library.unwrap()].songs;
            broken += 1;
            missing += names.iter().filter(|song| !decks_store::music(&place, song).exists()).count();
            let texts = seen.all().into_iter().filter(|(_, one)| one.0 == Class::Broken);
            texts.for_each(|(what, one)| *lost.entry(format!("{what}: {}", one.1)).or_default() += 1);
        }
        drop(stick);
        // A clean mount and a repair of a clean disk change only the sign that it is in use.
        let after = std::fs::read(&image).unwrap();
        changed += usize::from(!wrong.is_empty() || after[1 << 20..] != whole[1 << 20..]);
        if after != whole {
            // The next round begins with the same disk. Written through the device, so that Linux knows it.
            std::fs::write(mapped.device(), &whole).unwrap();
            mapped.again(&good);
        }
    }
    let mode = if closed { "only for reading" } else { "for writing" };
    println!("| {}, mounted {mode}, and only read | {rounds} rounds | {broken} lost something |", format.name());
    println!("    {} times Linux took a folder for damaged.", disk::lost_folders().saturating_sub(before));
    println!(
        "    {changed} disks were changed after the first MB. {missing} music files are gone in all of them together."
    );
    lost.iter().for_each(|(text, count)| println!("    {count} times: {text}"));
    println!("      {}", disk::kernel().replace('\n', "\n      "));
    // This says something about Linux, and nothing about us.
    true
}

/// Says that something is over when it goes away.
struct End<'a>(&'a AtomicBool);

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}
