//! The Mix view: two decks of the engine and the mixer, played by the program itself. The page only shows them and sends
//! what the hands do. How it fits together is in `mac/BRIDGE.md`.
mod desk;
mod output;
#[cfg(not(target_os = "macos"))]
mod pretend;
mod rig;
// On Linux only for its tests, which have a pretend CoreAudio.
#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod sound;
mod watch;

#[cfg(not(target_os = "macos"))]
use pretend as card;
#[cfg(target_os = "macos")]
use sound as card;

pub use card::now;
#[cfg(not(target_os = "macos"))]
pub use pretend::test;
#[cfg(target_os = "macos")]
pub use sound::check;

use crate::library::Song;
use crate::{Request, audio};
use deck_core::Track;
use deck_decode::Decoding;
use deck_live::Nanos;
use decks_types::Grid;
use desk::{Desk, LIST, Songs};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::Duration;

/// The file rates that the engine is tested with.
const FILES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

enum Ask {
    /// From the page, made at this moment.
    Page(Request, Nanos),
    /// A load is on its way to the library. It ends with its answer.
    Coming(usize, Weak<()>),
    /// The same for a listen in the headphones.
    Asked(Weak<()>),
    /// The library has found the song for a load, or for a listen in the headphones.
    Song(Request, Result<(audio::Source, Song), String>),
    /// Its file is open.
    Ready(Request, u64, Result<(Song, Decoding), String>),
    /// The file of the song that this wish brought to a deck has changed while it was read.
    Changed(usize, u64),
    Grid(String, Option<Grid>),
    /// The page is gone. The music goes on, but nothing stays held.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Interrupt,
}

/// The way to the thread that owns the decks.
#[derive(Clone)]
pub struct Mix {
    asks: mpsc::Sender<Ask>,
    sounding: Arc<AtomicBool>,
    /// The presses of Play and Cue that are on their way to the decks.
    starts: Arc<AtomicIsize>,
    songs: Arc<Mutex<Songs>>,
    /// The newest load for each deck, and the newest listen.
    newest: Arc<Mutex<[Weak<()>; 3]>>,
}

/// Whether a deck can start with this.
fn starts(request: &Request) -> bool {
    request.op == "mixPress" && (request.args["press"] == "play" || request.args["press"] == "cueDown")
}

/// When the thread of the decks ends, also through a fault, its card has stopped. Then the preview is free again.
struct Ended(Mix);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.sounding.store(false, Ordering::Release);
        self.0.starts.store(0, Ordering::Release);
    }
}

fn deck(request: &Request) -> Result<usize, String> {
    let at = request.args["deck"].as_u64().filter(|n| *n < 2);
    at.map(|n| n as usize).ok_or_else(|| "Choose a deck.".into())
}

/// Where the song of a load or a listen goes: a deck, or [`LIST`].
fn way(request: &Request) -> Option<usize> {
    if request.op == "mixHear" { Some(LIST) } else { deck(request).ok() }
}

