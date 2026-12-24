//! A copy of the library for each day that something changed (rule M2).

use crate::busy::lock_file;
use crate::corrections::all_corrections;
use crate::home::{DAMAGED, NAME, today, whose};
use crate::playlists::{all_lists, has_table};
use crate::{Home, Problem};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FOLDER: &str = "backups";
/// The newest backups that stay, and the weeks before them that keep one each.
const DAYS: usize = 7;
const WEEKS: usize = 8;

impl Home {
    /// Copies the library, when there is no copy of today yet and there is something in it. Every method that changes
    /// something calls this first. When the library is damaged, no copy is made, no old one is deleted, and the change
    /// doesn't happen.
    pub fn backup_if_due(&mut self) -> Result<Option<PathBuf>, Problem> {
        let today = today();
        if self.backed_up == Some(today) {
            return Ok(None);
        }
        let copy = self.folder.join(FOLDER).join(name(today));
        if !copy.exists() || self.has_outgrown(&copy)? {
            let something = "SELECT EXISTS (SELECT 1 FROM songs) OR EXISTS (SELECT 1 FROM corrections)
                             OR EXISTS (SELECT 1 FROM folders) OR EXISTS (SELECT 1 FROM sticks)";
            let lists = has_table(&self.db)? && !all_lists(&self.db)?.is_empty();
            if !lists && !self.db.query_row(something, [], |row| row.get::<_, bool>(0))? {
                return Ok(None);
            }
            // Two programs could begin at the same time.
            let lock = lock_file(&self.folder.join("backup.lock"))?;
            lock.lock().map_err(cant)?;
            if !copy.exists() || self.has_outgrown(&copy)? {
                self.copy_to(&copy)?;
                self.backed_up = Some(today);
                forget_old(&self.folder)?;
                return Ok(Some(copy));
            }
        }
        self.backed_up = Some(today);
        Ok(None)
    }

    /// Whether this copy is from before the playlists, so that it doesn't know where the library has them now (see
    /// `read_without_start`). Not when it has a correction that is missing here: then somebody has put an older library
    /// in the place of the newer one, and the copy is the only one that still has it.
    fn has_outgrown(&self, copy: &Path) -> Result<bool, Problem> {
        if knows_lists(copy) || !has_table(&self.db)? {
            return Ok(false);
        }
        let Ok(old) = open_whole(copy).and_then(|db| all_corrections(&db)) else { return Ok(false) };
        Ok(all_corrections(&self.db)?.starts_with(&old))
    }

    /// Until the last step, the copy has a name that nobody takes for a backup.
    fn copy_to(&self, copy: &Path) -> Result<(), Problem> {
        std::fs::create_dir_all(self.folder.join(FOLDER)).map_err(cant)?;
        let unfinished = self.folder.join(FOLDER).join("unfinished");
        remove(&unfinished)?;
        let done = copy_database(&self.db, &unfinished).and_then(|()| {
            // A damaged playlist is an error too.
            all_lists(&self.db)?;
            let (ours, theirs) = (all_corrections(&self.db)?, open_whole(&unfinished)?);
            // Somebody may have corrected something since then.
            let theirs = all_corrections(&theirs)?;
            if ours.starts_with(&theirs) { Ok(()) } else { Err(Problem(DAMAGED.into())) }
        });
        if done.is_err() {
            remove(&unfinished)?;
            return done;
        }
        std::fs::rename(&unfinished, copy).map_err(cant)?;
        flush(copy.parent().unwrap_or(copy))
    }

    /// The backups of the library in this folder, the newest first.
    pub fn backups(folder: &Path) -> Result<Vec<PathBuf>, Problem> {
        let folder = folder.join(FOLDER);
        let entries = match std::fs::read_dir(&folder) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.and_then(|all| all.collect::<Result<Vec<_>, _>>()).map_err(cant)?,
        };
        let days = entries.iter().filter_map(|entry| day_in(entry.file_name().to_str()?));
        // The name is made again from the day, so another file with nearly the same name isn't ours.
        Ok(days.collect::<BTreeSet<u32>>().into_iter().rev().map(|day| folder.join(name(day))).collect())
    }
}

/// Whether the library in this file has a place for the playlists of the owner. Not when it can't be read.
pub(crate) fn knows_lists(file: &Path) -> bool {
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX);
    db.is_ok_and(|db| has_table(&db).unwrap_or(false))
}

fn cant(err: std::io::Error) -> Problem {
    Problem(format!("The backup of the library can't be written, so nothing was changed: {err}."))
}

