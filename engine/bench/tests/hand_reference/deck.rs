use super::path::{Path, REST_MS};
use deck_core::{
    Deck, Frame, GONE_MAX, HAND_ROOM, HEARD_MAX, Hand, Loaded, Press, RELEASE_MS, ROOM, SILENCE, START_MS, STOP_MS,
    Stamped, State, Status, TEMPO_MAX, TEMPO_MS, TOUCH_MS, Track, Wheel, frames_in, hand_volume, rise, soft,
};
use std::collections::VecDeque;

/// Room for the lists. They are reserved at once, because the bench stops a deck that reserves memory while it plays.
const FRAMES: usize = 1 << 20;
const REPORTS: usize = 1 << 15;
const TRACKS: usize = 1 << 10;

/// How much must be decoded ahead of the position before a sound starts or comes back (rule 24).
const AHEAD_MS: f64 = 50.0;

/// How far apart two right decks can be where a volume isn't full: a few roundings of a 32-bit number, or -120 dB.
pub const FADED: f32 = 1e-6;

/// The same where the sound is read between two frames. The spec allows false notes up to -90 dB for each pure note, and
/// the test tracks have four notes at once.
pub const FILTERED: f32 = 1.3e-4;

/// How close to what isn't decoded a filter may already need it, in track frames. The rules leave the number open.
const REACH: f64 = 600.0;

/// A place this close to a whole frame, or to another border, is on it. Calculating with fractions is never exact.
const HAIR: f64 = 1e-6;

/// One mistake put in on purpose, to test the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mistake {
    /// The sound runs after the last report, and doesn't follow the line between two (rule 56).
    LastPlace,
    /// The average is taken over the `smooth` that is still to come, so the hand is heard too early (rule 57).
    TooEarly,
    /// A touch goes back to what was heard, like a pause (rule 59).
    TouchGoesBack,
    /// A hand that lets go while it moves stops as quickly as one that stands (rule 57).
    StopsAtOnce,
    /// A release that repeats the last place counts as a hand that stood (rule 57).
    LastLineOnly,
    /// The deck is at the tempo again at once after a release (rule 59).
    ReleaseJumps,
    /// Any release ends the touch that is on (rule 60).
    AnyRelease,
    /// A total is added to the one before (rule 55).
    TotalsAddUp,
    /// The volume looks at the hand and forgets the speed of the deck (rule 61).
    VolumeOfHandOnly,
    /// The place stops at both ends of the track (rule 63).
    StopsAtEdges,
    /// The end of the track pauses a deck that is under a hand (rule 63).
    EndPauses,
    /// Pause under the hand goes back to what was heard (rule 65).
    PauseGoesBack,
    /// Letting go of Cue goes back to the cue point under the hand too (rule 66).
    CueUpGoesBack,
    /// A new track stays under the old hand (rule 68).
    LoadKeepsHand,
}

impl Mistake {
    pub const ALL: [Mistake; 14] = [
        Mistake::LastPlace,
        Mistake::TooEarly,
        Mistake::TouchGoesBack,
        Mistake::StopsAtOnce,
        Mistake::LastLineOnly,
        Mistake::ReleaseJumps,
        Mistake::AnyRelease,
        Mistake::TotalsAddUp,
        Mistake::VolumeOfHandOnly,
        Mistake::StopsAtEdges,
        Mistake::EndPauses,
        Mistake::PauseGoesBack,
        Mistake::CueUpGoesBack,
        Mistake::LoadKeepsHand,
    ];
}

/// The interesting places that a script reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    TouchPlaying,
    TouchPaused,
    TouchWhileCueHeld,
    TouchDuringStart,
    TouchDuringFall,
    TouchDuringTempoMove,
    TouchDuringRelease,
    TouchBeforeTheHandRests,
    LetGoWhileMoving,
    TouchWaitingForDecoder,
    TouchInHole,
    TouchPastEnd,
    HigherNumberWithoutRelease,
    OldReport,
    TurnedRound,
    FasterThanTheFilter,
    BeforeTheStart,
    PastTheEnd,
    ReleasedBeforeTheStart,
    ReleasedPastTheEnd,
    NotDecodedUnderHand,
    PlayUnderHand,
    PauseUnderHand,
    TempoUnderHand,
    CueUnderHand,
    CueUpUnderHand,
    LoadUnderHand,
}

impl Place {
    pub const ALL: [Place; 27] = [
        Place::TouchPlaying,
        Place::TouchPaused,
        Place::TouchWhileCueHeld,
        Place::TouchDuringStart,
        Place::TouchDuringFall,
        Place::TouchDuringTempoMove,
        Place::TouchDuringRelease,
        Place::TouchBeforeTheHandRests,
        Place::LetGoWhileMoving,
        Place::TouchWaitingForDecoder,
        Place::TouchInHole,
        Place::TouchPastEnd,
        Place::HigherNumberWithoutRelease,
        Place::OldReport,
        Place::TurnedRound,
        Place::FasterThanTheFilter,
        Place::BeforeTheStart,
        Place::PastTheEnd,
        Place::ReleasedBeforeTheStart,
        Place::ReleasedPastTheEnd,
        Place::NotDecodedUnderHand,
        Place::PlayUnderHand,
        Place::PauseUnderHand,
        Place::TempoUnderHand,
        Place::CueUnderHand,
        Place::CueUpUnderHand,
        Place::LoadUnderHand,
    ];
}

/// The deck's own speed without a hand: a straight line from one speed to another (rule 41).
#[derive(Debug, Clone, Copy)]
struct Line {
    at: u64,
    from: f64,
    to: f64,
    over: u64,
    /// How far it had gone at `at`, in output frames at normal speed.
    gone: f64,
}

impl Line {
    fn steady(at: u64, speed: f64) -> Line {
        Line { at, from: speed, to: speed, over: 1, gone: 0.0 }
    }

