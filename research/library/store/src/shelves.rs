//! Four ways to keep a library on a stick. Rules 26 to 30 of `../SPEC.md`.

use crate::copies::Copies;
use crate::disk::{self, flush_folder, make_folder, stick_problem};
use crate::{Problem, Read, Shelf, bytes, tables};
use library_types::Library;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::path::{Path, PathBuf};

/// All ways that we compare. The first one is the one that we would take.
pub fn shelves() -> Vec<Box<dyn Shelf>> {
    vec![
        Box::new(OwnCopies),
        Box::new(SqliteCopies),
        Box::new(InPlace { name: "sqlite-journal", file: "JOURNAL.DB", wal: false }),
        Box::new(InPlace { name: "sqlite-wal", file: "WAL.DB", wal: true }),
    ]
}

fn read_copy(copies: &Copies, stick: &Path, parse: impl Fn(&[u8]) -> Option<Library>) -> Result<Read, Problem> {
    let mut library = None;
    let good = copies.read(stick, &mut |content| {
        library = parse(content);
        library.is_some()
    })?;
    let library = library.ok_or(Problem::Damaged("The library on the stick makes no sense.".into()))?;
    Ok(Read { library, older: good.older })
}

/// Whole new files in our own small format.
struct OwnCopies;

const OWN: Copies = Copies("LIBRARY");

impl Shelf for OwnCopies {
    fn name(&self) -> &'static str {
        "own-copies"
    }

    fn publish(&self, stick: &Path, library: &Library) -> Result<(), Problem> {
        OWN.write(stick, &bytes::library_to(library))
    }

    fn read(&self, stick: &Path) -> Result<Read, Problem> {
        read_copy(&OWN, stick, bytes::library_from)
    }
}

/// Whole new files too, but the content is a database. It is made in memory and then written like any other file, so
/// SQLite itself never writes on the stick.
struct SqliteCopies;

const SQLITE: Copies = Copies("SQLITE");

impl Shelf for SqliteCopies {
    fn name(&self) -> &'static str {
        "sqlite-copies"
    }

    fn publish(&self, stick: &Path, library: &Library) -> Result<(), Problem> {
        let make = || {
            let mut db = Connection::open_in_memory()?;
            tables::change(&mut db, None, library)?;
            Ok(db.serialize("main")?.to_vec())
        };
        let content = make().map_err(|err: rusqlite::Error| Problem::Stick(format!("SQLite failed: {err}.")))?;
        SQLITE.write(stick, &content)
    }

    fn read(&self, stick: &Path) -> Result<Read, Problem> {
        read_copy(&SQLITE, stick, |content| {
            let mut db = Connection::open_in_memory().ok()?;
            db.deserialize_read_exact("main", content, content.len(), true).ok()?;
            tables::load(&db).ok()??.library()
        })
    }
}

/// One database that SQLite changes in place. Before it does, it writes the old pages into a second file (the journal),
/// or the new pages (the write-ahead log, WAL). After a power cut, the next one who opens it repairs it with that file.
struct InPlace {
    name: &'static str,
    file: &'static str,
    wal: bool,
}

impl InPlace {
    /// The file that a power cut leaves behind.
    fn second(&self, file: &Path) -> PathBuf {
        let mut name = file.as_os_str().to_owned();
        name.push(if self.wal { "-wal" } else { "-journal" });
        name.into()
    }

    /// Opens it for writing, with the safest settings that SQLite describes. It repairs what a power cut left behind.
    fn open(&self, file: &Path) -> rusqlite::Result<Connection> {
        let db = Connection::open(file)?;
        // `fullfsync`: on macOS a plain `fsync` leaves the data in the memory inside the disk. SQLite only asks for more
        // when this is on. `EXTRA` also flushes the folder after the journal is gone. WAL has no such step.
        db.execute_batch("PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON; PRAGMA temp_store = MEMORY;")?;
        db.execute_batch("PRAGMA cell_size_check = ON; PRAGMA synchronous = EXTRA;")?;
        db.pragma_update(None, "journal_mode", if self.wal { "WAL" } else { "DELETE" })?;
        Ok(db)
    }

    fn write(&self, file: &Path, library: &Library) -> rusqlite::Result<()> {
        let mut db = self.open(file)?;
        let old = tables::load(&db)?;
        if old.as_ref().is_some_and(|old| old.library().is_none()) {
            // Damaged content must not stay between the new rows.
            return Err(rusqlite::Error::InvalidQuery);
        }
        tables::change(&mut db, old, library)?;
        if self.wal {
            // Moves the new pages into the database itself, so that one file is enough to read it.
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        }
        db.close().map_err(|(_, err)| err)
    }
}

/// Damage, and not a stick that is gone, full or closed for writing.
fn is_damage(err: &rusqlite::Error) -> bool {
    match err.sqlite_error_code() {
        Some(code) => matches!(code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase | ErrorCode::Unknown),
        // A value of another kind than we wrote.
        None => true,
    }
}

impl Shelf for InPlace {
    fn name(&self) -> &'static str {
        self.name
    }

    fn publish(&self, stick: &Path, library: &Library) -> Result<(), Problem> {
        let folder = make_folder(stick)?;
        let file = folder.join(self.file);
        let mut done = self.write(&file, library);
        if done.as_ref().is_err_and(is_damage) {
            // There is no other copy, so begin again.
            for old in [file.clone(), self.second(&file)] {
                let _ = std::fs::remove_file(old);
            }
            done = self.write(&file, library);
        }
        done.map_err(|err| stick_problem("written", err))?;
        // The name of a new database is in the folder.
        flush_folder(&folder).map_err(|err| stick_problem("written", err))
    }

    fn read(&self, stick: &Path) -> Result<Read, Problem> {
        let folder = disk::folder(stick)?.ok_or(Problem::Nothing)?;
        let file = folder.join(self.file);
        let filled = |path: &Path| std::fs::metadata(path).is_ok_and(|data| data.len() > 0);
        if !filled(&file) && !filled(&self.second(&file)) {
            return Err(Problem::Nothing);
        }
        let load = || {
            // After a power cut, only someone who may write can read it: SQLite has to repair it first. So this way
            // can't keep rule 29.
            let db = if filled(&self.second(&file)) {
                self.open(&file)?
            } else {
                // `immutable`: nobody changes it now, so SQLite makes no other files next to it.
                let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
                Connection::open_with_flags(format!("file:{}?immutable=1", in_address(&file)), flags)?
            };
            tables::load(&db)
        };
        match load() {
            Ok(None) => Err(Problem::Nothing),
            Ok(Some(tables)) => {
                let library =
                    tables.library().ok_or(Problem::Damaged("The library doesn't fit its checksum.".into()))?;
                Ok(Read { library, older: false })
            }
            Err(err) if is_damage(&err) => Err(Problem::Damaged(format!("The library can't be read: {err}."))),
            Err(err) => Err(stick_problem("read", err)),
        }
    }
}

/// A path as a part of an address: each unusual sign becomes `%` and its number.
fn in_address(path: &Path) -> String {
    let usual = |b: u8| b.is_ascii_alphanumeric() || b"/._-".contains(&b);
    let path = path.as_os_str().as_encoded_bytes();
    path.iter().map(|&b| if usual(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}
