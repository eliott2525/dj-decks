//! The music of the other player, in place of the player's own stick. The screen and the deck don't know the difference:
//! they get the same news and the same steps as from `deck_shelf::Shelf`.
//!
//! - The list is copied here first, and stays when the other player goes. So looking and searching need no cable.
//! - A song comes into the memory of this player while it plays, through `deck_load`, as from an own stick. When all of it
//!   is here, it needs nobody any more.
//! - When the cable goes while a song is still coming, its reading waits. It goes on at the same byte as soon as the other
//!   player has the same file again. The checksum over all bytes says at the end whether they fit together.

use crate::{DECKS, lock, sum_of};
use deck_catalogue::{Catalogue, News, SongId, Source, SourceKind};
use deck_core::Beats;
use deck_load::{Bytes, Expected, Identity, Load};
use deck_screen::clock::{self, Nanos};
use deck_screen::music::Music;
use deck_shelf::{Opened, Place, Shelf, Step, Ticket, Told};
use deck_wire::{Guest, Here, No, Problem, What, Which};
use decks_types::{Shown, Song};
use decks_wave::Wave;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How often it looks whether the other player and its stick are still there, as for an own stick.
const LOOK: Duration = Duration::from_millis(300);
/// When the sound is there, the waveform and the beats may still come along.
const GRACE: Duration = Duration::from_millis(40);
/// Before the first second of a song is there, nothing of it can be heard. Then a cable that is gone for longer than this
/// means that the song can't be played now.
const BEFORE_SOUND: Duration = Duration::from_millis(300);
/// How often a reading that waits asks again.
const AGAIN: Duration = Duration::from_millis(100);
const TURN: Duration = Duration::from_millis(3);
/// How often it asks whether the other player knows yet that a file is the right one.
const CHECK: Duration = Duration::from_millis(25);
/// The same after the other player couldn't read it.
const LATER: Duration = Duration::from_secs(2);
/// No library and no waveform is longer.
const LONGEST_LIBRARY: u64 = 512 << 20;
const LONGEST_WAVE: u64 = 64 << 20;

/// What happened, with the moment, for a test.
pub type Journal = Arc<Mutex<Vec<(Nanos, String)>>>;

pub struct Borrow {
    shared: Arc<Shared>,
    tickets: Ticket,
    /// The list whose numbers the screen has.
    list: Option<Arc<List>>,
}

/// The list of one stick, as it is on this player.
struct List {
    here: Here,
    songs: Arc<Catalogue>,
    /// In the same order.
    files: Vec<(Song, Shown)>,
    /// The numbers of the songs.
    ids: HashMap<[u8; 16], usize>,
}

#[derive(Default)]
struct State {
    told: Vec<Told>,
    /// Goes with the last songs in `told`.
    list: Option<Arc<List>>,
    /// The song that was chosen last, and the last one that could be opened. Only these two are wanted (rule D5).
    newest: Ticket,
    opened: Ticket,
    /// Songs that are still coming.
    loads: usize,
    /// The first look is over.
    looked: bool,
    over: bool,
}

/// What the screen was told last about the source.
#[derive(Default)]
struct Said {
    name: Option<String>,
    /// It has the songs, and can load them.
    ready: bool,
    /// Why it can't, when that was said: `Silent` or `Gone`.
    away: Option<Source>,
}

struct Shared {
    guest: Arc<Guest>,
    /// The stick is in the player with this number.
    kind: SourceKind,
    /// A folder of this player for the lists.
    copies: PathBuf,
    state: Mutex<State>,
    journal: Journal,
}

impl Borrow {
    /// `of` is the number of the player that has the stick.
    pub fn new(guest: Arc<Guest>, of: u8, copies: PathBuf, journal: Journal) -> io::Result<Borrow> {
        let kind = SourceKind::Player(of);
        let shared = Arc::new(Shared { guest, kind, copies, state: Mutex::default(), journal });
        let watch = shared.clone();
        thread::Builder::new().name("deck-borrow-watch".into()).spawn(move || watch.watch())?;
        Ok(Borrow { shared, tickets: 0, list: None })
    }
}

impl Drop for Borrow {
    fn drop(&mut self) {
        lock(&self.shared.state).over = true;
    }
}

