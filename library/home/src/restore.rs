//! Going back to a backup (rule M3).

use crate::backup::{copy_database, date, flush, journal, knows_lists, open_whole, remove};
use crate::busy;
use crate::corrections::{Torn, add, all_corrections, check, readable_corrections, saw};
use crate::home::{NAME, before, new_device, number, remember_stick, same_rows, sticks, today, was};
use crate::missing::{add_single, single_files};
use crate::playlists::{List, merge_lists, readable_lists};
use crate::scan::folders;
use crate::{Home, Problem, Restored};
use decks_types::{Correction, Device};
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What can still be read from the present file.
#[derive(Default)]
struct Rest {
    /// With the numbers of their rows.
    corrections: Vec<(i64, Correction)>,
    /// The rows that can't be read. `None` when nobody can say how many rows there were.
    damaged: Option<Vec<Torn>>,
    folders: Vec<PathBuf>,
    /// Files that were added alone.
    alone: Vec<PathBuf>,
    /// The playlists of the owner, and how many of them can't be read. `None` when nobody can say it.
    lists: Vec<List>,
    lost_lists: Option<usize>,
    /// The number of the Mac, and the ones that it had before: see [`before`].
    device: Option<Device>,
    was: HashMap<Device, i64>,
    rows: HashMap<Device, i64>,
    count: u64,
    sticks: HashMap<u64, u64>,
}

impl Home {
    /// Goes back to a backup, also when the present file is damaged or gone. The present file stays next to it, with the
    /// date in its name, and all corrections, playlists and folders that can still be read from it are taken over. Songs and
    /// answers that came after the backup are found again by looking through the folders and by the next run.
    ///
    /// At each moment there is a complete file with the name of the library: first the present one, then the new one.
    pub fn restore(folder: &Path, backup: &Path) -> Result<Restored, Problem> {
        let cant = |err| Problem(format!("The library can't be exchanged: {err}."));
        let from = open_whole(backup)
            .map_err(|why| Problem(format!("This backup can't be used, so nothing was changed. {why}")))?;
        std::fs::create_dir_all(folder).map_err(cant)?;
        let _busy = busy::take(folder)?;
        let (present, new) = (folder.join(NAME), folder.join("restoring"));
        remove(&new)?;
        copy_database(&from, &new)?;

        // Nobody can write into the present file from here on, when it still works. Whoever waits for it hears that it
        // was exchanged.
        let old = present.exists().then(|| open_present(&present)).flatten();
        if let Some(db) = &old {
            let _ = db.execute_batch("BEGIN IMMEDIATE");
        }
        let rest = match &old {
            Some(db) => read_rest(db, &present),
            None => read_without_start(&present, backup, folder),
        };
        let lost_lists = rest.lost_lists;
        let lost = merge(&new, rest)?;

        if present.exists() {
            let aside = beside(folder);
            // A second name for the same file. Not every disk can do that.
            std::fs::hard_link(&present, &aside)
                .or_else(|_| std::fs::copy(&present, &aside).map(drop))
                .map_err(cant)?;
            // SQLite would take what is left of a broken change for a part of the new file.
            match std::fs::rename(journal(&present), journal(&aside)) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound && old.is_none() => return Err(cant(err)),
                _ => {}
            }
        }
        std::fs::rename(&new, &present).map_err(cant)?;
        flush(folder)?;
        drop(old);
        Ok(Restored { home: Home::open(folder)?, lost, lost_lists })
    }
}

/// `None` when SQLite can't use it at all.
fn open_present(file: &Path) -> Option<Connection> {
    // Opened for writing, so that SQLite takes back a change that a crash left half done.
    let db =
        Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    db.busy_timeout(Duration::from_secs(10)).ok()?;
    let usable = db.prepare("SELECT nr, sum FROM corrections").is_ok();
    usable.then_some(db)
}

fn device(db: &Connection) -> Option<Device> {
    number(db, "device").ok().and_then(|device| u32::try_from(device).ok()).map(Device)
}

fn read_rest(db: &Connection, file: &Path) -> Rest {
    // A correction needs more than 50 bytes.
    let most = std::fs::metadata(file).map_or(0, |about| about.len() / 50);
    let last = db.query_row("SELECT max(nr) FROM corrections", [], |row| row.get::<_, Option<i64>>(0));
    let last = last.ok().map(|last| last.unwrap_or(0)).filter(|last| *last <= most as i64);
    let (corrections, mut damaged) = readable_corrections(db, last.unwrap_or(most as i64));
    // Nobody knows which of the rows were there.
    if last.is_none() {
        damaged = None;
    }
    let (lists, lost_lists) = readable_lists(db, most as i64);
    Rest {
        corrections,
        damaged,
        folders: folders(db).unwrap_or_default(),
        alone: single_files(db).unwrap_or_default().into_iter().collect(),
        lists,
        lost_lists,
        device: device(db),
        was: before(db, "was").unwrap_or_default(),
        rows: before(db, "rows").unwrap_or_default(),
        count: number(db, "count").unwrap_or(0).max(0) as u64,
        sticks: sticks(db).unwrap_or_default(),
    }
}

