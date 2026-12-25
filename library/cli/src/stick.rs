//! Everything with a stick.

use crate::args::Args;
use crate::show::{self, Progress, clean, count, every, few, say, size, warn};
use crate::{End, open, open_or_begin, songs};
use decks_stick::{Ready, Stick};
use decks_store::search::Memory;
use decks_store::{Checked, Step};
use decks_sync::{Now, Problem, Took, Wish, take_from_stick, write_stick};
use decks_types::{AudioId, Library};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub fn sticks(args: &Args) -> Result<End, Problem> {
    args.only(&[])?;
    let all = Stick::all()?;
    for stick in &all {
        let about = stick.about();
        say(format!(
            "{}   {}, {} free of {}   {}",
            clean(&about.name),
            about.format,
            size(about.free),
            size(about.size),
            clean(&about.folder.display().to_string())
        ));
        if let Some(why) = stick.why_not() {
            say(format!("  {why}"));
        }
    }
    if all.is_empty() {
        say("There is no stick, no card and no outside disk.");
    }
    Ok(End::Good)
}

/// The stick with this name or this top folder.
fn stick(said: &str, image: bool) -> Result<Stick, Problem> {
    if image {
        return Ok(Stick::test_image(Path::new(said))?);
    }
    if !said.contains('/') {
        let mut named = Stick::all()?.into_iter().filter(|stick| stick.about().name == said);
        match (named.next(), named.next()) {
            (Some(stick), None) => return Ok(stick),
            (Some(_), Some(_)) => {
                return Err(Problem(format!(
                    "Two sticks have the name \"{said}\". Type the folder of the one you mean."
                )));
            }
            _ => {}
        }
    }
    if !Path::new(said).is_dir() {
        return Err(Problem(format!("There is no stick \"{said}\". Type `decks-library sticks`.")));
    }
    Ok(Stick::at(Path::new(said))?)
}

/// The top folder of a stick, for a command that only reads. A stick is taken off and mounted again first, so that what
/// we read comes from the stick and not from the memory of the computer. Any other folder is read as it is.
fn top(args: &Args, said: &str) -> Result<PathBuf, Problem> {
    let folder = Path::new(said);
    match stick(said, args.has("test-image")) {
        _ if args.has("test-folder") => Ok(folder.into()),
        Ok(stick) => Ok(stick.again()?.about().folder.clone()),
        Err(_) if folder.join(decks_stick::FOLDER).is_dir() => Ok(folder.into()),
        Err(problem) => Err(problem),
    }
}

