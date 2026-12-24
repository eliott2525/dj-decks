//! Three ways to search, with the same answers: rules 34 to 38 of `../SPEC.md`.

use crate::{Ask, Hits, Problem, Search, Sort, words};
use library_types::{Key, Library, Shown};
use memchr::memmem;
use rusqlite::{Connection, OpenFlags, ToSql, params};
use std::path::Path;

/// What each way needs to know about the songs.
struct Songs {
    /// The words of the title, the artist and the album of each song, with one space before each word.
    texts: Vec<String>,
    /// For each [`Sort`]: the places of all songs, in this order.
    orders: [Vec<u32>; 4],
    bpm: Vec<Option<f64>>,
    key: Vec<Option<Key>>,
}

const SORTS: [Sort; 4] = [Sort::Artist, Sort::Title, Sort::Bpm, Sort::Added];

impl Songs {
    fn new(library: &Library, shown: &[Shown]) -> Result<Songs, Problem> {
        if library.songs.len() != shown.len() {
            return Err(Problem::Damaged("The list of what to show doesn't belong to this library.".into()));
        }
        let join = |text: &str| words(text).join(" ");
        let artists: Vec<String> = library.songs.iter().map(|song| join(&song.artist)).collect();
        let titles: Vec<String> = library.songs.iter().map(|song| join(&song.title)).collect();
        let texts = library.songs.iter().zip(artists.iter().zip(&titles)).map(|(song, (artist, title))| {
            let mut text = String::new();
            for part in [title, artist, &join(&song.album)] {
                if !part.is_empty() {
                    text.push(' ');
                    text += part;
                }
            }
            text.shrink_to_fit();
            text
        });
        let texts = texts.collect();
        let bpm: Vec<Option<f64>> = shown.iter().map(|shown| shown.grid.map(|grid| grid.bpm)).collect();

        // Empty ones come last: `false` is before `true`.
        let artist = |i: &u32| (artists[*i as usize].is_empty(), &artists[*i as usize]);
        let title = |i: &u32| (titles[*i as usize].is_empty(), &titles[*i as usize]);
        let mut by_artist: Vec<u32> = (0..library.songs.len() as u32).collect();
        by_artist.sort_by(|a, b| (artist(a), title(a), a).cmp(&(artist(b), title(b), b)));
        // The others start from that order, and `sort_by` keeps it where two are equal.
        let sorted = |by: &dyn Fn(&u32, &u32) -> std::cmp::Ordering| {
            let mut order = by_artist.clone();
            order.sort_by(by);
            order
        };
        let by_title = sorted(&|a, b| title(a).cmp(&title(b)));
        let by_bpm = sorted(&|a, b| match (bpm[*a as usize], bpm[*b as usize]) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        });
        let added = |i: &u32| library.songs[*i as usize].added;
        let by_added = sorted(&|a, b| added(b).cmp(&added(a)));
        let key = shown.iter().map(|shown| shown.key).collect();
        Ok(Songs { texts, orders: [by_artist, by_title, by_bpm, by_added], bpm, key })
    }
}

/// The words of a question. One that is the beginning of another one says nothing new, so it is left out.
fn asked(text: &str) -> Vec<String> {
    let mut all = words(text);
    all.sort();
    // Sorted, a word comes right before those that begin with it.
    let mut asked: Vec<String> = Vec::new();
    for word in all {
        if asked.last().is_some_and(|last| word.starts_with(last.as_str())) {
            asked.pop();
        }
        asked.push(word);
    }
    asked
}

/// Looks through all texts in memory, for each question again. There is no index.
pub struct Memory {
    /// All texts, one after the other, with a line end after each.
    text: Vec<u8>,
    /// Where each text ends.
    ends: Vec<u32>,
    orders: [Vec<u32>; 4],
    bpm: Vec<Option<f64>>,
    key: Vec<Option<Key>>,
}

impl Memory {
    pub fn new(library: &Library, shown: &[Shown]) -> Result<Memory, Problem> {
        let songs = Songs::new(library, shown)?;
        let mut text = Vec::with_capacity(songs.texts.iter().map(|text| text.len() + 1).sum());
        let mut ends = Vec::with_capacity(songs.texts.len());
        for one in &songs.texts {
            text.extend(one.as_bytes());
            text.push(b'\n');
            ends.push(text.len() as u32);
        }
        Ok(Memory { text, ends, orders: songs.orders, bpm: songs.bpm, key: songs.key })
    }

