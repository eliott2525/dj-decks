//! A test export: the owner's tracks in a new folder on this Mac, laid out like a stick, so that the player can be tried
//! without one. [`write_stick`] does the work, exactly as for `decks-library write FOLDER --test-folder`.
//!
//! It is written and read again inside our own folder first. Only a finished export goes to the folder that the owner
//! chose, in one step that never replaces anything. So after a cancel, an error or a power cut, nothing is there.
//!
//! When the owner picks an earlier export of this Mac, that one is brought up to date in its place, as a stick will be.
//! Then the player finds what it had before until everything new is there (rule S10a of `library/SPEC.md`).
//!
//! The page never names a place. It gives back the numbers of the tracks and of the folder that the owner saw, and both
//! are checked again. No path in this file leads to a disk other than the one with the library. A stick is another matter,
//! with rules of its own: `export/stick.rs`.
mod stick;
#[cfg(test)]
mod tests;

use decks_home::{Home, Pack};
use decks_store::{Ready, Step};
use decks_sync::{Now, Wish, Wrote, write_stick};
use decks_types::{AudioId, Library};
use rustix::fs::{AtFlags, CWD, Mode, RenameFlags};
use rustix::io::Errno;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use stick::{OnStick, is_same};

/// Where an export is made, beside the library. There is at most one, because only one program can export at a time.
const UNFINISHED: &str = "unfinished-export";
/// The new folder. The next ones are called `Decks test 2`, `Decks test 3` and so on.
const NAME: &str = "Decks test";
/// A Mac without any free room works badly, so this much always stays free.
const ROOM: u64 = 1 << 30;

pub struct Exports {
    dir: PathBuf,
    /// The number of the last answer. Each answer about tracks or a folder has its own.
    last: u64,
    tracks: Option<Tracks>,
    place: Option<Place>,
    /// In the place of `place`.
    stick: Option<OnStick>,
    changes: Option<Changes>,
    /// The owner said Cancel. When Decks only quits, what was copied to a stick waits there for the next time.
    pub cancelled: Arc<AtomicBool>,
}

/// What the owner saw before saying yes.
struct Tracks {
    number: u64,
    /// `None` for all music. An export has them in the order of the library, whatever the order here.
    playlists: Option<Vec<String>>,
    ids: Vec<AudioId>,
    bytes: u64,
}

/// What the owner saw of an earlier export before it is brought up to date.
struct Changes {
    number: u64,
    tracks: u64,
    place: u64,
    /// The tracks and the playlists that will go.
    going: Vec<AudioId>,
    lists: Vec<String>,
}

/// An earlier export, what it has now, and what the owner said yes to.
struct Asked<'a> {
    tracks: &'a Tracks,
    place: &'a Place,
    before: &'a Library,
    seen: &'a Changes,
}

/// What players had written in an earlier export. It is in the library of this Mac from then on, however the update ends.
#[derive(Default)]
struct Heard {
    new: usize,
    /// So many of them can't be read any more.
    lost: usize,
}

/// About corrections that can't be read any more. An update clears them away, so the owner hears it before (rule N4).
fn lost(many: usize) -> Option<String> {
    let them = match many {
        0 => return None,
        1 => "A correction that a player wrote can't".to_string(),
        many => format!("{many} corrections that a player wrote can't"),
    };
    Some(format!("{them} be read any more. If you corrected something on a player, look at it again."))
}

