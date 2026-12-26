//! The songs of one run: what each of them has to say before it can go on the deck, and what the deck gets of it, and when.
//! `deck-load` reads the files.
//!
//! - A song goes on the deck as soon as its first second is decoded. Until then, what is on the deck stays there. It also
//!   stays when the new song can't be played, and when somebody has chosen another one in the meantime.
//! - What the library of a stick says about the beats only counts when the whole file is the one that the Mac wrote. So
//!   these beats come a little later than the sound. Rule 23a of `engine/SPEC.md` says what they change on a deck that
//!   plays: nothing, until the next press.

use crate::beats_file;
use crate::feeder::Placed;
use crate::grid::{Grid, Source};
use crate::hash::Hash;
use crate::music::{beats_mark, grid_of, made_up, sound_mark};
use crate::nowhere::{Coming, Ready};
use crate::options::Options;
use crate::os;
use crate::report::say;
use crate::script::short;
use crate::search::Finding;
use crate::stick::{Checked, Chosen, Shelf, changed};
use crate::times::rounded;
use deck_core::{Beats, Loaded, MAX_FRAMES, Track};
use deck_decode::Outcome;
use deck_live::Nanos;
use deck_load::{Identity, Load, Step, Told};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

/// The report lists at most this many songs. The text says how many there were.
const MOST_LISTED: usize = 100;
/// How often a song is looked at while nothing plays yet.
const LOOK: Duration = Duration::from_micros(500);
/// How long a song that can't be played may still take to say what is in its file. A stick can also never answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// Whoever waits for a song longer than this hears why nothing happens.
const LONG: Duration = Duration::from_secs(3);

pub const COMING: &str = "they come while it plays, as soon as the whole file was compared with the library";

/// A song that somebody can choose, with what is known before its file is opened.
#[derive(Debug, Clone)]
pub struct Wanted {
    /// As in the command line. Empty for a track that was made up.
    pub file: PathBuf,
    from: From,
    /// `--bpm` and `--first`. They only count for the song of the command line.
    given: (Option<f64>, Option<f64>),
}

#[derive(Debug, Clone)]
enum From {
    MadeUp(Arc<Track>),
    /// A music file, and what the file next to it says about its beats.
    File(Option<Grid>),
    Stick(Box<Chosen>),
}

impl Wanted {
    /// Says what is wrong with the name, or with what is known about the beats. It doesn't look at the music.
    pub fn read(name: &OsStr, shelf: Option<&Shelf>, given: (Option<f64>, Option<f64>)) -> Result<Wanted, String> {
        let from = match shelf {
            Some(shelf) => From::Stick(Box::new(shelf.choose(&name.to_string_lossy())?)),
            None => match made_up(name)? {
                Some(track) => From::MadeUp(track),
                // When both are given, nobody needs to know more, and a mistake in the beats file doesn't matter.
                None if matches!(given, (Some(_), Some(_))) => From::File(None),
                None => From::File(beats_file::read(Path::new(name))?.map(Grid::from)),
            },
        };
        let why = match &from {
            From::MadeUp(_) | From::File(Some(_)) => None,
            From::File(None) => Some("'--first' needs '--bpm' too, because this track has no known beats".to_string()),
            From::Stick(chosen) => chosen.why_no_grid().map(|why| format!("'--first' needs '--bpm' too. {why}")),
        };
        if let ((None, Some(_)), Some(why)) = (given, why) {
            return Err(why);
        }
        let file = match &from {
            From::MadeUp(_) => PathBuf::new(),
            From::File(_) => name.into(),
            From::Stick(chosen) => chosen.place.file.clone(),
        };
        Ok(Wanted { file, from, given })
    }

    /// All songs of a stick, in its order.
    pub fn all(shelf: &Shelf) -> Vec<Wanted> {
        shelf.all().map(Wanted::of_stick).collect()
    }

    fn of_stick(chosen: Chosen) -> Wanted {
        Wanted { file: chosen.place.file.clone(), from: From::Stick(Box::new(chosen)), given: (None, None) }
    }

    /// For the screen.
    pub fn name(&self) -> String {
        let file = || self.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.title().map_or_else(file, String::from)
    }

