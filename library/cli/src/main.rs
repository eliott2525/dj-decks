//! The command `decks-library`. What it can do is in `help.txt`.
#![forbid(unsafe_code)]

mod args;
mod prepare;
mod show;
mod songs;
mod stick;

use args::Args;
use decks_home::{Entry, Home, Restored};
use decks_sync::Problem;
use decks_types::{AudioId, Field, What};
use show::{count, noted, say, warn};
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How a command ended, when nothing went wrong on the way.
pub enum End {
    Good,
    /// It did its work, and the owner has to do something now.
    Look,
    Stopped,
}

fn main() -> ExitCode {
    let stop = Arc::new(AtomicBool::new(false));
    if let Err(err) = listen(stop.clone()) {
        warn(format!("Ctrl-C will end this at once, without a last message: {err}."));
    }
    match run(&stop) {
        Ok(End::Good) => ExitCode::SUCCESS,
        Ok(End::Look) => ExitCode::from(1),
        Ok(End::Stopped) => ExitCode::from(130),
        Err(Problem(text)) => {
            warn(text);
            ExitCode::from(1)
        }
    }
}

/// The first Ctrl-C stops in the right way, and the second one ends at once. Every write is safe at each moment, so that
/// is allowed too.
fn listen(stop: Arc<AtomicBool>) -> std::io::Result<()> {
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    std::thread::spawn(move || {
        for _ in signals.forever() {
            if stop.swap(true, Ordering::Relaxed) {
                std::process::exit(130);
            }
            warn("\nStopping. Press Ctrl-C again to end at once.");
        }
    });
    Ok(())
}

fn run(stop: &AtomicBool) -> Result<End, Problem> {
    let typed = std::env::args_os()
        .skip(1)
        .map(|word| word.into_string().map_err(|word| Problem(format!("{} can't be read as text.", word.display()))));
    let args = Args::read(typed.collect::<Result<Vec<_>, _>>()?)?;
    let (command, words) = args.command();
    if args.has("help") {
        return help();
    }
    if ["prepare", "scan", "forget", "correct", "choose", "write", "fetch", "restore"].contains(&command) {
        show::this_works();
    }
    match command {
        "help" | "-h" => help(),
        "prepare" => prepare::prepare(&args, stop),
        "scan" => prepare::scan(&args, stop),
        "forget" => {
            args.only(&[])?;
            open(&args)?.forget_folder(Path::new(args.one("the folder")?))?;
            say("The folder isn't in the library any more. Your files and corrections are still there.");
            Ok(End::Good)
        }
        "status" => status(&args),
        "list" => list(&args, words),
        "show" => show_song(&args),
        "playlists" => playlists(&args),
        "correct" => correct(&args, words),
        "disagreements" => disagreements(&args),
        "choose" => choose(&args, words),
        "sticks" => stick::sticks(&args),
        "write" => stick::write(&args, stop),
        "fetch" => stick::fetch(&args),
        "check" => stick::check(&args, stop),
        "find" => stick::find(&args, words),
        "backups" => backups(&args),
        "restore" => restore(&args),
        other => Err(Problem(format!("There is no command `{other}`. Type `decks-library help`."))),
    }
}

fn help() -> Result<End, Problem> {
    say(include_str!("help.txt").trim_end());
    Ok(End::Good)
}

/// The folder of the library.
fn folder(args: &Args) -> Result<PathBuf, Problem> {
    if let Some(folder) = args.get("library") {
        return Ok(folder.into());
    }
    if let Some(folder) = std::env::var_os("DECKS_LIBRARY").filter(|folder| !folder.is_empty()) {
        return Ok(folder.into());
    }
    let usual =
        if cfg!(target_os = "macos") { "Library/Application Support/dj-decks" } else { ".local/share/dj-decks" };
    match std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        Some(home) => Ok(Path::new(&home).join(usual)),
        None => Err(Problem("Say where the library is, with --library FOLDER.".into())),
    }
}

/// Opens a library that is there. A mistake in `--library` must not make an empty one.
pub fn open(args: &Args) -> Result<Home, Problem> {
    let folder = folder(args)?;
    lost(&folder)?;
    if !folder.join("library.sqlite").exists() {
        return Err(Problem(format!(
            "There is no library in {} yet. Begin with `decks-library prepare FOLDER`.",
            folder.display()
        )));
    }
    Ok(Home::open(&folder)?)
}

