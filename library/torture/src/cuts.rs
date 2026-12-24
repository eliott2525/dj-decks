//! Power cuts: a day is recorded once, with each single write of the disk. Then the disk is built as it was at many
//! moments of it, read, repaired with `decks-stick`, read again, and used until the end of the day.

use crate::Options;
use crate::day::{Day, Promise, Story, World};
use crate::dice::Dice;
use crate::disk::{self, Format, Lab, Loop, Mapped, Mounted, SIZE};
use crate::judge::{self, CLASSES, Class, Expect, New, Seen};
use crate::log::{self, Disk, Entry, SECTOR};
use crate::ways::{self, BAD, Way};
use decks_stick::{Ready, Stick};
use decks_store::Problem;
use decks_types::{AudioId, Library};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Files of the owner. Nothing may ever change them. The large one leaves about 16 MB, so that the stick gets too full.
const PHOTO: &str = "Holiday/PHOTO.JPG";
const LARGE: &str = "Holiday/FILM.MOV";
const LARGE_SIZE: u64 = SIZE - (18 << 20);

fn photo() -> Vec<u8> {
    let mut dice = Dice(7);
    (0..40_000).flat_map(|_| dice.next().to_le_bytes()).collect()
}

/// A disk with a file system and the files of the owner.
pub fn fresh(lab: &Lab, format: Format, name: &str) -> PathBuf {
    let image = lab.file(name);
    disk::empty(&image, SIZE);
    disk::format(&image, format);
    let stick = Mounted::image(&image, &lab.place("fresh"), format, false).unwrap();
    fs::create_dir(stick.place.join("Holiday")).unwrap();
    fs::write(stick.place.join(PHOTO), photo()).unwrap();
    // Zeros only, so that it takes no room in the memory of the test.
    let mut large = fs::File::create(stick.place.join(LARGE)).unwrap();
    std::io::copy(&mut std::io::Read::take(std::io::repeat(0), LARGE_SIZE), &mut large).unwrap();
    drop(large);
    drop(stick);
    image
}

/// Where a day goes on after a power cut.
#[derive(Clone)]
struct Start {
    world: World,
    promise: Promise,
    /// What was on the stick. `None` for a new one.
    seen: Option<Seen>,
}

impl Start {
    fn new_day() -> Start {
        Start { world: World::new(), promise: Promise::default(), seen: None }
    }

    fn story<'a>(&self, day: &'a Day, way: &'a dyn Way, books: &Path) -> Story<'a> {
        let story = Story::new(day, way, self.world.clone(), books);
        if let Some(seen) = &self.seen { story.goes_on(&self.promise, seen) } else { story }
    }
}

/// What was written to a disk, and what was there before.
struct Record {
    start: Disk,
    entries: Vec<Entry>,
    /// What was promised before the first entry, and with each mark after it.
    before: Promise,
    promises: Vec<Promise>,
    libraries: Vec<Library>,
    /// The Mac and the players before each step from `first` on, and at the end.
    worlds: Vec<World>,
    first: usize,
}

/// Does the rest of the day, and records each write of the disk. Before each step, the stick is taken off, repaired and
/// mounted again, and these writes are recorded too. Gives a text when a step doesn't work.
fn record(lab: &Lab, name: &str, way: &dyn Way, format: Format, day: &Day, start: Start) -> Result<Record, String> {
    let (image, notes) = (lab.file(name), lab.file(&format!("{name}.log")));
    let disk = Disk::load(&image).unwrap();
    disk::empty(&notes, 1 << 30);
    let (before, promises, libraries, worlds, first);
    {
        let (data, notes) = (Loop::new(&image), Loop::new(&notes));
        let table = format!("0 {} log-writes {} {}", data.sectors(), data.device, notes.device);
        let mapped = Mapped::new(name, &[&data, &notes], &table);
        let place = lab.place(&format!("{name}-mounted"));
        let mark = |number: usize| mapped.mark(&number.to_string());
        let mut story = start.story(day, way, &lab.file("record-books")).marked(&mark);
        (before, first) = (story.now.clone(), story.now.step);
        let mut all = vec![story.world.clone()];
        let mut stick = None;
        while story.now.step < day.steps.len() {
            drop(stick.take());
            let wrong = mapped.repair(format);
            if !wrong.is_empty() {
                return Err(wrong);
            }
            let stick = stick.insert(Mounted::mapped(&mapped, &place, format).unwrap());
            let ready = Ready::test_folder(&stick.place).unwrap();
            let step = &day.steps[story.now.step];
            story.step(&ready).map_err(|text| format!("{step:?}: {text}"))?;
            all.push(story.world.clone());
        }
        (promises, libraries, worlds) = (story.promises, story.libraries, all);
    }
    let entries = log::read(&notes).unwrap();
    fs::remove_file(notes).unwrap();
    Ok(Record { start: disk, entries, before, promises, libraries, worlds, first })
}

/// What is left of one write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    All,
    /// Only this many sectors from its beginning.
    First(usize),
    /// Each sector by itself, or not.
    Some(u64),
}

/// One disk to try: everything before `from`, and these parts of what came after it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Moment {
    from: usize,
    parts: Vec<(usize, Part)>,
    /// The place in the list of promises of the last one that was given.
    promise: Option<usize>,
    kind: &'static str,
}

