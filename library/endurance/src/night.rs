//! A long random night on a pretend clock. The same seed always gives the same night.

use crate::deck::{Do, PATIENCE, Pair, SECOND};
use crate::dice::Dice;
use crate::held;
use crate::hurt::{self, Hurt};
use crate::look;
use crate::world::{Folder, Mac, Reader, Stick, correct};
use deck_core::{Beats, Frame, Loaded, Press, Track};
use deck_live::Nanos;
use decks_store::{Notebook, Ready};
use decks_types::Grid;
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Instant;

/// What the Rust parts hold may grow by so many MB from the second quarter of a night to the last one, the song on the deck
/// left out. In a night of 400 songs, that is 15 KB for each.
const GROWS: f64 = 3.0;
/// And the memory of the whole program, as Linux sees it. This one also has SQLite in it, and memory that is free but
/// wasn't given back yet.
const ALL_GROWS: f64 = 100.0;

#[derive(Debug, Clone)]
pub struct Plan {
    pub seed: u64,
    /// So many times, another song is put on the deck.
    pub changes: usize,
    /// The longest song, in seconds.
    pub longest: f64,
    /// Goes wrong on purpose, to see that the night notices it.
    pub fault: Option<Fault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// One block is silent when the stick is pulled out.
    SilentBlock,
    /// Somebody keeps each song that was played.
    KeptSongs,
    /// Somebody keeps 100 KB more after each song.
    KeptMemory,
    /// Somebody keeps each file open.
    KeptFiles,
    /// The stick comes back without the corrections of the player.
    LostCorrections,
    /// The player shows the beats that the program found, and not those of the owner.
    FoundBeats,
}

/// What a night did.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub seed: u64,
    pub rate: u32,
    pub block: usize,
    /// Of sound that was made and compared, and how much of it wasn't silent.
    pub sound: f64,
    pub sounding: f64,
    /// How long the night took on the real clock, without its preparation.
    pub took: f64,
    pub counts: BTreeMap<&'static str, usize>,
    /// What the Rust parts hold after each change, in MB, without the song on the deck.
    pub held: Vec<f64>,
    /// The memory of the whole program after each change, in MB.
    pub memory: Vec<f64>,
}

impl Report {
    pub fn count(&self, what: &str) -> usize {
        self.counts.get(what).copied().unwrap_or(0)
    }

    /// The least of these numbers in each quarter of the night. What is never given back is in each of them, also in the
    /// least one.
    fn quarters(all: &[f64]) -> [f64; 4] {
        let part = (all.len() / 4).max(1);
        [0, 1, 2, 3].map(|quarter| all.iter().skip(quarter * part).take(part).copied().fold(f64::INFINITY, f64::min))
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Night {}, {} Hz in blocks of {} frames, on a pretend clock:", self.seed, self.rate, self.block)?;
        writeln!(
            f,
            "  {:.1} minutes of sound were made and compared, {:.1} of them not silent, in {:.1} real minutes",
            self.sound / 60.0,
            self.sounding / 60.0,
            self.took / 60.0
        )?;
        self.counts.iter().try_for_each(|(what, count)| writeln!(f, "  {count:6} {what}"))?;
        let four = |all: &[f64]| Report::quarters(all).map(|mb| format!("{mb:.1}")).join(", ");
        writeln!(
            f,
            "  the memory that is held in each quarter, without the song on the deck: {} MB",
            four(&self.held)
        )?;
        writeln!(f, "  the memory of the whole program in each quarter: {} MB", four(&self.memory))
    }
}