    fn title(&self) -> Option<&str> {
        match &self.from {
            From::Stick(chosen) => Some(&chosen.place.title),
            _ => None,
        }
    }

    /// The files that nothing may be written over.
    pub fn files(&self) -> Vec<PathBuf> {
        match &self.from {
            From::MadeUp(_) => Vec::new(),
            From::File(_) => vec![self.file.clone(), beats_file::path_for(&self.file)],
            From::Stick(_) => vec![self.file.clone()],
        }
    }
}

/// What the bytes of a file are.
#[derive(Debug, Clone, Copy)]
struct Bytes {
    identity: Identity,
    sum: Option<[u8; 16]>,
    after_ms: f64,
}

/// What can happen to a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// It waits for room in the memory, or that is over.
    NoRoom,
    /// Its first second is there.
    Open,
    Refused,
    /// The whole file was read, so everything about it is known.
    Read,
    End,
}

/// A song that was chosen.
#[derive(Debug)]
pub struct Song {
    wanted: Wanted,
    load: Option<Load>,
    /// `None` until it can play, and again after another song took its place.
    track: Option<Arc<Track>>,
    /// When it was chosen, since the start. `None` for what was loaded before it.
    at: Option<Nanos>,
    on_deck_at: Option<Nanos>,
    /// When the deck got its beats. `None` when it has none.
    beats_at: Option<Nanos>,
    first_sound_ms: Option<f64>,
    /// Its reading and its decoding were ended, so its track can end before the music does.
    stopped: bool,
    /// How long the music is, as far as that was known when it was stopped.
    whole_seconds: Option<f64>,
    /// The songs before it still fill the memory.
    no_room: bool,
    refused: Option<String>,
    bytes: Option<Bytes>,
    end: Option<(f64, Outcome)>,
    /// Somebody chose another one before this one could play.
    left: bool,
    /// The run is over, so the deck can't get anything more.
    over: bool,
    /// It is known what the deck may get, even if that is nothing.
    settled: bool,
    /// What the library says, now that the file was compared. Only for a stick.
    checked: Option<Checked>,
    grid: Option<Grid>,
    /// Beats are known, and the deck can't use them in this track.
    unusable: bool,
    /// From [`beats_mark`].
    beats_mark: String,
}

impl Song {
    /// Begins to load it.
    pub fn choose(wanted: Wanted, at: Option<Nanos>) -> Song {
        let load = match &wanted.from {
            From::MadeUp(_) => None,
            From::File(_) => Some(Load::start(&wanted.file, None)),
            From::Stick(chosen) => Some(Load::start(&wanted.file, Some(chosen.expected))),
        };
        let mut song = Song {
            load,
            track: None,
            at,
            on_deck_at: None,
            beats_at: None,
            first_sound_ms: None,
            stopped: false,
            whole_seconds: None,
            no_room: false,
            refused: None,
            bytes: None,
            end: None,
            left: false,
            over: false,
            settled: false,
            checked: None,
            grid: None,
            unusable: false,
            beats_mark: beats_mark(None),
            wanted,
        };
        match &song.wanted.from {
            From::MadeUp(_) => song.settle(Some(Grid::made_up())),
            From::File(known) => song.settle(known.clone()),
            // Nothing in the file can change this any more.
            From::Stick(chosen) => {
                if matches!(song.wanted.given, (Some(_), Some(_))) || chosen.why_no_grid().is_some() {
                    song.settle(None);
                }
            }
        }
        song
    }

    /// `known` is what somebody else than the options says about the beats.
    fn settle(&mut self, known: Option<Grid>) {
        self.settled = true;
        self.grid = grid_of(self.wanted.given, known);
        self.beats_mark = beats_mark(self.grid.as_ref());
    }

