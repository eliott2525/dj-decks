pub(crate) use super::music::folders;
use super::music::{change_pending, pending, remember};
use super::{check, message};
use decks_analyse::{Analyser, Pace, beats, beats_version, key, wave};
use decks_home::{Home, Report, Scan, Step};
use decks_types::AudioId;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Where the first pass looks before it analyses. What the owner added and no look has finished comes with all of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Look {
    /// In this folder, which the owner has just chosen. Only the tests and the example have a folder alone.
    #[allow(dead_code)]
    Folder(PathBuf),
    /// First in these folders and files, which the owner has just chosen. With `all`, then in all others again.
    These { places: Vec<PathBuf>, all: bool },
    /// In all folders again, because the owner asked for it.
    All,
    /// In all folders again, and nobody asked. So it doesn't tell of a disk that isn't connected.
    Quietly,
    /// It only finishes what was begun.
    #[default]
    Nowhere,
}

impl Look {
    /// Nobody waits for it, so it gives way to whatever the owner asks for.
    pub fn yields(&self) -> bool {
        matches!(self, Look::Quietly | Look::Nowhere)
    }

    fn parts(self) -> (Vec<PathBuf>, bool) {
        match self {
            Look::Folder(folder) => (vec![folder], false),
            Look::These { places, all } => (places, all),
            Look::All | Look::Quietly => (Vec::new(), true),
            Look::Nowhere => (Vec::new(), false),
        }
    }

    /// One look that does both. What this one has comes first.
    pub fn and(self, other: Look) -> Look {
        if self.yields() && other.yields() {
            return if self == Look::Quietly { self } else { other };
        }
        let ((mut places, all), (others, too)) = (self.parts(), other.parts());
        for place in others {
            if !places.contains(&place) {
                places.push(place);
            }
        }
        if places.is_empty() { Look::All } else { Look::These { places, all: all || too } }
    }
}

/// Adds up what two parts of one pass told: lists and numbers. Of anything else, the later one counts.
pub fn add(sum: &mut Value, more: Value) {
    match (sum, more) {
        (Value::Array(sum), Value::Array(more)) => sum.extend(more),
        (Value::Object(sum), Value::Object(more)) => {
            for (name, value) in more {
                match sum.get_mut(&name) {
                    Some(old) => add(old, value),
                    None => drop(sum.insert(name, value)),
                }
            }
        }
        (sum @ Value::Number(_), Value::Number(more)) => {
            *sum = json!(sum.as_u64().unwrap_or_default() + more.as_u64().unwrap_or_default());
        }
        (sum, more) => *sum = more,
    }
}

/// What a pass tells while it works.
pub enum News {
    Progress(Value),
    /// Something new is known about this song, and saved.
    Song(AudioId),
    /// The AI model begins.
    Listening,
}

