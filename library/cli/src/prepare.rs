//! `prepare` and `scan`: looks through folders, and runs the analyses.

use crate::args::Args;
use crate::show::{self, Progress, clean, count, say, warn};
use crate::{End, folder, open_or_begin};
use decks_analyse::{MODEL, beats, key, wave};
use decks_home::{Home, Scan};
use decks_library::Problem;
use decks_types::AudioId;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Where the AI model comes from, and its checksum. It is Beat This!, with the MIT licence.
const DOWNLOAD: &str = "https://github.com/danigb/beat-this-rs/releases/download/model-large/beat_this.onnx";
const SUM: &str = "5f810debe53459b559127fb55bbad40035bb47cc567b20e501670f968c770f02";
/// Longer lists only show their beginning.
const FEW: usize = 20;

/// The file of the AI model: the one that was named, or one with the usual name beside the library or the program.
pub fn model(args: &Args) -> Result<Option<PathBuf>, Problem> {
    let named = args.get("model").map(PathBuf::from);
    let named = named.or_else(|| std::env::var_os("DECKS_MODEL").filter(|file| !file.is_empty()).map(PathBuf::from));
    if let Some(file) = named {
        return match file.is_file() {
            true => Ok(Some(file)),
            false => Err(Problem(format!("There is no AI model at {}.", file.display()))),
        };
    }
    let program = std::env::current_exe().ok();
    let beside = program.iter().filter_map(|program| program.parent()).map(|folder| folder.join(MODEL));
    Ok([folder(args)?.join(MODEL)].into_iter().chain(beside).find(|file| file.is_file()))
}

pub fn scan(args: &Args, stop: &AtomicBool) -> Result<End, Problem> {
    args.only(&["all"])?;
    let mut home = open_or_begin(args)?;
    look(&mut home, args, stop)
}

/// Looks through the folders that were typed, or through all that were added.
fn look(home: &mut Home, args: &Args, stop: &AtomicBool) -> Result<End, Problem> {
    let typed: Vec<PathBuf> = args.command().1.iter().map(PathBuf::from).collect();
    let folders = if typed.is_empty() { home.folders()? } else { typed.clone() };
    if folders.is_empty() {
        return Err(Problem("Which folder? Type: decks-library prepare \"/the/folder with music\"".into()));
    }
    let mut end = End::Good;
    for folder in folders {
        // One of many can be on a disk that isn't connected. The others go on. Its songs stay as they were.
        if typed.is_empty() && !folder.is_dir() {
            warn(format!("{} isn't there now, so nobody looked in it.", clean(&folder.display().to_string())));
            end = End::Look;
            continue;
        }
        let mut progress = Progress::new();
        let scan = home.scan(&folder, args.has("all"), stop, &mut |done, of| {
            let left = progress.left(done as u64, of as u64);
            progress.tell(|| format!("Looking: {done} of {}{left}", count(of, "file")));
        })?;
        progress.end();
        tell(&folder, &scan);
        if scan.stopped {
            say("Stopped. The same command goes on from here.");
            return Ok(End::Stopped);
        }
    }
    Ok(end)
}

fn tell(folder: &Path, scan: &Scan) {
    say(format!(
        "{}: {} new, {} moved, {} gone",
        clean(&folder.display().to_string()),
        scan.new.len(),
        scan.moved.len(),
        scan.gone.len()
    ));
    let files = scan.unreadable.iter().map(|(file, why)| format!("{}: {why}", file.display()));
    few("can't be read", "file", files.collect());
    let lines = scan.missing.iter().map(|(file, line)| format!("{}: {line}", file.display()));
    few("in M3U files lead to no song", "line", lines.collect());
}

/// The beginning of a list of things that went wrong.
fn few(what: &str, thing: &str, all: Vec<String>) {
    if all.is_empty() {
        return;
    }
    say(format!("  {} {what}:", count(all.len(), thing)));
    all.iter().take(FEW).for_each(|one| say(format!("    {}", clean(one))));
    if all.len() > FEW {
        say(format!("    and {} more", all.len() - FEW));
    }
}

pub fn prepare(args: &Args, stop: &AtomicBool) -> Result<End, Problem> {
    args.only(&["all", "again", "threads", "model"])?;
    let threads = match args.number::<usize>("threads")? {
        Some(0) => return Err(Problem("--threads needs at least 1.".into())),
        Some(threads) => threads,
        None => std::thread::available_parallelism().map_or(1, usize::from),
    };
    // A model that can't be used is an error at once, and not after an hour.
    let file = model(args)?;
    let beats = beats(file.as_deref(), threads).map_err(Problem)?;
    let mut home = open_or_begin(args)?;
    if file.is_none() {
        let place = folder(args)?.join(MODEL);
        warn(format!(
            "The AI model isn't there, so the first beat of the bar can't be found. Everything else works. To get it \
             (83 MB), type the next line, and then `decks-library prepare` again:\n  curl -L -o \"{}\" {DOWNLOAD}\nIts \
             SHA-256 must be {SUM}.\n",
            place.display()
        ));
    }
    let mut end = look(&mut home, args, stop)?;
    if let End::Stopped = end {
        return Ok(end);
    }
    if args.has("again") {
        home.forget_failures()?;
    }
    let mut progress = Progress::new();
    let (key, wave) = (key(), wave());
    let report = home.prepare(&[&*beats, &*key, &*wave], threads, stop, &mut |done, of, name| {
        let left = progress.left(done as u64, of as u64);
        progress.tell(|| format!("Analysed: {done} of {}{left}  {name}", count(of, "song")));
    })?;
    progress.end();

    let entries = home.entries()?;
    let names: HashMap<AudioId, String> =
        entries.iter().map(|entry| (entry.song.id, show::name(&entry.song))).collect();
    let name = |id: &AudioId| names.get(id).cloned().unwrap_or_else(|| show::short(*id));
    let songs: BTreeSet<AudioId> = report.done.iter().map(|(id, _)| *id).collect();
    say(format!("{} analysed now", count(songs.len(), "song")));
    let failed = report.failed.iter().map(|(id, what, why)| format!("{}: no {what}: {why}", name(id)));
    few("failed, and aren't tried again without --again", "answer", failed.collect());
    let not_now = report.not_now.iter().map(|(id, why)| format!("{}: {why}", name(id)));
    few("couldn't be read now", "song", not_now.collect());
    if report.stopped {
        say("Stopped. Everything that was finished is saved, and the same command goes on from here.");
        return Ok(End::Stopped);
    }
    let look = entries.iter().filter(|entry| !entry.files.is_empty() && !show::reasons(entry).is_empty()).count();
    if look > 0 {
        say(format!(
            "{} a look: decks-library list --check",
            if look == 1 { "1 song needs".into() } else { format!("{look} songs need") }
        ));
    }
    if !report.not_now.is_empty() {
        end = End::Look;
    }
    Ok(end)
}
