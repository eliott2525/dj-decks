//! A library as tables of SQLite. Changing one only writes the rows that are different.
//!
//! The rows have a number, `ord`, that keeps their order. There are large gaps between the numbers. So a new song
//! between two others doesn't change the rows after it, and a playlist can go on pointing at the same numbers.

use crate::bytes;
use library_types::{AudioId, Grid, Key, Library, Playlist, Song};
use rusqlite::types::Value;
use rusqlite::{Connection, Transaction, params, params_from_iter};
use std::collections::{BTreeMap, HashSet};

const GAP: i64 = 1 << 24;

/// The first column after `ord` says which thing the row is about.
const TABLES: [(&str, &str); 3] = [
    (
        "song",
        "id BLOB, place TEXT, title TEXT, artist TEXT, album TEXT, genre TEXT, seconds REAL, bpm REAL, first REAL,
         bar INTEGER, grid_doubt INTEGER, key INTEGER, key_doubt INTEGER, added INTEGER",
    ),
    ("playlist", "name TEXT, songs BLOB"),
    ("correction", "about BLOB, said BLOB"),
];

type Row = Vec<Value>;
type Rows = Vec<(i64, Row)>;

/// Everything that is in the file.
pub struct Tables {
    number: i64,
    sum: Vec<u8>,
    rows: [Rows; 3],
}

/// A checksum over what the library says. SQLite has none of its own.
fn sum(library: &Library) -> Vec<u8> {
    blake3::hash(&bytes::library_to(library)).as_bytes().to_vec()
}

/// Reads all tables. `None` when there are none yet.
pub fn load(db: &Connection) -> rusqlite::Result<Option<Tables>> {
    if db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get::<_, i64>(0))? == 0 {
        return Ok(None);
    }
    let (number, sum) = db.query_row("SELECT number, sum FROM about", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut rows: [Rows; 3] = Default::default();
    for ((table, wanted), rows) in TABLES.iter().zip(&mut rows) {
        let mut question = db.prepare(&format!("SELECT * FROM {table} ORDER BY ord"))?;
        let columns = question.column_count();
        // The description of the table is in the file too, so it can be damaged like the rest.
        if columns != 1 + wanted.split(',').count() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let all = question.query_map([], |row| {
            let values = (1..columns).map(|i| row.get(i)).collect::<rusqlite::Result<Row>>()?;
            Ok((row.get(0)?, values))
        })?;
        *rows = all.collect::<rusqlite::Result<_>>()?;
    }
    Ok(Some(Tables { number, sum, rows }))
}

impl Tables {
    /// `None` when something was damaged.
    pub fn library(&self) -> Option<Library> {
        let [songs, playlists, corrections] = &self.rows;
        let library = Library {
            number: self.number as u64,
            songs: songs.iter().map(|(_, row)| song_from(row)).collect::<Option<_>>()?,
            playlists: playlists.iter().map(|(_, row)| playlist_from(row, songs)).collect::<Option<_>>()?,
            corrections: corrections
                .iter()
                .map(|(_, row)| bytes::From(blob(&row[1])?).correction())
                .collect::<Option<_>>()?,
        };
        (sum(&library) == self.sum).then_some(library)
    }
}

/// Makes the file hold this library instead of the one that it holds now.
pub fn change(db: &mut Connection, old: Option<Tables>, library: &Library) -> rusqlite::Result<()> {
    // All of it is one transaction, so all of it counts or nothing.
    let writing = db.transaction()?;
    if old.is_none() {
        writing.execute_batch("CREATE TABLE about (one INTEGER PRIMARY KEY, number INTEGER, sum BLOB);")?;
        for (table, columns) in TABLES {
            writing.execute_batch(&format!("CREATE TABLE {table} (ord INTEGER PRIMARY KEY, {columns});"))?;
        }
    }
    let [old_songs, old_playlists, old_corrections] = old.map(|old| old.rows).unwrap_or_default();
    let ords = update(&writing, 0, old_songs, library.songs.iter().map(song_to).collect())?;
    let playlists = library.playlists.iter().map(|playlist| playlist_to(playlist, &ords)).collect();
    update(&writing, 1, old_playlists, playlists)?;
    let corrections = library.corrections.iter().map(|correction| {
        let mut about = correction.id.0.to_vec();
        about.push(correction.what.field() as u8);
        let mut said = Vec::new();
        bytes::put_correction(&mut said, correction);
        vec![about.into(), said.into()]
    });
    update(&writing, 2, old_corrections, corrections.collect())?;
    writing.execute("REPLACE INTO about VALUES (1, ?1, ?2)", params![library.number as i64, sum(library)])?;
    writing.commit()
}

