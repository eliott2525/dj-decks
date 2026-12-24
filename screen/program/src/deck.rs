//! The deck, for all threads that press something or want to know where it is. Everything is behind one lock that nobody
//! holds for longer than one short call (rule P1): nothing is drawn, read or waited for while it is held.
use crate::clock::{MS, Nanos};
use deck_controls::{Act, Button, Controls};
use deck_core::{BEATS_MAX, BEATS_MIN, Beats, Engine, Loaded, Press, State, Status, Track, Wheel};
use deck_face::{Deck, OnDeck};
use deck_live::{Player, Remote, Report, Weight};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// A lost stick: this many beats before the end of what was read, the deck starts a loop of [`LOST_LOOP`] beats (D10).
const LOST_BEATS: f64 = 8.0;
const LOST_LOOP: f64 = 4.0;
/// A jump lands at least this many seconds before the end of what was read.
const AHEAD: f64 = 0.2;
/// The deck has done a press after this time, and `Status` knows it.
const DOES: Nanos = 100 * MS;
/// A track that was chosen lands within this time, unless something is wrong with the stick.
const SOON: Nanos = 2000 * MS;
/// The speed of a hand that lets go is measured over this time.
const HAND: Nanos = 40 * MS;
/// Without a report for this long before it let go, the hand stood still.
const STILL: Nanos = 25 * MS;

/// Makes the engine as the player has it, with key lock on.
pub fn engine(rate: u32) -> (Remote, Player<Engine>) {
    deck_live::connect(Engine::with_key_lock_state(rate, Some(stretch_own::make), true), rate)
}

pub struct DeckHandle(Mutex<Inside>);

struct Inside {
    remote: Remote,
    controls: Controls,
    /// How many tracks this engine got so far. It gives them the same numbers (`Status::track`).
    sent: u64,
    /// Another number for each track, also when the engine was replaced.
    loads: u64,
    /// The tracks that can still be heard: the newest one, and those before it for a moment.
    tracks: Vec<One>,
    touch: u64,
    /// The last reports of the hand on the wheel: when, and how far it went.
    hand: VecDeque<(Nanos, f64)>,
    /// How far the hand on the real wheel went. `None`: there is none.
    wheel: Option<f64>,
    /// The whole way of the edge of the wheel, in seconds of music.
    edge: f64,
    /// When another track was chosen that isn't there yet, and whether Play was pressed for it (D4).
    coming: Option<Nanos>,
    play: bool,
    /// When Play was pressed the last time to start the track that is on the deck.
    began: Option<Nanos>,
    /// The number of the track that landed and must play as soon as it is heard.
    starts: Option<u64>,
    /// The last jumps that the deck may not have done yet: when, and how many beats.
    jumps: VecDeque<(Nanos, f64)>,
    /// Where the finger on the whole track put the deck the last time, and when.
    went: Option<(Nanos, f64)>,
    /// What a new engine must be told, when the sound card took the old one with it.
    kept: Kept,
}

#[derive(Clone, Copy)]
struct Kept {
    quantize: bool,
    key_lock: bool,
    tempo: f64,
    wheel: Wheel,
}

struct One {
    /// Its number in the engine.
    number: u64,
    load: u64,
    track: Arc<Track>,
    beats: Arc<Beats>,
    on: Arc<OnDeck>,
    /// The rest of it never comes: the stick is gone.
    lost: bool,
    /// The place came close to the end of what was read, and the loop was made.
    saved: bool,
    /// The place came to that end while nobody said that it is the end, and the deck was stopped.
    stopped: bool,
}

impl One {
    /// The last place that a jump or a finger can go to: a little before the end of what was read. When the rest never
    /// comes, the loop of D10 must fit behind it.
    fn last(&self) -> f64 {
        let read = self.track.decoded() as f64;
        let room = self.lost.then(|| {
            let beats = self.beats()?;
            beats.place(beats.number(read, None)? - LOST_LOOP - 1.0, None)
        });
        room.flatten().unwrap_or(read - f64::from(self.track.rate()) * AHEAD)
    }

    fn beats(&self) -> Option<&Beats> {
        (self.beats.places().len() >= 2).then_some(&*self.beats)
    }
}

impl DeckHandle {
    /// Quantize is on at the start, as on the approved screen.
    pub fn new(mut remote: Remote, now: Nanos) -> DeckHandle {
        remote.press(Press::Quantize(true), now);
        DeckHandle(Mutex::new(Inside {
            remote,
            controls: Controls::default(),
            sent: 0,
            loads: 0,
            tracks: Vec::new(),
            touch: 0,
            hand: VecDeque::new(),
            wheel: None,
            edge: 0.0,
            coming: None,
            play: false,
            began: None,
            starts: None,
            jumps: VecDeque::new(),
            went: None,
            kept: Kept { quantize: true, key_lock: true, tempo: 0.0, wheel: Wheel::default() },
        }))
    }

