//! Looks for music in a folder. It analyses nothing, and only reads what is new or has changed (rule A10).

use crate::home::{ids, path, today};
use crate::missing::{came_back, hidden, single_files, take_over};
use crate::{Home, Problem, Scan, lists};
use decks_analyse::{Identity, MUSIC, identify};
use decks_types::AudioId;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::DirEntry;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// What was read is saved this often, so that a crash after an hour doesn't lose the hour.
const SAVE: Duration = Duration::from_secs(3);
/// Some disks only write down every second one of the seconds.
const YOUNG: u64 = 3_000_000_000;

/// When all four are the same, it is the same file with the same sound: the size, the time of the last change, the time
/// of the last change of its entry on the disk, and its place there. No program can set the third one back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stamp {
    size: i64,
    modified: i64,
    entry: i64,
    inode: i64,
}

impl Stamp {
    /// Doesn't open the file. `None` when it isn't there.
    pub(crate) fn of(file: &Path) -> Option<Stamp> {
        let about = std::fs::metadata(file).ok().filter(|about| about.is_file())?;
        let time = |seconds: i64, rest: i64| seconds.wrapping_mul(1_000_000_000).wrapping_add(rest);
        Some(Stamp {
            size: about.size() as i64,
            modified: time(about.mtime(), about.mtime_nsec()),
            entry: time(about.ctime(), about.ctime_nsec()),
            inode: about.ino() as i64,
        })
    }

    /// For writing down. A file that was changed a moment ago can change again without another time. So we don't trust
    /// it yet, and it is read again the next time.
    fn when_old_enough(mut self) -> Stamp {
        let now = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos() as i64);
        if now.abs_diff(self.entry) < YOUNG {
            self.entry = 0;
        }
        self
    }

    /// From four columns.
    pub(crate) fn read(row: &Row, from: usize) -> rusqlite::Result<Stamp> {
        let [size, modified, entry, inode] = [0, 1, 2, 3].map(|n| row.get(from + n));
        Ok(Stamp { size: size?, modified: modified?, entry: entry?, inode: inode? })
    }
}

/// A file as we know it from the last look.
struct Known {
    id: AudioId,
    there: bool,
    stamp: Stamp,
}

/// What reading one file gave.
struct Fresh {
    path: PathBuf,
    /// Taken before reading. When the file changes while we read it, the next look sees it.
    stamp: Option<Stamp>,
    found: Result<Identity, String>,
}

/// Whether this folder can't be read, or has nothing in it.
fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).map_or(true, |mut inside| inside.next().is_none())
}

/// The place of this folder on its disk.
fn inode(folder: &Path) -> Option<i64> {
    std::fs::metadata(folder).ok().map(|about| about.ino() as i64)
}

/// Says whether a file is in an added folder that isn't there now, or that is empty and isn't the folder that we know:
/// that is what is left where a disk was. Its disk may not be connected, so nobody knows whether the file still exists.
/// That counts too when another added folder around that one is there. A folder that the owner emptied is still the same.
pub(crate) fn away(db: &Connection, but: Option<&Path>) -> Result<impl Fn(&Path) -> bool + use<>, Problem> {
    let mut rows = db.prepare("SELECT path, inode FROM folders")?;
    let rows = rows.query_map([], |row| Ok((path(row, 0)?, row.get::<_, Option<i64>>(1)?)))?;
    let mut folders = rows.collect::<Result<Vec<_>, _>>()?;
    folders.retain(|(folder, known)| {
        let was_emptied = || std::fs::read_dir(folder).is_ok() && known.is_some() && inode(folder) == *known;
        Some(folder.as_path()) != but && is_empty(folder) && !was_emptied()
    });
    Ok(move |file: &Path| folders.iter().any(|(folder, _)| file.starts_with(folder)))
}

