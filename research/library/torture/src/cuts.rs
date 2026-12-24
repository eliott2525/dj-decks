//! Power cuts: a series of steps is recorded once, and then the disk is built as it was at many moments of it.

use crate::Options;
use crate::dice::Dice;
use crate::disk::{self, Format, Lab, Loop, Mapped, Mounted, SIZE};
use crate::judge::{self, CLASSES, Class, Seen};
use crate::log::{self, Disk, Entry, SECTOR};
use crate::ways::{self, BAD, Way};
use crate::work::{Expect, Known, Series, Step, correction};
use library_store::{Problem, Read};
use library_types::{Correction, Library};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A file that plays the music. Nothing may ever change it.
const SONG: &str = "MUSIC/A SONG.WAV";

fn song() -> Vec<u8> {
    let mut dice = Dice(7);
    (0..40_000).flat_map(|_| dice.next().to_le_bytes()).collect()
}

/// A disk with a file system and one song on it.
fn fresh(lab: &Lab, format: Format, name: &str) -> std::path::PathBuf {
    let image = lab.file(name);
    disk::empty(&image, SIZE);
    disk::format(&image, format);
    let stick = Mounted::image(&image, &lab.place("fresh"), format, false).unwrap();
    fs::create_dir(stick.place.join("MUSIC")).unwrap();
    fs::write(stick.place.join(SONG), song()).unwrap();
    drop(stick);
    image
}

/// What was written to a disk, and what was there before.
struct Record {
    start: Disk,
    entries: Vec<Entry>,
    known: Known,
    /// The first step of the series that was done.
    first: usize,
}

