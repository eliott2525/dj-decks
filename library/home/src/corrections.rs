//! What the owner said (rules C1 to C9), and which of it a stick doesn't need any more (N3).

use crate::home::{DAMAGED, is_newest, number, remember_last, renew};
use crate::waves::sum;
use crate::{Home, Problem};
use decks_types::{AudioId, Correction, Device, Field, Grid, Heads, Key, Library, MOST_REPLACED, Stamp, What, settle};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashMap;

/// A device adds one to the largest count that it ever saw, and there are only so many numbers. A stick that is damaged
/// or was made in bad faith could bring one near the last number, and then nobody could correct anything any more. So a
/// larger count than this is never taken over: no device can get there by counting, and as many numbers are left above.
const MOST: u64 = 1 << 62;
/// When somebody has brought exactly [`MOST`], our own next counts lie above it. Those, and the ones of players that saw
/// them, are only this far above the largest that we know, and are taken.
const STEP: u64 = 1 << 32;

const COLUMNS: &str =
    "SELECT id, field, found, bpm, first, bar, tonic, minor, count, device, replaces, decoder, sum FROM corrections";

impl Home {
    /// Writes down what the owner says. It takes the place of everything that we know about this field of the song.
    pub fn correct(&mut self, id: AudioId, what: What) -> Result<Correction, Problem> {
        self.correct_as(id, what, self.decoder)
    }

    /// The same for beats that were heard with this decoder, and that nobody heard again since then: a copy of an older
    /// correction, or only another tempo for it. So the warning about them stays (rule C8).
    pub fn correct_as(&mut self, id: AudioId, what: What, decoder: u32) -> Result<Correction, Problem> {
        if !what.possible() {
            return Err(Problem(match what {
                What::Key(_) => "There is no such key.".into(),
                _ => "The tempo must be from 1 to 1000, and the first beat can't be before the start.".into(),
            }));
        }
        self.backup_if_due()?;
        let folder = self.folder.clone();
        let change = self.write()?;
        let seconds = change.query_row("SELECT seconds FROM songs WHERE id = ?", [id.0], |row| row.get::<_, f64>(0));
        if let (What::Grid(Some(grid)), Some(seconds)) = (what, seconds.optional()?)
            && grid.first > seconds
        {
            return Err(Problem(format!("The first beat can't be after the end of the song, at {seconds:.3} s.")));
        }
        let known = corrections(&change, id, what.field())?;
        let replaces = settle(&known).into_values().next().map_or(Vec::new(), |heads| heads.stamps());
        // Another program could have changed both since we opened the file, or somebody put an older library in its place.
        let by = match is_newest(&change, &folder) {
            true => Device(change.query_row("SELECT value FROM numbers WHERE name = 'device'", [], |row| row.get(0))?),
            false => renew(&change, &folder)?,
        };
        let count = number(&change, "count")? as u64 + 1;
        let new = Correction { id, what, stamp: Stamp { count, by }, replaces, decoder };
        add(&change, &new)?;
        saw(&change, count)?;
        remember_last(&folder, by, count as i64)?;
        change.commit()?;
        self.device = by;
        Ok(new)
    }

    /// Takes over corrections from a stick. Returns those that were new here. Impossible ones are left out: a tempo that
    /// no deck can use, more replaced ones than there can be, or a count that no device can reach.
    pub fn take(&mut self, corrections: &[Correction]) -> Result<Vec<Correction>, Problem> {
        self.backup_if_due()?;
        let folder = self.folder.clone();
        let change = self.write()?;
        let mut device = Device(change.query_row("SELECT value FROM numbers WHERE name = 'device'", [], |r| r.get(0))?);
        let usable = |one: &&Correction| one.what.possible() && one.replaces.len() <= MOST_REPLACED;
        let mut counts: Vec<u64> = corrections.iter().filter(usable).map(|one| one.stamp.count).collect();
        counts.sort_unstable();
        // The smallest first, so that the order on the stick doesn't matter.
        let before = number(&change, "count")? as u64;
        let largest = counts.into_iter().fold(before, |largest, count| {
            if count <= MOST.max(largest.saturating_add(STEP)).min(i64::MAX as u64 - STEP) {
                largest.max(count)
            } else {
                largest
            }
        });
        let mut new = Vec::new();
        for one in corrections.iter().filter(usable).filter(|one| one.stamp.count <= largest) {
            if !self::corrections(&change, one.id, one.what.field())?.contains(one) {
                add(&change, one)?;
                new.push(one.clone());
            }
        }
        saw(&change, largest)?;
        // One that we made and don't remember: this library is an older copy, or a copy on a second Mac. The other one
        // may go on with our number, so we take a new one.
        if new.iter().any(|one| one.stamp.by == device) {
            device = renew(&change, &folder)?;
        }
        change.commit()?;
        self.device = device;
        Ok(new)
    }