struct Night {
    dice: Dice,
    mac: Mac,
    stick: Stick,
    book: Notebook,
    deck: Pair,
    /// What the owner said about each song, and the player answered that it is saved. Without it, what the program found.
    truth: Vec<Grid>,
    said: Vec<bool>,
    unplayable: Vec<(&'static str, PathBuf)>,
    playable: Vec<Hurt>,
    /// All tracks that the decoder gave us, without keeping them.
    tracks: Vec<Weak<Track>>,
    /// The song on the deck, when it is a whole one.
    playing: Option<usize>,
    loads: u64,
    touch: u64,
    edge: f64,
    fault: Option<Fault>,
    kept: Vec<Arc<Track>>,
    kept_files: Vec<std::fs::File>,
    kept_memory: Vec<Vec<u8>>,
    report: Report,
}

/// Plays it, or says what was wrong, and when.
pub fn night(plan: &Plan) -> Result<Report, String> {
    let folder = Folder::new("night");
    let mut dice = Dice::new(plan.seed);
    let mut mac = Mac::new(&folder, plan.seed, plan.longest);
    let stick = Stick::new(&folder);
    mac.write(ready(&stick)?)?;
    let others = folder.make("others");
    let unplayable = hurt::unplayable(&others, &mac.songs, &mut dice);
    let playable = hurt::playable(&others, &mac.songs);
    let (rate, block) = (dice.one(&[44_100, 48_000, 48_000, 96_000]), dice.one(&[64, 128, 256, 441, 512, 1024]));
    let mut night = Night {
        truth: mac.songs.iter().map(|song| song.grid).collect(),
        said: vec![false; mac.songs.len()],
        book: Notebook::open(&folder.0.join("player")).map_err(|problem| problem.to_string())?,
        deck: Pair::new(rate, block),
        report: Report { seed: plan.seed, rate, block, ..Report::default() },
        dice,
        mac,
        stick,
        unplayable,
        playable,
        tracks: Vec::new(),
        playing: None,
        loads: 0,
        touch: 0,
        edge: 0.0,
        fault: plan.fault,
        kept: Vec::new(),
        kept_files: Vec::new(),
        kept_memory: Vec::new(),
    };
    let (begin, files) = (Instant::now(), look::files());
    for change in 0..plan.changes {
        night.change(files).map_err(|why| {
            let at = night.deck.seconds();
            format!("Night {}, change {change} of {}, after {at:.1} s of sound: {why}", plan.seed, plan.changes)
        })?;
    }
    let mut report = night.report;
    report.sound = night.deck.seconds();
    report.sounding = night.deck.sounding_seconds();
    report.took = begin.elapsed().as_secs_f64();
    report.counts.insert("presses on the buttons", night.deck.presses as usize);
    // Both decks can only be right together when there is something to hear.
    if plan.changes >= 20 && report.sounding < 0.4 * report.sound {
        return Err(format!("most of the night was silent, so it proves little:\n{report}"));
    }
    // The first quarter gets all songs into memory once.
    let grown = |all: &[f64]| Report::quarters(all)[3] - Report::quarters(all)[1];
    if plan.changes >= 100 && (grown(&report.held) > GROWS || grown(&report.memory) > ALL_GROWS) {
        return Err(format!("the memory grows:\n{report}"));
    }
    Ok(report)
}

fn ready(stick: &Stick) -> Result<Ready, String> {
    Ready::test_folder(stick.top()).map_err(|problem| problem.0)
}

impl Night {
    fn count(&mut self, what: &'static str) {
        *self.report.counts.entry(what).or_default() += 1;
    }

    fn change(&mut self, files: Option<usize>) -> Result<(), String> {
        if !self.stick.is_in() {
            self.without_stick()?;
        }
        if self.dice.often(0.15) {
            self.load_hurt()?
        } else {
            self.load_song()?
        }

        // The hands get to work, and all the rest happens while it plays.
        let mut left = self.dice.between(3.0, 25.0);
        self.hands(left);
        for _ in 0..self.dice.below(5) {
            let part = self.dice.between(0.0, left / 2.0);
            self.deck.play(part)?;
            left -= part;
            match self.dice.below(6) {
                0 | 1 => self.try_unplayable()?,
                2 => self.give_up()?,
                3 => self.correct()?,
                4 if self.stick.is_in() => self.pull(),
                _ if self.stick.is_in() => self.check_stick()?,
                _ => {}
            }
        }
        self.deck.play(left)?;
        self.all_is_free(files)
    }

    /// Puts tracks on both decks and starts them.
    fn load(&mut self, real: Loaded, twin: Loaded, long: bool) -> Result<(), String> {
        self.tracks.push(Arc::downgrade(&real.track));
        if self.fault == Some(Fault::KeptSongs) {
            self.kept.push(Arc::clone(&real.track));
        }
        self.deck.finish_hands()?;
        for press in [Press::Bend(0.0), Press::Slip(false)] {
            self.deck.press(press)?;
        }
        if self.dice.often(0.5) {
            self.deck.press(Press::CueDown)?;
            self.deck.press(Press::CueUp)?;
        } else if self.deck.is_playing() {
            self.count("songs loaded over one that played");
        }
        if self.dice.often(0.5) {
            self.deck.press(Press::Tempo(0.0))?;
        }
        self.deck.load(real, twin)?;
        self.loads += 1;
        self.deck.play(0.15)?;
        self.deck.press(Press::Play)?;
        self.deck.play(0.15)?;
        if self.deck.status.track != self.loads {
            return Err(format!("the deck has track {} and not {}", self.deck.status.track, self.loads));
        }
        if long && !self.deck.is_playing() {
            return Err(format!("the new song doesn't start: {:?}", self.deck.status));
        }
        self.count("songs put on the deck");
        Ok(())
    }

