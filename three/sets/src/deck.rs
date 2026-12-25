//! A player in calculated time: the real engine, with the same buttons at the same moments as `deck-play`, and without the
//! program around it.
//!
//! Everything here is set up as in `engine/play/src`: the deck as in `sound.rs`, the hands as in `feeder.rs`, the times as in
//! `nowhere.rs`, and a hole as in `clock.rs`. `sets same` plays a life with both and compares every bit.

use crate::RATE;
use crate::plan::{Life, Song};
use crate::script::{self, Action, Line, Turns};
use crate::songs;
use deck_core::{Beats, Engine, Frame, Loaded, Press, State, Track, Wheel};
use deck_live::{Nanos, Player, Remote};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Something that makes sound in pieces.
pub trait Sound: Send {
    /// Makes the next piece. `now` is the moment at which the deck begins it, in nanoseconds since its start, on the clock
    /// of its own sound card.
    ///
    /// Piece number `n` begins at [`moment`] of `n * out.len()`, or a little later. When a piece begins so late that it can't
    /// be ready any more, the deck leaves out what is over and goes on with the first piece that can still be in time.
    fn piece(&mut self, now: Nanos, out: &mut [Frame]);
}

/// When this frame begins, in nanoseconds since the start.
pub fn moment(frame: u64) -> Nanos {
    let nanos = u128::from(frame) * 1_000_000_000 / u128::from(RATE);
    Nanos::try_from(nanos).unwrap_or(Nanos::MAX)
}

/// The start of the clock inside the deck. Any moment will do, except those close to 0.
const START: Nanos = 1_000_000_000;

/// Between two reports of a hand.
const REPORT: Nanos = 1_000_000;

/// All songs of a plan. Each one is calculated when a deck needs it, and forgotten when no deck has it any more.
#[derive(Debug)]
pub struct Shelf {
    songs: Vec<(Song, Mutex<Weak<Track>>)>,
}

impl Shelf {
    pub fn new(songs: &[Song]) -> Arc<Shelf> {
        Arc::new(Shelf { songs: songs.iter().map(|song| (song.clone(), Mutex::default())).collect() })
    }

    /// The song with this place in the plan, with its beats. Two decks that need the same one get the same one. `None` when
    /// there is no such song.
    pub fn loaded(&self, place: usize) -> Option<Loaded> {
        let (song, known) = self.songs.get(place)?;
        let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
        let track = known.upgrade().unwrap_or_else(|| {
            let track = songs::track(song);
            *known = Arc::downgrade(&track);
            track
        });
        let beats = Beats::steady(song.bpm, song.first, track.rate(), track.len().unwrap_or_default());
        Some(Loaded { track, beats: Arc::new(beats) })
    }
}

/// What a deck does at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Status {
    pub state: State,
    /// The song on the deck: its place in the plan. `None` before the first piece.
    pub song: Option<usize>,
    /// Where it is in that song, in seconds.
    pub place: f64,
    /// How fast the song moves: 1 is as it was recorded.
    pub speed: f64,
    /// Frames that were needed before they were there. Never above 0 in calculated time.
    pub missing: u64,
    /// Presses and reports of a hand that came after the moment at which they should have counted.
    pub late: u64,
    /// Frames of time for which there was no sound, because the player stood still.
    pub left_out: u64,
}

/// A hand that is on the wheel now.
#[derive(Debug, Clone, Copy)]
struct Moving {
    from: Nanos,
    turns: Turns,
    reports: u64,
}

impl Moving {
    fn new(from: Nanos, turns: Turns) -> Moving {
        Moving { from, turns, reports: 0 }
    }

    /// The time of the next report. The last one is at the end, when the hand lets go.
    fn next(&self) -> Nanos {
        self.from + (self.reports * REPORT).min(self.turns.lasts)
    }

    /// Where the hand is at the next report, and whether that is the last one.
    fn report(&mut self) -> (f64, bool) {
        let after = self.next() - self.from;
        self.reports += 1;
        (self.turns.at(after), after >= self.turns.lasts)
    }
}

/// What comes next. At the same moment, the first of these goes first, as in the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Next {
    Step,
    Hand,
    Edge,
}

/// The hands of the DJ.
#[derive(Debug)]
struct Hands {
    lines: Vec<Line>,
    next: usize,
    shelf: Arc<Shelf>,
    /// The songs that came on the deck, one after the other.
    loads: Vec<usize>,
    /// Play, Cue or a hand came since the last load, so the deck may play.
    started: bool,
    stick_is_out: bool,
    touch: u64,
    hand: Option<Moving>,
    edge: Option<Moving>,
    /// How far the edge had gone before this turn, and with it. It never starts again from 0.
    edge_before: f64,
    edge_now: f64,
}

impl Hands {
    fn next(&self) -> Option<(Nanos, Next)> {
        let step = self.lines.get(self.next).map(|line| (START + line.at, Next::Step));
        let hand = self.hand.map(|hand| (hand.next(), Next::Hand));
        let edge = self.edge.map(|edge| (edge.next(), Next::Edge));
        [step, hand, edge].into_iter().flatten().min()
    }

    /// Does everything up to this moment.
    fn feed(&mut self, remote: &mut Remote, until: Nanos) {
        while let Some((when, next)) = self.next().filter(|(when, _)| *when <= until) {
            match next {
                Next::Step => self.take_step(remote, when),
                Next::Hand => {
                    if let Some(hand) = &mut self.hand {
                        let (gone, last) = hand.report();
                        remote.hand(self.touch, gone, !last, when);
                        self.hand = self.hand.filter(|_| !last);
                    }
                }
                Next::Edge => {
                    if let Some(edge) = &mut self.edge {
                        let (gone, last) = edge.report();
                        self.edge_now = self.edge_before + gone;
                        remote.nudge(self.edge_now, when);
                        self.edge = self.edge.filter(|_| !last);
                    }
                }
            }
        }
    }