    /// What has happened to it since the last look. It never waits.
    fn turn(&mut self) -> Option<Change> {
        if self.left {
            return None;
        }
        if let From::MadeUp(track) = &self.wanted.from {
            // It is always there.
            if self.track.is_some() || self.on_deck_at.is_some() {
                return None;
            }
            self.track = Some(Arc::clone(track));
            return Some(Change::Open);
        }
        let Told { after, step } = self.load.as_mut()?.turn()?;
        let after_ms = after.as_secs_f64() * 1000.0;
        Some(match step {
            Step::NoRoom(waits) => {
                self.no_room = waits;
                Change::NoRoom
            }
            Step::Open(track) => {
                self.track = Some(track);
                self.first_sound_ms = Some(after_ms);
                Change::Open
            }
            Step::Refused(why) => {
                self.refused = Some(why);
                Change::Refused
            }
            Step::Read { identity, sum } => {
                self.bytes = Some(Bytes { identity, sum, after_ms });
                self.compare();
                Change::Read
            }
            Step::End(outcome) => {
                self.end = Some((after_ms, outcome));
                Change::End
            }
        })
    }

    /// Decides what the library may say about it.
    fn compare(&mut self) {
        let From::Stick(chosen) = &self.wanted.from else { return };
        let read = self.bytes.map(|bytes| (bytes.identity, bytes.after_ms));
        let checked = chosen.as_ref().clone().check(read, !self.over);
        if !self.settled && !self.over {
            self.settle(checked.grid.clone());
        }
        self.checked = Some(checked);
    }

    /// Waits until it can play. `whole` waits until nothing about it can change any more.
    pub fn wait(&mut self, whole: bool) -> Result<(), String> {
        let begun = Instant::now();
        let mut told = false;
        loop {
            while self.turn().is_some() {}
            if !told && begun.elapsed() > LONG {
                told = true;
                let why = if self.no_room {
                    "The songs before it still fill the memory."
                } else {
                    "Its file comes slowly, or not at all."
                };
                say(true, &format!("Still waiting for '{}'. {why}\n", self.wanted.name()));
            }
            let stick = matches!(self.wanted.from, From::Stick(_));
            if let Some(why) = &self.refused {
                // Then it can also say whether that is the right file.
                if !stick || self.bytes.is_some() || begun.elapsed() > PATIENCE {
                    return Err(self.cant_play(why));
                }
            } else if self.track.is_some()
                && (!whole || self.load.is_none() || (self.bytes.is_some() && self.end.is_some()))
            {
                return Ok(());
            }
            std::thread::sleep(LOOK);
        }
    }

    fn cant_play(&self, why: &str) -> String {
        match &self.wanted.from {
            From::Stick(chosen) => chosen.cant_play(why, self.bytes.map_or(Identity::Unknown, |bytes| bytes.identity)),
            _ => format!("can't play '{}': {why}", self.wanted.file.display()),
        }
    }

    /// The track, with the beats that it may have by now.
    fn loaded(&mut self) -> Option<Loaded> {
        let track = Arc::clone(self.track.as_ref()?);
        let beats = self.grid.as_ref().map_or_else(Beats::default, |grid| {
            Beats::steady(grid.bpm, grid.first, track.rate(), track.len().unwrap_or(MAX_FRAMES))
        });
        if beats.places().is_empty()
            && let Some(grid) = self.grid.take()
        {
            self.unusable = true;
            if matches!(grid.from, Source::Owner | Source::Program)
                && let Some(checked) = &mut self.checked
            {
                checked.unusable();
            }
        }
        Some(Loaded { track, beats: Arc::new(beats) })
    }

    /// Another song has taken its place, or nobody wants it any more. This ends the reading and the decoding.
    fn let_go(&mut self) {
        self.stop();
        self.track = None;
    }

    fn stop(&mut self) {
        self.whole_seconds = self.seconds();
        self.stopped = true;
        if let Some(load) = self.load.take() {
            load.stop();
        }
    }

    /// Whether its file isn't the one that the Mac wrote.
    fn is_changed(&self) -> bool {
        self.bytes.is_some_and(|bytes| bytes.identity == Identity::Other)
    }

    /// What was really on the deck, and when. It counts more than what was planned.
    fn was_on_deck(&mut self, placed: Placed) {
        (self.on_deck_at, self.beats_at) = (placed.on_deck, placed.beats);
        if self.beats_at.is_none() && self.grid.take().is_some() {
            self.beats_mark = beats_mark(None);
            // The library had some, and they came too late.
            if !self.unusable && self.checked.is_some() {
                self.over = true;
                self.compare();
            }
        }
    }

    /// Whether it can still come on the deck.
    fn is_on_its_way(&self) -> bool {
        !self.left && self.refused.is_none() && self.on_deck_at.is_none()
    }