impl Record {
    /// The last promise before this entry.
    fn promise_at(&self, end: usize) -> Option<usize> {
        let marks = self.entries[..end].iter().rev();
        marks.filter_map(|entry| if let Entry::Mark(text) = entry { text.parse().ok() } else { None }).next()
    }

    fn sectors(&self, at: usize) -> usize {
        if let Entry::Write { data, .. } = &self.entries[at] { data.len() / SECTOR } else { 0 }
    }

    fn forced(&self, at: usize) -> bool {
        matches!(self.entries[at], Entry::Write { forced: true, .. })
    }

    /// The first place of each stretch between two flushes, and the end.
    fn stretches(&self) -> Vec<usize> {
        let mut all = vec![0];
        all.extend(self.entries.iter().enumerate().filter(|(_, e)| **e == Entry::Flush).map(|(at, _)| at + 1));
        all.push(self.entries.len());
        all.dedup();
        all
    }

    fn moment(&self, from: usize, end: usize, parts: Vec<(usize, Part)>, kind: &'static str) -> Moment {
        Moment { from, parts, promise: self.promise_at(end), kind }
    }

    fn promise(&self, moment: &Moment) -> &Promise {
        moment.promise.map_or(&self.before, |at| &self.promises[at])
    }

    fn expect<'a>(&'a self, promise: &'a Promise) -> Expect<'a> {
        let last = promise.library.map(|at| &self.libraries[at]);
        let next = &self.libraries.get(promise.library.map_or(0, |at| at + 1));
        let new = match next {
            Some(library) if promise.next => New::This(library),
            _ => New::No,
        };
        Expect { last, new, must: &promise.must, trying: promise.trying, unfinished: promise.unfinished }
    }

    /// The Mac and the players at this moment. A player has saved its count before it writes on the stick.
    fn world(&self, promise: &Promise) -> World {
        let at = promise.step - self.first;
        let before = &self.worlds[at];
        if promise.doing { before.with_books_of(&self.worlds[at + 1]) } else { before.clone() }
    }

    /// The writes from `from` up to `end`, some of them missing, and one torn.
    fn random(&self, dice: &mut Dice, from: usize, end: usize) -> (Vec<(usize, Part)>, &'static str) {
        let part = [0.2, 0.5, 0.8, 0.95][dice.below(4)];
        let crumbs = dice.chance(0.25);
        let mut parts = Vec::new();
        for at in (from..end).filter(|at| self.sectors(*at) > 0) {
            if self.forced(at) {
                parts.push((at, Part::All));
            } else if crumbs {
                parts.push((at, Part::Some(dice.next())));
            } else if dice.chance(part) {
                parts.push((at, Part::All));
            }
        }
        if !crumbs && !parts.is_empty() && dice.chance(0.5) {
            let torn = dice.below(parts.len());
            let (at, sectors) = (parts[torn].0, self.sectors(parts[torn].0));
            if sectors > 1 && !self.forced(at) {
                parts[torn].1 = Part::First(1 + dice.below(sectors - 1));
            }
        }
        (parts, if crumbs { "single sectors" } else { "some missing" })
    }

    /// The moments to try: after each write in order, each write torn, and then this many random ones.
    fn moments(&self, dice: &mut Dice, more: usize) -> Vec<Moment> {
        let mut all = Vec::new();
        let stretches = self.stretches();
        for pair in stretches.windows(2) {
            let mut parts = Vec::new();
            for at in pair[0]..pair[1] {
                match &self.entries[at] {
                    Entry::Flush => {}
                    Entry::Mark(_) => all.push(self.moment(pair[0], at + 1, parts.clone(), "in order")),
                    Entry::Write { .. } => {
                        if self.sectors(at) > 1 {
                            let mut torn = parts.clone();
                            torn.push((at, Part::First(1 + dice.below(self.sectors(at) - 1))));
                            all.push(self.moment(pair[0], at + 1, torn, "in order, torn"));
                        }
                        parts.push((at, Part::All));
                        all.push(self.moment(pair[0], at + 1, parts.clone(), "in order"));
                    }
                }
            }
        }
        let busy: Vec<&[usize]> =
            stretches.windows(2).filter(|pair| (pair[0]..pair[1]).any(|at| self.sectors(at) > 0)).collect();
        let mut seen: HashSet<Moment> = all.iter().cloned().map(|one| Moment { kind: "", ..one }).collect();
        let count = all.len() + more;
        for _ in 0..more * 4 {
            if all.len() >= count {
                break;
            }
            let pair = busy[dice.below(busy.len())];
            let end = if dice.chance(0.5) { pair[1] } else { pair[0] + 1 + dice.below(pair[1] - pair[0]) };
            let (parts, kind) = self.random(dice, pair[0], end);
            let one = self.moment(pair[0], end, parts, kind);
            if seen.insert(Moment { kind: "", ..one.clone() }) {
                all.push(one);
            }
        }
        all
    }

