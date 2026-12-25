//! Brings one song to the deck, wherever its bytes come from: the first second, then its waveform, its cover and its beats,
//! and then the end (rules D2 to D9). `deck-load` reads and decodes it. The shelf uses this for a stick and a folder, and
//! the player without a stick for the songs of the other one.

use crate::draw::Drawing;
use crate::prepared::Found;
use crate::shared::{guarded, thread};
use crate::tags::Tags;
use crate::{Opened, Step};
use deck_catalogue::{Cover, Song};
use deck_core::Track;
use deck_load::{Identity, Load, Step as Loads};
use decks_types::Grid;
use decks_wave::Wave;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

/// When the sound is there, what is nearly ready may still come along: then the screen changes once, and not three times.
const GRACE: Duration = Duration::from_millis(40);
const LOOK: Duration = Duration::from_micros(2500);
/// A growing waveform is shown at most this often.
const PIECES: Duration = Duration::from_millis(100);
/// The waveform is small, and the screen is empty without it. So the rest of the song waits for it, at most so long. One
/// second of sound is there by then.
const WAVE_FIRST: Duration = Duration::from_millis(100);
/// A song that is on the deck lets the stick go for the ones that are chosen after it, at most so long in all. It still
/// plays, and must not run out of sound.
const LETS_GO: Duration = Duration::from_millis(500);
/// When all of the song is there, its waveform can also be drawn here. So it isn't waited for any longer than this.
const PATIENCE: Duration = Duration::from_secs(1);

/// An answer that comes from a thread of its own. The work begins with the first [`Later::begin`].
pub struct Later<T>(State<T>);

enum State<T> {
    Waits(&'static str, Box<dyn FnOnce() -> Option<T> + Send>),
    Runs(Receiver<Option<T>>),
    Done,
}

impl<T: Send + 'static> Later<T> {
    /// There is no answer when `work` stops with an error, too.
    pub fn new(name: &'static str, work: impl FnOnce() -> Option<T> + Send + 'static) -> Later<T> {
        Later(State::Waits(name, Box::new(work)))
    }

    pub fn never() -> Later<T> {
        Later(State::Done)
    }

    fn begin(&mut self) {
        self.0 = match std::mem::replace(&mut self.0, State::Done) {
            State::Waits(name, work) => {
                let (give, answer) = sync_channel(1);
                let runs = thread(name, move || {
                    let _ = give.send(guarded(work).flatten());
                });
                if runs { State::Runs(answer) } else { State::Done }
            }
            state => state,
        };
    }

    fn done(&self) -> bool {
        matches!(self.0, State::Done)
    }

    /// The answer, once. It never waits.
    fn get(&mut self) -> Option<T> {
        let State::Runs(answer) = &self.0 else { return None };
        let answer = match answer.try_recv() {
            Err(TryRecvError::Empty) => return None,
            answer => answer.ok().flatten(),
        };
        self.0 = State::Done;
        answer
    }
}

/// Who asked for the song.
pub trait Listener {
    /// `false` when another song has taken its place.
    fn wanted(&self) -> bool;
    /// Another song was chosen after this one, and isn't on the deck yet.
    fn is_followed(&self) -> bool {
        false
    }
    /// The first second is there. `Open` follows, a moment later at most.
    fn begins(&self) {}
    /// `false` when nobody wants to hear it any more.
    fn tell(&self, step: Step) -> bool;
    /// From here on, nothing more of the file is read, and it is known whether it is the right one.
    fn read(&self, identity: Identity);
}

/// A song that is on its way. What isn't the sound is only read when the first second is there, because a stick gives one
/// thing after the other.
pub struct Coming {
    pub load: Load,
    /// What is known about it before.
    pub song: Song,
    pub cover: Option<Cover>,
    /// What the library says about its beats. It only counts for the right file (rule D7).
    pub grid: Option<Grid>,
    pub wave: Later<Wave>,
    pub tags: Later<Tags>,
    pub art: Later<Cover>,
    /// When somebody else can say sooner whether it is the right file.
    pub same: Later<bool>,
}

/// All that came of a song.
pub struct Brought {
    pub track: Arc<Track>,
    /// It is the file that the library speaks of.
    pub same: bool,
    /// Nobody can say whether it is: it couldn't be read to its end, or the library doesn't speak of it.
    pub unsure: bool,
    /// It has its whole waveform.
    pub wave: bool,
}

/// `Open` waits a moment for what is nearly there. Until then, each step goes into it.
struct Teller<'a, L> {
    to: &'a L,
    open: Option<Opened>,
}

impl<L: Listener> Teller<'_, L> {
    fn tell(&mut self, step: Step) {
        let Some(open) = &mut self.open else {
            self.to.tell(step);
            return;
        };
        match step {
            Step::Wave(wave) => open.wave = Some(wave),
            Step::Cover(cover) => open.cover = Some(cover),
            Step::Beats { beats, first, .. } => (open.beats, open.first) = (Some(beats), first),
            // Nothing else comes before it.
            Step::Names(_) | Step::Open(_) | Step::End { .. } | Step::NoRoom(_) | Step::Refused { .. } => {}
        }
    }
}

