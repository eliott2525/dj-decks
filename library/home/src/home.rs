//! The two files, and what the owner sees of them.
//!
//! What programs found is in the table `answers`, and what the owner said is in `corrections`. Nothing copies from one
//! to the other. SQLite itself refuses to change or delete a correction: see the three triggers.

use crate::backup::flush;
use crate::corrections::{all_corrections, corrections_of, grid, key, saw};
use crate::missing::hidden;
use crate::playlists::{has_table, make_table};
use crate::scan::{Stamp as FileStamp, away};
use crate::waves;
use crate::{Disagreement, Entry, Home, Pack, Problem, busy};
use decks_analyse::{DECODER, identify};
use decks_types::{AudioId, Damage, Device, Playlist, Song, Stamp, settle};
use rusqlite::{Connection, ErrorCode, Row, Transaction, TransactionBehavior, params};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub(crate) const NAME: &str = "library.sqlite";
/// Beside the library: the number of this Mac, and the largest count that it used with it. See [`claim`].
const LAST: &str = "library.last";
/// Says in the file that it is ours. "DJLB".
const OURS: i32 = 0x444a_4c42;
/// Goes up when the tables change. 1 was the trial.
const FORMAT: i32 = 2;

const TABLES: &str = "
    -- `device`: the number of this Mac. `count`: the largest count that it ever used or saw, for any song. `inode` and
    -- `born` say to which file the number belongs: see `claim`. `was N`: N was the number until this count. `rows N`:
    -- this many of the first corrections are the same, in the same rows, as in each library with the number N.
    CREATE TABLE numbers (name TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT;
    INSERT INTO numbers VALUES ('device', 0), ('count', 0), ('waves damaged', 0);

    -- The folders that the owner added. `inode`: the place on the disk, from the last look at which it wasn't empty.
    CREATE TABLE folders (nr INTEGER PRIMARY KEY, path BLOB NOT NULL UNIQUE, inode INTEGER) STRICT;

    -- Each song that was ever seen. The tags are those of its first file that is there, or was there last.
    CREATE TABLE songs (
        nr INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, added INTEGER NOT NULL, title TEXT NOT NULL,
        artist TEXT NOT NULL, album TEXT NOT NULL, genre TEXT NOT NULL, seconds REAL NOT NULL,
        silent REAL NOT NULL DEFAULT 0, cut INTEGER NOT NULL DEFAULT 0
    ) STRICT;

    -- Where the songs are. One song can have several files. `there` is 0 when the file was gone at the last look. The
    -- last four say whether it is still the same file: see `Stamp`.
    CREATE TABLE files (
        nr INTEGER PRIMARY KEY, path BLOB NOT NULL UNIQUE, id BLOB NOT NULL, there INTEGER NOT NULL,
        title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL, genre TEXT NOT NULL, seconds REAL NOT NULL,
        size INTEGER NOT NULL, modified INTEGER NOT NULL, entry INTEGER NOT NULL, inode INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX files_of_song ON files (id);

    -- Files with the name of music that hold none, so that nobody reads them again each time.
    CREATE TABLE unreadable (
        path BLOB PRIMARY KEY, why TEXT NOT NULL, decoder INTEGER NOT NULL,
        size INTEGER NOT NULL, modified INTEGER NOT NULL, entry INTEGER NOT NULL, inode INTEGER NOT NULL
    ) STRICT;

    -- M3U files, and their lines as they are. `id` is the song that a line led to the last time: it stays when the song
    -- moves.
    CREATE TABLE lists (nr INTEGER PRIMARY KEY, path BLOB NOT NULL UNIQUE) STRICT;
    CREATE TABLE lines (
        list INTEGER NOT NULL, place INTEGER NOT NULL, line BLOB NOT NULL, id BLOB, PRIMARY KEY (list, place)
    ) STRICT, WITHOUT ROWID;

    -- What programs found. Those of an older decoder stay, but don't count. The bytes of a waveform are in the other file.
    CREATE TABLE answers (
        id BLOB NOT NULL, name TEXT NOT NULL, version INTEGER NOT NULL, decoder INTEGER NOT NULL, kind TEXT NOT NULL,
        doubt INTEGER NOT NULL, bar_doubt INTEGER NOT NULL, bpm REAL, first REAL, bar INTEGER, tonic INTEGER,
        minor INTEGER, PRIMARY KEY (id, name, decoder)
    ) STRICT;
    CREATE TABLE failures (
        id BLOB NOT NULL, name TEXT NOT NULL, version INTEGER NOT NULL, decoder INTEGER NOT NULL, why TEXT NOT NULL,
        PRIMARY KEY (id, name)
    ) STRICT;

    -- Songs that are worked on now. When a program finds some at its start, the one before it died with them.
    CREATE TABLE begun (id BLOB PRIMARY KEY) STRICT;
    -- Songs that were worked on when a program died, and at how many deaths in a row until the last one.
    CREATE TABLE suspects (id BLOB PRIMARY KEY, deaths INTEGER NOT NULL) STRICT;

    -- The number of the last library that we wrote on each stick.
    CREATE TABLE sticks (stick INTEGER PRIMARY KEY, number INTEGER NOT NULL) STRICT;

    -- What the owner said. Rows are only ever added. `sum` is a checksum of the whole row.
    CREATE TABLE corrections (
        nr INTEGER PRIMARY KEY, id BLOB NOT NULL, field TEXT NOT NULL, found INTEGER NOT NULL, bpm REAL, first REAL,
        bar INTEGER, tonic INTEGER, minor INTEGER, count INTEGER NOT NULL, device INTEGER NOT NULL,
        replaces BLOB NOT NULL, decoder INTEGER NOT NULL, sum INTEGER NOT NULL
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

/// The analysers of a song that the owner hears about.
const ANALYSERS: [&str; 3] = ["beats", "key", "wave"];

pub(crate) const DAMAGED: &str = "The library file is damaged. Go back to a backup.";

/// The file itself is broken, and trying again can't help.
pub(crate) fn damaged(err: &rusqlite::Error) -> bool {
    matches!(err.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

impl From<rusqlite::Error> for Problem {
    fn from(err: rusqlite::Error) -> Problem {
        Problem(match err.sqlite_error_code() {
            _ if damaged(&err) => DAMAGED.into(),
            Some(ErrorCode::DiskFull) => "The disk is full. The last change wasn't saved.".into(),
            Some(ErrorCode::DatabaseBusy) => "Another program uses the library now. Try again.".into(),
            _ => format!("The library file can't be used: {err}."),
        })
    }
}

/// The settings of both files. Each answer must be on the disk before the next one counts. The normal journal needs no
/// second file while nobody writes, and doesn't have the rare mistake of the WAL mode before SQLite 3.51.3.
pub(crate) fn settings(db: &Connection) -> rusqlite::Result<()> {
    // Another window may be writing a correction at the same moment.
    db.busy_timeout(Duration::from_secs(10))?;
    db.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA synchronous = EXTRA; PRAGMA fullfsync = ON;")
}

/// Whose file it is, or why we can't use it. `None` when it is empty.
pub(crate) fn whose(db: &Connection) -> Result<Option<()>, Problem> {
    let number = |name| db.query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i32>(0));
    let tables: u32 = db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    match (number("application_id")?, number("user_version")?, tables) {
        (0, 0, 0) => Ok(None),
        (OURS, FORMAT, _) => Ok(Some(())),
        (OURS, format, _) if format > FORMAT => {
            Err(Problem("This library was made by a newer version of the program. Update this one.".into()))
        }
        (OURS, _, _) => Err(Problem("This library was made by the trial. This program can't read it.".into())),
        _ => Err(Problem("This file belongs to another program. It isn't a library.".into())),
    }
}

/// Opens the library in this folder, or makes a new one.
fn connect(folder: &Path) -> Result<Connection, Problem> {
    let file = folder.join(NAME);
    let mut db = Connection::open(&file)?;
    settings(&db)?;
    if whose(&db)?.is_none() {
        // An empty library would hide that something went wrong.
        if !Home::backups(folder)?.is_empty() {
            return Err(Problem("The library is gone, but there are backups. Go back to the newest one.".into()));
        }
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another program may have been faster.
        if whose(&change)?.is_none() {
            change.execute_batch(TABLES)?;
            change.execute_batch(&format!("PRAGMA application_id = {OURS}; PRAGMA user_version = {FORMAT}"))?;
        }
        change.commit()?;
    }
    if !has_table(&db)? {
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        make_table(&change)?;
        change.commit()?;
    }
    claim(&mut db, folder)?;
    Ok(db)
}

/// The number of this Mac belongs to one file. A copy of it, on another Mac or beside it, takes a new number the first
/// time that it is opened. With the same number, both could make different corrections with the same stamp (rule C5).
///
/// `cp` writes into the file that is there, so an older library that somebody puts back like that has the right place on
/// the disk. But the small file beside it knows a larger count, or another number, than the old library does.
fn claim(db: &mut Connection, folder: &Path) -> Result<(), Problem> {
    let about = std::fs::metadata(folder.join(NAME)).map_err(|_| replaced())?;
    let born = about.created().ok().and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok());
    // Not every disk knows when a file was made. The place on the disk is enough for nearly all copies.
    let own = [("inode", about.ino() as i64), ("born", born.map_or(0, |time| time.as_nanos() as i64))];
    let ours = |db: &Connection| {
        is_newest(db, folder) && own.iter().all(|(name, value)| number(db, name).ok() == Some(*value))
    };
    if !ours(db) {
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another program may have been faster.
        if !ours(&change) {
            renew(&change, folder)?;
            for (name, value) in own {
                change.execute("INSERT OR REPLACE INTO numbers VALUES (?, ?)", params![name, value])?;
            }
        }
        change.commit()?;
    }
    Ok(())
}

/// Whether the small file beside the library knows nothing newer than the library itself.
pub(crate) fn is_newest(db: &Connection, folder: &Path) -> bool {
    last(folder).is_none_or(|(device, count)| {
        number(db, "device").ok() == Some(device.0.into()) && number(db, "count").is_ok_and(|known| known >= count)
    })
}

/// Gives this Mac a new number, and goes on counting from the largest count that the library or the small file knows.
pub(crate) fn renew(change: &Connection, folder: &Path) -> Result<Device, Problem> {
    if let Some((device, count)) = last(folder) {
        was(change, device, count)?;
        saw(change, count as u64)?;
    }
    let device = new_device(change)?;
    remember_last(folder, device, number(change, "count")?)?;
    Ok(device)
}

/// What the small file beside the library says. `None` when it isn't there, or can't be read.
fn last(folder: &Path) -> Option<(Device, i64)> {
    let text = std::fs::read_to_string(folder.join(LAST)).ok()?;
    let (device, count) = text.trim_end().split_once(' ')?;
    let count = count.parse().ok().filter(|count| (0..=1 << 62).contains(count))?;
    Some((Device(device.parse().ok()?), count))
}

/// Writes it, in one step. Only for whoever writes into the library now, and before that is saved: a count that is only
/// here costs a new number after a crash, but one that is only in the library could be used twice.
pub(crate) fn remember_last(folder: &Path, device: Device, count: i64) -> Result<(), Problem> {
    let cant = |err| Problem(format!("The library can't be written, so nothing was changed: {err}."));
    let new = folder.join("library.last.new");
    let mut file = std::fs::File::create(&new).map_err(cant)?;
    writeln!(file, "{} {count}", device.0).and_then(|()| file.sync_all()).map_err(cant)?;
    std::fs::rename(new, folder.join(LAST)).map_err(cant)?;
    flush(folder)
}

/// Writes down that this was the number of this Mac until this count.
pub(crate) fn was(change: &Connection, device: Device, count: i64) -> rusqlite::Result<()> {
    let sql = "INSERT INTO numbers SELECT 'was ' || ?1, ?2 WHERE ?1 != 0
               ON CONFLICT (name) DO UPDATE SET value = max(value, excluded.value)";
    change.execute(sql, params![device.0, count]).map(drop)
}

/// The numbers that this Mac had before. With `was`: until which count. With `rows`: how many of the first corrections
/// are the same as in a library with that number.
pub(crate) fn before(db: &Connection, what: &str) -> rusqlite::Result<HashMap<Device, i64>> {
    let sql = "SELECT CAST(substr(name, length(?1) + 2) AS INTEGER), value FROM numbers WHERE name LIKE ?1 || ' %'";
    db.prepare(sql)?.query_map([what], |row| Ok((Device(row.get(0)?), row.get(1)?)))?.collect()
}

/// Writes down that this library and those with this number have the same first corrections, up to this row. What is known
/// already stays.
pub(crate) fn same_rows(change: &Connection, device: Device, rows: i64) -> rusqlite::Result<()> {
    let sql = "INSERT OR IGNORE INTO numbers SELECT 'rows ' || ?1, ?2 WHERE ?1 != 0";
    change.execute(sql, params![device.0, rows]).map(drop)
}

/// Gives this Mac a new number by chance, that no correction has (rule C5).
pub(crate) fn new_device(change: &Connection) -> Result<Device, Problem> {
    loop {
        let device = getrandom::u32().map_err(|err| Problem(format!("The system gives no random number: {err}.")))?;
        let used: bool = change.query_row(
            "SELECT EXISTS (SELECT 1 FROM corrections WHERE device = ?1) OR ?1 = 0
             OR EXISTS (SELECT 1 FROM numbers WHERE name = 'device' AND value = ?1 OR name = 'was ' || ?1)",
            [device],
            |row| row.get(0),
        )?;
        if !used {
            let old = change.query_row("SELECT value FROM numbers WHERE name = 'device'", [], |row| row.get(0))?;
            was(change, Device(old), number(change, "count")?)?;
            let rows = change.query_row("SELECT count(*) FROM corrections", [], |row| row.get(0))?;
            same_rows(change, Device(old), rows)?;
            change.execute("UPDATE numbers SET value = ? WHERE name = 'device'", [device])?;
            return Ok(Device(device));
        }
    }
}

/// The disk and the place on it. Reading them doesn't open the file: closing it would take away SQLite's locks.
fn which(file: &Path) -> Option<(u64, u64)> {
    std::fs::metadata(file).ok().map(|about| (about.dev(), about.ino()))
}

impl Home {
    /// Opens the library in this folder. Makes the folder and the files when they are missing.
    pub fn open(folder: &Path) -> Result<Home, Problem> {
        Home::open_with_decoder(folder, DECODER)
    }

    /// The same with another number for the decoder, for tests.
    pub fn open_with_decoder(folder: &Path, decoder: u32) -> Result<Home, Problem> {
        let cant = |err| Problem(format!("The folder {} can't be used: {err}.", folder.display()));
        std::fs::create_dir_all(folder).map_err(cant)?;
        let folder = folder.canonicalize().map_err(cant)?;
        let db = connect(&folder)?;
        let file = which(&folder.join(NAME)).ok_or_else(replaced)?;
        let device = db.query_row("SELECT value FROM numbers WHERE name = 'device'", [], |row| row.get(0))?;
        let waves = match waves::open(&folder) {
            Ok(db) => Some(db),
            // Nobody else may be using it when it is thrown away.
            Err(err) if waves::useless(&err) => match busy::take(&folder) {
                Ok(_busy) => Some(waves::open_or_begin(&folder)?),
                Err(_) => None,
            },
            Err(err) => return Err(err.into()),
        };
        Ok(Home { folder, db, file, waves, device: Device(device), decoder, backed_up: None, busy: Default::default() })
    }

    /// The number of this Mac.
    pub fn device(&self) -> Device {
        self.device
    }

    /// Whether this correction was made in this library, also with a number that it had before.
    pub fn made_here(&self, stamp: Stamp) -> bool {
        let until = || number(&self.db, &format!("was {}", stamp.by.0)).unwrap_or(-1);
        stamp.by == self.device || i64::try_from(stamp.count).is_ok_and(|count| count <= until())
    }

    /// Starts a change. All of it is saved with `commit`, or nothing. Nobody else can write at the same time.
    pub(crate) fn write(&mut self) -> Result<Transaction<'_>, Problem> {
        let change = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another program may have gone back to a backup. What we write into the old file would be lost.
        if which(&self.folder.join(NAME)) != Some(self.file) {
            return Err(replaced());
        }
        Ok(change)
    }

    /// Every song that was ever seen, the oldest first, also those that are gone. Without those that the owner took out,
    /// as long as they have no file (rule M7).
    pub fn entries(&self) -> Result<Vec<Entry>, Problem> {
        let hidden = hidden(&self.db)?;
        let mut entries = self.entries_of(None)?;
        entries.retain(|entry| !entry.files.is_empty() || !hidden.contains(&entry.song.id));
        Ok(entries)
    }

    /// One of them, without reading the others, also one that the owner took out.
    pub fn entry(&self, id: AudioId) -> Result<Option<Entry>, Problem> {
        Ok(self.entries_of(Some(id))?.pop())
    }

    fn entries_of(&self, one: Option<AudioId>) -> Result<Vec<Entry>, Problem> {
        // All of it from the same moment, also when another program writes.
        let _moment = self.db.unchecked_transaction()?;
        let settled = settle(&match one {
            Some(id) => corrections_of(&self.db, id)?,
            None => all_corrections(&self.db)?,
        });
        let (answered, mut files) = (self.answered(one)?, self.files_of(one)?);
        let sql = format!("SELECT id, name, why, version FROM failures WHERE {} AND decoder = ?2", only(one));
        let mut rows = self.db.prepare_cached(&sql)?;
        let rows = rows.query_map(params![one.map(|id| id.0), self.decoder], |row| {
            let whose = (AudioId(row.get(0)?), row.get::<_, String>(1)?);
            Ok((whose, (row.get::<_, String>(2)?, row.get::<_, u32>(3)?)))
        })?;
        let failures: HashMap<_, _> = rows.collect::<Result<_, _>>()?;
        let entries = self.songs(one)?.into_iter().map(|song| {
            let shown = song.shown(|field| settled.get(&(song.id, field)), self.decoder);
            let who = ANALYSERS.map(|name| (song.id, name.to_string()));
            let version = |who| answered.get(who).max(failures.get(who).map(|(_, version)| version)).copied();
            let beats_version = version(&who[0]).unwrap_or(0);
            let missing = who.into_iter().filter(|who| !answered.contains_key(who));
            let missing = missing.map(|who| (who.1.clone(), failures.get(&who).map(|(why, _)| why.clone()))).collect();
            Entry { shown, files: files.remove(&song.id).unwrap_or_default(), missing, beats_version, song }
        });
        Ok(entries.collect())
    }

    /// What a stick should get: all songs that are there, or only those of these playlists. A song whose files hold
    /// other music now, or are gone, is left out (rules I2 and A7).
    pub fn pack(&self, playlists: Option<&[String]>) -> Result<Pack, Problem> {
        // All of it from the same moment. It ends before the files are looked at, because others wait for it.
        let moment = self.db.unchecked_transaction()?;
        let (mut lists, songs, mut files) = (self.playlists()?, self.songs(None)?, self.files_with_stamps(None)?);
        // All that were ever made, and not only those that count. A player can still have one that was replaced since then,
        // and has to see that it was (rule N2a). Also those of songs that aren't on this stick.
        let corrections = all_corrections(&self.db)?;
        drop(moment);

        let mut wanted: Option<HashSet<AudioId>> = None;
        if let Some(names) = playlists {
            if let Some(name) = names.iter().find(|name| lists.iter().all(|list| list.0 != **name)) {
                return Err(Problem(format!("There is no playlist with the name \"{name}\".")));
            }
            lists.retain(|(name, _)| names.contains(name));
            wanted = Some(lists.iter().flat_map(|(_, songs)| songs).copied().collect());
        }

        let (mut pack, mut places) = (Pack::default(), HashMap::new());
        let away = away(&self.db, None)?;
        for song in songs {
            if wanted.as_ref().is_some_and(|wanted| !wanted.contains(&song.id)) {
                continue;
            }
            let Some(files) = files.remove(&song.id) else { continue };
            match files.iter().find(|(file, stamp)| holds(song.id, file, Some(stamp))) {
                Some((file, _)) => {
                    places.insert(song.id, pack.files.len() as u32);
                    pack.library.songs.push(song);
                    pack.files.push(file.clone());
                }
                None => {
                    pack.left_out.push(song.id);
                    pack.away.extend(files.iter().any(|(file, _)| away(file)).then_some(song.id));
                }
            }
        }
        pack.library.decoder = self.decoder;
        pack.library.playlists = lists
            .into_iter()
            .map(|(name, songs)| Playlist {
                name,
                songs: songs.iter().filter_map(|id| places.get(id).copied()).collect(),
            })
            .collect();
        pack.library.corrections = corrections;
        Ok(pack)
    }

    /// Whether this file still holds this song. When it looks the same as at the last look, nobody reads it.
    pub fn still(&self, id: AudioId, file: &Path) -> bool {
        let sql = "SELECT size, modified, entry, inode FROM files WHERE path = ? AND id = ?";
        let known = self.db.query_row(sql, params![file.as_os_str().as_bytes(), id.0], |row| FileStamp::read(row, 0));
        holds(id, file, known.ok().as_ref())
    }

    /// Songs about which two devices said different things (rule C7). The title is empty when we never saw the song.
    pub fn disagreements(&self) -> Result<Vec<Disagreement>, Problem> {
        let mut names = self.db.prepare("SELECT title, artist FROM songs WHERE id = ?")?;
        let settled = settle(&all_corrections(&self.db)?);
        let mut all = Vec::new();
        for ((id, _), heads) in settled.into_iter().filter(|(_, heads)| heads.disagree()) {
            let mut found = names.query([id.0])?;
            let (title, artist) = match found.next()? {
                Some(row) => (row.get(0)?, row.get(1)?),
                None => Default::default(),
            };
            all.push(Disagreement { id, title, artist, heads });
        }
        Ok(all)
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

    /// The number of the last library that we wrote on this stick.
    pub fn stick_number(&self, stick: u64) -> Result<Option<u64>, Problem> {
        Ok(sticks(&self.db)?.get(&stick).copied())
    }

    /// Remembers the number of the library that is on this stick now. It never goes down.
    pub fn wrote(&mut self, stick: u64, number: u64) -> Result<(), Problem> {
        self.backup_if_due()?;
        let change = self.write()?;
        remember_stick(&change, stick, number)?;
        Ok(change.commit()?)
    }

    /// The version of each answer that counts now, of all songs or of one. One of another decoder doesn't, and neither
    /// does a waveform without its bytes.
    pub(crate) fn answered(&self, one: Option<AudioId>) -> Result<HashMap<(AudioId, String), u32>, Problem> {
        let waves = self.with_wave(one);
        let sql = format!("SELECT id, name, version, kind FROM answers WHERE {} AND decoder = ?2", only(one));
        let mut rows = self.db.prepare_cached(&sql)?;
        let mut rows = rows.query(params![one.map(|id| id.0), self.decoder])?;
        let mut answered = HashMap::new();
        while let Some(row) = rows.next()? {
            let id = AudioId(row.get(0)?);
            if row.get_ref(3)?.as_str() != Ok("wave") || waves.contains(&id) {
                answered.insert((id, row.get(1)?), row.get(2)?);
            }
        }
        Ok(answered)
    }

    /// All songs with what programs found, the oldest first, or one of them.
    fn songs(&self, one: Option<AudioId>) -> Result<Vec<Song>, Problem> {
        let only = only(one);
        let one = one.map(|id| id.0);
        let mut rows = self.db.prepare_cached(&format!(
            "SELECT id, title, artist, album, genre, seconds, silent, cut, added FROM songs WHERE {only} ORDER BY nr"
        ))?;
        let songs = rows.query_map([one], |row| {
            Ok(Song {
                id: AudioId(row.get(0)?),
                place: String::new(),
                size: 0,
                sum: [0; 16],
                title: row.get(1)?,
                artist: row.get(2)?,
                album: row.get(3)?,
                genre: row.get(4)?,
                seconds: row.get(5)?,
                found_grid: None,
                beats_doubt: false,
                bar_doubt: false,
                found_key: None,
                key_doubt: false,
                damage: Damage { silent: row.get(6)?, cut: row.get(7)? },
                added: row.get(8)?,
            })
        })?;
        let mut songs: Vec<Song> = songs.collect::<Result<_, _>>()?;
        let places: HashMap<AudioId, usize> = songs.iter().enumerate().map(|(i, song)| (song.id, i)).collect();
        let mut rows = self.db.prepare_cached(&format!(
            "SELECT id, kind, doubt, bar_doubt, bpm, first, bar, tonic, minor FROM answers
             WHERE {only} AND decoder = ?2 AND name IN ('beats', 'key')"
        ))?;
        let mut rows = rows.query(params![one, self.decoder])?;
        while let Some(row) = rows.next()? {
            let Some(&place) = places.get(&AudioId(row.get(0)?)) else { continue };
            let song = &mut songs[place];
            match row.get_ref(1)?.as_str() {
                Ok("grid") => {
                    (song.found_grid, song.beats_doubt, song.bar_doubt) = (grid(row, 4)?, row.get(2)?, row.get(3)?);
                }
                Ok("key") => (song.found_key, song.key_doubt) = (key(row, 7)?, row.get(2)?),
                _ => {}
            }
        }
        Ok(songs)
    }

    /// The files of each song that were there at the last look, the one found first in front.
    pub(crate) fn files(&self) -> Result<HashMap<AudioId, Vec<PathBuf>>, Problem> {
        self.files_of(None)
    }

    fn files_of(&self, one: Option<AudioId>) -> Result<HashMap<AudioId, Vec<PathBuf>>, Problem> {
        let all = self.files_with_stamps(one)?.into_iter();
        Ok(all.map(|(id, files)| (id, files.into_iter().map(|file| file.0).collect())).collect())
    }

    fn files_with_stamps(&self, one: Option<AudioId>) -> Result<HashMap<AudioId, Vec<(PathBuf, FileStamp)>>, Problem> {
        let sql = format!(
            "SELECT id, path, size, modified, entry, inode FROM files WHERE {} AND there ORDER BY nr",
            only(one)
        );
        let mut rows = self.db.prepare_cached(&sql)?;
        let mut rows = rows.query([one.map(|id| id.0)])?;
        let mut files: HashMap<AudioId, Vec<(PathBuf, FileStamp)>> = HashMap::new();
        while let Some(row) = rows.next()? {
            files.entry(AudioId(row.get(0)?)).or_default().push((path(row, 1)?, FileStamp::read(row, 2)?));
        }
        Ok(files)
    }
}

/// The condition for one song, or for all. `?1` is its id, or nothing. With one condition for both, SQLite would read the
/// whole table for one song.
pub(crate) fn only(one: Option<AudioId>) -> &'static str {
    if one.is_some() { "id = ?1" } else { "?1 IS NULL" }
}

fn replaced() -> Problem {
    Problem("The library was exchanged while this program was open. Start the program again.".into())
}

/// Whether the file holds this song. `known` is its stamp from when it did.
fn holds(id: AudioId, file: &Path, known: Option<&FileStamp>) -> bool {
    let now = FileStamp::of(file);
    now.is_some() && (now.as_ref() == known || identify(file).is_ok_and(|now| now.id == id))
}

pub(crate) fn path(row: &Row, column: usize) -> rusqlite::Result<PathBuf> {
    Ok(OsString::from_vec(row.get(column)?).into())
}

/// The day, counted from 1 January 1970, in UTC.
pub(crate) fn today() -> u32 {
    SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs() / 86_400) as u32
}

pub(crate) fn number(db: &Connection, name: &str) -> rusqlite::Result<i64> {
    db.query_row("SELECT value FROM numbers WHERE name = ?", [name], |row| row.get(0))
}

pub(crate) fn sticks(db: &Connection) -> rusqlite::Result<HashMap<u64, u64>> {
    // SQLite has no numbers without a sign. The same bits come back.
    let read = |row: &Row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64));
    db.prepare("SELECT stick, number FROM sticks")?.query_map([], read)?.collect()
}

pub(crate) fn remember_stick(change: &Connection, stick: u64, number: u64) -> rusqlite::Result<()> {
    let largest = sticks(change)?.get(&stick).copied().unwrap_or(0).max(number);
    change.execute("INSERT OR REPLACE INTO sticks VALUES (?, ?)", [stick as i64, largest as i64]).map(drop)
}

/// The ids in this table.
pub(crate) fn ids(db: &Connection, sql: &str) -> rusqlite::Result<BTreeSet<AudioId>> {
    db.prepare(sql)?.query_map([], |row| Ok(AudioId(row.get(0)?)))?.collect()
}