    /// For the owner: which song it is, and what the deck knows about its beats.
    pub fn text(&self) -> Option<String> {
        let title = self.wanted.title()?;
        Some(match &self.checked {
            Some(checked) => checked.text(title, self.grid.as_ref(), self.unusable),
            None => {
                let beats = self.grid.as_ref().map_or_else(|| COMING.to_string(), Grid::text);
                format!("Song:  {title}\nBeats: {beats}.\n")
            }
        })
    }

    pub fn is_made_up(&self) -> bool {
        matches!(self.wanted.from, From::MadeUp(_))
    }

    /// The beats that the deck got.
    pub fn grid(&self) -> Option<&Grid> {
        self.grid.as_ref()
    }

    pub fn beats_mark(&self) -> &str {
        &self.beats_mark
    }

    pub fn checked(&self) -> Option<&Checked> {
        self.checked.as_ref()
    }

    fn outcome(&self) -> Option<&Outcome> {
        self.end.as_ref().map(|(_, outcome)| outcome)
    }

    /// Four letters for the track, to notice another one: from the bytes of the file, because another version of the decoder
    /// can give other last digits. Empty when the file wasn't read to its end.
    pub fn mark(&self) -> String {
        if let From::MadeUp(track) = &self.wanted.from {
            return sound_mark(track);
        }
        let sum = self.bytes.and_then(|bytes| bytes.sum);
        sum.map_or_else(String::new, |sum| {
            let mut hash = Hash::default();
            hash.bytes(&sum);
            hash.mark()
        })
    }

    /// How long its parts took, in milliseconds after the choice.
    fn times(&self) -> Value {
        json!({
            "first_sound_ms": self.first_sound_ms.map(rounded),
            "read_ms": self.bytes.map(|bytes| rounded(bytes.after_ms)),
            "whole_ms": self.end.as_ref().map(|(millis, _)| rounded(*millis)),
        })
    }

    /// How long the music is. `None` while nobody knows.
    pub fn seconds(&self) -> Option<f64> {
        if self.stopped {
            return self.whole_seconds;
        }
        let track = self.track.as_ref()?;
        Some(track.expected_len()? as f64 / f64::from(track.rate()))
    }

    /// Whether the music is over before so many seconds. Not when nobody knows how long it is.
    pub fn is_shorter_than(&self, seconds: f64) -> bool {
        self.seconds().is_some_and(|own| own < seconds)
    }

    /// For the report. Nothing in it says which song it is.
    pub fn json(&self) -> Value {
        let seconds = |time: Option<Nanos>| time.map(|time| rounded(time as f64 / 1e9));
        let outcome = self.outcome();
        let mut json = json!({
            "at": seconds(self.at),
            "on_deck_at": seconds(self.on_deck_at),
            "beats_at": seconds(self.beats_at),
            "refused": self.refused,
            "left": self.left,
            "mark": self.mark(),
            "beats": self.beats_mark,
            "file": self.checked.as_ref().map(|checked| checked.file()),
            "damaged_frames": outcome.map(|outcome| outcome.damaged),
            "cut": outcome.map(|outcome| outcome.cut),
        });
        json.as_object_mut()
            .into_iter()
            .for_each(|all| all.extend(self.times().as_object().cloned().into_iter().flatten()));
        json
    }
}

/// What the deck gets now.
#[derive(Debug)]
pub enum News {
    /// The song with this number goes on the deck, in place of the one that was there. The first one has 0.
    Song(usize, Loaded),
    /// These beats belong to this track.
    Beats(Loaded),
    /// Nothing, but there is something to say.
    Words,
}

/// All songs of one run.
#[derive(Debug)]
pub struct Songs {
    shelf: Option<Shelf>,
    /// The ones that the script can load.
    script: Vec<Wanted>,
    /// In the order in which they were chosen. Each round of the script begins with the first one.
    all: Vec<Song>,
    /// The first one comes back, because the script has more than one round.
    again: bool,
    /// The search for the beats of the first one.
    finding: Option<Finding>,
    words: String,
    /// The tracks that were on the deck. Whoever lets go of a long track last needs some milliseconds to free its memory,
    /// and that must not be the thread that presses the buttons.
    held: Vec<Arc<Track>>,
    /// To the thread that frees them.
    away: Sender<Arc<Track>>,
}