    /// Finds a song on the stick and opens it, as the player will.
    fn open(&mut self, song: usize) -> Result<(Arc<Track>, Beats), String> {
        let reader = Reader::new(self.stick.top())?;
        let (on_stick, shown) = reader.song(self.mac.ids[song])?;
        let file = decks_store::music(self.stick.top(), on_stick);
        let grid = if self.fault == Some(Fault::FoundBeats) { on_stick.found_grid } else { shown.grid };
        let track =
            deck_decode::open(&file).map_err(|problem| format!("a good song can't be opened: {problem}"))?.track;
        if self.fault == Some(Fault::KeptFiles) {
            self.kept_files.extend(std::fs::File::open(&file));
        }
        Ok((track, beats(grid, self.mac.songs[song].sound.rate(), on_stick.seconds)))
    }

    /// The same from memory.
    fn in_memory(&self, song: usize) -> Loaded {
        let sound = &self.mac.songs[song].sound;
        let seconds = self.mac.songs[song].frames() as f64 / f64::from(sound.rate());
        Loaded { track: sound.another(), beats: beats(Some(self.truth[song]), sound.rate(), seconds).into() }
    }

    fn load_song(&mut self) -> Result<(), String> {
        // Somebody turns the knob too far, and takes the next song at once.
        let given_up = if self.dice.often(0.1) { 1 + self.dice.below(3) } else { 0 };
        for _ in 0..given_up {
            let song = self.dice.below(self.mac.songs.len());
            let (track, beats) = self.open(song)?;
            self.tracks.push(Arc::downgrade(&track));
            self.deck.load(Loaded { track, beats: beats.into() }, self.in_memory(song))?;
            self.loads += 1;
            self.count("songs replaced before they played");
        }
        let song = self.dice.below(self.mac.songs.len());
        let (track, beats) = self.open(song)?;
        self.playing = Some(song);
        self.load(Loaded { track, beats: beats.into() }, self.in_memory(song), true)
    }

    fn load_hurt(&mut self) -> Result<(), String> {
        let hurt = &self.playable[self.dice.below(self.playable.len())];
        let opened = deck_decode::open(&hurt.file).map_err(|problem| format!("{}: {problem}", hurt.what))?;
        let (track, outcome) = opened.wait();
        if (track.len(), &outcome) != (hurt.sound.len(), &hurt.outcome) {
            return Err(format!("{} is another one now: {:?}, {outcome:?}", hurt.what, track.len()));
        }
        let (twin, long) = (hurt.sound.another(), hurt.sound.len() > Some(100_000));
        let beats = Arc::new(Beats::steady(120.0, 0.0, track.rate(), track.len().unwrap_or(0)));
        self.playing = None;
        self.count("damaged or very short files played");
        self.load(Loaded { track, beats: Arc::clone(&beats) }, Loaded { track: twin, beats }, long)
    }

    fn try_unplayable(&mut self) -> Result<(), String> {
        let (what, file) = self.unplayable[self.dice.below(self.unplayable.len())].clone();
        if let Ok(opened) = deck_decode::open(&file) {
            return Err(format!("{what} was opened: {opened:?}"));
        }
        self.count("files refused");
        Ok(())
    }

    /// Opens songs and forgets them again, at any moment of the decoding.
    fn give_up(&mut self) -> Result<(), String> {
        for _ in 0..1 + self.dice.below(6) {
            let song = self.dice.below(self.mac.songs.len());
            let opened = deck_decode::open(&self.mac.songs[song].file).map_err(|problem| problem.to_string())?;
            if self.dice.often(0.5) {
                let some = self.dice.between(0.0, 0.2);
                self.deck.play(some)?;
            }
            self.tracks.push(Arc::downgrade(&opened.track));
            drop(opened);
            self.count("loads given up");
        }
        Ok(())
    }