/// Opens the library, or begins one.
pub fn open_or_begin(args: &Args) -> Result<Home, Problem> {
    let folder = folder(args)?;
    lost(&folder)?;
    Ok(Home::open(&folder)?)
}

/// With backups and no library, something went wrong. A new library would hide that.
fn lost(folder: &Path) -> Result<(), Problem> {
    // A file with nothing in it is no library either.
    if std::fs::metadata(folder.join("library.sqlite")).is_ok_and(|about| about.len() > 0) {
        return Ok(());
    }
    match Home::backups(folder)?.first() {
        Some(newest) => Err(Problem(format!(
            "The library in {} is gone, but there are backups. Go back to the newest one: decks-library restore {}",
            folder.display(),
            day(newest)
        ))),
        None => Ok(()),
    }
}

/// "2027-01-31", from the name of a backup.
fn day(backup: &Path) -> String {
    let name = backup.file_stem().unwrap_or_default().to_string_lossy();
    name.rsplit(' ').next().unwrap_or_default().to_string()
}

fn status(args: &Args) -> Result<End, Problem> {
    args.only(&["model"])?;
    let home = open(args)?;
    let entries = home.entries()?;
    let there: Vec<&Entry> = entries.iter().filter(|entry| !entry.files.is_empty()).collect();
    let number = |yes: &dyn Fn(&Entry) -> bool| there.iter().filter(|entry| yes(entry)).count();
    say(format!("The library is in {}", folder(args)?.display()));
    for folder in home.folders()? {
        let gone = if folder.is_dir() { "" } else { "   (not there now)" };
        say(format!("  Folder {}{gone}", show::clean(&folder.display().to_string())));
    }
    say(format!("{}, and {} whose files are gone", count(there.len(), "song"), entries.len() - there.len()));
    say(format!("Complete: {}", number(&|entry| entry.missing.is_empty())));
    let waiting = number(&|entry| entry.missing.iter().any(|(_, why)| why.is_none()));
    if waiting > 0 {
        say(format!("Still to do: {waiting}. Type: decks-library prepare"));
    }
    let look = number(&|entry| !show::reasons(entry).is_empty());
    if look > 0 {
        say(format!("To look at: {look}. Type: decks-library list --check"));
    }
    let disagree = home.disagreements()?.len();
    if disagree > 0 {
        say(format!("{}. Type: decks-library disagreements", count(disagree, "disagreement")));
    }
    let missing = home.missing_lines()?;
    if !missing.is_empty() {
        say(format!("{} in M3U files lead to no song. Type: decks-library playlists", count(missing.len(), "line")));
    }
    match prepare::model(args)? {
        Some(model) => say(format!("The AI model is {}", model.display())),
        None => say("There is no AI model, so the first beat of the bar isn't known. `prepare` says how to get it."),
    }
    if let Some(newest) = Home::backups(&folder(args)?)?.first() {
        say(format!("The newest backup is from {}", day(newest)));
    }
    Ok(End::Good)
}

fn list(args: &Args, words: &[String]) -> Result<End, Problem> {
    args.only(&["bpm", "goes-with", "check", "sort", "playlist", "limit", "all"])?;
    let home = open(args)?;
    let mut ask = songs::ask(args, words)?;
    let mut entries = home.entries()?;
    let mut order: HashMap<AudioId, usize> = HashMap::new();
    if let Some(name) = args.get("playlist") {
        let lists = home.playlists()?;
        let (_, songs) = songs::playlist(&lists, name, |list| &list.0)?;
        for (at, id) in songs.iter().enumerate() {
            order.entry(*id).or_insert(at);
        }
        entries.retain(|entry| order.contains_key(&entry.song.id));
    }
    entries.retain(|entry| args.has("all") || !entry.files.is_empty());
    if args.has("check") {
        entries.retain(|entry| !show::reasons(entry).is_empty());
    }
    let limit = std::mem::replace(&mut ask.limit, usize::MAX);
    let hits = songs::memory(&entries)?.find(&ask);
    let mut found: Vec<&Entry> = hits.songs.iter().map(|at| &entries[*at as usize]).collect();
    if !order.is_empty() && !args.has("sort") {
        found.sort_by_key(|entry| order[&entry.song.id]);
    }
    for entry in found.iter().take(limit) {
        let mut notes = if args.has("check") { show::reasons(entry) } else { Vec::new() };
        if entry.files.is_empty() {
            notes.push("its file is gone".into());
        }
        say(noted(&entry.song, &entry.shown, &notes));
    }
    let more = if found.len() > limit { format!(", and {limit} of them are shown") } else { String::new() };
    warn(format!("{}{more}", count(found.len(), "song")));
    Ok(End::Good)
}