impl Music for Borrow {
    fn told(&mut self) -> Vec<Told> {
        let mut state = lock(&self.shared.state);
        // The screen hears all of `told` now, so from here on it speaks of the songs of this list.
        self.list = state.list.clone();
        std::mem::take(&mut state.told)
    }

    /// Covers and small waveforms aren't lent in this trial.
    fn cover(&self, song: SongId) {
        self.shared.news(News::Cover { song, cover: None });
    }

    fn small(&self, song: SongId) {
        self.shared.news(News::Small { song, columns: None });
    }

    fn load(&mut self, song: SongId) -> Ticket {
        self.tickets += 1;
        let ticket = self.tickets;
        lock(&self.shared.state).newest = ticket;
        self.shared.note(format!("chosen {ticket}"));
        let found = self.list.as_ref().and_then(|list| {
            let (file, shown) = list.files.get(song as usize)?;
            Some(Coming {
                shared: self.shared.clone(),
                ticket,
                which: list.here.which,
                file: file.clone(),
                shown: *shown,
                song: list.songs.song(song)?.clone(),
                open: Arc::default(),
                left: Arc::default(),
            })
        });
        let Some(coming) = found else {
            self.shared.refuse(ticket, "This song isn't there any more.".into());
            return ticket;
        };
        lock(&self.shared.state).loads += 1;
        let shared = self.shared.clone();
        let work = move || {
            coming.run();
            // The thread beside it asks for nothing more.
            coming.left.store(true, SeqCst);
            lock(&coming.shared.state).loads -= 1;
        };
        if thread::Builder::new().name("deck-borrow-load".into()).spawn(work).is_err() {
            lock(&shared.state).loads -= 1;
            shared.refuse(ticket, "The computer has no room for more work.".into());
        }
        ticket
    }

    /// It has no other source.
    fn open(&mut self, _: Option<Place>) {}

    fn quiet(&self) -> bool {
        let state = lock(&self.shared.state);
        state.looked && state.loads == 0 && state.told.is_empty()
    }
}

impl Shared {
    fn note(&self, what: String) {
        lock(&self.journal).push((clock::now(), what));
    }

    fn news(&self, news: News) {
        lock(&self.state).told.push(Told::News(news));
    }

    fn over(&self) -> bool {
        lock(&self.state).over
    }

    fn wanted(&self, ticket: Ticket) -> bool {
        let state = lock(&self.state);
        !state.over && (state.opened == ticket || state.newest == ticket)
    }

    /// `false` when this song isn't wanted any more.
    fn step(&self, ticket: Ticket, step: Step) -> bool {
        let mut state = lock(&self.state);
        let begins = matches!(step, Step::Open(_) | Step::Refused { .. });
        if state.newest != ticket && (begins || state.opened != ticket) {
            return false;
        }
        if matches!(step, Step::Open(_)) {
            state.opened = ticket;
        }
        state.told.push(Told::Load { ticket, step });
        true
    }

    fn refuse(&self, ticket: Ticket, why: String) {
        self.note(format!("refused {ticket}: {why}"));
        self.step(ticket, Step::Refused { why });
    }

    /// Looks at the other player for as long as this one runs, and keeps the list as it is there.
    fn watch(&self) {
        let mut shown = Said::default();
        let mut refused = String::new();
        while !self.over() {
            let plugs = self.guest.plugs();
            let looked = self.guest.look().and_then(|here| match here {
                Some(here) => self.keep(&here, &mut shown).map(|()| true),
                None => Ok(false),
            });
            match looked {
                Ok(true) => refused.clear(),
                // It has just noticed a new one. Until it knows more, nothing changes here.
                Err(Problem::No(No::Reading)) => {}
                // It said no in the middle, because the stick has just changed. The next look sees what is there.
                Ok(false) | Err(Problem::No(No::OtherStick)) => {
                    refused.clear();
                    self.away(&mut shown, false);
                }
                Err(Problem::Line(_)) => {
                    refused.clear();
                    self.away(&mut shown, true);
                }
                Err(problem) => {
                    let why = problem.to_string();
                    if refused != why {
                        self.note(format!("unreadable: {why}"));
                        shown = Said { name: shown.name.take(), ..Said::default() };
                        let (name, kind) = (shown.name.clone().unwrap_or_default(), self.kind);
                        self.news(News::Source(Source::Unreadable { name, kind, why: why.clone() }));
                        refused = why;
                    }
                }
            }
            lock(&self.state).looked = true;
            // A new cable is noticed at once.
            self.guest.wait(plugs, LOOK);
        }
    }