    /// The owner moves the beats of a song on the player, most often of the one that plays.
    fn correct(&mut self) -> Result<(), String> {
        let any = self.dice.below(self.mac.songs.len());
        let song = self.playing.filter(|_| self.dice.often(0.8)).unwrap_or(any);
        let old = self.truth[song];
        let (bpm, first) = (old.bpm * self.dice.between(0.97, 1.03), old.first + self.dice.between(-0.05, 0.05));
        let grid = Grid { bpm: bpm.clamp(70.0, 200.0), first: first.max(0.0), bar: self.dice.often(0.5) };
        let id = self.mac.ids[song];
        if !self.stick.is_in() {
            let refused = ready(&self.stick).and_then(|ready| correct(&mut self.book, &ready, id, grid));
            if let Ok(saved) = refused {
                return Err(format!("a correction was saved on a stick that is gone: {saved:?}"));
            }
            self.count("corrections refused without a stick");
            return Ok(());
        }
        correct(&mut self.book, &ready(&self.stick)?, id, grid)?;
        (self.truth[song], self.said[song]) = (grid, true);
        self.count("corrections");
        if self.playing == Some(song) && self.fault != Some(Fault::FoundBeats) {
            // The beats that the stick has now go on the deck, and the twin gets those that were said.
            let reader = Reader::new(self.stick.top())?;
            let (on_stick, shown) = reader.song(id)?;
            let rate = self.mac.songs[song].sound.rate();
            let real = Arc::new(beats(shown.grid, rate, on_stick.seconds));
            let twin = self.in_memory(song).beats;
            if real != twin {
                return Err("the stick gives other beats than those that were just said".into());
            }
            self.deck.press(Press::Beats(real))?;
        }
        Ok(())
    }

    /// The stick goes, most often after its song was read. A file that is open can still be read here.
    fn pull(&mut self) {
        if self.deck.is_reading() {
            self.count("times it was pulled out while its song was being read");
        }
        // What a player still holds of the old stick must not write anywhere.
        let old = Ready::test_folder(self.stick.top()).unwrap();
        self.stick.pull();
        self.count("times the stick was pulled out");
        self.deck.drop_block = self.fault == Some(Fault::SilentBlock);
        let (id, grid) = (self.mac.ids[0], self.truth[0]);
        assert!(self.book.correct(&old, &Default::default(), &[], id, decks_types::What::Grid(Some(grid)), 1).is_err());
        assert!(!self.stick.is_in(), "somebody made a folder where the stick was");
        if self.fault == Some(Fault::LostCorrections) {
            for file in std::fs::read_dir(self.stick.pocket().join(decks_stick::FOLDER)).unwrap().flatten() {
                if file.file_name().to_string_lossy().contains(".C") {
                    std::fs::remove_file(file.path()).unwrap();
                }
            }
        }
    }

    /// The song goes on while the stick is out. Then the stick comes back, perhaps after a visit to the Mac.
    fn without_stick(&mut self) -> Result<(), String> {
        let some = self.dice.between(0.5, 5.0);
        self.deck.play(some)?;
        if Reader::new(self.stick.top()).is_ok() {
            return Err("a stick that is gone can be read".into());
        }
        let song = self.dice.below(self.mac.songs.len());
        let file = self.stick.top().join(decks_stick::FOLDER).join(format!("MUSIC/{song}.mp3"));
        if deck_decode::open(&file).is_ok() {
            return Err("a song of a stick that is gone was opened".into());
        }
        let some = self.dice.between(0.0, 2.0);
        self.deck.play(some)?;
        if self.dice.often(0.3) {
            self.mac.write(Ready::test_folder(self.stick.pocket()).map_err(|problem| problem.0)?)?;
            self.count("visits to the Mac");
        }
        self.stick.plug();
        self.count("times the stick came back");
        self.check_stick()
    }

    /// Everything that the owner said is there, and nothing else.
    fn check_stick(&mut self) -> Result<(), String> {
        let reader = Reader::new(self.stick.top())?;
        for (song, id) in self.mac.ids.iter().enumerate() {
            let (_, shown) = reader.song(*id)?;
            let right = (Some(self.truth[song]), self.said[song], false);
            if (shown.grid, shown.grid_by_owner, shown.grid_disagrees) != right {
                let name = &self.mac.songs[song].name;
                return Err(format!("the grid of {name} is lost: {shown:?} and not {:?}", self.truth[song]));
            }
        }
        self.count("times all grids of the stick were compared");
        Ok(())
    }