/// The first pass: looks for music, and then finds the tempo, the beat lines, the key and the waveform of every song. It
/// never opens the AI model. `model` only says whether there is one.
pub fn quick(
    dir: &Path,
    model: bool,
    look: Look,
    threads: usize,
    pace: &Pace,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News),
) -> Result<Value, String> {
    check(dir)?;
    let mut home = Home::open(dir).map_err(message)?;
    let analysers = [beats(None, 1)?, key(), wave()];
    let cancelled = || stop.load(Ordering::Relaxed);
    // Nobody asked for anything, and a disk that isn't connected would be told at each start.
    let quiet = look.yields();
    let looks = match look {
        Look::Nowhere => !pending(dir)?.is_empty(),
        Look::Quietly => {
            !folders(dir, &home)?.is_empty()
                || !home.single_files().map_err(message)?.is_empty()
                || !pending(dir)?.is_empty()
        }
        _ => true,
    };
    let waits = |home: &Home| -> Result<bool, String> {
        for one in &analysers {
            if !home.waiting(one.name(), one.version()).map_err(message)?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let mut told = Told::default();
    if !looks && !waits(&home)? {
        return Ok(told.answer(cancelled()));
    }
    let _busy = home.busy().map_err(message)?;
    if looks {
        let whole = scan(&mut home, dir, look, stop, &mut told, &mut |value| tell(News::Progress(value)))?;
        if quiet {
            told.warnings.clear();
        }
        if !whole {
            return Ok(told.answer(true));
        }
        for (list, line) in home.missing_lines().map_err(message)? {
            if !quiet {
                told.warnings.push(format!("{} can't find {line}.", list.display()));
            }
            told.trouble("line", &list, &line);
        }
        if quiet && !waits(&home)? {
            return Ok(told.answer(cancelled()));
        }
        if !quiet && !model {
            told.warnings.push("The beat model is missing. New tracks won't have automatic bar starts.".into());
        }
    }
    let mut last = None;
    let mut analysing = |step: Step| {
        if let Some(song) = step.song {
            tell(News::Song(song));
        }
        report(&mut last, "Analysing", step.done, step.all, step.name, &mut |value| tell(News::Progress(value)));
    };
    analysing(Step { done: 0, all: 0, name: "", song: None });
    if cancelled() {
        return Ok(told.answer(true));
    }
    let analysers: Vec<&dyn Analyser> = analysers.iter().map(|one| &**one).collect();
    let fresh = std::mem::take(&mut told.fresh);
    let first = || [(pace.first)(), fresh.clone()].concat();
    let pace = Pace { songs: pace.songs, first: &first };
    let mut report = home.prepare_at(&analysers, threads, &pace, stop, &mut analysing).map_err(message)?;
    if quiet {
        report.not_now.clear();
    }
    let stopped = report.stopped || cancelled();
    told.warnings.extend(troubles(&home, report)?);
    Ok(told.answer(stopped))
}

/// The second pass: the AI model listens to every song that it hasn't heard yet, one at a time. Returns what went wrong.
/// Without such a song it does nothing, and doesn't open the model.
pub fn listen(
    dir: &Path,
    ears: &dyn Fn() -> Result<Box<dyn Analyser>, String>,
    first: &(dyn Fn() -> Vec<AudioId> + Sync),
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News),
) -> Result<Vec<String>, String> {
    check(dir)?;
    let mut home = Home::open(dir).map_err(message)?;
    if home.waiting("beats", beats_version(true)).map_err(message)?.is_empty() {
        return Ok(Vec::new());
    }
    let _busy = home.busy().map_err(message)?;
    tell(News::Listening);
    let ears = ears()?;
    let pace = Pace { songs: &|| 1, first };
    let mut heard = |step: Step| {
        if let Some(song) = step.song {
            tell(News::Song(song));
        }
    };
    let mut report = home.prepare_at(&[&*ears], 1, &pace, stop, &mut heard).map_err(message)?;
    // A song whose disk is away waits for the next time. The list says already that its file is missing.
    report.not_now.clear();
    troubles(&home, report)
}

/// What a pass tells at its end.
#[derive(Default)]
struct Told {
    /// Everything that went wrong, each in one text.
    warnings: Vec<String>,
    /// The places that were gone through to their end. What earlier looks said about files in there is old now.
    looked: Vec<PathBuf>,
    /// Files that can't be used, lines of playlists that lead nowhere, and folders that aren't there, for a page that
    /// shows them in its own way.
    troubles: Vec<Value>,
    new: usize,
    changed: bool,
    /// New songs in what the owner has just chosen. They don't wait behind a whole library that is being prepared.
    fresh: Vec<AudioId>,
}

impl Told {
    fn trouble(&mut self, kind: &str, place: &Path, why: &str) {
        self.troubles.push(json!({"kind": kind, "place": place.to_string_lossy(), "why": why}));
    }

    fn answer(self, stopped: bool) -> Value {
        let mut answer = json!({"stopped": stopped, "warnings": self.warnings});
        if !self.looked.is_empty() || !self.troubles.is_empty() {
            let looked: Vec<_> = self.looked.iter().map(|place| place.to_string_lossy()).collect();
            answer["look"] = json!({"places": looked, "troubles": self.troubles, "new": self.new,
                "changed": u8::from(self.changed)});
        }
        answer
    }

    fn take(&mut self, places: &[PathBuf], scan: Scan) {
        for (path, why) in scan.unreadable {
            self.warnings.push(format!("{}: {why}", path.display()));
            self.trouble("file", &path, &why);
        }
        self.new += scan.new.len();
        self.changed |= scan.changed;
        if !scan.stopped {
            self.looked.extend_from_slice(places);
        }
    }
}

/// Looks through the folders and files. False when it was stopped.
fn scan(
    home: &mut Home,
    dir: &Path,
    look: Look,
    stop: &AtomicBool,
    told: &mut Told,
    progress: &mut dyn FnMut(Value),
) -> Result<bool, String> {
    let cancelled = || stop.load(Ordering::Relaxed);
    let (chosen, all) = look.parts();
    let mut places = Vec::new();
    for place in &chosen {
        match place.canonicalize() {
            Ok(place) => places.push(place),
            Err(err) if chosen.len() == 1 => return Err(format!("Can't open {}. {err}", place.display())),
            Err(_) => told.trouble("file", place, "This isn't there any more."),
        }
    }
    remember(dir, &places)?;
    let is_chosen = |place: &Path| chosen.iter().any(|one| one.canonicalize().is_ok_and(|one| one.starts_with(place)));
    let known = home.folders().map_err(message)?;
    let mut waiting = pending(dir)?;
    // One that is gone while the folder around it is there was deleted, and nobody will miss it. A Mac has its disks in
    // this folder, which is always there.
    let deleted = |place: &PathBuf| {
        !place.exists() && place.parent().is_some_and(|around| around.exists() && around != Path::new("/Volumes"))
    };
    if waiting.iter().any(deleted) {
        change_pending(dir, |waiting| waiting.retain(|place| !deleted(place)))?;
        waiting.retain(|place| !deleted(place));
    }
    places.extend(waiting.iter().cloned());
    if all {
        places.extend(known.iter().cloned());
    }
    let single = if all { home.single_files().map_err(message)? } else { Vec::new() };
    if places.is_empty() && single.is_empty() {
        return if chosen.is_empty() { Err("Choose a folder of music first.".into()) } else { Ok(true) };
    }

    // One in a folder that the library knows belongs to that folder.
    let around = |place: &PathBuf| known.iter().find(|folder| place.starts_with(folder)).unwrap_or(place).clone();
    let mut once = BTreeSet::new();
    let mut places: Vec<PathBuf> = places.iter().map(around).filter(|place| once.insert(place.clone())).collect();
    let mut files: Vec<PathBuf> = places.extract_if(.., |place| place.is_file()).collect();
    files.extend(single.iter().filter(|file| file.exists()).cloned());

    // Those that were chosen alone are few, and they come first.
    if !files.is_empty() || !single.is_empty() {
        let mut last = None;
        let name = files.first().map(|file| file.to_string_lossy()).unwrap_or_default().into_owned();
        let mut looking = |done, total| report(&mut last, "Scanning", done, total, &name, progress);
        let scan = home.scan_files(&files, stop, &mut looking).map_err(message)?;
        let stopped = scan.stopped;
        told.fresh.extend_from_slice(&scan.new);
        told.take(&files, scan);
        if stopped {
            return Ok(false);
        }
        change_pending(dir, |waiting| waiting.retain(|place| !files.contains(place)))?;
    }
    for place in places {
        if cancelled() {
            return Ok(false);
        }
        let name = place.to_string_lossy();
        let mut last = None;
        let mut looking = |done, total| report(&mut last, "Scanning", done, total, &name, progress);
        looking(0, 0);
        if cancelled() {
            return Ok(false);
        }
        if fs::read_dir(&place).is_err() || home.is_away(&place).map_err(message)? {
            told.warnings.push(format!("Can't read {name}. Check its disk and resume."));
            told.trouble("away", &place, "This folder isn't there now.");
            continue;
        }
        let scan = home.scan(&place, false, stop, &mut looking).map_err(message)?;
        let stopped = scan.stopped;
        if is_chosen(&place) {
            told.fresh.extend_from_slice(&scan.new);
        }
        told.take(std::slice::from_ref(&place), scan);
        if stopped {
            return Ok(false);
        }
        change_pending(dir, |waiting| waiting.retain(|one| !one.starts_with(&place)))?;
    }
    Ok(!cancelled())
}

/// What went wrong in a run, for the owner.
fn troubles(home: &Home, report: Report) -> Result<Vec<String>, String> {
    if report.failed.is_empty() && report.not_now.is_empty() {
        return Ok(Vec::new());
    }
    let names: HashMap<_, _> =
        home.entries().map_err(message)?.into_iter().map(|entry| (entry.song.id, entry.song.title)).collect();
    let name = |id: AudioId| names.get(&id).cloned().unwrap_or_else(|| id.to_string());
    let failed = report.failed.into_iter().map(|(id, what, why)| format!("{}: no {what}. {why}", name(id)));
    let not_now = report.not_now.into_iter().map(|(id, why)| format!("{}: {why}", name(id)));
    Ok(failed.chain(not_now).collect())
}

/// Sends one line of progress. A rescan of unchanged files can otherwise queue thousands of window updates.
fn report(
    last: &mut Option<(Instant, usize)>,
    stage: &str,
    done: usize,
    total: usize,
    name: &str,
    send: &mut dyn FnMut(Value),
) {
    if done == total || last.is_none_or(|(time, count)| count != total || time.elapsed() >= Duration::from_millis(100))
    {
        send(json!({"stage": stage, "done": done, "total": total, "name": name}));
        *last = Some((Instant::now(), total));
    }
}