    /// Moments on a stick that ignores flushes: something is missing from the last `back` stretches.
    fn lies(&self, dice: &mut Dice, back: usize, count: usize) -> Vec<Moment> {
        let promised: Vec<usize> =
            (0..self.entries.len()).filter(|at| matches!(&self.entries[*at], Entry::Mark(_))).collect();
        let stretches = self.stretches();
        let mut all = Vec::new();
        for _ in 0..count {
            // Half of them are at the moment when something was just promised.
            let end = if dice.chance(0.5) {
                promised[dice.below(promised.len())] + 1
            } else {
                1 + dice.below(self.entries.len())
            };
            let place = stretches.partition_point(|start| *start < end);
            let from = stretches[place.saturating_sub(1 + back)];
            if dice.chance(0.5) {
                // Everything after one moment is gone.
                let last = from + dice.below(end - from);
                let parts = (from..last).filter(|at| self.sectors(*at) > 0).map(|at| (at, Part::All)).collect();
                all.push(self.moment(from, end, parts, "the last ones are gone"));
            } else {
                let (parts, _) = self.random(dice, from, end);
                all.push(self.moment(from, end, parts, "any are gone"));
            }
        }
        all
    }

    /// The disks at the beginning of each stretch.
    fn starts(&self) -> BTreeMap<usize, Disk> {
        let (mut disk, mut all) = (self.start.clone(), BTreeMap::new());
        let stretches = self.stretches();
        for (at, entry) in self.entries.iter().enumerate() {
            if stretches.binary_search(&at).is_ok() {
                all.insert(at, disk.clone());
            }
            if let Entry::Write { at, data, .. } = entry {
                disk.write(*at, data);
            }
        }
        all.insert(self.entries.len(), disk);
        all
    }

    fn build(&self, starts: &BTreeMap<usize, Disk>, moment: &Moment) -> Disk {
        let mut disk = starts[&moment.from].clone();
        for (at, part) in &moment.parts {
            let Entry::Write { at: sector, data, .. } = &self.entries[*at] else { continue };
            match part {
                Part::All => disk.write(*sector, data),
                Part::First(sectors) => disk.write(*sector, &data[..sectors * SECTOR]),
                Part::Some(seed) => {
                    let mut dice = Dice(*seed);
                    for (i, piece) in data.chunks(SECTOR).enumerate() {
                        if dice.chance(0.5) {
                            disk.write(sector + i as u64, piece);
                        }
                    }
                }
            }
        }
        disk
    }
}

/// What was seen after one power cut. The four places are: as it is, after the repair, at the end of the day when nobody
/// repaired it, and at the end of the day with a repair before each step.
type Tried = [Seen; 4];
const PHASES: [&str; 4] =
    ["as it is", "after the repair", "end of the day, never repaired", "end of the day, repaired"];
/// S4 forbids this one, because the disk can spoil files then. It is only counted, but nothing may panic.
const NOT_ALLOWED: usize = 2;
pub const PANIC: &str = "panic: ";

struct Trial<'a> {
    way: &'a dyn Way,
    format: Format,
    day: &'a Day,
    /// Go on until the end of the day, or only look.
    on: bool,
    /// Disks on which the repair left files at the top of the stick, and the most bytes of these on one disk.
    rests: AtomicUsize,
    /// Errors in a step on a repaired stick, after which one more repair and the same step were tried.
    errors: Mutex<Vec<String>>,
    most: AtomicU64,
}

fn broken(text: String) -> Seen {
    Seen::only(Class::Broken, text)
}

/// It gave an error, so nobody was told something wrong. But the stick can't be used like this.
fn stuck(mut seen: Seen, text: String) -> Seen {
    if seen.worst() < Class::Broken {
        seen.library = (Class::Shown, text);
    } else {
        let all = [&mut seen.library, &mut seen.music, &mut seen.corrections];
        all.into_iter().filter(|one| one.0 == Class::Broken).for_each(|one| one.1 += &format!(", after {text}"));
    }
    seen
}

/// Cuts what differs from one disk to the next, so that the same trouble is counted together.
fn short(text: &str) -> String {
    text.split(". The repair program said").next().unwrap_or(text).chars().take(160).collect()
}