    fn take_step(&mut self, remote: &mut Remote, when: Nanos) {
        let Some(line) = self.lines.get(self.next) else { return };
        self.next += 1;
        match &line.action {
            Action::Load(song) => {
                let song = *song;
                // What was on the deck stays there when the other song can't be read.
                if !self.stick_is_out {
                    self.load(remote, song, when);
                }
            }
            Action::Press(press) => {
                self.started |= matches!(press, Press::Play | Press::CueDown);
                remote.press(press.clone(), when);
            }
            Action::Scratch(turns) => {
                self.started = true;
                self.touch += 1;
                self.hand = Some(Moving::new(when, *turns));
            }
            Action::Edge(turns) => {
                self.started = true;
                self.edge_before = self.edge_now;
                self.edge = Some(Moving::new(when, *turns));
            }
        }
    }

    /// A deck ignores Play right after a load that interrupted another track, so the player stops it first with a tap on Cue.
    fn load(&mut self, remote: &mut Remote, song: usize, when: Nanos) {
        let Some(loaded) = self.shelf.loaded(song) else { return };
        if std::mem::take(&mut self.started) {
            remote.press(Press::CueDown, when);
            remote.press(Press::CueUp, when);
        }
        remote.press(Press::Load(loaded), when);
        self.loads.push(song);
        // A hand that stays moves the new track too.
        self.started = self.hand.is_some() || self.edge.is_some();
    }

    /// The switches as at the start, and the first song.
    fn begin(&mut self, remote: &mut Remote, first: usize) {
        for press in
            [Press::Bend(0.0), Press::Slip(false), Press::Tempo(0.0), Press::KeyLock(true), Press::Quantize(true)]
        {
            remote.press(press, START);
        }
        self.load(remote, first, START);
    }
}

/// One life of a player.
#[derive(Debug)]
pub struct Deck {
    remote: Remote,
    player: Player<Engine>,
    hands: Hands,
    /// The first frame of the next piece, counted in time and not in sound.
    frame: u64,
    left_out: u64,
    now: Nanos,
    /// Only for the next piece: see [`Deck::hands_until`].
    hands_until: Nanos,
}

impl Deck {
    /// The player as it is right after its start, with the first song on the deck. [`script::write`] says whether the real
    /// program would play this life at all.
    pub fn new(life: &Life, shelf: Arc<Shelf>) -> Deck {
        let engine = Engine::with_key_lock_state(RATE, Some(stretch_own::make), true);
        let (mut remote, player) = deck_live::connect(engine, RATE);
        // The hand is on a real wheel, because the scripts report it every millisecond.
        remote.set_wheel(Wheel::JOG);
        let mut hands = Hands {
            lines: script::lines(life),
            next: 0,
            shelf,
            loads: Vec::new(),
            started: false,
            stick_is_out: false,
            touch: 0,
            hand: None,
            edge: None,
            edge_before: 0.0,
            edge_now: 0.0,
        };
        hands.begin(&mut remote, life.first);
        Deck { remote, player, hands, frame: 0, left_out: 0, now: START, hands_until: Nanos::MAX }
    }

    /// While the stick is out, nothing new can be loaded, and what was on the deck stays there.
    pub fn stick_is_out(&mut self, out: bool) {
        self.hands.stick_is_out = out;
    }

    /// On a computer without time, the thread of the hands sleeps too. The next piece only gets what they did until then. The
    /// rest comes with a later piece, and counts there as late as that is.
    pub fn hands_until(&mut self, since_start: Nanos) {
        self.hands_until = START + since_start;
    }

    /// What it does after the last piece.
    pub fn status(&mut self) -> Status {
        let report = self.remote.report(self.now);
        let song = report.status.track.checked_sub(1).and_then(|at| self.hands.loads.get(at as usize)).copied();
        let rate = song.and_then(|song| self.hands.shelf.songs.get(song)).map_or(RATE, |(song, _)| songs::rate(song));
        Status {
            state: report.status.state,
            song,
            place: report.status.position / f64::from(rate),
            speed: report.status.speed,
            missing: report.status.missing,
            late: report.late_presses + report.late_hands,
            left_out: self.left_out,
        }
    }
}

impl Sound for Deck {
    fn piece(&mut self, now: Nanos, out: &mut [Frame]) {
        let count = out.len() as u64;
        // The piece before has played to its end, and the card has nothing left. As the pretend card of the player does.
        if count > 0 && now >= moment(self.frame + count) {
            let left_out = (now - moment(self.frame)) / moment(count).max(1) * count;
            self.frame += left_out;
            self.left_out += left_out;
        }
        self.now = START + now;
        let until = std::mem::replace(&mut self.hands_until, Nanos::MAX).min(self.now);
        self.hands.feed(&mut self.remote, until);
        self.remote.report(self.now);
        // One piece of sound is still in the card, so this one leaves after it.
        let leaves = START + moment(self.frame + count);
        self.player.fill(out, Some(leaves), || self.now);
        self.frame += count;
        // Nothing louder than full volume, and nothing that isn't a number.
        for sample in out.as_flattened_mut() {
            *sample = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        }
    }
}