pub fn write(args: &Args, stop: &AtomicBool) -> Result<End, Problem> {
    args.only(&["playlist", "repair-files", "remove-songs", "in-parts", "keep-in", "test-folder", "test-image"])?;
    let said = args.one("the name or the folder of the stick")?;
    let mut home = open(args)?;
    let lists = home.playlists()?;
    let playlists = args.every("playlist").into_iter();
    let playlists = playlists.map(|name| Ok(songs::playlist(&lists, &name, |list| &list.0)?.0.clone()));
    let playlists = playlists.collect::<Result<Vec<_>, Problem>>()?;
    let wish = Wish {
        playlists: (!playlists.is_empty()).then_some(playlists),
        repair_files: args.has("repair-files"),
        remove_songs: args.has("remove-songs"),
        may_go: None,
        whole: !args.has("in-parts"),
        leave: 0,
    };
    let ready = if args.has("test-folder") {
        Ready::test_folder(Path::new(said))?
    } else {
        let stick = stick(said, args.has("test-image"))?;
        if let Some(why) = stick.why_not() {
            return Err(why.into());
        }
        say(format!("Repairing \"{}\" before anything is written. Leave it in.", clean(&stick.about().name)));
        stick.make_ready()?
    };

    let mut progress = Progress::new();
    let mut told: HashSet<AudioId> = HashSet::new();
    let wrote = write_stick(&mut home, ready, &wish, stop, &mut |now| match now {
        Now::Took(took) => tell_took(took),
        Now::Going(songs) => {
            told.extend(songs.iter().map(|song| song.id));
            let names = songs.iter().map(|song| show::name(song)).collect();
            every("on the stick will be taken away, because not in what you write now", "song", names);
        }
        Now::Reading { done, of } => progress.tell(|| format!("Reading the music on the stick: {done} of {of}")),
        Now::Filling(Step::Looking { done, of }) => progress.tell(|| format!("Looking at the stick: {done} of {of}")),
        Now::Filling(Step::Copying { title, number, of, bytes, of_bytes }) => {
            let left = progress.left(bytes, of_bytes);
            progress.tell(|| format!("Copying: {number} of {of}{left}  {title}"));
        }
        Now::Filling(Step::Removing { done, of }) => progress.tell(|| format!("Taking away old files: {done} of {of}")),
        Now::Filling(Step::Publishing) => progress.tell(|| "Writing the library".into()),
        Now::Checking { done, of } => progress.tell(|| format!("Reading the stick again: {done} of {of}")),
    });
    progress.end();
    let wrote = wrote.map_err(|Problem(text)| {
        Problem(format!("{text}\nThe stick is not finished. Once this is solved, the same command goes on from there."))
    })?;

    let filled = &wrote.filled;
    let entries = home.entries()?;
    let mut names: HashMap<AudioId, String> = HashMap::new();
    for song in wrote.took.library.iter().flat_map(|library| &library.songs).chain(entries.iter().map(|one| &one.song))
    {
        names.insert(song.id, show::name(song));
    }
    let name = |id: &AudioId| names.get(id).cloned().unwrap_or_else(|| show::short(*id));
    say(format!(
        "On the stick: {} and {}. Copied now: {} ({}). There already: {}. Old files taken away: {}.",
        count(filled.library.songs.len(), "song"),
        count(filled.library.playlists.len(), "playlist"),
        filled.copied,
        size(filled.bytes),
        filled.kept,
        filled.removed
    ));
    let failed = filled.failed.iter().map(|(id, why)| format!("{}: {}", name(id), clean(why)));
    few("not on the stick, because the copy failed", "song", failed.collect());
    let on_stick: HashSet<AudioId> = filled.library.songs.iter().map(|song| song.id).collect();
    // The library from before can still have them, when that one stays.
    let left_out = wrote.left_out.iter().filter(|id| !on_stick.contains(id)).map(name).collect();
    few("not on the stick, because the file has changed or is gone. Type `prepare` first", "song", left_out);
    let went = wrote.went.iter().filter(|id| !told.contains(id)).map(name).collect();
    every("not on the stick now, and there before", "song", went);
    let waiting = entries.iter().filter(|one| on_stick.contains(&one.song.id));
    let waiting = waiting.filter(|one| one.missing.iter().any(|(_, why)| why.is_none())).count();
    if waiting > 0 {
        say(format!(
            "Not analysed completely: {} on the stick. The player can't show all beats, keys and waveforms. Type \
             `decks-library prepare`, and then this command again.",
            count(waiting, "song")
        ));
    }
    if filled.missing > 0 {
        say(format!("Not everything fits. {} more must be free.", size(filled.missing)));
    }
    // First, because nobody can use what isn't there, also when it was there before.
    if let Some(checked) = wrote.checked.as_ref().filter(|checked| !checked.stopped && !wrote.all_there) {
        tell_wrong(checked, &name);
        if filled.old_stays {
            say(
                "Nothing changed for the player, because not everything new is there. But it can't play all of what was on \
                 the stick before. Solve what is said above, and type the same command again. With --in-parts the player \
                 gets now what is there already.",
            );
            return Ok(End::Look);
        }
        say(
            "The stick didn't keep everything that was written on it. Type the same command with --repair-files. When it \
             happens again, take another stick.",
        );
        return Ok(End::Look);
    }
    if filled.old_stays {
        say(
            "Nothing changed for the player: it still finds what was on the stick before, because not everything new is \
             there. The same command goes on from here. With --in-parts the player gets what is there already.",
        );
        return Ok(if filled.stopped { End::Stopped } else { End::Look });
    }
    if filled.stopped {
        say("Stopped. What is on the stick is complete and can be used. The same command goes on from here.");
        return Ok(End::Stopped);
    }
    let complete = filled.failed.is_empty() && wrote.left_out.is_empty() && filled.missing == 0 && waiting == 0;
    let Some(checked) = &wrote.checked else { return Ok(End::Stopped) };
    if checked.stopped {
        say("Stopped before everything was read again. To do it later: decks-library check STICK");
        return Ok(End::Stopped);
    }
    say("The stick was read again, and everything is there.");
    if !args.has("keep-in") && !wrote.stick.is_test() {
        wrote.stick.eject()?;
        say("You can take the stick out.");
    }
    Ok(if complete { End::Good } else { End::Look })
}