impl Trial<'_> {
    /// Tries one disk in all ways.
    fn cut(&self, lab: &Lab, disk: &Disk, record: &Record, moment: &Moment) -> Tried {
        let (image, promise) = (lab.file("moment.img"), record.promise(moment));
        let expect = record.expect(promise);
        disk.save(&image).unwrap();
        let first = self.look(lab, &image, &expect);
        let world = record.world(promise);
        let unrepaired =
            if self.on { self.never_repaired(lab, &image, promise, &world, &first) } else { first.clone() };

        disk.save(&image).unwrap();
        let (repaired, end) = self.repaired(lab, &image, &expect, promise, &world);
        [first, repaired, unrepaired, end]
    }

    /// Reads a disk that can't be written to.
    fn look(&self, lab: &Lab, image: &Path, expect: &Expect) -> Seen {
        match Mounted::image(image, &lab.place("moment"), self.format, true) {
            Ok(stick) => {
                let mut seen = judge::look(self.day, self.way, &stick.place, expect);
                let large = fs::metadata(stick.place.join(LARGE)).map(|about| about.len()).ok();
                if fs::read(stick.place.join(PHOTO)).ok() != Some(photo()) || large != Some(LARGE_SIZE) {
                    seen.music = (Class::Broken, "a file of the owner has changed".into());
                }
                seen
            }
            Err(text) => broken(format!("can't be mounted: {}", short(&text))),
        }
    }

    /// The story from here on, and what is on the disk now.
    fn story(&self, lab: &Lab, promise: &Promise, world: &World, seen: &Seen) -> Story<'_> {
        let start = Start { world: world.clone(), promise: promise.clone(), seen: Some(seen.clone()) };
        start.story(self.day, self.way, &lab.file("books"))
    }

    /// The end of the day, or the point where it broke off with an error.
    fn end(&self, lab: &Lab, image: &Path, story: &Story, done: Result<(), String>) -> Seen {
        let last = story.now.library.map(|at| &story.libraries[at]);
        let new = if story.now.next { New::Unknown } else { New::No };
        let seen = self.look(
            lab,
            image,
            &Expect { last, new, must: &story.now.must, trying: story.now.trying, unfinished: story.now.unfinished },
        );
        match done {
            Ok(()) => seen,
            Err(text) if text.starts_with(PANIC) => broken(text),
            Err(text) => stuck(seen, format!("can't go on: {}", short(&text))),
        }
    }

    fn never_repaired(&self, lab: &Lab, image: &Path, promise: &Promise, world: &World, seen: &Seen) -> Seen {
        let mut story = self.story(lab, promise, world, seen);
        let done = catch(|| {
            while story.now.step < self.day.steps.len() {
                let stick = Mounted::image(image, &lab.place("moment"), self.format, false)?;
                story.step(&Ready::test_folder(&stick.place).map_err(|problem| problem.0)?)?;
            }
            Ok(())
        });
        self.end(lab, image, &story, done)
    }

    /// As the program does it: `decks-stick` repairs the stick before each step. And after each `fill`, all of it is
    /// read again (S7).
    fn repaired(&self, lab: &Lab, image: &Path, expect: &Expect, promise: &Promise, world: &World) -> (Seen, Seen) {
        let place = lab.place("moment");
        let ready = || -> Result<Ready, String> {
            Stick::test_image(&place).and_then(Stick::make_ready).map_err(|problem| problem.0)
        };
        let first = catch(|| {
            let _stick = Mounted::image(image, &place, self.format, false)?;
            ready().map(drop)
        });
        let mut now = self.look(lab, image, expect);
        if let Err(text) = first {
            now =
                if text.starts_with(PANIC) { broken(text) } else { stuck(now, format!("no repair: {}", short(&text))) };
            return (now.clone(), now);
        }
        if !self.on {
            return (now.clone(), now);
        }
        let go = |story: &mut Story| {
            let stick = Mounted::image(image, &place, self.format, false)?;
            self.count_rests(&stick.place);
            while story.now.step < self.day.steps.len() {
                let ready = ready()?;
                let is_fill = matches!(self.day.steps[story.now.step], crate::day::Step::Fill { .. });
                story.step(&ready)?;
                let ready = ready.again().map_err(|problem| problem.0)?;
                if is_fill {
                    let stop = Default::default();
                    let checked = decks_store::check(ready.top(), true, &stop, &mut |_, _| {});
                    let checked = checked.map_err(|problem: Problem| format!("check: {problem:?}"))?;
                    if !checked.is_good() {
                        return Err(format!("check finds {:?} and {:?}", checked.music, checked.waves));
                    }
                }
            }
            Ok(())
        };
        let mut story = self.story(lab, promise, world, &now);
        let mut done = catch(|| go(&mut story));
        if let Err(text) = &done
            && !text.starts_with(PANIC)
        {
            // S5: after an error, the stick is repaired once more, and the owner does the step again.
            let seen = self.end(lab, image, &story, Ok(()));
            if seen.worst() < Class::Broken {
                self.errors.lock().unwrap().push(short(text));
                story = self.story(lab, &story.now, &story.world_now(), &seen);
                done = catch(|| go(&mut story));
            }
        }
        let end = self.end(lab, image, &story, done);
        (now, end)
    }

    fn count_rests(&self, top: &Path) {
        let Ok(all) = fs::read_dir(top) else { return };
        let rests = all.flatten().filter(|file| file.file_name().to_string_lossy().to_uppercase().starts_with("FSCK"));
        let bytes: Vec<u64> = rests.map(|file| file.metadata().map_or(0, |about| about.len())).collect();
        if !bytes.is_empty() {
            self.rests.fetch_add(1, Ordering::Relaxed);
            self.most.fetch_max(bytes.iter().sum(), Ordering::Relaxed);
        }
    }

    /// Tries one moment again, and prints everything that could explain it.
    fn explain(&self, at: usize, record: &Record, starts: &BTreeMap<usize, Disk>, moment: &Moment) {
        let (lab, disk) = (Lab::new(), record.build(starts, moment));
        let image = lab.file("moment.img");
        disk.save(&image).unwrap();
        println!("    Moment {at}: {}. The last entries before it", self.name(record, moment));
        let end = moment.parts.last().map_or(moment.from, |(at, _)| at + 1);
        for (at, entry) in record.entries[..end].iter().enumerate().skip(end.saturating_sub(14)) {
            let part = moment.parts.iter().find(|(one, _)| *one == at).map(|(_, part)| part);
            let text = match entry {
                Entry::Write { at, data, forced } => {
                    let left = if part.is_none() && moment.from <= *at as usize { "" } else { " " };
                    format!("write {} sectors at {at}, forced {forced}, left: {part:?}{left}", data.len() / 512)
                }
                other => format!("{other:?}"),
            };
            println!("      {at}: {text}");
        }
        println!("      {}", disk::diagnose(&image, self.format).replace('\n', "\n      "));
        for (phase, seen) in PHASES.iter().zip(self.cut(&lab, &disk, record, moment)) {
            println!("      {phase}: {:?}", seen.all());
        }
        println!("      {}", disk::kernel().replace('\n', "\n      "));
    }

    /// What was going on at this moment.
    fn name(&self, record: &Record, moment: &Moment) -> String {
        let promise = record.promise(moment);
        let step = self.day.steps.get(promise.step).map(|step| format!("{step:?}")).unwrap_or_default();
        let during = if promise.doing { "during" } else { "before" };
        format!("{}, {during} step {}: {step}", moment.kind, promise.step)
    }
}