impl Exports {
    pub fn new(dir: &Path) -> Self {
        let cancelled = Arc::default();
        Self { dir: dir.into(), last: 0, tracks: None, place: None, stick: None, changes: None, cancelled }
    }

    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// How much an export would copy, and which tracks can't come along. It only reads.
    pub fn tracks(&mut self, args: &Value) -> Result<Value, String> {
        (self.tracks, self.changes) = (None, None);
        let playlists = wanted(args)?;
        let home = Home::open(&self.dir).map_err(|why| why.0)?;
        let Loaded { ids, bytes, too_long, too_long_bytes, .. } = load(&home, playlists.as_deref(), None)?;
        let wanted: Option<HashSet<AudioId>> = match &playlists {
            Some(names) => {
                let lists = home.playlists().map_err(|why| why.0)?;
                Some(lists.into_iter().filter(|list| names.contains(&list.0)).flat_map(|list| list.1).collect())
            }
            None => None,
        };
        let there: HashSet<_> = ids.iter().collect();
        let (mut missing, mut long, mut without_beats) = (Vec::new(), Vec::new(), 0);
        for entry in home.entries().map_err(|why| why.0)? {
            if too_long.contains(&entry.song.id) {
                long.push(name(&entry.song));
            } else if there.contains(&entry.song.id) {
                without_beats += usize::from(entry.shown.grid.is_none());
            } else if wanted.as_ref().is_none_or(|wanted| wanted.contains(&entry.song.id)) {
                missing.push(name(&entry.song));
            }
        }
        let number = self.number();
        let answer = json!({
            "number": number, "tracks": ids.len() - too_long.len(), "bytes": bytes - too_long_bytes,
            "missing": missing, "tooLong": long, "withoutBeats": without_beats
        });
        self.tracks = Some(Tracks { number, playlists, ids, bytes });
        Ok(answer)
    }

    /// What would change in the earlier export or on the stick that was picked. It only reads.
    pub fn changes(&mut self, args: &Value) -> Result<Value, String> {
        self.changes = None;
        let tracks = self.tracks.as_ref().filter(|tracks| args["tracks"] == tracks.number).ok_or(LOOK_AGAIN)?;
        let home = Home::open(&self.dir).map_err(|why| why.0)?;
        let (changes, answer) = if let Some(stick) = self.stick.as_ref().filter(|one| args["place"] == one.number) {
            stick.changes(self.last + 1, tracks, &home)?
        } else {
            let (_, place) = self.seen(args)?;
            let none = Library::default();
            let before = place.before.as_ref().unwrap_or(&none);
            let now = load(&home, tracks.playlists.as_deref(), Some((&place.path, before)))?;
            let (changes, mut answer) = compare(self.last + 1, tracks, place.number, before, &now)?;
            if place.before.is_some() {
                let notes = decks_store::corrections::read(&place.path).map_err(|why| why.to_string())?;
                answer["lost"] = json!(lost(notes.damaged));
            }
            answer["same"] = (place.before.is_some() && !place.older && is_same(before, &now)).into();
            let free = place.free()?;
            let short = if now.new == 0 { 0 } else { (now.new_bytes + ROOM).saturating_sub(free) };
            (answer["free"], answer["short"], answer["shortAfter"]) = (json!(free), json!(short), json!(short));
            (changes, answer)
        };
        self.last += 1;
        self.changes = Some(changes);
        Ok(answer)
    }

    /// Whether this copy goes to a stick.
    pub fn is_stick(&self, args: &Value) -> bool {
        self.stick.as_ref().is_some_and(|stick| args["place"] == stick.number)
    }

    /// The tracks and the place with these numbers, when they are the last ones that the owner saw.
    fn seen(&self, args: &Value) -> Result<(&Tracks, &Place), String> {
        let tracks = self.tracks.as_ref().filter(|tracks| args["tracks"] == tracks.number);
        let place = self.place.as_ref().filter(|place| args["place"] == place.number);
        tracks.zip(place).ok_or_else(|| LOOK_AGAIN.into())
    }

    /// The folder that the owner picked in the Mac's own panel. `None` when the panel was dismissed.
    pub fn choose(&mut self, picked: Option<&Path>) -> Result<Value, String> {
        let Some(picked) = picked else { return Ok(Value::Null) };
        (self.place, self.stick, self.changes) = (None, None, None);
        let home = Home::open(&self.dir).map_err(|why| why.0)?;
        let music = crate::library::prepare::folders(&self.dir, &home)?;
        let number = self.number();
        let place = Place::choose(number, picked, &self.dir, &music, &home)?;
        let folder = if place.before.is_some() { place.path.parent().unwrap_or(&place.path) } else { &place.path };
        let mut answer = json!({"number": number, "folder": folder.to_string_lossy(), "name": place.name});
        if let Some(before) = &place.before {
            let playlists: Vec<_> = before.playlists.iter().map(|list| &list.name).collect();
            answer["update"] = json!({"tracks": before.songs.len(), "playlists": playlists, "older": place.older});
        }
        self.place = Some(place);
        Ok(answer)
    }