    /// A thread that panicked in here left nothing half done that matters more than the sound.
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A hand did this at the moment `when`.
    pub fn act(&self, act: Act, when: Nanos) {
        self.inside().act(act, when);
    }

    /// The hand on the drawn wheel is gone, and that doesn't turn on: the window lost the keyboard, or it closes.
    pub fn let_go(&self, when: Nanos) {
        let mut inside = self.inside();
        inside.hand_off(None, when);
        inside.remote.stop_disc(when);
    }

    /// The hand on the middle of the wheel: how many seconds of track it pulled since it came down. `first` when it comes
    /// down now, and `on` is false when it lets go. Then the wheel turns on if the hand was fast, as in the Mac app.
    pub fn hand(&self, gone: f64, first: bool, on: bool, when: Nanos) {
        let mut inside = self.inside();
        if first {
            inside.new_touch(when);
        }
        if !on {
            inside.hand_off(Some(gone), when);
            return;
        }
        if !gone.is_finite() || (inside.hand.is_empty() && !first) {
            return;
        }
        let touch = inside.touch;
        inside.remote.hand(touch, gone, true, when);
        inside.hand.push_back((when, gone));
        while inside.hand.len() > 256 {
            inside.hand.pop_front();
        }
    }

    /// The same for a real wheel. When it was thrown, it goes on telling how it turns, so nothing is pretended here.
    pub fn wheel(&self, gone: f64, first: bool, on: bool, when: Nanos) {
        let mut inside = self.inside();
        if first {
            inside.new_touch(when);
        } else if inside.wheel.is_none() {
            return;
        }
        inside.wheel = on.then_some(gone);
        let touch = inside.touch;
        inside.remote.hand(touch, gone, on, when);
    }

    /// How often the thing under the hand reports. A trackpad and a real wheel are not the same.
    pub fn set_wheel(&self, wheel: Wheel) {
        let mut inside = self.inside();
        if inside.kept.wheel != wheel {
            inside.kept.wheel = wheel;
            inside.remote.set_wheel(wheel);
        }
    }

    /// The speed that the deck has by itself, without a hand: 0 when it stands still.
    pub fn own_speed(&self, now: Nanos) -> f64 {
        let report = self.inside().remote.report(now);
        match report.heard.state {
            State::Playing | State::Previewing => 1.0 + report.status.tempo,
            State::Empty | State::Paused => 0.0,
        }
    }

    /// The edge of the wheel moved the track by this many seconds.
    pub fn nudge(&self, seconds: f64, when: Nanos) {
        let mut inside = self.inside();
        if seconds.is_finite() {
            inside.edge += seconds;
            let edge = inside.edge;
            inside.remote.nudge(edge, when);
        }
    }

    /// Puts a track on the deck, paused on its first frame (D4). The engine stops the old one by itself, and leaves out
    /// presses that were meant for it (rules 21 and 22 of `engine/SPEC.md`). Gives back the number of this load.
    pub fn load(&self, track: Arc<Track>, beats: Option<Arc<Beats>>, on: OnDeck, when: Nanos) -> u64 {
        let mut inside = self.inside();
        let playing = inside.remote.report(when).heard.state == State::Playing;
        let since = inside.coming.take();
        inside.loads += 1;
        inside.controls.new_track();
        let (beats, load) = (beats.unwrap_or_default(), inside.loads);
        let on = Arc::new(OnDeck { load, ..on });
        inside.put(One { number: 0, load, track, beats, on, lost: false, saved: false, stopped: false }, when);
        inside.jumps.clear();
        inside.went = None;
        // The old one was started since the choice, and still plays: the music goes on with the new one.
        let goes_on = playing && since.zip(inside.began).is_some_and(|(since, began)| began >= since);
        // The engine leaves out a press from before the new track is heard.
        inside.starts = (std::mem::take(&mut inside.play) || goes_on).then_some(inside.sent);
        load
    }

    /// A track was chosen at this moment and is being opened, or it can't be opened.
    pub fn coming(&self, since: Option<Nanos>) {
        let mut inside = self.inside();
        (inside.coming, inside.play) = (since, false);
    }

    /// Beats that were found for this load (D8). Nothing that is heard changes. An older load gets none.
    pub fn beats(&self, load: u64, beats: Arc<Beats>, when: Nanos) {
        let mut inside = self.inside();
        if let Some(one) = inside.tracks.last_mut().filter(|one| one.load == load) {
            one.beats = beats.clone();
            inside.remote.press(Press::Beats(beats), when);
        }
    }

