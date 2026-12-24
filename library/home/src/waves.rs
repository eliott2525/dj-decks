//! The waveforms, in a file of their own. They can always be made again, so a damaged file is thrown away.

use crate::home::{damaged, number, only, settings};
use crate::{Home, Problem};
use decks_types::AudioId;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;
use std::path::Path;

/// Says in the file that it is ours. "DJWV".
const OURS: i32 = 0x444a_5756;
const FORMAT: i32 = 1;
const NAME: &str = "waves.sqlite";

/// The index has all that a look at every song needs, so that nobody reads gigabytes of waveforms for it.
const TABLES: &str = "
    CREATE TABLE waves (
        id BLOB PRIMARY KEY, version INTEGER NOT NULL, decoder INTEGER NOT NULL, sum INTEGER NOT NULL,
        bytes BLOB NOT NULL
    ) STRICT;
    CREATE INDEX waves_there ON waves (decoder, id);
";

/// Opens the file, or makes a new one. An error means that it is damaged, or can't be used now.
pub(crate) fn open(folder: &Path) -> rusqlite::Result<Connection> {
    let mut db = Connection::open(folder.join(NAME))?;
    settings(&db)?;
    let change = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let number = |name| change.query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i32>(0));
    let tables: u32 = change.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    match (number("application_id")?, number("user_version")?, tables) {
        (0, 0, 0) => {
            change.execute_batch(TABLES)?;
            change.execute_batch(&format!("PRAGMA application_id = {OURS}; PRAGMA user_version = {FORMAT}"))?;
        }
        (OURS, FORMAT, _) => {}
        // Of another version. It is made again, like a damaged one.
        _ => return Err(rusqlite::Error::InvalidQuery),
    }
    change.commit()?;
    Ok(db)
}

/// Opens the file. A damaged one, or one of another version, is thrown away. Only for the one who holds `Busy`.
pub(crate) fn open_or_begin(folder: &Path) -> Result<Connection, Problem> {
    match open(folder) {
        Err(err) if useless(&err) => begin_again(folder),
        other => Ok(other?),
    }
}

/// The file itself is the reason, and not a full disk or another program that writes now.
pub(crate) fn useless(err: &rusqlite::Error) -> bool {
    damaged(err) || matches!(err, rusqlite::Error::InvalidQuery)
}

fn begin_again(folder: &Path) -> Result<Connection, Problem> {
    for name in [NAME.to_string(), format!("{NAME}-journal")] {
        match std::fs::remove_file(folder.join(name)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(Problem(format!("The damaged file with the waveforms can't be deleted: {err}.")));
            }
            _ => {}
        }
    }
    Ok(open(folder)?)
}

/// The songs with a waveform from this decoder, of all or of one.
fn there(db: &Connection, decoder: u32, one: Option<AudioId>) -> rusqlite::Result<HashSet<AudioId>> {
    let mut rows = db.prepare_cached(&format!("SELECT id FROM waves WHERE {} AND decoder = ?2", only(one)))?;
    rows.query_map(params![one.map(|id| id.0), decoder], |row| Ok(AudioId(row.get(0)?)))?.collect()
}

/// A damaged waveform could also look like a good one. FNV-1a, 64 bits.
pub(crate) fn sum(bytes: &[u8]) -> i64 {
    let mix = |sum: u64, byte: &u8| (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, mix) as i64
}

impl Home {
    /// The bytes of the waveform. A damaged one counts as missing, and the next run makes it again.
    pub fn wave(&self, id: AudioId) -> Result<Option<Vec<u8>>, Problem> {
        let Some(waves) = &self.waves else { return Ok(None) };
        let read = |row: &rusqlite::Row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?));
        let found = waves
            .prepare_cached("SELECT bytes, sum FROM waves WHERE id = ? AND decoder = ?")
            .and_then(|mut rows| rows.query_row(params![id.0, self.decoder], read).optional());
        match found {
            Ok(Some((bytes, check))) if sum(&bytes) == check => return Ok(Some(bytes)),
            Ok(Some(_)) if waves.execute("DELETE FROM waves WHERE id = ?", [id.0]).is_ok() => {}
            Ok(None) => {}
            Err(err) if !damaged(&err) => return Err(err.into()),
            // The next run throws the whole file away.
            _ => drop(self.db.execute("UPDATE numbers SET value = 1 WHERE name = 'waves damaged'", [])?),
        }
        Ok(None)
    }

    /// The songs that have one, of all or of one.
    pub(crate) fn with_wave(&self, one: Option<AudioId>) -> HashSet<AudioId> {
        self.waves.as_ref().and_then(|db| there(db, self.decoder, one).ok()).unwrap_or_default()
    }

    /// Makes sure that waveforms can be saved. Only for the one who holds `Busy`.
    pub(crate) fn repair_waves(&mut self) -> Result<(), Problem> {
        // Always opened again: another program may have thrown the file away since the last time.
        self.waves = None;
        let known = number(&self.db, "waves damaged")? != 0;
        let mut db = if known { begin_again(&self.folder)? } else { open_or_begin(&self.folder)? };
        match there(&db, self.decoder, None) {
            Err(err) if damaged(&err) => {
                drop(db);
                db = begin_again(&self.folder)?;
            }
            Err(err) => return Err(err.into()),
            Ok(_) => {}
        }
        self.waves = Some(db);
        if known {
            self.db.execute("UPDATE numbers SET value = 0 WHERE name = 'waves damaged'", [])?;
        }
        Ok(())
    }

    /// Saves one, before its line goes into the library.
    pub(crate) fn save_wave(&mut self, id: AudioId, version: u32, bytes: &[u8]) -> Result<(), Problem> {
        let save = |db: &Connection, decoder: u32| {
            let sql = "INSERT OR REPLACE INTO waves (id, version, decoder, sum, bytes) VALUES (?, ?, ?, ?, ?)";
            db.prepare_cached(sql)?.execute(params![id.0, version, decoder, sum(bytes), bytes]).map(drop)
        };
        match self.waves.as_ref().map(|db| save(db, self.decoder)) {
            Some(Ok(())) => return Ok(()),
            Some(Err(err)) if !damaged(&err) => return Err(err.into()),
            _ => {}
        }
        // The other ones are gone with it. The next run makes them again.
        self.waves = None;
        let db = self.waves.insert(begin_again(&self.folder)?);
        Ok(save(db, self.decoder)?)
    }
}
