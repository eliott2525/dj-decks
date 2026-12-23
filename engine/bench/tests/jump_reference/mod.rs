//! A slow deck that knows where the track must be after loops, new loop sizes, beat jumps, tempo moves and nudges. It is
//! written from "Exact rules" in `engine/SPEC.md`, one output frame at a time, with the number of each rule next to its code.
//!
//! It has no hand, no slip and no key lock (rule 48: key lock doesn't change the place), and its tracks are decoded from
//! the start. Where the rules can be read in two ways, it says that its answer is open: [`Reference::unsure`] for a whole
//! script, and [`Reference::is_open`] for the sound of a moment.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod compare;
mod edge;
pub mod tools;

use deck_core::{
    BEATS_MAX, BEATS_MIN, BEND_MAX, Beats, Deck, Frame, HAND_ROOM, HEARD_MAX, LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS,
    Loaded, Loop, NUDGE_MAX, Nudge, Press, ROOM, SILENCE, START_MS, STOP_MS, Stamped, State, Status, TEMPO_MAX,
    TEMPO_MS, Track, Wheel, blend_at, frames_in, rise,
};
use edge::Edge;
use std::collections::VecDeque;
use std::f64::consts::PI;

/// The bench stops a deck that reserves memory while it plays, so all the room is there from the start.
const FRAMES: usize = 1 << 21;
const LIST: usize = 1 << 10;

/// The shortest loop, in seconds (rule 28).
const SHORTEST: f64 = 0.010;
/// Places closer than this are the same place, as for [`Beats`].
const SAME: f64 = 1e-3;
/// Closer than this to a border, the last digit of a fraction decides.
const HAIR: f64 = 1e-6;

/// Rule 86: after a report of the edge, a place can be a millionth of a frame off, so the sound isn't bit for bit any more.
pub const NUDGED: f32 = 2e-6;

/// How far apart two right decks can be, where a volume isn't full and where the sound lies between two frames.
pub const FADED: f32 = 1e-6;
pub const FILTERED: f32 = 1.3e-4;

/// One mistake put in on purpose, to test the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mistake {
    /// A press after a jump counts it from its `at`, so a Pause undoes the jump (rule 73).
    JumpCountsFromAt,
    /// A loop that is halved goes back to its start (rule 76).
    HalvingGoesToStart,
    /// The rest of the laps is dropped (rule 77).
    RestDropped,
    /// Double keeps the old count of the laps (rule 76).
    LapsNotCountedAgain,
    /// The edge is looked at once in each block (rule 84).
    NudgeOfTheBlock,
    /// What is over the limit of the edge comes later (rule 85).
    LimitOnlyDelays,
    /// A turn of the edge on a paused deck is made up for after Play (rule 85).
    PausedNudgeKept,
    /// A jump keeps the part of the beat (rule 78).
    KeepsPartOfBeat,
    /// A jump always counts from the next beat, also just after one (rule 78).
    AlwaysNextBeat,
    /// The second of two quick jumps takes the place of the first (rule 72).
    LastJumpWins,
    /// A jump leaves the loop where it is (rule 79).
    LoopStays,
    /// A beat jump moves the cue point (rule 80).
    CueMoves,
    /// An automatic loop is cut at the end of the track (rule 75).
    CutToFit,
    /// The same size again ends the loop (rule 75).
    SameSizeEnds,
    /// An automatic loop starts on the beat before (rule 75).
    BeatBefore,
    /// Exit goes back over a new size (rule 76).
    ExitUndoesSize,
    /// A nudge key shows in the tempo (rule 83).
    BendShows,
    /// A pause lets go of the nudge key (rule 83).
    PauseEndsBend,
    /// A jump just before the next lap gets a blend of its own, and the lap comes too late (rule 72).
    LapAfterJump,
    /// With quantize, a loop ends on a beat, also when its start isn't on one (rule 28).
    EndOnBeat,
    /// Exit always waits for the end of the blend (rule 29).
    ExitWaits,
    /// After an Exit that goes back, a press still means the lap that was heard before it (rule 29).
    HeardInLeftLap,
    /// The length of the blend can't be set (rule 31).
    BlendStays,
    /// A way back that began together with a jump begins a second time (rules 29 and 72).
    WayBackTwice,
    /// Nothing is left for rounding at 10 ms (rule 76).
    NoRoomForRounding,
    /// A jump at the frame of a late Loop out still counts from the lap that the loop has left (rules 3 and 32).
    JumpFromLeftLap,
    /// Exit waits when a jump at the same frame made its place the one that the blend leaves (rule 29).
    ExitWaitsForJump,
    /// After a new size, an Exit never goes back to lap 0 of the new count (rule 76).
    NoWayBackAfterSize,
}

impl Mistake {
    pub const ALL: [Mistake; 23] = [
        Mistake::JumpCountsFromAt,
        Mistake::HalvingGoesToStart,
        Mistake::RestDropped,
        Mistake::LapsNotCountedAgain,
        Mistake::NudgeOfTheBlock,
        Mistake::LimitOnlyDelays,
        Mistake::PausedNudgeKept,
        Mistake::KeepsPartOfBeat,
        Mistake::AlwaysNextBeat,
        Mistake::LastJumpWins,
        Mistake::LoopStays,
        Mistake::CueMoves,
        Mistake::CutToFit,
        Mistake::SameSizeEnds,
        Mistake::BeatBefore,
        Mistake::ExitUndoesSize,
        Mistake::BendShows,
        Mistake::PauseEndsBend,
        Mistake::LapAfterJump,
        Mistake::EndOnBeat,
        Mistake::ExitWaits,
        Mistake::HeardInLeftLap,
        Mistake::BlendStays,
    ];

    /// These need presses that rarely come together, so a few random scripts can miss them. `jump_rules.rs` finds each of
    /// them with a test made by hand.
    pub const RARE: [Mistake; 5] = [
        Mistake::WayBackTwice,
        Mistake::NoRoomForRounding,
        Mistake::JumpFromLeftLap,
        Mistake::ExitWaitsForJump,
        Mistake::NoWayBackAfterSize,
    ];
}

/// The interesting places that a script reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    Jump,
    JumpBack,
    JumpRefused,
    JumpInLoop,
    JumpInUnevenLoop,
    JumpPaused,
    JumpDuringStart,
    JumpDuringBlend,
    JumpFromBeatBefore,
    JumpWhileSpeedMoves,
    HeardBetweenJumpAndPress,
    HeardBeforeJump,
    Halve,
    HalveGoesBack,
    HalveDuringLoopBlend,
    HalveOddLoop,
    HalvePaused,
    Double,
    DoubleInLaterLap,
    SizeRefused,
    AutoLoop,
    AutoLoopAhead,
    AutoLoopLate,
    AutoLoopSmall,
    AutoLoopHalved,
    AutoLoopPaused,
    AutoLoopResizes,
    RestCarried,
    ExitAfterSize,
    ExitGoesBack,
    JumpToNextLap,
    Bend,
    BendPaused,
    BendDuringStart,
    Nudged,
    NudgeLimited,
    NudgePaused,
    NudgeDuringBlend,
    EndDuringBlend,
    /// Loop out in whole beats, from a start that isn't on one.
    OutOffTheBeat,
    FewerBeats,
    OffBeatScaled,
    OffBeatJumped,
    ExitTurnsBack,
    PressAfterLateExit,
    LateBlend,
    OtherBlendLength,
}

impl Event {
    pub const ALL: [Event; 47] = [
        Event::Jump,
        Event::JumpBack,
        Event::JumpRefused,
        Event::JumpInLoop,
        Event::JumpInUnevenLoop,
        Event::JumpPaused,
        Event::JumpDuringStart,
        Event::JumpDuringBlend,
        Event::JumpFromBeatBefore,
        Event::JumpWhileSpeedMoves,
        Event::HeardBetweenJumpAndPress,
        Event::HeardBeforeJump,
        Event::Halve,
        Event::HalveGoesBack,
        Event::HalveDuringLoopBlend,
        Event::HalveOddLoop,
        Event::HalvePaused,
        Event::Double,
        Event::DoubleInLaterLap,
        Event::SizeRefused,
        Event::AutoLoop,
        Event::AutoLoopAhead,
        Event::AutoLoopLate,
        Event::AutoLoopSmall,
        Event::AutoLoopHalved,
        Event::AutoLoopPaused,
        Event::AutoLoopResizes,
        Event::RestCarried,
        Event::ExitAfterSize,
        Event::ExitGoesBack,
        Event::JumpToNextLap,
        Event::Bend,
        Event::BendPaused,
        Event::BendDuringStart,
        Event::Nudged,
        Event::NudgeLimited,
        Event::NudgePaused,
        Event::NudgeDuringBlend,
        Event::EndDuringBlend,
        Event::OutOffTheBeat,
        Event::FewerBeats,
        Event::OffBeatScaled,
        Event::OffBeatJumped,
        Event::ExitTurnsBack,
        Event::PressAfterLateExit,
        Event::LateBlend,
        Event::OtherBlendLength,
    ];
}

/// The nearest whole frame, and the later one when it is exactly between two (rules 10, 30 and 78).
fn whole(place: f64) -> f64 {
    (place + 0.5).floor()
}

/// Whether a number is a simple fraction, which a computer holds exactly.
fn simple(number: f64) -> bool {
    (number * 1024.0).fract() == 0.0
}