/// Does this, and turns a panic into a text.
pub fn catch(work: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let work = RefCell::new(Some(work));
    catch_unwind(AssertUnwindSafe(|| work.take().map_or(Ok(()), |work| work())))
        .unwrap_or_else(|cause| Err(format!("{PANIC}{}", judge::panic_text(&*cause))))
}

/// Runs `work` for each of them, on all processors. Stops everything when one takes more than three minutes.
fn parallel<T: Sync, R: Send>(all: &[T], work: impl Fn(&Lab, &T) -> R + Sync) -> Vec<R> {
    let (next, results) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let count = std::thread::available_parallelism().map_or(1, |n| n.get());
    let busy: Vec<Mutex<Option<(usize, Instant)>>> = (0..count).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for mine in &busy {
            let (next, results, work) = (&next, &results, &work);
            scope.spawn(move || {
                let lab = Lab::new();
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(one) = all.get(at) else { break };
                    *mine.lock().unwrap() = Some((at, Instant::now()));
                    let result = work(&lab, one);
                    *mine.lock().unwrap() = None;
                    results.lock().unwrap().push((at, result));
                }
            });
        }
        while results.lock().unwrap().len() < all.len() {
            std::thread::sleep(Duration::from_millis(50));
            for one in &busy {
                if let Some((at, since)) = *one.lock().unwrap()
                    && since.elapsed() > Duration::from_secs(180)
                {
                    eprintln!("Number {at} hangs for more than three minutes.");
                    std::process::exit(3);
                }
            }
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(at, _)| *at);
    results.into_iter().map(|(_, result)| result).collect()
}

/// How often each thing happened, and the first moment of each kind of trouble.
#[derive(Default)]
struct Count {
    moments: usize,
    /// How often a rule was broken in a phase that counts: for the library, the music and the corrections. Every panic
    /// counts, in all phases.
    faults: [usize; 3],
    /// How often `older` was a false alarm.
    alarms: usize,
    /// The worst thing, for each phase.
    phases: [BTreeMap<Class, usize>; 4],
    /// What, in which phase, how often, and where first: its name, and its place in the list.
    trouble: BTreeMap<(Class, String, &'static str), (usize, String, usize)>,
}

impl Count {
    fn add(&mut self, name: &str, tried: &Tried) {
        let place = self.moments;
        self.moments += 1;
        let allowed = || tried.iter().enumerate().filter(|(at, _)| *at != NOT_ALLOWED).map(|(_, seen)| seen);
        let panics = tried[NOT_ALLOWED].library.1.starts_with(PANIC);
        for (what, faults) in self.faults.iter_mut().enumerate() {
            *faults += usize::from(panics || allowed().any(|seen| seen.all()[what].1.0 == Class::Broken));
        }
        self.alarms += usize::from(allowed().any(|seen| seen.library.1 == judge::FALSE_ALARM));
        for (at, (seen, phase)) in tried.iter().zip(PHASES).enumerate() {
            *self.phases[at].entry(seen.worst()).or_default() += 1;
            for (what, (class, text)) in seen.all() {
                if *class >= Class::Shown {
                    let key = (*class, format!("{what}: {text}"), phase);
                    self.trouble.entry(key).or_insert_with(|| (0, name.to_owned(), place)).0 += 1;
                }
            }
        }
    }

    fn in_phase(&self, phase: usize, class: Class) -> usize {
        self.phases[phase].get(&class).copied().unwrap_or(0)
    }