/// The first page of the file says where everything is. When only that one is damaged, the one of a backup fits too: a
/// library keeps its tables in the same places. Only the playlists of the owner came later, and somewhere else again when
/// somebody went back to a day before them. So we look for the backup that knows their place.
fn read_without_start(present: &Path, backup: &Path, folder: &Path) -> Rest {
    let copy = folder.join("damaged");
    let Ok(size) = std::fs::copy(present, &copy) else { return Rest::default() };
    let open = |start: &PathBuf| -> Option<Connection> {
        let mut page = [0; 4096];
        std::fs::File::open(start).ok()?.read_exact(&mut page).ok()?;
        // Its size in pages, and no list of empty pages.
        page[28..32].copy_from_slice(&u32::try_from(size / 4096).ok()?.to_be_bytes());
        page[32..40].fill(0);
        let mut file = std::fs::OpenOptions::new().write(true).open(&copy).ok()?;
        file.seek(SeekFrom::Start(0)).ok()?;
        file.write_all(&page).ok()?;
        drop(file);
        open_present(&copy)
    };
    let knows_place = |start: &&PathBuf| {
        let check = |db: Connection| db.query_row("PRAGMA integrity_check('own_lists')", [], |row| row.get(0));
        knows_lists(start) && open(start).is_some_and(|db| check(db).is_ok_and(|found: String| found == "ok"))
    };
    let mut starts = Home::backups(folder).unwrap_or_default();
    starts.push(backup.into());
    let sure = starts.iter().find(knows_place);
    // Otherwise nobody can say how many playlists there were.
    let start = sure.or_else(|| starts.iter().find(|start| knows_lists(start) && open(start).is_some()));
    let db = open(start.unwrap_or(&starts[starts.len() - 1]));
    let rest = db.map(|db| read_rest(&db, &copy)).unwrap_or_default();
    let _ = remove(&copy);
    Rest { lost_lists: rest.lost_lists.filter(|_| sure.is_some()), ..rest }
}

/// Takes over the rest of the present library. Returns how many corrections are lost, when anybody can know it.
fn merge(new: &Path, mut rest: Rest) -> Result<Option<usize>, Problem> {
    let mut db = Connection::open(new)?;
    crate::home::settings(&db)?;
    let change = db.transaction()?;
    let known = all_corrections(&change)?;
    let mut had: HashMap<_, Vec<&Correction>> = HashMap::new();
    for one in &known {
        had.entry(one.stamp).or_default().push(one);
    }
    for (_, one) in &rest.corrections {
        if !had.get(&one.stamp).is_some_and(|all| all.contains(&one)) {
            add(&change, one)?;
            saw(&change, one.stamp.count)?;
        }
    }
    // Rows are only ever added, so both files begin with the same ones, up to a day to which somebody went back before.
    // Going back always gives a new number. So a number that both know says how many rows are surely the same.
    let mut rows = before(&change, "rows")?;
    rows.extend(device(&change).map(|device| (device, known.len() as i64)));
    rest.rows.extend(rest.device.map(|device| (device, i64::MAX)));
    let both = rest.rows.iter().filter_map(|(device, one)| Some(*one.min(rows.get(device)?)));
    let same_until = both.max().unwrap_or(0);
    let sums: HashSet<i64> = known.iter().map(check).collect();
    let is_known = |(nr, torn): &Torn| {
        let has = |stamp, id| had.get(&stamp).is_some_and(|all| all.iter().any(|one| one.id == id));
        *nr <= same_until || torn.is_some_and(|(id, stamp, sum)| sums.contains(&sum) || has(stamp, id))
    };
    let lost = rest.damaged.map(|rows| rows.iter().filter(|row| !is_known(row)).count());
    for folder in rest.folders {
        change.execute("INSERT OR IGNORE INTO folders (path) VALUES (?)", [folder.as_os_str().as_bytes()])?;
    }
    add_single(&change, rest.alone.iter().map(PathBuf::as_path))?;
    merge_lists(&change, rest.lists)?;
    saw(&change, rest.count.min(i64::MAX as u64 / 2))?;
    for (stick, number) in rest.sticks {
        remember_stick(&change, stick, number)?;
    }
    for (device, count) in rest.was.into_iter().chain(rest.device.map(|device| (device, rest.count as i64))) {
        was(&change, device, count)?;
    }
    // Those of the backup first: they stay.
    let present = rest.rows.into_iter().map(|(device, one)| (device, one.min(same_until)));
    for (device, one) in rows.into_iter().chain(present) {
        same_rows(&change, device, one)?;
    }
    // Counts that the present file used and that we couldn't read may be used again, so not with the same number.
    new_device(&change)?;
    // These belong to a run that was going on when the backup was made.
    change.execute("DELETE FROM begun", [])?;
    change.commit()?;
    db.close().map_err(|(_, err)| err)?;
    drop(open_whole(new)?);
    flush(new)?;
    Ok(lost)
}

/// A free name for the present file, such as "library before 2026-12-24.sqlite".
fn beside(folder: &Path) -> PathBuf {
    let name = |more: String| folder.join(format!("library before {}{more}.sqlite", date(today())));
    let more = (2..).map(|n| format!(" ({n})"));
    std::iter::once(String::new()).chain(more).map(name).find(|file| !file.exists()).unwrap_or_default()
}