    /// What the owner said about this field of the song, and what counts of it.
    pub fn said(&self, id: AudioId, field: Field) -> Result<Option<Heads>, Problem> {
        Ok(settle(&corrections(&self.db, id, field)?).into_values().next())
    }

    /// Every correction ever made, also those that don't count any more, the smallest stamp first.
    pub fn history(&self, id: AudioId, field: Field) -> Result<Vec<Correction>, Problem> {
        corrections(&self.db, id, field)
    }

    /// Those of these corrections that a stick doesn't need any more (rule N3): `library`, which was on it before the
    /// present one, had them already, and we have them too.
    pub fn taken(&self, library: &Library, corrections: &[Correction]) -> Result<Vec<Correction>, Problem> {
        let of = |one: &Correction| (one.id, one.stamp);
        let (ours, theirs) = (all_corrections(&self.db)?, &library.corrections);
        let [ours, theirs] = [&ours, theirs].map(|all| {
            let mut by_stamp: HashMap<_, Vec<&Correction>> = HashMap::new();
            all.iter().for_each(|one| by_stamp.entry(of(one)).or_default().push(one));
            by_stamp
        });
        let has = |all: &HashMap<_, Vec<&Correction>>, one| all.get(&of(one)).is_some_and(|list| list.contains(&one));
        Ok(corrections.iter().filter(|one| has(&ours, *one) && has(&theirs, *one)).cloned().collect())
    }
}

/// Raises the largest count that this device knows (rule C5). It never goes down.
pub(crate) fn saw(change: &Connection, count: u64) -> rusqlite::Result<()> {
    let sql = "UPDATE numbers SET value = ?1 WHERE name = 'count' AND value < ?1";
    change.execute(sql, [count as i64]).map(drop)
}

pub(crate) fn grid(row: &Row, from: usize) -> rusqlite::Result<Option<Grid>> {
    let Some(bpm) = row.get(from)? else { return Ok(None) };
    Ok(Some(Grid { bpm, first: row.get(from + 1)?, bar: row.get(from + 2)? }))
}

pub(crate) fn key(row: &Row, from: usize) -> rusqlite::Result<Option<Key>> {
    let Some(tonic) = row.get(from)? else { return Ok(None) };
    Ok(Some(Key { tonic, minor: row.get(from + 1)? }))
}

fn field_name(field: Field) -> &'static str {
    match field {
        Field::Grid => "grid",
        Field::Key => "key",
    }
}

fn pack_stamps(stamps: &[Stamp]) -> Vec<u8> {
    let bytes = |stamp: &Stamp| [&stamp.count.to_le_bytes()[..], &stamp.by.0.to_le_bytes()].concat();
    stamps.iter().flat_map(bytes).collect()
}

fn unpack_stamps(bytes: &[u8]) -> Vec<Stamp> {
    let (stamps, _) = bytes.as_chunks::<12>();
    let stamp = |bytes: &[u8; 12]| {
        let [a, b, c, d, e, f, g, h, i, j, k, l] = *bytes;
        Stamp { count: u64::from_le_bytes([a, b, c, d, e, f, g, h]), by: Device(u32::from_le_bytes([i, j, k, l])) }
    };
    stamps.iter().map(stamp).collect()
}

/// The checksum of a correction. SQLite has none, and these rows are all that we can't make again.
pub(crate) fn check(one: &Correction) -> i64 {
    let mut bytes = one.id.0.to_vec();
    bytes.extend(field_name(one.what.field()).as_bytes());
    match one.what {
        What::Found(_) => bytes.push(0),
        What::Grid(None) | What::Key(None) => bytes.push(1),
        What::Grid(Some(grid)) => {
            bytes.extend([2, grid.bar.into()]);
            bytes.extend(grid.bpm.to_bits().to_le_bytes());
            bytes.extend(grid.first.to_bits().to_le_bytes());
        }
        What::Key(Some(key)) => bytes.extend([3, key.tonic, key.minor.into()]),
    }
    bytes.extend(pack_stamps(&[one.stamp]));
    bytes.extend(one.decoder.to_le_bytes());
    bytes.extend(pack_stamps(&one.replaces));
    sum(&bytes)
}