    fn speed(&self, n: u64) -> f64 {
        let k = (n - self.at).min(self.over) as f64;
        self.from + (self.to - self.from) * k / self.over as f64
    }

    /// Rule 41: `a × k + (b - a) × k² / 2R`, and on at `b` from there.
    fn gone(&self, n: u64) -> f64 {
        let all = (n - self.at) as f64;
        let k = all.min(self.over as f64);
        self.gone + self.from * k + (self.to - self.from) * k * k / (2.0 * self.over as f64) + self.to * (all - k)
    }

    fn moves(&self, n: u64) -> bool {
        self.from != self.to && n < self.at + self.over
    }

    /// From the speed reached to another one.
    fn turn(&self, at: u64, to: f64, over: u64) -> Line {
        Line { at, from: self.speed(at), to, over, gone: self.gone(at) }
    }
}

/// A touch or a release (rule 59): the speed changes by `change` along `core::soft`, from `at` on for `over` frames.
#[derive(Debug, Clone, Copy)]
struct Change {
    at: u64,
    change: f64,
    over: u64,
}

impl Change {
    fn part(&self, n: u64) -> f64 {
        (n - self.at) as f64 / self.over as f64
    }

    fn speed(&self, n: u64) -> f64 {
        self.change * soft(self.part(n))
    }

    /// The surface under `soft`: `10 x³ - 15 x⁴ + 6 x⁵` gives `2.5 x⁴ - 3 x⁵ + x⁶`, which is a half at 1.
    fn gone(&self, n: u64) -> f64 {
        let x = self.part(n);
        let inside = x.min(1.0);
        let surface = inside.powi(4) * (2.5 + inside * (inside - 3.0)) + (x - inside);
        self.change * surface * self.over as f64
    }

    fn is_over(&self, n: u64) -> bool {
        n >= self.at + self.over
    }
}

/// The track arrived under the hand (rule 64). `from` is the part of the volume that it had already.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    at: u64,
    from: f64,
    /// The rules leave open how loud it was, because a filter needs some frames more.
    open: bool,
}

/// A sound that falls and keeps its line (rules 5, 43 and 68).
#[derive(Debug, Clone, Copy)]
struct Fall {
    track: usize,
    at: u64,
    /// The place at `at`, and how the deck moved from there.
    place: f64,
    line: Line,
    /// The volume it had besides its rise and falls.
    loud: f64,
    rise_at: u64,
    runs_out: Option<u64>,
}

/// The hand is on the wheel, or the track still follows it. `released` says since when it is off.
#[derive(Debug, Clone, Copy)]
struct Following {
    released: Option<u64>,
}

/// The reference deck for the hand.
#[derive(Debug)]
pub struct HandDeck {
    rate: u32,
    frame: u64,
    presses: VecDeque<Stamped>,
    reports: VecDeque<Hand>,
    last_press: u64,
    last_report: u64,
    /// Every track ever loaded. `None` once it is given back.
    tracks: Vec<Option<Loaded>>,
    falls: Vec<Fall>,
    state: State,
    /// Rule 58: the place is `anchor`, plus what the deck has played by itself, plus what the path has gone since `way`.
    anchor: f64,
    line: Line,
    /// The touches and releases that aren't over yet. While there is one, `line` is steady.
    changes: Vec<Change>,
    path: Path,
    way: f64,
    wheel: Wheel,
    next_wheel: Wheel,
    touch: u64,
    /// The touch `touch` has ended, or a new track forgot it.
    over: bool,
    /// Where the hand was when this touch began, all touches before it added up.
    before: f64,
    following: Option<Following>,
    /// The starting point, and the output frame where it sounds (rule 4).
    from: f64,
    full: u64,
    /// The start waits for the decoder (rule 24).
    waits: bool,
    /// The sound is the file itself: no tempo and no hand since the start (rule 44).
    fresh: bool,
    /// A hand took the start over before the starting point had sounded.
    taken: bool,
    /// When the last touch began.
    touched_at: u64,
    /// When a paused deck last went to a whole frame by itself.
    moved_at: Option<u64>,
    /// Since when the volume rises, and falls because of a hole. `None` while no sound of its own is there.
    rise_at: Option<u64>,
    runs_out: Option<u64>,
    arrived: Option<Arrival>,
    cue: u64,
    quantize: bool,
    key_lock: bool,
    tempo: f64,
    held: bool,
    /// When the track ended by itself, while the deck still stands there, and the last jump before that (rule 13).
    ended: Option<(u64, u64)>,
    deaf_until: u64,
    /// The last output frame at which the position jumped. What was heard before it is gone.
    jumped: u64,
    /// The place at each output frame so far.
    places: Vec<f64>,
    decoded: u64,
    len: Option<u64>,
    missing: u64,
    up: Box<[f32]>,
    down: Box<[f32]>,
    unsure: Option<&'static str>,
    seen: u64,
    mistake: Option<Mistake>,
}

fn whole(place: f64) -> f64 {
    // Rule 10: the later one when it is exactly between two.
    (place + 0.5).floor()
}

/// The six frames around a place, weighed so that every curve up to the fifth degree goes through them exactly. The test
/// tracks have only notes below 200 Hz, so this is right to far below -120 dB.
fn read(track: &Track, place: f64) -> [f64; 2] {
    let near = place.round();
    if (place - near).abs() < HAIR {
        let mut one = [SILENCE];
        track.read(near as i64, &mut one);
        return one[0].map(f64::from);
    }
    let first = place.floor() - 2.0;
    let mut frames = [SILENCE; 6];
    track.read(first as i64, &mut frames);
    let x = place - first;
    let mut sum = [0.0; 2];
    for (i, frame) in frames.iter().enumerate() {
        let i = i as f64;
        let weight: f64 = (0..6).map(f64::from).filter(|j| *j != i).map(|j| (x - j) / (i - j)).product();
        sum[0] += weight * f64::from(frame[0]);
        sum[1] += weight * f64::from(frame[1]);
    }
    sum
}