    /// Nothing can be loaded now: that player doesn't answer, or it says that no stick is in. Each is told once, also when
    /// one comes after the other.
    fn away(&self, shown: &mut Said, silent: bool) {
        let (name, kind) = (shown.name.clone().unwrap_or_default(), self.kind);
        let away = if silent { Source::Silent { name, kind } } else { Source::Gone { name, kind } };
        if shown.away.as_ref() != Some(&away) {
            self.note(if silent { "silent" } else { "gone" }.into());
            self.news(News::Source(away.clone()));
            (shown.ready, shown.away) = (false, Some(away));
        }
    }

    fn keep(&self, here: &Here, shown: &mut Said) -> Result<(), Problem> {
        let kind = self.kind;
        let old = lock(&self.state).list.clone();
        let name = here.name.clone();
        let mut told = false;
        if old.as_ref().is_none_or(|old| old.here != *here) {
            let same = old.as_ref().is_some_and(|old| old.here.which == here.which);
            if !same {
                self.news(News::Source(Source::Reading { name: name.clone(), kind, songs: 0 }));
                *shown = Said { name: Some(name.clone()), ..Said::default() };
            }
            let (begun, before) = (Instant::now(), self.guest.plugs());
            let (folder, bytes) = self.copy(here, same)?;
            let list = List::read(here.clone(), &folder).map_err(|why| Problem::No(No::Unreadable(why)))?;
            // It can have changed while it was copied. Then the copy is a mixture, and the next look takes a new one.
            if self.guest.look()?.as_ref() != Some(here) {
                return Err(Problem::No(No::OtherStick));
            }
            self.tidy(&folder);
            let (songs, took) = (list.songs.songs().len(), begun.elapsed().as_millis());
            self.note(format!("list of {songs} songs, {bytes} bytes, {took} ms, cable {before}"));
            let mut state = lock(&self.state);
            state.told.push(Told::News(News::Songs(list.songs.clone())));
            state.list = Some(Arc::new(list));
            drop(state);
            told = true;
        }
        if !shown.ready {
            if shown.name.as_ref().is_some_and(|other| *other != name) {
                // The screen would take the songs for those of the other one.
                self.news(News::Source(Source::Reading { name: name.clone(), kind, songs: 0 }));
            }
            // The screen forgets the songs of a source that went. They come before the word that it is there again.
            let list = lock(&self.state).list.clone().filter(|_| !told);
            if let Some(list) = list {
                self.news(News::Songs(list.songs.clone()));
            }
            self.note("ready".into());
            self.news(News::Source(Source::Ready { name: name.clone(), kind }));
            *shown = Said { name: Some(name), ready: true, away: None };
        }
        Ok(())
    }

    /// Copies the files of the library, byte for byte, into a folder of this player. `again`: it has this library already,
    /// and only corrections can be new. Gives the folder, and how many bytes came.
    fn copy(&self, here: &Here, again: bool) -> Result<(PathBuf, u64), Problem> {
        let cant = |err: io::Error| Problem::No(No::Unreadable(format!("no room for a copy of the list: {err}")));
        let Which { stick, number, sum } = here.which;
        let folder = self.copies.join(format!("{stick:016x}-{number}-{sum:016x}"));
        let inside = folder.join(DECKS);
        std::fs::create_dir_all(&inside).map_err(cant)?;
        let mut bytes = 0;
        let mut whole = again;
        for (name, _) in self.guest.files(here.which)? {
            // Three files hold a library, for safety on the stick. One good one is enough here, and the newest comes first.
            let library = name.starts_with("LIBRARY.") && name != "LIBRARY.NR";
            if library && whole {
                continue;
            }
            let file = self.guest.whole(here.which, &What::Library(name.clone()), LONGEST_LIBRARY)?;
            bytes += file.len() as u64;
            std::fs::write(inside.join(&name), &file).map_err(cant)?;
            if library {
                let read = decks_store::read(&folder).map(|read| read.library);
                whole = read.is_ok_and(|own| (own.stick, own.number, sum_of(&own)) == (stick, number, sum));
            }
        }
        Ok((folder, bytes))
    }