    /// How many bytes it takes.
    pub fn size(&self) -> usize {
        self.text.capacity()
            + 4 * self.ends.capacity()
            + self.orders.iter().map(|order| 4 * order.capacity()).sum::<usize>()
            + size_of::<Option<f64>>() * self.bpm.capacity()
            + size_of::<Option<Key>>() * self.key.capacity()
    }
}

impl Search for Memory {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn find(&self, ask: &Ask) -> Result<Hits, Problem> {
        let mut fits: Vec<bool> = vec![true; self.ends.len()];
        for word in asked(&ask.words) {
            let mut has = vec![false; fits.len()];
            // The space before it says that a word begins here.
            let mut song = 0;
            for at in memmem::find_iter(&self.text, &format!(" {word}")) {
                while self.ends[song] as usize <= at {
                    song += 1;
                }
                has[song] = true;
            }
            fits.iter_mut().zip(has).for_each(|(fits, has)| *fits &= has);
        }
        if let Some((slowest, fastest)) = ask.bpm {
            let inside = |bpm: &Option<f64>| bpm.is_some_and(|bpm| slowest <= bpm && bpm <= fastest);
            fits.iter_mut().zip(&self.bpm).for_each(|(fits, bpm)| *fits &= inside(bpm));
        }
        if let Some(wanted) = ask.goes_with {
            let goes = |key: &Option<Key>| key.is_some_and(|key| key.goes_with(wanted));
            fits.iter_mut().zip(&self.key).for_each(|(fits, key)| *fits = *fits && goes(key));
        }
        let total = fits.iter().filter(|fits| **fits).count();
        let order = self.orders[ask.sort as usize].iter().copied().filter(|&song| fits[song as usize]);
        Ok(Hits { songs: order.skip(ask.skip).take(ask.limit).collect(), total })
    }
}

/// How SQLite looks for a word.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Its index for texts, FTS5, that also has the first one, two and three signs of each word.
    Fts,
    /// `LIKE`, which looks through all texts.
    Like,
}

/// Lets SQLite do all of it: words, filters, order and pages.
pub struct Sqlite {
    db: Connection,
    kind: Kind,
}

fn problem(err: rusqlite::Error) -> Problem {
    Problem::Stick(format!("The file for the search can't be used: {err}."))
}

fn key_number(key: Key) -> i64 {
    i64::from(key.tonic) * 2 + i64::from(key.minor)
}

impl Sqlite {
    /// Makes the file. The Mac could do this, and put it on the stick.
    pub fn make(library: &Library, shown: &[Shown], file: &Path, kind: Kind) -> Result<Sqlite, Problem> {
        match std::fs::remove_file(file) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(Problem::Stick(format!("The old file for the search can't be replaced: {err}.")));
            }
            _ => {}
        }
        let songs = Songs::new(library, shown)?;
        let mut db = Connection::open(file).map_err(problem)?;
        fill(&mut db, &songs, kind).map_err(problem)?;
        Ok(Sqlite { db, kind })
    }

    /// Opens a file that is there already, and only reads it.
    pub fn open(file: &Path, kind: Kind) -> Result<Sqlite, Problem> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Ok(Sqlite { db: Connection::open_with_flags(file, flags).map_err(problem)?, kind })
    }

    fn ask(&self, ask: &Ask) -> rusqlite::Result<Hits> {
        let words = asked(&ask.words);
        let mut values: Vec<Box<dyn ToSql>> = Vec::new();
        let mut value = |value: Box<dyn ToSql>| {
            values.push(value);
            format!("?{}", values.len())
        };
        let mut rules = Vec::new();
        if self.kind == Kind::Fts && !words.is_empty() {
            let question: Vec<String> = words.iter().map(|word| format!("\"{word}\"*")).collect();
            let question = value(Box::new(question.join(" ")));
            rules.push(format!("song.place IN (SELECT rowid FROM fts WHERE fts MATCH {question})"));
        }
        if self.kind == Kind::Like {
            // `%` stands for any text. No word has one of the signs that mean something here.
            let one = |word: &String| format!("text LIKE {}", value(Box::new(format!("% {word}%"))));
            rules.extend(all_of(words.iter().map(one).collect()));
        }
        if let Some((slowest, fastest)) = ask.bpm {
            rules.push(format!("bpm BETWEEN {} AND {}", value(Box::new(slowest)), value(Box::new(fastest))));
        }
        if let Some(wanted) = ask.goes_with {
            let keys: Vec<String> =
                Key::all().filter(|key| key.goes_with(wanted)).map(|key| key_number(key).to_string()).collect();
            rules.push(format!("key IN ({})", keys.join(",")));
        }
        let rules = if rules.is_empty() { "1".to_string() } else { rules.join(" AND ") };

        let count = format!("SELECT count(*) FROM song WHERE {rules}");
        let total: i64 =
            self.db.prepare_cached(&count)?.query_row(rusqlite::params_from_iter(values.iter()), |row| row.get(0))?;
        let page = format!(
            "SELECT place FROM song WHERE {rules} ORDER BY {} LIMIT {} OFFSET {}",
            ["by_artist", "by_title", "by_bpm", "by_added"][ask.sort as usize],
            i64::try_from(ask.limit).unwrap_or(i64::MAX),
            i64::try_from(ask.skip).unwrap_or(i64::MAX),
        );
        let songs = self
            .db
            .prepare_cached(&page)?
            .query_map(rusqlite::params_from_iter(values.iter()), |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Hits { songs, total: total as usize })
    }
}

