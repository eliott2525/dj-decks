use super::path::{Path, REST_MS};
use deck_bench::run::{Block, Recording, Script};
use deck_core::{
    BEATS_MAX, BEATS_MIN, BEND_MAX, Beats, Frame, GONE_MAX, HEARD_MAX, Hand, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop,
    NUDGE_MAX, Nudge, Press, RELEASE_MS, SILENCE, START_MS, STOP_MS, Stamped, State, Status, TEMPO_MAX, TEMPO_MS,
    TOUCH_MS, Track, Wheel, blend_at, frames_in, hand_volume, rise, soft,
};
use std::cell::Cell;
use std::f64::consts::PI;

/// Two places this close are the same place.
const SAME: f64 = 1e-3;
/// A place this close to a border is on it. Calculating with fractions is never exact.
const HAIR: f64 = 1e-6;
/// A change of the speed that is only a rounding.
const TINY: f64 = 1e-12;
/// The shortest loop, in seconds (rules 28 and 76).
const SHORTEST: f64 = 0.010;

/// One mistake put in on purpose, to test the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mistake {
    /// The ghost keeps the speed that the deck had at the first action (rule 88).
    KeepsSpeed,
    /// A second action inside the first one begins a new ghost (rule 88).
    NewGhost,
    /// After a hand the deck takes 10 ms to get back to its speed (rule 91).
    SlowReturn,
    /// The ghost waits during a pause (rule 88).
    WaitsInPause,
    /// The ghost misses a nudge that comes in a pause or under a hand (rule 88).
    MissesNudges,
    /// Exit returns while a hand is on (rule 90).
    ExitUnderHand,
    /// The ghost runs out of a loop that was on before (rule 89).
    LeavesOldLoop,
    /// The return cuts to the ghost without a blend (rules 72 and 90).
    HardCut,
    /// Play starts from the place of the pause (rule 90).
    PlayFromPause,
    /// The start after a pause begins at the ghost of `at`, so everything is 2 ms late from there on (rule 90).
    StartsLate,
    /// A loop that the hand has left ends at the return (rule 91).
    LoopEndsAtReturn,
    /// Cue keeps the ghost (rule 93).
    CueKeepsGhost,
    /// Slip off jumps to the ghost (rule 93).
    OffReturns,
    /// A new track leaves slip on (rule 87).
    LoadKeepsSlip,
    /// A press just after a return counts from the place before it (rule 73).
    ForgetsReturn,
    /// A beat jump leaves the ghost where it is (rule 89).
    JumpLeavesGhost,
    /// A beat jump moves the ghost by the distance of the deck, not by its own beats (rule 89).
    GhostJumpsLikeDeck,
    /// The hand and Play return to the ghost minus whole laps, whatever the sizes of the loop were (rule 89).
    LoopFromGhost,
    /// A return just before the next lap plays the lap that ends, and then blends once more (rule 72).
    TwoBlends,
    /// Loop out ends on a beat of the list, also when the start isn't on one (rule 28).
    EndsOnBeat,
    /// Loop out cuts the loop at the end of the track, and doesn't take fewer beats (rule 28).
    CutsAtTheEnd,
    /// A deck stops at the end of the track, also when its loop ends a part of a frame later (rules 28 and 36).
    StopsInTheLastFrame,
    /// A sound that falls loses the nudge (rule 85).
    FallsWithoutNudge,
    /// Exit at the very frame of Play blends, and doesn't simply start at the ghost (rule 72).
    BlendsAtTheStart,
    /// After a hand that still moves, the whole own speed comes back in the time of a still one (rule 59).
    ReturnsInOnePart,
    /// The second part comes back from the release on, and not `gap` later (rule 59).
    SecondPartTooEarly,
    /// Only a hand that goes forwards has a second part (rule 59).
    OnlyForwards,
    /// The second part can be more than the whole own speed (rule 59).
    MoreThanAll,
    /// A touch leaves the second part alone, so it comes under the hand (rule 59).
    TouchForgetsSecondPart,
    /// The ghost begins without the second part of the release that is going on (rule 88).
    GhostForgetsSecondPart,
    /// A move of the tempo waits for the first part only (rule 65).
    TempoAfterFirstPart,
    /// The return after a hand that still moves has two parts too (rule 91).
    SlipReturnsInTwoParts,
}

impl Mistake {
    pub const ALL: [Mistake; 32] = [
        Mistake::KeepsSpeed,
        Mistake::NewGhost,
        Mistake::SlowReturn,
        Mistake::WaitsInPause,
        Mistake::MissesNudges,
        Mistake::ExitUnderHand,
        Mistake::LeavesOldLoop,
        Mistake::HardCut,
        Mistake::PlayFromPause,
        Mistake::StartsLate,
        Mistake::LoopEndsAtReturn,
        Mistake::CueKeepsGhost,
        Mistake::OffReturns,
        Mistake::LoadKeepsSlip,
        Mistake::ForgetsReturn,
        Mistake::JumpLeavesGhost,
        Mistake::GhostJumpsLikeDeck,
        Mistake::LoopFromGhost,
        Mistake::TwoBlends,
        Mistake::EndsOnBeat,
        Mistake::CutsAtTheEnd,
        Mistake::StopsInTheLastFrame,
        Mistake::FallsWithoutNudge,
        Mistake::BlendsAtTheStart,
        Mistake::ReturnsInOnePart,
        Mistake::SecondPartTooEarly,
        Mistake::OnlyForwards,
        Mistake::MoreThanAll,
        Mistake::TouchForgetsSecondPart,
        Mistake::GhostForgetsSecondPart,
        Mistake::TempoAfterFirstPart,
        Mistake::SlipReturnsInTwoParts,
    ];

    /// The mistakes that change only the sound, and no status.
    pub const ONLY_HEARD: [Mistake; 3] = [Mistake::HardCut, Mistake::TwoBlends, Mistake::FallsWithoutNudge];
}

/// The interesting places that a script came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reached {
    LoopFirst,
    HandFirst,
    PauseFirst,
    LoopUnderSlipHand,
    LoopInSlipPause,
    HandInSlipLoop,
    HandInSlipPause,
    PauseInSlipLoop,
    PauseUnderSlipHand,
    PlayUnderSlipHand,
    ActionInOldLoop,
    ActionInStart,
    ActionInTempoMove,
    ActionInGlide,
    HandReturns,
    HandReturnsIntoLoop,
    ExitReturns,
    PlayReturns,
    PlayReturnsIntoLoop,
    ReleaseWhilePaused,
    ExitUnderSlipHand,
    ExitInSlipPause,
    OldLoopExitWithGhost,
    OldLoopSizeWithGhost,
    SlipLoopSize,
    JumpWithGhost,
    TempoWithGhost,
    NudgeWithGhost,
    ReturnInBlend,
    ReturnPastEnd,
    GhostPastEnd,
    CueWithGhost,
    LoadWithGhost,
    OffWithGhost,
    /// The next four are about Loop out with quantize on, on a deck with slip on.
    OutOffTheBeat,
    OutWithFewerBeats,
    OutWithoutRoom,
    HalvedOffTheBeat,
    CueOnTheEndOfTheLoop,
    /// The next six are about the two parts of a release, after a hand that still moves (rule 59).
    ReleaseOfSlowHand,
    ReleaseOfFastHand,
    ReleaseBackwards,
    TouchInSecondPart,
    ActionInSecondPart,
    TempoInSecondPart,
}

impl Reached {
    pub const ALL: [Reached; 45] = [
        Reached::LoopFirst,
        Reached::HandFirst,
        Reached::PauseFirst,
        Reached::LoopUnderSlipHand,
        Reached::LoopInSlipPause,
        Reached::HandInSlipLoop,
        Reached::HandInSlipPause,
        Reached::PauseInSlipLoop,
        Reached::PauseUnderSlipHand,
        Reached::PlayUnderSlipHand,
        Reached::ActionInOldLoop,
        Reached::ActionInStart,
        Reached::ActionInTempoMove,
        Reached::ActionInGlide,
        Reached::HandReturns,
        Reached::HandReturnsIntoLoop,
        Reached::ExitReturns,
        Reached::PlayReturns,
        Reached::PlayReturnsIntoLoop,
        Reached::ReleaseWhilePaused,
        Reached::ExitUnderSlipHand,
        Reached::ExitInSlipPause,
        Reached::OldLoopExitWithGhost,
        Reached::OldLoopSizeWithGhost,
        Reached::SlipLoopSize,
        Reached::JumpWithGhost,
        Reached::TempoWithGhost,
        Reached::NudgeWithGhost,
        Reached::ReturnInBlend,
        Reached::ReturnPastEnd,
        Reached::GhostPastEnd,
        Reached::CueWithGhost,
        Reached::LoadWithGhost,
        Reached::OffWithGhost,
        Reached::OutOffTheBeat,
        Reached::OutWithFewerBeats,
        Reached::OutWithoutRoom,
        Reached::HalvedOffTheBeat,
        Reached::CueOnTheEndOfTheLoop,
        Reached::ReleaseOfSlowHand,
        Reached::ReleaseOfFastHand,
        Reached::ReleaseBackwards,
        Reached::TouchInSecondPart,
        Reached::ActionInSecondPart,
        Reached::TempoInSecondPart,
    ];
}

/// The speed of a deck without a hand: a straight line from one speed to another (rule 41).
#[derive(Debug, Clone, Copy)]
struct Ramp {
    at: u64,
    from: f64,
    to: f64,
    over: u64,
}

impl Ramp {
    fn steady(speed: f64) -> Ramp {
        Ramp { at: 0, from: speed, to: speed, over: 1 }
    }

    fn moves(&self, n: u64) -> bool {
        self.from != self.to && n < self.at + self.over
    }

    fn speed(&self, n: u64) -> f64 {
        if n >= self.at + self.over {
            return self.to;
        }
        self.from + (self.to - self.from) * (n - self.at) as f64 / self.over as f64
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
    fn speed(&self, n: u64) -> f64 {
        self.change * soft(n.saturating_sub(self.at) as f64 / self.over as f64)
    }

    /// The surface under `soft`: `10 x³ - 15 x⁴ + 6 x⁵` gives `2.5 x⁴ - 3 x⁵ + x⁶`, and from 1 on a straight line.
    fn gone(&self, n: u64) -> f64 {
        let x = (n - self.at) as f64 / self.over as f64;
        let inside = x.min(1.0);
        self.change * self.over as f64 * (inside.powi(4) * (2.5 + inside * (inside - 3.0)) + (x - inside))
    }
}

/// The part of the deck's own speed that comes back while the hand's speed goes (rule 59): `change` along `core::soft`, from
/// `at` on for `over` frames, both with their fraction.
#[derive(Debug, Clone, Copy)]
struct Second {
    at: f64,
    change: f64,
    over: f64,
    /// Another touch came at this frame, and takes this many to multiply it down to 0.
    touched: Option<(u64, u64)>,
}

impl Second {
    fn speed_at(&self, time: f64) -> f64 {
        let since = time - self.at;
        let there = match since {
            _ if since < 0.0 => 0.0,
            _ if since >= self.over => 1.0,
            _ => soft(since / self.over),
        };
        let left =
            self.touched.map_or(1.0, |(at, over)| 1.0 - soft(((time - at as f64) / over as f64).clamp(0.0, 1.0)));
        self.change * there * left
    }