/// The deck's own speed: a straight line from one speed to another, and steady after it (rule 41).
#[derive(Debug, Clone, Copy)]
struct Line {
    at: u64,
    from: f64,
    to: f64,
    over: f64,
    /// How far it had gone at `at`, in output frames at normal speed.
    gone: f64,
}

impl Line {
    fn speed(&self, n: u64) -> f64 {
        let k = n as f64 - self.at as f64;
        self.from + (self.to - self.from) * (k / self.over).clamp(0.0, 1.0)
    }

    /// `a × k + (b - a) × k² / 2R`, and on at `b`. Before `at` it is steady, for the 2 ms of a start (rules 4 and 42).
    fn gone(&self, n: u64) -> f64 {
        let all = n as f64 - self.at as f64;
        let k = all.min(self.over);
        let bent = if k > 0.0 { (self.to - self.from) * k * k / (2.0 * self.over) } else { 0.0 };
        self.gone + self.from * k + bent + self.to * (all - k)
    }

    fn moves(&self, n: u64) -> bool {
        self.from != self.to && (n as f64) < self.at as f64 + self.over
    }

    /// Rule 41: from `now` on in a new straight line, from the speed reached.
    fn turn(&mut self, now: u64, to: f64, over: f64) {
        *self = Line { at: now, from: self.speed(now), to, over, gone: self.gone(now) };
    }
}

/// Two places that sound together. Each is how many track frames it lies from the line without any jump.
#[derive(Debug, Clone, Copy)]
struct Blend {
    at: u64,
    until: u64,
    from: i64,
    to: i64,
    /// Where the blend that this one multiplies begins and ends (rule 29).
    under: Option<(u64, u64)>,
}

impl Blend {
    fn new(at: u64, until: u64, from: i64, to: i64) -> Blend {
        Blend { at, until, from, to, under: None }
    }

    /// The volumes of the old place and of the new one at output frame `n`.
    fn volumes(&self, n: u64) -> [f64; 2] {
        let part = |at: u64, until: u64| blend_at((n - at) as usize, (until - at) as usize).map(f64::from);
        let [old, new] = part(self.at, self.until);
        let Some((at, until)) = self.under else { return [old, new] };
        // The lap that is left had not risen yet. The one that comes back has the rest.
        let left = if n < until { part(at, until)[1] * old } else { old };
        [left, 1.0 - left]
    }
}

/// The lap before the newest one, while the newest hasn't come to the start of the loop yet (rule 32).
#[derive(Debug, Clone, Copy)]
struct Before {
    shift: i64,
    number: u64,
    start: i64,
    /// Rule 76: after a new size, it only counts until the blend is over.
    until: u64,
}

/// Everything from one start to its stop.
#[derive(Debug, Clone, Copy)]
struct Ride {
    /// The place where it started, the frame of the press, and the frame where that place sounds (rule 4).
    from: f64,
    began: u64,
    full: u64,
    /// The starting point, which jumps in the 2 ms of the start take along (rule 80).
    point: f64,
    line: Line,
    /// What the edge of the wheel has added, in track frames (rule 84).
    nudged: f64,
    /// Where the newest lap is, with every jump so far, and where the last blend leads. They differ while a jump waits
    /// for another blend (rule 72).
    deck: i64,
    sound: i64,
    blend: Option<Blend>,
    before: Option<Before>,
    /// Lap 0 of the loop that is on, the number of the newest lap, and the frame since when they are counted.
    base: i64,
    number: u64,
    counted: u64,
    /// The start came after a move of the speed at the same output frame.
    moved: bool,
    /// The count began with a new size, and not with the loop.
    resized: bool,
    /// The lap that a jump went straight to. No Exit goes back from there (rule 76).
    straight_to: u64,
    /// Rule 29: where to go back to, and how long that blend lasts.
    back: Option<(i64, u64)>,
    /// Only whole frames at normal speed so far, so the output is the file bit for bit.
    exact: bool,
}

impl Ride {
    /// The newest lap that sounds is lap 0 from now on (rules 30 and 76).
    fn count_again(&mut self, now: u64, resized: bool) {
        (self.base, self.number, self.counted, self.resized) = (self.deck, 0, now, resized);
        self.straight_to = 0;
        if let Some(before) = &mut self.before {
            before.number = 0;
        }
    }
}

impl Ride {
    /// Rule 76: after a new size or an Exit, the position is the one of the newest lap as soon as no blend goes on, also
    /// when that lap is still before the start of the loop.
    fn show_the_newest_lap(&mut self) {
        let until = self.blend.map_or(0, |blend| blend.until);
        if let Some(before) = &mut self.before {
            before.until = until;
        }
    }
}

/// The start that Loop in marked.
#[derive(Debug, Clone, Copy)]
struct Mark {
    start: i64,
    exact: f64,
}

/// The loop that is on (rule 74).
#[derive(Debug, Clone, Copy)]
struct On {
    start: i64,
    exact: f64,
    length: f64,
    beats: Option<f64>,
}

impl On {
    /// `start + O(1)`, without a rest (rules 33 and 34).
    fn next_start(&self) -> f64 {
        self.start as f64 + whole(self.length)
    }
}

/// A sound that ends: a stop, or what is left of a blend at the end of the track.
#[derive(Debug, Clone, Copy)]
struct Fall {
    track: usize,
    ride: Ride,
    /// How fast the track moved because of the edge when the fall began (rule 43).
    edge: f64,
    at: u64,
    until: u64,
    stop: bool,
    /// The stop came after a move of the speed at the same output frame.
    moved: bool,
}

/// The reference deck.
#[derive(Debug)]
pub struct Reference {
    rate: u32,
    frame: u64,
    up: Box<[f32]>,
    down: Box<[f32]>,
    waiting: VecDeque<Stamped>,
    nudges: VecDeque<Nudge>,
    last_at: u64,
    last_nudge: u64,
    wheel: Wheel,
    edge: Edge,
    /// Every track ever loaded. `None` once it is given back.
    tracks: Vec<Option<Loaded>>,
    falls: Vec<Fall>,
    state: State,
    /// Where the deck stands while it doesn't play.
    position: f64,
    ride: Option<Ride>,
    cue: f64,
    quantize: bool,
    key_lock: bool,
    tempo: f64,
    bend: f64,
    /// The output frame of the last move, by the slider or by a key.
    moved_at: Option<u64>,
    /// Rule 31, in milliseconds.
    loop_blend: f64,
    held: bool,
    ended: Option<(u64, Ride)>,
    deaf_until: u64,
    heard_from: u64,
    mark: Option<Mark>,
    on: Option<On>,
    /// Rule 77: what is left now, and what it would be if the last Exit had not gone back.
    rest: f64,
    rest_here: f64,
    /// The place at each output frame so far, as later presses hear it (rule 73), and the number of its lap.
    places: Vec<f64>,
    laps: Vec<u64>,
    /// What was heard on the lap that the last late Exit left (rule 29).
    on_that_lap: std::ops::Range<u64>,
    /// The place of the next output frame, when a blend that is already sure begins there.
    next_place: Option<f64>,
    /// The last jump: its `heard` and its `at`.
    last_jump: Option<(u64, u64)>,
    /// The jumps after the 2 ms of the last start: from which `heard` on they count, and how far they went (rule 73).
    jumps: Vec<(u64, f64)>,
    /// Output frames whose sound the rules leave open.
    open: Vec<(u64, u64)>,
    /// How far the edge was when the block began, for a planted mistake.
    block: (u64, usize),
    unsure: Option<&'static str>,
    seen: u64,
    mistake: Option<Mistake>,
}

impl Reference {
    pub fn new(rate: u32) -> Reference {
        Reference {
            rate,
            frame: 0,
            up: rise(frames_in(START_MS, rate) as usize),
            down: rise(frames_in(STOP_MS, rate) as usize),
            waiting: VecDeque::with_capacity(ROOM),
            nudges: VecDeque::with_capacity(HAND_ROOM),
            last_at: 0,
            last_nudge: 0,
            wheel: Wheel::TRACKPAD,
            edge: Edge::new(Wheel::TRACKPAD, rate, FRAMES / 16),
            tracks: Vec::with_capacity(LIST),
            falls: Vec::with_capacity(LIST),
            state: State::Empty,
            position: 0.0,
            ride: None,
            cue: 0.0,
            quantize: false,
            key_lock: false,
            tempo: 0.0,
            bend: 0.0,
            moved_at: None,
            loop_blend: LOOP_MS,
            held: false,
            ended: None,
            deaf_until: 0,
            heard_from: 0,
            mark: None,
            on: None,
            rest: 0.0,
            rest_here: 0.0,
            places: Vec::with_capacity(FRAMES),
            laps: Vec::with_capacity(FRAMES),
            on_that_lap: 0..0,
            next_place: None,
            last_jump: None,
            jumps: Vec::with_capacity(LIST),
            open: Vec::with_capacity(FRAMES / 16),
            block: (0, 1),
            unsure: None,
            seen: 0,
            mistake: None,
        }
    }

    pub fn with(rate: u32, mistake: Mistake) -> Reference {
        Reference { mistake: Some(mistake), ..Reference::new(rate) }
    }