    /// What the screen shows of this load from now on.
    pub fn show(&self, load: u64, on: Arc<OnDeck>) {
        if let Some(one) = self.inside().tracks.iter_mut().find(|one| one.load == load) {
            one.on = on;
        }
    }

    /// Whether the rest of this load never comes, because the stick is gone (D10).
    pub fn lost(&self, load: u64, lost: bool) {
        if let Some(one) = self.inside().tracks.iter_mut().find(|one| one.load == load) {
            one.lost = lost;
        }
    }

    /// What happens without a press. It must be called at least 10 times a second, also while nothing is drawn.
    pub fn tick(&self, now: Nanos) {
        self.inside().tick(now);
    }

    /// The deck as it is heard at the moment `now`, and the counts of the sound.
    pub fn deck(&self, now: Nanos) -> (Deck, Report) {
        let mut inside = self.inside();
        let report = inside.remote.report(now);
        // The last track that is heard, and the new one from its first frame on.
        let on = inside.tracks.iter().find(|one| one.number == report.heard.track).map(|one| one.on.clone());
        inside.tracks.retain(|one| one.number >= report.heard.track);
        let mut deck = Deck {
            status: report.status,
            state: report.heard.state,
            place: report.heard.position,
            on,
            coming: None,
            refused: None,
            jump: inside.controls.jump(),
        };
        if deck.on.is_none() {
            deck.state = State::Empty;
        }
        (deck, report)
    }

    /// Where the tempo slider was put.
    pub fn tempo(&self) -> f64 {
        self.inside().controls.tempo()
    }

    /// The sound card is gone, and took the engine with it. The new one gets the newest track, paused at its start, and
    /// the switches as they were.
    pub fn replace(&self, remote: Remote, now: Nanos) {
        let mut inside = self.inside();
        let Kept { quantize, key_lock, tempo, wheel } = inside.kept;
        let starts = inside.starts.take().is_some();
        inside.remote = remote;
        (inside.sent, inside.edge) = (0, 0.0);
        inside.hand.clear();
        inside.wheel = None;
        inside.remote.set_wheel(wheel);
        for press in [Press::Quantize(quantize), Press::KeyLock(key_lock), Press::Tempo(tempo)] {
            inside.remote.press(press, now);
        }
        if let Some(newest) = inside.tracks.pop() {
            inside.tracks.clear();
            inside.put(newest, now);
            inside.starts = starts.then_some(inside.sent);
        }
    }
}

/// It works on the track itself, and not on a switch or the tempo.
fn moves(act: Act) -> bool {
    match act {
        Act::Down(button) => {
            !matches!(button, Button::Quantize | Button::KeyLock | Button::Slip | Button::PushBack | Button::PushOn)
        }
        Act::LoopSize(_) | Act::Jump(_) | Act::Place(_) => true,
        Act::Up(_) | Act::Tempo(_) | Act::TempoBy(_) => false,
    }
}

impl Inside {
    fn act(&mut self, act: Act, when: Nanos) {
        let report = self.remote.report(when);
        let status = report.status;
        if act == Act::Down(Button::Play) && self.starts.take().is_some() {
            return;
        }
        if let Some(since) = self.coming
            && moves(act)
        {
            let (empty, playing) = (report.heard.state == State::Empty, report.heard.state == State::Playing);
            let play = act == Act::Down(Button::Play);
            // On a deck that stands still, the hand means the track whose title is on top.
            if empty || !playing && when.saturating_sub(since) < SOON {
                self.play ^= play;
                return;
            }
            // The stick is slow or hangs, and the DJ needs music now.
            if play {
                self.play = false;
            }
        }
        if act == Act::Down(Button::Play) && report.heard.state == State::Paused {
            self.began = Some(when);
        }
        if let Act::Place(part) = act {
            if report.heard.state == State::Paused && report.heard.track == self.sent {
                self.go_to(part, &status, when);
            }
            return;
        }
        let beats = self.tracks.last().is_some_and(|one| one.beats().is_some());
        for press in self.controls.act(act, when, &status, beats) {
            if let Press::Jump(by) = press {
                if !self.can_jump(by, &status, when) {
                    continue;
                }
                self.jumps.push_back((when, by));
            }
            match press {
                Press::Quantize(on) => self.kept.quantize = on,
                Press::KeyLock(on) => self.kept.key_lock = on,
                Press::Tempo(to) => self.kept.tempo = to,
                _ => {}
            }
            self.remote.press(press, when);
        }
    }