    fn speed(&self, n: u64) -> f64 {
        self.speed_at(n as f64)
    }

    /// The surface under the speed. Between two corners it is a curve of at most the tenth degree, and six points give that
    /// exactly (Gauss and Legendre).
    fn gone(&self, n: u64) -> f64 {
        const POINTS: [(f64, f64); 3] = [
            (0.238_619_186_083_196_9, 0.467_913_934_572_691),
            (0.661_209_386_466_264_5, 0.360_761_573_048_138_6),
            (0.932_469_514_203_152, 0.171_324_492_379_170_35),
        ];
        let now = n as f64;
        let touch = self.touched.map_or([now; 2], |(at, over)| [at as f64, (at + over) as f64]);
        let mut corners =
            [self.at, self.at + self.over, touch[0], touch[1], now].map(|time| time.max(self.at).min(now));
        corners.sort_unstable_by(f64::total_cmp);
        let piece = |two: &[f64]| {
            let (middle, half) = ((two[0] + two[1]) / 2.0, (two[1] - two[0]) / 2.0);
            let both = |away: f64| self.speed_at(middle - away * half) + self.speed_at(middle + away * half);
            half * POINTS.iter().map(|(away, share)| share * both(*away)).sum::<f64>()
        };
        if now <= self.at { 0.0 } else { corners.windows(2).filter(|two| two[0] < two[1]).map(piece).sum() }
    }

    fn is_over(&self, n: u64) -> bool {
        self.touched.map_or(n as f64 >= self.at + self.over, |(at, over)| n >= at + over)
    }
}

/// A hand on the wheel, or a movement that the track still follows after the release.
#[derive(Debug, Clone)]
struct Held {
    path: Path,
    released: bool,
}

/// A place that moves: the deck itself, the ghost, or a sound that is left behind.
#[derive(Debug, Clone)]
pub struct Runner {
    /// The track frame that belongs to the next output frame. It can be outside the track.
    pub place: f64,
    ramp: Ramp,
    changes: Vec<Change>,
    /// What comes back later, after a hand that still moved (rule 59).
    seconds: Vec<Second>,
    /// The speed that it goes to by itself.
    goal: f64,
    hand: Option<Held>,
    /// The output frame at which its last start is over (rule 42).
    full: u64,
    /// Rules 30 and 77.
    lap: u64,
    rest: f64,
    /// Rule 85: the speed of the edge that a falling sound keeps.
    nudge: f64,
}

impl Runner {
    fn still(place: f64) -> Runner {
        let ramp = Ramp::steady(0.0);
        Runner {
            place,
            ramp,
            changes: Vec::new(),
            seconds: Vec::new(),
            goal: 0.0,
            hand: None,
            full: 0,
            lap: 0,
            rest: 0.0,
            nudge: 0.0,
        }
    }

    /// Rule 4: it is at `from` when the start is over.
    fn starting(from: f64, speed: f64, now: u64, rise: u64, step: f64) -> Runner {
        let place = from - rise as f64 * speed * step;
        Runner { ramp: Ramp::steady(speed), goal: speed, full: now + rise, ..Runner::still(place) }
    }

    /// The speed at output frame `n`. 1 is normal speed.
    fn speed(&self, n: u64, rate: u32) -> f64 {
        let own = self.ramp.speed(n) + self.changes.iter().map(|change| change.speed(n)).sum::<f64>();
        let own = own + self.seconds.iter().map(|second| second.speed(n)).sum::<f64>();
        own + self.nudge + self.hand.as_ref().map_or(0.0, |hand| hand.path.speed(n) * f64::from(rate))
    }

    /// How far it goes from output frame `n` to the next one, in output frames at normal speed.
    fn gains(&self, n: u64, rate: u32) -> f64 {
        // A speed that goes in a straight line has its average in the middle.
        let line = (self.ramp.speed(n) + self.ramp.speed(n + 1)) / 2.0;
        let changes: f64 = self.changes.iter().map(|change| change.gone(n + 1) - change.gone(n)).sum();
        let seconds: f64 = self.seconds.iter().map(|second| second.gone(n + 1) - second.gone(n)).sum();
        // Rules 57 and 58.
        let hand = self.hand.as_ref().map_or(0.0, |hand| hand.path.heard(n + 1) - hand.path.heard(n));
        line + changes + seconds + self.nudge + hand * f64::from(rate)
    }

    /// Rule 59: its own speed goes to `goal` along the curve. What hasn't finished goes on.
    fn change_to(&mut self, goal: f64, now: u64, over: u64) {
        // The speed reached by a move of the tempo counts, and the rest of the move waits.
        self.ramp = Ramp::steady(self.ramp.speed(now));
        let going_to = self.ramp.to + self.changes.iter().map(|change| change.change).sum::<f64>();
        let change = goal - going_to;
        self.goal = goal;
        // Rule 65: a touch and its release at one frame take each other away. And a release on a paused deck changes nothing.
        let cancels = |last: &mut Change| last.at == now && (last.change + change).abs() < TINY;
        if change.abs() >= TINY && self.changes.pop_if(cancels).is_none() {
            self.changes.push(Change { at: now, change, over });
        }
    }

    /// Whether no touch and no release goes on.
    fn is_steady(&self) -> bool {
        self.changes.is_empty() && self.seconds.is_empty()
    }

    /// Rule 59: the hand lets go at `now`. Gives the speed that it still has at `now + gap`, backwards below 0, and from when
    /// on and for how long that speed goes.
    fn hand_that_goes(&self, now: u64, rate: u32) -> (f64, f64, f64) {
        self.hand.as_ref().map_or((0.0, now as f64, 0.0), |held| {
            let (speed, over) = held.path.speed_let_go(now);
            (speed * f64::from(rate), now as f64 + held.path.gap, over)
        })
    }

    /// Rule 59: the deck's own speed comes back to `goal` in two parts. `part` of it comes while the hand's speed goes: from
    /// `at` on, for `slow` frames.
    fn come_back(&mut self, goal: f64, now: u64, over: u64, part: f64, (at, slow): (f64, f64)) {
        self.change_to((1.0 - part) * goal, now, over);
        self.goal = goal;
        if part > 0.0 {
            self.seconds.push(Second { at, change: part * goal, over: slow, touched: None });
        }
    }

    /// Whether a second part is there, or still comes.
    fn has_second(&self) -> bool {
        self.seconds.iter().any(|second| second.touched.is_none())
    }

    /// Rule 59: a touch multiplies down what is there of a second part, and what still comes of it. One that an earlier touch
    /// already takes away goes on as it was.
    fn touch_seconds(&mut self, now: u64, over: u64) {
        for second in self.seconds.iter_mut().filter(|second| second.touched.is_none()) {
            second.touched = Some((now, over));
        }
    }

    /// When every touch and both parts of every release are over, the speed is steady (rule 59).
    fn tidy(&mut self, now: u64) {
        let over = self.changes.iter().all(|change| now >= change.at + change.over)
            && self.seconds.iter().all(|second| second.is_over(now));
        if over && !self.is_steady() {
            self.changes.clear();
            self.seconds.clear();
            self.ramp = Ramp::steady(self.goal);
        }
    }

    /// Rules 42 and 65: whether a move of the tempo counts now.
    fn is_free(&self, now: u64) -> bool {
        now >= self.full && self.is_steady() && self.hand.as_ref().is_none_or(|hand| hand.released)
    }

    /// Rule 85.
    fn takes_nudges(&self, now: u64) -> bool {
        now >= self.full && self.hand.is_none()
    }

    /// Rules 46 and 86: on the line known now, in how many output frames does it come to `end`? `None` if that is more than
    /// `most`. The edge of the wheel counts as if it went on at the speed `edge`.
    fn frames_to(&self, end: f64, edge: f64, now: u64, rate: u32, step: f64, most: u64) -> Option<u64> {
        let ramp = &self.ramp;
        let changes = self.changes.iter().map(|change| change.change.abs()).sum::<f64>()
            + self.seconds.iter().map(|second| second.change.abs()).sum::<f64>();
        let fastest = ramp.from.max(ramp.to) + changes + edge.abs();
        let mut place = self.place;
        if place + (most + 1) as f64 * fastest * step < end - 1.0 {
            // Even at its fastest it doesn't come there in time. This saves nearly all of the counting.
            return None;
        }
        let mut left = 0;
        while left <= most && place < end - HAIR {
            place += (self.gains(now + left, rate) + edge) * step;
            left += 1;
        }
        (left <= most).then_some(left)
    }

    fn inside(&self) -> Inside {
        Inside { place: self.place, lap: self.lap, rest: self.rest }
    }

    fn put(&mut self, at: Inside) {
        (self.place, self.lap, self.rest) = (at.place, at.lap, at.rest);
    }

    fn under_hand(&self) -> bool {
        self.hand.as_ref().is_some_and(|hand| !hand.released)
    }
}

#[derive(Debug, Clone)]
struct Looping {
    /// The place where it begins, with its fraction (rule 74).
    exact: f64,
    start: u64,
    length: f64,
    beats: Option<f64>,
    /// The place in the loop (rule 89), if it was turned on in slip.
    second: Option<Inside>,
    /// A lap was exactly between two frames, and the last digit decides which one it is.
    unclear: Cell<bool>,
}

/// A place that goes round a loop, and rules 30 and 77 for it.
#[derive(Debug, Clone, Copy)]
struct Inside {
    place: f64,
    lap: u64,
    rest: f64,
}

impl Looping {
    /// `O(k)` of rule 77.
    fn behind(&self, lap: u64, rest: f64) -> f64 {
        let exact = lap as f64 * self.length + rest;
        let sure = simple(self.length) && simple(rest);
        self.unclear.set(self.unclear.get() || !sure && ((exact - exact.floor()) - 0.5).abs() < HAIR);
        whole(exact)
    }

    /// How far the next lap of a runner is behind the one it is in.
    fn next(&self, at: &Inside) -> f64 {
        self.behind(at.lap + 1, at.rest) - self.behind(at.lap, at.rest)
    }

    /// Goes to the next lap if it is time.
    fn turn(&self, at: &mut Inside) -> bool {
        let next = self.next(at);
        let due = at.place >= self.start as f64 + next - HAIR;
        if due {
            at.place -= next;
            at.lap += 1;
        }
        due
    }

    /// Rules 76 and 77: only the laps count from 0 again, now with the length of `new`. What was left of them stays.
    fn resized(&self, new: &Looping, at: Inside) -> Inside {
        let rest = at.rest + at.lap as f64 * self.length - self.behind(at.lap, at.rest);
        let (place, lap) = new.folded(at.place, rest);
        Inside { place, lap: 0, rest: rest + lap as f64 * new.length - new.behind(lap, rest) }
    }

    /// The first track frame that belongs to the next lap, for a deck that begins to count.
    fn end(&self) -> f64 {
        self.start as f64 + self.behind(1, 0.0)
    }