    /// Why this script can't tell a right deck from a wrong one, if it can't.
    pub fn unsure(&self) -> Option<&'static str> {
        self.unsure
    }

    pub fn reached(&self, event: Event) -> bool {
        self.seen & (1 << event as u64) != 0
    }

    fn note(&mut self, event: Event) {
        self.seen |= 1 << event as u64;
    }

    fn doubt(&mut self, why: &'static str) {
        self.unsure = self.unsure.or(Some(why));
    }

    fn doubt_if(&mut self, open: bool, why: &'static str) {
        if open {
            self.doubt(why);
        }
    }

    fn has(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }

    fn loaded(&self) -> Option<&Loaded> {
        self.tracks.last()?.as_ref()
    }

    /// The beats of the track, and its length, which tells the beats that count (rule 71).
    fn beats(&self) -> Option<(&Beats, Option<u64>)> {
        self.loaded().map(|loaded| (&*loaded.beats, loaded.track.len()))
    }

    fn len(&self) -> f64 {
        self.loaded().and_then(|loaded| loaded.track.len()).map_or(0.0, |len| len as f64)
    }

    fn last_frame(&self) -> f64 {
        (self.len() - 1.0).max(0.0)
    }

    fn file(&self) -> f64 {
        self.loaded().map_or(1.0, |loaded| f64::from(loaded.track.rate()))
    }

    /// Track frames for each output frame at normal speed.
    fn step(&self) -> f64 {
        self.file() / f64::from(self.rate)
    }

    fn at_end(&self) -> bool {
        self.position >= self.len()
    }

    /// Rule 83.
    fn wanted_speed(&self) -> f64 {
        1.0 + self.tempo + self.bend
    }

    // The place.

    /// Where the ride would be at output frame `n` if it had never jumped, on what is known now.
    fn along(&self, ride: &Ride, n: u64) -> f64 {
        // The product of whole numbers is exact and is divided once, so nothing adds up (rule 25).
        let own = ride.from + ride.line.gone(n) * self.file() / f64::from(self.rate);
        let more = n.saturating_sub(self.frame) as f64;
        let ahead = if more > 0.0 && n >= ride.full { self.edge_speed(self.frame) * more * self.step() } else { 0.0 };
        own + ride.nudged + ahead
    }

    /// Rules 11 and 32, with the jumps of rule 72 at once. Until the newest lap is at the start of the loop, the place is
    /// the one of the lap before, also when the blend is over already.
    fn place(&self, ride: &Ride, n: u64) -> f64 {
        if n < ride.full {
            return ride.point;
        }
        let newest = self.along(ride, n) + ride.deck as f64;
        match ride.before {
            Some(before) if newest < before.start as f64 && n < before.until => {
                self.along(ride, n) + before.shift as f64
            }
            _ => newest,
        }
    }

    fn place_now(&self) -> f64 {
        self.ride.map_or(self.position, |ride| self.place(&ride, self.frame))
    }

    /// The place at this output frame as presses hear it. Rule 29: when a way back waits, that is the lap it leads to.
    fn place_meant(&self, ride: &Ride) -> f64 {
        match ride.back {
            Some((shift, _)) if !self.has(Mistake::HeardInLeftLap) => self.along(ride, self.frame) + shift as f64,
            _ => self.place(ride, self.frame),
        }
    }

    /// Rule 10, without the rounding.
    fn heard_place(&mut self, heard: u64) -> f64 {
        let Some(ride) = self.ride else { return self.position };
        self.heard_in(&ride, heard)
    }

    fn heard_in(&mut self, ride: &Ride, heard: u64) -> f64 {
        if let Some((from, at)) = self.last_jump.filter(|jump| jump.1 >= ride.began) {
            if (from..at).contains(&heard) && heard >= ride.full {
                self.note(Event::HeardBetweenJumpAndPress);
            } else if heard < from && heard >= ride.full {
                self.note(Event::HeardBeforeJump);
            }
        }
        let place = if heard < ride.full {
            // Rule 73: a jump after the 2 ms of the start counts from its own `heard` on here too.
            ride.point + self.jumps.iter().filter(|jump| jump.0 <= heard).map(|jump| jump.1).sum::<f64>()
        } else if heard < self.frame {
            self.places[heard as usize]
        } else {
            self.place_meant(ride)
        };
        if heard >= ride.full && (ride.back.is_some() || self.on_that_lap.contains(&heard)) {
            self.note(Event::PressAfterLateExit);
        }
        place
    }

    /// Rules 9 and 10: a whole frame of the track.
    fn frame_of(&mut self, place: f64) -> f64 {
        let near = if self.edge.used() { 5e-3 } else { 1e-4 };
        self.doubt_if((place - place.floor() - 0.5).abs() < near, "a place exactly between two track frames");
        // A jump back can put what was heard before the first frame.
        whole(place).min(self.last_frame()).max(0.0)
    }

    // Loops.

    /// Rules 30 and 77: `O(k)`.
    fn behind(&mut self, on: &On, rest: f64, lap: u64) -> i64 {
        let exact = lap as f64 * on.length + rest;
        let sure = simple(on.length) && simple(rest);
        self.doubt_if(!sure && (exact.fract().abs() - 0.5).abs() < HAIR, "a lap ends exactly between two frames");
        whole(exact) as i64
    }

    /// The biggest `O(k)` that doesn't take `place` before the start, and its `k` (rules 33 and 76).
    fn laps_past(&mut self, on: &On, rest: f64, place: f64) -> (i64, u64) {
        let (mut back, mut lap) = (0, 0);
        loop {
            let next = self.behind(on, rest, lap + 1);
            let left = place - (on.start + next) as f64;
            self.doubt_if(left != 0.0 && left.abs() < HAIR, "a place that is almost the end of a lap");
            if left < 0.0 {
                return (back, lap);
            }
            (back, lap) = (next, lap + 1);
        }
    }

    /// Rule 33. Each start begins without a rest (rule 77), so it doesn't count here either.
    fn folded(&mut self, position: f64) -> f64 {
        let Some(on) = self.on else { return position };
        let place = position - self.laps_past(&on, 0.0, position).0 as f64;
        // Two laps can differ by one frame, and a loop can end one frame after the track.
        if place >= on.next_start() || place >= self.len() { on.start as f64 } else { place }
    }

    /// Rule 77: what is left at the lap that plays.
    fn left_at(&mut self, on: &On, lap: u64) -> f64 {
        if self.has(Mistake::RestDropped) {
            return 0.0;
        }
        lap as f64 * on.length + self.rest - self.behind(on, self.rest, lap) as f64
    }

    /// How long a loop of `beats` beats is that starts at `exact` (rule 74).
    fn length_of(&self, exact: f64, beats: f64) -> Option<f64> {
        let (list, end) = self.beats()?;
        Some(list.place(list.number(exact, end)? + beats, end)? - exact)
    }

    /// How long the beat is that a place lies in.
    fn beat_at(&self, place: f64) -> Option<f64> {
        let (list, end) = self.beats()?;
        let first = list.number(place, end)?.floor();
        Some(list.place(first + 1.0, end)? - list.place(first, end)?)
    }

    /// Rules 75 and 76: at least 10 ms, and at least 1/32 of the beat that the start lies in. A thousandth of a frame is left
    /// for rounding, for both.
    fn big_enough(&mut self, exact: f64, length: f64) -> bool {
        let shortest = [SHORTEST * self.file(), self.beat_at(exact).unwrap_or(0.0) * BEATS_MIN];
        let left = shortest.map(|shortest| length - shortest + SAME);
        self.doubt_if(left.iter().any(|left| left.abs() < HAIR), "a loop of almost the smallest size");
        let strict = self.has(Mistake::NoRoomForRounding) && left[0] < SAME;
        left.iter().all(|left| *left >= 0.0) && !strict
    }

    /// Rule 76: the loop that is on gets another size.
    fn resize(&mut self, new: On) {
        let Some(old) = self.on else { return };
        let same_count = self.has(Mistake::LapsNotCountedAgain) && new.length > old.length;
        if let Some(mut ride) = self.ride.filter(|_| !same_count) {
            // The laps count from 0 again, from the newest one that sounds.
            self.rest = self.left_at(&old, ride.number);
            if self.rest != 0.0 {
                self.note(Event::RestCarried);
            }
            ride.count_again(self.frame, true);
            self.ride = Some(ride);
        }
        self.on = Some(new);
        if let Some(mut ride) = self.ride {
            ride.show_the_newest_lap();
            let place = self.place(&ride, self.frame);
            let newest = self.along(&ride, self.frame) + ride.deck as f64;
            let waits = ride.before.is_some_and(|before| newest < before.start as f64 && self.frame < before.until);
            let (back, lap) = self.laps_past(&new, self.rest, place);
            if waits {
                // The blend goes on, and until it is over the position is the one of before.
                self.note(Event::HalveDuringLoopBlend);
            } else if back > 0 {
                self.note(Event::HalveGoesBack);
                let back = if self.has(Mistake::HalvingGoesToStart) { place as i64 - new.start } else { back };
                ride.deck -= back;
                if self.frame < ride.full {
                    ride.point -= back as f64;
                }
                self.rest = self.left_at(&new, lap);
                ride.base = ride.deck;
                if ride.began == self.frame {
                    // Rule 77: this makes a start at the new place.
                    ride.sound = ride.deck;
                    self.rest = 0.0;
                }
            }
            self.ride = Some(ride);
        } else {
            // On a paused deck it makes no sound.
            self.position = self.folded(self.position);
        }
    }

    /// Rule 28 and 75: the loop goes on.
    fn turn_on(&mut self, on: On) {
        self.on = Some(on);
        self.mark = None;
        if let Some(mut ride) = self.ride {
            ride.count_again(self.frame, false);
            // A way back that hasn't begun is cancelled, so the lap that plays is the newest one, with its own rest.
            if ride.back.take().is_some() {
                self.rest = self.rest_here;
            }
            self.ride = Some(ride);
        } else {
            self.position = self.folded(self.position);
            self.ended = None;
        }
    }

    /// Rule 18, or the nearest smaller point of rule 75. `None` when no beat is near enough, or when the point is outside
    /// the track.
    fn quantized(&self, place: f64, size: Option<f64>) -> Option<f64> {
        let (list, end) = self.beats()?;
        let beat = list.nearest(place, end)?;
        let small = size.filter(|size| *size < 1.0 && (1.0 / size).log2().fract() == 0.0);
        let Some(size) = small else { return Some(beat) };
        let point = list.nearest_number(place, size, end).and_then(|number| list.place(number, end))?;
        (0.0..self.len()).contains(&point).then_some(point)
    }

    /// Rule 27.
    fn loop_in(&mut self, heard: u64) {
        if self.state == State::Empty || self.on.is_some() || (self.ride.is_none() && self.at_end()) {
            return;
        }
        let place = self.heard_place(heard);
        let place = self.frame_of(place);
        let beat = if self.quantize { self.quantized(place, None) } else { None };
        let exact = beat.unwrap_or(place);
        let start = whole(exact).min(self.last_frame());
        self.mark = Some(Mark { start: start as i64, exact });
        self.cue = start;
        if self.ride.is_none() {
            self.position = start;
            self.ended = None;
        }
    }

    /// Rule 28.
    fn loop_out(&mut self, heard: u64) {
        let (None, Some(mark)) = (self.on, self.mark) else { return };
        let place = self.heard_place(heard);
        // Rule 12: a deck that has come to the end stands at the length of the track, and not on its last frame.
        let place = if self.ride.is_none() && self.at_end() { self.len() } else { self.frame_of(place) };
        let start = mark.start as f64;
        let mut length = place - mark.exact;
        let mut beats = None;
        if self.quantize
            && let Some(first) = self.beats().and_then(|(list, end)| list.number(mark.exact, end))
        {
            let Some((count, whole)) = self.whole_beats(&mark, first, place) else { return };
            (length, beats) = (whole, Some(count));
            if first.fract() != 0.0 {
                self.note(Event::OutOffTheBeat);
            }
        } else if self.too_late(start + length) {
            length = self.len() - start;
        }
        let left = length.min(self.len() - start) / self.file();
        self.doubt_if(beats.is_some() && (left - SHORTEST).abs() < 1e-9, "a loop of exactly 10 ms");
        if left < SHORTEST {
            return;
        }
        self.turn_on(On { start: mark.start, exact: mark.exact, length, beats });
    }

    /// Rules 28, 75, 76 and 80: more than one frame after the end of the track, from the start as a whole frame.
    fn too_late(&mut self, end: f64) -> bool {
        let after = end - self.len();
        self.doubt_if(!simple(end) && (after - 1.0).abs() < HAIR, "a loop that ends one frame after the track");
        after > 1.0
    }

    /// Rule 28: the number of beats that ends nearest to `place`, or the biggest one that fits in the track, and the length
    /// of that loop. `first` is the number of the start.
    fn whole_beats(&mut self, mark: &Mark, first: f64, place: f64) -> Option<(f64, f64)> {
        let first = if self.has(Mistake::EndOnBeat) { first.floor() } else { first };
        let beat = self.beats().and_then(|(list, end)| list.place(first, end)).unwrap_or(mark.exact);
        self.doubt_if((HAIR..2.0 * SAME).contains(&(beat - mark.exact).abs()), "a start almost on a beat");
        let end_of = |deck: &Reference, count: f64| {
            let (list, end) = deck.beats()?;
            list.place(first + count, end)
        };
        let mut count = 1.0;
        loop {
            // How much nearer one more beat would be.
            let nearer = (place - end_of(self, count)?) - (end_of(self, count + 1.0)? - place);
            self.doubt_if((nearer - SAME).abs() < HAIR, "a Loop out almost exactly between two beats");
            if nearer <= SAME {
                break;
            }
            count += 1.0;
        }
        while count > 0.0 {
            let length = end_of(self, count)? - mark.exact;
            if !self.too_late(mark.start as f64 + length) {
                return Some((count, length));
            }
            self.note(Event::FewerBeats);
            count -= 1.0;
        }
        None
    }

    /// Rule 75.
    fn loop_beats(&mut self, beats: f64, heard: u64) {
        let known = self.beats().is_some_and(|(list, end)| list.number(0.0, end).is_some());
        if !(BEATS_MIN..=BEATS_MAX).contains(&beats) || !known || (self.ride.is_none() && self.at_end()) {
            return;
        }
        if self.on.is_some_and(|on| on.beats == Some(beats)) && !self.has(Mistake::SameSizeEnds) {
            return;
        }
        let exact = match self.on {
            Some(on) => on.exact,
            None => {
                let place = self.heard_place(heard);
                let place = self.frame_of(place);
                let point = if self.quantize { self.quantized(place, Some(beats)) } else { None };
                if self.has(Mistake::BeatBefore) && self.quantize {
                    let (list, end) = self.beats().unwrap_or_else(|| unreachable!());
                    let number = list.number(place, end).map_or(0.0, f64::floor);
                    list.place(number, end).unwrap_or(place).max(0.0)
                } else {
                    point.unwrap_or(place)
                }
            }
        };
        let start = self.on.map_or(whole(exact).min(self.last_frame()) as i64, |on| on.start);
        // The number is halved until the loop fits, and the loop is never cut.
        let mut size = beats;
        let mut length = self.length_of(exact, size).unwrap_or(0.0);
        while self.too_late(start as f64 + length) {
            if self.has(Mistake::CutToFit) {
                length = self.len() - exact;
                break;
            }
            size /= 2.0;
            length = self.length_of(exact, size).unwrap_or(0.0);
            if !self.big_enough(exact, length) {
                break;
            }
        }
        if !self.big_enough(exact, length) {
            self.note(Event::SizeRefused);
            return;
        }
        if size != beats {
            self.note(Event::AutoLoopHalved);
        }
        if let Some(on) = self.on {
            if on.beats == Some(size) {
                if self.has(Mistake::SameSizeEnds) {
                    self.on = None;
                }
                return;
            }
            self.note(Event::AutoLoopResizes);
            self.resize(On { length, beats: Some(size), ..on });
            return;
        }
        let place = self.ride.map_or(self.position, |ride| self.place(&ride, self.frame));
        self.note(Event::AutoLoop);
        self.note(if self.ride.is_none() { Event::AutoLoopPaused } else { Event::AutoLoop });
        if place < start as f64 {
            self.note(Event::AutoLoopAhead);
        }
        if place >= start as f64 + length {
            self.note(Event::AutoLoopLate);
        }
        if size < 1.0 {
            self.note(Event::AutoLoopSmall);
        }
        self.turn_on(On { start, exact, length, beats: Some(size) });
    }

    /// Rule 76: half as long, or twice.
    fn scale(&mut self, by: f64) {
        let Some(on) = self.on else { return };
        let beats = on.beats.map(|beats| beats * by);
        let length = match beats {
            Some(beats) => self.length_of(on.exact, beats).unwrap_or(0.0),
            None => on.length * by,
        };
        if !self.big_enough(on.exact, length) || (by > 1.0 && self.too_late(on.start as f64 + length)) {
            self.note(Event::SizeRefused);
            return;
        }
        self.note(if by > 1.0 { Event::Double } else { Event::Halve });
        if self.ride.is_none() {
            self.note(Event::HalvePaused);
        }
        if beats.is_none() {
            self.note(Event::HalveOddLoop);
        } else if self.off_the_beat(&on) {
            self.note(Event::OffBeatScaled);
        }
        if by > 1.0 && self.ride.is_some_and(|ride| ride.number % 2 == 1) {
            self.note(Event::DoubleInLaterLap);
        }
        self.resize(On { length, beats, ..on });
    }

    fn off_the_beat(&self, on: &On) -> bool {
        self.beats().and_then(|(list, end)| list.number(on.exact, end)).is_some_and(|number| number.fract() != 0.0)
    }

    /// Rule 29.
    fn loop_exit(&mut self, heard: u64) {
        self.mark = None;
        let Some(on) = self.on else { return };
        if let Some(ride) = self.ride.filter(|ride| ride.sound != ride.deck) {
            // At that frame the loop was still on for the jump, and it isn't any more for the blend.
            let by = self.frame + 2 * self.jump_frames();
            let open = self.lap_before(&ride, by).is_some();
            self.doubt_if(open, "an exit at the frame of a jump that goes to the next lap");
        }
        // The way back has a length of its own, whatever is set.
        let frames = self.jump_frames();
        self.on = None;
        let Some(mut ride) = self.ride else { return };
        if ride.resized {
            self.note(Event::ExitAfterSize);
        }
        let mut lap = ride.number;
        if ride.number > 0 && ride.number != ride.straight_to {
            if heard >= ride.counted {
                lap = self.laps.get(heard as usize).copied().unwrap_or(self.lap_heard(&ride)).min(ride.number);
                if self.has(Mistake::NoWayBackAfterSize) && ride.resized && lap == 0 {
                    lap = ride.number;
                }
            } else if !ride.resized {
                // Before the loop was on, lap 0 was heard. A lap that was heard before a new size is no place to go back to
                // (rule 76), so then the newest lap plays on.
                lap = 0;
            }
            let beyond = lap < ride.straight_to;
            self.doubt_if(beyond, "an exit that goes back over the lap that a jump went straight to");
        } else if self.has(Mistake::ExitUndoesSize) && ride.resized && heard < ride.counted {
            ride.back = Some((ride.deck + whole(on.length) as i64, frames));
        }
        // After a way back, the lap that it goes to is the one that counts.
        self.rest_here = self.left_at(&on, ride.number);
        if lap < ride.number {
            self.note(Event::ExitGoesBack);
            let behind = self.behind(&on, self.rest, lap);
            ride.back = Some((ride.base - behind, frames));
            // What was heard since the jump counts as places on that lap for every later press.
            let counted = ride.counted.max(ride.full)..self.frame;
            let jump = counted.clone().find(|n| self.laps[*n as usize] > lap).unwrap_or(self.frame);
            self.on_that_lap = jump..self.frame;
            for n in counted {
                let later = self.laps[n as usize];
                if later > lap && !self.has(Mistake::HeardInLeftLap) {
                    self.places[n as usize] += (self.behind(&on, self.rest, later) - behind) as f64;
                }
            }
        }
        self.rest = self.left_at(&on, lap);
        if ride.back.is_none() {
            ride.show_the_newest_lap();
        }
        let now = self.frame;
        let first = ride.blend.filter(|blend| blend.until > now && !self.has(Mistake::ExitWaits));
        if let (Some((shift, _)), Some(first)) = (ride.back, first)
            && first.from == shift
            && (ride.sound == ride.deck || !self.has(Mistake::ExitWaitsForJump))
        {
            // The sound that the blend leaves is where the Exit goes back to, so the blend turns back at once. Most often it
            // is the lap that was heard. A jump that waits is in both places already.
            self.note(Event::ExitTurnsBack);
            let until = first.until.max(now + self.short_frames());
            let under = Some((first.at, first.until));
            ride.blend = Some(Blend { under, ..Blend::new(now, until, first.to, shift) });
            (ride.deck, ride.sound, ride.back, ride.before) = (shift, shift, None, None);
        }
        let goes_back = ride.back.is_some();
        self.ride = Some(ride);
        // Presses at the same frame count in their order, so the way back begins before a stop there. When it leads past the
        // end of the track, the deck pauses before the next press.
        if goes_back {
            self.follow();
        }
        self.end();
    }

    /// The number of the lap that counts as heard at this frame: the old one until the new one is at the start (rule 32).
    fn lap_heard(&self, ride: &Ride) -> u64 {
        let newest = self.along(ride, self.frame) + ride.deck as f64;
        ride.before
            .filter(|before| newest < before.start as f64 && self.frame < before.until)
            .map_or(ride.number, |before| before.number)
    }

    /// This many milliseconds in output frames, or half the loop that is on. Rule 46: counted at normal speed.
    fn at_most_half(&mut self, ms: f64) -> u64 {
        let usual = ms * f64::from(self.rate) / 1000.0;
        let Some(on) = self.on else { return usual.floor() as u64 };
        let half = on.length / self.step() / 2.0;
        let sure = simple(on.length) && self.step() == 1.0;
        self.doubt_if(half < usual && !sure && (half - half.round()).abs() < HAIR, "half a loop is a whole number");
        usual.min(half).floor() as u64
    }

    /// Rule 31: `B`.
    fn blend_frames(&mut self) -> u64 {
        if self.loop_blend != LOOP_MS {
            self.note(Event::OtherBlendLength);
        }
        self.at_most_half(self.loop_blend)
    }

    /// The shortest blend of a lap (rule 31).
    fn short_frames(&self) -> u64 {
        (LOOP_SHORT_MS * f64::from(self.rate) / 1000.0).floor() as u64
    }

    /// Rule 72: `LOOP_SHORT_MS`, or half the loop.
    fn jump_frames(&mut self) -> u64 {
        self.at_most_half(LOOP_SHORT_MS)
    }

    // Jumps.

    /// The place at this output frame when the blend that is due here has begun (rule 32). For a press, that is also a loop
    /// that was turned on late at this very frame: the press before it is done already (rule 3).
    fn place_due(&mut self) -> f64 {
        let (ride, open, unsure, seen) = (self.ride, self.open.len(), self.unsure, self.seen);
        self.follow();
        let place = self.place_now();
        self.open.truncate(open);
        (self.ride, self.unsure, self.seen) = (ride, unsure, seen);
        place
    }

    /// Rules 78 to 80.
    fn jump(&mut self, beats: f64, heard: u64) {
        let size = beats.abs();
        if !(BEATS_MIN..=BEATS_MAX).contains(&size) || self.state == State::Empty {
            return;
        }
        let place = if self.has(Mistake::JumpFromLeftLap) { self.place_now() } else { self.place_due() };
        let Some((distance, moved)) = self.distance(place, beats) else { return };
        let to = place + distance as f64;
        let fits = moved.is_none_or(|on| on.start >= 0 && !self.too_late(on.start as f64 + on.length));
        let edge = self.ride.is_some() && (to.abs() < HAIR && to != 0.0 || (to - self.len()).abs() < HAIR);
        self.doubt_if(edge, "a jump almost exactly to an end of the track");
        if to < 0.0 || to >= self.len() || !fits {
            self.note(Event::JumpRefused);
            return;
        }
        self.note(if beats < 0.0 { Event::JumpBack } else { Event::Jump });
        if self.has(Mistake::CueMoves) {
            self.cue = (self.cue + distance as f64).max(0.0);
        }
        let now = self.frame;
        if let Some(mut ride) = self.ride {
            if now < ride.full {
                self.note(Event::JumpDuringStart);
                // The rules don't say if the place of a start is its point, or what sounds in its 2 ms.
                let line = self.along(&ride, now) + ride.deck as f64;
                let other = self.distance(line, beats).map(|other| other.0);
                self.doubt_if(other != Some(distance), "the place of a start in its 2 ms");
            }
            if let Some((shift, _)) = ride.back {
                let back = self.along(&ride, now) + shift as f64;
                let other = self.distance(back, beats).map(|other| other.0);
                self.doubt_if(other != Some(distance), "a jump before a way back that is at another part of the beat");
            }
            if ride.blend.is_some_and(|blend| blend.until > now) {
                self.note(Event::JumpDuringBlend);
                if self.has(Mistake::LastJumpWins) {
                    ride.deck = ride.blend.map_or(ride.deck, |blend| blend.from);
                }
            }
            if ride.line.moves(now) {
                self.note(Event::JumpWhileSpeedMoves);
            }
            ride.deck += distance;
            if now < ride.full {
                ride.point += distance as f64;
            } else {
                let from = if self.has(Mistake::JumpCountsFromAt) { now } else { heard };
                self.jumps.push((from, distance as f64));
            }
            ride.base += distance;
            if let Some(before) = &mut ride.before {
                before.shift += distance;
                before.start += distance;
            }
            if let Some(back) = &mut ride.back {
                back.0 += distance;
            }
            if ride.began == now {
                // Nothing has sounded yet, so the new place is simply the starting point (rule 72).
                ride.sound = ride.deck;
            }
            self.ride = Some(ride);
            // Rule 73: the jump counts from its own `heard` on.
            if !self.has(Mistake::JumpCountsFromAt) {
                let from = heard.max(ride.began) as usize;
                for place in &mut self.places[from.min(now as usize)..now as usize] {
                    *place += distance as f64;
                }
            }
            self.last_jump = Some((heard, now));
        } else {
            self.note(Event::JumpPaused);
            self.position = to;
            self.ended = None;
        }
        if let (Some(on), Some(old)) = (moved, self.on) {
            self.note(Event::JumpInLoop);
            if on.beats.is_some() && self.off_the_beat(&old) {
                self.note(Event::OffBeatJumped);
            }
            if (on.length - old.length).abs() > HAIR {
                self.note(Event::JumpInUnevenLoop);
                self.on = Some(On { length: old.length, ..on });
                // A way back into the shorter loop counts from this frame, and not from `heard` (rule 76).
                self.resize(on);
            } else {
                self.on = Some(On { length: old.length, ..on });
            }
        }
    }

    /// How far a jump goes, and the loop on its new place.
    fn distance(&mut self, place: f64, beats: f64) -> Option<(i64, Option<On>)> {
        let end = self.beats()?.1;
        let list = |deck: &Reference, number: f64| deck.beats().and_then(|(list, end)| list.place(number, end));
        // Rule 79: with a loop on, the place moves as far as the start.
        let on = if self.has(Mistake::LoopStays) { None } else { self.on };
        if let Some(on) = on {
            let number = self.beats()?.0.number(on.exact, end)? + beats;
            let exact = list(self, number)?;
            self.doubt_if(!simple(exact) && ((exact.fract().abs()) - 0.5).abs() < HAIR, "a start between two frames");
            self.doubt_if((-0.5..0.0).contains(&exact), "a loop that starts less than a frame before the track");
            let length = match on.beats {
                Some(size) => list(self, number + size)? - exact,
                None => on.length,
            };
            let start = whole(exact) as i64;
            return Some((start - on.start, Some(On { start, exact, length, ..on })));
        }
        let from = self.beats()?.0.jump_number(place, beats.abs(), end)?;
        let mut from = from;
        if self.beats()?.0.place(from, end)? <= place - SAME {
            self.note(Event::JumpFromBeatBefore);
            if self.has(Mistake::AlwaysNextBeat) {
                from += 1.0;
            }
        }
        if self.has(Mistake::KeepsPartOfBeat) {
            from = self.beats()?.0.number(place, end)?;
        }
        let [a, b] = [list(self, from)?, list(self, from + beats)?];
        for place in [a, b] {
            self.doubt_if(!simple(place) && (place.fract().abs() - 0.5).abs() < HAIR, "a beat between two frames");
        }
        Some(((whole(b) - whole(a)) as i64, None))
    }

    /// Begins the blend that is due, if there is one: a jump of rule 72, a way back (rule 29) or the next lap (rule 31).
    fn follow(&mut self) {
        let now = self.frame;
        let Some(mut ride) = self.ride else { return };
        ride.blend = ride.blend.filter(|blend| blend.until > now);
        let over =
            |before: Before| now >= before.until || self.along(&ride, now) + ride.deck as f64 >= before.start as f64;
        if ride.before.is_some_and(over) {
            ride.before = None;
        }
        self.ride = Some(ride);
        if ride.blend.is_some() {
            return;
        }
        let jumps = ride.sound != ride.deck;
        let from = ride.sound;
        let (deck, number, until, start) = if let Some((shift, frames)) = ride.back {
            // Rule 72: a jump that waits for the same blend is in this place already.
            let own = self.jump_frames();
            self.doubt_if(jumps && frames != own, "a jump and a way back of different lengths");
            (shift, ride.number, now + frames, None)
        } else if jumps {
            let until = now + self.jump_frames();
            // Rule 72: a lap that begins in this blend, or too soon after it for a blend of its own, takes its place.
            let by = until + self.short_frames();
            let lap = self.lap_before(&ride, by);
            // While the edge moves, the lap may seem nearer or further away than it is.
            let part = if self.edge.moves(now) { (by - now) / 2 } else { 0 };
            let sure = self.lap_before(&ride, by - part).is_some() == self.lap_before(&ride, by + part).is_some();
            let near = self.on.is_some() && self.next_is_a_hair_away(&ride, by - 1);
            self.doubt_if(!sure || near, "a jump whose next lap is almost too far away");
            match lap.filter(|_| !self.has(Mistake::LapAfterJump)) {
                Some((deck, number, start)) => {
                    self.note(Event::JumpToNextLap);
                    ride.straight_to = number;
                    (deck, number, until, Some(start))
                }
                None => (ride.deck, ride.number, until, None),
            }
        } else if let Some(lap) = self.next_lap(&ride) {
            lap
        } else {
            return;
        };
        if self.edge.moves(now) {
            // With the edge of the wheel nobody knows the line ahead, so the sound is open around the blend.
            let wide = until - now;
            self.open.push((now.saturating_sub(wide), until + wide));
        }
        if let Some(start) = start {
            ride.before = Some(Before { shift: ride.deck, number: ride.number, start, until: u64::MAX });
        } else if ride.back.is_some() {
            // The way back begins now, also when it takes a jump along.
            ride.before = None;
            if !(jumps && self.has(Mistake::WayBackTwice)) {
                ride.back = None;
            }
        }
        (ride.deck, ride.number) = (deck, number);
        ride.sound = deck;
        ride.blend = Some(Blend::new(now, until, from, deck));
        if ride.before.is_some_and(|before| self.along(&ride, now) + ride.deck as f64 >= before.start as f64) {
            ride.before = None;
        }
        self.ride = Some(ride);
    }

    /// How far the ride is past the start of the next lap at output frame `n`, on the line known now.
    fn past_next(&mut self, ride: &Ride, n: u64) -> f64 {
        let Some(on) = self.on else { return f64::NEG_INFINITY };
        let next = on.start + self.behind(&on, self.rest, ride.number + 1);
        self.along(ride, n) + ride.base as f64 - next as f64
    }

    /// Whether the last digit decides if the next lap has begun at output frame `n`.
    fn next_is_a_hair_away(&mut self, ride: &Ride, n: u64) -> bool {
        !(ride.exact && self.step() == 1.0) && self.past_next(ride, n).abs() < HAIR
    }

    /// The lap to begin at this frame: where it is, its number, the end of its blend, and the start of the loop.
    fn next_lap(&mut self, ride: &Ride) -> Option<(i64, u64, u64, Option<i64>)> {
        let now = self.frame;
        self.on?;
        let (frames, short) = (self.blend_frames(), self.short_frames());
        // Rule 46: from the first frame at which the next lap is as near as the blend is long.
        let (shift, number, start) = self.lap_before(ride, now + frames + 1)?;
        let open = self.edge.used() && ride.counted < now && self.past_next(ride, now) > 0.0;
        self.doubt_if(open, "a lap that waited for another blend, after a turn of the edge");
        // Rule 31: a late blend ends where the next lap begins, but it isn't shorter than the shortest one.
        let begins = (now..now + frames).find(|n| self.past_next(ride, *n) >= 0.0).unwrap_or(now + frames);
        let until = if begins == now {
            // At the start of that lap or after it, the blend is a whole one, unless the old lap runs out of file before. Then
            // it ends there, if that leaves enough.
            let gone = |n: &u64| self.along(ride, *n) + ride.sound as f64 >= self.len();
            (now..now + frames).find(gone).filter(|n| *n >= now + short).unwrap_or(now + frames)
        } else {
            begins.max(now + short).min(now + frames)
        };
        if until < now + frames {
            self.note(Event::LateBlend);
        }
        if [now + frames, (now + frames).saturating_sub(1), begins].iter().any(|n| self.next_is_a_hair_away(ride, *n)) {
            // The blend can begin or end one frame earlier or later.
            self.open.push((now.saturating_sub(1), until + 2));
        }
        Some((shift, number, until, Some(start)))
    }

    /// The next lap, if it begins before output frame `by`: where it is, its number, and the start of the loop. It is the
    /// last one that has begun, and at least the one after the newest (rule 31).
    fn lap_before(&mut self, ride: &Ride, by: u64) -> Option<(i64, u64, i64)> {
        let on = self.on?;
        let now = self.frame;
        let next = (on.start + self.behind(&on, self.rest, ride.number + 1)) as f64;
        let [here, there] = [now, by - 1].map(|n| self.along(ride, n) + ride.base as f64);
        let exact = ride.exact && self.step() == 1.0;
        if there < next {
            return None;
        }
        self.doubt_if(!exact && (here - next).abs() < HAIR, "a lap begins exactly on an output frame");
        let mut number = ride.number + 1;
        while here >= (on.start + self.behind(&on, self.rest, number + 1)) as f64 {
            number += 1;
        }
        Some((ride.base - self.behind(&on, self.rest, number), number, on.start))
    }

    // Playing.

    /// Rules 4, 33, 42 and 77.
    fn go(&mut self, state: State) {
        let now = self.frame;
        let full = now + frames_in(START_MS, self.rate);
        let speed = self.wanted_speed();
        self.state = state;
        self.ended = None;
        self.rest = 0.0;
        self.jumps.clear();
        self.ride = Some(Ride {
            from: self.position,
            began: now,
            full,
            point: self.position,
            line: Line { at: full, from: speed, to: speed, over: 1.0, gone: 0.0 },
            nudged: 0.0,
            deck: 0,
            sound: 0,
            blend: None,
            before: None,
            base: 0,
            number: 0,
            counted: now,
            moved: self.moved_at == Some(now),
            resized: false,
            straight_to: 0,
            back: None,
            exact: speed == 1.0 && self.step() == 1.0,
        });
    }

    /// Rule 5: what plays begins to fall, and the deck stands at `position`.
    fn stop(&mut self, position: f64) {
        let now = self.frame;
        if self.ride.is_some_and(|ride| ride.sound != ride.deck) {
            // Presses at one frame count in their order, so the blend of a jump begins before the stop does (rule 72).
            self.follow();
        }
        if let Some(ride) = self.ride.filter(|ride| ride.began < now) {
            let until = now + frames_in(STOP_MS, self.rate);
            // Rule 85: it falls at the speed of now, and without a nudge in the 2 ms of a start. While that speed changes, two
            // right decks can be a little apart.
            let counts = if now < ride.full { 0.0 } else { 1.0 };
            let speeds = [now.saturating_sub(1), now, now + 1].map(|n| self.edge_speed(n) * counts);
            if speeds.iter().any(|speed| (speed - speeds[0]).abs() > 1e-7) {
                self.open.push((now, until));
            }
            let (track, moved) = (self.tracks.len() - 1, self.moved_at == Some(now));
            self.falls.push(Fall { track, ride, edge: speeds[1], at: now, until, stop: true, moved });
        }
        self.ride = None;
        self.ended = None;
        self.state = State::Paused;
        self.position = position;
        if self.has(Mistake::PauseEndsBend) {
            self.bend = 0.0;
        }
    }

    /// Rule 12, and rule 36: not in a loop.
    fn end(&mut self) {
        let (Some(ride), None) = (self.ride, self.on) else { return };
        let now = self.frame;
        let left = self.len() - self.place(&ride, now);
        self.doubt_if(left.abs() < HAIR && !ride.exact, "the end falls exactly on an output frame");
        if left > 0.0 {
            return;
        }
        if let Some(blend) = ride.blend.filter(|blend| blend.until > now) {
            self.note(Event::EndDuringBlend);
            // The place that sounded before still falls as in its blend.
            let track = self.tracks.len() - 1;
            self.falls.push(Fall { track, ride, edge: 0.0, at: now, until: blend.until, stop: false, moved: false });
        }
        if ride.sound != ride.deck || ride.back.is_some() || self.edge.moves(now) {
            self.open.push((now, now + 2 * frames_in(self.loop_blend, self.rate)));
        }
        self.ride = None;
        self.state = State::Paused;
        self.position = self.len();
        self.ended = Some((now, ride));
    }

    fn play(&mut self, heard: u64) {
        match self.state {
            State::Empty => {}
            // Rule 14.
            State::Previewing => {
                self.state = State::Playing;
                self.held = false;
            }
            State::Playing => {
                let place = self.heard_place(heard);
                let place = self.frame_of(place);
                let place = self.folded(place);
                self.stop(place);
            }
            State::Paused if self.at_end() => {
                // Rule 13.
                if let Some((end, ride)) = self.ended.filter(|ended| heard < ended.0 && !self.held) {
                    debug_assert!(heard < end);
                    let place = self.heard_in(&ride, heard);
                    self.position = self.frame_of(place);
                    self.ended = None;
                }
            }
            // Rule 16.
            State::Paused if self.held => {}
            State::Paused => self.go(State::Playing),
        }
    }

    /// Rule 34: every way to the cue point.
    fn way_to_cue(&mut self) -> f64 {
        if let Some(on) = self.on
            && self.cue + 1.0 >= on.next_start()
        {
            self.on = None;
            self.mark = None;
        }
        self.cue
    }

    /// Rules 15 to 20.
    fn cue_down(&mut self) {
        match self.state {
            State::Empty | State::Previewing => return,
            State::Playing => {
                let cue = self.way_to_cue();
                self.stop(cue);
            }
            State::Paused if self.at_end() => {
                self.position = self.way_to_cue();
                self.ended = None;
            }
            State::Paused if (self.position - self.cue).abs() < 0.5 => {
                self.go(State::Previewing);
                self.held = true;
                return;
            }
            State::Paused => {
                let beat = if self.quantize { self.quantized(self.position, None) } else { None };
                self.cue = whole(beat.unwrap_or(self.position)).min(self.last_frame());
                // Rule 34: inside a loop, the beat that ends it is its start.
                if let Some(on) =
                    self.on.filter(|on| on.start as f64 <= self.position && self.position < on.next_start())
                    && (beat.is_some() && self.cue + 1.0 >= on.next_start() || self.near_the_last_beat())
                {
                    self.cue = on.start as f64;
                }
                self.position = self.way_to_cue();
            }
        }
        self.held = false;
    }

    /// Rule 34: whether the nearest beat is one at the end of the track, up to one frame after it. Rule 18 doesn't count it.
    fn near_the_last_beat(&mut self) -> bool {
        let (Some((list, _)), true) = (self.beats(), self.quantize) else { return false };
        let mut last = list.places().iter().rev().copied().skip_while(|beat| *beat > self.len() + 1.0);
        let (Some(end), Some(before)) = (last.next(), last.next()) else { return false };
        let nearer = (self.position - before) - (end - self.position);
        self.doubt_if((HAIR..2.0 * SAME).contains(&nearer), "a cue point almost exactly between two beats");
        end > self.len() - SAME && nearer > SAME
    }

    fn cue_up(&mut self) {
        if self.held {
            self.held = false;
            let cue = self.way_to_cue();
            self.stop(cue);
        }
    }

    /// Rules 21 to 23, 39 and 83.
    fn load(&mut self, loaded: Loaded) {
        if self.ride.is_some() || self.held {
            self.deaf_until = self.frame;
        }
        if self.ride.is_some() {
            self.stop(0.0);
        }
        self.tracks.push(Some(loaded));
        (self.on, self.mark, self.ended, self.held) = (None, None, None, false);
        self.state = State::Paused;
        self.position = 0.0;
        self.cue = 0.0;
    }

    /// Rules 40 to 42 and 83: the speed goes to what the slider and the keys ask for.
    fn turn_speed(&mut self) {
        let (now, to) = (self.frame, self.wanted_speed());
        let over = frames_in(TEMPO_MS, self.rate) as f64;
        let Some(ride) = self.ride.as_mut().filter(|ride| now >= ride.full) else { return };
        if ride.line.moves(now) || ride.line.to != to {
            ride.line.turn(now, to, over);
            ride.exact = false;
        }
    }

    /// Rule 40: a press that moves the speed. Two of them at one output frame are one, the last, also with a stop or a start
    /// between them. So the sound that falls, or the start, has the last one too.
    fn move_speed(&mut self) {
        let (now, to) = (self.frame, self.wanted_speed());
        let over = frames_in(TEMPO_MS, self.rate) as f64;
        if self.moved_at == Some(now) {
            for fall in self.falls.iter_mut().filter(|fall| fall.moved && fall.at == now && now >= fall.ride.full) {
                fall.ride.line.turn(now, to, over);
                fall.ride.exact = false;
            }
            let normal = self.step() == 1.0;
            if let Some(ride) = self.ride.as_mut().filter(|ride| ride.moved && ride.began == now) {
                (ride.line.from, ride.line.to) = (to, to);
                ride.exact = to == 1.0 && normal;
            }
        }
        self.moved_at = Some(now);
        self.turn_speed();
    }

    fn take_effect(&mut self, stamped: Stamped) {
        let second = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.min(self.frame).max(self.frame.saturating_sub(second)).max(self.heard_from);
        match stamped.press {
            Press::Load(loaded) => self.load(loaded),
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = on,
            Press::KeyLock(on) => self.key_lock = on,
            Press::Tempo(to) if !to.is_nan() => {
                self.tempo = to.clamp(-TEMPO_MAX, TEMPO_MAX);
                self.move_speed();
            }
            Press::Bend(to) if !to.is_nan() => {
                self.bend = to.clamp(-BEND_MAX, BEND_MAX);
                match self.ride {
                    None => self.note(Event::BendPaused),
                    Some(ride) if self.frame < ride.full => self.note(Event::BendDuringStart),
                    Some(_) => self.note(Event::Bend),
                }
                self.move_speed();
            }
            Press::Tempo(_) | Press::Bend(_) => {}
            Press::Slip(_) => panic!("this reference deck has no slip"),
            Press::Beats(_) => panic!("this reference deck has no new beats"),
            // Rules 22, 39 and 94: the owner still heard the old track.
            _ if heard < self.deaf_until => {}
            Press::Play => self.play(heard),
            Press::CueDown => self.cue_down(),
            Press::LoopIn => self.loop_in(heard),
            Press::LoopOut => self.loop_out(heard),
            Press::LoopExit => self.loop_exit(heard),
            Press::LoopBeats(beats) => self.loop_beats(beats, heard),
            Press::LoopHalve => self.scale(0.5),
            Press::LoopDouble => self.scale(2.0),
            Press::Jump(beats) => self.jump(beats, heard),
        }
    }

    /// Rules 84 and 85: how much the edge changes the speed at output frame `n`.
    fn edge_speed(&self, n: u64) -> f64 {
        (self.edge.speed(n) * f64::from(self.rate)).clamp(-NUDGE_MAX, NUDGE_MAX)
    }

    /// The way of the edge from this output frame to the next one, in track frames.
    fn edge_way(&self) -> f64 {
        let (from, size) = if self.has(Mistake::NudgeOfTheBlock) { self.block } else { (self.frame, 1) };
        let way = (self.edge.heard(from + size as u64) - self.edge.heard(from)) / size as f64;
        let limit = if self.has(Mistake::LimitOnlyDelays) { f64::INFINITY } else { NUDGE_MAX / f64::from(self.rate) };
        way.clamp(-limit, limit) * self.file()
    }

    fn before_frame(&mut self) {
        // Rule 42: the last move that came during a start. It is older than the presses of this frame.
        if self.ride.is_some_and(|ride| self.frame == ride.full && ride.line.to != self.wanted_speed()) {
            self.turn_speed();
        }
        while self.waiting.front().is_some_and(|first| first.at <= self.frame) {
            if let Some(next) = self.waiting.pop_front() {
                self.take_effect(next);
            }
        }
        while self.nudges.front().is_some_and(|first| first.at <= self.frame) {
            if let Some(next) = self.nudges.pop_front() {
                self.edge.report(next);
            }
        }
        self.end();
        self.follow();
        self.end();
    }

    fn after_frame(&mut self) {
        let way = if self.edge.used() { self.edge_way() } else { 0.0 };
        if let Some(mut ride) = self.ride.filter(|ride| self.frame >= ride.full) {
            if way != 0.0 {
                self.note(Event::Nudged);
                if ride.blend.is_some() {
                    self.note(Event::NudgeDuringBlend);
                }
                if way.abs() >= NUDGE_MAX * self.step() * (1.0 - 1e-9) {
                    self.note(Event::NudgeLimited);
                }
                ride.nudged += way;
                ride.exact = false;
            }
            self.ride = Some(ride);
        } else if way != 0.0 {
            self.note(Event::NudgePaused);
            if self.has(Mistake::PausedNudgeKept) && self.ride.is_none() && self.position > 0.0 {
                self.position += way;
            }
        }
        self.frame += 1;
        self.falls.retain(|fall| fall.until > self.frame);
        self.end();
        self.next_place = self.foreseen();
    }

    /// A status is about the next output frame. When a blend ends there, a way back or a late lap that waited for it
    /// begins, and that changes the place. The presses of that frame still come before it, so nothing is kept of it.
    fn foreseen(&mut self) -> Option<f64> {
        self.ride.filter(|ride| ride.blend.is_some_and(|blend| blend.until == self.frame))?;
        Some(self.place_due())
    }

    // The sound.

    /// What a ride plays at output frame `n`, before the volume of its start and its stop. Rule 35: they multiply both.
    fn voices(&self, ride: &Ride, n: u64) -> [(i64, f64); 2] {
        match ride.blend.filter(|blend| n < blend.until) {
            Some(blend) => {
                let [old, new] = blend.volumes(n);
                [(blend.from, old), (blend.to, new)]
            }
            None => [(ride.sound, 1.0), (0, 0.0)],
        }
    }

    fn sound(&self) -> Frame {
        let n = self.frame;
        let mut sum = [0.0; 2];
        let mut add = |track: usize, ride: &Ride, more: f64, volume: f64| {
            let Some(Some(loaded)) = self.tracks.get(track) else { return };
            let rises = self.up.get((n - ride.began) as usize).map_or(1.0, |up| f64::from(*up));
            for (shift, share) in self.voices(ride, n) {
                if share * volume * rises != 0.0 {
                    let own = ride.from + ride.line.gone(n) * self.file_of(track) / f64::from(self.rate);
                    let frame = read(&loaded.track, own + ride.nudged + more + shift as f64);
                    for side in 0..2 {
                        sum[side] += frame[side] * share * volume * rises;
                    }
                }
            }
        };
        for fall in &self.falls {
            let k = (n - fall.at) as usize;
            let volume = if fall.stop { self.down.get(k).map_or(0.0, |down| 1.0 - f64::from(*down)) } else { 1.0 };
            let more = fall.edge * k as f64 * self.file_of(fall.track) / f64::from(self.rate);
            add(fall.track, &fall.ride, more, volume);
        }
        if let Some(ride) = self.ride {
            add(self.tracks.len() - 1, &ride, 0.0, 1.0);
        }
        sum.map(|side| side as f32)
    }

    fn file_of(&self, track: usize) -> f64 {
        self.tracks[track].as_ref().map_or(1.0, |loaded| f64::from(loaded.track.rate()))
    }

    /// How far another right deck may be from this one at the next output frame. 0 is bit for bit.
    pub fn tolerance(&self) -> f32 {
        let n = self.frame;
        let rides = self.falls.iter().map(|fall| (fall.track, &fall.ride));
        let rides = rides.chain(self.ride.iter().map(|ride| (self.tracks.len() - 1, ride)));
        let mut total = 0.0;
        let mut exact = self.falls.is_empty();
        for (track, ride) in rides {
            // How the sound is read at another rate has its own tests.
            if self.file_of(track) != f64::from(self.rate) {
                return f32::INFINITY;
            }
            total += if ride.exact { 2.0 * FADED } else { 2.0 * FILTERED };
            exact &= ride.exact && n >= ride.full && ride.blend.is_none_or(|blend| blend.until <= n);
        }
        match exact {
            true if self.edge.used() => NUDGED,
            true => 0.0,
            false => total,
        }
    }

    /// Whether the rules leave the sound of an output frame open. Ask after the last frame.
    pub fn is_open(&self, n: u64) -> bool {
        self.open.iter().any(|(from, until)| (*from..*until).contains(&n))
    }

    pub fn open_parts(&self) -> &[(u64, u64)] {
        &self.open
    }

    pub fn told(&self) -> Status {
        let place = self.ride.map_or(self.position, |ride| self.place(&ride, self.frame));
        let place = self.next_place.filter(|_| self.ride.is_some()).unwrap_or(place);
        let speed = self.ride.map_or(0.0, |ride| {
            let edge = if self.frame >= ride.full && self.edge.used() { self.edge_speed(self.frame) } else { 0.0 };
            ride.line.speed(self.frame) + edge
        });
        Status {
            frame: self.frame,
            state: self.state,
            track: self.tracks.len() as u64,
            // Rule 63: the position that the deck reports is cut to the track.
            position: place.clamp(0.0, self.len()),
            cue: self.cue as u64,
            quantize: self.quantize,
            tempo: self.tempo + if self.has(Mistake::BendShows) { self.bend } else { 0.0 },
            speed,
            hand: false,
            key_lock: self.key_lock,
            mark: self.mark.map(|mark| mark.start as u64),
            looping: self.on.map(|on| Loop { start: on.start as u64, length: on.length }),
            loop_beats: self.on.and_then(|on| on.beats),
            slip: false,
            ghost: None,
            missing: 0,
        }
    }

    /// Makes one output frame, and says how close another right deck must be.
    pub fn step_frame(&mut self) -> (Frame, f32) {
        self.before_frame();
        let made = (self.sound(), self.tolerance());
        let (place, lap) = match self.ride {
            Some(ride) if self.frame >= ride.full => (self.place_meant(&ride), self.lap_heard(&ride)),
            Some(ride) => (ride.point, self.lap_heard(&ride)),
            None => (self.position, 0),
        };
        self.places.push(place);
        self.laps.push(lap);
        self.after_frame();
        made
    }
}

