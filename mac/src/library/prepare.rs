use super::message;
use decks_analyse::{beats, key, wave};
use decks_home::Home;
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

pub fn prepare(
    dir: &Path,
    model: Option<&Path>,
    folder: Option<&Path>,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(Value),
) -> Result<Value, String> {
    let mut home = Home::open(dir).map_err(message)?;
    let _busy = home.busy().map_err(message)?;
    let mut waiting = pending(dir)?;
    let targets = if let Some(folder) = folder {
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
        folders(dir, &home)?
    };
    if targets.is_empty() {
        return Err("Choose a folder of music first.".into());
    }

    let mut warnings = Vec::new();
    let result = |stopped: bool, warnings: Vec<String>| json!({"stopped": stopped, "warnings": warnings});
    let cancelled = || stop.load(Ordering::Relaxed);
    for path in targets {
        if cancelled() {
            return Ok(result(true, warnings));
        }
        let name = path.to_string_lossy();
        let mut looking = reporter("Scanning", progress);
        looking(0, 0, &name);
        if cancelled() {
            return Ok(result(true, warnings));
        }
        if fs::read_dir(&path).is_err() || home.is_away(&path).map_err(message)? {
            warnings.push(format!("Can't read {name}. Check its disk and resume."));
            continue;
        }
        let scan = home.scan(&path, false, stop, &mut |done, total| looking(done, total, &name)).map_err(message)?;
        warnings.extend(scan.unreadable.iter().map(|(path, why)| format!("{}: {why}", path.display())));
        if waiting.contains(&path) && (!scan.stopped || home.folders().map_err(message)?.contains(&path)) {
            waiting.retain(|p| p != &path);
            save_pending(dir, &waiting)?;
        }
        if scan.stopped || cancelled() {
            return Ok(result(true, warnings));
        }
    }

    for (file, line) in home.missing_lines().map_err(message)? {
        warnings.push(format!("{} can't find {line}.", file.display()));
    }
    if cancelled() {
        return Ok(result(true, warnings));
    }
    if model.is_none() {
        warnings.push("The beat model is missing. New tracks won't have automatic bar starts.".into());
    }
    let mut analysing = reporter("Analysing", progress);
    analysing(0, 0, "");
    if cancelled() {
        return Ok(result(true, warnings));
    }
    // The model uses both threads for one track. Without it, work on two at once.
    let beats = beats(model, 2)?;
    if cancelled() {
        return Ok(result(true, warnings));
    }
    let (key, wave) = (key(), wave());
    let threads = if model.is_some() { 1 } else { 2 };
    let report = home.prepare(&[&*beats, &*key, &*wave], threads, stop, &mut analysing).map_err(message)?;
    if !report.failed.is_empty() || !report.not_now.is_empty() {
        let names: HashMap<_, _> =
            home.entries().map_err(message)?.into_iter().map(|entry| (entry.song.id, entry.song.title)).collect();
        let name = |id: decks_types::AudioId| names.get(&id).cloned().unwrap_or_else(|| id.to_string());
        for (id, what, why) in report.failed {
            warnings.push(format!("{}: no {what}. {why}", name(id)));
        }
        for (id, why) in report.not_now {
            warnings.push(format!("{}: {why}", name(id)));
        }
    }
    Ok(result(report.stopped || cancelled(), warnings))
}

// A rescan of unchanged files can otherwise queue thousands of window updates.
fn reporter<'a>(stage: &'static str, send: &'a mut dyn FnMut(Value)) -> impl FnMut(usize, usize, &str) + 'a {
    let mut last: Option<(Instant, usize)> = None;
    move |done, total, name| {
        if done == total
            || last.is_none_or(|(time, count)| count != total || time.elapsed() >= Duration::from_millis(100))
        {
            send(json!({"stage": stage, "done": done, "total": total, "name": name}));
            last = Some((Instant::now(), total));
        }
    }
}