    /// Rules 33, 76 and 89: a place at the end or after it goes back by whole laps. Gives the number of the lap too.
    fn folded(&self, place: f64, rest: f64) -> (f64, u64) {
        let mut lap = 0;
        while place - self.behind(lap + 1, rest) >= self.start as f64 - HAIR {
            lap += 1;
        }
        (place - self.behind(lap, rest), lap)
    }
}

#[derive(Debug, Clone, Copy)]
struct Mark {
    exact: f64,
    start: u64,
}

/// One place that sounds. Without a runner of its own it moves together with the deck.
#[derive(Debug, Clone)]
struct Line {
    place: f64,
    own: Option<Box<Runner>>,
}

/// What sounds: one line, or two that blend.
#[derive(Debug, Clone)]
struct Voice {
    line: Line,
    /// The line that comes, when it began, and how long the blend lasts.
    blend: Option<(Line, u64, u64)>,
    /// Since when it rises (rule 4).
    rise_at: Option<u64>,
}

/// A sound that ends.
#[derive(Debug, Clone)]
struct Fall {
    voice: Voice,
    track: usize,
    at: u64,
    /// Rule 92: it falls as in a blend of this many frames.
    blend: Option<u64>,
    /// Rule 68: its volume at the start of the fall, and how fast that was changing.
    loud: f64,
    change: f64,
}

#[derive(Debug, Clone)]
pub struct SlipDeck {
    rate: u32,
    frame: u64,
    tracks: Vec<Loaded>,
    state: State,
    deck: Runner,
    ghost: Option<Runner>,
    slip: bool,
    looping: Option<Looping>,
    mark: Option<Mark>,
    voice: Option<Voice>,
    falls: Vec<Fall>,
    /// The blend that is going on, or the line that it left, is already the next lap (rule 31).
    led: bool,
    /// The sound is behind because a lap began that could not be led in.
    late_lap: bool,
    cue: u64,
    quantize: bool,
    key_lock: bool,
    tempo: f64,
    bend: f64,
    held: bool,
    /// Rules 10 and 11: the starting point, and when it sounds.
    from: f64,
    full: u64,
    /// Rule 73: a press that heard a moment before this one finds the starting point.
    found: u64,
    /// The beat jumps since the 2 ms of that start: `heard`, and how far.
    jumps: Vec<(u64, f64)>,
    /// The `heard` of an Exit that returned since that start.
    returned: Option<u64>,
    /// A new size came in the 2 ms of a start that rises in the next lap. Rule 76 doesn't say in which lap that leaves the
    /// starting point.
    lap_of_start_is_open: bool,
    /// The last touch came in a start, in the blend of a lap or in a move of the tempo.
    touched_in_a_change: bool,
    /// When the track ended by itself (rule 13).
    ended: Option<u64>,
    deaf_until: u64,
    touch: u64,
    over: bool,
    before: f64,
    touched_at: u64,
    last_report: (f64, f64),
    wheel: Wheel,
    edge: Path,
    /// The place at each output frame so far, and the place where the deck would have been without the action.
    places: Vec<f64>,
    ghosts: Vec<f64>,
    /// Until this output frame, the rules leave open which lap the position is in.
    loose_until: u64,
    /// The same for the ghost.
    ghost_loose_until: u64,
    /// Rule 31: how long the blend of a loop lasts, in milliseconds (`Deck::set_loop_blend`).
    pub loop_blend: f64,
    /// When the deck last came to another lap.
    turned: Option<u64>,
    /// When the tempo or the bend last moved, and whether that was before a start at the same frame (rule 40).
    moved: Option<u64>,
    moved_before_start: bool,
    /// For each status of the recording: whether the position is open, and whether the ghost is.
    pub open: Vec<(bool, bool)>,
    /// Why this script can't tell a right deck from a wrong one, if it can't.
    pub unsure: Option<&'static str>,
    /// Makes no sound, only the statuses. That is much faster.
    pub quiet: bool,
    /// From this output frame on, the edge of the wheel is at rest.
    edge_rests: u64,
    reached: Vec<Reached>,
    up: Box<[f32]>,
    down: Box<[f32]>,
    mistake: Option<Mistake>,
}

/// Rule 10: the later one when it is exactly between two.
fn whole(place: f64) -> f64 {
    (place + 0.5).floor()
}

/// Whether a number is exact in the computer, so that no last digit can be wrong.
fn simple(number: f64) -> bool {
    (number * 1024.0).fract() == 0.0
}

/// A track between two of its frames. A whole frame comes out bit for bit.
fn read(track: &Track, place: f64) -> [f64; 2] {
    let near = place.round();
    if (place - near).abs() < HAIR {
        let mut one = [SILENCE];
        track.read(near as i64, &mut one);
        return one[0].map(f64::from);
    }
    const HALF: usize = 20;
    let first = place.floor() - (HALF - 1) as f64;
    let mut frames = [SILENCE; 2 * HALF];
    track.read(first as i64, &mut frames);
    let (mut sum, mut weights) = ([0.0; 2], 0.0);
    // From one frame to the next, the sine only changes its sign.
    let mut sine = (PI * (first - place)).sin();
    for (i, frame) in frames.iter().enumerate() {
        let far = first + i as f64 - place;
        let one = (PI * far / HALF as f64).cos();
        // The cosines of two and three times the angle.
        let (two, three) = (2.0 * one * one - 1.0, (4.0 * one * one - 3.0) * one);
        let window = 0.35875 + 0.48829 * one + 0.14128 * two + 0.01168 * three;
        let weight = sine / (PI * far) * window;
        sine = -sine;
        sum[0] += weight * f64::from(frame[0]);
        sum[1] += weight * f64::from(frame[1]);
        weights += weight;
    }
    sum.map(|side| side / weights)
}

impl SlipDeck {
    pub fn new(rate: u32, mistake: Option<Mistake>) -> SlipDeck {
        SlipDeck {
            rate,
            frame: 0,
            tracks: Vec::new(),
            state: State::Empty,
            deck: Runner::still(0.0),
            ghost: None,
            slip: false,
            looping: None,
            mark: None,
            voice: None,
            falls: Vec::new(),
            led: false,
            late_lap: false,
            cue: 0,
            quantize: false,
            key_lock: false,
            tempo: 0.0,
            bend: 0.0,
            held: false,
            from: 0.0,
            full: 0,
            found: 0,
            jumps: Vec::new(),
            returned: None,
            lap_of_start_is_open: false,
            touched_in_a_change: false,
            ended: None,
            deaf_until: 0,
            touch: 0,
            over: true,
            before: 0.0,
            touched_at: 0,
            last_report: (f64::NEG_INFINITY, 0.0),
            wheel: Wheel::TRACKPAD,
            edge: Path::new(0.0, 0.0, 1),
            places: Vec::new(),
            ghosts: Vec::new(),
            loose_until: 0,
            ghost_loose_until: 0,
            loop_blend: LOOP_MS,
            turned: None,
            moved: None,
            moved_before_start: false,
            open: Vec::new(),
            unsure: None,
            quiet: false,
            edge_rests: 0,
            reached: Vec::new(),
            up: rise(frames_in(START_MS, rate) as usize),
            down: rise(frames_in(STOP_MS, rate) as usize),
            mistake,
        }
    }

    /// Plays a whole script, and keeps the status before each output frame but the first.
    pub fn play(&mut self, script: &Script) -> Recording {
        self.wheel = script.wheel.unwrap_or(Wheel::TRACKPAD);
        self.edge = self.path_of_wheel();
        let mut recording = Recording::default();
        let (mut presses, mut hands, mut nudges) = (0, 0, 0);
        let mut last_at = 0;
        while self.frame < script.frames {
            let now = self.frame;
            for (_, rate) in script.rates.iter().filter(|(at, _)| *at == now) {
                self.set_rate(*rate);
            }
            while let Some(press) = script.presses.get(presses)
                && press.at.max(last_at) <= now
            {
                last_at = last_at.max(press.at);
                self.take_press(press);
                presses += 1;
            }
            while let Some(hand) = script.hands.get(hands)
                && hand.at <= now
            {
                self.take_hand(*hand);
                hands += 1;
            }
            while let Some(nudge) = script.nudges.get(nudges)
                && nudge.at <= now
            {
                self.take_nudge(*nudge);
                nudges += 1;
            }
            recording.sound.push(self.step());
            self.open.push((self.frame < self.loose_until, self.frame < self.ghost_loose_until));
            recording.blocks.push(Block { from: now, frames: 1, nanos: 0, status: self.status() });
        }
        recording
    }

    pub fn reached(&self) -> &[Reached] {
        &self.reached
    }