    /// Copies the tracks. Either the finished export is in the new folder afterwards, or there is no new folder. An earlier
    /// export has everything new afterwards, or what it had before.
    pub fn start(&self, args: &Value, stop: &AtomicBool, progress: &mut dyn FnMut(Value)) -> Result<Value, String> {
        if let Some(stick) = self.stick.as_ref().filter(|one| args["place"] == one.number) {
            return self.fill(stick, args, stop, progress);
        }
        let (tracks, place) = self.seen(args)?;
        if let Some(before) = &place.before {
            let same = |changes: &&Changes| {
                args["changes"] == changes.number && (changes.tracks, changes.place) == (tracks.number, place.number)
            };
            let seen = self.changes.as_ref().filter(same).ok_or(LOOK_AGAIN)?;
            let mut heard = Heard::default();
            let done = self.update(&Asked { tracks, place, before, seen }, &mut heard, stop, progress);
            return match done {
                Ok(mut done) => {
                    (done["corrections"], done["lost"]) = (json!(heard.new), json!(lost(heard.lost)));
                    Ok(done)
                }
                Err(why) => Err([Some(why), lost(heard.lost)].into_iter().flatten().collect::<Vec<_>>().join(" ")),
            };
        }
        let nothing = |why: String| format!("{why} Nothing was created.");
        let mut home = Home::open(&self.dir).map_err(|why| why.0)?;
        // Nothing else can export, analyse or look through folders until the end.
        let _busy = home.busy().map_err(|why| why.0)?;
        sweep(&self.dir).map_err(|err| nothing(format!("An older unfinished export can't be removed: {err}.")))?;
        place.check()?;
        let now = load(&home, tracks.playlists.as_deref(), None)?;
        if (&now.ids, now.bytes) != (&tracks.ids, tracks.bytes) {
            return Err(nothing(CHANGED.into()));
        }
        if now.ids.len() == now.too_long.len() {
            return Err(nothing("There are no tracks to export.".into()));
        }
        place.has_room(now.new_bytes, ROOM).map_err(nothing)?;

        let work = Unfinished::new(&self.dir).map_err(|err| nothing(format!("Decks can't write: {err}.")))?;
        let stopped = || stop.load(Ordering::Relaxed);
        let mut tell = seldom(progress);
        let wish = Wish { playlists: tracks.playlists.clone(), ..Wish::default() };
        let ready = Ready::test_folder(&work.0).map_err(|why| nothing(why.0))?;
        let wrote = write_stick(&mut home, ready, &wish, stop, &mut |now| tell_now(&mut tell, now))
            .map_err(|why| nothing(why.0.replace("The stick", "The new folder")))?;
        if stopped() {
            return Ok(json!({"stopped": true}));
        }
        let filled = &wrote.filled;
        if filled.missing > 0 {
            return Err(nothing("There is no room for all of the tracks on this Mac.".into()));
        }
        let failed = failed(&home, &wrote, &now)?;
        let count = filled.library.songs.len();
        if count == 0 {
            return Err(nothing(format!("No track could be copied. {}", failed.join(" "))));
        }
        // All of the music is read again and compared, and not only its length.
        let seen = decks_store::check(&work.0, true, stop, &mut |done, of| tell("Comparing", done, of, ""));
        let seen = seen.map_err(|why| nothing(why.to_string()))?;
        if seen.stopped || stopped() {
            return Ok(json!({"stopped": true}));
        }
        if !wrote.all_there || !seen.is_good() {
            return Err(nothing("The copies aren't the same as the originals. Check the disk of this Mac.".into()));
        }
        let size = filled.library.songs.iter().map(|song| song.size).sum::<u64>();
        let folder = place.receive(&work.0)?;
        Ok(json!({
            "stopped": false, "folder": folder.to_string_lossy(), "tracks": count, "bytes": size,
            "playlists": filled.library.playlists.len(), "failed": failed
        }))
    }

