//! The deck, for all threads that press something or want to know where it is. Everything is behind one lock that nobody
//! holds for longer than one short call (rule P1): nothing is drawn, read or waited for while it is held.
use crate::clock::{MS, Nanos};
use deck_controls::{Act, Button, Controls};
use deck_core::{Beats, Engine, Loaded, Press, State, Track};
use deck_face::{Deck, OnDeck};
use deck_live::{Player, Remote, Report, Weight};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// A lost stick: this many beats before the end of what was read, the deck starts a loop of [`LOST_LOOP`] beats (D10).
const LOST_BEATS: f64 = 8.0;
const LOST_LOOP: f64 = 4.0;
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
    /// The sound buttons that are down.
    down: Vec<Button>,
    touch: u64,
    /// The last reports of the hand on the wheel: when, and how far it went.
    hand: VecDeque<(Nanos, f64)>,
    /// The whole way of the edge of the wheel, in seconds of music.
    edge: f64,
    /// What a new engine must be told, when the sound card took the old one with it.
    kept: Kept,
}

#[derive(Clone, Copy)]
struct Kept {
    quantize: bool,
    key_lock: bool,
    tempo: f64,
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
            down: Vec::new(),
            touch: 0,
            hand: VecDeque::new(),
            edge: 0.0,
            kept: Kept { quantize: true, key_lock: true, tempo: 0.0 },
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

    /// Nobody holds a button any more: the window lost the keyboard, or it closes.
    pub fn let_go(&self, when: Nanos) {
        let mut inside = self.inside();
        for button in std::mem::take(&mut inside.down) {
            inside.act(Act::Up(button), when);
        }
        inside.hand_off(None, when);
        inside.remote.stop_disc(when);
    }

    /// The hand on the middle of the wheel: how many seconds of track it pulled since it came down. `first` when it comes
    /// down now, and `on` is false when it lets go. Then the wheel turns on if the hand was fast, as in the Mac app.
    pub fn hand(&self, gone: f64, first: bool, on: bool, when: Nanos) {
        let mut inside = self.inside();
        if first {
            inside.hand_off(None, when);
            inside.touch += 1;
            inside.hand.clear();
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
        inside.loads += 1;
        inside.controls.new_track();
        let (beats, load) = (beats.unwrap_or_default(), inside.loads);
        let on = Arc::new(OnDeck { load, ..on });
        inside.put(One { number: 0, load, track, beats, on, lost: false, saved: false, stopped: false }, when);
        load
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
        let Kept { quantize, key_lock, tempo } = inside.kept;
        inside.remote = remote;
        (inside.sent, inside.edge) = (0, 0.0);
        inside.hand.clear();
        for press in [Press::Quantize(quantize), Press::KeyLock(key_lock), Press::Tempo(tempo)] {
            inside.remote.press(press, now);
        }
        if let Some(newest) = inside.tracks.pop() {
            inside.tracks.clear();
            inside.put(newest, now);
        }
    }
}

impl Inside {
    fn act(&mut self, act: Act, when: Nanos) {
        match act {
            Act::Down(button) if !self.down.contains(&button) => self.down.push(button),
            Act::Up(button) => self.down.retain(|held| *held != button),
            _ => {}
        }
        let status = self.remote.report(when).status;
        let beats = self.tracks.last().is_some_and(|one| one.beats().is_some());
        for press in self.controls.act(act, when, &status, beats) {
            match press {
                Press::Quantize(on) => self.kept.quantize = on,
                Press::KeyLock(on) => self.kept.key_lock = on,
                Press::Tempo(to) => self.kept.tempo = to,
                _ => {}
            }
            self.remote.press(press, when);
        }
    }

    fn put(&mut self, mut one: One, when: Nanos) {
        self.sent += 1;
        one.number = self.sent;
        let loaded = Loaded { track: one.track.clone(), beats: one.beats.clone() };
        self.tracks.push(one);
        self.remote.press(Press::Load(loaded), when);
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
        let status = self.remote.report(now).status;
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