/// `gap` and `smooth` as the deck takes them.
fn limited(wheel: Wheel) -> Wheel {
    let limit = |n: f64, usual: f64, least: f64| if n.is_nan() { usual } else { n.clamp(least, 50.0) };
    Wheel { gap: limit(wheel.gap, Wheel::TRACKPAD.gap, 0.5), smooth: limit(wheel.smooth, Wheel::TRACKPAD.smooth, 0.0) }
}

impl HandDeck {
    pub fn new(rate: u32) -> HandDeck {
        let mut deck = HandDeck {
            rate,
            frame: 0,
            presses: VecDeque::with_capacity(ROOM),
            reports: VecDeque::with_capacity(HAND_ROOM),
            last_press: 0,
            last_report: 0,
            tracks: Vec::with_capacity(TRACKS),
            falls: Vec::with_capacity(TRACKS),
            state: State::Empty,
            anchor: 0.0,
            line: Line::steady(0, 0.0),
            changes: Vec::with_capacity(TRACKS),
            path: Path::new(0.0, 0.0, REPORTS),
            way: 0.0,
            wheel: Wheel::TRACKPAD,
            next_wheel: Wheel::TRACKPAD,
            touch: 0,
            over: true,
            before: 0.0,
            following: None,
            from: 0.0,
            full: 0,
            waits: false,
            fresh: false,
            taken: false,
            touched_at: 0,
            moved_at: None,
            rise_at: None,
            runs_out: None,
            arrived: None,
            cue: 0,
            quantize: false,
            key_lock: false,
            tempo: 0.0,
            held: false,
            ended: None,
            deaf_until: 0,
            jumped: 0,
            places: Vec::with_capacity(FRAMES),
            decoded: 0,
            len: None,
            missing: 0,
            up: rise(frames_in(START_MS, rate) as usize),
            down: rise(frames_in(STOP_MS, rate) as usize),
            unsure: None,
            seen: 0,
            mistake: None,
        };
        deck.take_wheel();
        deck
    }

    /// A deck that makes one mistake.
    pub fn with(rate: u32, mistake: Mistake) -> HandDeck {
        HandDeck { mistake: Some(mistake), ..HandDeck::new(rate) }
    }