    fn print(&self, title: &str) {
        let broken = [0, 1, 2, 3].map(|phase| self.in_phase(phase, Class::Broken).to_string());
        let shown = self.in_phase(3, Class::Shown);
        println!("| {title} | {} | {} | {shown} |", self.moments, broken.join(" | "));
        for (phase, name) in PHASES.iter().enumerate() {
            let text = CLASSES.map(|class| format!("{class:?} {}", self.in_phase(phase, class)));
            println!("    {name}: {}", text.join(", "));
        }
        let [library, music, notes] = self.faults;
        println!(
            "    A rule is broken: library {library}, music {music}, corrections {notes}, false alarms {}. Not counted \
             there: {} losses without a repair.",
            self.alarms,
            self.in_phase(NOT_ALLOWED, Class::Broken)
        );
        for ((class, text, phase), (count, first, at)) in self.trouble.iter().rev().take(40) {
            println!("    {class:?} {count} times, {phase}: {text} (first: moment {at}, {first})");
        }
    }
}

const HEAD: &str = "| way, format | moments | lost after the cut | lost after the repair | lost at the end of the day, \
    never repaired | lost at the end of the day, repaired | can't be written, even repaired |";

/// A record with everything that is needed to try its moments.
struct Case {
    way: Box<dyn Way>,
    format: Format,
    day: Day,
    record: Record,
    on: bool,
    /// Holds the music of the owner.
    _lab: Lab,
}

impl Case {
    fn new(options: &Options) -> Case {
        let (way, format, lab) = (ways::way(options.way()), options.format(), Lab::new());
        let day = Day::new(options.number("seed", 1) as u64, &lab.file("music"));
        fresh(&lab, format, "disk");
        let record = record(&lab, "disk", &*way, format, &day, Start::new_day()).unwrap();
        let writes = record.entries.iter().filter(|e| matches!(e, Entry::Write { .. })).count();
        let flushes = record.entries.iter().filter(|e| **e == Entry::Flush).count();
        println!(
            "{} steps, {} libraries, {} corrections, {writes} writes and {flushes} flushes were recorded.",
            day.steps.len(),
            record.libraries.len(),
            record.promises.last().unwrap().must.len()
        );
        // The wrong ways only have to be caught, and that needs no whole day.
        let on = !BAD.contains(&options.way()) || options.get("on") == Some("yes");
        Case { way, format, day, record, on, _lab: lab }
    }

    fn trial(&self) -> Trial<'_> {
        let (rests, errors, most) = Default::default();
        Trial { way: &*self.way, format: self.format, day: &self.day, on: self.on, rests, errors, most }
    }
}

fn title(options: &Options) -> String {
    let part = options.get("part").map(|part| format!(", part {part}")).unwrap_or_default();
    format!("{}, {}, seed {}{part}", options.way(), options.format().name(), options.number("seed", 1))
}

/// Our own way may never lose anything. A wrong way must be caught by what it does wrong.
fn verdict(way: &str, format: Format, count: &Count) -> bool {
    let [library, music, notes] = count.faults;
    match way {
        "own" | "whole" => library + music + notes + count.alarms == 0,
        "bad-music-last" => music > 0,
        // On exFAT, Linux writes a new name so that this way only fails when nobody repairs the stick.
        "bad-rename" if format == Format::Exfat => library + notes + count.in_phase(NOT_ALLOWED, Class::Broken) > 0,
        _ => library > 0 && notes > 0,
    }
}

/// `part=2/4` is every fourth moment, beginning with the second one. The numbers stay those of the whole list.
fn part(options: &Options, all: Vec<Moment>) -> Vec<(usize, Moment)> {
    let (part, of) = options.get("part").and_then(|part| part.split_once('/')).unwrap_or(("1", "1"));
    let (part, of): (usize, usize) = (part.parse().unwrap(), of.parse().unwrap());
    all.into_iter().enumerate().skip(part - 1).step_by(of).collect()
}

pub fn cuts(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64);
    let all = case.record.moments(&mut dice, options.number("more", 1500));
    let in_order = all.iter().filter(|one| one.kind.starts_with("in order")).count();
    println!("{} moments, {in_order} of them are every single write in its order, whole and torn.", all.len());
    let moments = part(options, all);
    let (starts, trial) = (case.record.starts(), case.trial());
    let begin = Instant::now();
    let tried = parallel(&moments, |lab, (_, moment)| {
        trial.cut(lab, &case.record.build(&starts, moment), &case.record, moment)
    });
    println!(
        "{:.2} s for each moment and processor.",
        begin.elapsed().as_secs_f64() * processors() / moments.len() as f64
    );
    let mut count = Count::default();
    for ((at, moment), tried) in moments.iter().zip(&tried) {
        count.add(&format!("moment={at}, {}", trial.name(&case.record, moment)), tried);
    }
    println!("{HEAD}");
    count.print(&title(options));
    println!(
        "    The repair left files at the top of {} sticks, at most {} KB.",
        trial.rests.load(Ordering::Relaxed),
        trial.most.load(Ordering::Relaxed) / 1000
    );
    let errors = trial.errors.lock().unwrap().clone();
    println!(
        "    {} times a step gave an error on a repaired stick, and was done again after one more repair.",
        errors.len()
    );
    errors.iter().collect::<BTreeSet<_>>().iter().for_each(|text| println!("      {text}"));
    // The first moment of each kind of trouble again, with what the repair program says about it.
    let mut first: Vec<_> = count
        .trouble
        .iter()
        .map(|((class, _, phase), (_, _, at))| {
            let allowed = *phase != PHASES[NOT_ALLOWED];
            (!allowed, std::cmp::Reverse(*class), *at)
        })
        .collect();
    first.sort();
    let mut done = BTreeSet::new();
    first.retain(|(_, _, at)| done.insert(*at));
    if !BAD.contains(&options.way()) {
        for (_, _, at) in first.into_iter().take(options.number("explain", 5)) {
            trial.explain(moments[at].0, &case.record, &starts, &moments[at].1);
        }
    }
    let good = verdict(options.way(), options.format(), &count);
    println!("{}", if good { "As it should be." } else { "NOT as it should be." });
    good
}