pub(crate) fn add(change: &Connection, new: &Correction) -> rusqlite::Result<()> {
    let (grid, key) = match new.what {
        What::Grid(grid) => (grid, None),
        What::Key(key) => (None, key),
        What::Found(_) => (None, None),
    };
    change
        .prepare_cached(
            "INSERT INTO corrections
             (id, field, found, bpm, first, bar, tonic, minor, count, device, replaces, decoder, sum)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
            new.stamp.count as i64,
            new.stamp.by.0,
            pack_stamps(&new.replaces),
            new.decoder,
            check(new)
        ])
        .map(drop)
}

/// `None` when the checksum doesn't fit.
fn read(row: &Row) -> rusqlite::Result<Option<Correction>> {
    let field = if row.get_ref(1)?.as_str() == Ok("grid") { Field::Grid } else { Field::Key };
    let what = match field {
        _ if row.get(2)? => What::Found(field),
        Field::Grid => What::Grid(grid(row, 3)?),
        Field::Key => What::Key(key(row, 6)?),
    };
    let stamp = Stamp { count: row.get::<_, i64>(8)? as u64, by: Device(row.get(9)?) };
    let replaces = unpack_stamps(row.get_ref(10)?.as_blob().unwrap_or_default());
    let one = Correction { id: AudioId(row.get(0)?), what, stamp, replaces, decoder: row.get(11)? };
    Ok((check(&one) == row.get::<_, i64>(12)?).then_some(one))
}

/// The corrections of one field of one song, the smallest stamp first.
fn corrections(db: &Connection, id: AudioId, field: Field) -> Result<Vec<Correction>, Problem> {
    let mut rows = db.prepare_cached(&format!("{COLUMNS} WHERE id = ? AND field = ? ORDER BY nr"))?;
    let all = rows.query_map(params![id.0, field_name(field)], read)?.collect::<Result<Option<Vec<_>>, _>>()?;
    let mut all = all.ok_or_else(|| Problem(DAMAGED.into()))?;
    all.sort_by_key(|one| one.stamp);
    Ok(all)
}

/// The corrections of all fields of one song.
pub(crate) fn corrections_of(db: &Connection, id: AudioId) -> Result<Vec<Correction>, Problem> {
    Ok([corrections(db, id, Field::Grid)?, corrections(db, id, Field::Key)?].concat())
}

/// All of them, as they were added. A damaged one is an error: nobody may lose it in silence.
pub(crate) fn all_corrections(db: &Connection) -> Result<Vec<Correction>, Problem> {
    let mut rows = db.prepare_cached(&format!("{COLUMNS} ORDER BY nr"))?;
    let all = rows.query_map([], read)?.collect::<Result<Option<Vec<_>>, _>>()?;
    all.ok_or_else(|| Problem(DAMAGED.into()))
}

/// A row of a damaged file whose checksum doesn't fit: its number, and which correction it was, as far as it can be read.
pub(crate) type Torn = (i64, Option<(AudioId, Stamp, i64)>);

/// Those that can still be read from a damaged file, up to this row, with the numbers of their rows. And the others:
/// `None` when even the table can't be used.
pub(crate) fn readable_corrections(db: &Connection, last: i64) -> (Vec<(i64, Correction)>, Option<Vec<Torn>>) {
    if let Ok(all) = all_corrections(db) {
        return ((1..).zip(all).collect(), Some(Vec::new()));
    }
    let torn = |row: &Row| -> rusqlite::Result<_> {
        let stamp = Stamp { count: row.get::<_, i64>(8)? as u64, by: Device(row.get(9)?) };
        Ok((AudioId(row.get(0)?), stamp, row.get(12)?))
    };
    // One at a time, so that a damaged page only hides its own rows. The rows have the numbers from 1 on.
    let Ok(mut row) = db.prepare(&format!("{COLUMNS} WHERE nr = ?")) else { return (Vec::new(), None) };
    let (mut good, mut damaged) = (Vec::new(), Vec::new());
    for nr in 1..=last {
        match row.query_row([nr], |row| Ok(read(row).ok().flatten().ok_or_else(|| torn(row).ok()))) {
            Ok(Ok(one)) => good.push((nr, one)),
            Ok(Err(torn)) => damaged.push((nr, torn)),
            Err(_) => damaged.push((nr, None)),
        }
    }
    (good, Some(damaged))
}