    /// Why this script can't tell a right deck from a wrong one, if it can't.
    pub fn unsure(&self) -> Option<&'static str> {
        self.unsure
    }

    pub fn reached(&self, place: Place) -> bool {
        self.seen & (1 << place as u64) != 0
    }

    fn note(&mut self, place: Place) {
        self.seen |= 1 << place as u64;
    }

    fn has(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }

    fn doubt(&mut self, why: &'static str) {
        self.unsure = self.unsure.or(Some(why));
    }

    fn ms(&self, ms: f64) -> u64 {
        frames_in(ms, self.rate)
    }

    fn take_wheel(&mut self) {
        self.wheel = self.next_wheel;
        self.path.gap = self.wheel.gap * f64::from(self.rate) / 1000.0;
        self.path.smooth = self.wheel.smooth * f64::from(self.rate) / 1000.0;
        // A device that is averaged over a longer time doesn't stop sooner than it does without this.
        self.path.rest = self.path.smooth.max(REST_MS * f64::from(self.rate) / 1000.0);
    }

    fn track(&self) -> Option<&Loaded> {
        self.tracks.last()?.as_ref()
    }

    fn file(&self) -> f64 {
        self.track().map_or(1.0, |loaded| f64::from(loaded.track.rate()))
    }

    fn plays(&self) -> bool {
        matches!(self.state, State::Playing | State::Previewing)
    }

    /// The speed that the deck has without a hand.
    fn wanted(&self) -> f64 {
        if self.plays() { 1.0 + self.tempo } else { 0.0 }
    }

    /// The deck's own speed at output frame `n`, from now on. Rule 59: the changes add up.
    fn own_speed(&self, n: u64) -> f64 {
        self.line.speed(n) + self.changes.iter().map(|change| change.speed(n)).sum::<f64>()
    }

    /// How far the deck has gone by itself since `anchor`, in output frames at normal speed.
    fn own_gone(&self, n: u64) -> f64 {
        self.line.gone(n) + self.changes.iter().map(|change| change.gone(n)).sum::<f64>()
    }

    /// The own speed of the deck begins to go to `to`, along the curve of rule 59. What hasn't finished goes on.
    fn change_to(&mut self, to: f64, over: u64) {
        let now = self.frame;
        if self.line.moves(now) {
            // The speed reached by a move of the tempo counts, and the rest of the move waits.
            self.line = self.line.turn(now, self.line.speed(now), 1);
        }
        let going_to = self.line.to + self.changes.iter().map(|change| change.change).sum::<f64>();
        if to != going_to {
            self.changes.push(Change { at: now, change: to - going_to, over });
        }
    }

    /// A change that is over becomes a part of the line.
    fn finish_changes(&mut self) {
        let now = self.frame;
        while let Some(i) = self.changes.iter().position(|change| change.is_over(now)) {
            let done = self.changes.remove(i);
            let mut speed = self.line.to + done.change;
            // So that calculating with fractions doesn't leave a hundredth of a billionth of a speed.
            if (speed - self.wanted()).abs() < 1e-12 {
                speed = self.wanted();
            } else if speed.abs() < 1e-12 {
                speed = 0.0;
            }
            self.line = Line { gone: self.line.gone(now) + done.gone(now), ..Line::steady(now, speed) };
        }
    }

    /// Rule 57: how far the averaged path has gone at output frame `n`.
    fn way_at(&self, n: u64) -> f64 {
        match self.mistake {
            Some(Mistake::LastPlace) => self.path.last(),
            Some(Mistake::TooEarly) => self.path.heard(n + self.path.smooth as u64 / 2),
            _ => self.path.heard(n),
        }
    }

    /// Rule 58: the real place at output frame `n`, from now on. It can be outside the track.
    fn place(&self, n: u64) -> f64 {
        let own = self.own_gone(n) * self.file() / f64::from(self.rate);
        let hand = if self.following.is_some() { self.way_at(n) - self.way } else { 0.0 };
        let place = self.anchor + own + hand * self.file();
        match self.len {
            Some(len) if self.has(Mistake::StopsAtEdges) => place.clamp(0.0, len as f64),
            _ => place,
        }
    }

    /// How fast the track moves at output frame `n`. 1 is normal speed.
    fn speed(&self, n: u64) -> f64 {
        if self.following.is_some() { self.own_speed(n) + self.hand_speed(n) } else { self.own_speed(n) }
    }

    fn hand_speed(&self, n: u64) -> f64 {
        self.path.speed(n) * f64::from(self.rate)
    }

    /// The deck stands or starts at `place` now, and moves by itself at `speed`.
    fn put(&mut self, place: f64, speed: f64) {
        self.anchor = place;
        self.line = Line::steady(self.frame, speed);
        self.changes.clear();
        // Nothing that is left of a movement may be heard under the next touch.
        self.path.forget();
        self.way = self.path.last();
        self.following = None;
        self.waits = false;
        self.rise_at = None;
        self.runs_out = None;
        self.arrived = None;
    }

    /// The deck pauses at `place`.
    fn stand(&mut self, place: f64) {
        self.put(place, 0.0);
        self.state = State::Paused;
        self.ended = None;
        self.jumped = self.frame;
    }

    /// Rule 24: what the decoder has ready, looked at once in each block.
    fn look(&mut self) {
        let Some(loaded) = self.track() else { return };
        let (len, decoded) = (loaded.track.len(), loaded.track.decoded());
        let (place, edge) = (self.place(self.frame), self.decoded as f64);
        let (was, before) = (self.edge_volume(place), self.decoded_volume(place));
        (self.len, self.decoded) = (len, decoded);
        self.arrived = self.arrived.filter(|_| self.following.is_some());
        let after = self.edge_volume(place);
        if self.following.is_some() && after > was {
            // Rule 64: it rises over 2 ms, from the volume it had.
            let falls_from = edge - STOP_MS * self.file() / 1000.0 - REACH;
            let open = place > falls_from && place < edge;
            self.arrived = Some(Arrival { at: self.frame, from: before / after, open });
        }
        let Some(len) = len else { return };
        if self.cue >= len {
            self.cue = 0;
        }
        // Rule 63: not under a hand, where the real place is kept.
        if !self.plays() && self.following.is_none() && self.anchor > len as f64 {
            self.anchor = len as f64;
        }
    }

    fn at_end(&self) -> bool {
        self.len.is_some_and(|len| self.place(self.frame) >= len as f64)
    }

    /// Rule 24: whether enough is decoded to play from here.
    fn ready(&mut self, place: f64) -> bool {
        let spare = self.decoded as f64 - place - AHEAD_MS * self.file() / 1000.0;
        if self.len.is_none() && (0.0..REACH).contains(&spare) {
            self.doubt("a start with hardly more than 50 ms decoded");
        }
        self.len.is_some() || spare >= 0.0
    }

    /// Rule 4: the starting point sounds 2 ms from now, and the 2 ms before it rise.
    fn begin(&mut self) {
        let now = self.frame;
        let speed = 1.0 + self.tempo;
        self.full = now + self.ms(START_MS);
        self.waits = false;
        self.line = Line::steady(now, speed);
        // Rule 42: rule 4 holds with each step multiplied by the speed.
        self.anchor = self.from - self.ms(START_MS) as f64 * speed * self.file() / f64::from(self.rate);
        self.rise_at = Some(now);
        self.fresh = self.tempo == 0.0;
    }

    fn go(&mut self, state: State) {
        self.from = self.place(self.frame);
        self.put(self.from, 0.0);
        self.jumped = self.frame;
        self.state = state;
        self.ended = None;
        self.waits = true;
        self.taken = false;
        self.full = u64::MAX;
        if self.ready(self.from) {
            self.begin();
        }
    }

    /// Rules 5, 43 and 68: what sounds now begins to fall. It keeps its line, and the hand has no more part in it.
    fn fall(&mut self) {
        self.begin_fall();
        if self.following.is_some() {
            self.path.clear();
        }
    }

    fn begin_fall(&mut self) {
        let now = self.frame;
        let place = self.place(now);
        let (line, loud) = if self.following.is_some() {
            if self.arrived.is_some_and(|track| now < track.at + self.ms(START_MS)) {
                self.doubt("a stop while the track arrives under the hand");
            }
            // Rule 68: at the speed it had. There is no rise under the hand, but one that had begun goes on.
            let speed = self.speed(now);
            (Line::steady(now, speed), hand_volume(speed) * self.decoded_volume(place))
        } else if self.waits || self.rise_at.is_none() {
            return;
        } else {
            (self.line_from_here(), 1.0)
        };
        let fall = Fall {
            track: self.tracks.len() - 1,
            at: now,
            place,
            line,
            loud,
            rise_at: self.rise_at.unwrap_or(0),
            runs_out: self.runs_out,
        };
        if self.len.is_none() && place + 4.0 * STOP_MS * self.file() / 1000.0 + REACH > self.decoded as f64 {
            self.doubt("a stop just before the decoded part runs out");
        }
        self.falls.push(fall);
    }

    /// The line that the deck is on, counted from now.
    fn line_from_here(&self) -> Line {
        let left = (self.line.at + self.line.over).saturating_sub(self.frame).max(1);
        Line { gone: 0.0, ..self.line.turn(self.frame, self.line.to, left) }
    }

    /// The place that was heard at output frame `heard` (rules 10 and 66).
    fn heard_place(&mut self, heard: u64) -> f64 {
        if heard < self.jumped && self.following.is_some() {
            self.doubt("a press made before the last jump was heard");
        }
        let heard = heard.max(self.jumped);
        // Rule 10: before the starting point was heard, it is the starting point.
        if self.plays() && (self.waits || heard < self.full) {
            if self.taken {
                self.doubt("what was heard during a start that a hand took over");
            }
            return self.from;
        }
        let place = if heard < self.frame { self.places[heard as usize] } else { self.place(self.frame) };
        if (place - place.floor() - 0.5).abs() < HAIR {
            self.doubt("a place exactly between two track frames");
        }
        place
    }

    /// A whole frame inside the track (rules 9, 10 and 63).
    fn inside(&self, place: f64) -> f64 {
        let last = self.len.map_or(f64::INFINITY, |len| len.saturating_sub(1) as f64);
        whole(place).min(last).max(0.0)
    }

    fn take_press(&mut self, stamped: Stamped) {
        let second = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.min(self.frame).max(self.frame.saturating_sub(second));
        // Rule 22.
        let deaf = heard < self.deaf_until;
        match stamped.press {
            Press::Load(loaded) => self.load(loaded),
            Press::Play if !deaf => self.play(heard),
            Press::CueDown if !deaf => self.cue_down(heard),
            Press::Play | Press::CueDown => {}
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = on,
            Press::KeyLock(on) => self.key_lock = on,
            Press::Tempo(to) => self.move_tempo(to),
            Press::LoopIn | Press::LoopOut | Press::LoopExit => panic!("the reference deck of the hand has no loops"),
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => todo!("step 5"),
        }
    }

    /// Rules 65 to 67 hold until the hand lets go. From then on the buttons do what they always do.
    fn under_hand(&self) -> bool {
        matches!(self.following, Some(Following { released: None }))
    }

    fn play(&mut self, heard: u64) {
        // Rule 65: under the hand, only what happens at the release changes.
        if self.under_hand() {
            self.note(if self.state == State::Playing { Place::PauseUnderHand } else { Place::PlayUnderHand });
            if self.has(Mistake::PauseGoesBack) && self.state == State::Playing {
                self.anchor += self.heard_place(heard) - self.place(self.frame);
            }
            if self.state == State::Paused && self.held {
                self.doubt("Play under the hand, with Cue held since before the end of the track");
            }
            self.state = if self.state == State::Playing { State::Paused } else { State::Playing };
            self.held = false;
            return;
        }
        match self.state {
            State::Empty => {}
            // Rule 14.
            State::Previewing => {
                self.state = State::Playing;
                self.held = false;
            }
            // Rule 10.
            State::Playing => {
                let place = self.heard_place(heard);
                let place = self.inside(place);
                self.fall();
                self.stand(place);
            }
            // The last movement of the hand still sounds, so there is nothing to start. As at a release.
            State::Paused if self.following.is_some() => {
                self.state = State::Playing;
                self.retarget();
            }
            State::Paused if self.at_end() => {
                // Rule 13: the owner still heard the track, so they meant to pause.
                if let Some((end, jumped)) = self.ended
                    && heard < end
                    && !self.held
                {
                    let place = if heard < self.full { self.from } else { self.places[heard.max(jumped) as usize] };
                    // Under a hand past the end there was nothing to hear.
                    if self.len.is_none_or(|len| place < len as f64) {
                        let place = self.inside(place);
                        self.stand(place);
                    }
                }
            }
            // Rule 16: the track ended while Cue was held.
            State::Paused if self.held => {}
            State::Paused => self.go(State::Playing),
        }
    }

    fn cue_down(&mut self, heard: u64) {
        let cue = self.cue as f64;
        match self.state {
            // Rule 20.
            State::Empty | State::Previewing => return,
            // Rule 66.
            _ if self.under_hand() => {
                self.note(Place::CueUnderHand);
                let place = self.heard_place(heard);
                self.set_cue(place);
            }
            // Rule 15.
            State::Playing => {
                self.fall();
                self.stand(cue);
            }
            // Rule 19.
            State::Paused if self.at_end() => {
                self.fall();
                self.stand(cue);
            }
            // Rule 16. Also here, a place outside the track counts as the nearest frame inside.
            State::Paused if (self.place(self.frame).max(0.0) - cue).abs() < 0.5 => {
                self.fall();
                self.stand(cue);
                self.go(State::Previewing);
                self.held = true;
                return;
            }
            // Rule 17.
            State::Paused => {
                self.set_cue(self.place(self.frame));
                // Only what the hand has left can sound here.
                self.fall();
                self.stand(self.cue as f64);
            }
        }
        self.held = false;
    }

    /// Rules 17 and 18.
    fn set_cue(&mut self, place: f64) {
        // Rule 66: outside the track, the nearest frame inside. Then rule 18.
        let place = self.inside(place);
        let beats = self.track().filter(|_| self.quantize).map(|loaded| &loaded.beats);
        let beat = beats.and_then(|beats| beats.nearest(place, self.len));
        self.cue = self.inside(beat.unwrap_or(place)) as u64;
    }

    /// Rules 16, 20 and 66.
    fn cue_up(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        if self.under_hand() && !self.has(Mistake::CueUpGoesBack) {
            self.note(Place::CueUpUnderHand);
            self.state = State::Paused;
            return;
        }
        self.fall();
        self.stand(self.cue as f64);
    }

    fn move_tempo(&mut self, to: f64) {
        // Rule 40.
        if to.is_nan() {
            return;
        }
        self.tempo = to.clamp(-TEMPO_MAX, TEMPO_MAX);
        if self.following.is_some() {
            self.note(Place::TempoUnderHand);
        }
        if self.tempo_is_free() {
            self.turn_to_tempo();
        }
    }

    /// Whether a move of the tempo counts now. Rule 42: during a start it waits until that is over. Rule 65: under the
    /// hand it waits for the release, and during the 10 ms of a release until they are over.
    fn tempo_is_free(&self) -> bool {
        self.plays() && !self.waits && self.frame >= self.full && !self.under_hand() && self.changes.is_empty()
    }

    /// Rule 41.
    fn turn_to_tempo(&mut self) {
        self.line = self.line.turn(self.frame, self.wanted(), self.ms(TEMPO_MS));
        self.fresh = false;
    }

    /// Rule 59: after the release, the deck's own speed goes to the tempo, or to 0 when it doesn't play. Under the hand
    /// it stays 0.
    fn retarget(&mut self) {
        let Some(Following { released: Some(_) }) = self.following else { return };
        let over = if self.has(Mistake::ReleaseJumps) { 1 } else { self.ms(RELEASE_MS) };
        self.change_to(self.wanted(), over);
    }

    fn load(&mut self, loaded: Loaded) {
        // Rule 22. A paused track that sounds under the hand is heard too.
        if self.plays() || self.held || self.following.is_some() {
            self.deaf_until = self.frame;
        }
        if self.following.is_some() {
            self.note(Place::LoadUnderHand);
        }
        let hand = self.following;
        if self.plays() || self.following.is_some() {
            self.fall();
        }
        self.tracks.push(Some(loaded));
        // Rule 68: the hand is forgotten until the next touch.
        self.over = true;
        // Rule 21.
        self.stand(0.0);
        self.cue = 0;
        self.held = false;
        self.len = None;
        self.look();
        if self.has(Mistake::LoadKeepsHand) {
            self.following = hand;
            self.over = hand.is_none_or(|hand| hand.released.is_some());
        }
    }

    fn take_report(&mut self, hand: Hand) {
        let now = self.frame;
        // Rule 60: a report of a touch that is over is ignored, and so is one of an older touch.
        let stale = hand.touch < self.touch || (hand.touch == self.touch && self.over);
        if stale {
            self.note(Place::OldReport);
            if self.has(Mistake::AnyRelease) && !hand.on && !self.over {
                self.let_go();
            }
            return;
        }
        if self.state == State::Empty {
            // There is nothing to hold, and a new track forgets this touch anyway.
            (self.touch, self.over) = (hand.touch, true);
            return;
        }
        // Rule 55: a report at the frame of the release doesn't count next to it.
        let seen = hand.touch == self.touch && self.touched_at < now;
        if hand.touch > self.touch {
            self.touch_begins(hand.touch);
        }
        let gone = hand.gone.clamp(-GONE_MAX, GONE_MAX);
        if self.has(Mistake::TotalsAddUp) {
            self.before = self.path.last();
        }
        // Rule 56: the ways of all touches add up.
        let total = self.before + gone;
        if hand.on || !seen || self.has(Mistake::StopsAtOnce) {
            // Rule 57: a release without a report of its touch before it counts with its place only.
            self.path.report(now, total);
        } else if self.has(Mistake::LastLineOnly) {
            self.path.let_go_after_last_report(now, total);
        } else if self.path.let_go(now, total) {
            self.note(Place::LetGoWhileMoving);
        }
        if !hand.on {
            self.let_go();
        }
    }

    fn touch_begins(&mut self, touch: u64) {
        let now = self.frame;
        self.note(match self.state {
            State::Playing => Place::TouchPlaying,
            State::Previewing => Place::TouchWhileCueHeld,
            _ => Place::TouchPaused,
        });
        if !self.over {
            self.note(Place::HigherNumberWithoutRelease);
        }
        if self.waits {
            self.note(Place::TouchWaitingForDecoder);
        } else if self.plays() && self.following.is_none() && now < self.full {
            self.note(Place::TouchDuringStart);
        } else if self.plays() && self.following.is_none() && self.rise_at.is_none() {
            self.note(Place::TouchInHole);
        }
        if !self.falls.is_empty() {
            self.note(Place::TouchDuringFall);
        }
        if self.line.moves(now) {
            self.note(Place::TouchDuringTempoMove);
        }
        if !self.changes.is_empty() {
            self.note(Place::TouchDuringRelease);
        }
        if self.path.runs_down(now) {
            self.note(Place::TouchBeforeTheHandRests);
        }
        if self.at_end() {
            self.note(Place::TouchPastEnd);
        }
        if self.moved_at == Some(now) {
            self.doubt("a touch at the frame at which the last one rests");
        }
        if !self.plays() {
            // A start that was stopped before it could begin.
            self.full = 0;
        }
        (self.touch, self.over) = (touch, false);
        self.touched_at = now;
        self.before = self.path.last();
        if self.following.is_none() {
            // Rule 59: the sound carries on from the place of this moment. A start that waits hasn't begun: the deck stands
            // at its starting point, and the hand takes it from there.
            self.way = self.way_at(now);
            if self.plays() && now < self.full {
                self.taken = true;
                self.full = self.full.min(now + self.ms(START_MS));
            }
            // The rules say nothing about a sound that was away because of the decoder. It rises, so it doesn't click.
            if self.plays() && self.rise_at.is_none() {
                self.rise_at = Some(now);
            }
            (self.waits, self.fresh, self.runs_out) = (false, false, None);
            if self.has(Mistake::TouchGoesBack) && self.plays() {
                self.anchor -= f64::from(self.rate) / 100.0;
            }
        }
        self.ended = None;
        self.following = Some(Following { released: None });
        self.change_to(0.0, self.ms(TOUCH_MS));
    }

    fn let_go(&mut self) {
        if self.touched_at == self.frame && self.at_end() {
            self.doubt("a touch and its release at the same frame at the end of the track");
        }
        self.over = true;
        self.following = Some(Following { released: Some(self.frame) });
        self.retarget();
        if self.place(self.frame) < 0.0 {
            self.note(Place::ReleasedBeforeTheStart);
        }
        if self.at_end() {
            self.note(Place::ReleasedPastTheEnd);
        }
    }

    /// Whether the track no longer follows the hand at output frame `now` (rules 57 and 59).
    fn rests(&self) -> bool {
        let let_go = self.following.is_some_and(|following| following.released.is_some());
        let_go && self.changes.is_empty() && self.path.rests(self.frame)
    }

    /// What happens by itself, before output frame `frame`.
    fn settle(&mut self) {
        let now = self.frame;
        self.finish_changes();
        if self.rests() {
            let place = self.place(now);
            // At rest, only the place counts. A wheel with other times must not find the old movement again.
            self.path.forget();
            if self.plays() {
                // The deck goes on by itself from here, with the speed that it has.
                self.line = self.line_from_here();
                self.anchor = place;
                self.following = None;
                // Rule 24: in a hole, the sound comes back as after any hole.
                let sounds = self.len.is_some() || place < self.decoded as f64;
                self.rise_at = sounds.then(|| self.rise_at.unwrap_or(0));
                self.runs_out = None;
            } else {
                // Rule 63: past the end it stands at the end, and else on a whole frame.
                let stands = self.len.map(|len| len as f64).filter(|len| place >= *len);
                let stands = stands.unwrap_or_else(|| self.inside(place));
                if stands != place {
                    self.moved_at = Some(now);
                }
                self.stand(stands);
            }
        }
        if self.following.is_none() && self.next_wheel != self.wheel {
            self.take_wheel();
        }
        // Rule 12. Rule 63: not under a hand.
        if self.plays()
            && (self.following.is_none() || self.has(Mistake::EndPauses))
            && !self.waits
            && let Some(len) = self.len
            && self.place(now).max(if now < self.full { self.from } else { f64::MIN }) >= len as f64 - HAIR
        {
            if (self.place(now) - len as f64).abs() < HAIR && self.place(now).fract() != 0.0 {
                self.doubt("the end falls exactly on an output frame");
            }
            let jumped = self.jumped;
            self.stand(len as f64);
            self.ended = Some((now, jumped));
        }
    }

    fn before_frame(&mut self) {
        self.settle();
        // Rule 55: at the same frame, presses are done first.
        while self.presses.front().is_some_and(|first| first.at <= self.frame) {
            let Some(next) = self.presses.pop_front() else { break };
            self.take_press(next);
        }
        while self.reports.front().is_some_and(|first| first.at <= self.frame) {
            let Some(next) = self.reports.pop_front() else { break };
            self.take_report(next);
        }
        self.settle();
        if self.waits {
            if self.ready(self.from) {
                self.begin();
            } else {
                self.missing += 1;
            }
        }
        // Rules 42 and 65: of the moves that waited, the last one counts.
        if self.tempo_is_free() && self.line.to != self.wanted() {
            self.turn_to_tempo();
        }
        self.follow_decoder();
    }

    /// Rules 24 and 64.
    fn follow_decoder(&mut self) {
        let (now, place) = (self.frame, self.place(self.frame));
        if self.following.is_some() {
            if self.len.is_none() && place >= self.decoded as f64 {
                self.note(Place::NotDecodedUnderHand);
                self.missing += 1;
            }
            return;
        }
        if !self.plays() || self.waits {
            return;
        }
        if self.runs_out.is_some_and(|at| now >= at + self.ms(STOP_MS)) {
            (self.rise_at, self.runs_out) = (None, None);
        }
        if self.rise_at.is_none() {
            if self.ready(place) {
                self.rise_at = Some(now);
            } else {
                self.missing += 1;
            }
        } else if self.runs_out.is_none()
            && self.len.is_none()
            && place + self.own_speed(now) * STOP_MS * self.file() / 1000.0 >= self.decoded as f64
        {
            self.runs_out = Some(now);
        }
    }

    fn risen(&self, since: u64, n: u64) -> f64 {
        self.up.get((n - since) as usize).map_or(1.0, |volume| f64::from(*volume))
    }

    fn fallen(&self, since: u64, n: u64) -> f64 {
        self.down.get((n - since) as usize).map_or(0.0, |volume| 1.0 - f64::from(*volume))
    }

    /// Rule 64: the volume falls over the last 10 ms of the track that is decoded.
    fn decoded_volume(&self, place: f64) -> f64 {
        let rise = self.arrived.map_or(1.0, |track| track.from + (1.0 - track.from) * self.risen(track.at, self.frame));
        self.edge_volume(place) * rise
    }

    fn edge_volume(&self, place: f64) -> f64 {
        if self.len.is_some() {
            return 1.0;
        }
        let left = (self.decoded as f64 - place) / (STOP_MS * self.file() / 1000.0);
        soft(left)
    }

    /// The volume of what is on the deck now.
    fn volume(&self) -> f64 {
        let n = self.frame;
        if self.following.is_some() {
            // Rule 61.
            let speed = if self.has(Mistake::VolumeOfHandOnly) { self.hand_speed(n) } else { self.speed(n) };
            let rise = self.rise_at.map_or(1.0, |at| self.risen(at, n));
            return hand_volume(speed) * rise * self.decoded_volume(self.place(n));
        }
        match self.rise_at {
            Some(at) if self.plays() && !self.waits => {
                self.risen(at, n) * self.runs_out.map_or(1.0, |fall| self.fallen(fall, n))
            }
            _ => 0.0,
        }
    }

    /// Everything that sounds at the next output frame (rule 6).
    fn sound(&self) -> Frame {
        let n = self.frame;
        let mut sum = [0.0; 2];
        let mut add = |track: usize, place: f64, volume: f64| {
            if let Some(Some(loaded)) = self.tracks.get(track)
                && volume > 0.0
            {
                let frame = read(&loaded.track, place);
                sum[0] += volume * frame[0];
                sum[1] += volume * frame[1];
            }
        };
        if let Some(last) = self.tracks.len().checked_sub(1) {
            add(last, self.place(n), self.volume());
        }
        for fall in self.falls.iter().filter(|fall| fall.rise_at != fall.at) {
            let volume = fall.loud
                * self.risen(fall.rise_at, n)
                * self.fallen(fall.at, n)
                * fall.runs_out.map_or(1.0, |at| self.fallen(at, n));
            let file = self.tracks[fall.track].as_ref().map_or(1, |loaded| loaded.track.rate());
            add(fall.track, fall.place + fall.line.gone(n) * f64::from(file) / f64::from(self.rate), volume);
        }
        sum.map(|side| side as f32)
    }

    /// How far another right deck may be at the next output frame. 0 is bit for bit, and infinite where the rules leave it
    /// open how the sound falls before a part that isn't decoded, or comes back after it.
    fn tolerance(&self) -> f32 {
        let place = self.place(self.frame);
        let edge = self.decoded as f64;
        let rises = self.arrived.is_some_and(|track| track.open && self.frame < track.at + self.ms(START_MS));
        let open = rises
            || self.len.is_none()
                && (place + STOP_MS * self.file() / 1000.0 + REACH > edge && place < edge + REACH
                    || self.rise_at.is_some_and(|at| at > 0 && self.frame < at + REACH as u64));
        if open {
            return f32::INFINITY;
        }
        let still = self.falls.is_empty() && self.volume() == 0.0;
        let same_rate = self.file() == f64::from(self.rate);
        let exact = self.fresh && same_rate && self.falls.is_empty() && self.volume() == 1.0;
        if still || exact { 0.0 } else { FILTERED }
    }

    /// Rule 24: the decoder is looked at once in each block.
    pub fn begin_block(&mut self) {
        self.look();
        self.settle();
    }

    /// Makes one output frame, and says how close another right deck must be.
    pub fn step(&mut self) -> (Frame, f32) {
        self.before_frame();
        let (sound, tolerance) = (self.sound(), self.tolerance());
        self.watch();
        let place = if self.waits { self.from } else { self.place(self.frame) };
        self.places.push(place);
        self.frame += 1;
        let (now, fall) = (self.frame, self.ms(STOP_MS));
        self.falls.retain(|one| now < one.at + fall);
        self.settle();
        (sound, tolerance)
    }

    /// Notes the places that a hand comes to.
    fn watch(&mut self) {
        if self.following.is_none() {
            return;
        }
        let n = self.frame;
        let (place, speed) = (self.place(n), self.speed(n));
        if n > 0 && speed * self.speed_before(n) < 0.0 {
            self.note(Place::TurnedRound);
        }
        if speed.abs() > 8.0 {
            self.note(Place::FasterThanTheFilter);
        }
        if place < 0.0 {
            self.note(Place::BeforeTheStart);
        }
        if self.at_end() {
            self.note(Place::PastTheEnd);
        }
    }

    fn speed_before(&self, n: u64) -> f64 {
        if n > self.line.at && self.changes.iter().all(|change| n > change.at) { self.speed(n - 1) } else { 0.0 }
    }
}