impl Songs {
    /// Finds all songs of the options and of the script, begins to load the first one, and waits until it can play.
    /// `whole` waits until nothing about it can change any more, and `again` when the first one comes back later.
    pub fn open(options: &Options, script: &[String], whole: bool, again: bool) -> Result<Songs, String> {
        let shelf = options.stick.as_deref().map(Shelf::open).transpose()?;
        let first = Wanted::read(&options.track, shelf.as_ref(), (options.bpm, options.first))?;
        let script = script.iter().map(|name| {
            Wanted::read(OsStr::new(name), shelf.as_ref(), (None, None))
                .map_err(|why| format!("the script can't load '{}': {why}", short(name)))
        });
        let script = script.collect::<Result<_, _>>()?;
        let mut first = Song::choose(first, None);
        first.wait(whole)?;
        let finding = options.find.map(|not_before| Finding::later((not_before * 1e9).round() as Nanos));
        let (away, old) = channel::<Arc<Track>>();
        let frees = std::thread::Builder::new().name("deck-free".into()).spawn(move || {
            os::give_way();
            old.into_iter().for_each(drop);
        });
        frees.map_err(|err| format!("can't start a thread: {err}"))?;
        Ok(Songs { shelf, script, all: vec![first], again, finding, words: String::new(), held: Vec::new(), away })
    }

    pub fn first(&self) -> &Song {
        &self.all[0]
    }

    pub fn finding(&self) -> Option<&Finding> {
        self.finding.as_ref()
    }

    /// The files that nothing may be written over.
    pub fn files(&self) -> Vec<PathBuf> {
        self.all.iter().map(|song| &song.wanted).chain(&self.script).flat_map(Wanted::files).collect()
    }

    /// Our folder on the stick. Nothing may be written there.
    pub fn folder(&self) -> Option<PathBuf> {
        self.shelf.as_ref().map(Shelf::folder)
    }

    /// The first song, for the start of the run. What isn't known about it yet comes from [`Songs::turn`].
    pub fn begin(&mut self) -> Loaded {
        let first = &mut self.all[0];
        // What has come since it was opened.
        while first.turn().is_some() {}
        first.on_deck_at = Some(0);
        let loaded = first.loaded().unwrap_or_else(|| unreachable!("`open` waited for its track"));
        first.beats_at = first.grid.as_ref().map(|_| 0);
        self.look_for_beats();
        loaded
    }

    /// The search begins when it is sure that nobody knows more about the first song.
    fn look_for_beats(&mut self) {
        let first = &self.all[0];
        let compared = first.checked.is_some() || !matches!(first.wanted.from, From::Stick(_));
        if let (Some(finding), Some(track), true) = (&mut self.finding, &first.track, compared && first.settled) {
            finding.begin(track, first.grid.is_some() || first.unusable, first.checked.as_ref());
        }
    }

    /// Everything that a pretend clock needs before it starts, because on it, loading and looking take no time: the songs
    /// of the script, and the beats that the player finds. `None` is a song that can't be played.
    pub fn prepare(&mut self, last: Nanos) -> (Ready, Coming) {
        let ready = std::mem::take(&mut self.script)
            .into_iter()
            .map(|wanted| {
                let mut song = Song::choose(wanted, None);
                // A song that can't be played says so itself.
                let loaded = song.wait(true).ok().and_then(|()| song.loaded());
                // The feeder has it now.
                song.let_go();
                self.all.push(song);
                loaded
            })
            .collect();
        let first = &mut self.all[0];
        let coming = match (&mut self.finding, &first.track) {
            (Some(finding), Some(track)) => finding.wait(track, last),
            _ => None,
        };
        self.found();
        (ready, coming)
    }

    /// What the player has found counts as what is known about the first song.
    fn found(&mut self) {
        if let Some(found) = self.finding.as_ref().and_then(Finding::grid) {
            self.all[0].beats_mark = beats_mark(Some(found));
            self.all[0].grid = Some(found.clone());
        }
    }