impl Coming {
    /// Tells everything that comes, until all of it is there. `None` when it can't be played, or when nobody wants it any
    /// more. Then the stick is free at once.
    pub fn bring(mut self, to: &impl Listener) -> Option<Brought> {
        let track = self.first_second(to);
        let brought = track.and_then(|track| self.the_rest(track, to));
        self.load.stop();
        brought
    }

    fn first_second(&mut self, to: &impl Listener) -> Option<Arc<Track>> {
        while to.wanted() {
            match self.load.turn().map(|told| told.step) {
                Some(Loads::Open(track)) => return Some(track),
                Some(Loads::Refused(why)) => {
                    to.tell(Step::Refused { why });
                    return None;
                }
                Some(Loads::NoRoom(waits)) => {
                    to.tell(Step::NoRoom(waits));
                }
                Some(_) => {}
                None => std::thread::sleep(LOOK),
            }
        }
        None
    }

    fn the_rest(&mut self, track: Arc<Track>, to: &impl Listener) -> Option<Brought> {
        to.begins();
        self.wave.begin();
        self.tags.begin();
        self.art.begin();
        self.same.begin();
        let begun = Instant::now();
        let until = begun + GRACE;
        let rate = f64::from(track.rate());
        let says = track.expected_len().map_or(0.0, |frames| frames as f64 / rate);
        let frames = (self.song.seconds.max(says) * rate).ceil() as u64;
        let opened = Opened {
            track: track.clone(),
            song: std::mem::take(&mut self.song),
            cover: self.cover.take(),
            beats: None,
            first: None,
            wave: None,
        };
        let mut teller = Teller { to, open: Some(opened) };

        let (mut same, mut unsure, mut read, mut ended, mut end_told) = (false, true, false, None, false);
        // What is known of the song, for names that come later.
        let mut song = Song::default();
        let (mut has_wave, mut drawing, mut drew) = (false, Drawing::default(), Instant::now());
        let (mut let_go, mut looked) = (Duration::ZERO, begun);
        loop {
            if !to.wanted() {
                return None;
            }
            let since = looked.elapsed();
            looked += since;
            let lets_go = to.is_followed() && let_go < LETS_GO;
            if lets_go {
                let_go += since;
            }
            self.load.pause(lets_go || !self.wave.done() && begun.elapsed() < WAVE_FIRST);
            if let Some(tags) = self.tags.get() {
                if let Some(open) = &mut teller.open {
                    tags.write_into(&mut open.song);
                } else {
                    tags.write_into(&mut song);
                    to.tell(Step::Names(song.clone()));
                }
            }
            if let Some(wave) = self.wave.get() {
                has_wave = true;
                teller.tell(Step::Wave(Arc::new(wave)));
            }
            if let Some(cover) = self.art.get() {
                teller.tell(Step::Cover(cover));
            }
            let mut is_same = self.same.get() == Some(true);
            while let Some(told) = self.load.turn() {
                match told.step {
                    Loads::Read { identity, .. } => {
                        read = true;
                        is_same |= identity == Identity::Same;
                        unsure = identity == Identity::Unknown;
                        to.read(identity);
                    }
                    // Damaged frames are silent, and all the others are at their place.
                    Loads::End(outcome) => ended = Some((!outcome.cut, Instant::now())),
                    Loads::NoRoom(_) | Loads::Open(_) | Loads::Refused(_) => {}
                }
            }
            if is_same && !same {
                same = true;
                if let Some(Found { bpm, beats, first }) = self.grid.and_then(|grid| Found::of(grid, &track, frames)) {
                    teller.tell(Step::Beats { bpm, beats, first });
                }
            }

            // Without beats to give, nobody has to know yet whether it is the right file.
            let sure = same || read || self.grid.is_none();
            let all_there = self.wave.done() && self.tags.done() && self.art.done() && sure;
            if let Some(mut open) = teller.open.take_if(|_| all_there || Instant::now() >= until) {
                if open.song.seconds <= 0.0 {
                    open.song.seconds = says;
                }
                song = open.song.clone();
                if !to.tell(Step::Open(open)) {
                    return None;
                }
            }
            if teller.open.is_none() {
                if let Some((whole, _)) = ended
                    && !std::mem::replace(&mut end_told, true)
                {
                    to.tell(Step::End { whole });
                }
                let late = ended.is_some_and(|(_, when)| when.elapsed() >= PATIENCE);
                if end_told && read && self.art.done() && (self.wave.done() && self.tags.done() || late) {
                    return Some(Brought { track, same, unsure: unsure && !same, wave: has_wave });
                }
                if !has_wave
                    && self.wave.done()
                    && !end_told
                    && drew.elapsed() >= PIECES
                    && let Some(wave) = drawing.more(&track)
                {
                    to.tell(Step::Wave(Arc::new(wave)));
                    drew = Instant::now();
                }
            }
            std::thread::sleep(LOOK);
        }
    }
}