    /// Brings an earlier export up to date in its place, exactly as a stick would be. Until everything new is there, the
    /// player finds what it found before, so a cancel, an error or a power cut takes nothing away.
    fn update(
        &self,
        &Asked { tracks, place, before, seen }: &Asked,
        heard: &mut Heard,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(Value),
    ) -> Result<Value, String> {
        let kept = |why: String| format!("{why} “{}” still has what it had before.", place.name);
        let mut home = Home::open(&self.dir).map_err(|why| why.0)?;
        let _busy = home.busy().map_err(|why| why.0)?;
        place.check()?;
        let there: HashSet<_> = before.songs.iter().map(|song| song.id).collect();
        let now = load(&home, tracks.playlists.as_deref(), Some((&place.path, before)))?;
        if (&now.ids, now.bytes) != (&tracks.ids, tracks.bytes) || lists_going(before, &now) != seen.lists {
            return Err(kept(CHANGED.into()));
        }
        if now.ids.len() == now.too_long.len() {
            return Err(kept("There are no tracks to export.".into()));
        }

        let mut tell = seldom(progress);
        let ready = Ready::test_folder(&place.path).map_err(|why| kept(why.0))?;
        let playlists = tracks.playlists.clone();
        let may_go = Some(seen.going.clone());
        // Whether all of it fits is seen there: some of it can be here already, and old files can go for it.
        let wish = Wish { playlists, whole: true, leave: ROOM, may_go, ..Wish::default() };
        let wrote = write_stick(&mut home, ready, &wish, stop, &mut |now| {
            if let Now::Took(took) = &now {
                *heard = Heard { new: took.new.len(), lost: took.lost };
            }
            tell_now(&mut tell, now);
        });
        let wrote = wrote.map_err(|why| {
            let why = why.0.replace("The stick", "The folder");
            // An error can also come right after the new library was written.
            let now = decks_store::read(&place.path).map(|read| Library { number: before.number, ..read.library });
            // Making room writes it again with another number.
            match now {
                Ok(now) if now == *before => kept(why),
                _ => format!("{why} Look at “{}” with the player before you use it.", place.name),
            }
        })?;
        let filled = &wrote.filled;
        if filled.old_stays && filled.stopped {
            return Ok(json!({"stopped": true, "kept": place.name}));
        }
        let failed = failed(&home, &wrote, &now)?;
        if filled.old_stays {
            let why = if filled.missing > 0 {
                let missing = (filled.missing as f64 / 1e9).max(0.1);
                format!("There isn't enough room on this Mac. Free {missing:.1} GB more.")
            } else {
                format!("Not every track could be copied. {}", failed.join(" "))
            };
            // What it had can be damaged too.
            return Err(if wrote.all_there {
                kept(why)
            } else {
                format!("{why} And not all of what “{}” had before is there. Export to a new folder.", place.name)
            });
        }
        let broken = || {
            format!(
                "The copies in “{}” aren't the same as the originals. Check the disk of this Mac, and export to a new \
                 folder.",
                place.name
            )
        };
        if !wrote.all_there {
            return Err(broken());
        }
        // From here on, the new one counts.
        let seen = decks_store::check(&place.path, true, stop, &mut |done, of| tell("Comparing", done, of, ""));
        let seen = seen.map_err(|why| why.to_string())?;
        if !seen.is_good() {
            return Err(broken());
        }
        let songs = &filled.library.songs;
        // Some of them can have been copied before an earlier stop.
        let new = songs.iter().filter(|song| !there.contains(&song.id)).count();
        Ok(json!({
            "stopped": false, "updated": true, "folder": place.path.to_string_lossy(), "tracks": songs.len(),
            "bytes": songs.iter().map(|song| song.size).sum::<u64>(), "playlists": filled.library.playlists.len(),
            "new": new, "went": wrote.went.len(),
            // A cancel while it was read again: it is there, and nobody has compared all of it.
            "unchecked": seen.stopped || stop.load(Ordering::Relaxed), "failed": failed
        }))
    }
}

const LOOK_AGAIN: &str = "Look at the tracks and choose a folder again. Nothing was created.";
const CHANGED: &str = "The tracks have changed since you looked at them. Look again.";

/// The playlists that were chosen, or `None` for all music. One name alone is the older way to ask.
fn wanted(args: &Value) -> Result<Option<Vec<String>>, String> {
    if let Some(name) = args["playlist"].as_str() {
        return Ok(Some(vec![name.into()]));
    }
    let names = match &args["playlists"] {
        Value::Null => return Ok(None),
        Value::Array(names) => names.iter().map(|name| name.as_str().map(String::from)).collect::<Option<_>>(),
        _ => None,
    };
    names.map(Some).ok_or_else(|| "Choose playlists by their names.".into())
}