    /// Puts a deck that stands still on a part of the whole track (rule W15). The engine only jumps by beats, so the whole
    /// track gets a list of equal beats for one moment, and then its own again. New beats change nothing that is heard
    /// (rule 23a of `engine/SPEC.md`).
    fn go_to(&mut self, part: f64, status: &Status, when: Nanos) {
        let Some(one) = self.tracks.last() else { return };
        let read = one.track.decoded() as f64;
        let all = (one.on.frames as f64).max(read);
        let to = (part.clamp(0.0, 1.0) * all).min(one.last()).max(0.0).round();
        // As far as it was read: beats after the end of a file that was cut don't exist.
        let gap = read / BEATS_MAX;
        // Where the finger was a moment ago, the deck may not have told yet.
        let from = self.went.filter(|(at, _)| when.saturating_sub(*at) < DOES).map_or(status.position, |(_, to)| to);
        let by = (to - from) / gap;
        if !by.is_finite() || by.abs() < BEATS_MIN {
            return;
        }
        let even = Beats::new((0..=BEATS_MAX as u32).map(|beat| f64::from(beat) * gap));
        self.went = Some((when, from + by * gap));
        let own = Press::Beats(one.beats.clone());
        // A loop would come along.
        let out = status.looping.map(|_| Press::LoopExit);
        for press in out.into_iter().chain([Press::Beats(Arc::new(even)), Press::Jump(by), own]) {
            self.remote.press(press, when);
        }
    }

    /// Not to a part of the track that wasn't read yet: there would only be silence (C11).
    fn can_jump(&mut self, by: f64, status: &Status, when: Nanos) -> bool {
        self.jumps.retain(|(at, _)| when.saturating_sub(*at) < DOES);
        let Some(one) = self.tracks.last().filter(|one| by > 0.0 && one.track.len().is_none()) else {
            return true;
        };
        // A loop that is on goes along, up to its end.
        let from = status.looping.map_or(status.position, |on| on.end().max(status.position));
        let by = by + self.jumps.iter().map(|(_, by)| by.max(0.0)).sum::<f64>();
        let to = one.beats().and_then(|beats| beats.place(beats.number(from, None)? + by, None));
        to.is_none_or(|to| to < one.last())
    }

    fn put(&mut self, mut one: One, when: Nanos) {
        self.sent += 1;
        one.number = self.sent;
        let loaded = Loaded { track: one.track.clone(), beats: one.beats.clone() };
        self.tracks.push(one);
        self.remote.press(Press::Load(loaded), when);
    }

    /// Another hand comes down. The one before it is gone.
    fn new_touch(&mut self, when: Nanos) {
        self.hand_off(None, when);
        if let Some(gone) = self.wheel.take() {
            self.remote.hand(self.touch, gone, false, when);
        }
        self.touch += 1;
    }

    fn hand_off(&mut self, gone: Option<f64>, when: Nanos) {
        let Some(&(last, was)) = self.hand.back() else {
            return;
        };
        let gone = gone.filter(|gone| gone.is_finite()).unwrap_or(was);
        let since = self.hand.iter().find(|(at, _)| last.saturating_sub(*at) <= HAND).copied();
        let speed = match since {
            Some((first, from)) if last > first && when.saturating_sub(last) <= STILL => {
                (was - from) / ((last - first) as f64 / 1e9)
            }
            _ => 0.0,
        };
        self.hand.clear();
        self.remote.push(self.touch, gone, speed, last, Weight::default(), when);
    }

    fn tick(&mut self, now: Nanos) {
        let report = self.remote.report(now);
        let status = report.status;
        if self.starts.take_if(|number| *number == report.heard.track).is_some() {
            self.remote.press(Press::Play, now);
        }
        let Some(one) = self.tracks.last_mut().filter(|one| one.number == status.track) else {
            return;
        };
        let presses = self.controls.tick(now, &status, one.beats());
        let read = one.track.decoded();
        let beat = |place: f64| one.beats().and_then(|beats| beats.number(place, None));
        let near = one.lost
            && beat(status.position).zip(beat(read as f64)).is_some_and(|(at, end)| at < end && end - at <= LOST_BEATS);
        // Once each time it comes close, so that the loop can also be left.
        let save = near && !one.saved && status.state == State::Playing && status.looping.is_none();
        one.saved = near && (one.saved || save);
        // A stick that hangs never says that the track ends here, and the deck would play silence.
        let over = one.lost && one.track.len().is_none() && status.position >= read as f64;
        let stop = over && !one.stopped && status.state == State::Playing;
        one.stopped = over && (one.stopped || stop);
        let own = save.then_some(Press::LoopBeats(LOST_LOOP)).into_iter().chain(stop.then_some(Press::Play));
        for press in presses.into_iter().chain(own) {
            self.remote.press(press, now);
        }
    }
}