/// Writes the rows that are new or different, and takes away those that are gone. Gives the `ord` of each new row.
fn update(writing: &Transaction, table: usize, old: Rows, new: Vec<Row>) -> rusqlite::Result<Vec<i64>> {
    let (name, _) = TABLES[table];
    // Where the old rows about each thing are.
    let mut places: BTreeMap<Vec<u8>, Vec<usize>> = BTreeMap::new();
    for (place, (_, row)) in old.iter().enumerate().rev() {
        places.entry(about(row)).or_default().push(place);
    }
    // An old row stays where it is, as long as the order is still right.
    let mut last = 0;
    let stays: Vec<Option<usize>> = new
        .iter()
        .map(|row| {
            let place = places.get_mut(&about(row))?.pop()?;
            let ord = old[place].0;
            (ord > last).then(|| {
                last = ord;
                place
            })
        })
        .collect();
    let known: Vec<Option<i64>> = stays.iter().map(|place| place.map(|place| old[place].0)).collect();
    let (ords, stays) = match between(&known) {
        Some(ords) => (ords, stays),
        // No room between two old rows. Then all rows are written again.
        None => ((1..=new.len() as i64).map(|i| i * GAP).collect(), vec![None; new.len()]),
    };

    let kept: HashSet<usize> = stays.iter().flatten().copied().collect();
    let mut delete = writing.prepare(&format!("DELETE FROM {name} WHERE ord = ?1"))?;
    for (_, (ord, _)) in old.iter().enumerate().filter(|(place, _)| !kept.contains(place)) {
        delete.execute([ord])?;
    }
    let columns = new.first().map_or(0, Vec::len);
    let marks: String = (0..columns).map(|i| format!(", ?{}", i + 2)).collect();
    let mut put = writing.prepare(&if columns == 0 {
        "SELECT 1".to_string()
    } else {
        format!("REPLACE INTO {name} VALUES (?1{marks})")
    })?;
    for ((row, ord), place) in new.into_iter().zip(&ords).zip(stays) {
        if place.is_none_or(|place| old[place].1 != row) {
            put.execute(params_from_iter([Value::Integer(*ord)].into_iter().chain(row)))?;
        }
    }
    Ok(ords)
}

/// Numbers for the rows that have none yet, so that all of them go up. `None` when there is no room.
fn between(known: &[Option<i64>]) -> Option<Vec<i64>> {
    let mut ords: Vec<i64> = Vec::with_capacity(known.len());
    while ords.len() < known.len() {
        let from = ords.last().copied().unwrap_or(0);
        let rest = &known[ords.len()..];
        let missing = rest.iter().take_while(|ord| ord.is_none()).count();
        let next = rest.get(missing).copied().flatten();
        let step = next.map_or(GAP, |next| (next - from) / (missing as i64 + 1));
        if step == 0 {
            return None;
        }
        ords.extend((1..=missing as i64).map(|i| from + i * step));
        ords.extend(next);
    }
    Some(ords)
}

fn about(row: &Row) -> Vec<u8> {
    match row.first() {
        Some(Value::Blob(bytes)) => bytes.clone(),
        Some(Value::Text(text)) => text.clone().into_bytes(),
        _ => Vec::new(),
    }
}

fn song_to(song: &Song) -> Row {
    let grid = song.found_grid;
    let texts = [&song.place, &song.title, &song.artist, &song.album, &song.genre];
    let mut row: Row = vec![song.id.0.to_vec().into()];
    row.extend(texts.map(|text| text.clone().into()));
    row.extend([
        song.seconds.into(),
        grid.map(|grid| grid.bpm).into(),
        grid.map(|grid| grid.first).into(),
        grid.map(|grid| grid.bar).into(),
        song.grid_doubt.into(),
        song.found_key.map(|key| i64::from(key.tonic) * 2 + i64::from(key.minor)).into(),
        song.key_doubt.into(),
        song.added.into(),
    ]);
    row
}

fn song_from(row: &Row) -> Option<Song> {
    let text = |i: usize| if let Value::Text(text) = &row[i] { Some(text.clone()) } else { None };
    let real = |i: usize| if let Value::Real(x) = row[i] { Some(x) } else { None };
    let whole = |i: usize| if let Value::Integer(x) = row[i] { Some(x) } else { None };
    let key = |x: i64| Some(Key { tonic: u8::try_from(x / 2).ok()?, minor: x % 2 == 1 });
    Some(Song {
        id: AudioId(blob(&row[0])?.try_into().ok()?),
        place: text(1)?,
        title: text(2)?,
        artist: text(3)?,
        album: text(4)?,
        genre: text(5)?,
        seconds: real(6)?,
        found_grid: real(7).and_then(|bpm| Some(Grid { bpm, first: real(8)?, bar: whole(9)? != 0 })),
        grid_doubt: whole(10)? != 0,
        found_key: whole(11).and_then(key),
        key_doubt: whole(12)? != 0,
        added: u32::try_from(whole(13)?).ok()?,
    })
}

fn blob(value: &Value) -> Option<&[u8]> {
    if let Value::Blob(bytes) = value { Some(bytes) } else { None }
}

fn playlist_to(playlist: &Playlist, ords: &[i64]) -> Row {
    let mut songs = Vec::with_capacity(8 * playlist.songs.len());
    for &song in &playlist.songs {
        // A place without a song can't be a row. It comes back as it was.
        let ord = ords.get(song as usize).copied().unwrap_or(-1 - i64::from(song));
        songs.extend(ord.to_le_bytes());
    }
    vec![playlist.name.clone().into(), songs.into()]
}

fn playlist_from(row: &Row, songs: &Rows) -> Option<Playlist> {
    let Value::Text(name) = &row[0] else { return None };
    let (ords, []) = blob(&row[1])?.as_chunks::<8>() else { return None };
    let place = |ord: &[u8; 8]| match i64::from_le_bytes(*ord) {
        ord if ord < 0 => u32::try_from(-1 - ord).ok(),
        ord => songs.binary_search_by_key(&ord, |(ord, _)| *ord).ok().map(|place| place as u32),
    };
    Some(Playlist { name: name.clone(), songs: ords.iter().map(place).collect::<Option<_>>()? })
}
