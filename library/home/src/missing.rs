//! Files that were added alone, songs without a file, and what the owner takes out of the library (rules M6 to M8).
//!
//! Nothing here deletes a song, a correction or a place in a playlist. A song that is taken out is only hidden, and it is
//! there again as soon as a look finds its file.

use crate::home::{ids, path};
use crate::scan::{folders, whole};
use crate::{Home, Problem};
use decks_types::AudioId;
use rusqlite::{Connection, params};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Older programs don't know these tables, and leave them alone. For them, a song that was taken out is one without a
/// file, and one that was added alone is there until they look for it. So they need no new number for the format.
const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS single_files (path BLOB PRIMARY KEY) STRICT;
    CREATE TABLE IF NOT EXISTS taken_out (id BLOB PRIMARY KEY) STRICT;
";

fn has_tables(db: &Connection) -> rusqlite::Result<bool> {
    let sql = "SELECT count(*) = 2 FROM sqlite_schema WHERE type = 'table' AND name IN ('single_files', 'taken_out')";
    db.query_row(sql, [], |row| row.get(0))
}

/// The files that were added alone.
pub(crate) fn single_files(db: &Connection) -> rusqlite::Result<HashSet<PathBuf>> {
    if !has_tables(db)? {
        return Ok(HashSet::new());
    }
    db.prepare("SELECT path FROM single_files")?.query_map([], |row| path(row, 0))?.collect()
}

pub(crate) fn add_single<'a>(change: &Connection, files: impl Iterator<Item = &'a Path>) -> rusqlite::Result<()> {
    change.execute_batch(TABLES)?;
    let mut add = change.prepare("INSERT OR IGNORE INTO single_files VALUES (?)")?;
    for file in files {
        add.execute([file.as_os_str().as_bytes()])?;
    }
    Ok(())
}

/// At the end of a look that found these files. Without a folder, each of them was added alone. A folder takes over those
/// that were added alone before, and so does another file of the same song.
pub(crate) fn take_over<'a>(
    change: &Connection,
    folder: Option<&Path>,
    found: impl Iterator<Item = &'a Path>,
) -> Result<(), Problem> {
    let folders = folders(change)?;
    if folder.is_none() {
        add_single(change, found.filter(|file| !folders.iter().any(|folder| file.starts_with(folder))))?;
    }
    if !has_tables(change)? {
        return Ok(());
    }
    for file in single_files(change)?.iter().filter(|file| folders.iter().any(|folder| file.starts_with(folder))) {
        change.execute("DELETE FROM single_files WHERE path = ?", [file.as_os_str().as_bytes()])?;
    }
    let sql = "DELETE FROM single_files WHERE path IN
               (SELECT path FROM files WHERE NOT there AND id IN (SELECT id FROM files WHERE there))";
    change.execute(sql, [])?;
    Ok(())
}

/// Songs that the owner took out and that have no file.
pub(crate) fn hidden(db: &Connection) -> rusqlite::Result<BTreeSet<AudioId>> {
    if !has_tables(db)? {
        return Ok(BTreeSet::new());
    }
    ids(db, "SELECT id FROM taken_out WHERE id NOT IN (SELECT id FROM files WHERE there)")
}

/// Songs whose file was found again belong to the library like all others. When the file goes once more, the owner hears
/// of it again.
pub(crate) fn came_back(change: &Connection) -> rusqlite::Result<()> {
    if has_tables(change)? {
        change.execute("DELETE FROM taken_out WHERE id IN (SELECT id FROM files WHERE there)", [])?;
    }
    Ok(())
}

impl Home {
    /// The files that were added alone, by name, also those that are gone.
    pub fn single_files(&self) -> Result<Vec<PathBuf>, Problem> {
        let mut files: Vec<PathBuf> = single_files(&self.db)?.into_iter().collect();
        files.sort();
        Ok(files)
    }