/// What would change, for the owner to see.
fn compare(
    number: u64,
    tracks: &Tracks,
    place: u64,
    before: &Library,
    now: &Loaded,
) -> Result<(Changes, Value), String> {
    let ids: HashSet<_> = now.ids.iter().collect();
    let going: Vec<_> = before.songs.iter().filter(|song| !ids.contains(&song.id)).collect();
    away(&going, &now.away)?;
    let lists = lists_going(before, now);
    let answer = json!({
        "number": number, "copy": now.new, "bytes": now.new_bytes, "waiting": now.waiting,
        "stay": before.songs.len() - going.len(),
        "going": going.iter().map(|song| name(song)).collect::<Vec<_>>(), "listsGoing": lists
    });
    let going = going.iter().map(|song| song.id).collect();
    Ok((Changes { number, tracks: tracks.number, place, going, lists }, answer))
}

/// The songs that would be written now.
struct Loaded {
    /// All of it, as the library gave it.
    pack: Pack,
    ids: Vec<AudioId>,
    /// Of all their files.
    bytes: u64,
    /// Songs that aren't in the earlier export and will be copied, and the bytes of their files.
    new: usize,
    new_bytes: u64,
    /// Songs that aren't in it, and whose files are there from a copy that was stopped.
    waiting: usize,
    /// Songs that no stick can hold, so they stay out, and the bytes of their files.
    too_long: HashSet<AudioId>,
    too_long_bytes: u64,
    /// The names of the playlists.
    lists: Vec<String>,
    /// Songs whose folder isn't there now.
    away: HashSet<AudioId>,
}

/// `before` is an earlier export with its folder.
fn load(home: &Home, playlists: Option<&[String]>, before: Option<(&Path, &Library)>) -> Result<Loaded, String> {
    let pack = home.pack(playlists).map_err(|why| why.0)?;
    let away = pack.away.iter().copied().collect();
    let lists = pack.library.playlists.iter().map(|list| list.name.clone()).collect();
    let there: HashSet<_> = before.iter().flat_map(|(_, library)| &library.songs).map(|song| song.id).collect();
    let (ids, too_long) = (Vec::new(), HashSet::new());
    let (bytes, new, new_bytes, waiting, too_long_bytes) = (0, 0, 0, 0, 0);
    let empty = Pack::default();
    let mut all = Loaded { pack: empty, ids, bytes, new, new_bytes, waiting, too_long, too_long_bytes, lists, away };
    for (song, file) in pack.library.songs.iter().zip(&pack.files) {
        let bytes = file.metadata().map_or(0, |about| about.len());
        all.ids.push(song.id);
        all.bytes += bytes;
        if there.contains(&song.id) {
            continue;
        }
        if bytes > decks_store::LONGEST {
            all.too_long.insert(song.id);
            all.too_long_bytes += bytes;
        } else if before.is_some_and(|(folder, _)| decks_store::waits(folder, song, file, bytes)) {
            all.waiting += 1;
        } else {
            all.new += 1;
            all.new_bytes += bytes;
        }
    }
    all.pack = pack;
    Ok(all)
}

/// The playlists of the earlier export that won't be in it any more.
fn lists_going(before: &Library, now: &Loaded) -> Vec<String> {
    before.playlists.iter().map(|list| &list.name).filter(|name| !now.lists.contains(name)).cloned().collect()
}

/// The tracks that the owner expects and that aren't there, and why. Those that were missing or too long already are on
/// the lists that the owner has seen.
fn failed(home: &Home, wrote: &Wrote, now: &Loaded) -> Result<Vec<String>, String> {
    let names: HashMap<_, _> =
        home.entries().map_err(|why| why.0)?.into_iter().map(|entry| (entry.song.id, name(&entry.song))).collect();
    let called = |id: &AudioId| names.get(id).cloned().unwrap_or_else(|| id.to_string());
    let expected = wrote.filled.failed.iter().filter(|(id, _)| !now.too_long.contains(id));
    let mut failed: Vec<_> = expected.map(|(id, why)| format!("{}: {why}", called(id))).collect();
    let gone = wrote.left_out.iter().filter(|id| now.ids.contains(id));
    failed.extend(gone.map(|id| format!("{}: The file is gone or has changed.", called(id))));
    Ok(failed)
}