    /// Only the list that is shown stays on this player. It takes away nothing but folders that [`Shared::copy`] made.
    fn tidy(&self, now: &Path) {
        let ours = |name: &str| {
            let parts: Vec<_> = name.split('-').collect();
            let hex = |part: &str| part.len() == 16 && part.bytes().all(|byte| byte.is_ascii_hexdigit());
            matches!(parts[..], [stick, number, sum] if hex(stick) && number.parse::<u64>().is_ok() && hex(sum))
        };
        for old in std::fs::read_dir(&self.copies).into_iter().flatten().flatten() {
            if old.path() != now && old.file_name().to_str().is_some_and(ours) {
                // It isn't worth an error: the next list tries again.
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
    }

    /// The same song in the list that is there now, when the stick was written again since. It must be the same file.
    fn moved(&self, file: &Song) -> Option<Which> {
        let list = lock(&self.state).list.clone()?;
        let (now, _) = list.files.get(*list.ids.get(&file.id.0)?)?;
        ((now.size, now.sum) == (file.size, file.sum)).then_some(list.here.which)
    }
}

impl List {
    /// Reads the copy with the same code as a stick.
    fn read(here: Here, folder: &Path) -> Result<List, String> {
        let library = decks_store::read(folder).map_err(|problem| problem.to_string())?.library;
        let newer = decks_store::corrections::read(folder).unwrap_or_default();
        let shown = library.shown(&newer.all);
        let songs = catalogue(folder)?;
        let which = Which { stick: library.stick, number: library.number, sum: sum_of(&library) };
        if which != here.which || songs.songs().len() != library.songs.len() {
            return Err("the copy of the list isn't what the other player has".into());
        }
        let files: Vec<_> = library.songs.into_iter().zip(shown).collect();
        let ids = files.iter().enumerate().map(|(at, (song, _))| (song.id.0, at)).collect();
        Ok(List { here, songs, files, ids })
    }
}

/// The songs as the screen has them.
fn catalogue(folder: &Path) -> Result<Arc<Catalogue>, String> {
    let mut shelf = Shelf::new(Some(Place::Stick(folder.into())), || {});
    let mut found = Arc::default();
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        for told in shelf.told() {
            match told {
                Told::News(News::Songs(songs)) => found = songs,
                Told::News(News::Source(Source::Ready { .. })) => return Ok(found),
                Told::News(News::Source(Source::Unreadable { why, .. })) => return Err(why),
                _ => {}
            }
        }
        thread::sleep(TURN);
    }
    Err("it took too long".into())
}

/// One song that comes from the other player.
#[derive(Clone)]
struct Coming {
    shared: Arc<Shared>,
    ticket: Ticket,
    which: Which,
    file: Song,
    shown: Shown,
    song: deck_catalogue::Song,
    /// It is on the deck, so it is worth waiting for the rest.
    open: Arc<AtomicBool>,
    /// Nobody waits for anything of it any more.
    left: Arc<AtomicBool>,
}

/// What comes beside the sound.
enum Beside {
    /// `None`: there is none.
    Wave(Option<Wave>),
    /// The other player has read its file to the end, and it is the one that the Mac wrote.
    Same(bool),
}

/// The bytes of the music file. `deck_load` asks for them, one piece after the other.
struct Far(Coming);

impl Bytes for Far {
    fn length(&mut self) -> io::Result<u64> {
        let what = What::Music(self.0.file.id.0);
        self.0.again(|guest, which| guest.length(which, &what)).map_err(io::Error::other)
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        let what = What::Music(self.0.file.id.0);
        self.0.again(|guest, which| guest.read(which, &what, place, to)).map_err(io::Error::other)
    }
}

impl Coming {
    fn wanted(&self) -> bool {
        !self.left.load(SeqCst) && self.shared.wanted(self.ticket)
    }