fn show_song(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let home = open(args)?;
    let entries = home.entries()?;
    let entry = songs::find(&entries, &args.command().1.join(" "))?;
    print_song(&home, &entries, entry)?;
    Ok(End::Good)
}

fn print_song(home: &Home, entries: &[Entry], entry: &Entry) -> Result<(), Problem> {
    let Entry { song, shown, files, missing, .. } = entry;
    let whose = |by_owner: bool| if by_owner { "your word" } else { "found by the program" };
    say(show::name(song));
    say(format!("  Number   {}", song.id));
    if !song.album.is_empty() || !song.genre.is_empty() {
        say(format!("  Album    {}   Genre  {}", show::clean(&song.album), show::clean(&song.genre)));
    }
    say(format!("  Length   {}", show::time(song.seconds)));
    let has = |name: &str| !missing.iter().any(|(other, _)| other == name);
    match shown.grid_by_owner || has("beats") {
        true => say(format!("  Beats    {}   ({})", show::grid(shown.grid), whose(shown.grid_by_owner))),
        false => say("  Beats    not analysed yet"),
    }
    match shown.key_by_owner || has("key") {
        true => {
            let doubt = if shown.key_doubt { ", not sure" } else { "" };
            say(format!("  Key      {}   ({}{doubt})", show::key(shown.key), whose(shown.key_by_owner)));
        }
        false => say("  Key      not analysed yet"),
    }
    for reason in show::reasons(entry) {
        say(format!("  Look     {reason}"));
    }
    for file in files {
        say(format!("  File     {}", show::clean(&file.display().to_string())));
    }
    if files.is_empty() {
        say("  File     gone. Its answers and your corrections are kept");
    }
    for field in [Field::Grid, Field::Key] {
        for one in home.history(song.id, field)?.iter().rev() {
            let who = if home.made_here(one.stamp) { "on this Mac" } else { "on another device" };
            say(format!("  Said     {}   ({who})", show::what(&one.what)));
        }
    }
    for other in home.look_alikes(song.id)? {
        if let Some(other) = entries.iter().find(|entry| entry.song.id == other) {
            let copy = if other.shown.grid_by_owner || other.shown.key_by_owner {
                format!(
                    ". To copy your corrections: correct {} --from {}",
                    show::short(song.id),
                    show::short(other.song.id)
                )
            } else {
                String::new()
            };
            say(format!("  Alike    {} may be the same song in another file{copy}", show::short(other.song.id)));
        }
    }
    Ok(())
}

fn playlists(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let home = open(args)?;
    for (name, songs) in home.playlists()? {
        say(format!("{:>6}  {}", songs.len(), show::clean(&name)));
    }
    let missing = home.missing_lines()?;
    if !missing.is_empty() {
        say(format!("\n{} in M3U files lead to no song:", count(missing.len(), "line")));
        for (file, line) in missing {
            say(format!("  {}: {}", show::clean(&file.display().to_string()), show::clean(&line)));
        }
    }
    Ok(End::Good)
}

fn correct(args: &Args, words: &[String]) -> Result<End, Problem> {
    args.only(&songs::ALL)?;
    let mut home = open(args)?;
    let entries = home.entries()?;
    let entry = songs::find(&entries, &words.join(" "))?;
    let id = entry.song.id;
    for (what, like) in songs::said(args, entry, |text| songs::find(&entries, text))? {
        // Beats that nobody heard again keep the number of the decoder that they were heard with.
        let old = like.map(|like| home.said(like, Field::Grid)).transpose()?.flatten();
        let old = old.filter(|heads| matches!(heads.first().what, What::Grid(Some(_))));
        match old {
            Some(heads) => home.correct_as(id, what, heads.first().decoder)?,
            None => home.correct(id, what)?,
        };
    }
    after(&home, id)
}