/// Does the steps from `first` on, and records each write of the disk. Gives a text when a step doesn't work.
fn record(
    lab: &Lab,
    name: &str,
    way: &Way,
    format: Format,
    series: &Series,
    first: usize,
    known: Known,
) -> Result<Record, String> {
    let (image, notes) = (lab.file(name), lab.file(&format!("{name}.log")));
    let start = Disk::load(&image).unwrap();
    disk::empty(&notes, 1 << 30);
    {
        let (data, notes) = (Loop::new(&image), Loop::new(&notes));
        let table = format!("0 {} log-writes {} {}", data.sectors(), data.device, notes.device);
        let mapped = Mapped::new(name, &[&data, &notes], &table);
        let place = lab.place(&format!("{name}-mounted"));
        let mut stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
        for (at, step) in series.steps.iter().enumerate().skip(first) {
            mapped.mark(&format!("begin-{at}"));
            series.take(way, step, &place).map_err(|problem| format!("{step:?}: {problem:?}"))?;
            if matches!(step, Step::Again) {
                drop(stick.take());
                stick = Some(Mounted::mapped(&mapped, &place, format).unwrap());
            }
            mapped.mark(&format!("end-{at}"));
        }
    }
    let entries = log::read(&notes).unwrap();
    fs::remove_file(notes).unwrap();
    Ok(Record { start, entries, known, first })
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
struct Moment {
    from: usize,
    parts: Vec<(usize, Part)>,
    /// Which steps were promised, and whether another one had begun.
    done: usize,
    doing: bool,
    kind: &'static str,
}

impl Record {
    fn steps_at(&self, end: usize) -> (usize, bool) {
        let (mut done, mut doing) = (self.first, false);
        for entry in &self.entries[..end] {
            let Entry::Mark(text) = entry else { continue };
            if text.starts_with("begin-") {
                doing = true;
            } else if let Some(at) = text.strip_prefix("end-") {
                (done, doing) = (at.parse::<usize>().unwrap() + 1, false);
            }
        }
        (done, doing)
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
        let (done, doing) = self.steps_at(end);
        Moment { from, parts, done, doing, kind }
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

    /// The moments to try: after each write in order, each write torn, and then random ones up to `count`.
    fn moments(&self, dice: &mut Dice, count: usize) -> Vec<Moment> {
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
        for _ in 0..count.saturating_sub(all.len()) * 4 {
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
        let promised: Vec<usize> = (0..self.entries.len())
            .filter(|at| matches!(&self.entries[*at], Entry::Mark(text) if text.starts_with("end-")))
            .collect();
        let stretches = self.stretches();
        let mut all = Vec::new();
        for _ in 0..count {
            // Half of them are at the moment when a step has just said that all is safe.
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

/// Two more libraries and three more corrections, as if nothing had happened. The stick is taken out between the parts.
fn parts(libraries: usize) -> [Vec<Step>; 2] {
    let last = libraries - 1;
    let [a, b, c] = [1, 2, 3].map(|device| Step::Add(correction(1000, device)));
    [vec![Step::Publish(last - 1), a], vec![b, c, Step::Publish(last)]]
}

/// What was seen after one power cut. The four places are: as it is, after a repair, and both again after going on.
type Tried = [Seen; 4];
const PHASES: [&str; 4] = ["as it is", "after a repair", "going on without a repair", "going on after a repair"];
/// Rule 27a forbids this one, because the disk can spoil files then. It is only counted, but nothing may panic.
const NOT_ALLOWED: usize = 2;
const PANIC: &str = "panic: ";

struct Trial<'a> {
    way: &'a Way,
    format: Format,
    series: &'a Series,
    /// The libraries of the series, and two more that are published after the cut.
    libraries: &'a [Library],
}

fn broken(text: String) -> Seen {
    let bad = (Class::Broken, text);
    Seen { library: bad.clone(), corrections: bad, which: None, all: Vec::new() }
}

fn files(stick: &Path) -> Vec<(std::ffi::OsString, Vec<u8>)> {
    let Ok(folder) = fs::read_dir(stick.join("DECKS")) else { return Vec::new() };
    let mut all: Vec<_> =
        folder.flatten().map(|file| (file.file_name(), fs::read(file.path()).unwrap_or_default())).collect();
    all.sort();
    all
}

impl Trial<'_> {
    /// Tries one disk in four ways.
    fn cut(&self, lab: &Lab, disk: &Disk, expect: &Expect) -> Tried {
        let image = lab.file("moment.img");
        let mut seen = [false, true].map(|repair| {
            disk.save(&image).unwrap();
            let wrong = if repair { disk::repair(&image, self.format) } else { String::new() };
            if !wrong.is_empty() {
                return [broken(wrong.clone()), broken(wrong)];
            }
            self.both(lab, &image, expect)
        });
        let [[a, b], [c, d]] = &mut seen;
        let take = |one: &mut Seen| std::mem::replace(one, broken(String::new()));
        [take(a), take(c), take(b), take(d)]
    }

    /// Reads a disk without writing, then goes on with it.
    fn both(&self, lab: &Lab, image: &Path, expect: &Expect) -> [Seen; 2] {
        let place = lab.place("moment");
        let mut closed = self.look(image, &place, expect);
        let mut open = match Mounted::image(image, &place, self.format, false) {
            Ok(stick) => Some(stick),
            Err(text) => return [closed, broken(format!("can't be mounted for writing: {text}"))],
        };
        let before = files(&place);
        let again = judge::look(self.way, &place, expect, self.libraries);
        // Some ways can only read after they have written.
        if closed.library.0 == Class::Broken && closed.which.is_none() && again.library.0 < Class::Broken {
            closed.library = (Class::Shown, format!("{}: {}", judge::ONLY_OPEN, closed.library.1));
        }
        if before != files(&place) && closed.library.0 < Class::Shown {
            closed.library = (Class::Shown, judge::WRITES.into());
        }

        let mut now = Expect {
            last: closed.which.or(expect.last),
            // What was never promised may go away later. We only count it.
            seen: closed.all.iter().filter(|c| !expect.must.contains(c)).copied().collect(),
            ..expect.clone()
        };
        now.new = None;
        let mut later = closed.clone();
        for part in parts(self.libraries.len()) {
            // Taken out in the right way after each part: the next `publish` could hide what this one has spoiled.
            let stick = open.take().map_or_else(|| Mounted::image(image, &place, self.format, false), Ok);
            let stick = match stick {
                Ok(stick) => stick,
                Err(text) => return [closed, broken(format!("can't be mounted for writing: {text}"))],
            };
            let done =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.go_on(&stick.place, &part, &mut now)));
            drop(stick);
            let done = match done {
                Ok(done) => done,
                Err(cause) => return [closed, broken(format!("{PANIC}{}", judge::panic_text(&*cause)))],
            };
            later = self.look(image, &place, &now);
            if done.is_ok() {
                // An `add` of this player said `Ok`, so all that it has now must stay (rule 31).
                let added = |c: &Correction| part.iter().any(|step| matches!(step, Step::Add(new) if new.by == c.by));
                let settled = later.all.iter().filter(|c| added(c) && !now.later.contains(c));
                now.later.extend(settled.copied().collect::<Vec<_>>());
            }
            if let Err(problem) = &done {
                // It said that it can't, so nothing is lost by it. But the stick can't be used like this.
                for (class, text) in [&mut later.library, &mut later.corrections] {
                    if *class < Class::Broken {
                        (*class, *text) = (Class::Shown, format!("can't go on: {problem:?}"));
                    } else {
                        *text = format!("{text}, after {problem:?}");
                    }
                }
            }
            if later.worst() >= Class::Shown {
                break;
            }
        }
        [closed, later]
    }

    /// Does these steps, and writes down what is promised from now on.
    fn go_on(&self, stick: &Path, steps: &[Step], now: &mut Expect) -> Result<(), Problem> {
        for step in steps {
            match step {
                Step::Publish(at) => {
                    now.new = Some(*at);
                    self.way.shelf.publish(stick, &self.libraries[*at])?;
                    (now.last, now.new, now.leaving) = (Some(*at), None, false);
                }
                Step::Add(new) => {
                    now.may.push(*new);
                    self.way.notes.add(stick, new)?;
                    now.later.push(*new);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Reads a disk that can't be written to.
    fn look(&self, image: &Path, place: &Path, expect: &Expect) -> Seen {
        match Mounted::image(image, place, self.format, true) {
            Ok(stick) => {
                let mut seen = judge::look(self.way, &stick.place, expect, self.libraries);
                if fs::read(stick.place.join(SONG)).ok() != Some(song()) {
                    seen.library = (Class::Broken, "the music has changed".into());
                }
                seen
            }
            Err(text) => broken(format!("can't be mounted: {text}")),
        }
    }

    /// Tries one moment again, and prints everything that could explain it.
    fn explain(&self, at: usize, record: &Record, starts: &BTreeMap<usize, Disk>, moment: &Moment) {
        let (lab, disk) = (Lab::new(), record.build(starts, moment));
        let image = lab.file("moment.img");
        disk.save(&image).unwrap();
        println!("    Moment {at}: the last entries before it");
        let end = moment.parts.last().map_or(moment.from, |(at, _)| at + 1);
        for (at, entry) in record.entries[..end].iter().enumerate().skip(end.saturating_sub(12)) {
            let text = match entry {
                Entry::Write { at, data, forced } => {
                    format!("write {} sectors at {at}, forced {forced}", data.len() / 512)
                }
                other => format!("{other:?}"),
            };
            println!("      {at}: {text}");
        }
        println!("      {}", disk::diagnose(&image, self.format).replace('\n', "\n      "));
        let _ = disk::run("dmesg", &["--clear"]);
        let expect = self.expect(record, moment);
        for (phase, seen) in ["as it is", PHASES[NOT_ALLOWED]].iter().zip(self.both(&lab, &image, &expect)) {
            println!("      {phase}: {:?}, {:?}", seen.library, seen.corrections);
        }
        println!("      After going on: {}", disk::diagnose(&image, self.format).replace('\n', "\n      "));
        disk.save(&image).unwrap();
        println!("      {}", disk::repair(&image, self.format));
        for (phase, seen) in ["after a repair", "going on"].iter().zip(self.both(&lab, &image, &expect)) {
            println!("      {phase}: {:?}, {:?}", seen.library, seen.corrections);
        }
        println!("      After that: {}", disk::diagnose(&image, self.format).replace('\n', "\n      "));
        let said = disk::run("dmesg", &["-t"]).unwrap_or_default();
        said.lines()
            .filter(|line| line.contains("FAT") || line.contains("exFAT"))
            .collect::<BTreeSet<_>>()
            .iter()
            .take(8)
            .for_each(|line| {
                println!("      Linux: {line}");
            });
    }

    fn expect(&self, record: &Record, moment: &Moment) -> Expect {
        self.series.expect(&record.known, record.first, moment.done, moment.doing)
    }
}

/// Runs `work` for each of them, on all processors. Stops everything when one takes more than a minute.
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
                    && since.elapsed() > Duration::from_secs(60)
                {
                    eprintln!("Number {at} hangs for more than a minute.");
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
    library: BTreeMap<Class, usize>,
    corrections: BTreeMap<Class, usize>,
    /// How often a rule was broken: by the library, by the corrections, and by our own way with something that loses
    /// nothing (see `judge`). Without the phase that isn't allowed, but with every panic.
    faults: [usize; 3],
    /// The worse of the two, for each phase.
    phases: [BTreeMap<Class, usize>; 4],
    /// What, in which phase, how often, and where first: its name, and its place in the list.
    trouble: BTreeMap<(Class, String, &'static str), (usize, String, usize)>,
}

impl Count {
    fn add(&mut self, name: &str, tried: &Tried) {
        let place = self.moments;
        self.moments += 1;
        let allowed = || tried.iter().enumerate().filter(|(at, _)| *at != NOT_ALLOWED).map(|(_, seen)| seen);
        let worst = |of: fn(&Seen) -> Class| allowed().map(of).max().unwrap();
        let panics = tried[NOT_ALLOWED].library.1.starts_with(PANIC);
        self.faults[0] += usize::from(panics || worst(|seen| seen.library.0) == Class::Broken);
        self.faults[1] += usize::from(panics || worst(|seen| seen.corrections.0) == Class::Broken);
        let small = [judge::FALSE_ALARM, judge::WRITES, judge::ONLY_OPEN];
        self.faults[2] += usize::from(allowed().any(|seen| small.iter().any(|text| seen.library.1.starts_with(text))));
        *self.library.entry(worst(|seen| seen.library.0)).or_default() += 1;
        *self.corrections.entry(worst(|seen| seen.corrections.0)).or_default() += 1;
        for (at, (seen, phase)) in tried.iter().zip(PHASES).enumerate() {
            *self.phases[at].entry(seen.worst()).or_default() += 1;
            for (what, (class, text)) in [("library", &seen.library), ("corrections", &seen.corrections)] {
                if *class >= Class::Shown {
                    let key = (*class, format!("{what}: {text}"), phase);
                    self.trouble.entry(key).or_insert_with(|| (0, name.to_owned(), place)).0 += 1;
                }
            }
        }
    }

    /// A line of a table: right, older, shown and broken, for the library and then for the corrections.
    fn line(&self) -> String {
        let of = |all: &BTreeMap<Class, usize>| {
            CLASSES.map(|class| all.get(&class).copied().unwrap_or(0).to_string()).join(" | ")
        };
        format!("{} | {} | {}", self.moments, of(&self.library), of(&self.corrections))
    }

    /// How often something was lost in the phase that isn't allowed.
    fn not_allowed(&self) -> usize {
        self.phases[NOT_ALLOWED].get(&Class::Broken).copied().unwrap_or(0)
    }

    fn print(&self, title: &str) {
        println!("| {title} | {} |", self.line());
        for (all, phase) in self.phases.iter().zip(PHASES) {
            let text = CLASSES.map(|class| format!("{class:?} {}", all.get(&class).copied().unwrap_or(0)));
            println!("    {phase}: {}", text.join(", "));
        }
        let [library, notes, small] = self.faults;
        println!(
            "    A rule is broken: library {library}, corrections {notes}, small things {small}. \
             Not counted there: {} losses without a repair.",
            self.not_allowed()
        );
        for ((class, text, phase), (count, first, _)) in self.trouble.iter().rev().take(40) {
            println!("    {class:?} {count} times, {phase}: {text} (first: {first})");
        }
    }
}

const HEAD: &str = "| way, format, series | moments | library right | older | shown | broken \
    | corrections right | older | shown | broken |";

/// A record with everything that is needed to try its moments. With `keep`, the disk and the record stay in a folder.
struct Case {
    way: Way,
    format: Format,
    series: Series,
    libraries: Vec<Library>,
    record: Record,
}

impl Case {
    fn new(options: &Options) -> Case {
        let (way, format, series) = (ways::way(options.way()), options.format(), options.series());
        let lab = Lab::new();
        fresh(&lab, format, "disk");
        let record = record(&lab, "disk", &way, format, &series, 0, Known::default()).unwrap();
        let writes = record.entries.iter().filter(|e| matches!(e, Entry::Write { .. })).count();
        let flushes = record.entries.iter().filter(|e| **e == Entry::Flush).count();
        println!("{} steps, {writes} writes and {flushes} flushes were recorded.", series.steps.len());
        Case { way, format, libraries: with_two_more(&series), series, record }
    }

    fn trial(&self) -> Trial<'_> {
        Trial { way: &self.way, format: self.format, series: &self.series, libraries: &self.libraries }
    }
}

/// The libraries of the series, and two others that are published after the cut.
fn with_two_more(series: &Series) -> Vec<Library> {
    let mut all = series.libraries.clone();
    for _ in 0..2 {
        let mut more = all[0].clone();
        more.number = all.iter().map(|library| library.number).max().unwrap() + 1;
        more.songs.rotate_left(all.len());
        all.push(more);
    }
    all
}

fn title(options: &Options) -> String {
    format!(
        "{}, {}, {} of {} songs, seed {}",
        options.way(),
        options.format().name(),
        options.get("series").unwrap_or("usual"),
        options.number("songs", 300),
        options.number("seed", 1)
    )
}

/// Only the first way and the corrections must be right. A wrong way must be caught, by a rule that counts.
fn verdict(way: &str, format: Format, count: &Count) -> bool {
    let [library, notes, small] = count.faults;
    match way {
        "own-copies" => library + notes + small == 0,
        // On exFAT, Linux writes a new name so that this way only fails without a repair.
        "bad-rename" if format == Format::Exfat => library + notes + count.not_allowed() > 0,
        way if BAD.contains(&way) => library > 0 && notes > 0,
        _ => notes == 0,
    }
}

pub fn cuts(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64);
    let moments = case.record.moments(&mut dice, options.number("moments", 1500));
    let (starts, trial) = (case.record.starts(), case.trial());
    let tried = parallel(&moments, |lab, moment| {
        trial.cut(lab, &case.record.build(&starts, moment), &trial.expect(&case.record, moment))
    });
    let (mut count, mut kinds) = (Count::default(), BTreeMap::<&str, (usize, usize)>::new());
    for (at, (moment, tried)) in moments.iter().zip(&tried).enumerate() {
        let step = case.series.steps.get(moment.done).map(|step| format!("{step:?}")).unwrap_or_default();
        let during = if moment.doing { "during" } else { "before" };
        count.add(&format!("moment {at}, {}, {during} step {}: {step}", moment.kind, moment.done), tried);
        let kind = kinds.entry(moment.kind).or_default();
        kind.0 += 1;
        kind.1 += usize::from(tried.iter().any(|seen| seen.worst() == Class::Broken));
    }
    println!("{HEAD}");
    count.print(&title(options));
    println!(
        "    {}",
        kinds
            .iter()
            .map(|(kind, (all, bad))| format!("{kind}: {all}, {bad} lost something in any phase"))
            .collect::<Vec<_>>()
            .join("; ")
    );
    keep(options, &case, &starts, &moments, &tried);
    // The first moment of each kind of trouble again, with what the repair program and Linux say about it.
    let mut first: Vec<_> = count
        .trouble
        .iter()
        .map(|((class, _, phase), (_, _, at))| {
            let allowed = *phase != PHASES[NOT_ALLOWED];
            (std::cmp::Reverse(allowed && *class == Class::Broken), *at)
        })
        .collect();
    first.sort();
    let mut done = BTreeSet::new();
    first.retain(|(_, at)| done.insert(*at));
    if !BAD.contains(&options.way()) {
        for (_, at) in first.into_iter().take(6) {
            trial.explain(at, &case.record, &starts, &moments[at]);
        }
    }
    let good = verdict(options.way(), options.format(), &count);
    println!("{}", if good { "As it should be." } else { "NOT as it should be." });
    good
}

/// Keeps the disks of the first broken moments, so that a person can look at them.
fn keep(options: &Options, case: &Case, starts: &BTreeMap<usize, Disk>, moments: &[Moment], tried: &[Tried]) {
    let Some(folder) = options.get("keep") else { return };
    let bad = tried.iter().enumerate().filter(|(_, tried)| tried.iter().any(|seen| seen.worst() == Class::Broken));
    for (at, _) in bad.take(3) {
        fs::create_dir_all(folder).unwrap();
        let name = format!("{}-{}-{at}.img", options.way(), case.format.name());
        case.record.build(starts, &moments[at]).save(&Path::new(folder).join(name)).unwrap();
    }
}

/// Does the series again, and writes the disk of one moment of it. The number is the one that `cuts` printed.
pub fn replay(options: &Options, out: &Path) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64);
    let moments = case.record.moments(&mut dice, options.number("moments", 1500));
    let moment = &moments[options.number("moment", 0)];
    println!("{moment:?}\n{:?}", case.trial().expect(&case.record, moment));
    println!("done={} doing={}", moment.done, if moment.doing { "yes" } else { "no" });
    case.record.build(&case.record.starts(), moment).save(out).unwrap();
    true
}

/// Uses a stick that somebody mounted, after the disk of a moment was put on it: one of the two parts of going on.
/// With `look=yes`, it only looks whether the stick is right after that part.
pub fn go_on(options: &Options, stick: &Path) -> bool {
    let (way, series, part) = (ways::way(options.way()), options.series(), options.number("part", 1));
    let libraries = with_two_more(&series);
    let mut now = series.expect(&Known::default(), 0, options.number("done", 0), options.get("doing") == Some("yes"));
    let trial = Trial { way: &way, format: options.format(), series: &series, libraries: &libraries };
    let steps = parts(libraries.len());
    let (before, this) = steps[..part].split_at(part - 1);
    let mut promise = |steps: &[Step]| {
        for step in steps {
            match step {
                Step::Publish(at) => (now.last, now.new, now.leaving) = (Some(*at), None, false),
                Step::Add(new) => now.later.push(*new),
                _ => {}
            }
        }
    };
    before.iter().for_each(|part| promise(part));
    if options.get("look") == Some("yes") {
        promise(&this[0]);
        let seen = judge::look(&way, stick, &now, &libraries);
        println!(
            "library: {:?} {}, corrections: {:?} {}",
            seen.library.0, seen.library.1, seen.corrections.0, seen.corrections.1
        );
        return seen.worst() < Class::Broken;
    }
    let done = trial.go_on(stick, &this[0], &mut now);
    println!("{:?}: {done:?}", this[0]);
    done.is_ok()
}

/// Cuts the power, goes on with the series on that disk, and cuts it again.
pub fn again(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64 ^ 0xa9a1);
    let first: Vec<Moment> = case.record.moments(&mut dice, options.number("moments", 1500));
    let (starts, trial) = (case.record.starts(), case.trial());
    // Without and with a repair between the two cuts.
    let mut counts = [Count::default(), Count::default()];
    let (lab, mut good) = (Lab::new(), true);
    for round in 0..options.number("rounds", 12) {
        // One that is in the middle of a step, and that isn't the last one.
        let moment = loop {
            let one = &first[dice.below(first.len())];
            if one.doing && one.done + 4 < case.series.steps.len() {
                break one;
            }
        };
        let image = lab.file("second");
        case.record.build(&starts, moment).save(&image).unwrap();
        // Every second one is repaired first, as a computer would do.
        let repaired = round % 2 == 1;
        if repaired {
            disk::repair(&image, case.format);
        }
        let expect = trial.expect(&case.record, moment);
        let seen = {
            let stick = Mounted::image(&image, &lab.place("look"), case.format, false).unwrap();
            judge::look(&case.way, &stick.place, &expect, &case.libraries)
        };
        if seen.worst() == Class::Broken {
            // The first cut has broken it already. `cuts` counts those.
            println!("    Round {round} was broken before the second cut: {seen:?}");
            good = false;
            continue;
        }
        let mut known = Known { library: seen.which, must: expect.must.clone(), may: expect.may.clone() };
        known.may.extend(seen.all.iter().filter(|c| !expect.must.contains(c)));
        let second = match record(&lab, "second", &case.way, case.format, &case.series, moment.done, known) {
            Ok(second) => second,
            Err(text) => {
                println!("    Round {round}{}: can't go on. {text}", if repaired { ", repaired" } else { "" });
                continue;
            }
        };
        let moments = second.moments(&mut dice, options.number("second", 150));
        let starts = second.starts();
        let tried = parallel(&moments, |lab, moment| {
            trial.cut(lab, &second.build(&starts, moment), &trial.expect(&second, moment))
        });
        for (at, tried) in tried.iter().enumerate() {
            counts[usize::from(repaired)].add(&format!("round {round}, moment {at}, {}", moments[at].kind), tried);
        }
    }
    println!("{HEAD}");
    for (count, repaired) in counts.iter().zip(["no repair", "repaired"]) {
        count.print(&format!("{}, cut twice, {repaired} between", title(options)));
    }
    // Without a repair between them, the second cut hits a disk that rule 27a doesn't allow.
    good && verdict(options.way(), case.format, &counts[1]) || options.way() != "own-copies"
}

/// What a stick that ignored the flushes still has.
fn lie(case: &Case, expect: &Expect, now: &Result<Read, Problem>) -> &'static str {
    let Ok(read) = now else {
        return if expect.last.is_none() { "right" } else { "nothing, and it says so" };
    };
    let at = judge::which(&read.library, &case.libraries);
    let before = expect.last.and_then(|last| last.checked_sub(1));
    match (at, read.older) {
        (None, _) => "WRONG: never published",
        (Some(_), _) if at == expect.last || at == expect.new => "right",
        (Some(_), true) if at == before => "the one before, and it says so",
        (Some(_), false) if at == before => "the one before, without a word",
        (Some(_), true) => "an even older one, and it says so",
        (Some(_), false) => "an even older one, without a word",
    }
}

pub fn lying(options: &Options) -> bool {
    let case = Case::new(options);
    let mut dice = Dice(options.number("seed", 1) as u64 ^ 0x11e5);
    let (starts, trial, mut good) = (case.record.starts(), case.trial(), true);
    println!("| {} | flushes ignored | moments | what is left |", title(options));
    for back in [1, 2, 4, 8, 16, 64] {
        let moments = case.record.lies(&mut dice, back, options.number("moments", 400));
        let seen = parallel(&moments, |lab, moment| {
            let expect = trial.expect(&case.record, moment);
            let image = lab.file("moment.img");
            case.record.build(&starts, moment).save(&image).unwrap();
            let look = |closed| {
                let stick = Mounted::image(&image, &lab.place("moment"), case.format, closed).ok()?;
                let read = || (case.way.shelf.read(&stick.place), case.way.notes.read(&stick.place));
                Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)))
            };
            let mut read = look(true);
            if let Some(Ok((Err(_), _))) = read {
                // The two databases may have to write before they can read.
                read = look(false);
            }
            let Some(read) = read else { return ("can't be mounted", "can't be mounted") };
            let Ok((library, notes)) = read else { return ("PANIC", "PANIC") };
            let notes = match notes {
                Err(_) => "nothing, and it says so",
                Ok(now) => {
                    let made = |c| case.series.steps.iter().any(|step| matches!(step, Step::Add(one) if one == c));
                    let lost = expect.must.iter().filter(|c| !now.all.contains(c)).count();
                    // The newest one may be lost. An earlier one of the same player may not.
                    let earlier = expect
                        .must
                        .iter()
                        .any(|c| !now.all.contains(c) && expect.must.iter().any(|d| d.by == c.by && d.count > c.count));
                    match (now.all.iter().all(made), lost, earlier) {
                        (false, ..) => "WRONG: never made",
                        (_, 0, _) => "right",
                        (_, _, false) => "the last one of a player is lost",
                        (_, _, true) => "earlier ones are lost",
                    }
                }
            };
            (lie(&case, &expect, &library), notes)
        });
        for (what, of) in [("library", 0), ("corrections", 1)] {
            let mut all = BTreeMap::<&str, usize>::new();
            seen.iter().for_each(|one| *all.entry([one.0, one.1][of]).or_default() += 1);
            good &= !all.keys().any(|key| key.contains("WRONG") || *key == "PANIC");
            let text: Vec<String> = all.iter().map(|(what, count)| format!("{what}: {count}")).collect();
            println!("| {what} | {back} | {} | {} |", moments.len(), text.join("; "));
        }
    }
    good
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Record {
        let write = |at, sectors: usize| Entry::Write { at, data: vec![at as u8; sectors * SECTOR], forced: false };
        let mark = |text: &str| Entry::Mark(text.into());
        let entries = vec![
            mark("begin-0"),
            write(1, 4),
            write(20, 1),
            Entry::Flush,
            write(5, 2),
            Entry::Flush,
            mark("end-0"),
            mark("begin-1"),
            write(1, 4),
            write(30, 1),
        ];
        Record { start: Disk::empty(65536), entries, known: Known::default(), first: 0 }
    }

    #[test]
    fn only_what_no_flush_has_saved_can_be_missing() {
        let record = example();
        assert_eq!(record.stretches(), [0, 4, 6, 10]);
        let moments = record.moments(&mut Dice(1), 60);
        let promised: Vec<_> = moments.iter().map(|one| (one.done, one.doing)).collect();
        assert!(promised.contains(&(0, false)) || promised.contains(&(0, true)));
        assert!(promised.contains(&(1, false)) && promised.contains(&(1, true)));
        for one in &moments {
            // A step only counts as done when its writes are among the safe ones.
            assert!(one.done == 0 || one.from == 6, "{one:?}");
            let end = record.stretches().into_iter().find(|end| *end > one.from).unwrap();
            assert!(one.parts.iter().all(|(at, _)| (one.from..end).contains(at)), "{one:?}");
        }
        let kinds: HashSet<_> = moments.iter().map(|one| one.kind).collect();
        assert_eq!(kinds.len(), 4, "{kinds:?}");
    }

    #[test]
    fn only_a_loss_without_a_repair_is_forgiven() {
        let seen = |class| Seen { library: (class, String::new()), ..broken(String::new()) };
        let fine = || Seen { corrections: (Class::Right, String::new()), ..seen(Class::Right) };
        for bad in 0..4 {
            let mut tried = [fine(), fine(), fine(), fine()];
            tried[bad] = broken("lost".into());
            let mut count = Count::default();
            count.add("", &tried);
            assert_eq!(verdict("own-copies", Format::Fat32, &count), bad == NOT_ALLOWED);
            assert_eq!(verdict("bad-rename", Format::Fat32, &count), bad != NOT_ALLOWED);
            assert_eq!(count.not_allowed(), usize::from(bad == NOT_ALLOWED));
        }
        // A panic is never forgiven, and our own way may not write while it reads.
        for (at, seen) in [
            (NOT_ALLOWED, broken(format!("{PANIC}no"))),
            (0, Seen { library: (Class::Shown, judge::WRITES.into()), ..fine() }),
        ] {
            let mut tried = [fine(), fine(), fine(), fine()];
            tried[at] = seen;
            let mut count = Count::default();
            count.add("", &tried);
            assert!(!verdict("own-copies", Format::Fat32, &count));
        }
    }

    #[test]
    fn a_lying_stick_can_lose_what_was_promised() {
        let record = example();
        let moments = record.lies(&mut Dice(1), 2, 200);
        assert!(moments.iter().any(|one| one.done == 1 && one.from == 0 && one.parts.is_empty()));
        assert!(moments.iter().all(|one| record.starts().contains_key(&one.from)));
    }
}
