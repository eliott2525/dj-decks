//! What a real day does with a stick, step by step, and what is promised after each part of it.
//!
//! A Mac fills the stick with music, waveforms and a library. Songs go and come, once there is too little room, once
//! the owner stops it, and once all waveforms are drawn again. Three players correct songs in between. The Mac takes
//! these corrections over, and takes them off the stick one `fill` later (N2 and N3).

use crate::dice::Dice;
use crate::judge::{Class, Seen};
use crate::ways::Way;
use decks_stick::Ready;
use decks_store::{Load, Problem, Step as Tell};
use decks_types::{AudioId, Correction, Device, Field, Grid, Key, Library, Playlist, Song, What};
use decks_wave::{Column, Wave};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub const PLAYERS: usize = 3;
/// How many songs the owner has.
const SONGS: usize = 64;

pub enum Step {
    /// The Mac writes these songs. `stop`: the owner stops it when this many songs are copied.
    Fill { songs: Vec<usize>, drawing: u8, stop: Option<usize>, fits: bool },
    /// A player corrects some songs.
    Correct { player: usize, all: Vec<(usize, What)> },
}

impl fmt::Debug for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Fill { songs, stop, fits, .. } => {
                let how = if stop.is_some() {
                    ", stopped"
                } else if *fits {
                    ""
                } else {
                    ", too many"
                };
                write!(f, "fill with {} songs{how}", songs.len())
            }
            Step::Correct { player, all } => write!(f, "{} corrections of player {player}", all.len()),
        }
    }
}

pub struct Day {
    seed: u64,
    pub steps: Vec<Step>,
    /// The folder with the music of the owner.
    music: PathBuf,
}

fn id(song: usize) -> AudioId {
    let sum = blake3::hash(&song.to_le_bytes());
    AudioId(*sum.as_bytes().first_chunk().unwrap())
}

impl Day {
    /// Writes the music files of the owner into this folder.
    pub fn new(seed: u64, music: &Path) -> Day {
        let grid = |bpm: f64| What::Grid(Some(Grid { bpm, first: 0.125, bar: true }));
        let key = |tonic| What::Key(Some(Key { tonic, minor: true }));
        let fill = |songs: Vec<usize>| Step::Fill { songs, drawing: 2, stop: None, fits: true };
        let steps = vec![
            Step::Fill { songs: (0..8).collect(), drawing: 1, stop: None, fits: true },
            Step::Correct { player: 0, all: vec![(0, grid(120.5)), (1, key(3))] },
            // It sees what the first player said, and says something else.
            Step::Correct { player: 1, all: vec![(0, grid(121.0))] },
            // Three songs go, and seven come.
            Step::Fill { songs: (3..15).collect(), drawing: 1, stop: None, fits: true },
            Step::Correct { player: 2, all: vec![(4, What::Found(Field::Grid)), (5, grid(99.0))] },
            // All waveforms are drawn again. The first corrections leave the stick.
            fill((3..15).collect()),
            Step::Correct { player: 0, all: vec![(5, grid(99.5)), (6, What::Key(None))] },
            // More than there is room for: the old songs have to go first.
            Step::Fill { songs: (10..SONGS).collect(), drawing: 2, stop: None, fits: false },
            Step::Correct { player: 1, all: vec![(12, key(7))] },
            Step::Fill { songs: (0..3).chain(12..24).collect(), drawing: 2, stop: Some(2), fits: true },
            fill((0..3).chain(12..24).collect()),
            Step::Correct { player: 2, all: vec![(12, key(8)), (1, key(4))] },
            fill((0..12).collect()),
            // Nothing new. But the stick can forget the last corrections now.
            fill((0..12).collect()),
        ];
        let day = Day { seed, steps, music: music.to_owned() };
        std::fs::create_dir_all(music).unwrap();
        (0..SONGS).for_each(|song| std::fs::write(day.file(song), day.sound(song)).unwrap());
        day
    }

    fn file(&self, song: usize) -> PathBuf {
        self.music.join(format!("{song}.mp3"))
    }

