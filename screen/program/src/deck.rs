//! The deck, for all threads that press something or want to know where it is. Everything is behind one lock that nobody
//! holds for longer than one short call (rule P1): nothing is drawn, read or waited for while it is held.
use crate::clock::{MS, Nanos};
use deck_board::{Edge, Top};
use deck_controls::{Act, Button, Controls};
use deck_core::{BEATS_MAX, BEATS_MIN, Beats, Engine, Loaded, Press, State, Status, Track, Wheel};
use deck_face::{Deck, OnDeck};
use deck_live::{Player, Remote, Report, Weight};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

/// A lost stick: this many beats before the end of what was read, the deck starts a loop of [`LOST_LOOP`] beats (D10).
const LOST_BEATS: f64 = 8.0;
const LOST_LOOP: f64 = 4.0;
/// A loop begins on the nearest beat, so up to half a beat later. The rest is for the time until the press counts.
const LOST_SPARE: f64 = 0.75;
/// A jump lands at least this many seconds before the end of what was read.
const AHEAD: f64 = 0.2;
/// A track that was chosen lands within this time, unless something is wrong with the stick.
const SOON: Nanos = 2000 * MS;
/// The speed of a hand that lets go is measured over this time.
const HAND: Nanos = 40 * MS;
/// Without a report for this long before it let go, the hand stood still.
const STILL: Nanos = 25 * MS;
/// Two frames of the sound: two things so far apart are done in their order.
const APART: Nanos = MS / 20;
/// An edge that hasn't moved for this long rests. What it does next is another push.
const RESTS: Nanos = 100 * MS;
/// An edge that rests must go this far before a deck that stands still goes along, in seconds of the track: 0.4 degrees.
/// The sensor of a wheel that nobody touches trembles, and one frame beside the cue point, Cue makes a new one and plays
/// nothing. A CDJ moves by whole frames of a CD, 13 ms. A FIRST VALUE, as those in `deck_board::Feel`.
const STARTS: f64 = 0.002;
/// So many places of the wheel are remembered: more than half a second, the slowest card that the engine takes.
const WAY: usize = 1024;

/// Makes the engine as the player has it, with key lock on.
pub fn engine(rate: u32) -> (Remote, Player<Engine>) {
    deck_live::connect(empty(rate), rate)
}

fn empty(rate: u32) -> Engine {
    Engine::with_key_lock_state(rate, Some(stretch_own::make), true)
}

pub struct DeckHandle {
    inside: Mutex<Inside>,
    /// No sound card plays. The deck goes on, and nobody hears it.
    silent: AtomicBool,
}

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
    /// How far that hand, or the one on the real wheel, had gone when this engine heard of it for the first time. Only a
    /// new engine under a hand makes it another number than 0.
    from: f64,
    /// The edge of the wheel moves a deck that stands still, as a hand of its own (rule B13).
    rim: Option<Rim>,
    /// What the edge did before it moves a deck that stands still.
    push: Push,
    /// When the edge let go the last time. No press counts before that.
    let_go: Nanos,
    /// The hand on the real wheel, or the wheel that it threw. `None`: there is none.
    top: Option<Real>,
    /// A hand let go of the record before the first frame of a deck that plays: when, and where it was, in seconds. The
    /// deck only says 0 there (rule 63 of the engine).
    before: Option<(Nanos, f64)>,
    /// How often the real wheel reports. A trackpad is slower.
    real: Wheel,
    /// Which source holds which button down.
    held: Vec<(Button, Source)>,
    /// The whole way of the edge of the wheel, in seconds of music.
    edge: f64,
    /// When another track was chosen that isn't there yet, and whether Play was pressed for it (D4).
    coming: Option<Nanos>,
    play: bool,
    /// When Play was pressed the last time to start the track that is on the deck.
    began: Option<Nanos>,
    /// What was pressed and the deck hasn't done yet, with the number of the press (rule 22a of the engine). Only what
    /// must be known before the deck says it.
    ways: VecDeque<(u64, Way)>,
    /// All presses that the deck hasn't done yet, with their numbers. A new engine gets them again.
    waiting: VecDeque<(u64, Press)>,
    /// The number of the track that landed and must play as soon as it is heard.
    starts: Option<u64>,
    /// What a new engine must be told, when the sound card took the old one with it.
    kept: Kept,
}