/// "All of these", as pairs in pairs. SQLite only takes 1000 levels of brackets, and a list of `AND` has one for each.
fn all_of(mut rules: Vec<String>) -> Option<String> {
    while rules.len() > 1 {
        rules = rules
            .chunks(2)
            .map(|pair| if pair.len() == 2 { format!("({})", pair.join(" AND ")) } else { pair[0].clone() })
            .collect();
    }
    rules.pop()
}

fn fill(db: &mut Connection, songs: &Songs, kind: Kind) -> rusqlite::Result<()> {
    // It can always be made again, so nothing has to be safe while we fill it.
    db.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
    let writing = db.transaction()?;
    writing.execute_batch(
        "CREATE TABLE song (place INTEGER PRIMARY KEY, text TEXT, bpm REAL, key INTEGER,
            by_artist INTEGER, by_title INTEGER, by_bpm INTEGER, by_added INTEGER);",
    )?;
    if kind == Kind::Fts {
        // Our words are already cut, small and without accents. `ascii` cuts only at spaces, and never touches a sign
        // that isn't ASCII. `detail = none`: we don't ask where in the text a word is.
        writing.execute_batch(
            "CREATE VIRTUAL TABLE fts USING fts5(text, content = '', tokenize = 'ascii', prefix = '1 2 3',
                detail = 'none', columnsize = 0);",
        )?;
    }
    let mut ranks = vec![[0_u32; SORTS.len()]; songs.texts.len()];
    for sort in SORTS {
        for (rank, &song) in songs.orders[sort as usize].iter().enumerate() {
            ranks[song as usize][sort as usize] = rank as u32;
        }
    }
    {
        let mut row = writing.prepare("INSERT INTO song VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
        for (place, [artist, title, bpm, added]) in ranks.into_iter().enumerate() {
            let text = (kind == Kind::Like).then_some(&songs.texts[place]);
            let key = songs.key[place].map(key_number);
            row.execute(params![place as i64, text, songs.bpm[place], key, artist, title, bpm, added])?;
        }
        if kind == Kind::Fts {
            let mut row = writing.prepare("INSERT INTO fts (rowid, text) VALUES (?1, ?2)")?;
            for (place, text) in songs.texts.iter().enumerate() {
                row.execute(params![place as i64, text])?;
            }
        }
    }
    writing.execute_batch(
        "CREATE INDEX song_artist ON song (by_artist); CREATE INDEX song_title ON song (by_title);
         CREATE INDEX song_bpm ON song (by_bpm); CREATE INDEX song_added ON song (by_added);",
    )?;
    if kind == Kind::Fts {
        writing.execute_batch("INSERT INTO fts (fts) VALUES ('optimize');")?;
    }
    writing.commit()?;
    db.execute_batch("ANALYZE;")
}

impl Search for Sqlite {
    fn name(&self) -> &'static str {
        if self.kind == Kind::Fts { "fts5" } else { "like" }
    }

    fn find(&self, ask: &Ask) -> Result<Hits, Problem> {
        self.ask(ask).map_err(problem)
    }
}

/// All ways that we compare, ready to search this library. `shown` has one for each song. The first one is the one that
/// we would take. Those that need a file make it in `folder`.
pub fn searches(library: &Library, shown: &[Shown], folder: &Path) -> Result<Vec<Box<dyn Search>>, Problem> {
    Ok(vec![
        Box::new(Memory::new(library, shown)?),
        Box::new(Sqlite::make(library, shown, &folder.join("search-fts.db"), Kind::Fts)?),
        Box::new(Sqlite::make(library, shown, &folder.join("search-like.db"), Kind::Like)?),
    ])
}