/// A song that would only go because its disk isn't connected stops everything (rule S11a).
fn away(going: &[&decks_types::Song], away: &HashSet<AudioId>) -> Result<(), String> {
    match going.iter().filter(|song| away.contains(&song.id)).count() {
        0 => Ok(()),
        many => Err(format!(
            "{many} of the tracks that are there would go, because the folder with their music isn't there now. Connect \
             its disk first."
        )),
    }
}

fn tell_now(tell: &mut dyn FnMut(&str, usize, usize, &str), now: Now) {
    match now {
        Now::Filling(Step::Copying { title, number, of, .. }) => tell("Copying", number - 1, of, title),
        Now::Checking { done, of } => tell("Checking", done, of, ""),
        _ => {}
    }
}

fn name(song: &decks_types::Song) -> String {
    if song.artist.is_empty() { song.title.clone() } else { format!("{} · {}", song.artist, song.title) }
}

/// One update for each step, and at most ten in a second. Otherwise a large library floods the window.
fn seldom(send: &mut dyn FnMut(Value)) -> impl FnMut(&str, usize, usize, &str) {
    let mut last: Option<(Instant, String)> = None;
    move |stage, done, total, name| {
        if last.as_ref().is_none_or(|(time, old)| old != stage || time.elapsed() >= Duration::from_millis(100)) {
            send(json!({"stage": stage, "done": done, "total": total, "name": name}));
            last = Some((Instant::now(), stage.into()));
        }
    }
}

/// The disk and the place on it. Another folder with the same path has another one.
type Identity = (u64, u64);

fn identity(path: &Path) -> std::io::Result<Identity> {
    // Not what a link leads to: a link in the place of a folder is another thing.
    fs::symlink_metadata(path).map(|about| (about.dev(), about.ino()))
}

