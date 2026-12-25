//! Where everything is at one moment of a set: what each deck does, how the mixer stands, and what is broken.
//!
//! The DJ needs it to press Play on the right beat, and the tests need it to look at a finished plan. The decks move here
//! as `engine/SPEC.md` says, without any sound. A press counts here at the moment of its step. The real deck does it a
//! fixed time later, the same for both decks, so their beats stay together.

use super::{Do, Failure, Song, What, Who};
use mixer_core::{Channel, Control};

/// How long a piece of a player lasts. A deck that stood still goes on with the next whole piece.
const PIECE: f64 = crate::PIECE as f64 / crate::RATE as f64;

/// After Play, the starting point sounds this much later (rule 4 of `engine/SPEC.md`).
pub const START: f64 = 0.002;

/// A press belongs to what was heard, and that is this much older than what the deck makes (rule 2): one piece that plays,
/// one that is ready, and 1 ms.
pub const HEARD: f64 = 2.0 * PIECE + 0.001;

/// So long before the end of a loop the next lap begins to sound, or half the loop if that is shorter.
const LAP: f64 = 0.010;

pub fn place(of: Channel) -> usize {
    usize::from(of == Channel::B)
}

pub fn other(of: Channel) -> Channel {
    if of == Channel::A { Channel::B } else { Channel::A }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    pub start: f64,
    pub long: f64,
    /// It was turned on in slip, so Exit goes back to the ghost.
    pub slip: bool,
    /// How often it has begun again since it got this length.
    laps: f64,
}

impl Loop {
    /// A billionth of a second early, so that the last digits of a number don't decide about a whole round.
    fn end(&self) -> f64 {
        self.start + self.long - 1e-9
    }

    /// The same moment of the loop in its first round.
    fn fold(&self, place: f64) -> f64 {
        place - ((place - self.start + 1e-9) / self.long).floor() * self.long
    }
}

/// A hand on the wheel or on its edge.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Hand {
    from: f64,
    lasts: f64,
    /// Seconds of music.
    width: f64,
    times: f64,
}

impl Hand {
    fn at(&self, now: f64) -> f64 {
        let turns = (now - self.from).clamp(0.0, self.lasts) * self.times;
        self.width * 0.5 * (1.0 - (std::f64::consts::TAU * turns.fract()).cos())
    }

    fn until(&self) -> f64 {
        self.from + self.lasts
    }
}

/// One deck of a program that runs. Places are seconds of the song.
#[derive(Debug, Clone, PartialEq)]
pub struct Deck {
    now: f64,
    /// When its program started.
    pub since: f64,
    pub song: usize,
    pub bpm: f64,
    pub first: f64,
    pub seconds: f64,
    pub place: f64,
    pub playing: bool,
    /// Cue is held at the cue point, and the deck plays as long as it is.
    pub held: bool,
    pub cue: f64,
    /// Percent.
    pub tempo: f64,
    pub bend: f64,
    pub quantize: bool,
    pub key_lock: bool,
    pub slip: bool,
    pub marked: Option<f64>,
    pub looping: Option<Loop>,
    pub ghost: Option<f64>,
    hand: Option<Hand>,
    edge: Option<Hand>,
    /// From when until when it stands still.
    still: Option<(f64, f64)>,
    pub loaded_at: f64,
}

impl Deck {
    pub fn new(at: f64, song: usize, facts: &Song) -> Deck {
        Deck {
            now: at,
            since: at,
            song,
            bpm: facts.bpm,
            first: facts.first,
            seconds: facts.seconds,
            place: 0.0,
            playing: false,
            held: false,
            cue: 0.0,
            tempo: 0.0,
            bend: 0.0,
            quantize: true,
            key_lock: true,
            slip: false,
            marked: None,
            looping: None,
            ghost: None,
            hand: None,
            edge: None,
            still: None,
            loaded_at: at,
        }
    }