impl Deck for HandDeck {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if self.presses.len() >= ROOM {
            return Err(press);
        }
        // Rule 3.
        press.heard = press.heard.min(press.at);
        press.at = press.at.max(self.last_press);
        self.last_press = press.at;
        self.presses.push_back(press);
        Ok(())
    }

    fn hand(&mut self, mut hand: Hand) -> Result<(), Hand> {
        if self.reports.len() >= HAND_ROOM {
            return Err(hand);
        }
        // A report whose value isn't a number is ignored, with everything in it.
        if hand.gone.is_nan() {
            return Ok(());
        }
        // Rule 55: an `at` before the one of the report before it counts as the same moment.
        hand.at = hand.at.max(self.last_report);
        self.last_report = hand.at;
        self.reports.push_back(hand);
        Ok(())
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.next_wheel = limited(wheel);
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.begin_block();
        for slot in out {
            *slot = self.step().0;
        }
    }

    fn status(&self) -> Status {
        let now = self.frame;
        // Rules 11 and 24: the starting point while a start rises or waits.
        let starts = self.plays() && self.following.is_none() && (self.waits || now < self.full);
        let place = if starts { self.from } else { self.place(now) };
        // Rule 63: cut to the track.
        let place = place.max(0.0);
        Status {
            frame: now,
            state: self.state,
            track: self.tracks.len() as u64,
            position: self.len.map_or(place, |len| place.min(len as f64)),
            cue: self.cue,
            quantize: self.quantize,
            tempo: self.tempo,
            speed: if self.waits { 0.0 } else { self.speed(now) },
            hand: self.following.is_some(),
            key_lock: self.key_lock,
            mark: None,
            looping: None,
            loop_beats: None,
            slip: false,
            ghost: None,
            missing: self.missing,
        }
    }

    /// Rule 23.
    fn take_back(&mut self) -> Option<Loaded> {
        let old = self.tracks.len().saturating_sub(1);
        let falls = &self.falls;
        let done = |i: usize| !falls.iter().any(|fall| fall.track == i);
        // In order: a newer one that is silent already waits for an older one that still falls.
        let oldest = self.tracks.iter_mut().enumerate().take(old).find(|(_, slot)| slot.is_some());
        oldest.filter(|(i, _)| done(*i))?.1.take()
    }

    fn set_rate(&mut self, _: u32) {
        panic!("the reference deck of the hand has only one sound card");
    }
}