impl Mix {
    pub fn start() -> Self {
        let (asks, incoming) = mpsc::channel();
        let desk = Desk::new(Box::new(card::System));
        let mix = Self {
            asks: asks.clone(),
            sounding: desk.sounding(),
            starts: Arc::default(),
            songs: desk.songs(),
            newest: Arc::default(),
        };
        let ended = Ended(mix.clone());
        thread::spawn(move || {
            // The desk goes first, and its card with it. Then the presses that still wait, so that none is counted later.
            let ended = ended;
            let incoming = incoming;
            let mut desk = desk;
            let mut awake = false;
            loop {
                let ask = if awake {
                    incoming.recv_timeout(Duration::from_millis(100))
                } else {
                    incoming.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match ask {
                    Ok(ask) => answer(&mut desk, ask, &asks, &ended.0.starts),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                awake = desk.tick();
            }
        });
        mix
    }

    fn send(&self, ask: Ask) {
        if let Err(e) = self.asks.send(ask)
            && let Ask::Page(request, _) | Ask::Song(request, _) | Ask::Ready(request, ..) = e.0
        {
            if starts(&request) {
                self.starts.fetch_sub(1, Ordering::AcqRel);
            }
            request.reply(Err("The decks stopped. Reopen Decks to continue.".into()));
        }
    }

    /// A button or a knob. The page says how many milliseconds ago the hand moved.
    pub fn page(&self, request: Request) {
        let age = request.args["age"].as_f64().unwrap_or(0.0).clamp(0.0, 100.0);
        let when = now().saturating_sub((age * 1e6) as u64);
        if starts(&request) {
            self.starts.fetch_add(1, Ordering::AcqRel);
        }
        self.send(Ask::Page(request, when));
    }

    /// A load and a listen go to the library first. The desk hears of them at once, so that Play after a load never starts
    /// the song before, and nothing brings back a listen that has ended meanwhile.
    pub fn coming(&self, mut request: Request) -> Request {
        let Some(way) = way(&request) else { return request };
        let wish = Arc::new(());
        let newest = Arc::downgrade(&wish);
        self.newest.lock().unwrap()[way] = newest.clone();
        self.send(if way == LIST { Ask::Asked(newest) } else { Ask::Coming(way, newest) });
        request.coming = Some(wish);
        request
    }

    /// Whether a newer load of the same deck, or a newer listen, was asked for. The library doesn't have to look at the
    /// file then: that can take long, and the newer one waits behind it.
    pub fn replaced(&self, request: &Request) -> bool {
        let (Some(way), Some(wish)) = (way(request), &request.coming) else { return false };
        !self.newest.lock().unwrap()[way].ptr_eq(&Arc::downgrade(wish))
    }

    /// Called by the thread that also saves corrections, so none can fall between this and [`Mix::regrid`].
    pub fn song(&self, request: Request, found: Result<(audio::Source, Song), String>) {
        if request.op == "mixLoad"
            && let (Ok(at), Ok((_, song))) = (deck(&request), &found)
        {
            self.songs.lock().unwrap().coming[at] = Some(song.id.clone());
        }
        self.send(Ask::Song(request, found));
    }

    /// After anything that can change the beats of a song: the decks that have it, or wait for it, take the new ones.
    pub fn regrid(&self, grid: impl Fn(&str) -> Option<Option<Grid>>) {
        let songs = self.songs.lock().unwrap();
        for id in songs.on.iter().chain(&songs.coming).flatten() {
            if let Some(grid) = grid(id) {
                self.send(Ask::Grid(id.clone(), grid));
            }
        }
    }

    /// The songs on the decks, and those that are on their way there.
    pub fn loaded(&self) -> Vec<String> {
        let songs = self.songs.lock().unwrap();
        songs.coming.iter().chain(&songs.on).flatten().cloned().collect()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn interrupt(&self) {
        self.send(Ask::Interrupt);
    }

    /// A deck plays or is about to, so the preview of the Prepare view must be silent.
    pub fn sounding(&self) -> bool {
        self.starts.load(Ordering::Acquire) > 0 || self.sounding.load(Ordering::Acquire)
    }
}

/// A file is open. Its request gets an answer in any case.
fn hand_over(asks: &mpsc::Sender<Ask>, ready: Ask) {
    if let Err(e) = asks.send(ready)
        && let Ask::Ready(request, ..) = e.0
    {
        request.reply(Err("The decks stopped. Reopen Decks to continue.".into()));
    }
}

/// Where a listen begins, in seconds: at the place that the page gives, or on the first beat.
fn place(request: &Request, song: &Song) -> Result<f64, String> {
    match &request.args["start"] {
        Value::Null => Ok(song.grid.map_or(0.0, |grid| grid.first)),
        start => start.as_f64().filter(|n| (0.0..1e6).contains(n)).ok_or_else(|| "Choose a place in the track.".into()),
    }
}

/// Waits until the decoder has come to this place, in seconds, or `gone` says that nobody waits for it any more.
fn reach(sound: &Decoding, place: f64, gone: impl Fn() -> bool) {
    // The engine starts with 50 ms.
    let frames = ((place + 0.2) * f64::from(sound.track.rate())) as u64;
    while sound.track.decoded() < frames && sound.track.len().is_none() && !gone() {
        thread::sleep(Duration::from_millis(5));
    }
}

/// Whether another program writes into the file before all of it has been read. Ends too when the song leaves the deck.
fn changes(source: &audio::Source, track: &Weak<Track>) -> bool {
    loop {
        let read = track.upgrade().is_none_or(|track| track.len().is_some());
        if source.rewritten() {
            return true;
        }
        if read {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn answer(desk: &mut Desk, ask: Ask, asks: &mpsc::Sender<Ask>, waiting: &AtomicIsize) {
    match ask {
        Ask::Page(request, when) => {
            let result = desk.request(&request.op, &request.args, when);
            if starts(&request) {
                waiting.fetch_sub(1, Ordering::AcqRel);
            }
            request.reply(result);
        }
        Ask::Coming(at, load) => desk.coming(at, load),
        Ask::Asked(listen) => desk.asked(listen),
        Ask::Song(request, found) if request.op == "mixHear" => {
            if request.coming.as_ref().is_some_and(|listen| !desk.waits(listen)) {
                return request.reply(Ok(Value::Bool(false)));
            }
            let ready = desk.listen().and_then(|wish| {
                let (source, song) = found?;
                Ok((wish, source, place(&request, &song)?, song))
            });
            let (wish, source, start, song) = match ready {
                Ok(all) => all,
                Err(why) => return request.reply(Err(why)),
            };
            let (asks, listens) = (asks.clone(), desk.listens());
            thread::spawn(move || {
                let ready = audio::open(&source, FILES).map(|sound| {
                    reach(&sound, start, || listens.load(Ordering::Acquire) != wish);
                    (song, sound)
                });
                hand_over(&asks, Ask::Ready(request, wish, ready));
            });
        }
        Ask::Song(request, found) => {
            if let (Some(load), Ok(at)) = (&request.coming, deck(&request))
                && !desk.newest(at, load)
            {
                return request.reply(Ok(Value::Bool(false)));
            }
            let song = found.as_ref().ok().map(|(_, song)| song);
            let wish = deck(&request).and_then(|at| desk.wish(at, song));
            let (wish, (source, song)) = match wish.and_then(|wish| Ok((wish, found?))) {
                Ok(both) => both,
                Err(why) => return request.reply(Err(why)),
            };
            // Opening waits for the disk and for the first piece of sound. The knobs must not wait with it.
            let (asks, at) = (asks.clone(), deck(&request));
            thread::spawn(move || {
                let ready = audio::open(&source, FILES).map(|sound| (song, sound));
                let track = ready.as_ref().ok().map(|(_, sound)| Arc::downgrade(&sound.track));
                hand_over(&asks, Ask::Ready(request, wish, ready));
                if let (Ok(at), Some(track)) = (at, track)
                    && changes(&source, &track)
                {
                    let _ = asks.send(Ask::Changed(at, wish));
                }
            });
        }
        Ask::Ready(request, wish, ready) if request.op == "mixHear" => {
            let start = ready.as_ref().map_or(Ok(0.0), |(song, _)| place(&request, song));
            let result = start.and_then(|start| desk.hear(wish, start, ready)).map(Value::Bool);
            request.reply(result);
        }
        Ask::Ready(request, wish, ready) => {
            let result = deck(&request).and_then(|at| desk.load(at, wish, ready)).map(Value::Bool);
            request.reply(result);
        }
        Ask::Changed(at, wish) => desk.changed(at, wish),
        Ask::Grid(id, grid) => desk.regrid(&id, grid),
        Ask::Interrupt => desk.release(),
    }
}
