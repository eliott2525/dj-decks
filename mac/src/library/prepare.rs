use super::{check, message};
use decks_analyse::{Analyser, Pace, beats, beats_version, key, wave};
use decks_home::{Home, Report, Step};
use decks_types::AudioId;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

// Home registers a folder when the first batch of files is saved. Cancellation
// during directory traversal can happen earlier, even on the first launch.
const PENDING: &str = "pending-folders.json";

fn pending(dir: &Path) -> Result<Vec<PathBuf>, String> {
    match fs::read(dir.join(PENDING)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|why| format!("Can't read the folders waiting for a scan. {why}"))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(format!("Can't read the folders waiting for a scan. {err}")),
    }
}

// One writer under Home::busy. Readers see either complete list.
fn save_pending(dir: &Path, paths: &[PathBuf]) -> Result<(), String> {
    let save = || -> std::io::Result<()> {
        let path = dir.join(PENDING);
        if paths.is_empty() {
            return fs::remove_file(path);
        }
        let bytes = serde_json::to_vec(paths)?;
        let tmp = dir.join(format!("{PENDING}.{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&bytes).and_then(|()| file.sync_all()).and_then(|()| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    };
    save().map_err(|err| format!("Can't save the folders waiting for a scan. {err}"))
}

pub(super) fn folders(dir: &Path, home: &Home) -> Result<Vec<PathBuf>, String> {
    let mut folders = home.folders().map_err(message)?;
    for folder in pending(dir)? {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    Ok(folders)
}

/// Where the first pass looks before it analyses.
pub enum Look {
    /// In this folder, which the owner has just chosen.
    Folder(PathBuf),
    /// In all folders again.
    All,
    /// Nowhere. It only finishes what was begun.
    Nowhere,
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
    let result = |stopped: bool, warnings: Vec<String>| json!({"stopped": stopped, "warnings": warnings});
    let cancelled = || stop.load(Ordering::Relaxed);
    let mut warnings = Vec::new();
    let looked = !matches!(look, Look::Nowhere);
    if !looked {
        let mut waits = false;
        for one in &analysers {
            waits = waits || !home.waiting(one.name(), one.version()).map_err(message)?.is_empty();
        }
        if !waits {
            return Ok(result(cancelled(), warnings));
        }
    }
    let _busy = home.busy().map_err(message)?;
    if looked {
        if !scan(&mut home, dir, look, stop, &mut warnings, &mut |value| tell(News::Progress(value)))? {
            return Ok(result(true, warnings));
        }
        for (file, line) in home.missing_lines().map_err(message)? {
            warnings.push(format!("{} can't find {line}.", file.display()));
        }
        if !model {
            warnings.push("The beat model is missing. New tracks won't have automatic bar starts.".into());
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
        return Ok(result(true, warnings));
    }
    let analysers: Vec<&dyn Analyser> = analysers.iter().map(|one| &**one).collect();
    let mut report = home.prepare_at(&analysers, threads, pace, stop, &mut analysing).map_err(message)?;
    if !looked {
        // Nobody asked for anything, and a disk that isn't connected would be told at each start.
        report.not_now.clear();
    }
    let stopped = report.stopped || cancelled();
    warnings.extend(troubles(&home, report)?);
    Ok(result(stopped, warnings))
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

/// Looks through the folders. False when it was stopped.
fn scan(
    home: &mut Home,
    dir: &Path,
    look: Look,
    stop: &AtomicBool,
    warnings: &mut Vec<String>,
    progress: &mut dyn FnMut(Value),
) -> Result<bool, String> {
    let cancelled = || stop.load(Ordering::Relaxed);
    let mut waiting = pending(dir)?;
    let targets = if let Look::Folder(folder) = look {
        let path = folder.canonicalize().map_err(|err| format!("Can't open {}. {err}", folder.display()))?;
        if !path.is_dir() {
            return Err("Choose a folder of music.".into());
        }
        if !waiting.contains(&path) && !home.folders().map_err(message)?.contains(&path) {
            waiting.push(path.clone());
            save_pending(dir, &waiting)?;
        }
        vec![path]
    } else {
        folders(dir, home)?
    };
    if targets.is_empty() {
        return Err("Choose a folder of music first.".into());
    }
    for path in targets {
        if cancelled() {
            return Ok(false);
        }
        let name = path.to_string_lossy();
        let mut last = None;
        let mut looking = |done, total| report(&mut last, "Scanning", done, total, &name, progress);
        looking(0, 0);
        if cancelled() {
            return Ok(false);
        }
        if fs::read_dir(&path).is_err() || home.is_away(&path).map_err(message)? {
            warnings.push(format!("Can't read {name}. Check its disk and resume."));
            continue;
        }
        let scan = home.scan(&path, false, stop, &mut looking).map_err(message)?;
        warnings.extend(scan.unreadable.iter().map(|(path, why)| format!("{}: {why}", path.display())));
        if waiting.contains(&path) && (!scan.stopped || home.folders().map_err(message)?.contains(&path)) {
            waiting.retain(|p| p != &path);
            save_pending(dir, &waiting)?;
        }
        if scan.stopped {
            return Ok(false);
        }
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