    /// Asks until there is an answer. Without a cable, or while another stick is in the other player, it waits.
    fn again<T>(&mut self, mut ask: impl FnMut(&Guest, Which) -> Result<T, Problem>) -> Result<T, Problem> {
        let mut since = None;
        loop {
            let plugs = self.shared.guest.plugs();
            let problem = match ask(&self.shared.guest, self.which) {
                Ok(answer) => return Ok(answer),
                Err(problem) => problem,
            };
            let most = match problem {
                Problem::Line(_) | Problem::No(No::OtherStick) => BEFORE_SOUND,
                Problem::No(No::Reading) => BEFORE_SOUND * 5,
                Problem::No(_) => return Err(problem),
            };
            if let Some(which) = self.shared.moved(&self.file).filter(|which| *which != self.which) {
                self.shared.note(format!("moved {}", self.ticket));
                self.which = which;
                continue;
            }
            let since = *since.get_or_insert_with(|| {
                self.shared.note(format!("waits {}", self.ticket));
                Instant::now()
            });
            let waits = self.open.load(SeqCst) || since.elapsed() < most;
            if !waits || !self.wanted() {
                return Err(problem);
            }
            self.shared.guest.wait(plugs, AGAIN);
        }
    }

    fn run(&self) {
        let (shared, ticket) = (&self.shared, self.ticket);
        let far = Far(self.clone());
        let expected = Expected { size: self.file.size, sum: self.file.sum };
        let mut load = Load::from(move || Ok(far), Some(expected));
        let (give, beside) = channel();
        let other = self.clone();
        // When it brings no waveform before all of the song is here, that is drawn here at the end.
        let _ = thread::Builder::new().name("deck-borrow-beside".into()).spawn(move || other.beside(&give));

        let mut track = None;
        let (mut wave, mut same) = (None, None);
        let (mut ended, mut read) = (false, false);
        while !(ended && read) {
            if !shared.wanted(ticket) {
                return load.stop();
            }
            match beside.recv_timeout(TURN) {
                Ok(news) => self.hear(news, track.as_ref(), &mut wave, &mut same),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => thread::sleep(TURN),
            }
            while let Some(told) = load.turn() {
                match told.step {
                    deck_load::Step::Refused(why) => return shared.refuse(ticket, why),
                    deck_load::Step::Open(new) => {
                        if let Some(why) = too_long(self.file.seconds, &new, memory()) {
                            shared.refuse(ticket, why);
                            return load.stop();
                        }
                        self.open.store(true, SeqCst);
                        let until = Instant::now() + GRACE;
                        while !(wave.is_some() && same.is_some()) {
                            match beside.recv_timeout(until.saturating_duration_since(Instant::now())) {
                                Ok(news) => self.hear(news, None, &mut wave, &mut same),
                                Err(_) => break,
                            }
                        }
                        let beats = self.beats(&new, same);
                        let opened = Opened {
                            track: new.clone(),
                            song: self.song.clone(),
                            cover: None,
                            first: beats.as_ref().and_then(|(_, first)| *first),
                            beats: beats.map(|(beats, _)| beats),
                            wave: wave.clone().flatten(),
                        };
                        if !shared.step(ticket, Step::Open(opened)) {
                            return load.stop();
                        }
                        shared.note(format!("open {ticket}"));
                        track = Some(new);
                    }
                    deck_load::Step::Read { identity, .. } => {
                        read = true;
                        shared.note(format!("read {ticket}: {identity:?}"));
                        // Now this player knows it by itself, whatever the other one has said.
                        if identity == Identity::Same && same != Some(true) {
                            self.hear(Beside::Same(true), track.as_ref(), &mut wave, &mut same);
                        }
                    }
                    deck_load::Step::End(outcome) => {
                        ended = true;
                        let whole = outcome.damaged == 0 && !outcome.cut;
                        shared.note(format!("end {ticket}: {}", if whole { "whole" } else { "cut" }));
                        shared.step(ticket, Step::End { whole });
                    }
                }
            }
        }
        if let Some(track) = track.filter(|_| wave.flatten().is_none()) {
            shared.step(ticket, Step::Wave(Arc::new(decks_wave::draw(&track))));
        }
    }