/// Tries one moment again. The number is the one that `cuts` printed, with the same words.
pub fn moment(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64);
    let all = case.record.moments(&mut dice, options.number("more", 1500));
    let (at, starts) = (options.number("moment", 0), case.record.starts());
    println!("{:?}\n{:?}", all[at], case.record.promise(&all[at]));
    case.trial().explain(at, &case.record, &starts, &all[at]);
    if let Some(folder) = options.get("keep") {
        fs::create_dir_all(folder).unwrap();
        let name = format!("{}-{}-{at}.img", options.way(), case.format.name());
        case.record.build(&starts, &all[at]).save(&Path::new(folder).join(name)).unwrap();
    }
    true
}

/// Cuts the power, goes on with the day on the repaired stick, and cuts it again.
pub fn again(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64 ^ 0xa9a1);
    let first = case.record.moments(&mut dice, options.number("more", 1500));
    let (starts, trial) = (case.record.starts(), case.trial());
    let (lab, mut count, mut good) = (Lab::new(), Count::default(), true);
    for round in 0..options.number("rounds", 12) {
        // One that is in the middle of a step, and that isn't one of the last ones.
        let moment = loop {
            let one = &first[dice.below(first.len())];
            let promise = case.record.promise(one);
            if promise.doing && promise.step + 4 < case.day.steps.len() {
                break one;
            }
        };
        let image = lab.file("second");
        case.record.build(&starts, moment).save(&image).unwrap();
        let wrong = disk::repair(&image, case.format);
        let promise = case.record.promise(moment);
        let seen = trial.look(&lab, &image, &case.record.expect(promise));
        if !wrong.is_empty() || seen.worst() == Class::Broken {
            println!("    Round {round} was broken before the second cut: {wrong} {:?}", seen.all());
            good = false;
            continue;
        }
        let start = Start { world: case.record.world(promise), promise: promise.clone(), seen: Some(seen) };
        let second = match record(&lab, "second", &*case.way, case.format, &case.day, start) {
            Ok(second) => second,
            Err(text) => {
                println!("    Round {round}, {}: can't go on. {text}", trial.name(&case.record, moment));
                continue;
            }
        };
        let mut moments = second.moments(&mut dice, 0);
        // Any of them, and as many with writes that are missing.
        let more = second.moments(&mut dice, moments.len()).split_off(moments.len());
        moments.extend(more);
        let picked: Vec<&Moment> =
            (0..options.number("second", 60)).map(|_| &moments[dice.below(moments.len())]).collect();
        let starts = second.starts();
        let tried = parallel(&picked, |lab, moment| trial.cut(lab, &second.build(&starts, moment), &second, moment));
        for (at, tried) in tried.iter().enumerate() {
            count.add(&format!("round {round}, {}", trial.name(&second, picked[at])), tried);
        }
    }
    println!("{HEAD}");
    count.print(&format!("{}, cut twice", title(options)));
    good && verdict(options.way(), case.format, &count)
}

/// What a stick that ignored the flushes still has. None of this can be called a fault, except a library that was never
/// there, a silent loss of music, and a panic.
pub fn lying(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64 ^ 0x11e5);
    let (starts, mut good) = (case.record.starts(), true);
    println!("| {} | flushes ignored | moments | what is left |", title(options));
    for back in [1, 2, 4, 8, 16, 64] {
        let moments = case.record.lies(&mut dice, back, options.number("moments", 300));
        let seen = parallel(&moments, |lab, moment| {
            let image = lab.file("moment.img");
            case.record.build(&starts, moment).save(&image).unwrap();
            let promise = case.record.promise(moment);
            let Ok(stick) = Mounted::image(&image, &lab.place("moment"), case.format, true) else {
                return ["can't be mounted"; 4];
            };
            let look = || lie(&case, promise, &stick.place);
            catch_unwind(AssertUnwindSafe(look)).unwrap_or(["PANIC"; 4])
        });
        for (what, of) in [("library", 0), ("music of that library", 1), ("corrections", 2), ("`check`", 3)] {
            let mut all = BTreeMap::<&str, usize>::new();
            seen.iter().for_each(|one| *all.entry(one[of]).or_default() += 1);
            good &= !all.keys().any(|key| key.contains("WRONG") || *key == "PANIC");
            let text: Vec<String> = all.iter().map(|(what, count)| format!("{what}: {count}")).collect();
            println!("| {what} | {back} | {} | {} |", moments.len(), text.join("; "));
        }
    }
    good
}

