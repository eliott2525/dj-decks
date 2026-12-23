//! The file on the Mac, and everything in it except the analysis itself.
//!
//! What programs found is in the table `answers`, and what the owner said is in `corrections`. Nothing copies from one
//! to the other. SQLite itself refuses to change or delete a correction: see the three triggers.

use crate::batch::stamp;
use crate::{Answer, DECODER, Problem, identify};
use library_types::{AudioId, Correction, Device, Field, Grid, Key, Library, Song, What, next_count, settle};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Says in the file that it is ours. "DJLB".
const OURS: i32 = 0x444a_4c42;
/// Goes up when the tables change.
const FORMAT: i32 = 1;

const TABLES: &str = "
    CREATE TABLE numbers (name TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT;
    INSERT INTO numbers VALUES ('library', 0);

    -- Each song that was ever seen, with its tags from the last time.
    CREATE TABLE songs (
        nr INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, added INTEGER NOT NULL,
        title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL, genre TEXT NOT NULL, seconds REAL NOT NULL
    ) STRICT;

    -- Where the songs are. One song can have several files. `there` is 0 when the file was gone the last time. `size` and
    -- `changed` say whether it is still the same file.
    CREATE TABLE files (
        nr INTEGER PRIMARY KEY, path BLOB NOT NULL UNIQUE, folder BLOB NOT NULL, id BLOB NOT NULL,
        there INTEGER NOT NULL, size INTEGER NOT NULL, changed INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX files_of_song ON files (id);

    -- What programs found.
    CREATE TABLE answers (
        id BLOB NOT NULL, name TEXT NOT NULL, version INTEGER NOT NULL, decoder INTEGER NOT NULL,
        kind TEXT NOT NULL, doubt INTEGER NOT NULL, bpm REAL, first REAL, bar INTEGER, tonic INTEGER, minor INTEGER,
        wave BLOB, PRIMARY KEY (id, name)
    ) STRICT;
    CREATE TABLE failures (
        id BLOB NOT NULL, name TEXT NOT NULL, version INTEGER NOT NULL, decoder INTEGER NOT NULL, why TEXT NOT NULL,
        PRIMARY KEY (id, name)
    ) STRICT;

    -- What the owner said. Rows are only ever added.
    CREATE TABLE corrections (
        nr INTEGER PRIMARY KEY, id BLOB NOT NULL, field TEXT NOT NULL, found INTEGER NOT NULL, bpm REAL, first REAL,
        bar INTEGER, tonic INTEGER, minor INTEGER, count INTEGER NOT NULL, device INTEGER NOT NULL,
        decoder INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX corrections_of_song ON corrections (id, field);
    CREATE TRIGGER corrections_never_change BEFORE UPDATE ON corrections
        BEGIN SELECT RAISE(ABORT, 'a correction is never changed'); END;
    CREATE TRIGGER corrections_never_go BEFORE DELETE ON corrections
        BEGIN SELECT RAISE(ABORT, 'a correction is never deleted'); END;
    -- `REPLACE` deletes a row without asking the trigger above.
    CREATE TRIGGER corrections_never_replaced BEFORE INSERT ON corrections
        WHEN EXISTS (SELECT 1 FROM corrections WHERE nr = NEW.nr)
        BEGIN SELECT RAISE(ABORT, 'a correction is never replaced'); END;
";

/// The library on the Mac: one file. The stick only gets a copy.
#[derive(Debug)]
pub struct Master {
    pub(crate) db: Connection,
    device: Device,
    pub(crate) decoder: u32,
}

impl From<rusqlite::Error> for Problem {
    fn from(err: rusqlite::Error) -> Problem {
        Problem(format!("The library file can't be used: {err}."))
    }
}

impl Master {
    /// Opens the file, or makes a new one. `device` is the number of this Mac.
    pub fn open(file: &Path, device: Device) -> Result<Master, Problem> {
        Master::open_with_decoder(file, device, DECODER)
    }

    /// The same with another number for the decoder, for tests.
    pub fn open_with_decoder(file: &Path, device: Device, decoder: u32) -> Result<Master, Problem> {
        let mut db = Connection::open(file)?;
        // Another window may be writing a correction at the same moment.
        db.busy_timeout(Duration::from_secs(10))?;
        // Each answer must be on the disk before the next one counts. The normal journal needs no second file while
        // nobody writes, and doesn't have the rare mistake of the WAL mode before SQLite 3.51.3.
        db.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA synchronous = EXTRA; PRAGMA fullfsync = ON;")?;
        let change = write(&mut db)?;
        let number = |name| change.query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i32>(0));
        let tables: u32 = change.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        match (number("application_id")?, number("user_version")?, tables) {
            (0, 0, 0) => {
                change.execute_batch(TABLES)?;
                change.execute_batch(&format!("PRAGMA application_id = {OURS}; PRAGMA user_version = {FORMAT}"))?;
            }
            (OURS, FORMAT, _) => {}
            (OURS, _, _) => return Err(Problem("This library was made by a newer version of the program.".into())),
            _ => return Err(Problem("This file belongs to another program. It isn't a library.".into())),
        }
        change.commit()?;
        Ok(Master { db, device, decoder })
    }

    pub fn forget_failures(&mut self) -> Result<(), Problem> {
        self.db.execute("DELETE FROM failures", [])?;
        Ok(())
    }

    /// Writes down what the owner says.
    pub fn correct(&mut self, id: AudioId, what: What) -> Result<Correction, Problem> {
        if !possible(&what) {
            return Err(Problem(
                "The tempo must be from 1 to 1000, and the first beat can't be before the start.".into(),
            ));
        }
        let change = write(&mut self.db)?;
        let known = corrections(&change, None)?;
        let new = Correction { id, what, count: next_count(known.iter().map(|(old, _)| old)), by: self.device };
        add(&change, &new, self.decoder)?;
        change.commit()?;
        Ok(new)
    }

    /// Takes over corrections from a stick. Returns those that were new here. One with an impossible tempo is left out.
    pub fn take(&mut self, corrections: &[Correction]) -> Result<Vec<Correction>, Problem> {
        let change = write(&mut self.db)?;
        let mut new = Vec::new();
        for correction in corrections.iter().filter(|c| possible(&c.what)) {
            let known = self::corrections(&change, Some((correction.id, correction.what.field())))?;
            if known.iter().all(|(old, _)| old != correction) {
                add(&change, correction, self.decoder)?;
                new.push(*correction);
            }
        }
        change.commit()?;
        Ok(new)
    }

    /// Other songs that may be the same music in another file: same artist, same title, and a length within 2 seconds.
    /// Nothing is ever copied from one to the other without the owner. The old file may be gone already.
    pub fn look_alikes(&self, id: AudioId) -> Result<Vec<AudioId>, Problem> {
        let mut all = self.db.prepare("SELECT id, artist, title, seconds FROM songs ORDER BY nr")?;
        let plain = |text: String| text.trim().to_lowercase();
        let all = all.query_map([], |row| {
            Ok((AudioId(row.get(0)?), plain(row.get(1)?), plain(row.get(2)?), row.get::<_, f64>(3)?))
        })?;
        let all = all.collect::<Result<Vec<_>, _>>()?;
        let Some((_, artist, title, seconds)) = all.iter().find(|song| song.0 == id) else {
            return Ok(Vec::new());
        };
        let alike = all.iter().filter(|s| s.0 != id && s.1 == *artist && s.2 == *title && (s.3 - seconds).abs() <= 2.0);
        Ok(alike.map(|song| song.0).collect())
    }

    /// All songs whose file is there, for a stick. The number goes up by one each time.
    pub fn library(&mut self) -> Result<Library, Problem> {
        let change = write(&mut self.db)?;
        change.execute("UPDATE numbers SET value = value + 1 WHERE name = 'library'", [])?;
        let number: i64 = change.query_row("SELECT value FROM numbers WHERE name = 'library'", [], |row| row.get(0))?;

        let songs = songs(&change)?;
        // Also those of songs whose file is gone: a stick may only forget what is in its library.
        let corrections = settle(corrections(&change, None)?.into_iter().map(|(c, _)| c)).into_values().collect();
        change.commit()?;
        Ok(Library { number: number as u64, songs, playlists: Vec::new(), corrections })
    }

    /// The bytes of the waveform.
    pub fn wave(&self, id: AudioId) -> Result<Option<Vec<u8>>, Problem> {
        let mut rows = self.db.prepare("SELECT wave FROM answers WHERE id = ? AND name = 'wave' AND kind = 'wave'")?;
        Ok(rows.query_row([id.0], |row| row.get(0)).optional()?)
    }

    /// Every correction ever made, also those that don't count any more, oldest first.
    pub fn history(&self, id: AudioId, field: Field) -> Result<Vec<Correction>, Problem> {
        Ok(corrections(&self.db, Some((id, field)))?.into_iter().map(|(correction, _)| correction).collect())
    }

    /// Songs with a correction that counts, and that was made with another decoder. The sound may start at another
    /// moment now, so the owner should look at them. A correction that was taken back doesn't count.
    pub fn from_another_decoder(&self) -> Result<Vec<AudioId>, Problem> {
        let all = corrections(&self.db, None)?;
        let last = settle(all.iter().map(|(correction, _)| *correction));
        let old = all.iter().filter(|(c, decoder)| {
            *decoder != self.decoder
                && !matches!(c.what, What::Found(_))
                && last.get(&(c.id, c.what.field())).is_some_and(|last| last == c)
        });
        Ok(old.map(|(c, _)| c.id).collect::<BTreeSet<_>>().into_iter().collect())
    }
}

/// The songs whose file is there, with what programs found.
fn songs(db: &Connection) -> rusqlite::Result<Vec<Song>> {
    let mut found: HashMap<(AudioId, String), Answer> = HashMap::new();
    let mut rows = db.prepare(
        "SELECT id, name, kind, doubt, bpm, first, bar, tonic, minor FROM answers WHERE name IN ('beats', 'key')",
    )?;
    for row in rows.query_map([], |row| Ok(((AudioId(row.get(0)?), row.get(1)?), answer(row)?)))? {
        let (whose, answer) = row?;
        found.extend(answer.map(|answer| (whose, answer)));
    }

    let mut songs: Vec<Song> = Vec::new();
    let (mut ids, mut places) = (HashSet::new(), HashSet::new());
    let mut rows = db.prepare(
        "SELECT s.id, s.title, s.artist, s.album, s.genre, s.seconds, s.added, f.path, f.folder, f.size,
         f.changed
         FROM songs s JOIN files f ON f.id = s.id WHERE f.there ORDER BY s.nr, f.nr",
    )?;
    let mut rows = rows.query([])?;
    while let Some(row) = rows.next()? {
        let (id, file, folder) = (AudioId(row.get(0)?), path(row, 7)?, path(row, 8)?);
        // The first of its files that is really there, and still holds this song. Somebody may have put other music in its
        // place since the last scan.
        let same =
            |now| now == (row.get_unwrap(9), row.get_unwrap(10)) || identify(&file).is_ok_and(|now| now.id == id);
        if ids.contains(&id) || !stamp(&file).is_some_and(same) {
            continue;
        }
        ids.insert(id);
        let mut song = Song {
            id,
            place: place(&file, &folder),
            title: row.get(1)?,
            artist: row.get(2)?,
            album: row.get(3)?,
            genre: row.get(4)?,
            seconds: row.get(5)?,
            found_grid: None,
            grid_doubt: false,
            found_key: None,
            key_doubt: false,
            added: row.get(6)?,
        };
        // Two folders can hold files with the same name. On a stick, small and capital letters are the same too.
        let inside = song.place.clone();
        for other in 2.. {
            if places.insert(song.place.to_lowercase()) {
                break;
            }
            song.place = format!("{other}/{inside}");
        }
        if let Some(&Answer::Grid { grid, doubt }) = found.get(&(id, "beats".into())) {
            (song.found_grid, song.grid_doubt) = (grid, doubt);
        }
        if let Some(&Answer::Key { key, doubt }) = found.get(&(id, "key".into())) {
            (song.found_key, song.key_doubt) = (key, doubt);
        }
        songs.push(song);
    }
    Ok(songs)
}

/// Starts a change. All of it is saved with `commit`, or nothing. Nobody else can write at the same time.
pub(crate) fn write(db: &mut Connection) -> Result<Transaction<'_>, rusqlite::Error> {
    db.transaction_with_behavior(TransactionBehavior::Immediate)
}

/// Saves one answer, in the place of the older one, and forgets why it once failed.
pub(crate) fn save(change: &Connection, id: AudioId, who: (&str, u32, u32), answer: &Answer) -> rusqlite::Result<()> {
    let (kind, doubt, grid, key, wave) = match answer {
        Answer::Grid { grid, doubt } => ("grid", *doubt, *grid, None, None),
        Answer::Key { key, doubt } => ("key", *doubt, None, *key, None),
        Answer::Wave(bytes) => ("wave", false, None, None, Some(bytes)),
    };
    let (name, version, decoder) = who;
    change.execute("DELETE FROM failures WHERE id = ? AND name = ?", params![id.0, name])?;
    change
        .prepare_cached("INSERT OR REPLACE INTO answers VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?
        .execute(params![
            id.0,
            name,
            version,
            decoder,
            kind,
            doubt,
            grid.map(|g| g.bpm),
            grid.map(|g| g.first),
            grid.map(|g| g.bar),
            key.map(|k| k.tonic),
            key.map(|k| k.minor),
            wave
        ])
        .map(drop)
}

/// Reads an answer from the columns `kind, doubt, bpm, first, bar, tonic, minor`, from the third column on.
fn answer(row: &Row) -> rusqlite::Result<Option<Answer>> {
    let (kind, doubt): (String, bool) = (row.get(2)?, row.get(3)?);
    Ok(match kind.as_str() {
        "grid" => Some(Answer::Grid { grid: grid(row, 4)?, doubt }),
        "key" => Some(Answer::Key { key: key(row, 7)?, doubt }),
        _ => None,
    })
}

fn grid(row: &Row, from: usize) -> rusqlite::Result<Option<Grid>> {
    let Some(bpm) = row.get(from)? else { return Ok(None) };
    Ok(Some(Grid { bpm, first: row.get(from + 1)?, bar: row.get(from + 2)? }))
}

fn key(row: &Row, from: usize) -> rusqlite::Result<Option<Key>> {
    let Some(tonic) = row.get(from)? else { return Ok(None) };
    Ok(Some(Key { tonic, minor: row.get(from + 1)? }))
}

pub(crate) fn path(row: &Row, column: usize) -> rusqlite::Result<PathBuf> {
    Ok(OsString::from_vec(row.get(column)?).into())
}

/// The place inside the folder, with `/` between folders.
fn place(file: &Path, folder: &Path) -> String {
    String::from_utf8_lossy(file.strip_prefix(folder).unwrap_or(file).as_os_str().as_bytes()).into_owned()
}

/// A grid that a deck can use, or none.
pub(crate) fn usable(grid: &Option<Grid>) -> bool {
    grid.is_none_or(|g| (1.0..=1000.0).contains(&g.bpm) && g.first >= 0.0 && g.first.is_finite())
}

fn possible(what: &What) -> bool {
    if let What::Grid(grid) = what { usable(grid) } else { true }
}

fn field_name(field: Field) -> &'static str {
    match field {
        Field::Grid => "grid",
        Field::Key => "key",
    }
}

fn add(change: &Connection, new: &Correction, decoder: u32) -> rusqlite::Result<()> {
    let (grid, key) = match new.what {
        What::Grid(grid) => (grid, None),
        What::Key(key) => (None, key),
        What::Found(_) => (None, None),
    };
    change
        .prepare_cached(
            "INSERT INTO corrections (id, field, found, bpm, first, bar, tonic, minor, count, device, decoder)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )?
        .execute(params![
            new.id.0,
            field_name(new.what.field()),
            matches!(new.what, What::Found(_)),
            grid.map(|g| g.bpm),
            grid.map(|g| g.first),
            grid.map(|g| g.bar),
            key.map(|k| k.tonic),
            key.map(|k| k.minor),
            // SQLite has no numbers without a sign. The same bits come back.
            new.count as i64,
            new.by.0,
            decoder
        ])
        .map(drop)
}

/// The corrections of one field of one song, or all, with the number of the decoder. Oldest first.
fn corrections(db: &Connection, of: Option<(AudioId, Field)>) -> rusqlite::Result<Vec<(Correction, u32)>> {
    let read = |row: &Row| {
        let (id, field, found): (_, String, bool) = (AudioId(row.get(0)?), row.get(1)?, row.get(2)?);
        let field = if field == "grid" { Field::Grid } else { Field::Key };
        let what = match field {
            _ if found => What::Found(field),
            Field::Grid => What::Grid(grid(row, 3)?),
            Field::Key => What::Key(key(row, 6)?),
        };
        let correction = Correction { id, what, count: row.get::<_, i64>(8)? as u64, by: Device(row.get(9)?) };
        Ok((correction, row.get(10)?))
    };
    let columns = "SELECT id, field, found, bpm, first, bar, tonic, minor, count, device, decoder FROM corrections";
    let mut all: Vec<(Correction, u32)> = match of {
        Some((id, field)) => db
            .prepare_cached(&format!("{columns} WHERE id = ? AND field = ? ORDER BY nr"))?
            .query_map(params![id.0, field_name(field)], read)?
            .collect::<Result<_, _>>()?,
        None => db.prepare_cached(&format!("{columns} ORDER BY nr"))?.query_map([], read)?.collect::<Result<_, _>>()?,
    };
    all.sort_by_key(|(c, _)| (c.count, c.by));
    Ok(all)
}