/// Shows a song after a correction.
fn after(home: &Home, id: AudioId) -> Result<End, Problem> {
    let entries = home.entries()?;
    if let Some(entry) = entries.iter().find(|entry| entry.song.id == id) {
        print_song(home, &entries, entry)?;
    }
    Ok(End::Good)
}

fn disagreements(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let home = open(args)?;
    let all = home.disagreements()?;
    let mut before = None;
    let mut number = 0;
    for one in &all {
        if before != Some(one.id) {
            let name = if one.title.is_empty() { "(a song that this Mac never saw)" } else { &one.title };
            let artist = if one.artist.is_empty() { String::new() } else { format!("{} - ", one.artist) };
            say(format!("{}  {}", show::short(one.id), show::clean(&format!("{artist}{name}"))));
            (before, number) = (Some(one.id), 0);
        }
        for head in one.heads.all() {
            number += 1;
            let who = if home.made_here(head.stamp) { "this Mac" } else { "another device" };
            let counts = if head == one.heads.first() { ", which counts until you choose" } else { "" };
            say(format!("  {number}  {}   (from {who}{counts})", show::what(&head.what)));
        }
    }
    match all.is_empty() {
        true => say("There are none."),
        false => say("\nTo choose: decks-library choose SONG N"),
    }
    Ok(End::Good)
}

fn choose(args: &Args, words: &[String]) -> Result<End, Problem> {
    args.only(&[])?;
    let wrong = || Problem("Type `decks-library choose SONG N`, with N from the list of `disagreements`.".into());
    let (number, song) = words.split_last().ok_or_else(wrong)?;
    let number = number.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(wrong)?;
    let mut home = open(args)?;
    let all = home.disagreements()?;
    let id = songs::find_or_unknown(&home.entries()?, &all.iter().map(|one| one.id).collect(), &song.join(" "))?;
    let heads: Vec<_> = all.iter().filter(|one| one.id == id).flat_map(|one| one.heads.all()).collect();
    let chosen = heads.get(number - 1).ok_or_else(wrong)?;
    let what = chosen.what;
    // Choosing isn't listening, so a warning about another decoder stays.
    home.correct_as(id, what, chosen.decoder)?;
    say(format!("From now on: {}", show::what(&what)));
    after(&home, id)
}

fn backups(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let all = Home::backups(&folder(args)?)?;
    all.iter().for_each(|backup| say(day(backup)));
    if all.is_empty() {
        say("There are none yet. The first one is made on the first day that something changes in a library.");
    }
    Ok(End::Good)
}

fn restore(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let (folder, wanted) = (folder(args)?, args.one("the day of the backup")?);
    let backup = Home::backups(&folder)?.into_iter().find(|backup| day(backup) == wanted);
    let backup =
        backup.ok_or_else(|| Problem("There is no backup from that day. Type `decks-library backups`.".into()))?;
    let Restored { home, lost, lost_lists } = Home::restore(&folder, &backup)?;
    say(format!("The library is the one from {wanted} again, with all corrections that could still be read."));
    // One that the owner took out after that day is there again.
    for folder in home.folders()? {
        say(format!("  Folder {}", show::clean(&folder.display().to_string())));
    }
    match lost {
        Some(0) => {}
        Some(lost) => say(format!(
            "{} from after that day can't be read any more, and nobody knows which songs they were about. Look again at \
             what you corrected since then. A stick that was written later has them too: decks-library fetch STICK",
            count(lost, "correction")
        )),
        None => say(
            "Nobody can say whether there were newer corrections. If you corrected something after that day, look at it \
             again. A stick that was written later has them too: decks-library fetch STICK",
        ),
    }
    match lost_lists {
        Some(0) => {}
        Some(lost) => say(format!(
            "{} that you made can't be read any more. When the backup has it, it is as it was on that day.",
            count(lost, "playlist")
        )),
        None => say("Nobody can say whether playlists that you made after that day are lost. Look at them again."),
    }
    say("The library from before is kept beside it. Now type: decks-library prepare");
    Ok(if [lost, lost_lists].iter().flatten().any(|lost| *lost > 0) { End::Look } else { End::Good })
}