fn lie(case: &Case, promise: &Promise, top: &Path) -> [&'static str; 4] {
    let read = case.way.read(top);
    let place = |library: &Library| case.record.libraries.iter().position(|one| one == library);
    let last = promise.library;
    let next = last.map_or(0, |at| at + 1);
    let library = match &read {
        Err(_) if last.is_none() => "right",
        Err(_) => "nothing, and it says so",
        Ok(read) => match (place(&read.library), read.older) {
            (None, _) => "WRONG: never published",
            (Some(at), _) if Some(at) == last || at == next && promise.next => "right",
            (Some(_), true) => "an older one, and it says so",
            (Some(_), false) => "an older one, without a word",
        },
    };
    let music = match &read {
        Err(_) => "no library",
        Ok(read) if judge::music_of(&case.day, top, &read.library).0 == Class::Right => "all of it is right",
        Ok(_) => "a song is missing or wrong",
    };
    let notes = case.way.notes(top);
    let found = read.as_ref().ok().map(|read| &read.library);
    let notes = match judge::corrections(&promise.must, promise.trying, found, &notes) {
        (Class::Broken, text) if text.starts_with("a correction that nobody") => "WRONG: never made",
        (Class::Broken, text) if text.ends_with("and it says so") => "something is lost, and it says so",
        (Class::Broken, _) => "something is lost",
        _ => "right",
    };
    // S7: the Mac remembers the number that it wrote last. Whatever is missing, `check` must find it.
    let checked = decks_store::check(top, true, &Default::default(), &mut |_, _| {});
    let number = last.map(|at| case.record.libraries[at].number);
    // `check` doesn't know which songs never had a waveform, and only lists those without one. The Mac knows it.
    let has_none = |id: &AudioId| case.day.number(*id).is_some_and(|song| case.day.wave(song, 1).is_none());
    let good = checked.is_ok_and(|now| {
        now.is_good()
            && now.without_wave.iter().all(has_none)
            && number.is_none_or(|last| now.read.library.number >= last)
    });
    let check = match (good, library == "right" && music != "a song is missing or wrong") {
        (true, true) => "says good, and it is",
        (true, false) => "WRONG: says good, and it isn't",
        (false, true) if last.is_none() => "no library yet",
        (false, true) => "says bad, and the library and its music are right",
        (false, false) => "says bad, and it is",
    };
    [library, music, notes, check]
}

fn processors() -> f64 {
    std::thread::available_parallelism().map_or(1, |n| n.get()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Record {
        let write = |at, sectors: usize| Entry::Write { at, data: vec![at as u8; sectors * SECTOR], forced: false };
        let mark = |text: &str| Entry::Mark(text.into());
        let entries = vec![
            mark("0"),
            write(1, 4),
            write(20, 1),
            Entry::Flush,
            write(5, 2),
            Entry::Flush,
            mark("1"),
            write(1, 4),
            write(30, 1),
        ];
        let promises = vec![Promise { doing: true, ..Promise::default() }, Promise { step: 1, ..Promise::default() }];
        let (libraries, worlds) = (Vec::new(), vec![World::new(), World::new()]);
        Record { start: Disk::empty(65536), entries, before: Promise::default(), promises, libraries, worlds, first: 0 }
    }

    #[test]
    fn only_what_no_flush_has_saved_can_be_missing() {
        let record = example();
        assert_eq!(record.stretches(), [0, 4, 6, 9]);
        let moments = record.moments(&mut Dice(1), 40);
        let promised: BTreeSet<_> = moments.iter().map(|one| one.promise).collect();
        assert_eq!(promised.len(), 2);
        for one in &moments {
            // A promise only counts when its writes are among the safe ones.
            assert!(one.promise != Some(1) || one.from == 6, "{one:?}");
            let end = record.stretches().into_iter().find(|end| *end > one.from).unwrap();
            assert!(one.parts.iter().all(|(at, _)| (one.from..end).contains(at)), "{one:?}");
        }
        let kinds: HashSet<_> = moments.iter().map(|one| one.kind).collect();
        assert_eq!(kinds.len(), 4, "{kinds:?}");
    }

    #[test]
    fn only_a_loss_without_a_repair_is_forgiven() {
        let fine = || Seen::only(Class::Right, String::new());
        for bad in 0..4 {
            let mut tried = [fine(), fine(), fine(), fine()];
            tried[bad].corrections = (Class::Broken, "lost".into());
            let mut count = Count::default();
            count.add("", &tried);
            assert_eq!(verdict("own", Format::Fat32, &count), bad == NOT_ALLOWED);
            assert_eq!(count.in_phase(bad, Class::Broken), 1);
        }
        // A panic is never forgiven, and neither is a false alarm.
        for (at, seen) in
            [(NOT_ALLOWED, broken(format!("{PANIC}no"))), (0, Seen::only(Class::Shown, judge::FALSE_ALARM.into()))]
        {
            let mut tried = [fine(), fine(), fine(), fine()];
            tried[at] = seen;
            let mut count = Count::default();
            count.add("", &tried);
            assert!(!verdict("own", Format::Fat32, &count));
        }
    }

    #[test]
    fn a_lying_stick_can_lose_what_was_promised() {
        let record = example();
        let moments = record.lies(&mut Dice(1), 2, 200);
        assert!(moments.iter().any(|one| one.promise == Some(1) && one.from == 0 && one.parts.is_empty()));
        assert!(moments.iter().all(|one| record.starts().contains_key(&one.from)));
    }
}