/// A track at any place. A whole frame is the frame itself. Between two, a long filter: 64 frames on each side.
pub fn read(track: &Track, place: f64) -> [f64; 2] {
    let near = place.round();
    if (place - near).abs() < 1e-9 {
        let mut one = [SILENCE];
        track.read(near as i64, &mut one);
        return one[0].map(f64::from);
    }
    const HALF: usize = 64;
    let first = place.floor() as i64 - HALF as i64 + 1;
    let mut frames = [SILENCE; 2 * HALF];
    track.read(first, &mut frames);
    let sine = (PI * (place - place.floor())).sin();
    let (mut sum, mut weights) = ([0.0; 2], 0.0);
    // The window needs a cosine at equal steps, so each one comes from the one before it.
    let (step_sin, step_cos) = (PI / HALF as f64).sin_cos();
    let (mut turn_sin, mut turn_cos) = ((first as f64 - place) * PI / HALF as f64).sin_cos();
    for (i, frame) in frames.iter().enumerate() {
        let x = (first + i as i64) as f64 - place;
        let (c, twice) = (turn_cos, 2.0 * turn_cos * turn_cos - 1.0);
        let window = 0.35875 + 0.48829 * c + 0.14128 * twice + 0.01168 * c * (2.0 * twice - 1.0);
        (turn_sin, turn_cos) = (turn_sin * step_cos + turn_cos * step_sin, turn_cos * step_cos - turn_sin * step_sin);
        // The sine of each distance is the same, but for its sign.
        let sign = if (i + HALF).is_multiple_of(2) { 1.0 } else { -1.0 };
        let weight = sign * sine / (PI * x) * window;
        weights += weight;
        for side in 0..2 {
            sum[side] += weight * f64::from(frame[side]);
        }
    }
    sum.map(|side| side / weights)
}