/// A press on its way to the deck, and what it does there.
#[derive(Clone, Copy)]
enum Way {
    Load,
    Play,
    CueDown,
    CueUp,
    Slip(bool),
    /// By so many beats.
    Jump(f64),
    /// To this frame of the track (rule W16).
    Place(f64),
}

/// The edge of the wheel, while it moves a deck that stands still.
struct Rim {
    /// How far it went, and where the deck was when it began, in seconds of the track.
    gone: f64,
    began: f64,
    last: Nanos,
    way: bool,
}

/// A turn of the edge that doesn't move the deck that stands still, or not yet.
#[derive(Clone, Copy, Default)]
struct Push {
    last: Nanos,
    /// It was for something else, such as a nudge before the deck stopped: on this way it moves nothing until it rests.
    spent: Option<bool>,
    /// How far it went since then, in seconds of the track.
    gone: f64,
}

/// One touch of the real wheel.
struct Real {
    /// The hand is gone, and the wheel turns on with the record.
    thrown: bool,
    since: Nanos,
    /// How far it went, and when. The newest is last, and there is always one.
    way: VecDeque<(Nanos, f64)>,
    /// Where the record was when the hand came down, in seconds of the track. Below 0, it is before the first frame.
    began: f64,
    /// A throw came to an edge of the track. The record stands at this way, and is let go at this moment.
    stands: Option<(Nanos, f64)>,
}

impl Real {
    fn last(&self) -> (Nanos, f64) {
        self.way.back().copied().unwrap_or((self.since, 0.0))
    }

    /// How far it was at this moment.
    fn gone(&self, at: Nanos) -> Option<f64> {
        if at <= self.since {
            return Some(0.0);
        }
        let before = self.way.iter().rposition(|(when, _)| *when <= at)?;
        let (from, gone) = self.way[before];
        Some(match self.way.get(before + 1) {
            Some((to, then)) => gone + (then - gone) * (at - from) as f64 / (to - from) as f64,
            None => gone,
        })
    }
}

/// How far the deck jumps back, and how long its loop is then, in beats: the first one that fits. It always goes back a
/// whole number of loops, so that the music goes on in time.
const LOST_LOOPS: [(f64, f64); 11] = [
    (0.0, LOST_LOOP),
    (4.0, LOST_LOOP),
    (8.0, LOST_LOOP),
    (0.0, 2.0),
    (2.0, 2.0),
    (4.0, 2.0),
    (0.0, 1.0),
    (1.0, 1.0),
    (2.0, 1.0),
    (0.0, 0.5),
    (1.0, 0.5),
];

/// The loop that keeps a track going when the rest of it never comes (D10), all of it inside what was read. The place is
/// at beat number `at`, and what was read ends at `end`. No press at all when nothing fits, in the first two beats of a
/// track: the deck plays to the end of what it has.
fn lost_loop(at: f64, end: f64, exists: impl Fn(f64) -> bool) -> Vec<Press> {
    let left = end - at - LOST_SPARE;
    // A jump on beats that aren't steady lands a little beside.
    let there = |back: f64| back == 0.0 || exists(at - back - 0.25);
    let fits = LOST_LOOPS.into_iter().find(|&(back, size)| left + back >= size && there(back));
    let Some((back, size)) = fits else { return Vec::new() };
    let jump = (back > 0.0).then_some(Press::Jump(-back));
    jump.into_iter().chain([Press::LoopBeats(size)]).collect()
}

/// Who holds a button down: the board, a keyboard with its window, the robot. Each has its own number.
pub type Source = u32;