impl Home {
    /// Whether this folder was added, had songs at the last look, and its disk may not be connected now. Looking through
    /// it would say that all of its songs are gone.
    pub fn is_away(&self, folder: &Path) -> Result<bool, Problem> {
        let real = folder.canonicalize().unwrap_or_else(|_| whole(folder));
        if !is_empty(&real) {
            return Ok(false);
        }
        let away = away(&self.db, None)?;
        Ok(self.files()?.values().flatten().any(|file| file.starts_with(&real) && away(file)))
    }

    /// Adds this folder, and looks for music and playlists in it and in all folders in it. `all`: reads every file, also
    /// those that look the same as the last time. `tell` hears how many files are done, and how many there are.
    pub fn scan(
        &mut self,
        folder: &Path,
        all: bool,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize),
    ) -> Result<Scan, Problem> {
        let cant = |err| Problem(format!("The folder {} can't be read: {err}.", folder.display()));
        let folder = folder.canonicalize().map_err(cant)?;
        std::fs::read_dir(&folder).map_err(cant)?;
        self.backup_if_due()?;
        let (mut scan, mut music, mut m3us) = (Scan::default(), Vec::new(), Vec::new());
        look(&folder, stop, &mut music, &mut m3us, &mut scan.unreadable);
        if stop.load(Ordering::Relaxed) {
            return Ok(Scan { stopped: true, ..Scan::default() });
        }
        self.read(Some(&folder), &music, &m3us, scan, all, stop, tell)
    }

    /// Adds these files alone, without the folders that they are in (rule M6). The rest is as in `scan`. For one in a
    /// folder that was added, look through that folder.
    pub fn scan_files(
        &mut self,
        files: &[PathBuf],
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize),
    ) -> Result<Scan, Problem> {
        self.backup_if_due()?;
        let (mut scan, mut music) = (Scan::default(), Vec::new());
        for file in files {
            let file = file.canonicalize().unwrap_or_else(|_| whole(file));
            match why_not(&file) {
                None => music.push(file),
                Some(why) => scan.unreadable.push((file, why)),
            }
        }
        self.read(None, &music, &[], scan, false, stop, tell)
    }

    /// Reads those of this music that are new or have changed. `folder`: the one that they were found in. Without one,
    /// each of them was added alone.
    #[allow(clippy::too_many_arguments)]
    fn read(
        &mut self,
        folder: Option<&Path>,
        music: &[PathBuf],
        m3us: &[PathBuf],
        mut scan: Scan,
        all: bool,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize),
    ) -> Result<Scan, Problem> {
        let before = self.db.total_changes();
        let (known, broken) = (self.known_files()?, self.broken_files()?);
        let mut had: HashMap<AudioId, HashSet<&Path>> = HashMap::new();
        for (path, file) in &known {
            had.entry(file.id).or_default().insert(path);
        }
        // Files that are there, and the song in each. And the files that we didn't come to.
        let (mut seen, mut later): (HashMap<&Path, AudioId>, HashSet<&Path>) = Default::default();
        let (mut fresh, mut saved, mut same) = (Vec::new(), Instant::now(), 0);
        for (done, file) in music.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                later.extend(music[done..].iter().map(PathBuf::as_path));
                scan.stopped = true;
                break;
            }
            tell(done, music.len());
            let stamp = Stamp::of(file);
            match (known.get(file), broken.get(file)) {
                (_, Some((old, why))) if !all && stamp.as_ref() == Some(old) => {
                    scan.unreadable.push((file.clone(), why.clone()));
                    continue;
                }
                (Some(old), None) if !all && stamp.as_ref() == Some(&old.stamp) => {
                    seen.insert(file, old.id);
                    continue;
                }
                _ => {}
            }
            let found = identify(file);
            match &found {
                Ok(now) => drop(seen.insert(file, now.id)),
                Err(why) => scan.unreadable.push((file.clone(), why.clone())),
            }
            fresh.push(Fresh { path: file.clone(), stamp: stamp.map(Stamp::when_old_enough), found });
            if saved.elapsed() > SAVE {
                same += self.save_files(folder, &mut fresh, &mut scan.new)?;
                saved = Instant::now();
            }
        }
        same += self.save_files(folder, &mut fresh, &mut scan.new)?;
        if !scan.stopped {
            tell(music.len(), music.len());
        }
        scan.unreadable.sort();

        let change = self.write()?;
        let away = away(&change, folder)?;
        // Songs in files that weren't there at the last look.
        let was_there = |path: &Path, id| known.get(path).is_some_and(|file| file.there && file.id == id);
        let found = seen.iter().filter(|(path, id)| !was_there(path, **id)).map(|(_, id)| *id);
        let found: HashSet<AudioId> = found.collect();
        // Songs that got a file or lost one.
        let mut touched: HashSet<AudioId> = HashSet::new();
        for (path, file) in &known {
            let now = match seen.get(path.as_path()) {
                Some(id) => {
                    if *id != file.id {
                        touched.insert(file.id);
                    }
                    true
                }
                None if later.contains(path.as_path()) => continue,
                // In other folders, we only look whether it is still there. When its folder isn't there, nobody knows,
                // and it stays as it was. Unless its song was found in a new place: then the folder has moved.
                None => {
                    let still = folder.is_none_or(|folder| !path.starts_with(folder)) && path.is_file();
                    file.there && (still || away(path) && !found.contains(&file.id))
                }
            };
            if now != file.there {
                // The path may hold another song since a moment ago. Then this line is about that one.
                let sql = "UPDATE files SET there = ? WHERE path = ? AND id = ?";
                change.execute(sql, params![now, path.as_os_str().as_bytes(), file.id.0])?;
                touched.insert(file.id);
            }
        }
        // A song has moved when it has a new file, and none of its older ones is left. Otherwise this is a copy.
        let old = |id: &AudioId, path: &Path| had.get(id).is_some_and(|old| old.contains(path));
        let fresh: BTreeSet<AudioId> = seen.iter().filter(|(path, id)| !old(id, path)).map(|(_, id)| *id).collect();
        let mut left = change.prepare("SELECT path FROM files WHERE id = ? AND there")?;
        for id in fresh.into_iter().filter(|id| !scan.new.contains(id)) {
            let left = left.query_map([id.0], |row| path(row, 0))?.collect::<Result<Vec<_>, _>>()?;
            if !left.iter().any(|path| old(&id, path)) {
                scan.moved.push(id);
            }
        }
        drop(left);
        for id in touched {
            tags_of_the_first(&change, id)?;
        }
        take_over(&change, folder, seen.keys().copied())?;
        came_back(&change)?;
        if let Some(folder) = folder {
            lists::look_again(&change, folder, m3us, &away, &mut scan)?;
        }
        if scan.stopped {
            // Some of them may lead to files that we didn't come to.
            scan.missing.clear();
        }
        scan.gone = gone(&change)?;
        change.commit()?;
        scan.changed = self.db.total_changes() != before + same;
        Ok(scan)
    }

    /// The folders that were added.
    pub fn folders(&self) -> Result<Vec<PathBuf>, Problem> {
        folders(&self.db)
    }

    /// Takes the folder out of the library. Its songs count as gone. Nothing is deleted, on the disk or here, so all is
    /// known again when the folder is added again.
    pub fn forget_folder(&mut self, folder: &Path) -> Result<(), Problem> {
        self.backup_if_due()?;
        // The folder itself may be gone already.
        let real = folder.canonicalize().unwrap_or_else(|_| whole(folder));
        let change = self.write()?;
        let mut done = 0;
        for one in [&whole(folder), &real] {
            done += change.execute("DELETE FROM folders WHERE path = ?", [one.as_os_str().as_bytes()])?;
        }
        if done == 0 {
            return Err(Problem(format!("The folder {} isn't in the library.", folder.display())));
        }
        let (others, alone) = (folders(&change)?, single_files(&change)?);
        let mut rows = change.prepare("SELECT path FROM files WHERE there")?;
        let files = rows.query_map([], |row| path(row, 0))?.collect::<Result<Vec<_>, _>>()?;
        drop(rows);
        // A folder can be inside another one that was added too.
        let stays = |file: &PathBuf| others.iter().any(|other| file.starts_with(other)) || alone.contains(file);
        for file in files.iter().filter(|file| !stays(file)) {
            change.execute("UPDATE files SET there = 0 WHERE path = ?", [file.as_os_str().as_bytes()])?;
        }
        Ok(change.commit()?)
    }

    fn known_files(&self) -> Result<HashMap<PathBuf, Known>, Problem> {
        let mut rows = self.db.prepare("SELECT path, id, there, size, modified, entry, inode FROM files")?;
        let rows = rows.query_map([], |row| {
            Ok((path(row, 0)?, Known { id: AudioId(row.get(1)?), there: row.get(2)?, stamp: Stamp::read(row, 3)? }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn broken_files(&self) -> Result<HashMap<PathBuf, (Stamp, String)>, Problem> {
        // Another decoder may be able to read them.
        let sql = "SELECT path, why, size, modified, entry, inode FROM unreadable WHERE decoder = ?";
        let mut rows = self.db.prepare(sql)?;
        let rows = rows.query_map([self.decoder], |row| Ok((path(row, 0)?, (Stamp::read(row, 2)?, row.get(1)?))))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Saves what was read, and empties the list. Songs that nobody knew go into `new`.
    /// Returns how many files say the same as before: only the time of the look is new there.
    fn save_files(
        &mut self,
        folder: Option<&Path>,
        fresh: &mut Vec<Fresh>,
        new: &mut Vec<AudioId>,
    ) -> Result<u64, Problem> {
        let (decoder, today, mut same) = (self.decoder, today(), 0);
        let change = self.write()?;
        if let Some(folder) = folder {
            let sql = "INSERT INTO folders (path, inode) VALUES (?, ?)
                       ON CONFLICT (path) DO UPDATE SET inode = excluded.inode WHERE excluded.inode != inode
                       OR inode IS NULL AND excluded.inode IS NOT NULL";
            let inode = inode(folder).filter(|_| !is_empty(folder));
            change.execute(sql, params![folder.as_os_str().as_bytes(), inode])?;
        }
        for Fresh { path, stamp, found } in fresh.drain(..) {
            let name = path.as_os_str().as_bytes();
            change.prepare_cached("DELETE FROM unreadable WHERE path = ?")?.execute([name])?;
            let old = change
                .prepare_cached("SELECT id FROM files WHERE path = ?")?
                .query_row([name], |row| Ok(AudioId(row.get(0)?)))
                .optional()?;
            let now = match found {
                Ok(now) => now,
                Err(why) => {
                    // It doesn't hold the old song any more, or nobody can say.
                    change.prepare_cached("UPDATE files SET there = 0, entry = 0 WHERE path = ?")?.execute([name])?;
                    // A file that can't even be opened may be fine the next time.
                    if let Some(s) = stamp.filter(|_| std::fs::File::open(&path).is_ok()) {
                        change
                            .prepare_cached("INSERT INTO unreadable VALUES (?, ?, ?, ?, ?, ?, ?)")?
                            .execute(params![name, why, decoder, s.size, s.modified, s.entry, s.inode])?;
                    }
                    continue;
                }
            };
            let added = change
                .prepare_cached(
                    "INSERT OR IGNORE INTO songs (id, added, title, artist, album, genre, seconds)
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )?
                .execute(params![now.id.0, today, now.title, now.artist, now.album, now.genre, now.seconds])?;
            if added > 0 {
                new.push(now.id);
            }
            // The file of another song that takes the old name isn't the file that was found first.
            if old.is_some_and(|old| old != now.id) {
                change.prepare_cached("DELETE FROM files WHERE path = ?")?.execute([name])?;
            }
            // It vanished while we looked. The next look decides.
            let Some(s) = stamp else { continue };
            let written = change
                .prepare_cached(
                    "INSERT INTO files (path, id, there, title, artist, album, genre, seconds, size, modified, entry,
                     inode) VALUES (?, ?, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (path) DO UPDATE SET there = 1, title = excluded.title, artist = excluded.artist,
                     album = excluded.album, genre = excluded.genre, seconds = excluded.seconds, size = excluded.size,
                     modified = excluded.modified, entry = excluded.entry, inode = excluded.inode
                     WHERE (there, title, artist, album, genre, seconds) IS NOT
                     (1, excluded.title, excluded.artist, excluded.album, excluded.genre, excluded.seconds)",
                )?
                .execute(params![
                    name,
                    now.id.0,
                    now.title,
                    now.artist,
                    now.album,
                    now.genre,
                    now.seconds,
                    s.size,
                    s.modified,
                    s.entry,
                    s.inode
                ])?;
            if written == 0 {
                let sql = "UPDATE files SET size = ?, modified = ?, entry = ?, inode = ? WHERE path = ?";
                let row = params![s.size, s.modified, s.entry, s.inode, name];
                same += change.prepare_cached(sql)?.execute(row)? as u64;
            }
            tags_of_the_first(&change, now.id)?;
        }
        change.commit()?;
        Ok(same)
    }
}

pub(crate) fn folders(db: &Connection) -> Result<Vec<PathBuf>, Problem> {
    let mut rows = db.prepare("SELECT path FROM folders ORDER BY nr")?;
    Ok(rows.query_map([], |row| path(row, 0))?.collect::<Result<_, _>>()?)
}

/// Two files with the same sound can have different tags. Those of the one that was found first count (rule I2).
fn tags_of_the_first(change: &Connection, id: AudioId) -> rusqlite::Result<()> {
    let first = "FROM files WHERE id = ?1 AND there ORDER BY nr LIMIT 1";
    change
        .prepare_cached(&format!(
            "UPDATE songs SET (title, artist, album, genre, seconds) = (SELECT title, artist, album, genre, seconds {first})
             WHERE id = ?1 AND EXISTS (SELECT 1 {first})
             AND (title, artist, album, genre, seconds) IS NOT (SELECT title, artist, album, genre, seconds {first})"
        ))?
        .execute([id.0])
        .map(drop)
}

/// Known songs without a file, except those that the owner took out.
fn gone(change: &Connection) -> rusqlite::Result<Vec<AudioId>> {
    let mut there = ids(change, "SELECT id FROM files WHERE there")?;
    there.extend(hidden(change)?);
    let mut all = change.prepare("SELECT id FROM songs ORDER BY nr")?;
    let all = all.query_map([], |row| Ok(AudioId(row.get(0)?)))?;
    all.filter(|id| id.as_ref().map_or(true, |id| !there.contains(id))).collect()
}

/// The path from the top of the disk, without a `/` at its end. It doesn't have to exist.
pub(crate) fn whole(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or(path.into()).components().collect()
}

/// Music that we can't read. The owner has to hear why it isn't there.
const OTHERS: [&str; 14] =
    ["ogg", "oga", "opus", "wma", "aifc", "m4p", "m4b", "ape", "wv", "mpc", "dsf", "dff", "mp2", "mka"];

/// The end of its name, in small letters.
fn ending(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn is_music(path: &Path) -> bool {
    MUSIC.contains(&ending(path).as_str())
}

/// Why this name of a file that is there says that we don't read it, when it is music.
fn other_kind(path: &Path) -> Option<String> {
    let other = OTHERS.iter().find(|other| ending(path) == **other)?;
    Some(format!("This is a kind of music file that we don't read: {}.", other.to_uppercase()))
}

/// Why a file that the owner chose alone can't be added. The owner meant this one, so there is always a reason.
fn why_not(file: &Path) -> Option<String> {
    let Ok(about) = std::fs::metadata(file) else { return Some("This file isn't there.".into()) };
    if !about.is_file() {
        return Some("This is no file.".into());
    }
    if is_music(file) {
        return None;
    }
    let list = "A playlist file needs its songs around it. Add the folder that it is in.";
    let is_list = is_m3u(file).then(|| list.into());
    Some(is_list.or_else(|| other_kind(file)).unwrap_or_else(|| "This isn't music.".into()))
}

fn is_m3u(path: &Path) -> bool {
    ["m3u", "m3u8"].contains(&ending(path).as_str())
}

/// All music and M3U files, in the order of their names. What looks like music and isn't taken goes to `unreadable`. A
/// link to a folder isn't followed: it could lead back.
fn look(
    folder: &Path,
    stop: &AtomicBool,
    music: &mut Vec<PathBuf>,
    m3us: &mut Vec<PathBuf>,
    unreadable: &mut Vec<(PathBuf, String)>,
) {
    let entries = std::fs::read_dir(folder).and_then(|all| all.collect::<Result<Vec<_>, _>>());
    let mut entries = match entries {
        Ok(entries) => entries,
        Err(err) => return unreadable.push((folder.into(), format!("This folder can't be read: {err}."))),
    };
    entries.sort_by_key(|entry| entry.file_name());
    // The music on a stick that we wrote is a copy.
    let is_ours = |entry: &DirEntry| entry.file_name().as_bytes().starts_with(b"LIBRARY.");
    if folder.file_name().is_some_and(|name| name == "DECKS") && entries.iter().any(is_ours) {
        return;
    }
    for entry in entries {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let (name, path) = (entry.file_name(), entry.path());
        // A Mac hides these. `...And Justice` is a name like any other.
        if name.as_bytes().starts_with(b".") && !name.as_bytes().starts_with(b"..") {
            let inside = Path::new(OsStr::from_bytes(&name.as_bytes()[1..])).with_extension("");
            if ending(&path) == "icloud" && is_music(&inside) {
                let why = "This song is in iCloud and not on this disk. Download it first.";
                unreadable.push((folder.join(inside), why.into()));
            } else if is_music(&path) && path.is_file() && !name.as_bytes().starts_with(b"._") {
                // A name with `._` is no music: a Mac writes such a file next to the real one on some disks.
                let why = "Its name begins with a dot, so it is hidden. Give it another name.";
                unreadable.push((path, why.into()));
            }
            continue;
        }
        let kind = entry.file_type().ok();
        let is_link = kind.is_some_and(|kind| kind.is_symlink());
        // For a link, what it leads to.
        let kind = if is_link { std::fs::metadata(&path).ok().map(|about| about.file_type()) } else { kind };
        let wanted = is_music(&path) || is_m3u(&path);
        match kind {
            Some(kind) if kind.is_dir() && is_link => {
                let why = "This is a link to a folder, and links aren't followed. Look through that folder itself.";
                unreadable.push((path, why.into()));
            }
            Some(kind) if kind.is_dir() => look(&path, stop, music, m3us, unreadable),
            Some(kind) if kind.is_file() && is_music(&path) => music.push(path),
            Some(kind) if kind.is_file() && wanted => m3us.push(path),
            Some(kind) if kind.is_file() => {
                if let Some(why) = other_kind(&path) {
                    unreadable.push((path, why));
                }
            }
            // Opening a pipe waits for ever.
            Some(_) if wanted => unreadable.push((path, "This is no file.".into())),
            None if wanted => unreadable.push((path, "This link leads nowhere, or the file can't be read.".into())),
            _ => {}
        }
    }
}