    /// The script has asked for this one, or for `None`: what it had already. The newest choice counts, so the stick only
    /// works for that one and for what is `on_deck`.
    pub fn choose(&mut self, song: Option<usize>, on_deck: &Track, since: Nanos) {
        self.leave(on_deck);
        if let Some(wanted) = song.and_then(|song| self.script.get(song)) {
            self.all.push(Song::choose(wanted.clone(), Some(since)));
        }
    }

    /// Chooses the song after the last one that was chosen, or before it. Only on a stick, because only that has a list.
    pub fn beside(&mut self, by: isize, on_deck: &Track, since: Nanos) {
        let last = self.all.iter().rev().find_map(|song| match &song.wanted.from {
            From::Stick(chosen) => Some(chosen.at),
            _ => None,
        });
        let (Some(shelf), Some(last)) = (&self.shelf, last) else {
            self.words += "There is no other song. Use '--stick' for a list of songs.\n";
            return;
        };
        let chosen = shelf.beside(last, by);
        self.words += &format!("Loads: {}\n", chosen.place.title);
        self.leave(on_deck);
        self.all.push(Song::choose(Wanted::of_stick(chosen), Some(since)));
    }

    fn leave(&mut self, on_deck: &Track) {
        if let Some(song) = self.all.last_mut().filter(|song| song.is_on_its_way()) {
            song.left = true;
        }
        for (number, song) in self.all.iter_mut().enumerate() {
            match (number, song.track.as_ref().is_some_and(|track| track.same(on_deck))) {
                (_, true) => {}
                // Each round of the script begins with it.
                (0, _) if self.again => {}
                // The report needs its track.
                (0, _) => song.stop(),
                _ => song.let_go(),
            }
        }
    }

    /// Frees what nobody else holds any more.
    fn free(&mut self) {
        if let Some(at) = self.held.iter().position(|track| Arc::strong_count(track) == 1) {
            let _ = self.away.send(self.held.swap_remove(at));
        }
    }

    /// The next thing that has happened. `on_deck` is what is on the deck, and `since` the time since the start. It never
    /// waits.
    pub fn turn(&mut self, on_deck: &Arc<Track>, since: Nanos) -> Option<News> {
        self.free();
        for at in 0..self.all.len() {
            let song = &mut self.all[at];
            let Some(change) = song.turn() else { continue };
            match change {
                Change::NoRoom if song.no_room => {
                    self.words += "It has to wait: the songs before it still fill the memory.\n";
                    return Some(News::Words);
                }
                Change::NoRoom => {}
                Change::Open => {
                    song.on_deck_at = Some(since);
                    let loaded = song.loaded()?;
                    song.beats_at = song.grid.as_ref().map(|_| since);
                    self.words += &song.text().unwrap_or_default();
                    if !song.is_made_up() {
                        self.held.push(Arc::clone(&loaded.track));
                    }
                    self.leave(&loaded.track);
                    return Some(News::Song(at, loaded));
                }
                Change::Refused => {
                    let why = song.cant_play(song.refused.as_deref().unwrap_or_default());
                    self.words += &format!("{why}. What was on the deck stays there.\n");
                    return Some(News::Words);
                }
                Change::Read if song.refused.is_some() => {
                    if song.is_changed() {
                        self.words += &format!("{}.\n", changed());
                        return Some(News::Words);
                    }
                }
                Change::Read => {
                    let loaded = song.loaded()?;
                    self.words += &song.text().unwrap_or_default();
                    let news = if song.beats_at.is_none() && song.grid.is_some() {
                        song.beats_at = Some(since);
                        News::Beats(loaded)
                    } else {
                        News::Words
                    };
                    if at == 0 {
                        self.look_for_beats();
                    }
                    return Some(news);
                }
                Change::End => {}
            }
        }
        let answer = self.finding.as_mut()?.turn(on_deck, since)?;
        self.words += &format!("Beats: {}.\n", answer.text());
        let news = answer.beats().map_or(News::Words, |(_, beats)| {
            News::Beats(Loaded { track: Arc::clone(on_deck), beats: Arc::clone(beats) })
        });
        self.found();
        Some(news)
    }

    /// What there is to say since the last time.
    pub fn words(&mut self) -> String {
        std::mem::take(&mut self.words)
    }