/// Says it before anything is cleared from the stick (rule N4).
fn tell_took(took: &Took) {
    match took.new.len() {
        // A FAT32 stick can lose our whole folder when it can't be read for a moment, and then it looks like a new one.
        0 if took.library.is_none() && !took.damaged => say(
            "There is no library on this stick. If there was one before, the stick has lost it, and also what you corrected \
             on a player since the last time.",
        ),
        0 => say("There are no new corrections on the stick."),
        new => say(format!("Taken from the stick: {}.", count(new, "new correction"))),
    }
    if took.lost > 0 {
        say(format!(
            "{} on the stick can't be read any more, and nobody knows which songs they were about. If you corrected \
             something on a player since the last time, look at it again.",
            count(took.lost, "damaged correction")
        ));
    }
    match (took.damaged, &took.library) {
        (true, Some(_)) => say("The newest library on the stick was damaged. The one before it was still good."),
        (true, None) => say("The library on the stick was damaged."),
        _ => {}
    }
}

pub fn fetch(args: &Args) -> Result<End, Problem> {
    args.only(&["test-folder", "test-image"])?;
    let mut home = open_or_begin(args)?;
    let took = take_from_stick(&mut home, &top(args, args.one("the name or the folder of the stick")?)?)?;
    tell_took(&took);
    let entries = home.entries()?;
    for one in &took.new {
        let entry = entries.iter().find(|entry| entry.song.id == one.id);
        let name = entry.map_or(format!("{} (a song that isn't here)", show::short(one.id)), |e| show::name(&e.song));
        say(format!("  {name}: {}", show::what(&one.what)));
    }
    if !home.disagreements()?.is_empty() {
        say("Two devices said different things about the same song: decks-library disagreements");
    }
    Ok(if took.lost > 0 || took.damaged { End::Look } else { End::Good })
}

fn tell_wrong(checked: &Checked, name: &dyn Fn(&AudioId) -> String) {
    if checked.read.older {
        say("The newest library is damaged. This is about the one before it.");
    }
    for (id, wrong) in &checked.music {
        say(format!("  The music of {}: {wrong}", name(id)));
    }
    for (id, wrong) in &checked.waves {
        say(format!("  The waveform of {}: {wrong}", name(id)));
    }
    if checked.lost_corrections > 0 {
        say(format!("  {} can't be read any more", count(checked.lost_corrections, "correction")));
    }
}