    fn note(&mut self, reached: Reached) {
        if !self.reached.contains(&reached) {
            self.reached.push(reached);
        }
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

    fn loose_for(&mut self, frames: u64) {
        self.loose_until = self.loose_until.max(self.frame + frames);
    }

    fn file(&self) -> f64 {
        self.tracks.last().map_or(1.0, |loaded| f64::from(loaded.track.rate()))
    }

    /// Track frames for each output frame at normal speed.
    fn per_frame(&self) -> f64 {
        self.file() / f64::from(self.rate)
    }

    fn len(&self) -> f64 {
        self.tracks.last().and_then(|loaded| loaded.track.len()).map_or(0.0, |len| len as f64)
    }

    fn beats(&self) -> Option<(&Beats, Option<u64>)> {
        self.tracks.last().map(|loaded| (&*loaded.beats, loaded.track.len()))
    }

    fn plays(&self) -> bool {
        matches!(self.state, State::Playing | State::Previewing)
    }

    /// Rule 83.
    fn wanted(&self) -> f64 {
        1.0 + self.tempo + self.bend
    }

    fn path_of_wheel(&self) -> Path {
        let frames = |ms: f64| ms * f64::from(self.rate) / 1000.0;
        let mut path = Path::new(frames(self.wheel.gap), frames(self.wheel.smooth), 16);
        path.rest = path.smooth.max(frames(REST_MS));
        path
    }

    /// Rule 87: an action begins. The first one leaves the ghost.
    fn act(&mut self, first: Reached) {
        let counts = self.slip && self.state == State::Playing && !self.deck.under_hand();
        if self.ghost.is_none() && counts {
            self.note(first);
            if self.looping.is_some() {
                self.note(Reached::ActionInOldLoop);
            }
            if self.frame < self.deck.full {
                self.note(Reached::ActionInStart);
                self.ghost_loose_until = self.deck.full;
            }
            if self.deck.ramp.moves(self.frame) {
                self.note(Reached::ActionInTempoMove);
            }
            if self.deck.hand.is_some() {
                self.note(Reached::ActionInGlide);
            }
            // Rule 88. What the deck was about to do goes on in the ghost.
            self.ghost = Some(self.deck.clone());
            if self.deck.has_second() {
                self.note(Reached::ActionInSecondPart);
            }
            if let Some(ghost) = self.ghost.as_mut().filter(|_| self.mistake == Some(Mistake::GhostForgetsSecondPart)) {
                ghost.seconds.clear();
            }
        } else if self.ghost.is_some() && self.has(Mistake::NewGhost) {
            self.ghost = Some(Runner { hand: None, ..self.deck.clone() });
        }
    }

    /// Rules 89 and 90: where the deck returns to, as a runner that goes on from there.
    fn returning(&self) -> Option<Runner> {
        let mut runner = self.ghost.clone()?;
        if let Some((on, second)) = self.looping.as_ref().and_then(|on| Some((on, on.second?))) {
            if self.has(Mistake::LoopFromGhost) {
                let (place, lap) = on.folded(runner.place, runner.rest);
                runner.put(Inside { place, lap, ..runner.inside() });
            } else {
                runner.put(second);
            }
        }
        Some(runner)
    }

    /// The ghost ends when no action is left.
    fn drop_ghost(&mut self) {
        if !self.looping.as_ref().is_some_and(|on| on.second.is_some()) {
            self.ghost = None;
        }
    }

    /// Rule 90, after a hand and at Exit. `left` moves the old sound, when it doesn't go on with the deck.
    fn go_back(&mut self, left: Option<Runner>) {
        let Some(mut runner) = self.returning() else { return };
        self.drop_ghost();
        if self.voice.as_ref().is_some_and(|voice| voice.blend.is_some()) {
            self.note(Reached::ReturnInBlend);
        }
        if let (Some(left), Some(voice)) = (&left, &mut self.voice) {
            // Rule 91: the old sound goes on along the path of its own hand.
            for line in [Some(&mut voice.line), voice.blend.as_mut().map(|blend| &mut blend.0)].into_iter().flatten() {
                line.own.get_or_insert_with(|| Box::new(left.clone()));
            }
        }
        // Rule 92. In a loop, the end of the track is no place to stop (rule 36).
        if runner.place >= self.len() && self.looping.is_none() {
            self.note(Reached::ReturnPastEnd);
            let frames = self.short_blend();
            self.leave_voice(Some(frames));
            self.stand(self.len());
            self.ended = Some(self.frame);
            return;
        }
        if left.is_some() && self.has(Mistake::SlowReturn) {
            let to = runner.goal;
            (runner.ramp, runner.goal) = (Ramp::steady(0.0), 0.0);
            runner.changes.clear();
            runner.seconds.clear();
            runner.change_to(to, self.frame, self.ms(RELEASE_MS));
        }
        if let Some(left) = left.as_ref().filter(|_| self.has(Mistake::SlipReturnsInTwoParts) && runner.is_steady()) {
            let (speed, at, slow) = left.hand_that_goes(self.frame, self.rate);
            let goal = runner.goal;
            let part = (speed.abs() / goal).min(1.0);
            runner.ramp = Ramp::steady((1.0 - part) * goal);
            if part > 0.0 {
                runner.seconds.push(Second { at, change: part * goal, over: slow, touched: None });
            }
        }
        (self.led, self.late_lap) = (false, false);
        // Rule 72: at the frame of a start, the new place is simply the starting point.
        // Rule 73: in the 2 ms after that too.
        let starts = self.plays() && self.frame < self.full;
        self.deck = runner;
        if starts && !self.has(Mistake::BlendsAtTheStart) {
            self.from = self.deck.place + self.way_of_start(&self.deck, self.full);
        } else {
            self.full = self.deck.full;
        }
        if self.has(Mistake::HardCut) {
            let line = Line { place: self.deck.place, own: None };
            self.voice = Some(Voice { line, blend: None, rise_at: None });
        }
    }

    /// How far a runner goes until a start is over.
    fn way_of_start(&self, runner: &Runner, full: u64) -> f64 {
        (self.frame..full).map(|n| runner.gains(n, self.rate)).sum::<f64>() * self.per_frame()
    }

    /// Rule 72: how long the blend of a jump lasts.
    fn short_blend(&self) -> u64 {
        let short = LOOP_SHORT_MS * f64::from(self.rate) / 1000.0;
        short.min(self.half_loop()).floor() as u64
    }

    fn half_loop(&self) -> f64 {
        self.looping.as_ref().map_or(f64::INFINITY, |on| on.length / (2.0 * self.per_frame()))
    }

    /// What sounds becomes a fall. It keeps its line (rules 43, 68 and 92).
    fn leave_voice(&mut self, blend: Option<u64>) {
        let Some(mut voice) = self.voice.take() else { return };
        let now = self.frame;
        let mut deck = self.deck.clone();
        let (mut loud, mut change) = (1.0, 0.0);
        if deck.hand.is_some() && blend.is_none() {
            let volume = |n: u64| hand_volume(deck.speed(n, self.rate));
            loud = volume(now);
            change = if now > self.touched_at { loud - volume(now - 1) } else { 0.0 };
            deck.ramp = Ramp::steady(deck.speed(now, self.rate));
            deck.changes.clear();
            deck.seconds.clear();
            deck.hand = None;
        }
        if self.plays() && deck.takes_nudges(now) && !self.has(Mistake::FallsWithoutNudge) {
            // Rule 85.
            deck.nudge = self.edge_speed();
        }
        for line in [Some(&mut voice.line), voice.blend.as_mut().map(|blend| &mut blend.0)].into_iter().flatten() {
            line.own.get_or_insert_with(|| Box::new(deck.clone()));
        }
        // Rule 5: a stop at the same frame as its start makes no sound.
        if voice.rise_at != Some(now) {
            self.falls.push(Fall { voice, track: self.tracks.len() - 1, at: now, blend, loud, change });
        }
        self.led = false;
        self.late_lap = false;
    }

    /// The deck pauses at `place`.
    fn stand(&mut self, place: f64) {
        self.keep_report();
        self.deck = Runner::still(place);
        self.state = State::Paused;
        self.voice = None;
        self.ended = None;
        (self.led, self.late_lap) = (false, false);
    }

    /// Where the last touch ended, for the next one.
    fn keep_report(&mut self) {
        if let Some(hand) = &self.deck.hand {
            self.last_report = hand.path.last_report();
        }
    }

    /// Rule 85: how much the edge changes the speed now.
    fn edge_speed(&self) -> f64 {
        match self.frame < self.edge_rests {
            true => (self.edge.speed(self.frame) * f64::from(self.rate)).clamp(-NUDGE_MAX, NUDGE_MAX),
            false => 0.0,
        }
    }

    /// Rule 86: what the edge adds to the speed of the deck in this output frame.
    fn nudge_now(&self) -> f64 {
        if self.deck.takes_nudges(self.frame) { self.edge_speed() } else { 0.0 }
    }

    /// Rule 4.
    fn start(&mut self, from: f64, state: State) {
        let rise = self.ms(START_MS);
        self.deck = Runner::starting(from, self.wanted(), self.frame, rise, self.per_frame());
        self.begin_voice(from, state);
    }

    fn begin_voice(&mut self, from: f64, state: State) {
        (self.from, self.full) = (from, self.frame + self.ms(START_MS));
        self.found = self.full;
        self.jumps.clear();
        self.returned = None;
        self.lap_of_start_is_open = false;
        self.state = state;
        self.ended = None;
        (self.led, self.late_lap) = (false, false);
        let line = Line { place: self.deck.place, own: None };
        self.voice = Some(Voice { line, blend: None, rise_at: Some(self.frame) });
        self.moved_before_start = self.moved == Some(self.frame);
    }

    /// Rule 90: Play after a pause. The deck takes the line of the ghost from `at` on, so it is where the ghost would be at
    /// `at + S` and at every frame after it, also when a move of the tempo or a nudge is on its way.
    fn play_returns(&mut self) {
        self.leave_voice(None);
        self.keep_report();
        let Some(mut runner) = self.returning() else { return };
        self.note(if self.looping.is_some() { Reached::PlayReturnsIntoLoop } else { Reached::PlayReturns });
        if self.has(Mistake::PlayFromPause) {
            runner = Runner { place: self.deck.place, ..runner };
        }
        self.drop_ghost();
        let ahead = self.way_of_start(&runner, self.frame + self.ms(START_MS));
        let mut from = Inside { place: runner.place + ahead, ..runner.inside() };
        if let Some(on) = &self.looping {
            // The starting point is already in the next lap, when that begins during the start.
            while on.turn(&mut from) {}
        }
        let from = from.place;
        if self.has(Mistake::StartsLate) {
            runner.place -= ahead;
        }
        if from >= self.len() && self.looping.is_none() {
            self.note(Reached::ReturnPastEnd);
            self.stand(self.len());
            self.ended = Some(self.frame);
            return;
        }
        self.deck = runner;
        self.begin_voice(from, State::Playing);
        // Rule 72: it rises in the next lap, if that begins during the start or soon after it.
        let soon = self.ms(START_MS) + self.ms(LOOP_SHORT_MS);
        let edge = self.nudge_now();
        if let (Some(on), Some(voice)) = (&self.looping, &mut self.voice)
            && self.mistake != Some(Mistake::TwoBlends)
        {
            let next = on.next(&self.deck.inside());
            let step = self.tracks.last().map_or(1.0, |loaded| f64::from(loaded.track.rate())) / f64::from(self.rate);
            let left = self.deck.frames_to(on.start as f64 + next, edge, self.frame, self.rate, step, soon);
            if left.is_some_and(|left| left < soon) {
                voice.line.place -= next;
                self.led = true;
            }
        }
    }

    /// Rule 73, at Exit: from `heard` on, the places are those that the deck would have had, had it already jumped.
    fn rewrite(&mut self, heard: u64) {
        if self.has(Mistake::ForgetsReturn) {
            return;
        }
        if self.frame >= self.full {
            self.returned = Some(self.returned.map_or(heard, |before| before.min(heard)));
        }
        for n in heard as usize..self.places.len() {
            self.places[n] = self.ghosts[n];
        }
    }

    /// The last digit decides to which frame such a place goes (rule 10).
    fn doubt_between_frames(&mut self, place: f64) {
        if ((place - place.floor()) - 0.5).abs() < SAME {
            self.doubt("a place exactly between two track frames");
        }
    }

    /// The place that was heard at output frame `heard` (rules 10 and 27).
    fn heard_place(&mut self, heard: u64) -> f64 {
        if !self.plays() && self.deck.hand.is_none() {
            return self.deck.place;
        }
        // Rule 10, also when a hand came since.
        if heard < self.found && self.returned.is_none_or(|returned| heard < returned) {
            if self.lap_of_start_is_open {
                self.doubt("the starting point after a new size in the start of a next lap");
            }
            // Rule 73: a jump counts from its own `heard` on.
            let jumps = self.jumps.iter().filter(|(since, _)| heard >= *since);
            let place = self.from + jumps.map(|(_, distance)| distance).sum::<f64>();
            self.doubt_between_frames(place);
            return place;
        }
        let place = if heard < self.frame { self.places[heard as usize] } else { self.deck.place };
        self.doubt_between_frames(place);
        if self.frame < self.loose_until || self.open.get(heard as usize).is_some_and(|open| open.0) {
            self.doubt("what was heard while the lap was open");
        }
        place
    }

    /// Rules 27, 28 and 75: the same for a loop. It is a whole frame, but a deck that has ended stands at the length.
    fn heard_frame(&mut self, heard: u64) -> f64 {
        let place = self.heard_place(heard);
        let ended = !self.plays() && self.deck.hand.is_none() && place >= self.len();
        if ended { self.len() } else { self.inside(place) }
    }

    /// A whole frame inside the track (rules 9, 10 and 63).
    fn inside(&self, place: f64) -> f64 {
        whole(place).min(self.len() - 1.0).max(0.0)
    }

    fn take_press(&mut self, stamped: &Stamped) {
        let second = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.min(stamped.at).min(self.frame).max(self.frame.saturating_sub(second));
        // Rules 22 and 94.
        if heard < self.deaf_until
            && !matches!(
                stamped.press,
                Press::Load(_)
                    | Press::CueUp
                    | Press::Quantize(_)
                    | Press::KeyLock(_)
                    | Press::Tempo(_)
                    | Press::Bend(_)
            )
        {
            return;
        }
        match &stamped.press {
            Press::Load(loaded) => self.load(loaded.clone()),
            Press::Beats(_) => panic!("this reference deck has no new beats"),
            Press::Play => self.play_button(heard),
            Press::CueDown => self.cue_down(heard),
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = *on,
            Press::KeyLock(on) => self.key_lock = *on,
            Press::LoopIn => self.loop_in(heard),
            Press::LoopOut => self.loop_out(heard),
            Press::LoopExit => self.loop_exit(heard),
            Press::LoopBeats(beats) => self.loop_beats(*beats, heard),
            Press::LoopHalve => self.resize(0.5),
            Press::LoopDouble => self.resize(2.0),
            Press::Jump(beats) => self.jump(*beats, heard),
            Press::Tempo(to) if !to.is_nan() => {
                self.tempo = to.clamp(-TEMPO_MAX, TEMPO_MAX);
                self.speed_moves();
            }
            Press::Bend(to) if !to.is_nan() => {
                self.bend = to.clamp(-BEND_MAX, BEND_MAX);
                self.speed_moves();
            }
            Press::Tempo(_) | Press::Bend(_) => {}
            Press::Slip(on) => {
                if !on {
                    self.note_ghost(Reached::OffWithGhost);
                    if self.has(Mistake::OffReturns) && self.state == State::Playing {
                        self.go_back(None);
                    }
                    self.forget_ghost();
                }
                self.slip = *on;
            }
        }
    }

    /// Rules 40 and 41. Presses at the same frame count in their order.
    fn speed_moves(&mut self) {
        let (now, wanted) = (self.frame, self.wanted());
        self.note_ghost(Reached::TempoWithGhost);
        if self.deck.has_second() {
            self.note(Reached::TempoInSecondPart);
        }
        let again = |runner: &Runner| {
            let ramp = &runner.ramp;
            runner.goal == wanted && ramp.from != ramp.to && now < ramp.at + ramp.over
        };
        if self.plays() && again(&self.deck) || self.ghost.as_ref().is_some_and(again) {
            self.doubt("a move to where the speed already goes");
        }
        let second = self.moved == Some(now);
        self.moved = Some(now);
        self.follow_tempo();
        let starts = self.at_a_start();
        if second && starts && self.moved_before_start {
            // Rule 40: a move, Play and another move at one frame are one move, the last, and it was there before Play.
            if self.deck.ramp.from != self.deck.ramp.to || self.ghost.is_some() || self.looping.is_some() {
                self.doubt("two moves of the tempo around a Play that is more than a start");
            }
            self.start(self.from, self.state);
        }
    }

    fn note_ghost(&mut self, reached: Reached) {
        if self.ghost.is_some() {
            self.note(reached);
        }
    }

    /// Rule 93: what goes on becomes an ordinary loop, hand or pause.
    fn forget_ghost(&mut self) {
        self.ghost = None;
        let stands = self.state == State::Paused && !self.deck.under_hand();
        let place = self.deck.place;
        if self.looping.as_ref().is_some_and(|on| stands && place >= on.end()) {
            self.doubt("a deck without a ghost that stands behind the end of its loop");
        }
        if let Some(on) = &mut self.looping {
            on.second = None;
        }
    }

    /// Rules 21 to 23 and 68.
    fn load(&mut self, loaded: Loaded) {
        self.note_ghost(Reached::LoadWithGhost);
        if self.plays() || self.held || self.deck.hand.is_some() {
            self.deaf_until = self.frame;
        }
        self.leave_voice(None);
        self.stand(0.0);
        self.tracks.push(loaded);
        self.over = true;
        (self.cue, self.held, self.looping, self.mark) = (0, false, None, None);
        self.ghost = None;
        self.slip = self.slip && self.has(Mistake::LoadKeepsSlip);
        (self.loose_until, self.ghost_loose_until) = (0, 0);
    }

    fn play_button(&mut self, heard: u64) {
        // Rule 65. Rule 90: the hand is still an action, so nothing returns yet.
        if self.deck.under_hand() {
            if self.ghost.is_some() {
                let pauses = self.state == State::Playing;
                self.note(if pauses { Reached::PauseUnderSlipHand } else { Reached::PlayUnderSlipHand });
            }
            self.state = if self.state == State::Playing { State::Paused } else { State::Playing };
            self.held = false;
            return;
        }
        match self.state {
            State::Empty => {}
            State::Previewing => {
                self.state = State::Playing;
                self.held = false;
            }
            State::Playing => {
                if self.looping.as_ref().is_some_and(|on| on.second.is_some()) {
                    self.note(Reached::PauseInSlipLoop);
                }
                self.act(Reached::PauseFirst);
                let place = self.heard_place(heard);
                self.leave_voice(None);
                self.stand(self.inside(place));
                self.fold_paused();
            }
            State::Paused if self.ghost.is_some() => {
                self.play_returns();
            }
            // Rule 13, also while the track still follows the hand.
            State::Paused if self.deck.hand.is_some() && !self.paused_at_end() => {
                self.state = State::Playing;
                self.deck.change_to(self.wanted(), self.frame, self.ms(RELEASE_MS));
            }
            State::Paused if self.deck.place >= self.len() => {
                if self.ended.is_some_and(|end| heard < end) {
                    self.doubt("Play while the end was still heard");
                }
            }
            State::Paused if self.held => {}
            State::Paused => self.start(self.deck.place, State::Playing),
        }
    }

    /// Rule 33.
    fn fold_paused(&mut self) {
        let Some(on) = &self.looping else { return };
        let place = on.folded(self.deck.place, 0.0).0;
        // Two laps can differ by one frame, and a loop can end up to one frame after the track.
        self.deck.place = if place >= on.end() || place >= self.len() { on.start as f64 } else { place };
    }

    fn cue_down(&mut self, heard: u64) {
        if self.state == State::Empty || self.held && self.state == State::Previewing {
            return;
        }
        // Rule 93.
        self.note_ghost(Reached::CueWithGhost);
        if !self.has(Mistake::CueKeepsGhost) {
            self.forget_ghost();
        }
        let near = (self.deck.place - self.cue as f64).abs() < 0.5;
        self.held = false;
        if self.deck.under_hand() {
            // Rule 66.
            let place = self.heard_place(heard);
            self.set_cue(place);
        } else if self.state == State::Paused && self.deck.hand.is_some() {
            self.doubt("Cue while a paused track still follows a hand");
        } else if self.state == State::Playing || self.deck.place >= self.len() {
            // Rules 15 and 19.
            self.leave_voice(None);
            self.go_to_cue();
        } else if near {
            // Rule 16.
            self.go_to_cue();
            self.start(self.cue as f64, State::Previewing);
            self.held = true;
        } else {
            // Rule 17.
            self.set_cue(self.deck.place);
            self.cue_in_loop();
            self.go_to_cue();
        }
    }

    fn go_to_cue(&mut self) {
        self.stand(self.cue as f64);
        // Rule 34.
        if self.looping.as_ref().is_some_and(|on| self.cue as f64 + 1.0 >= on.end()) {
            (self.looping, self.mark) = (None, None);
        }
    }

    /// Rule 34, on a deck that is paused in the loop: the beat at the end of the loop is its start.
    fn cue_in_loop(&mut self) {
        let (Some(on), Some((beats, _)), true) = (&self.looping, self.beats(), self.quantize) else { return };
        let (place, len) = (self.deck.place, self.len());
        if place < on.start as f64 || place >= on.end() {
            return;
        }
        // A beat at the end of the track counts here too. Rule 18 doesn't know it.
        let beats = Beats::new(beats.places().iter().copied().filter(|beat| *beat <= len + 1.0));
        let start = on.start;
        let ends = beats.nearest(place, None).is_some_and(|beat| beat > len - SAME || whole(beat) + 1.0 >= on.end());
        if ends {
            self.note(Reached::CueOnTheEndOfTheLoop);
            self.cue = start;
        }
    }

    /// Rules 17 and 18.
    fn set_cue(&mut self, place: f64) {
        let place = self.inside(place);
        let beat = self.beats().filter(|_| self.quantize).and_then(|(beats, len)| beats.nearest(place, len));
        self.cue = self.inside(beat.unwrap_or(place)) as u64;
    }

    fn cue_up(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        if self.deck.under_hand() {
            self.state = State::Paused;
            return;
        }
        self.leave_voice(None);
        self.go_to_cue();
    }

    /// Rules 27 and 94. Under a hand too: the position that the deck reports is cut to the track (rule 63).
    fn paused_at_end(&self) -> bool {
        self.state == State::Paused && self.deck.place >= self.len()
    }

    /// Rule 27.
    fn loop_in(&mut self, heard: u64) {
        let stands = !self.plays() && self.deck.hand.is_none();
        if self.state == State::Empty || self.looping.is_some() || self.paused_at_end() {
            return;
        }
        let place = self.heard_frame(heard);
        let beat = self.beats().filter(|_| self.quantize).and_then(|(beats, len)| beats.nearest(place, len));
        let exact = beat.unwrap_or(place);
        let start = self.inside(exact);
        self.mark = Some(Mark { exact, start: start as u64 });
        self.cue = start as u64;
        if stands {
            self.deck.place = start;
        }
    }

    /// Rule 28.
    fn loop_out(&mut self, heard: u64) {
        let (None, Some(mark)) = (&self.looping, self.mark) else { return };
        let place = self.heard_frame(heard);
        let len = self.len();
        let (mut length, mut number) = (place - mark.exact, None);
        let counts = self.quantize && self.beats().is_some_and(|(beats, end)| beats.number(0.0, end).is_some());
        if counts {
            let Some((first, count)) = self.whole_beats(&mark, place) else { return };
            length = self.length_of(mark.exact, count).unwrap_or(length);
            number = Some(count);
            if first.fract() != 0.0 && self.has(Mistake::EndsOnBeat) {
                length = self.length_of(mark.exact, (first + count).round() - first).unwrap_or(length);
            }
        }
        if mark.start as f64 + length > len + 1.0 {
            length = len - mark.start as f64;
            number = None;
        }
        if length.min(len - mark.start as f64) < SHORTEST * self.file() {
            return;
        }
        self.turn_on(Looping {
            exact: mark.exact,
            start: mark.start,
            length,
            beats: number,
            second: None,
            unclear: Cell::new(false),
        });
    }

    /// Rule 28, with quantize on: the number of the start, and how many beats the loop gets. `None` if not one fits.
    fn whole_beats(&mut self, mark: &Mark, place: f64) -> Option<(f64, f64)> {
        let (beats, end) = self.beats()?;
        let first = beats.number(mark.exact, end)?;
        let ends = |count: f64| beats.place(first + count, end);
        let mut count = 1.0;
        let mut unclear = false;
        // The nearest end. Exactly between two, to a thousandth of a frame, the smaller number of beats.
        loop {
            let nearer = (place - ends(count)?) - (ends(count + 1.0)? - place) - SAME;
            unclear |= nearer.abs() < HAIR;
            if nearer <= 0.0 {
                break;
            }
            count += 1.0;
        }
        // The biggest number that fits.
        let nearest = count;
        while count > 0.0 {
            let over = mark.start as f64 + ends(count)? - mark.exact - self.len() - 1.0;
            unclear |= !simple(over) && over.abs() < HAIR;
            if over <= 0.0 || self.has(Mistake::CutsAtTheEnd) {
                break;
            }
            count -= 1.0;
        }
        if unclear {
            self.doubt("Loop out, and the last digit decides the number of beats");
        }
        if self.slip {
            if first.fract() != 0.0 {
                self.note(Reached::OutOffTheBeat);
            }
            if count < nearest {
                self.note(if count > 0.0 { Reached::OutWithFewerBeats } else { Reached::OutWithoutRoom });
            }
        }
        (count > 0.0).then_some((first, count))
    }

    /// Rule 75.
    fn loop_beats(&mut self, size: f64, heard: u64) {
        if !(BEATS_MIN..=BEATS_MAX).contains(&size) || self.state == State::Empty {
            return;
        }
        if self.looping.is_some() {
            self.new_size(size);
            return;
        }
        if self.paused_at_end() {
            return;
        }
        let place = self.heard_frame(heard);
        let Some((beats, len)) = self.beats() else { return };
        let mut exact = place;
        if self.quantize && beats.nearest(place, len).is_some() {
            let point = beats.nearest_number(place, size, len).and_then(|n| beats.place(n, len));
            // A point outside the track doesn't count.
            exact = point.filter(|point| (0.0..self.len()).contains(point)).unwrap_or(place);
        }
        let Some((size, length)) = self.fitting(exact, size) else { return };
        let start = self.inside(exact) as u64;
        self.turn_on(Looping { exact, start, length, beats: Some(size), second: None, unclear: Cell::new(false) });
    }

    /// Rule 74: how long a loop of beats is.
    fn length_of(&self, exact: f64, size: f64) -> Option<f64> {
        let (beats, len) = self.beats()?;
        Some(beats.place(beats.number(exact, len)? + size, len)? - exact)
    }

    /// Rules 75 and 76: the biggest half of `size` that fits.
    fn fitting(&mut self, exact: f64, mut size: f64) -> Option<(f64, f64)> {
        let mut length = self.length_of(exact, size)?;
        while !self.fits(self.inside(exact), length) {
            size /= 2.0;
            // Nothing fits when a hand holds the track behind its end.
            if size < BEATS_MIN {
                return None;
            }
            length = self.length_of(exact, size)?;
        }
        self.big_enough(exact, length).then_some((size, length))
    }

    /// Rule 75: a loop may end up to one frame after the track, counted from the whole frame of its start.
    fn fits(&mut self, start: f64, length: f64) -> bool {
        let left = self.len() + 1.0 - start - length;
        if left.abs() < HAIR && !simple(length) {
            self.doubt("a loop that ends one frame after the track, and the last digit decides");
        }
        left >= 0.0
    }

    /// Rule 76: at least 10 ms, and at least 1/32 of the beat that the start lies in.
    fn big_enough(&mut self, exact: f64, length: f64) -> bool {
        let beat = self.beats().and_then(|(beats, end)| {
            let first = beats.number(exact, end)?.floor();
            Some(beats.place(first + 1.0, end)? - beats.place(first, end)?)
        });
        let left = length - beat.unwrap_or(0.0) * BEATS_MIN;
        if !simple(length) && left.abs() < 2.0 * SAME {
            self.doubt("a loop of almost 1/32 of a beat");
        }
        left >= -SAME && length >= SHORTEST * self.file() - HAIR
    }

    fn turn_on(&mut self, mut on: Looping) {
        self.note_ghost(match (self.deck.under_hand(), self.state) {
            (true, _) => Reached::LoopUnderSlipHand,
            _ => Reached::LoopInSlipPause,
        });
        self.act(Reached::LoopFirst);
        // Rule 30: the laps count from 0 again, and rule 77 keeps what was left.
        self.deck.lap = 0;
        on.second = self.ghost.as_ref().map(|ghost| {
            let (place, lap) = on.folded(ghost.place, ghost.rest);
            Inside { place, lap, rest: ghost.rest }
        });
        if on.second.is_some_and(|second| (second.rest - self.deck.rest).abs() > SAME) {
            self.doubt("a new loop when the ghost and the deck have another rest");
        }
        self.mark = None;
        self.ended = None;
        self.looping = Some(on);
        if !self.plays() && self.deck.hand.is_none() {
            self.fold_paused();
        }
    }

    /// Rules 29, 89 and 90.
    fn loop_exit(&mut self, heard: u64) {
        self.mark = None;
        if self.looping.is_none() {
            return;
        }
        let under_hand = self.deck.under_hand() && !self.has(Mistake::ExitUnderHand);
        let plays = self.state == State::Playing;
        if self.ghost.is_some() {
            let old = self.looping.take();
            let in_slip = old.as_ref().is_some_and(|on| on.second.is_some());
            if let (Some(on), Some(ghost), false) = (&old, &mut self.ghost, in_slip) {
                // Rule 77.
                ghost.rest += ghost.lap as f64 * on.length - on.behind(ghost.lap, ghost.rest);
                ghost.lap = 0;
            }
            let reached = match (in_slip, self.deck.under_hand(), plays) {
                (false, ..) => Reached::OldLoopExitWithGhost,
                (_, true, _) => Reached::ExitUnderSlipHand,
                (_, _, false) => Reached::ExitInSlipPause,
                _ => Reached::ExitReturns,
            };
            self.note(reached);
            if in_slip && plays && !under_hand {
                self.go_back(None);
                self.rewrite(heard);
            }
            return;
        }
        let now = self.frame;
        let heard_now = (heard as usize..self.places.len())
            .all(|n| (self.deck.place - self.places[n] - (now - n as u64) as f64 * self.per_frame()).abs() < 1000.0);
        let turned = self.turned.is_some_and(|turned| heard < turned);
        if self.plays() && self.deck.hand.is_none() && (self.led || self.sound_is_behind() || !heard_now || turned) {
            self.doubt("the way back of rule 29");
        }
        if let Some(on) = self.looping.take() {
            // Rule 77.
            let lap = self.deck.lap;
            self.deck.rest += lap as f64 * on.length - on.behind(lap, self.deck.rest);
            self.deck.lap = 0;
        }
    }

    /// Rule 76.
    fn resize(&mut self, times: f64) {
        let Some(on) = self.looping.clone() else { return };
        if self.deck.under_hand() {
            return;
        }
        let (size, length) = match on.beats {
            Some(beats) => {
                let Some(length) = self.length_of(on.exact, beats * times) else { return };
                (Some(beats * times), length)
            }
            None => (None, on.length * times),
        };
        if !self.big_enough(on.exact, length) || times > 1.0 && !self.fits(on.start as f64, length) {
            return;
        }
        let number = self.beats().and_then(|(beats, end)| beats.number(on.exact, end));
        if self.ghost.is_some() && size.is_some() && number.is_some_and(|number| number.fract() != 0.0) {
            self.note(Reached::HalvedOffTheBeat);
        }
        self.set_size(size, length);
    }

    /// Rule 75, with a loop on.
    fn new_size(&mut self, size: f64) {
        let Some(on) = self.looping.clone() else { return };
        if self.deck.under_hand() || on.beats == Some(size) {
            return;
        }
        let Some((size, length)) = self.fitting(on.exact, size) else { return };
        if on.beats == Some(size) {
            return;
        }
        self.set_size(Some(size), length);
    }

    fn set_size(&mut self, beats: Option<f64>, length: f64) {
        let Some(old) = self.looping.clone() else { return };
        let on = Looping { beats, length, ..old.clone() };
        if self.plays() && self.led {
            // From the newest lap that sounds.
            let next = old.next(&self.deck.inside());
            self.deck.place -= next;
            self.deck.lap += 1;
            if self.frame < self.full {
                self.from -= next;
                self.lap_of_start_is_open = true;
            }
            self.led = false;
            self.loose_for(self.ms(2.0 * self.loop_blend));
        }
        if self.deck.hand.is_none() {
            // Rule 42: during a start, the deck is at its starting point.
            let starts = self.plays() && self.frame < self.full;
            let ahead = if starts { self.from - self.deck.place } else { 0.0 };
            let mut at = self.deck.inside();
            at.place += ahead;
            at = old.resized(&on, at);
            if starts {
                self.from = at.place;
            }
            if self.at_a_start() {
                // Rule 77.
                at.rest = 0.0;
            }
            self.deck.put(Inside { place: at.place - ahead, ..at });
        }
        let there = self.plays() && self.deck.hand.is_none();
        // Rule 89: a place that makes no sound has no blends. It stays in the lap that it is in.
        let second = old.second.map(|second| if there { self.deck.inside() } else { old.resized(&on, second) });
        self.note_ghost(if old.second.is_some() { Reached::SlipLoopSize } else { Reached::OldLoopSizeWithGhost });
        if let Some(ghost) = &mut self.ghost
            && old.second.is_none()
        {
            ghost.put(old.resized(&on, ghost.inside()));
        }
        on.unclear.set(on.unclear.get() || old.unclear.get());
        self.looping = Some(Looping { second, ..on });
        if !self.plays() && self.deck.hand.is_none() {
            self.fold_paused();
        }
    }

    /// Whether a start begins at this very frame.
    fn at_a_start(&self) -> bool {
        self.plays() && self.voice.as_ref().is_some_and(|voice| voice.rise_at == Some(self.frame))
    }

    /// Rules 78 to 80, and 89.
    fn jump(&mut self, size: f64, heard: u64) {
        if !(BEATS_MIN..=BEATS_MAX).contains(&size.abs()) || self.state == State::Empty || self.deck.under_hand() {
            return;
        }
        if self.deck.hand.is_some() {
            self.doubt("a beat jump while the track still follows a hand");
        }
        let place = if self.plays() && self.frame < self.full { self.from } else { self.deck.place };
        let mut on = self.looping.clone();
        let distance = if let Some(on) = &mut on {
            let Some((beats, len)) = self.beats() else { return };
            let start = beats.number(on.exact, len).and_then(|number| beats.place(number + size, len));
            let Some(exact) = start else { return };
            let distance = whole(exact) - on.start as f64;
            if exact < -HAIR {
                return;
            }
            // There and back again can end a rounding before frame 0.
            let exact = exact.max(0.0);
            let length = on.beats.map_or(Some(on.length), |beats| self.length_of(exact, beats)).unwrap_or(on.length);
            if !self.fits(whole(exact), length) {
                return;
            }
            if (length - on.length).abs() > SAME {
                self.doubt("a loop whose length changes in a jump");
            }
            (on.exact, on.start) = (exact, whole(exact) as u64);
            distance
        } else {
            let Some((beats, len)) = self.beats() else { return };
            let ends = beats
                .jump_number(place, size.abs(), len)
                .and_then(|number| Some((beats.place(number, len)?, beats.place(number + size, len)?)));
            let Some((from, to)) = ends else { return };
            whole(to) - whole(from)
        };
        if place + distance < 0.0 || place + distance >= self.len() {
            return;
        }
        // Rule 89: the ghost jumps by its own beats, also past the end of the track, where they go on with the last gap
        // (rule 71). In a loop from before, it goes with it.
        let mut way = distance;
        if let (Some(ghost), Some((beats, len))) = (&self.ghost, self.beats()) {
            if on.as_ref().is_none_or(|on| on.second.is_some()) && !self.has(Mistake::GhostJumpsLikeDeck) {
                let ends = beats
                    .jump_number(ghost.place, size.abs(), len)
                    .and_then(|number| Some((beats.place(number, len)?, beats.place(number + size, len)?)));
                way = ends.map_or(0.0, |(from, to)| whole(to) - whole(from));
            }
            way = way.max(-ghost.place.max(0.0).floor());
            if self.has(Mistake::JumpLeavesGhost) {
                way = 0.0;
            }
        }
        if self.ghost.as_ref().is_some_and(|ghost| self.frame < ghost.full) {
            self.doubt("a beat jump while the ghost is in a start");
        }
        if let Some(second) = on.as_mut().and_then(|on| on.second.as_mut()) {
            second.place += distance;
        }
        self.looping = on;
        self.deck.place += distance;
        if self.frame < self.full {
            // Rule 80.
            self.from += distance;
        } else {
            self.jumps.push((heard, distance));
        }
        self.ended = None;
        self.note_ghost(Reached::JumpWithGhost);
        if let Some(ghost) = &mut self.ghost {
            ghost.place += way;
        }
        // Rule 73.
        for n in heard as usize..self.places.len() {
            self.places[n] += distance;
            self.ghosts[n] += way;
        }
    }

    fn take_nudge(&mut self, nudge: Nudge) {
        if nudge.gone.is_finite() {
            self.note_ghost(Reached::NudgeWithGhost);
            self.edge.report(self.frame, nudge.gone.clamp(-GONE_MAX, GONE_MAX));
            self.edge_rests = self.frame + (self.edge.gap + self.edge.smooth) as u64 + 2;
        }
    }

    fn take_hand(&mut self, hand: Hand) {
        let now = self.frame;
        // Rule 60.
        if hand.gone.is_nan() || hand.touch < self.touch || hand.touch == self.touch && self.over {
            return;
        }
        if self.state == State::Empty {
            (self.touch, self.over) = (hand.touch, true);
            return;
        }
        let seen = hand.touch == self.touch && self.touched_at < now;
        if hand.touch > self.touch {
            self.touch_begins(hand.touch);
        }
        let total = self.before + hand.gone.clamp(-GONE_MAX, GONE_MAX);
        let Some(held) = &mut self.deck.hand else { return };
        if hand.on || !seen {
            held.path.report(now, total);
        } else {
            held.path.let_go(now, total);
        }
        if !hand.on {
            self.let_go();
        }
    }

    /// Rule 59.
    fn touch_begins(&mut self, touch: u64) {
        let now = self.frame;
        if self.ghost.is_some() {
            let paused = self.state == State::Paused;
            self.note(if paused { Reached::HandInSlipPause } else { Reached::HandInSlipLoop });
        }
        self.act(Reached::HandFirst);
        self.touched_in_a_change = self.plays() && (now < self.full || self.led || self.deck.ramp.moves(now));
        if self.led
            && let Some(on) = &self.looping
        {
            // Rule 69: a blend that had begun goes on, and only the new lap is left after it.
            self.deck.place -= on.next(&self.deck.inside());
            self.deck.lap += 1;
            self.led = false;
            self.loose_for(u64::MAX / 2);
        }
        (self.touch, self.over, self.touched_at) = (touch, false, now);
        if self.deck.hand.is_none() {
            if !self.plays() {
                // The deck was paused before the hand came. What was heard in its last start doesn't count any more.
                self.found = 0;
            }
            let mut path = self.path_of_wheel();
            path.stand(self.last_report);
            self.deck.hand = Some(Held { path, released: false });
            if self.voice.is_none() {
                let line = Line { place: self.deck.place, own: None };
                self.voice = Some(Voice { line, blend: None, rise_at: None });
            }
        }
        if let Some(held) = &mut self.deck.hand {
            held.released = false;
            self.before = held.path.last();
        }
        self.ended = None;
        self.full = self.full.min(now);
        self.deck.full = self.deck.full.min(now);
        let over = self.ms(TOUCH_MS);
        if self.deck.has_second() {
            self.note(Reached::TouchInSecondPart);
        }
        if !self.has(Mistake::TouchForgetsSecondPart) {
            self.deck.touch_seconds(now, over);
        }
        self.deck.change_to(0.0, now, over);
    }

    fn let_go(&mut self) {
        let now = self.frame;
        self.over = true;
        if self.touched_at == now && self.touched_in_a_change {
            // Rule 65 calls it no hand. It doesn't say what that means for a start, a blend or a move that it meets.
            self.doubt("a touch and its release at one frame, in a start, a blend or a move of the tempo");
        }
        if self.loose_until > now + self.ms(1000.0) {
            self.loose_until = now + self.ms(self.loop_blend + LOOP_SHORT_MS);
        }
        if let Some(held) = &mut self.deck.hand {
            held.released = true;
        }
        if self.ghost.is_some() && self.state == State::Playing {
            // Rules 90 and 91.
            self.note(if self.looping.is_some() { Reached::HandReturnsIntoLoop } else { Reached::HandReturns });
            self.keep_report();
            if self.has(Mistake::LoopEndsAtReturn)
                && self.looping.as_ref().is_some_and(|on| self.deck.place >= on.end())
            {
                self.looping = None;
            }
            let left = self.deck.clone();
            self.go_back(Some(left));
            return;
        }
        let goal = if self.plays() { self.wanted() } else { 0.0 };
        self.release_to(goal);
        if self.ghost.is_some() {
            // Rule 91. The loop stays on here too, because Play returns into it.
            self.note(Reached::ReleaseWhilePaused);
            return;
        }
        // Rules 69 and 77.
        if let Some(on) = &self.looping {
            let lap = self.deck.lap;
            self.deck.rest += lap as f64 * on.length - on.behind(lap, self.deck.rest);
        }
        self.deck.lap = 0;
        // The place that counts is the one of the hand. The track is heard a little later (rule 57), so it is still behind.
        let ahead = self.deck.hand.as_ref().map_or(0.0, |held| {
            // How far an earlier hand let the track glide is no way of this one.
            let mut hand = held.path.clone();
            hand.rest = hand.smooth;
            hand.last() - hand.heard(now)
        });
        let ahead = ahead * self.file();
        if self.looping.as_ref().is_some_and(|on| self.deck.place + ahead >= on.end()) {
            (self.looping, self.mark) = (None, None);
        }
    }

    /// Rule 59: the deck's own speed comes back, to `goal`. A paused deck has none.
    fn release_to(&mut self, goal: f64) {
        let now = self.frame;
        let (speed, at, slow) = self.deck.hand_that_goes(now, self.rate);
        let mut part = if goal > 0.0 { speed.abs() / goal } else { 0.0 };
        if goal > 0.0 && part > TINY {
            self.note(if part < 1.0 { Reached::ReleaseOfSlowHand } else { Reached::ReleaseOfFastHand });
            if speed < 0.0 {
                self.note(Reached::ReleaseBackwards);
            }
        }
        if !self.has(Mistake::MoreThanAll) {
            part = part.min(1.0);
        }
        if self.has(Mistake::ReturnsInOnePart) || speed < 0.0 && self.has(Mistake::OnlyForwards) {
            part = 0.0;
        }
        let at = if self.has(Mistake::SecondPartTooEarly) { now as f64 } else { at };
        self.deck.come_back(goal, now, self.ms(RELEASE_MS), part, (at, slow));
    }

    /// What happens by itself, before output frame `frame`.
    fn settle(&mut self) {
        let now = self.frame;
        self.deck.tidy(now);
        let rests = |runner: &Runner| {
            let hand = runner.hand.as_ref();
            hand.is_some_and(|hand| hand.released && hand.path.rests(now)) && runner.is_steady()
        };
        if rests(&self.deck) {
            self.keep_report();
            self.deck.hand = None;
            if !self.plays() {
                if (self.deck.place - self.deck.place.floor() - 0.5).abs() < HAIR {
                    self.doubt("a place exactly between two track frames");
                }
                // Rule 63.
                let place = if self.deck.place >= self.len() { self.len() } else { self.inside(self.deck.place) };
                // Rule 91: with a ghost, it stands where the hand left it.
                if self.ghost.is_none() && self.looping.as_ref().is_some_and(|on| place >= on.end().min(self.len())) {
                    // Rule 13 says that Play does nothing at the end of the track, and rule 36 that a loop goes on there.
                    self.doubt("a paused deck that a hand left behind the end of its loop or of the track");
                }
                self.stand(place);
            }
        }
        if let Some(ghost) = &mut self.ghost {
            ghost.tidy(now);
            if rests(ghost) {
                ghost.hand = None;
            }
        }
        // Rule 30.
        let mut loose = false;
        if let Some(shape) = self.looping.clone() {
            let fold = |runner: &mut Runner| {
                let mut at = runner.inside();
                let due = runner.hand.is_none() && shape.turn(&mut at);
                runner.put(at);
                due
            };
            let first = self.deck.lap == 0;
            let mut laps = 0;
            while matches!(self.state, State::Playing | State::Previewing) && fold(&mut self.deck) {
                laps += 1;
            }
            if laps > 0 {
                self.turned = Some(now);
                self.late_lap = !self.led || laps > 1;
                self.led = false;
                loose = self.late_lap || first && self.sound_is_behind();
            }
            if let (Some(on), Some(ghost)) = (&mut self.looping, &self.ghost)
                && let Some(second) = &mut on.second
            {
                while ghost.hand.is_none() && shape.turn(second) {}
            }
            if let Some(ghost) = &mut self.ghost
                && shape.second.is_none()
                && self.mistake != Some(Mistake::LeavesOldLoop)
            {
                while fold(ghost) {}
            }
            if shape.unclear.get() || self.looping.as_ref().is_some_and(|on| on.unclear.get()) {
                self.doubt("a lap ends exactly between two frames");
            }
        }
        if loose {
            self.loose_for(self.ms(2.0 * self.loop_blend));
        }
        // Rule 12. Rule 63: not under a hand. Rule 36: not in a loop, which can end up to one frame later.
        let loops = self.looping.is_some() && !self.has(Mistake::StopsInTheLastFrame);
        let at_end = now >= self.full && self.deck.place >= self.len() - HAIR;
        if self.plays() && self.deck.hand.is_none() && at_end && !loops {
            self.leave_voice(None);
            self.stand(self.len());
            self.ended = Some(now);
        }
        if self.ghost.as_ref().is_some_and(|ghost| ghost.place > self.len()) {
            self.note(Reached::GhostPastEnd);
        }
    }

    fn sound_is_behind(&self) -> bool {
        self.voice.as_ref().is_some_and(|voice| {
            let newest = voice.blend.as_ref().map_or(&voice.line, |blend| &blend.0);
            newest.own.is_some() || (newest.place - self.deck.place).abs() > SAME
        })
    }

    /// Rules 41, 42, 65 and 88: a move of the tempo or the bend counts for each runner as soon as it can.
    fn follow_tempo(&mut self) {
        let (now, wanted, over) = (self.frame, self.wanted(), self.ms(TEMPO_MS));
        let early = self.has(Mistake::TempoAfterFirstPart);
        let turn = |runner: &mut Runner| {
            let first_is_over = runner.changes.iter().all(|change| now >= change.at + change.over);
            if early && !runner.seconds.is_empty() && first_is_over && runner.goal != wanted {
                let from = runner.ramp.speed(now);
                runner.ramp = Ramp { at: now, from, to: runner.ramp.to + wanted - runner.goal, over };
                runner.goal = wanted;
            }
            if runner.is_free(now) && runner.goal != wanted {
                runner.ramp = Ramp { at: now, from: runner.ramp.speed(now), to: wanted, over };
                runner.goal = wanted;
            }
        };
        if self.plays() {
            turn(&mut self.deck);
        }
        if let Some(ghost) = &mut self.ghost
            && self.mistake != Some(Mistake::KeepsSpeed)
        {
            turn(ghost);
        }
    }

    /// Rules 31, 35 and 72: which blend begins now.
    fn follow_sound(&mut self) {
        let now = self.frame;
        let lap_blend = (self.loop_blend * f64::from(self.rate) / 1000.0).min(self.half_loop()).floor() as u64;
        let short = self.short_blend();
        let (len, edge) = (self.len(), self.nudge_now());
        let Some(voice) = &mut self.voice else { return };
        if voice.blend.as_ref().is_some_and(|(_, at, frames)| now >= at + frames)
            && let Some((line, ..)) = voice.blend.take()
        {
            voice.line = line;
        }
        if voice.blend.is_some() {
            return;
        }
        let begins = voice.rise_at == Some(now) && self.mistake != Some(Mistake::BlendsAtTheStart);
        let next = self.looping.as_ref().map_or(0.0, |on| on.next(&self.deck.inside()));
        let target = if self.led { self.deck.place - next } else { self.deck.place };
        let rate = self.rate;
        let step = self.tracks.last().map_or(1.0, |loaded| f64::from(loaded.track.rate())) / f64::from(rate);
        let end = self.looping.as_ref().filter(|_| !self.led && self.deck.hand.is_none());
        let end = end.map(|on| on.start as f64 + next);
        let deck = &self.deck;
        let next_lap = |most: u64| deck.frames_to(end?, edge, now, rate, step, most);
        // Rule 31: a late blend ends where the old lap runs out of the file, if that leaves enough.
        let late_blend = |old: &Line| {
            let old = Runner { place: old.place, ..deck.clone() };
            let left = old.frames_to(len, edge, now, rate, step, lap_blend);
            left.filter(|left| *left >= frames_in(LOOP_SHORT_MS, rate)).unwrap_or(lap_blend)
        };
        if begins && !self.late_lap {
            // Rule 72: at the frame of a start there is no old sound yet.
            voice.line = Line { place: target, own: None };
        }
        if voice.line.own.is_some() || (voice.line.place - target).abs() > SAME {
            // Rule 72: straight to the next lap, if that begins before this blend is over or soon after it.
            let soon = short + frames_in(LOOP_SHORT_MS, rate);
            let straight = !self.late_lap
                && self.mistake != Some(Mistake::TwoBlends)
                && next_lap(soon).is_some_and(|left| left < soon);
            let frames = if self.late_lap { late_blend(&voice.line) } else { short };
            let place = if straight { self.deck.place - next } else { self.deck.place };
            voice.blend = Some((Line { place, own: None }, now, frames));
            (self.led, self.late_lap) = (straight, false);
            return;
        }
        self.late_lap = false;
        if let Some(left) = next_lap(lap_blend) {
            // Rule 31: it ends where the next lap begins, but isn't shorter than `LOOP_SHORT_MS`.
            let short = frames_in(LOOP_SHORT_MS, rate);
            let frames = if left > 0 { left.max(short).min(lap_blend) } else { late_blend(&voice.line) };
            voice.blend = Some((Line { place: self.deck.place - next, own: None }, now, frames));
            self.led = true;
        }
    }

    fn step(&mut self) -> Frame {
        let now = self.frame;
        self.settle();
        self.follow_tempo();
        self.follow_sound();
        let sound = if self.quiet { SILENCE } else { self.sound() };
        let place = if self.plays() && now < self.full { self.from } else { self.deck.place };
        self.places.push(place);
        // Without the loop that was turned on in slip: this is where Exit would have gone.
        self.ghosts.push(self.ghost.as_ref().map_or(place, |ghost| ghost.place));
        self.advance();
        self.frame += 1;
        let next = self.frame;
        let stop = self.ms(STOP_MS);
        self.falls.retain(|fall| next < fall.at + stop);
        self.settle();
        sound
    }

    fn advance(&mut self) {
        let (now, rate, step) = (self.frame, self.rate, self.per_frame());
        // Rules 84 and 85.
        let edge = match now < self.edge_rests {
            true => (self.edge.heard(now + 1) - self.edge.heard(now)) * f64::from(rate),
            false => 0.0,
        };
        let edge = edge.clamp(-NUDGE_MAX, NUDGE_MAX);
        let mut gone = 0.0;
        if self.plays() || self.deck.hand.is_some() {
            gone = self.deck.gains(now, rate);
            if self.plays() && self.deck.takes_nudges(now) {
                gone += edge;
            }
        }
        self.deck.place += gone * step;
        let paused = !self.plays() && self.deck.hand.is_none();
        let away = paused || self.deck.hand.is_some();
        if let Some(ghost) = &mut self.ghost
            && !(paused && self.mistake == Some(Mistake::WaitsInPause))
        {
            let misses = away && self.mistake == Some(Mistake::MissesNudges);
            let edge = if ghost.takes_nudges(now) && !misses { edge } else { 0.0 };
            let gone = (ghost.gains(now, rate) + edge) * step;
            ghost.place += gone;
            if let Some(second) = self.looping.as_mut().and_then(|on| on.second.as_mut()) {
                second.place += gone;
            }
        }
        let moves = |line: &mut Line| {
            line.place += line.own.as_ref().map_or(gone, |own| own.gains(now, rate)) * step;
        };
        for voice in self.voice.iter_mut().chain(self.falls.iter_mut().map(|fall| &mut fall.voice)) {
            moves(&mut voice.line);
            if let Some((line, ..)) = &mut voice.blend {
                moves(line);
            }
        }
    }

    fn sound(&self) -> Frame {
        let now = self.frame;
        let mut sum = [0.0; 2];
        let mut add = |voice: &Voice, track: &Track, volume: f64| {
            let risen = voice.rise_at.and_then(|at| self.up.get((now - at) as usize)).map_or(1.0, |v| f64::from(*v));
            let shares = voice
                .blend
                .as_ref()
                .map_or([1.0, 0.0], |(_, at, frames)| blend_at((now - at) as usize, *frames as usize).map(f64::from));
            let lines = [Some(&voice.line), voice.blend.as_ref().map(|blend| &blend.0)];
            for (line, share) in lines.into_iter().flatten().zip(shares) {
                let runner = line.own.as_deref().unwrap_or(&self.deck);
                // Rule 61.
                let hand = if runner.hand.is_some() { hand_volume(runner.speed(now, self.rate)) } else { 1.0 };
                let volume = volume * risen * share * hand;
                if volume != 0.0 {
                    let frame = read(track, line.place);
                    sum[0] += volume * frame[0];
                    sum[1] += volume * frame[1];
                }
            }
        };
        if let (Some(voice), Some(loaded)) = (&self.voice, self.tracks.last()) {
            add(voice, &loaded.track, 1.0);
        }
        for fall in &self.falls {
            let k = now - fall.at;
            let falls = match fall.blend {
                Some(frames) => f64::from(blend_at(k as usize, frames as usize)[0]),
                None => self.down.get(k as usize).map_or(0.0, |v| 1.0 - f64::from(*v)),
            };
            // Rule 68.
            let whole = self.down.len() as f64;
            let room = if fall.change > 0.0 { 1.0 - fall.loud } else { fall.loud };
            let over = if fall.change == 0.0 { whole } else { whole.min(2.0 * room / fall.change.abs()) };
            let x = if over > 0.0 { (k as f64 / over).min(1.0) } else { 1.0 };
            let loud = fall.loud + fall.change * over * (x - x.powi(3) + x.powi(4) / 2.0);
            add(&fall.voice, &self.tracks[fall.track].track, falls * loud);
        }
        sum.map(|side| side as f32)
    }

    fn status(&self) -> Status {
        let now = self.frame;
        let starts = self.plays() && now < self.full;
        let place = if starts { self.from } else { self.deck.place };
        let looping = self.looping.as_ref();
        Status {
            frame: now,
            state: self.state,
            track: self.tracks.len() as u64,
            position: place.clamp(0.0, self.len()),
            cue: self.cue,
            quantize: self.quantize,
            tempo: self.tempo,
            speed: if self.plays() || self.deck.hand.is_some() { self.deck.speed(now, self.rate) } else { 0.0 },
            hand: self.deck.hand.is_some(),
            key_lock: self.key_lock,
            mark: self.mark.map(|mark| mark.start),
            looping: looping.map(|on| Loop { start: on.start, length: on.length }),
            loop_beats: looping.and_then(|on| on.beats),
            slip: self.slip,
            ghost: self.ghost.as_ref().map(|ghost| ghost.place.clamp(0.0, self.len())),
            missing: 0,
        }
    }

    /// Rules 26, 38 and 93. The ghost starts again together with the deck, or the two would no longer be whole laps apart.
    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.up = rise(self.ms(START_MS) as usize);
        self.down = rise(self.ms(STOP_MS) as usize);
        self.falls.clear();
        let (now, wanted, rise, step) = (self.frame, self.wanted(), self.ms(START_MS), self.per_frame());
        self.edge = self.path_of_wheel();
        if self.deck.hand.is_some() {
            self.doubt("another sound card under a hand");
            return;
        }
        if let Some(ghost) = &mut self.ghost {
            *ghost =
                Runner { lap: ghost.lap, rest: ghost.rest, ..Runner::starting(ghost.place, wanted, now, rise, step) };
        }
        if self.plays() {
            let from = if now < self.full { self.from } else { self.inside(self.deck.place) };
            self.start(from, self.state);
        }
        let there = self.plays().then(|| self.deck.inside());
        if let Some(second) = self.looping.as_mut().and_then(|on| on.second.as_mut()) {
            second.place -= rise as f64 * wanted * step;
            *second = there.unwrap_or(*second);
        }
    }
}
