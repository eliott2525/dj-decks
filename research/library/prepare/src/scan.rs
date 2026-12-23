//! Looks for music in a folder. It analyses nothing.

use crate::batch::stamp;
use crate::master::{path, write};
use crate::{Identity, Master, Problem, Scan, identify};
use library_types::AudioId;
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::{HashMap, HashSet};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The endings of the files that the decoder can read.
const MUSIC: [&str; 9] = ["mp3", "m4a", "mp4", "aac", "flac", "wav", "wave", "aif", "aiff"];

/// A file in the folder, with its stamp and the song in it.
struct Seen {
    path: PathBuf,
    stamp: (i64, i64),
    now: Identity,
}

impl Master {
    /// Looks for music in this folder and all folders in it. It analyses nothing.
    pub fn scan(&mut self, folder: &Path) -> Result<Scan, Problem> {
        let cant = |err| Problem(format!("The folder {} can't be read: {err}.", folder.display()));
        let folder = folder.canonicalize().map_err(cant)?;
        std::fs::read_dir(&folder).map_err(cant)?;
        let mut scan = Scan::default();
        let mut files = Vec::new();
        look(&folder, &mut files, &mut scan.unreadable);
        // The long part. Until here, nothing was written.
        let mut seen: Vec<Seen> = Vec::new();
        for file in files {
            // Taken first. When the file changes while we read it, `library` sees it.
            let stamp = stamp(&file).unwrap_or_default();
            match identify(&file) {
                Ok(now) => seen.push(Seen { path: file, stamp, now }),
                Err(why) => scan.unreadable.push((file, why)),
            }
        }
        scan.unreadable.sort();
        let change = write(&mut self.db)?;
        compare(&change, &folder, seen, &mut scan)?;
        change.commit()?;
        Ok(scan)
    }
}

/// All files with a known ending, in the order of their names. A link to a folder isn't followed: it could lead back.
fn look(folder: &Path, files: &mut Vec<PathBuf>, unreadable: &mut Vec<(PathBuf, String)>) {
    let entries = std::fs::read_dir(folder).and_then(|all| all.collect::<Result<Vec<_>, _>>());
    let mut paths: Vec<PathBuf> = match entries {
        Ok(entries) => entries.iter().map(|entry| entry.path()).collect(),
        Err(err) => return unreadable.push((folder.into(), format!("This folder can't be read: {err}."))),
    };
    paths.sort();
    for path in paths {
        // A Mac writes hidden files like `._song.mp3` next to the real ones on some disks.
        if path.file_name().is_none_or(|name| name.as_bytes().starts_with(b".")) {
            continue;
        }
        let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if path.is_dir() && !path.is_symlink() {
            look(&path, files, unreadable);
        } else if MUSIC.contains(&ending.as_str()) && !path.is_dir() {
            files.push(path);
        }
    }
}

/// Compares what is there with what was there the last time.
fn compare(change: &Transaction, folder: &Path, seen: Vec<Seen>, scan: &mut Scan) -> Result<(), rusqlite::Error> {
    let today = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs() / 86_400) as u32;
    // Which files each known song had, as far as we know.
    let mut had: HashMap<AudioId, HashSet<PathBuf>> = HashMap::new();
    let mut before = change.prepare("SELECT id, path FROM files")?;
    for file in before.query_map([], |row| Ok((AudioId(row.get(0)?), path(row, 1)?)))? {
        let (id, path) = file?;
        had.entry(id).or_default().insert(path);
    }
    // A file in this folder that we don't see now is gone. In other folders, we only look whether it is still there.
    for path in had.values().flatten() {
        if path.starts_with(folder) || !path.is_file() {
            change.execute("UPDATE files SET there = 0 WHERE path = ?", [path.as_os_str().as_bytes()])?;
        }
    }

    let mut maybe_moved = Vec::new();
    for Seen { path, stamp, now } in &seen {
        let known = change.query_row("SELECT 1 FROM songs WHERE id = ?", [now.id.0], |_| Ok(())).optional()?;
        if known.is_none() {
            change.execute(
                "INSERT INTO songs (id, added, title, artist, album, genre, seconds) VALUES (?, ?, '', '', '', '', 0)",
                params![now.id.0, today],
            )?;
            scan.new.push(now.id);
        } else if !scan.new.contains(&now.id) && !had.get(&now.id).is_some_and(|files| files.contains(path)) {
            maybe_moved.push(now.id);
        }
        // A file keeps the folder that it was first found in, so that its place on a stick stays.
        change.execute(
            "INSERT INTO files (path, folder, id, there, size, changed) VALUES (?, ?, ?, 1, ?, ?)
             ON CONFLICT (path) DO UPDATE SET id = excluded.id, there = 1, size = excluded.size,
             changed = excluded.changed",
            params![path.as_os_str().as_bytes(), folder.as_os_str().as_bytes(), now.id.0, stamp.0, stamp.1],
        )?;
    }

    // The song has moved when none of its older files is left. Otherwise this is a copy.
    let mut files = change.prepare("SELECT path FROM files WHERE id = ? AND there ORDER BY nr")?;
    let mut done = HashSet::new();
    let by_path: HashMap<&Path, &Identity> = seen.iter().map(|seen| (seen.path.as_path(), &seen.now)).collect();
    for Seen { now, .. } in seen.iter().filter(|seen| done.insert(seen.now.id)) {
        let left = files.query_map([now.id.0], |row| path(row, 0))?.collect::<Result<Vec<_>, _>>()?;
        let old = had.get(&now.id);
        if maybe_moved.contains(&now.id) && !left.iter().any(|path| old.is_some_and(|old| old.contains(path))) {
            scan.moved.push(now.id);
        }
        // Two copies can have different tags. The ones of the first file count, as in `library`.
        if let Some(now) = left.first().and_then(|first| by_path.get(first.as_path())) {
            change.execute(
                "UPDATE songs SET title = ?, artist = ?, album = ?, genre = ?, seconds = ? WHERE id = ?",
                params![now.title, now.artist, now.album, now.genre, now.seconds, now.id.0],
            )?;
        }
    }
    let gone = "SELECT id FROM songs s WHERE NOT EXISTS (SELECT 1 FROM files f WHERE f.id = s.id AND f.there)
                ORDER BY nr";
    let mut gone = change.prepare(gone)?;
    scan.gone = gone.query_map([], |row| Ok(AudioId(row.get(0)?)))?.collect::<Result<_, _>>()?;
    Ok(())
}