    /// Before the song is on the deck, `track` is `None`, and `Open` takes along what is there.
    fn hear(
        &self,
        news: Beside,
        track: Option<&Arc<deck_core::Track>>,
        wave: &mut Option<Option<Arc<Wave>>>,
        same: &mut Option<bool>,
    ) {
        match news {
            Beside::Wave(new) => {
                let new = new.map(Arc::new);
                if let (Some(_), Some(new)) = (track, &new) {
                    self.shared.step(self.ticket, Step::Wave(new.clone()));
                }
                *wave = Some(new);
            }
            Beside::Same(is) if *same == Some(true) || *same == Some(is) => {}
            Beside::Same(is) => {
                *same = Some(is);
                self.shared.note(format!("beats {}: {is}", self.ticket));
                if let Some((track, (beats, first))) = track.and_then(|track| Some((track, self.beats(track, *same)?)))
                    && let Some(bpm) = self.song.bpm.filter(|_| track.rate() > 0)
                {
                    self.shared.step(self.ticket, Step::Beats { bpm, beats, first });
                }
            }
        }
    }

    /// What the library says about the beats, once it is known that it speaks of this file (rule D7).
    fn beats(&self, track: &deck_core::Track, same: Option<bool>) -> Option<(Arc<Beats>, Option<u32>)> {
        let grid = self.shown.grid.filter(|grid| same == Some(true) && grid.possible())?;
        let rate = f64::from(track.rate());
        let frames = track.expected_len().unwrap_or(0).max((self.file.seconds * rate).ceil() as u64);
        let beats = Beats::steady(grid.bpm, grid.first, track.rate(), frames);
        let [start, _, ..] = beats.places() else { return None };
        let number = (grid.first * rate - start) / (60.0 / grid.bpm * rate);
        let first = grid.bar.then(|| number.round().rem_euclid(4.0) as u32);
        Some((Arc::new(beats), first))
    }

    /// Brings the waveform, and asks whether the file is the right one. The other player reads all of it for that, at the
    /// speed of its stick, which is mostly faster than the cable. So that only begins when the song can be heard.
    fn beside(mut self, give: &Sender<Beside>) {
        let id = self.file.id.0;
        let wave = self.again(|guest, which| guest.whole(which, &What::Wave(id), LONGEST_WAVE));
        let wave = wave.ok().and_then(|bytes| Wave::from_bytes(&bytes).ok()).filter(|wave| wave.rate > 0);
        let _ = give.send(Beside::Wave(wave));
        while self.wanted() {
            if self.open.load(SeqCst) {
                match self.again(|guest, which| guest.check(which, id)) {
                    Ok(None) => {}
                    Ok(Some(same)) => {
                        let _ = give.send(Beside::Same(same));
                        return;
                    }
                    // One error can pass.
                    Err(Problem::No(No::Unreadable(_))) => {
                        self.shared.guest.wait(self.shared.guest.plugs(), LATER);
                    }
                    // This player will know it by itself, when all of the song is here.
                    Err(_) => return,
                }
            }
            thread::sleep(CHECK);
        }
    }
}

/// Why this song can't be held in memory, where all of a song is while it plays (rule D12). As in `deck_shelf`, which
/// keeps it for itself.
fn too_long(seconds: f64, track: &deck_core::Track, memory: u64) -> Option<String> {
    let rate = track.rate();
    if !(4_000..=768_000).contains(&rate) {
        return Some(format!("It says that it has {rate} samples a second."));
    }
    let frames = track.expected_len().unwrap_or(0).max((seconds * f64::from(rate)) as u64);
    let bytes = frames.saturating_mul(size_of::<deck_core::Frame>() as u64);
    (bytes > memory / 3).then(|| {
        let minutes = frames / u64::from(rate) / 60;
        format!("It is {minutes} minutes long, and this computer has no room for that.")
    })
}

/// The memory of this computer in bytes, or as much as our player has when it doesn't say.
fn memory() -> u64 {
    let said = std::fs::read_to_string("/proc/meminfo").ok().and_then(|told| {
        let line = told.lines().find(|line| line.starts_with("MemTotal:"))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok()
    });
    said.map_or(4 << 30, |kilobytes| kilobytes << 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_that_would_fill_the_memory_is_refused() {
        let track = deck_core::Track::from_frames(48_000, &[[0.0; 2]; 10]);
        // 6 minutes, and 10 hours, on a player with 4 GB.
        assert_eq!(too_long(360.0, &track, 4 << 30), None);
        assert!(too_long(36_000.0, &track, 4 << 30).is_some());
        assert!(too_long(f64::INFINITY, &track, 4 << 30).is_some());
        assert!(memory() > 256 << 20);
    }
}
