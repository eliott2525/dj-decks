//! A test export: the owner's tracks in a new folder on this Mac, laid out like a stick, so that the player can be tried
//! without one. [`write_stick`] does the work, exactly as for `decks-library write FOLDER --test-folder`.
//!
//! It is written and read again inside our own folder first. Only a finished export goes to the folder that the owner
//! chose, in one step that never replaces anything. So after a cancel, an error or a power cut, nothing is there.
//!
//! The page never names a place. It gives back the numbers of the tracks and of the folder that the owner saw, and both
//! are checked again. No path in this module leads to a disk other than the one with the library.
#[cfg(test)]
mod tests;

use decks_home::Home;
use decks_store::{Ready, Step};
use decks_sync::{Now, Wish, write_stick};
use decks_types::AudioId;
use rustix::fs::{AtFlags, CWD, Mode, RenameFlags};
use rustix::io::Errno;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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
}

/// What the owner saw before saying yes.
struct Tracks {
    number: u64,
    /// `None` for all music.
    playlist: Option<String>,
    ids: Vec<AudioId>,
    bytes: u64,
}

impl Exports {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.into(), last: 0, tracks: None, place: None }
    }

    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// How much an export would copy, and which tracks can't come along. It only reads.
    pub fn tracks(&mut self, args: &Value) -> Result<Value, String> {
        self.tracks = None;
        let playlist = args["playlist"].as_str().map(String::from);
        let home = Home::open(&self.dir).map_err(|why| why.0)?;
        let (ids, bytes) = load(&home, playlist.as_deref())?;
        let wanted: Option<HashSet<AudioId>> = match &playlist {
            Some(name) => {
                let lists = home.playlists().map_err(|why| why.0)?;
                Some(lists.into_iter().filter(|list| list.0 == *name).flat_map(|list| list.1).collect())
            }
            None => None,
        };
        let there: HashSet<_> = ids.iter().collect();
        let (mut missing, mut without_beats) = (Vec::new(), 0);
        for entry in home.entries().map_err(|why| why.0)? {
            if there.contains(&entry.song.id) {
                without_beats += usize::from(entry.shown.grid.is_none());
            } else if wanted.as_ref().is_none_or(|wanted| wanted.contains(&entry.song.id)) {
                missing.push(name(&entry.song));
            }
        }
        let number = self.number();
        let answer = json!({
            "number": number, "tracks": ids.len(), "bytes": bytes, "missing": missing, "withoutBeats": without_beats
        });
        self.tracks = Some(Tracks { number, playlist, ids, bytes });
        Ok(answer)
    }

    /// The folder that the owner picked in the Mac's own panel. `None` when the panel was dismissed.
    pub fn choose(&mut self, picked: Option<&Path>) -> Result<Value, String> {
        let Some(picked) = picked else { return Ok(Value::Null) };
        self.place = None;
        let home = Home::open(&self.dir).map_err(|why| why.0)?;
        let music = crate::library::prepare::folders(&self.dir, &home)?;
        let number = self.number();
        let place = Place::choose(number, picked, &self.dir, &music)?;
        let answer = json!({"number": number, "folder": place.path.to_string_lossy(), "name": place.name});
        self.place = Some(place);
        Ok(answer)
    }

    /// Copies the tracks. Either the finished export is in the new folder afterwards, or there is no new folder.
    pub fn start(&self, args: &Value, stop: &AtomicBool, progress: &mut dyn FnMut(Value)) -> Result<Value, String> {
        let tracks = self.tracks.as_ref().filter(|tracks| args["tracks"] == tracks.number);
        let place = self.place.as_ref().filter(|place| args["place"] == place.number);
        let (Some(tracks), Some(place)) = (tracks, place) else {
            return Err("Look at the tracks and choose a folder again. Nothing was created.".into());
        };
        let nothing = |why: String| format!("{why} Nothing was created.");
        let mut home = Home::open(&self.dir).map_err(|why| why.0)?;
        // Nothing else can export, analyse or look through folders until the end.
        let _busy = home.busy().map_err(|why| why.0)?;
        sweep(&self.dir).map_err(|err| nothing(format!("An older unfinished export can't be removed: {err}.")))?;
        place.check()?;
        let (ids, bytes) = load(&home, tracks.playlist.as_deref())?;
        if (&ids, bytes) != (&tracks.ids, tracks.bytes) {
            return Err(nothing("The tracks have changed since you looked at them. Look again.".into()));
        }
        if ids.is_empty() {
            return Err(nothing("There are no tracks to export.".into()));
        }
        place.has_room(bytes, ROOM)?;

        let work = Unfinished::new(&self.dir).map_err(|err| nothing(format!("Decks can't write: {err}.")))?;
        let stopped = || stop.load(Ordering::Relaxed);
        let mut tell = seldom(progress);
        let wish = Wish { playlists: tracks.playlist.clone().map(|name| vec![name]), ..Wish::default() };
        let ready = Ready::test_folder(&work.0).map_err(|why| nothing(why.0))?;
        let wrote = write_stick(&mut home, ready, &wish, stop, &mut |now| match now {
            Now::Filling(Step::Copying { title, number, of, .. }) => tell("Copying", number - 1, of, title),
            Now::Checking { done, of } => tell("Checking", done, of, ""),
            _ => {}
        })
        .map_err(|why| nothing(why.0.replace("The stick", "The new folder")))?;
        if stopped() {
            return Ok(json!({"stopped": true}));
        }
        let filled = &wrote.filled;
        if filled.missing > 0 {
            return Err(nothing("There is no room for all of the tracks on this Mac.".into()));
        }
        let names: HashMap<_, _> =
            home.entries().map_err(|why| why.0)?.into_iter().map(|entry| (entry.song.id, name(&entry.song))).collect();
        let called = |id: &AudioId| names.get(id).cloned().unwrap_or_else(|| id.to_string());
        let mut failed: Vec<_> = filled.failed.iter().map(|(id, why)| format!("{}: {why}", called(id))).collect();
        // Those that were missing already are on the list that the owner has seen.
        let gone = wrote.left_out.iter().filter(|id| ids.contains(id));
        failed.extend(gone.map(|id| format!("{}: The file is gone or has changed.", called(id))));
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
}

/// The songs that would be written now, and the bytes of their files.
fn load(home: &Home, playlist: Option<&str>) -> Result<(Vec<AudioId>, u64), String> {
    let playlist = playlist.map(|name| [name.to_string()]);
    let pack = home.pack(playlist.as_ref().map(|names| &names[..])).map_err(|why| why.0)?;
    let bytes = pack.files.iter().filter_map(|file| file.metadata().ok()).map(|about| about.len()).sum();
    Ok((pack.library.songs.iter().map(|song| song.id).collect(), bytes))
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
    /// Of the folder that the export makes in it.
    name: String,
}

impl Place {
    fn choose(number: u64, picked: &Path, dir: &Path, music: &[PathBuf]) -> Result<Self, String> {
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
        let place = Self { number, name: free_name(&held)?, path, held };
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
        if !is_free(&self.held, &self.name)? {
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

    fn has_room(&self, bytes: u64, more: u64) -> Result<(), String> {
        let room = rustix::fs::fstatvfs(&self.held).map_err(|err| format!("The free room isn't known: {err}."))?;
        let free = room.f_bavail * room.f_frsize;
        let needed = bytes.saturating_add(more);
        if needed > free {
            let missing = (needed - free) as f64 / 1e9;
            return Err(format!(
                "There isn't enough room on this Mac. Free {missing:.1} GB more. Nothing was created."
            ));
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