    /// Only the song on the deck is still in memory, no decoder goes on, and no file stays open.
    fn all_is_free(&mut self, files: Option<usize>) -> Result<(), String> {
        let whole =
            look::until(PATIENCE, || self.tracks.iter().filter_map(Weak::upgrade).all(|track| track.len().is_some()));
        self.tracks.retain(|track| track.strong_count() > 0);
        if !whole || self.tracks.len() != 1 {
            return Err(format!("{} songs are in memory, and only one is on the deck", self.tracks.len()));
        }
        if !look::until(PATIENCE, || look::decoders().unwrap_or(0) == 0) {
            return Err(format!("{:?} decoders go on, and nobody needs them", look::decoders()));
        }
        if let (Some(before), Some(now)) = (files, look::files())
            && now > before + 4
        {
            return Err(format!("{now} files are open, and {before} at the start"));
        }
        if self.fault == Some(Fault::KeptMemory) {
            self.kept_memory.push(vec![1; 100 << 10]);
        }
        let song = self.tracks[0].upgrade().and_then(|track| track.len()).unwrap_or(0) as usize;
        self.report.held.push(held::mb() - (song * size_of::<Frame>()) as f64 / f64::from(1 << 20));
        self.report.memory.extend(look::memory_mb());
        Ok(())
    }

    /// Plans what the hands do in the next seconds.
    fn hands(&mut self, seconds: f64) {
        let mut at = 0.0;
        loop {
            at += self.dice.between(0.05, 2.0);
            if at >= seconds {
                return;
            }
            let dice = &mut self.dice;
            let size = dice.one(&[1.0 / 32.0, 0.125, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0]);
            let short = dice.between(0.02, 0.8);
            // One press, or two with a short time between them.
            let (first, second) = match dice.below(20) {
                0 | 1 => (Press::Tempo(dice.between(-0.17, 0.17)), None),
                2 => (Press::KeyLock(dice.often(0.6)), None),
                3 | 4 => (Press::LoopBeats(size), None),
                5 | 6 => (Press::LoopIn, Some(Press::LoopOut)),
                7 => (Press::LoopHalve, Some(Press::LoopHalve)),
                8 => (Press::LoopDouble, None),
                9 | 10 => (Press::LoopExit, None),
                11 | 12 => (Press::Jump(if dice.often(0.5) { size } else { -size }), None),
                13 => (Press::Bend(dice.between(-0.1, 0.1)), Some(Press::Bend(0.0))),
                14 => (Press::Slip(true), Some(Press::Slip(false))),
                15 => (Press::Play, Some(Press::Play)),
                16 => (Press::CueDown, Some(Press::Play)),
                17 => (Press::Quantize(dice.often(0.7)), None),
                18 => {
                    at = self.scratch(at);
                    continue;
                }
                _ => {
                    at = self.edge(at);
                    continue;
                }
            };
            let released = matches!(first, Press::CueDown);
            self.press_at(at, first);
            if let Some(second) = second {
                at += short;
                if released {
                    self.press_at(at, Press::CueUp);
                }
                self.press_at(at, second);
            }
        }
    }

    fn press_at(&mut self, at: f64, press: Press) {
        self.deck.later(nanos(at), Do::Press(press));
        self.deck.presses += 1;
    }

    /// A hand that goes back and forth, reported each millisecond. Sometimes it leaves with a push.
    fn scratch(&mut self, at: f64) -> f64 {
        self.touch += 1;
        self.count("scratches");
        let (touch, wide, turns) = (self.touch, self.dice.between(0.02, 0.5), self.dice.between(0.5, 4.0));
        let steps = 50 + self.dice.below(600);
        let place = |step: usize| wide * (turns * std::f64::consts::TAU * step as f64 / steps as f64).sin();
        for step in 0..steps {
            self.deck.later(nanos(at + step as f64 / 1e3), Do::Hand { touch, gone: place(step), on: true });
        }
        let last = if self.dice.often(0.3) {
            Do::Push { touch, gone: place(steps), speed: self.dice.between(-6.0, 6.0), since: SECOND / 1000 }
        } else {
            Do::Hand { touch, gone: place(steps), on: false }
        };
        let end = at + steps as f64 / 1e3;
        self.deck.later(nanos(end), last);
        end
    }

    /// A turn of the edge of the wheel. It counts the whole way since the start of the night.
    fn edge(&mut self, at: f64) -> f64 {
        self.count("nudges with the edge");
        let (far, steps) = (self.dice.between(-0.05, 0.05), 50 + self.dice.below(500));
        for step in 1..=steps {
            let gone = self.edge + far * step as f64 / steps as f64;
            self.deck.later(nanos(at + step as f64 / 1e3), Do::Edge(gone));
        }
        self.edge += far;
        at + steps as f64 / 1e3
    }
}

fn nanos(seconds: f64) -> Nanos {
    (seconds * 1e9) as Nanos
}

fn beats(grid: Option<Grid>, rate: u32, seconds: f64) -> Beats {
    let frames = (seconds * f64::from(rate)).round() as u64;
    grid.map_or_else(Beats::default, |grid| Beats::steady(grid.bpm, grid.first, rate, frames))
}