    /// What the screen says about the beats of the song on the deck: where they are, and else whether they still come.
    pub fn beats_of(&self, on_deck: &Track) -> (Option<Grid>, bool) {
        if self.shelf.is_none() && self.finding.is_none() {
            return (None, false);
        }
        let Some(song) =
            self.all.iter().rev().find(|song| song.track.as_ref().is_some_and(|track| track.same(on_deck)))
        else {
            return (None, false);
        };
        let first = std::ptr::eq(song, &self.all[0]);
        let searching = first && self.finding.as_ref().is_some_and(Finding::is_searching);
        (song.grid.clone(), !song.settled || searching)
    }

    /// The run is over, so the deck gets nothing more. `placed` says what it got: one for each song. Only what is known
    /// about the first song and about one that was refused may still come, for at most this long.
    pub fn finish(&mut self, placed: &[Placed], patience: Duration) {
        let begun = Instant::now();
        for (number, song) in self.all.iter_mut().enumerate() {
            song.over = true;
            while song.turn().is_some() {}
            let matters = number == 0 || song.refused.is_some();
            while matters && song.load.is_some() && song.bytes.is_none() && begun.elapsed() < patience {
                std::thread::sleep(LOOK);
                while song.turn().is_some() {}
            }
            if song.checked.is_none() && song.on_deck_at.is_some() {
                song.compare();
            }
        }
        let placed = |number: usize| placed.get(number).copied().unwrap_or_default();
        if let Some(finding) = &mut self.finding {
            finding.came_at(placed(0).beats);
        }
        self.found();
        for (number, song) in self.all.iter_mut().enumerate() {
            song.was_on_deck(placed(number));
        }
    }

    /// The parts of the report about loading: the first song, and all of them.
    pub fn json(&self) -> (Value, Value) {
        let first = self.first();
        let decode = if first.is_made_up() { Value::Null } else { first.times() };
        (decode, self.all.iter().take(MOST_LISTED).map(Song::json).collect())
    }

    /// What the report should say about each song besides the numbers.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        for (number, song) in self.all.iter().take(MOST_LISTED).enumerate() {
            let which = match (number, song.at) {
                (0, _) => "The file".to_string(),
                (_, Some(at)) => format!("The song that was loaded at {} s", rounded(at as f64 / 1e9)),
                _ => format!("Song {number} of the script"),
            };
            if let Some(why) = &song.refused {
                let help = if song.is_changed() { format!(" {}.", changed()) } else { String::new() };
                notes.push(format!("{which} can't be played: {why}. What was on the deck stayed there.{help}"));
            }
            // The text says it about the first one. A song can also be read and never play, because the run was over first.
            let behind = number > 0 && song.on_deck_at.is_some();
            if let Some(why) = song.checked.as_ref().filter(|_| behind).and_then(Checked::not_right) {
                notes.push(format!("{which} plays without beats. {why}."));
            }
            if let Some(outcome) = song.outcome() {
                if outcome.damaged > 0 {
                    notes.push(format!("{which} is damaged: {} frames of it are silent.", outcome.damaged));
                }
                if outcome.cut {
                    notes.push(format!("{which} stops before its own end."));
                }
            }
        }
        if self.all.len() > MOST_LISTED {
            notes.push(format!("{} songs were loaded, and the report lists the first {MOST_LISTED}.", self.all.len()));
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An M4A in fragments, for example, doesn't say how long it is.
    #[test]
    fn a_stopped_song_without_a_known_length_doesnt_get_the_length_of_what_was_decoded() {
        let wanted = Wanted { file: "no such file".into(), from: From::File(None), given: (None, None) };
        let mut song = Song::choose(wanted, None);
        let (mut writer, track) = Track::new(48_000, None);
        song.track = Some(track);
        writer.push(&[deck_core::SILENCE; 4800]).unwrap();
        assert!(song.seconds().is_none() && !song.is_shorter_than(9.0));

        song.stop();
        // The decoder ends too, and the track with it.
        writer.finish();
        assert_eq!(song.track.as_ref().unwrap().len(), Some(4800));
        // Each later choice stops it once more.
        song.stop();
        assert!(song.seconds().is_none() && !song.is_shorter_than(9.0));
    }
}