#[derive(Clone, Copy)]
struct Kept {
    quantize: bool,
    key_lock: bool,
    bend: f64,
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
    /// The place came to that end while nobody said that it is the end, and the deck was stopped. It hasn't played since.
    stopped: bool,
    /// How many frames of silence the deck had counted (rule 24 of the engine).
    missing: u64,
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
        let inside = Mutex::new(Inside {
            remote,
            controls: Controls::default(),
            sent: 0,
            loads: 0,
            tracks: Vec::new(),
            touch: 0,
            hand: VecDeque::new(),
            from: 0.0,
            rim: None,
            push: Push::default(),
            let_go: 0,
            top: None,
            before: None,
            real: Wheel::JOG,
            held: Vec::new(),
            edge: 0.0,
            coming: None,
            play: false,
            began: None,
            ways: VecDeque::new(),
            waiting: VecDeque::new(),
            starts: None,
            kept: Kept { quantize: true, key_lock: true, bend: 0.0, wheel: Wheel::default() },
        });
        DeckHandle { inside, silent: AtomicBool::new(false) }
    }

    /// Whoever looks after the sound card says whether one plays.
    pub fn set_silent(&self, silent: bool) {
        self.silent.store(silent, Ordering::Relaxed);
    }

    pub fn silent(&self) -> bool {
        self.silent.load(Ordering::Relaxed)
    }

    /// A thread that panicked in here left nothing half done that matters more than the sound.
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A hand did this at the moment `when`.
    pub fn act(&self, act: Act, when: Nanos) {
        self.inside().act(act, when);
    }

    /// A button that more than one source can hold. It comes up when the last of them lets go: `false` as long as another
    /// one still holds it. What it does to the sound happens at once.
    pub fn holds(&self, source: Source, button: Button, down: bool, when: Nanos) -> bool {
        let mut inside = self.inside();
        inside.held.retain(|held| *held != (button, source));
        if down {
            inside.held.push((button, source));
        } else if inside.held.iter().any(|(held, _)| *held == button) {
            return false;
        }
        if button.is_sound() {
            inside.act(if down { Act::Down(button) } else { Act::Up(button) }, when);
        }
        true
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
            inside.reports_as(Wheel::default());
        }
        if !on {
            inside.hand_off(Some(gone), when);
            return;
        }
        if !gone.is_finite() || (inside.hand.is_empty() && !first) {
            return;
        }
        inside.moves(gone, true, when);
        inside.hand.push_back((when, gone));
        while inside.hand.len() > 256 {
            inside.hand.pop_front();
        }
    }

    /// The same for a real wheel. When it was thrown, it goes on telling how it turns, so nothing is pretended here. Cue,
    /// a new track and the edges of the track end a throw, as on the drawn wheel (rule 70a of `engine/SPEC.md`).
    pub fn wheel(&self, gone: f64, top: Top, when: Nanos) {
        if gone.is_finite() {
            self.inside().wheel(gone, top, when);
        }
    }

    /// How often the real wheel reports.
    pub fn set_wheel(&self, wheel: Wheel) {
        self.inside().real = wheel;
    }

    /// The speed that the deck has by itself, without a hand: 0 when it stands still.
    pub fn own_speed(&self, now: Nanos) -> f64 {
        let report = self.inside().remote.report(now);
        match report.heard.state {
            State::Playing | State::Previewing => 1.0 + report.status.tempo,
            State::Empty | State::Paused => 0.0,
        }
    }

    /// The edge of the drawn wheel turned. It moves the track by the seconds in `by`.
    pub fn nudge(&self, by: Edge, when: Nanos) {
        let mut inside = self.inside();
        if inside.top.is_none() {
            inside.reports_as(Wheel::default());
        }
        inside.edge(by, when);
    }

    /// The same for the real wheel.
    pub fn wheel_nudge(&self, by: Edge, when: Nanos) {
        let mut inside = self.inside();
        if inside.hand.is_empty() {
            let real = inside.real;
            inside.reports_as(real);
        }
        inside.edge(by, when);
    }

    /// Puts a track on the deck, paused on its first frame (D4). The engine stops the old one by itself, and leaves out
    /// presses that were meant for it (rules 21 and 22 of `engine/SPEC.md`). Gives back the number of this load.
    pub fn load(&self, track: Arc<Track>, beats: Option<Arc<Beats>>, on: OnDeck, when: Nanos) -> u64 {
        let mut inside = self.inside();
        let when = inside.end_throw(when);
        let when = inside.end_rim(when);
        // Also when that is still on its way.
        let status = inside.report(when).status;
        let playing = inside.after(&status).state == State::Playing;
        let since = inside.coming.take();
        inside.loads += 1;
        inside.controls.new_track();
        let (beats, load) = (beats.unwrap_or_default(), inside.loads);
        let on = Arc::new(OnDeck { load, ..on });
        inside.put(
            One { number: 0, load, track, beats, on, lost: false, saved: false, stopped: false, missing: 0 },
            when,
        );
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
            inside.press(Press::Beats(beats), when);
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
        let report = inside.report(now);
        // The last track that is heard, and the new one from its first frame on.
        let on = inside.tracks.iter().find(|one| one.number == report.heard.track).map(|one| one.on.clone());
        inside.tracks.retain(|one| one.number >= report.heard.track);
        let mut deck = Deck {
            status: report.status,
            state: report.heard.state,
            place: report.heard.position,
            plays: !inside.tracks.is_empty() && (!report.is_free() || inside.starts.is_some()),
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

    /// The sound card is gone, and took the engine with it. This makes another one that goes on where the last block of the
    /// old one ended: the track, the place, playing or not, the cue point, the loop, slip and all switches (rule 26a of the
    /// engine). Then it does what was pressed since. A hand that is on the wheel stays on. Gives the player for the next card.
    pub fn replace(&self, rate: u32, now: Nanos) -> Player<Engine> {
        // This takes a moment, and no press may wait for it.
        let mut engine = empty(rate);
        let mut inside = self.inside();
        let status = inside.report(now).status;
        // The tracks that the old one was done with don't count any more.
        let before = status.track.saturating_sub(1);
        inside.tracks.retain(|one| one.number >= status.track);
        inside.tracks.iter_mut().for_each(|one| (one.number, one.missing) = (one.number - before, 0));
        inside.sent -= before;
        inside.starts = inside.starts.map(|number| number.saturating_sub(before));
        let on = inside.tracks.first().filter(|one| one.number == 1 && status.track > 0);
        let on = on.map(|one| Loaded { track: one.track.clone(), beats: one.beats.clone() });
        let track = on.as_ref().map(|on| on.track.clone());
        engine.take_over(on, &status, inside.kept.bend);
        let (remote, player) = deck_live::connect(engine, rate);
        let old = std::mem::replace(&mut inside.remote, remote);
        if let Some(track) = &track {
            inside.remote.has(track);
        }
        let wheel = inside.kept.wheel;
        inside.remote.set_wheel(wheel);

        // Its presses count from 1 again.
        let first = inside.waiting.front().map_or(0, |(number, _)| number - 1);
        inside.ways.iter_mut().for_each(|(number, _)| *number -= first);
        for (_, press) in std::mem::take(&mut inside.waiting) {
            inside.send(press, now);
        }
        inside.edge = 0.0;
        (inside.rim, inside.before) = (None, None);
        let gone = inside.top.as_ref().map(|real| real.last().1).or(inside.hand.back().map(|(_, gone)| *gone));
        if let Some(gone) = gone {
            inside.touch += 1;
            inside.from = gone;
            inside.moves(gone, true, now);
        }
        drop(inside);
        drop(old);
        player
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
    /// What the deck and the sound card say. What the deck has done isn't on its way any more.
    fn report(&mut self, now: Nanos) -> Report {
        let report = self.remote.report(now);
        self.ways.retain(|(number, _)| *number > report.done);
        self.waiting.retain(|(number, _)| *number > report.done);
        report
    }

    /// Everything that is pressed goes through here, except what [`Inside::go_to`] does.
    fn press(&mut self, press: Press, when: Nanos) {
        let way = match &press {
            Press::Load(_) => Some(Way::Load),
            Press::Play => Some(Way::Play),
            Press::CueDown => Some(Way::CueDown),
            Press::CueUp => Some(Way::CueUp),
            Press::Slip(on) => Some(Way::Slip(*on)),
            Press::Jump(by) => Some(Way::Jump(*by)),
            _ => None,
        };
        match press {
            Press::Quantize(on) => self.kept.quantize = on,
            Press::KeyLock(on) => self.kept.key_lock = on,
            Press::Bend(by) => self.kept.bend = by,
            _ => {}
        }
        self.send(press, when);
        self.on_its_way(way);
    }

    fn send(&mut self, press: Press, when: Nanos) {
        self.remote.press(press.clone(), when);
        self.waiting.push_back((self.remote.pressed(), press));
    }

    /// The hand on the wheel is here now, or it lets go here.
    fn moves(&mut self, gone: f64, on: bool, when: Nanos) {
        self.remote.hand(self.touch, gone - self.from, on, when);
    }

    /// The last press does this.
    fn on_its_way(&mut self, way: Option<Way>) {
        self.ways.extend(way.map(|way| (self.remote.pressed(), way)));
    }

    /// The deck as it will be when it has done all that is on its way. `Previewing` can also be a deck that stays paused:
    /// only the deck knows whether Cue is at the cue point. The place is still the one of now.
    fn after(&self, status: &Status) -> Status {
        // Nobody else turns these.
        let mut after = Status { quantize: self.kept.quantize, key_lock: self.kept.key_lock, ..*status };
        for (_, way) in &self.ways {
            after.state = match (way, after.state) {
                (Way::Load, _) => {
                    (after.slip, after.looping, after.loop_beats, after.mark) = (false, None, None, None);
                    State::Paused
                }
                (Way::Play, State::Paused | State::Previewing) => State::Playing,
                (Way::Play | Way::CueDown, State::Playing) | (Way::CueUp, State::Previewing) => State::Paused,
                (Way::CueDown, State::Paused) => State::Previewing,
                (_, state) => state,
            };
            if let Way::Slip(on) = way {
                after.slip = *on;
            }
        }
        after
    }

    fn act(&mut self, act: Act, when: Nanos) {
        let report = self.report(when);
        let status = self.after(&report.status);
        if act == Act::Down(Button::Play) && self.starts.take().is_some() {
            return;
        }
        if let Some(since) = self.coming
            && moves(act)
        {
            let empty = report.heard.state == State::Empty;
            // Nothing is heard, and nothing that is on its way starts it. It sounds also while Cue is held.
            let still = |state| matches!(state, State::Empty | State::Paused);
            let stands = still(report.heard.state) && still(status.state);
            let play = act == Act::Down(Button::Play);
            // On a deck that stands still, the hand means the track whose title is on top.
            if empty || stands && when.saturating_sub(since) < SOON {
                self.play ^= play;
                return;
            }
            // The stick is slow or hangs, and the DJ needs music now.
            if play {
                self.play = false;
            }
        }
        if act == Act::Down(Button::Play) {
            // The deck stopped by itself at the end of what was read, and that isn't heard yet. The hand meant to pause.
            let stopped = self.tracks.last().is_some_and(|one| one.stopped);
            if stopped && report.heard.state == State::Playing && status.state == State::Paused {
                return;
            }
            if status.state != State::Playing {
                self.began = Some(when);
            }
        }
        if let Act::Place(part) = act {
            let paused = report.heard.state == State::Paused && status.state == State::Paused;
            if paused && report.heard.track == self.sent {
                let when = self.end_rim(when);
                self.go_to(part, &status, when);
            }
            return;
        }
        // Under a hand, Cue sets the cue point and the track stays there. A throw is no hand any more, so it ends first. On
        // a paused deck it ends right after, and the cue point comes where the record is heard.
        let cue = match act {
            Act::Down(Button::Cue) => Some(status.state == State::Paused),
            Act::Up(Button::Cue) if status.state == State::Previewing => Some(false),
            _ => None,
        };
        let when = if cue == Some(false) { self.end_throw(when) } else { when };
        let when = if moves(act) { self.end_rim(when) } else { when };
        let beats = self.tracks.last().is_some_and(|one| one.beats().is_some());
        for press in self.controls.act(act, when, &status, beats) {
            if let Press::Jump(by) = press
                && !self.can_jump(by, &status)
            {
                continue;
            }
            self.press(press, when);
        }
        if cue == Some(true) {
            self.end_throw(when + APART);
        }
    }

    /// The edge of a wheel turned. While the deck plays, that is a nudge. A deck that stands still goes along with it, as
    /// under a hand on top (rule B13).
    fn edge(&mut self, by: Edge, when: Nanos) {
        if !by.plays.is_finite() || !by.stands.is_finite() {
            return;
        }
        let report = self.report(when);
        let status = self.after(&report.status);
        let hand = self.top.is_some() || !self.hand.is_empty();
        let way = by.stands > 0.0;
        if status.state != State::Paused || report.heard.state != State::Paused || hand {
            self.push = Push { last: when, spent: Some(way), gone: 0.0 };
            self.edge += by.plays;
            self.remote.nudge(self.edge, when);
            return;
        }
        // The other keys that move a track do nothing now either (D4). And the new one lands on its first frame, also when
        // the wheel still turns then.
        if self.coming.is_some_and(|since| when.saturating_sub(since) < SOON) {
            self.push = Push { last: when, spent: Some(way), gone: 0.0 };
            return;
        }
        let mut by = by.stands;
        if self.rim.is_none() {
            if when.saturating_sub(self.push.last) >= RESTS {
                self.push = Push::default();
            }
            self.push.last = when;
            // The deck stopped while the edge still ran out from a nudge. That must not move the place where it stopped.
            if self.push.spent == Some(way) {
                self.push.gone = 0.0;
                return;
            }
            self.push.gone += by;
            let gone = self.push.gone;
            if gone.abs() < STARTS {
                return;
            }
            by = gone - STARTS.copysign(gone);
        }
        if self.rim.is_none() {
            let Some(one) = self.tracks.last() else { return };
            let rate = f64::from(one.track.rate());
            let began = self.place_after(one, &status) / rate;
            self.new_touch(when);
            self.stays_here(&status, when);
            self.rim = Some(Rim { gone: 0.0, began, last: when, way });
        }
        let (Some(rim), Some(one)) = (&mut self.rim, self.tracks.last()) else { return };
        // It stays between the edges of the track. More of it can be there than when the turn began.
        let end = one.track.len().map_or_else(|| one.last(), |len| len as f64) / f64::from(one.track.rate());
        rim.gone = (rim.gone + by).clamp((-rim.began).min(0.0), (end - rim.began).max(rim.gone).max(0.0));
        (rim.last, rim.way) = (when, way);
        let gone = rim.gone;
        self.moves(gone, true, when);
    }

    /// The edge lets go of a deck that stands still. Gives back the moment for a press that comes after it: at the same moment
    /// the engine does the press first, and under a hand most of them mean something else. The edge can have reported after
    /// the finger pressed, because the board waits before it believes a press. It can't let go before its last report. And it
    /// can have come to rest by itself since the finger pressed.
    fn end_rim(&mut self, when: Nanos) -> Nanos {
        let Some(rim) = self.rim.take() else { return when.max(self.let_go) };
        self.push = Push { last: rim.last, spent: Some(rim.way), gone: 0.0 };
        let when = when.max(rim.last + APART);
        self.moves(rim.gone, false, when - APART);
        self.let_go = when;
        when
    }

    /// Somebody puts a paused deck on another place, and Play must start there. With slip, it would go back to where the
    /// track would have been. So this pause is over for slip, which stays on.
    fn stays_here(&mut self, status: &Status, when: Nanos) {
        if status.ghost.is_some() && status.slip {
            self.press(Press::Slip(false), when);
            self.press(Press::Slip(true), when);
        }
    }

    /// The engine has one number for how often a hand reports, and it belongs to the wheel that moves now.
    fn reports_as(&mut self, wheel: Wheel) {
        if self.kept.wheel != wheel {
            self.kept.wheel = wheel;
            self.remote.set_wheel(wheel);
        }
    }

    fn wheel(&mut self, gone: f64, top: Top, when: Nanos) {
        if top == Top::Down {
            self.new_touch(when);
            self.reports_as(self.real);
            let way = VecDeque::from([(when, gone)]);
            self.top = Some(Real { thrown: false, since: when, way, began: self.stood(when), stands: None });
            self.moves(gone, true, when);
            return;
        }
        let Some(real) = &mut self.top else { return };
        if let Some((until, edge)) = real.stands {
            if top == Top::Up || when >= until {
                self.moves(edge, false, when);
                self.top = None;
            }
            return;
        }
        let (_, was) = real.last();
        real.thrown = top == Top::Throws;
        real.way.push_back((when, gone));
        while real.way.len() > WAY {
            real.way.pop_front();
        }
        if top == Top::Up {
            let place = real.began + gone;
            let paused = self.remote.report(when).heard.state == State::Paused;
            self.before = (place < 0.0 && !paused).then_some((when, place));
            self.moves(gone, false, when);
            self.top = None;
            return;
        }
        let edge = self.edge_of_the_track(gone, was, when);
        self.moves(edge.unwrap_or(gone), true, when);
        if let (Some(edge), Some(real)) = (edge, &mut self.top) {
            // The record must stand still there for this long, or it would go on over the edge.
            real.stands = Some((when + (self.real.gap * MS as f64) as Nanos, edge));
        }
    }

    /// Where the record is when a hand comes down now, in seconds of the track.
    fn stood(&mut self, when: Nanos) -> f64 {
        let report = self.remote.report(when);
        let Some(one) = self.tracks.last().filter(|one| one.number == report.heard.track) else { return 0.0 };
        let place = report.heard.position / f64::from(one.track.rate());
        let before = self.before.take();
        if report.heard.state == State::Paused {
            return place;
        }
        let speed = 1.0 + report.status.tempo;
        if let Some((then, was)) = before.filter(|_| place <= 0.0) {
            return (was + speed * when.saturating_sub(then) as f64 / 1e9).min(0.0);
        }
        // The deck plays on until the touch takes effect, and loses its own speed over the next 10 ms (rule 59).
        place + speed * (report.delay + 0.005)
    }

    /// Whether a throw takes the record over an edge of the track now. Gives back the way to that edge.
    fn edge_of_the_track(&mut self, gone: f64, was: f64, when: Nanos) -> Option<f64> {
        let report = self.remote.report(when);
        let real = self.top.as_mut()?;
        let one = self.tracks.last().filter(|one| one.number == report.heard.track)?;
        let (rate, place) = (f64::from(one.track.rate()), report.heard.position);
        let len = one.track.len().map(|len| len as f64);
        // What is heard now is what the hand did this long ago (rules 2 and 57). The deck's own speed is gone 10 ms after a
        // touch (rule 59). At an edge, the deck doesn't tell how far over it is (rule 63).
        let delay = (report.delay * 1e9) as Nanos;
        let behind = delay + ((self.real.gap + self.real.smooth / 2.0) * MS as f64) as Nanos;
        if when > real.since + delay + 10 * MS
            && place > 0.0
            && len.is_none_or(|len| place < len)
            && let Some(then) = real.gone(when.saturating_sub(behind))
        {
            real.began = place / rate - then;
        }
        let began = real.thrown.then_some(real.began)?;
        // A little over the edge: nothing of the first beat is cut, and the end is really the end.
        if gone < was && began + gone <= 0.0 {
            return Some(-began - 0.002);
        }
        let end = len? / rate;
        (gone > was && began + gone >= end).then_some(end - began + 0.01)
    }

    /// The record goes back to the deck, if a throw still turns it. Gives back the moment for a press that comes after it:
    /// at the same moment, the engine would do the press first.
    fn end_throw(&mut self, when: Nanos) -> Nanos {
        let Some(real) = self.top.take_if(|real| real.thrown) else { return when };
        let (last, gone) = real.last();
        let at = when.max(last);
        self.moves(real.stands.map_or(gone, |(_, edge)| edge), false, at);
        at + APART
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
        // The finger was somewhere else a moment ago.
        let from = self.place_after(one, status);
        let by = (to - from) / gap;
        if !by.is_finite() || by.abs() < BEATS_MIN {
            return;
        }
        let even = Beats::new((0..=BEATS_MAX as u32).map(|beat| f64::from(beat) * gap));
        let own = Press::Beats(one.beats.clone());
        self.stays_here(status, when);
        // A loop would come along.
        let out = status.looping.map(|_| Press::LoopExit);
        for press in out.into_iter().chain([Press::Beats(Arc::new(even)), Press::Jump(by), own]) {
            self.send(press, when);
        }
        self.on_its_way(Some(Way::Place(to)));
    }

    /// Where a paused deck will be when it has done what is on its way.
    fn place_after(&self, one: &One, status: &Status) -> f64 {
        self.ways.iter().fold(status.position, |from, (_, way)| match way {
            Way::Load => 0.0,
            Way::Place(to) => *to,
            Way::Jump(by) => {
                let to = one.beats().and_then(|beats| beats.place(beats.number(from, None)? + by, None));
                to.map_or(from, |to| to.max(0.0).round())
            }
            _ => from,
        })
    }

    /// Not to a part of the track that wasn't read yet: there would only be silence (C11).
    fn can_jump(&self, by: f64, status: &Status) -> bool {
        let Some(one) = self.tracks.last().filter(|one| by > 0.0 && one.track.len().is_none()) else {
            return true;
        };
        // A loop that is on goes along, up to its end.
        let from = status.looping.map_or(status.position, |on| on.end().max(status.position));
        // And so do the jumps that are on their way. One that goes back may have no room.
        let (from, by) = self.ways.iter().fold((from, by), |(from, all), (_, way)| match way {
            Way::Load => (0.0, by),
            Way::Place(to) => (*to, by),
            Way::Jump(more) => (from, all + more.max(0.0)),
            _ => (from, all),
        });
        let to = one.beats().and_then(|beats| beats.place(beats.number(from, None)? + by, None));
        to.is_none_or(|to| to < one.last())
    }

    fn put(&mut self, mut one: One, when: Nanos) {
        self.sent += 1;
        one.number = self.sent;
        let loaded = Loaded { track: one.track.clone(), beats: one.beats.clone() };
        self.tracks.push(one);
        self.press(Press::Load(loaded), when);
    }

    /// Another hand comes down. The one before it is gone.
    fn new_touch(&mut self, when: Nanos) {
        self.hand_off(None, when);
        if let Some(real) = self.top.take() {
            self.moves(real.last().1, false, when);
        }
        self.end_rim(when);
        self.touch += 1;
        self.from = 0.0;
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
        self.remote.push(self.touch, gone - self.from, speed, last, Weight::default(), when);
    }

    fn tick(&mut self, now: Nanos) {
        let report = self.report(now);
        let status = report.status;
        if self.rim.as_ref().is_some_and(|rim| now.saturating_sub(rim.last) >= RESTS) {
            self.end_rim(now);
        }
        if self.starts.take_if(|number| *number == report.heard.track).is_some() {
            self.press(Press::Play, now);
        }
        // Play also stops, so what is on its way counts: a second one would start it again.
        let plays = self.after(&status).state == State::Playing;
        let Some(one) = self.tracks.last_mut().filter(|one| one.number == status.track) else {
            return;
        };
        let presses = self.controls.tick(now, &status, one.beats());
        let read = one.track.decoded();
        let beat = |place: f64| one.beats().and_then(|beats| beats.number(place, None));
        let near = one.lost
            && beat(status.position).zip(beat(read as f64)).is_some_and(|(at, end)| at < end && end - at <= LOST_BEATS);
        // Once each time it comes close, so that the loop can also be left.
        let save = near && !one.saved && plays && status.looping.is_none();
        let place = |number: f64| one.beats().and_then(|beats| beats.place(number, None));
        let own = beat(status.position)
            .zip(beat(read as f64))
            .filter(|_| save)
            .map(|(at, end)| lost_loop(at, end, |to| place(to).is_some_and(|to| to >= 0.0)));
        one.saved = near && (one.saved || save);
        // A stick that hangs never says that the track ends here, and the deck would play silence. Just before the end it
        // does too: a start waits there for more of the track (rule 24 of the engine).
        let silence = status.missing > std::mem::replace(&mut one.missing, status.missing);
        let left = read as f64 - status.position;
        let over = left <= 0.0 || silence && left < f64::from(one.track.rate()) * 0.05;
        let stop = over && plays && one.lost && one.track.len().is_none();
        one.stopped = stop || one.stopped && !plays;
        for press in presses.into_iter().chain(own.unwrap_or_default()).chain(stop.then_some(Press::Play)) {
            self.press(press, now);
        }
    }
}