    /// The places where the files of songs were that aren't there any more, by song, the last one first. A song can have
    /// another file that is there. When another song has taken the place of its file, nobody knows a place.
    pub fn last_places(&self) -> Result<HashMap<AudioId, Vec<PathBuf>>, Problem> {
        let mut rows = self.db.prepare("SELECT id, path FROM files WHERE NOT there ORDER BY nr DESC")?;
        let mut rows = rows.query([])?;
        let mut places: HashMap<AudioId, Vec<PathBuf>> = HashMap::new();
        while let Some(row) = rows.next()? {
            places.entry(AudioId(row.get(0)?)).or_default().push(path(row, 1)?);
        }
        Ok(places)
    }

    /// Takes a folder out of the library, with those that were added inside it, or a file that was added alone. Its songs
    /// go too, except those with a file somewhere else. Returns them. No file is touched, and all is known again when it
    /// is added again.
    pub fn leave(&mut self, place: &Path) -> Result<Vec<AudioId>, Problem> {
        self.backup_if_due()?;
        // It may be gone already.
        let names = [whole(place), place.canonicalize().unwrap_or_else(|_| whole(place))];
        let is_in = |path: &PathBuf| names.iter().any(|name| path.starts_with(name));
        let change = self.write()?;
        change.execute_batch(TABLES)?;
        let mut done = 0;
        for folder in folders(&change)?.iter().filter(|path| is_in(path)) {
            done += change.execute("DELETE FROM folders WHERE path = ?", [folder.as_os_str().as_bytes()])?;
        }
        for file in single_files(&change)?.iter().filter(|path| is_in(path)) {
            done += change.execute("DELETE FROM single_files WHERE path = ?", [file.as_os_str().as_bytes()])?;
        }
        if done == 0 {
            return Err(Problem(format!("{} isn't in the library.", place.display())));
        }
        let others = folders(&change)?;
        let mut rows = change.prepare("SELECT path, id FROM files ORDER BY nr")?;
        let files = rows.query_map([], |row| Ok((path(row, 0)?, AudioId(row.get(1)?))))?;
        let files = files.collect::<Result<Vec<_>, _>>()?;
        drop(rows);
        let mut songs = Vec::new();
        for (file, id) in files {
            if is_in(&file) && !others.iter().any(|other| file.starts_with(other)) {
                change.execute("UPDATE files SET there = 0 WHERE path = ?", [file.as_os_str().as_bytes()])?;
                songs.push(id);
            }
        }
        let gone = take_out(&change, &songs)?;
        change.commit()?;
        Ok(gone)
    }

    /// Takes songs out whose files are gone. One that has a file now stays, because the next look would find it again.
    /// Returns those that are out.
    pub fn take_out(&mut self, songs: &[AudioId]) -> Result<Vec<AudioId>, Problem> {
        let files = self.files()?;
        let there = |id: &AudioId| files.get(id).is_some_and(|files| files.iter().any(|file| file.is_file()));
        let songs: Vec<AudioId> = songs.iter().copied().filter(|id| !there(id)).collect();
        self.backup_if_due()?;
        let change = self.write()?;
        change.execute_batch(TABLES)?;
        for id in &songs {
            change.execute("UPDATE files SET there = 0 WHERE id = ?", [id.0])?;
        }
        let gone = take_out(&change, &songs)?;
        change.commit()?;
        Ok(gone)
    }

    /// Takes that back. They are songs without a file again.
    pub fn take_in(&mut self, songs: &[AudioId]) -> Result<(), Problem> {
        self.backup_if_due()?;
        let change = self.write()?;
        change.execute_batch(TABLES)?;
        for id in songs {
            change.execute("DELETE FROM taken_out WHERE id = ?", [id.0])?;
        }
        Ok(change.commit()?)
    }
}

/// Those of these songs that the library knows and that have no file. Each of them once.
fn take_out(change: &Connection, songs: &[AudioId]) -> rusqlite::Result<Vec<AudioId>> {
    let sql = "INSERT OR IGNORE INTO taken_out SELECT id FROM songs WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM files WHERE id = ?1 AND there)";
    let mut add = change.prepare(sql)?;
    let mut gone = Vec::new();
    for id in songs {
        if add.execute(params![id.0])? > 0 {
            gone.push(*id);
        }
    }
    Ok(gone)
}