pub fn check(args: &Args, stop: &AtomicBool) -> Result<End, Problem> {
    args.only(&["deep", "test-folder", "test-image"])?;
    let top = top(args, args.one("the name or the folder of the stick")?)?;
    let mut progress = Progress::new();
    let checked = decks_store::check(&top, args.has("deep"), stop, &mut |done, of| {
        let left = progress.left(done as u64, of as u64);
        progress.tell(|| format!("Reading: {done} of {}{left}", count(of, "song")));
    });
    progress.end();
    let checked = checked?;
    let library = &checked.read.library;
    let names: HashMap<AudioId, String> = library.songs.iter().map(|song| (song.id, show::name(song))).collect();
    let notes = decks_store::corrections::read(&top)?.all.len();
    say(format!(
        "{}, {} and {}. {} of players wait on it.",
        count(library.songs.len(), "song"),
        count(library.playlists.len(), "playlist"),
        count(library.corrections.len(), "correction"),
        count(notes, "correction")
    ));
    tell_wrong(&checked, &|id| names.get(id).cloned().unwrap_or_else(|| show::short(*id)));
    let mut good = checked.is_good();
    let without = checked.without_wave.iter().map(|id| names.get(id).cloned().unwrap_or_else(|| show::short(*id)));
    few("without a waveform on the stick", "song", without.collect());
    // The library on this Mac may not even exist yet.
    if let Ok(home) = open(args) {
        match home.stick_number(library.stick)? {
            None => say("This Mac never finished writing this stick."),
            Some(last) if last > library.number => {
                say("This isn't the library that this Mac wrote last on it. It is an older one.");
                good = false;
            }
            // A program that was killed couldn't write down that it had written.
            Some(last) if last < library.number => say(
                "It was written again after this Mac finished it the last time: by another Mac, or by a program that was \
                 stopped in the middle.",
            ),
            Some(_) => {}
        }
    }
    if checked.stopped {
        say("Stopped before everything was read.");
        return Ok(End::Stopped);
    }
    if good && !checked.without_wave.is_empty() {
        say("Everything else is there. For the waveforms: decks-library prepare, and then decks-library write STICK");
        return Ok(End::Look);
    }
    match (good, args.has("deep")) {
        (true, true) => say("Everything is there, and all music is exactly what was written."),
        (true, false) => say("Everything is there. To read all of the music too: --deep"),
        _ => say("To make it good again: decks-library write STICK --repair-files"),
    }
    Ok(if good { End::Good } else { End::Look })
}

pub fn find(args: &Args, words: &[String]) -> Result<End, Problem> {
    // Every song on a stick has its file, so `--all` changes nothing.
    args.only(&["bpm", "goes-with", "check", "sort", "playlist", "limit", "all", "test-folder", "test-image"])?;
    let (said, words) = words
        .split_first()
        .ok_or_else(|| Problem("Type the name or the folder of the stick after `find`, and then the words.".into()))?;
    let mut ask = songs::ask(args, words)?;
    let limit = std::mem::replace(&mut ask.limit, usize::MAX);
    let top = top(args, said)?;
    let read = decks_store::read(&top)?;
    if read.older {
        warn("The newest library on the stick is damaged. This is the one before it.");
    }
    let mut library: Library = read.library;
    if let Some(name) = args.get("playlist") {
        let list = songs::playlist(&library.playlists, name, |list| &list.name)?;
        let mut once = HashSet::new();
        let songs = list.songs.iter().filter(|at| once.insert(**at)).filter_map(|at| library.songs.get(*at as usize));
        library.songs = songs.cloned().collect();
    }
    let shown = library.shown(&decks_store::corrections::read(&top)?.all);
    let mut hits = Memory::new(&library, &shown)?.find(&ask).songs;
    let reasons = |at: &u32| match args.has("check") {
        true => show::doubts(&library.songs[*at as usize], &shown[*at as usize]),
        false => Vec::new(),
    };
    hits.retain(|at| !args.has("check") || !reasons(at).is_empty());
    if args.has("playlist") && !args.has("sort") {
        // The songs are in the order of the playlist.
        hits.sort_unstable();
    }
    for at in hits.iter().take(limit) {
        say(show::noted(&library.songs[*at as usize], &shown[*at as usize], &reasons(at)));
    }
    let more = if hits.len() > limit { format!(", and {limit} of them are shown") } else { String::new() };
    warn(format!("{}{more}", count(hits.len(), "song")));
    Ok(End::Good)
}