    /// How fast the song goes when nobody touches it. 1 is as it was recorded.
    pub fn speed(&self) -> f64 {
        1.0 + (self.tempo + self.bend) / 100.0
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    /// Beats per minute, as one hears them.
    pub fn heard_bpm(&self) -> f64 {
        self.bpm * (1.0 + self.tempo / 100.0)
    }

    /// Seconds of the song from one beat to the next.
    pub fn gap(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Beat 0 is the first one of the song.
    pub fn beat(&self) -> f64 {
        (self.place - self.first) / self.gap()
    }

    pub fn sounds(&self) -> bool {
        self.playing || self.held
    }

    pub fn scratched(&self) -> bool {
        self.hand.is_some()
    }

    pub fn is_still(&self) -> bool {
        self.still.is_some_and(|(from, to)| (from..to).contains(&self.now))
    }

    /// How many beats the loop has that it is in.
    pub fn loop_beats(&self) -> Option<f64> {
        self.looping.map(|l| l.long / self.gap())
    }

    /// Seconds until the end of the song, when nobody does anything. A loop has no end.
    pub fn left(&self) -> f64 {
        if self.looping.is_some() { f64::INFINITY } else { (self.seconds - self.place) / self.speed() }
    }

    /// The program stands still from `from` on, and goes on at `to`. The pretend card counts whole pieces from its start.
    pub fn freeze(&mut self, from: f64, to: f64) {
        let next = self.since + ((from - self.since) / PIECE).ceil() * PIECE;
        let missed = ((to - next) / PIECE).floor().max(0.0) * PIECE;
        self.still = Some((next, next + missed));
    }

    /// Whoever turns the wheel or its edge stops at `at`.
    pub fn let_go_at(&mut self, at: f64) {
        for hand in [&mut self.hand, &mut self.edge].into_iter().flatten() {
            hand.lasts = (at - hand.from).max(0.001);
        }
    }

    pub fn go_to(&mut self, now: f64) {
        while self.now < now {
            // Up to the next moment at which something changes by itself.
            let mut next = now;
            for moment in [self.hand.map(|h| h.until()), self.edge.map(|h| h.until())]
                .into_iter()
                .chain(self.still.map_or([None, None], |(from, to)| [Some(from), Some(to)]))
                .flatten()
            {
                if moment > self.now {
                    next = next.min(moment);
                }
            }
            self.step(next);
        }
    }

    fn step(&mut self, next: f64) {
        let lasts = next - self.now;
        if self.is_still() {
            // What the hand did meanwhile comes all at once afterwards. The DJ lets go before.
            self.now = next;
            return;
        }
        let edge = self.edge.map_or(0.0, |edge| edge.at(next) - edge.at(self.now));
        let way = self.speed() * lasts + edge;
        if let Some(ghost) = &mut self.ghost {
            *ghost += way;
        }
        if let Some(hand) = self.hand {
            self.place += hand.at(next) - hand.at(self.now);
        } else if self.sounds() {
            let before = self.place;
            self.place += way;
            if let Some(l) = &mut self.looping
                && before < l.end()
                && self.place >= l.end()
            {
                let folded = l.fold(self.place);
                l.laps += ((self.place - folded) / l.long).round();
                self.place = folded;
            }
            if self.place >= self.seconds && self.looping.is_none() {
                self.place = self.seconds;
                self.playing = false;
                self.held = false;
            }
        }
        self.now = next;
        if self.edge.is_some_and(|edge| edge.until() <= next) {
            self.edge = None;
        }
        if self.hand.is_some_and(|hand| hand.until() <= next) {
            self.let_go();
        }
    }

    fn let_go(&mut self) {
        self.hand = None;
        if self.playing {
            // The song goes on only if no loop of slip holds the ghost.
            if let Some(ghost) = self.ghost.filter(|_| !self.looping.is_some_and(|l| l.slip)) {
                self.place = ghost;
                self.ghost = None;
            } else if self.looping.is_some_and(|l| self.place >= l.end()) {
                self.looping = None;
                self.marked = None;
            }
        }
    }

    /// The place that was heard when a finger came down.
    fn heard(&self) -> f64 {
        if self.sounds() && self.hand.is_none() { self.place - HEARD * self.speed() } else { self.place }
    }

    /// The nearest beat, or the nearest part of one, or the place itself (rules 18 and 75).
    fn nearest(&self, place: f64, part: f64) -> f64 {
        if !self.quantize {
            return place;
        }
        let gap = self.gap() * part;
        let beat = self.first + ((place - self.first) / gap).round() * gap;
        if beat >= 0.0 && beat < self.seconds { beat } else { place }
    }

    /// The loop gets another length. The laps count from the newest one that sounds, and the next one already begins to
    /// sound shortly before the end (rules 31 and 76).
    fn resize(&mut self, long: f64) {
        let sounds = self.sounds();
        if let Some(l) = &mut self.looping {
            if sounds && self.place < l.end() && l.end() - self.place <= LAP.min(l.long / 2.0) {
                self.place -= l.long;
            }
            l.long = long;
        }
        self.back_into_the_loop();
    }

    fn back_into_the_loop(&mut self) {
        if let Some(l) = &mut self.looping {
            l.laps = 0.0;
            if self.place >= l.end() {
                self.place = l.fold(self.place);
            }
        }
    }

    fn turn_on(&mut self, start: f64, long: f64) {
        let slip = self.slip && self.playing && self.hand.is_none();
        if slip && self.ghost.is_none() {
            self.ghost = Some(self.place);
        }
        self.looping = Some(Loop { start, long, slip, laps: 0.0 });
        self.marked = None;
        self.back_into_the_loop();
    }

    /// Everything but a load, which needs the facts of the next song.
    pub fn press(&mut self, now: f64, what: Do) {
        self.go_to(now);
        let at_end = self.place >= self.seconds;
        match what {
            Do::Load(_) => {}
            Do::Play if self.held => (self.held, self.playing) = (false, true),
            Do::Play if self.playing => {
                if self.slip && self.ghost.is_none() {
                    self.ghost = Some(self.place);
                }
                self.place = self.heard();
                self.playing = false;
            }
            Do::Play if at_end => {}
            Do::Play => {
                if let Some(ghost) = self.ghost.take() {
                    self.place = ghost;
                } else {
                    self.place -= START * self.speed();
                }
                self.playing = true;
            }
            Do::CueDown if self.held => {}
            Do::CueDown => {
                self.ghost = None;
                if self.playing || at_end {
                    self.playing = false;
                    self.place = self.cue;
                    if self.looping.is_some_and(|l| self.cue >= l.end()) {
                        self.looping = None;
                    }
                } else if (self.place - self.cue).abs() < 1.0 / 88_200.0 {
                    self.held = true;
                    self.place = self.cue - START * self.speed();
                } else {
                    self.cue = self.nearest(self.place, 1.0);
                    self.place = self.cue;
                }
            }
            Do::CueUp => {
                if std::mem::take(&mut self.held) {
                    self.place = self.cue;
                }
            }
            Do::LoopIn if self.looping.is_none() && !at_end => {
                let start = self.nearest(self.heard(), 1.0);
                self.marked = Some(start);
                self.cue = start;
            }
            Do::LoopOut if self.looping.is_none() => {
                if let Some(start) = self.marked {
                    let long = self.heard() - start;
                    let gap = self.gap();
                    let long = if self.quantize { (long / gap).round().max(1.0) * gap } else { long };
                    if long >= 0.01 {
                        self.turn_on(start, long);
                    }
                }
            }
            Do::LoopIn | Do::LoopOut => {}
            Do::LoopExit => {
                self.marked = None;
                if let Some(l) = self.looping.take() {
                    if l.slip
                        && let Some(ghost) = self.ghost.take()
                    {
                        self.place = ghost;
                    } else if self.sounds() && self.hand.is_none() {
                        // It goes on from the lap that was heard when the finger came down (rule 29).
                        let before = ((l.start - self.heard()) / l.long).ceil().clamp(0.0, l.laps);
                        self.place += before * l.long;
                    }
                }
            }
            Do::LoopHalve => {
                if let Some(l) = self.looping
                    && l.long * 0.5 >= 0.01
                    && l.long * 0.5 >= 60.0 / self.bpm / 32.0 - 1e-6
                {
                    self.resize(l.long * 0.5);
                }
            }
            Do::LoopDouble => {
                if let Some(l) = self.looping
                    && l.start + l.long * 2.0 <= self.seconds
                {
                    self.resize(l.long * 2.0);
                }
            }
            Do::Loop(beats) => {
                let long = beats * self.gap();
                if self.looping.is_some() {
                    self.resize(long);
                } else if !at_end {
                    let start = self.nearest(self.heard(), beats.min(1.0));
                    if start + long <= self.seconds {
                        self.turn_on(start, long);
                    }
                }
            }
            Do::Jump(beats) => {
                let way = beats * self.gap();
                let to = self.place + way;
                // Frame 0 can be reached, also when the last digits say a little less.
                if self.hand.is_none() && to > -1e-6 && to < self.seconds {
                    self.place = to.max(0.0);
                    if let Some(l) = &mut self.looping {
                        l.start += way;
                    }
                    if let Some(ghost) = &mut self.ghost {
                        *ghost = (*ghost + way).max(0.0);
                    }
                }
            }
            Do::Tempo(percent) => self.tempo = percent,
            Do::Bend(percent) => self.bend = percent,
            Do::Quantize(on) => self.quantize = on,
            Do::KeyLock(on) => self.key_lock = on,
            Do::Slip(on) => {
                self.slip = on;
                if !on {
                    self.ghost = None;
                    if let Some(l) = &mut self.looping {
                        l.slip = false;
                    }
                }
            }
            Do::Scratch(lasts, width, times) => {
                if self.slip && self.ghost.is_none() {
                    self.ghost = Some(self.place);
                }
                self.hand = Some(Hand { from: now, lasts, width: width / 1000.0, times });
            }
            Do::Edge(lasts, width, times) => {
                self.edge = Some(Hand { from: now, lasts, width: width / 1000.0, times });
            }
        }
    }

    /// A new song. The switches and the tempo stay, slip goes off (rules 21, 40 and 87).
    pub fn load(&mut self, now: f64, song: usize, facts: &Song) {
        self.go_to(now);
        *self = Deck {
            since: self.since,
            tempo: self.tempo,
            bend: self.bend,
            quantize: self.quantize,
            key_lock: self.key_lock,
            still: self.still,
            hand: self.hand,
            edge: self.edge,
            ..Deck::new(now, song, facts)
        };
    }

    /// When it comes to a beat whose number can be divided by `many`, at `from` or later. In a loop, that is the place
    /// where it begins again, or a part of the loop.
    pub fn next(&self, many: f64, from: f64) -> f64 {
        let mut then = self.clone();
        then.go_to(from.max(self.now));
        let real = then.gap() / then.speed();
        let (since, many) = match then.looping {
            Some(l) => (((then.place - l.start) / then.gap()).rem_euclid(1e9), many.min(l.long / then.gap())),
            None => (then.beat(), many),
        };
        let gone = since.rem_euclid(many);
        // On the beat already, but for the last digits.
        if gone < 1e-9 { then.now } else { then.now + (many - gone) * real }
    }
}

/// How far the beats of two decks are apart, in seconds that pass: above 0 when `b` is late.
pub fn apart(a: &Deck, b: &Deck) -> f64 {
    let beats = (a.beat() - b.beat()).rem_euclid(1.0);
    let beats = if beats > 0.5 { beats - 1.0 } else { beats };
    beats * 60.0 / a.heard_bpm()
}

/// Both decks, all knobs, and what is broken.
#[derive(Debug, Clone)]
pub struct World {
    pub now: f64,
    pub decks: [Option<Deck>; 2],
    knobs: [f32; Control::ALL.len()],
    pub broken: Vec<Failure>,
}

impl Default for World {
    fn default() -> World {
        World { now: 0.0, decks: [None, None], knobs: Control::ALL.map(|c| c.range().1), broken: Vec::new() }
    }
}

impl World {
    pub fn go_to(&mut self, now: f64) {
        for deck in self.decks.iter_mut().flatten() {
            deck.go_to(now);
        }
        self.now = self.now.max(now);
    }

    pub fn deck(&self, on: Channel) -> Option<&Deck> {
        self.decks[place(on)].as_ref()
    }

    pub fn knob(&self, control: Control) -> f32 {
        Control::ALL.iter().position(|c| *c == control).map_or(0.0, |at| self.knobs[at])
    }

    pub fn turn(&mut self, control: Control, value: f32) {
        if let Some(at) = Control::ALL.iter().position(|c| *c == control) {
            self.knobs[at] = value;
        }
    }

    pub fn press(&mut self, now: f64, on: Channel, what: Do, songs: &[Song]) {
        if let Some(deck) = &mut self.decks[place(on)] {
            match what {
                Do::Load(song) => deck.load(now, song, &songs[song]),
                what => deck.press(now, what),
            }
        }
        self.now = self.now.max(now);
    }

    /// Whether something like this is broken at `now`.
    pub fn is_broken(&self, now: f64, like: impl Fn(What) -> bool) -> bool {
        self.broken.iter().any(|f| f.at <= now && now < f.at + f.lasts && like(f.what))
    }

    /// Until when the mixer makes no sound, when something that is broken since `at` or before keeps it silent. A mixer
    /// that stood still or began again also waits for its knobs (rule 117 of `mixer/SPEC.md`).
    pub fn mixer_silent_until(&self, at: f64) -> Option<f64> {
        let end = |f: &Failure| f.at + f.lasts;
        let of_the_mixer = |f: &&Failure| {
            matches!(f.what, What::Crash(Who::Mixer) | What::Freeze(Who::Mixer) | What::Card | What::CardStalls)
        };
        let hands = |mixer: f64| {
            let away = self.broken.iter().filter(move |f| f.what == What::Hands && f.at <= mixer && end(f) > mixer);
            away.map(end).fold(mixer, f64::max)
        };
        let silent = self.broken.iter().filter(of_the_mixer).map(|f| hands(end(f)));
        silent.filter(|until| *until > at).reduce(f64::max)
    }

    /// The slider of this channel is open, further than a worn one that shakes at the bottom (rule 2 of `mixer/SPEC.md`).
    pub fn open(&self, on: Channel) -> bool {
        self.knob(Control::Slider(on)) > 0.01
    }

    /// The deck sends sound to a mixer that hears it, and its slider is open.
    pub fn in_the_room(&self, on: Channel) -> bool {
        self.open(on)
            && self.knob(Control::Main) > 0.01
            && self.deck(on).is_some_and(|d| d.sounds() && !d.is_still() && d.place >= 0.0)
            && !self.is_broken(self.now, |w| silences(w, on))
            && self.mixer_silent_until(self.now).is_none()
    }
}

/// Whether nobody can hear this deck while this is broken.
pub fn silences(what: What, on: Channel) -> bool {
    match what {
        What::Crash(who) | What::Freeze(who) => who == Who::Mixer || who == Who::Player(on),
        What::Cable(channel) => channel == on,
        What::Card | What::CardStalls => true,
        What::Hands | What::Stick(_) | What::Disk | What::Busy => false,
    }
}