/// Decks was killed while it made an export. Nobody chose that place, so what is there goes, and nothing else does.
/// Only called while nothing else can export.
fn sweep(dir: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(dir.join(UNFINISHED)) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Whether something is left of an export that didn't end.
pub fn is_unfinished(dir: &Path) -> bool {
    dir.join(UNFINISHED).symlink_metadata().is_ok()
}

/// The same when Decks starts. When something else works on the library now, the next export does it.
pub fn recover(dir: &Path) {
    if is_unfinished(dir)
        && let Ok(home) = Home::open(dir)
        && let Ok(_busy) = home.busy()
    {
        let _ = sweep(dir);
    }
}

/// The export while it is made. Whatever ends it before its move, it goes.
struct Unfinished(PathBuf);

impl Unfinished {
    fn new(dir: &Path) -> std::io::Result<Self> {
        let path = dir.join(UNFINISHED);
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        // After the move, there is nothing at this path.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The folder that the owner chose. It is held open, so that another one can't take its place unnoticed.
struct Place {
    number: u64,
    path: PathBuf,
    held: File,
    /// Of the folder that the export makes in it. Of the folder itself when it is an earlier export.
    name: String,
    /// What the earlier export has now. `None` when a new folder is made.
    before: Option<Library>,
    /// The newest library in it is damaged, and `before` is the one before that.
    older: bool,
}

impl Place {
    fn choose(number: u64, picked: &Path, dir: &Path, music: &[PathBuf], home: &Home) -> Result<Self, String> {
        let cant = |err: std::io::Error| {
            let hint = if err.kind() == ErrorKind::PermissionDenied { ALLOW } else { "" };
            format!("This folder can't be used: {err}.{hint}")
        };
        let path = picked.canonicalize().map_err(cant)?;
        let held = File::open(&path).map_err(cant)?;
        let about = held.metadata().map_err(cant)?;
        if !about.is_dir() {
            return Err("Choose a folder.".into());
        }
        // A stick, an outside disk, a disk image and a disk of the network all have another number.
        if about.dev() != dir.metadata().map_err(cant)?.dev() {
            return Err("Choose a folder on this Mac's own disk. A test export never goes to a USB drive or to any \
                        other disk."
                .into());
        }
        let library = identity(&dir.canonicalize().map_err(cant)?).map_err(cant)?;
        // By identity, because a Mac takes small and large letters in a path for the same.
        let folders = music;
        let music: Vec<_> = music.iter().filter_map(|folder| identity(folder).ok()).collect();
        for folder in path.ancestors() {
            let this = identity(folder).map_err(cant)?;
            if music.contains(&this) {
                return Err(format!(
                    "{} is a music folder of your library, and the copies would be found there as new music. Choose a \
                     folder outside it.",
                    folder.display()
                ));
            }
            if this == library || is_ours(folder) {
                return Err("Decks keeps its own files in this folder. Choose another one.".into());
            }
        }
        let parts: Vec<_> = path.iter().collect();
        let cloud = |two: &[&OsStr]| two[0] == "Library" && (two[1] == "Mobile Documents" || two[1] == "CloudStorage");
        if parts.windows(2).any(cloud) || path.ancestors().any(in_icloud) {
            return Err("This folder is copied to a cloud, and your music would be too. Choose another one.".into());
        }
        let (before, older) = earlier(&path, home)?.unzip();
        if before.is_some() {
            // Its old files are taken away, and there they are the owner's own music.
            let this = identity(&path).map_err(cant)?;
            let is_here = |folder: &Path| identity(folder).is_ok_and(|one| one == this);
            let inside = |folder: &&PathBuf| folder.canonicalize().is_ok_and(|real| real.ancestors().any(is_here));
            if let Some(folder) = folders.iter().find(inside) {
                return Err(format!(
                    "{} is a music folder of your library, and it is inside this export. Choose another folder.",
                    folder.display()
                ));
            }
        }
        let own_name = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = if before.is_some() { own_name() } else { free_name(&held)? };
        let place = Self { number, name, path, held, before, older: older.unwrap_or(false) };
        place.check()?;
        place.can_be_written()?;
        Ok(place)
    }

    /// The path still leads to the folder that the owner chose, and the new name is still free.
    fn check(&self) -> Result<(), String> {
        let held = self.held.metadata().map(|about| (about.dev(), about.ino()));
        if !held.is_ok_and(|held| identity(&self.path).is_ok_and(|now| now == held)) {
            return Err("The folder that you chose was moved or replaced. Choose it again. Nothing was created.".into());
        }
        if let Some(before) = &self.before {
            if !real_folders(&self.path) || !decks_store::read(&self.path).is_ok_and(|now| now.library == *before) {
                return Err(format!("“{}” has changed since you chose it. Choose it again.", self.name));
            }
        } else if !is_free(&self.held, &self.name)? {
            return Err(self.taken());
        }
        Ok(())
    }

    fn taken(&self) -> String {
        format!("There is a “{}” in this folder now, and it stays as it is. Choose the folder again.", self.name)
    }

    /// Whether macOS lets us make a folder here. It is better to know before all music is copied.
    fn can_be_written(&self) -> Result<(), String> {
        let probe = format!(".decks-{}-{}", std::process::id(), self.number);
        let tried = rustix::fs::mkdirat(&self.held, &probe, Mode::RWXU)
            // It goes only while it is an empty folder.
            .and_then(|()| rustix::fs::unlinkat(&self.held, &probe, AtFlags::REMOVEDIR));
        tried.map_err(cant_write)
    }

    fn free(&self) -> Result<u64, String> {
        let room = rustix::fs::fstatvfs(&self.held).map_err(|err| format!("The free room isn't known: {err}."))?;
        Ok(room.f_bavail * room.f_frsize)
    }

    fn has_room(&self, bytes: u64, more: u64) -> Result<(), String> {
        let free = self.free()?;
        let needed = bytes.saturating_add(more);
        if needed > free {
            let missing = (needed - free) as f64 / 1e9;
            return Err(format!("There isn't enough room on this Mac. Free {missing:.1} GB more."));
        }
        Ok(())
    }

    /// Moves the finished export here, in one step. It never replaces or joins anything that has the name by now.
    fn receive(&self, export: &Path) -> Result<PathBuf, String> {
        self.check()?;
        self.take(export)
    }

    fn take(&self, export: &Path) -> Result<PathBuf, String> {
        let moved = identity(export).map_err(|err| format!("The export is gone: {err}. Nothing was created."))?;
        rustix::fs::renameat_with(CWD, export, &self.held, &self.name, RenameFlags::NOREPLACE).map_err(
            |err| match err {
                Errno::EXIST | Errno::NOTEMPTY => self.taken(),
                err => cant_write(err),
            },
        )?;
        let _ = self.held.sync_all();
        let folder = self.path.join(&self.name);
        if identity(&folder).is_ok_and(|now| now == moved) {
            return Ok(folder);
        }
        // Somebody moved the chosen folder in the last moment. The export went with it.
        Err(format!(
            "The export is finished, but the folder with “{}” in it was moved. Look for it in Finder.",
            self.name
        ))
    }
}

/// What is in an earlier export of this Mac, when this folder is one, and whether a newer library in it is damaged. Any
/// other library is refused: it could be somebody else's, or not readable at all.
fn earlier(folder: &Path, home: &Home) -> Result<Option<(Library, bool)>, String> {
    if !is_ours(&folder.join(decks_stick::FOLDER)) {
        return Ok(None);
    }
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let other = |why: &str| format!("There is an export in “{name}” already, and {why} Choose another folder.");
    if !real_folders(folder) {
        return Err(other("a part of it is somewhere else."));
    }
    let read = decks_store::read(folder).map_err(|_| other("it can't be read."))?;
    match home.stick_number(read.library.stick).map_err(|why| why.0)? {
        Some(_) => Ok(Some((read.library, read.older))),
        None => Err(other("this Mac didn't make it.")),
    }
}

/// Our folders in an export are folders, and no links that lead somewhere else. Otherwise we would write there.
fn real_folders(folder: &Path) -> bool {
    let ours = folder.join(decks_stick::FOLDER);
    [ours.clone(), ours.join("MUSIC"), ours.join("WAVES")].iter().all(|folder| match fs::symlink_metadata(folder) {
        Ok(about) => about.is_dir(),
        Err(err) => err.kind() == ErrorKind::NotFound,
    })
}

/// The folder `DECKS` of a stick or of an earlier export. The owner's own folder can have the same name.
fn is_ours(folder: &Path) -> bool {
    let library = |entry: fs::DirEntry| entry.file_name().as_encoded_bytes().starts_with(b"LIBRARY.");
    folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case(decks_stick::FOLDER))
        && fs::read_dir(folder).is_ok_and(|all| all.flatten().any(library))
}

/// Whether iCloud copies this folder. Desktop and Documents look like ordinary folders and can still be there.
#[cfg(target_os = "macos")]
fn in_icloud(folder: &Path) -> bool {
    use std::ffi::{CString, c_char, c_int};
    unsafe extern "C" {
        fn decks_in_cloud(folder: *const c_char) -> c_int;
    }
    let folder = CString::new(folder.as_os_str().as_encoded_bytes());
    folder.is_ok_and(|folder| unsafe { decks_in_cloud(folder.as_ptr()) } != 0)
}

#[cfg(not(target_os = "macos"))]
fn in_icloud(_: &Path) -> bool {
    false
}

const ALLOW: &str = " Choose another folder, or allow Decks in System Settings, Privacy & Security, Files and Folders.";

fn cant_write(err: Errno) -> String {
    let hint = if matches!(err, Errno::PERM | Errno::ACCESS) { ALLOW } else { "" };
    format!("Decks can't make a folder there: {err}.{hint} Nothing was created.")
}

fn is_free(folder: &File, name: &str) -> Result<bool, String> {
    match rustix::fs::statat(folder, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Ok(true),
        Ok(_) => Ok(false),
        Err(err) => Err(format!("This folder can't be read: {err}. Nothing was created.")),
    }
}

fn free_name(folder: &File) -> Result<String, String> {
    for n in 1..1000 {
        let name = if n == 1 { NAME.to_string() } else { format!("{NAME} {n}") };
        if is_free(folder, &name)? {
            return Ok(name);
        }
    }
    Err(format!("There are too many folders called “{NAME}” here. Choose another place."))
}