    /// The bytes of a music file: from 40 to 300 KB.
    pub fn sound(&self, song: usize) -> Vec<u8> {
        let mut dice = Dice(self.seed ^ (song as u64) << 32);
        let length = 40_000 + dice.below(260_000);
        (0..length / 8).flat_map(|_| dice.next().to_le_bytes()).collect()
    }

    /// Each tenth song has no waveform.
    pub fn wave(&self, song: usize, drawing: u8) -> Option<Vec<u8>> {
        let mut dice = Dice(self.seed ^ (song as u64) << 32 ^ u64::from(drawing) << 16);
        let count = 1_000 + 40 * song;
        let mut column = || dice.next().to_le_bytes();
        let columns = (0..count).map(|_| column()).map(|c| Column { peak: c[0], low: c[1], mid: c[2], high: c[3] });
        let wave = Wave { rate: 44_100, frames: count as u64 * 294, columns: columns.collect() };
        (song % 10 != 9).then(|| wave.to_bytes())
    }

    pub fn number(&self, song: AudioId) -> Option<usize> {
        (0..SONGS).find(|one| id(*one) == song)
    }

    fn song(&self, song: usize) -> Song {
        Song {
            id: id(song),
            place: String::new(),
            size: 0,
            sum: [0; 16],
            title: format!("Été numéro {song}"),
            artist: ["Müller & Søn", "The Example", "夜の海"][song % 3].into(),
            album: String::new(),
            genre: "Test".into(),
            seconds: 100.0 + song as f64,
            found_grid: Some(Grid { bpm: 100.0 + song as f64, first: 0.25, bar: false }),
            beats_doubt: song.is_multiple_of(5),
            bar_doubt: true,
            found_key: Some(Key { tonic: (song % 12) as u8, minor: false }),
            key_doubt: false,
            damage: Default::default(),
            added: 20_000,
        }
    }
}

/// Everything that lies outside of the stick, and survives when its power is cut.
#[derive(Clone, Default)]
pub struct World {
    /// All corrections that the Mac ever saw, and the number that it wrote last.
    known: Vec<Correction>,
    last: u64,
    /// The notebook of each player.
    books: Vec<Vec<u8>>,
}

impl World {
    pub fn new() -> World {
        // The form of a notebook is in `store/src/notebook.rs`. A number by chance would make each run another one.
        let book = |player: usize| {
            let mut bytes = b"DJDECKSN".to_vec();
            bytes.extend(2u32.to_le_bytes());
            bytes.extend(device(player).0.to_le_bytes());
            bytes.extend(0u64.to_le_bytes());
            let sum = blake3::hash(&bytes);
            bytes.extend(&sum.as_bytes()[..8]);
            bytes
        };
        World { books: (0..PLAYERS).map(book).collect(), ..World::default() }
    }

    /// The same, but the players have already counted as far as in the other one. A count is saved before it is used.
    pub fn with_books_of(&self, other: &World) -> World {
        World { books: other.books.clone(), ..self.clone() }
    }
}

pub fn device(player: usize) -> Device {
    Device(0x00c0_ffe1 + player as u32)
}

/// A correction that a player is making. Its stamp isn't known yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attempt {
    by: Device,
    id: AudioId,
    what: What,
}

impl Attempt {
    pub fn is(&self, one: &Correction) -> bool {
        (one.stamp.by, one.id, one.what) == (self.by, self.id, self.what)
    }
}

/// What is promised at one moment.
#[derive(Debug, Clone, Default)]
pub struct Promise {
    /// The place in the list of libraries of the last one that was published.
    pub library: Option<usize>,
    /// The one after it is being published.
    pub next: bool,
    /// All corrections that a player got an `Ok` for.
    pub must: Vec<Correction>,
    pub trying: Option<Attempt>,
    /// This many steps are done, and whether the next one has begun.
    pub step: usize,
    pub doing: bool,
    /// A cut left a library that isn't finished, and no new one was written since.
    pub unfinished: bool,
}