/// Copies all pages, and waits until they are on the disk.
pub(crate) fn copy_database(from: &Connection, to: &Path) -> Result<(), Problem> {
    let mut target = Connection::open(to)?;
    target.execute_batch("PRAGMA synchronous = EXTRA; PRAGMA fullfsync = ON;")?;
    let copy = Backup::new(from, &mut target)?;
    // Another program may be writing at the moment.
    for _ in 0..200 {
        match copy.step(-1)? {
            StepResult::Done => {
                drop(copy);
                target.close().map_err(|(_, err)| err)?;
                return flush(to);
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Err(Problem("Another program uses the library now. Try again.".into()))
}

/// Opens a library only for reading, and reads all of it. An error when anything in it is damaged.
pub(crate) fn open_whole(file: &Path) -> Result<Connection, Problem> {
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    if whose(&db)?.is_none() {
        return Err(Problem("There is no library in this file.".into()));
    }
    let found: String = db.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    if found != "ok" {
        return Err(Problem(DAMAGED.into()));
    }
    all_corrections(&db)?;
    all_lists(&db)?;
    Ok(db)
}

/// Waits until a file or a folder is on the disk.
pub(crate) fn flush(path: &Path) -> Result<(), Problem> {
    File::open(path).and_then(|file| file.sync_all()).map_err(cant)
}

/// Deletes a database that isn't finished, and its journal.
pub(crate) fn remove(file: &Path) -> Result<(), Problem> {
    for file in [file.to_path_buf(), journal(file)] {
        match std::fs::remove_file(file) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(cant(err)),
            _ => {}
        }
    }
    Ok(())
}

/// The file that SQLite puts beside a database while it writes.
pub(crate) fn journal(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push("-journal");
    name.into()
}

fn forget_old(folder: &Path) -> Result<(), Problem> {
    let all = Home::backups(folder)?;
    let days: Vec<u32> = all.iter().filter_map(|file| day_in(file.file_name()?.to_str()?)).collect();
    let stay = stay(&days);
    for (file, _) in all.iter().zip(&days).filter(|(_, day)| !stay.contains(day)) {
        std::fs::remove_file(file).map_err(cant)?;
    }
    Ok(())
}

/// The days whose backup stays: the newest ones, and one for each week before them. `days` begins with the newest.
fn stay(days: &[u32]) -> BTreeSet<u32> {
    let (newest, older) = days.split_at(days.len().min(DAYS));
    let mut stay: BTreeSet<u32> = newest.iter().copied().collect();
    // The first one of a week stays, from Monday on. With the last one, each day would push out the one before, and none
    // would ever get old. 1 January 1970 was a Thursday.
    let week = |day: u32| (day + 3) / 7;
    let weeks: BTreeSet<u32> = older.iter().map(|day| week(*day)).collect();
    for one in weeks.into_iter().rev().take(WEEKS) {
        stay.extend(older.iter().filter(|day| week(**day) == one).min());
    }
    stay
}

/// "library 2026-12-24.sqlite".
fn name(day: u32) -> String {
    let (stem, ending) = NAME.split_once('.').unwrap_or((NAME, ""));
    format!("{stem} {}.{ending}", date(day))
}

fn day_in(file: &str) -> Option<u32> {
    let text = file.strip_prefix("library ")?.strip_suffix(".sqlite")?;
    let mut numbers = text.splitn(3, '-').map(|number| number.parse::<u32>().ok());
    let (year, month, day) = (numbers.next()??, numbers.next()??, numbers.next()??);
    // Days since 1970 are at least 365.2 for each year. From there it is a short way.
    let near = year.checked_sub(1970)?.checked_mul(365)?.checked_add(28 * month.checked_sub(1)?)?;
    (near..near.checked_add(700)?).find(|at| name(*at) == file).filter(|_| day > 0)
}

/// The date as people write it for computers, from the number of days since 1 January 1970.
pub(crate) fn date(day: u32) -> String {
    let long = |year: u32| year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let (mut year, mut rest) = (1970, day);
    while rest >= 365 + u32::from(long(year)) {
        rest -= 365 + u32::from(long(year));
        year += 1;
    }
    let mut month = 0;
    let months = [31, 28 + u32::from(long(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while rest >= months[month] {
        rest -= months[month];
        month += 1;
    }
    format!("{year}-{:02}-{:02}", month + 1, rest + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right_and_come_back() {
        for (day, text) in [
            (0, "1970-01-01"),
            (59, "1970-03-01"),
            (11_016, "2000-02-29"),
            (20_811, "2026-12-24"),
            (20_819, "2027-01-01"),
        ] {
            assert_eq!(date(day), text);
        }
        assert!((0..60_000).step_by(37).all(|day| day_in(&name(day)) == Some(day)));
        for wrong in
            ["library 2026-2-3.sqlite", "library 2026-02-30.sqlite", "library.sqlite", "library x.sqlite", "unfinished"]
        {
            assert_eq!(day_in(wrong), None, "{wrong}");
        }
    }

    /// Rule M2, for three years with a backup each day, and for somebody who works once a month.
    #[test]
    fn the_newest_seven_and_eight_weeks_stay() {
        let run = |step: usize| {
            let mut days: Vec<u32> = Vec::new();
            for today in (20_000..21_000).step_by(step) {
                days.insert(0, today);
                let stay = stay(&days);
                days.retain(|day| stay.contains(day));
            }
            days
        };
        let daily = run(1);
        assert_eq!(daily.len(), 15);
        assert_eq!(daily[..7], [20_999, 20_998, 20_997, 20_996, 20_995, 20_994, 20_993]);
        for pair in daily[7..].windows(2) {
            assert_eq!(pair[0] - pair[1], 7, "{daily:?}");
        }
        assert_eq!(run(30).len(), 15);
    }
}