impl Deck for Reference {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if self.waiting.len() >= ROOM {
            return Err(press);
        }
        // Rule 3.
        press.heard = press.heard.min(press.at);
        press.at = press.at.max(self.last_at);
        self.last_at = press.at;
        self.waiting.push_back(press);
        Ok(())
    }

    fn nudge(&mut self, mut nudge: Nudge) -> Result<(), Nudge> {
        if self.nudges.len() >= HAND_ROOM {
            return Err(nudge);
        }
        if nudge.gone.is_nan() {
            return Ok(());
        }
        nudge.at = nudge.at.max(self.last_nudge);
        self.last_nudge = nudge.at;
        self.nudges.push_back(nudge);
        Ok(())
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        assert!(!self.edge.used(), "this reference deck takes its wheel before the first report");
        self.wheel = wheel;
        self.edge.set(wheel, self.rate);
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.block = (self.frame, out.len().max(1));
        for slot in out {
            *slot = self.step_frame().0;
        }
    }

    fn status(&self) -> Status {
        self.told()
    }

    /// Rule 31.
    fn set_loop_blend(&mut self, ms: f64) {
        if !ms.is_nan() && !self.has(Mistake::BlendStays) {
            self.loop_blend = ms.clamp(LOOP_SHORT_MS, LOOP_LONG_MS);
        }
    }

    /// Rule 23.
    fn take_back(&mut self) -> Option<Loaded> {
        let old = self.tracks.len().saturating_sub(1);
        let oldest = self.tracks.iter().take(old).position(Option::is_some)?;
        let sounds = self.falls.iter().any(|fall| fall.track == oldest);
        if sounds { None } else { self.tracks[oldest].take() }
    }

    /// Rules 26 and 38.
    fn set_rate(&mut self, rate: u32) {
        self.doubt_if(self.edge.used() || !self.nudges.is_empty(), "another card during a turn of the edge");
        while let Some(next) = self.waiting.pop_front() {
            self.take_effect(next);
        }
        self.last_at = self.last_at.min(self.frame);
        // Rule 38: when a way back still waits, from where it leads.
        let place = self.ride.map_or(self.position, |ride| match ride.back {
            Some((shift, _)) if self.frame >= ride.full => self.along(&ride, self.frame) + shift as f64,
            _ => self.place_now(),
        });
        let state = self.state;
        self.falls.clear();
        self.rate = rate;
        self.up = rise(frames_in(START_MS, rate) as usize);
        self.down = rise(frames_in(STOP_MS, rate) as usize);
        self.edge.set(self.wheel, rate);
        self.heard_from = self.frame;
        self.next_place = None;
        if self.ride.is_some() {
            let place = self.frame_of(place);
            self.position = self.folded(place);
            self.go(state);
        }
    }
}