/// The day as it goes on.
pub struct Story<'a> {
    pub day: &'a Day,
    pub way: &'a dyn Way,
    /// Every library that was on the stick, in their order.
    pub libraries: Vec<Library>,
    pub now: Promise,
    pub world: World,
    /// Where the players keep their notebooks.
    books: PathBuf,
    /// Is called with each new promise, right after it was given.
    mark: Option<&'a dyn Fn(usize)>,
    pub promises: Vec<Promise>,
    /// What `fill` said in the last step, and when.
    pub said: Vec<(Instant, String)>,
}

fn text(what: &str, problem: Problem) -> String {
    format!("{what}: {problem:?}")
}

impl<'a> Story<'a> {
    pub fn new(day: &'a Day, way: &'a dyn Way, world: World, books: &Path) -> Story<'a> {
        let story = Story {
            day,
            way,
            libraries: Vec::new(),
            now: Promise::default(),
            world,
            books: books.to_owned(),
            mark: None,
            promises: Vec::new(),
            said: Vec::new(),
        };
        for (player, bytes) in story.world.books.iter().enumerate() {
            let folder = story.book(player);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("NOTEBOOK"), bytes).unwrap();
        }
        story
    }

    pub fn marked(self, mark: &'a dyn Fn(usize)) -> Story<'a> {
        Story { mark: Some(mark), ..self }
    }

    /// Goes on after a power cut, with what was found on the stick then.
    pub fn goes_on(mut self, promise: &Promise, seen: &Seen) -> Story<'a> {
        let (library, notes) = (seen.read.clone(), &seen.notes);
        let unfinished = seen.library.0 == Class::Older;
        self.now = Promise { next: false, trying: None, doing: false, unfinished, ..promise.clone() };
        self.now.library = library.is_some().then_some(0);
        self.libraries = library.into_iter().collect();
        // A correction that was never promised can be there all the same. From now on it must stay.
        let seen = |one: &&Correction| promise.trying.is_some_and(|trying| trying.is(one));
        let new = notes.iter().filter(seen).filter(|one| !promise.must.contains(one));
        self.now.must.extend(new.cloned());
        self
    }

    fn book(&self, player: usize) -> PathBuf {
        self.books.join(format!("player-{player}"))
    }

    fn books(&self) -> Vec<Vec<u8>> {
        (0..PLAYERS).map(|player| std::fs::read(self.book(player).join("NOTEBOOK")).unwrap()).collect()
    }

    /// The Mac and the players as they are now, also in the middle of a step.
    pub fn world_now(&self) -> World {
        World { books: self.books(), ..self.world.clone() }
    }

    fn note(&mut self) {
        if let Some(mark) = self.mark {
            self.promises.push(self.now.clone());
            mark(self.promises.len() - 1);
        }
    }

    /// Looks whether the library that was being published is there now.
    fn saw(&mut self, top: &Path) {
        if !self.now.next {
            return;
        }
        if let Ok(read) = self.way.read(top)
            && self.libraries.last().map(|library| library.number) != Some(read.library.number)
        {
            self.libraries.push(read.library);
            (self.now.library, self.now.next, self.now.unfinished) = (Some(self.libraries.len() - 1), false, false);
            self.note();
        }
    }

    /// Does the next step. After an error, `now` says what was being done.
    pub fn step(&mut self, stick: &Ready) -> Result<(), String> {
        let day = self.day;
        self.said.clear();
        self.now.doing = true;
        self.note();
        match &day.steps[self.now.step] {
            Step::Fill { songs, drawing, stop, fits } => self.fill(stick, songs, *drawing, *stop, *fits)?,
            Step::Correct { player, all } => {
                let library = match self.way.read(stick.top()) {
                    Ok(read) => read.library,
                    Err(Problem::Nothing | Problem::Damaged(_)) => Library::default(),
                    Err(problem) => return Err(text("read", problem)),
                };
                for (song, what) in all {
                    let trying = Attempt { by: device(*player), id: id(*song), what: *what };
                    self.now.trying = Some(trying);
                    self.note();
                    let new = self.way.correct(stick, &self.book(*player), &library, trying.id, *what);
                    let new = new.map_err(|problem| text("correct", problem))?;
                    assert!(trying.is(&new), "the notebook has another number: {new:?}");
                    self.now.must.push(new);
                    self.now.trying = None;
                    self.note();
                }
            }
        }
        self.world.books = self.books();
        (self.now.step, self.now.doing) = (self.now.step + 1, false);
        self.note();
        Ok(())
    }

    fn fill(
        &mut self,
        stick: &Ready,
        songs: &[usize],
        drawing: u8,
        stop_at: Option<usize>,
        fits: bool,
    ) -> Result<(), String> {
        let (day, way, top) = (self.day, self.way, stick.top());
        let before = match way.read(top) {
            Ok(read) => read.library,
            Err(Problem::Nothing | Problem::Damaged(_)) => Library::default(),
            Err(problem) => return Err(text("read", problem)),
        };
        // N2: first the Mac takes over what is there.
        let notes = way.notes(top).map_err(|problem| text("read corrections", problem))?.all;
        for one in before.corrections.iter().chain(&notes) {
            if !self.world.known.contains(one) {
                self.world.known.push(one.clone());
            }
        }
        let playlist = Playlist { name: "All".into(), songs: (0..songs.len() as u32).collect() };
        let load = Load {
            library: Library {
                decoder: 1,
                songs: songs.iter().map(|song| day.song(*song)).collect(),
                playlists: vec![playlist],
                // N2a: all of them, also those that don't count any more.
                corrections: self.world.known.clone(),
                ..Library::default()
            },
            files: songs.iter().map(|song| day.file(*song)).collect(),
            wave: &|id| day.wave(day.number(id)?, drawing),
            still: &|_, _| true,
            last: self.world.last,
        };
        let stop = AtomicBool::new(false);
        let earlier = self.libraries.len();
        let filled = way.fill(stick, &load, &stop, &mut |step| {
            self.saw(top);
            let of = |bytes| if bytes == 0 { "begin" } else { "go on" };
            let short = match &step {
                Tell::Copying { title, bytes, .. } => format!("copying {title}, {}", of(*bytes)),
                other => format!("{other:?}"),
            };
            if self.said.last().is_none_or(|(_, last)| *last != short) {
                self.said.push((Instant::now(), short));
            }
            match step {
                Tell::Publishing => {
                    self.now.next = true;
                    self.note();
                }
                Tell::Copying { number, .. } if stop_at.is_some_and(|at| number > at) => {
                    stop.store(true, Ordering::Relaxed);
                }
                _ => {}
            }
        });
        let filled = filled.map_err(|problem| text("fill", problem))?;
        self.saw(top);
        if self.now.next {
            return Err("fill said Ok, but the new library can't be read".into());
        }
        self.world.last = filled.library.number;
        if way.is_whole() && before.number > 0 {
            // S10a: each library that a player could find is all of the old one, or all of the new one.
            let part = |library: &&Library| library.songs != before.songs && library.songs.len() != songs.len();
            // A panic counts as a broken rule. An error only means that the owner has to do something.
            if let Some(part) = self.libraries[earlier..].iter().find(part) {
                panic!("a player could find {} songs of the new {}", part.songs.len(), songs.len());
            }
            if filled.old_stays {
                assert!(filled.library.songs == before.songs, "the library from before didn't stay");
                assert!(!fits || stop_at.is_some(), "not all songs are there: {:?}", filled.failed);
                // Nothing leaves the stick now, also no correction.
                return Ok(());
            }
        }
        if fits && stop_at.is_none() && (filled.library.songs.len() != songs.len() || !filled.failed.is_empty()) {
            return Err(format!("not all songs are there: {} bytes missing, {:?}", filled.missing, filled.failed));
        }
        // N3: only what the library before this one had already itself.
        for player in 0..PLAYERS {
            let of = |one: &&Correction| {
                one.stamp.by == device(player) && (way.clears_early() || before.corrections.contains(one))
            };
            let taken: Vec<Correction> = notes.iter().filter(of).cloned().collect();
            if !taken.is_empty() {
                way.clear(stick, device(player), &taken).map_err(|problem| text("clear", problem))?;
            }
        }
        Ok(())
    }
}
