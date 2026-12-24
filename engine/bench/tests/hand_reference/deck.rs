use super::path::{Path, REST_MS};
use deck_core::{
    Beats, Deck, Frame, GONE_MAX, HAND_ROOM, HEARD_MAX, Hand, KEY_LOCK_BLEND_MS, Loaded, Press, RELEASE_MS, ROOM,
    SILENCE, START_MS, STOP_MS, Stamped, State, Status, TEMPO_MAX, TEMPO_MS, TOUCH_MS, Track, Wheel, frames_in,
    hand_volume, rise, soft,
};
use std::collections::VecDeque;
use std::sync::Arc;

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

/// The same at twice normal speed and more, where the spec allows false notes up to -60 dB.
const FAST: f32 = 1e-3;

/// How close to what isn't decoded a filter may already need it, in track frames. The rules leave the number open.
const REACH: f64 = 600.0;

/// The same for a filter that follows the speed (rule 62).
fn reach(speed: f64) -> f64 {
    REACH * (speed.abs() / 2.0).clamp(1.0, 6.0)
}

/// Whether a filter for this speed can be longer than the whole track. Then it weighs the notes together with the silence
/// before and after them, and the rules don't say what comes out.
fn covers(speed: f64, track: &Track) -> bool {
    speed.abs() > 2.0 && track.len().is_some_and(|len| (len as f64) < 150.0 * speed.abs())
}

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
    /// The deck's own speed comes back in 10 ms, however fast the hand still is, and both add up (rule 59).
    ReleaseAddsUp,
    /// The second part of a release begins with the first one, and not when the hand's speed begins to go (rule 59).
    SecondPartAtOnce,
    /// A hand that is faster than the deck counts with more than the whole speed of the deck (rule 59).
    MoreThanTheDeck,
    /// Only a hand that moves forwards has a second part (rule 59).
    OnlyForwards,
    /// A touch forgets the second part, which then comes under the hand (rule 59).
    SecondPartStays,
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
    /// A sound that is stopped under a hand falls from a volume that stands still (rule 68).
    ConstantFall,
    /// The sound is there at once when the track arrives under the hand (rule 64).
    ArrivesAtOnce,
    /// Before a part that isn't decoded, a hand that lets go gives the sound its full volume back (rule 64).
    LetGoIsLoud,
    /// What was heard during the 2 ms of a start is a place before the starting point (rule 10).
    HeardBeforeStart,
    /// Play counts at the end of the track, while the last movement of the hand still sounds (rule 13).
    PlaysAtEnd,
    /// Loop in counts on a paused deck past the end (rule 27).
    MarksPastEnd,
    /// When the card changes, all presses take effect before the reports (rule 68).
    PressesFirst,
    /// Key lock comes back under the hand, 60 ms after the touch (rule 70).
    LockedUnderHand,
}

impl Mistake {
    pub const ALL: [Mistake; 27] = [
        Mistake::LastPlace,
        Mistake::TooEarly,
        Mistake::TouchGoesBack,
        Mistake::StopsAtOnce,
        Mistake::LastLineOnly,
        Mistake::ReleaseJumps,
        Mistake::ReleaseAddsUp,
        Mistake::SecondPartAtOnce,
        Mistake::MoreThanTheDeck,
        Mistake::OnlyForwards,
        Mistake::SecondPartStays,
        Mistake::AnyRelease,
        Mistake::TotalsAddUp,
        Mistake::VolumeOfHandOnly,
        Mistake::StopsAtEdges,
        Mistake::EndPauses,
        Mistake::PauseGoesBack,
        Mistake::CueUpGoesBack,
        Mistake::LoadKeepsHand,
        Mistake::ConstantFall,
        Mistake::ArrivesAtOnce,
        Mistake::LetGoIsLoud,
        Mistake::HeardBeforeStart,
        Mistake::PlaysAtEnd,
        Mistake::MarksPastEnd,
        Mistake::PressesFirst,
        Mistake::LockedUnderHand,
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
    LetGoSlowerThanTheDeck,
    LetGoFasterThanTheDeck,
    LetGoBackwards,
    LetGoWithItsPlaceOnly,
    TouchBeforeTheSecondPart,
    TouchDuringTheSecondPart,
    TempoBeforeTheReleaseIsOver,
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
    HeardDuringStart,
    LoopInUnderHand,
    ButtonPastEndUnderHand,
    ButtonPastEndAfterRelease,
    ButtonOnEmptyTrack,
    TouchOnEmptyTrack,
    ArrivesInsideTheFall,
    LetGoInsideTheFall,
    FastIntoTheEdge,
    CardWithBothWaiting,
    TouchWithKeyLock,
    LetGoWithKeyLock,
    LoadWithKeyLock,
    TouchAfterKeyLockOff,
}

impl Place {
    pub const ALL: [Place; 48] = [
        Place::TouchPlaying,
        Place::TouchPaused,
        Place::TouchWhileCueHeld,
        Place::TouchDuringStart,
        Place::TouchDuringFall,
        Place::TouchDuringTempoMove,
        Place::TouchDuringRelease,
        Place::TouchBeforeTheHandRests,
        Place::LetGoWhileMoving,
        Place::LetGoSlowerThanTheDeck,
        Place::LetGoFasterThanTheDeck,
        Place::LetGoBackwards,
        Place::LetGoWithItsPlaceOnly,
        Place::TouchBeforeTheSecondPart,
        Place::TouchDuringTheSecondPart,
        Place::TempoBeforeTheReleaseIsOver,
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
        Place::HeardDuringStart,
        Place::LoopInUnderHand,
        Place::ButtonPastEndUnderHand,
        Place::ButtonPastEndAfterRelease,
        Place::ButtonOnEmptyTrack,
        Place::TouchOnEmptyTrack,
        Place::ArrivesInsideTheFall,
        Place::LetGoInsideTheFall,
        Place::FastIntoTheEdge,
        Place::CardWithBothWaiting,
        Place::TouchWithKeyLock,
        Place::LetGoWithKeyLock,
        Place::LoadWithKeyLock,
        Place::TouchAfterKeyLockOff,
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

    /// The speed that is left when it is over.
    fn goes_to(&self) -> f64 {
        if self.touched.is_some() { 0.0 } else { self.change }
    }
}

/// The track arrived under the hand (rule 64). `had` is the part of the volume that it had already, which goes on changing.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    at: u64,
    had: Loud,
    /// The rules leave open how loud it was, because a filter needs some frames more.
    open: bool,
}

/// How close another right deck must be at one output frame.
#[derive(Debug, Clone, Copy)]
pub struct Near {
    /// How far each side may be. 0 is bit for bit.
    pub by: f32,
    pub open: Open,
    /// What is on the deck, at the volume that it would have if everything were decoded, and which part of that it has.
    pub full: [f64; 2],
    pub part: f64,
    /// How much `part` can change until the next output frame.
    pub step: f64,
    /// Changes when something else is on the deck, or when it jumps.
    pub since: u64,
}

/// What the rules leave open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Open {
    Nothing,
    /// Which part of `full` sounds, from 0 to 1. It never jumps.
    Part,
    /// Each side is between these two.
    Between([f64; 2], [f64; 2]),
    /// The rules don't say what each output frame is: with key lock, or on a track that is shorter than the filter. It is at
    /// most this loud.
    Loud(f64),
}

/// The volume of a sound that was stopped under a hand (rule 68), besides its fall.
#[derive(Debug, Clone, Copy)]
struct Loud {
    /// `v`: at the first frame of the fall.
    first: f64,
    /// `c`: how much that is more than at the frame before.
    change: f64,
    /// `L`: how many output frames the change goes on.
    over: f64,
}

impl Loud {
    const FULL: Loud = Loud { first: 1.0, change: 0.0, over: 1.0 };

    fn new(before: f64, first: f64, fall: f64) -> Loud {
        let change = first - before;
        // The whole change is half of `change` times `over`. It must not pass 0 or 1.
        let way = if change > 0.0 { 1.0 - first } else { first };
        let over = if change == 0.0 { fall } else { fall.min(2.0 * way / change.abs()) };
        Loud { first, change, over }
    }

    fn at(&self, k: f64) -> f64 {
        let x = if k < self.over { k / self.over } else { 1.0 };
        self.first + self.change * self.over * (x - x.powi(3) + x.powi(4) / 2.0)
    }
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
    loud: Loud,
    rise_at: u64,
    runs_out: Option<u64>,
    /// The rules leave open how loud it is, because it is near a part that isn't decoded.
    open: bool,
    /// How much of the track was decoded when it began, if that wasn't all.
    edge: f64,
    /// It fell while key lock was in the sound.
    bent: bool,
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
    /// Rule 23a: the beats that were replaced and aren't given back yet, each with the number of tracks loaded before.
    old_beats: VecDeque<Loaded>,
    /// What beats come back with when no track is on the deck.
    empty: Arc<Track>,
    falls: Vec<Fall>,
    state: State,
    /// Rule 58: the place is `anchor`, plus what the deck has played by itself, plus what the path has gone since `way`.
    anchor: f64,
    line: Line,
    /// The touches and releases that aren't over yet. While there is one, `line` is steady.
    changes: Vec<Change>,
    /// The second parts of the releases that aren't over yet.
    seconds: Vec<Second>,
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
    /// When the last touch began.
    touched_at: u64,
    /// When a paused deck last went to a whole frame by itself.
    moved_at: Option<u64>,
    /// Since when the volume rises, and falls because of a hole. `None` while no sound of its own is there.
    rise_at: Option<u64>,
    runs_out: Option<u64>,
    arrived: Option<Arrival>,
    /// At the output frame before this one: the volume under the hand, the part of it that rule 64 leaves, and the speed.
    loud_before: f64,
    part_before: f64,
    speed_before: f64,
    /// When a touch and a release at the same frame took each other away.
    cancelled_at: Option<u64>,
    /// The hand is off, and the volume still changes as in rule 64.
    falls_on: bool,
    /// When the sound last came back after a part that wasn't decoded.
    back_at: Option<u64>,
    /// Until when the sound isn't read directly, because of key lock.
    bent: Option<u64>,
    /// The deck has a grain machine. Without one, key lock is only a switch.
    pub locks: bool,
    /// How far another right deck can be from this place, because the card changed while the hand was on.
    pub slack: f64,
    /// How far the hand went in the reports that waited when the card changed.
    moved_while_waiting: f64,
    /// The marked start of a loop (rule 27).
    mark: Option<u64>,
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
            old_beats: VecDeque::with_capacity(TRACKS),
            empty: Track::from_frames(rate.max(1), &[]),
            falls: Vec::with_capacity(TRACKS),
            state: State::Empty,
            anchor: 0.0,
            line: Line::steady(0, 0.0),
            changes: Vec::with_capacity(TRACKS),
            seconds: Vec::with_capacity(TRACKS),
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
            touched_at: 0,
            moved_at: None,
            rise_at: None,
            runs_out: None,
            arrived: None,
            loud_before: 0.0,
            part_before: 0.0,
            speed_before: 0.0,
            cancelled_at: None,
            falls_on: false,
            back_at: None,
            bent: None,
            locks: false,
            slack: 0.0,
            moved_while_waiting: 0.0,
            mark: None,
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

    pub fn doubt(&mut self, why: &'static str) {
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
        let first = self.changes.iter().map(|change| change.speed(n)).sum::<f64>();
        self.line.speed(n) + first + self.seconds.iter().map(|second| second.speed(n)).sum::<f64>()
    }

    /// How far the deck has gone by itself since `anchor`, in output frames at normal speed.
    fn own_gone(&self, n: u64) -> f64 {
        let first = self.changes.iter().map(|change| change.gone(n)).sum::<f64>();
        self.line.gone(n) + first + self.seconds.iter().map(|second| second.gone(n)).sum::<f64>()
    }

    /// The own speed of the deck begins to go to `to`, along the curve of rule 59. What hasn't finished goes on.
    fn change_to(&mut self, to: f64, over: u64) {
        let now = self.frame;
        if self.line.moves(now) {
            // The speed reached by a move of the tempo counts, and the rest of the move waits.
            self.line = self.line.turn(now, self.line.speed(now), 1);
        }
        let going_to = self.line.to + self.changes.iter().map(|change| change.change).sum::<f64>();
        let change = to - going_to;
        if change == 0.0 {
            return;
        }
        // A touch and a release at the same frame take each other away, so nothing is left to wait for.
        let cancels = |last: &mut Change| (last.at, last.over) == (now, over) && (last.change + change).abs() < 1e-12;
        if self.changes.pop_if(cancels).is_some() {
            self.cancelled_at = Some(now);
        } else {
            self.changes.push(Change { at: now, change, over });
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
        while let Some(i) = self.seconds.iter().position(|second| second.is_over(now)) {
            let done = self.seconds.remove(i);
            let speed = self.line.to + done.goes_to();
            let speed = if (speed - self.wanted()).abs() < 1e-12 { self.wanted() } else { speed };
            self.line = Line { gone: self.line.gone(now) + done.gone(now), ..Line::steady(now, speed) };
        }
    }

    /// Whether no touch or release is on its way any more (rule 59).
    fn is_steady(&self) -> bool {
        self.changes.is_empty() && self.seconds.is_empty()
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
        self.seconds.clear();
        // Nothing that is left of a movement may be heard under the next touch.
        self.path.forget();
        self.way = self.path.last();
        self.following = None;
        self.waits = false;
        self.rise_at = None;
        self.runs_out = None;
        self.arrived = None;
        self.falls_on = false;
        self.back_at = None;
        self.bent = None;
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
        let place = self.place(self.frame);
        let (was, before) = (self.edge_volume(place), self.decoded_volume(place));
        // A filter that needs more frames can have begun its fall when this one hasn't.
        let open = self.near_edge(place) && (self.len, self.decoded) != (len, decoded);
        (self.len, self.decoded) = (len, decoded);
        let by_place = self.following.is_some() || self.falls_on;
        self.arrived = self.arrived.filter(|_| by_place);
        let after = self.edge_volume(place);
        if by_place && (after > was || open) && !self.has(Mistake::ArrivesAtOnce) {
            // Rule 64: it rises over 2 ms from the volume it had, which goes on with its change.
            let had = Loud::new(self.part_before, before, self.ms(STOP_MS) as f64);
            self.arrived = Some(Arrival { at: self.frame, had, open });
            if was > 0.0 && was < 1.0 {
                self.note(Place::ArrivesInsideTheFall);
            }
        }
        let Some(len) = len else { return };
        if self.cue >= len {
            self.cue = 0;
        }
        // Rule 37.
        self.mark = self.mark.filter(|mark| *mark < len);
        // Rule 63: not under a hand, where the real place is kept.
        if !self.plays() && self.following.is_none() && self.anchor > len as f64 {
            self.anchor = len as f64;
        }
    }

    fn at_end(&self) -> bool {
        self.len.is_some_and(|len| self.place(self.frame) >= len as f64)
    }

    /// The same for the buttons. They look at the position that the deck reports, which is cut to the track (rule 63). So a
    /// track without a single frame is always at its end.
    fn paused_at_end(&self) -> bool {
        self.state == State::Paused && (self.at_end() || self.len == Some(0))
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
        self.bent = (self.locks && self.key_lock && !self.fresh).then_some(u64::MAX);
    }

    fn go(&mut self, state: State) {
        self.from = self.place(self.frame);
        self.put(self.from, 0.0);
        self.jumped = self.frame;
        self.state = state;
        self.ended = None;
        self.waits = true;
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
            // Rule 68: at the speed it had. There is no rise under the hand, but one that had begun goes on.
            let speed = self.speed(now);
            let first = self.hand_loud();
            let before = if self.has(Mistake::ConstantFall) { first } else { self.loud_before };
            (Line::steady(now, speed), Loud::new(before, first, self.ms(STOP_MS) as f64))
        } else if self.waits || self.rise_at.is_none() {
            return;
        } else if self.falls_on {
            let over = self.ms(STOP_MS) as f64;
            (self.line_from_here(), Loud::new(self.loud_before, self.hand_loud(), over))
        } else {
            (self.line_from_here(), Loud::FULL)
        };
        // When it comes too near to a part that isn't decoded, it is cut short.
        let runs_into = place + 4.0 * STOP_MS * self.file() / 1000.0 + REACH > self.decoded as f64;
        let fast = place + (line.speed(now) * STOP_MS * self.file() / 1000.0).max(0.0) + reach(line.speed(now));
        let fall = Fall {
            track: self.tracks.len() - 1,
            at: now,
            place,
            line,
            loud,
            rise_at: self.rise_at.unwrap_or(0),
            runs_out: self.runs_out,
            open: self.part_is_open() || self.len.is_none() && (runs_into || fast > self.decoded as f64),
            edge: if self.len.is_none() { self.decoded as f64 } else { f64::INFINITY },
            bent: self.is_bent(),
        };
        self.falls.push(fall);
    }

    /// The line that the deck is on, counted from now.
    fn line_from_here(&self) -> Line {
        let left = (self.line.at + self.line.over).saturating_sub(self.frame).max(1);
        Line { gone: 0.0, ..self.line.turn(self.frame, self.line.to, left) }
    }

    /// The place that was heard at output frame `heard` (rules 10 and 66).
    fn heard_place(&mut self, heard: u64) -> f64 {
        // Rule 10: before the starting point was heard, 2 ms after the last start, it is the starting point. That holds
        // also when a hand came since, and when the deck was paused under it.
        if (self.plays() || self.following.is_some()) && (self.waits || heard < self.full) {
            if self.following.is_some() && heard >= self.jumped {
                self.note(Place::HeardDuringStart);
            }
            if !self.has(Mistake::HeardBeforeStart) || self.waits || self.following.is_none() {
                return self.from;
            }
        }
        if heard < self.jumped && self.following.is_some() {
            self.doubt("a press made before the last jump was heard");
        }
        let heard = heard.max(self.jumped);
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
        self.note_button(&stamped.press);
        match stamped.press {
            Press::Load(loaded) => self.load(loaded),
            Press::Beats(beats) => self.new_beats(beats),
            Press::Play if !deaf => self.play(heard),
            Press::CueDown if !deaf => self.cue_down(heard),
            Press::LoopIn if !deaf => self.loop_in(heard),
            // Rule 29: without a loop, it only forgets the start.
            Press::LoopExit if !deaf => self.mark = None,
            Press::Play | Press::CueDown | Press::LoopIn | Press::LoopExit => {}
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = on,
            Press::KeyLock(on) => self.lock(on),
            Press::Tempo(to) => self.move_tempo(to),
            Press::LoopOut => panic!("the reference deck of the hand has no loops"),
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => todo!("step 5"),
        }
    }

    /// Rule 23a: only the list changes.
    fn new_beats(&mut self, beats: Arc<Beats>) {
        let old = match self.tracks.last_mut() {
            Some(Some(on_deck)) => {
                Loaded { track: on_deck.track.clone(), beats: std::mem::replace(&mut on_deck.beats, beats) }
            }
            _ => Loaded { track: self.empty.clone(), beats },
        };
        self.old_beats.push_back(old);
    }

    fn note_button(&mut self, press: &Press) {
        if !matches!(press, Press::Play | Press::CueDown | Press::LoopIn) || self.state != State::Paused {
            return;
        }
        if self.len == Some(0) {
            self.note(Place::ButtonOnEmptyTrack);
        }
        if self.at_end() && self.following.is_some() {
            let under = self.under_hand();
            self.note(if under { Place::ButtonPastEndUnderHand } else { Place::ButtonPastEndAfterRelease });
        }
    }

    /// Rules 27 and 67.
    fn loop_in(&mut self, heard: u64) {
        if self.state == State::Empty || self.len == Some(0) {
            return;
        }
        if self.paused_at_end() && !self.has(Mistake::MarksPastEnd) {
            return;
        }
        if self.following.is_some() {
            self.note(Place::LoopInUnderHand);
        }
        let place =
            if self.plays() || self.following.is_some() { self.heard_place(heard) } else { self.place(self.frame) };
        if self.state == State::Paused && self.len.is_some_and(|len| place >= len as f64) {
            self.doubt("Loop in on a paused deck that was heard past the end");
        }
        self.set_cue(place);
        self.mark = Some(self.cue);
        if self.state == State::Paused && self.following.is_none() {
            self.stand(self.cue as f64);
        }
    }

    /// Rules 49, 50 and 70. When the machine is ready isn't said, so only the way back to direct reading has an end.
    fn lock(&mut self, on: bool) {
        let was = std::mem::replace(&mut self.key_lock, on);
        if !self.locks || self.following.is_some() || !self.plays() || self.waits || was == on {
            return;
        }
        if !on {
            self.bent = self.bent.map(|_| self.frame + self.ms(KEY_LOCK_BLEND_MS));
        } else if !self.fresh || self.line.to != 1.0 {
            self.bent = Some(u64::MAX);
        }
    }

    fn is_bent(&self) -> bool {
        self.bent.is_some_and(|until| self.frame < until)
    }

    /// Rules 65 to 67 hold until the hand lets go. From then on the buttons do what they always do.
    fn under_hand(&self) -> bool {
        matches!(self.following, Some(Following { released: None }))
    }

    fn play(&mut self, heard: u64) {
        // Rule 65: under the hand, only what happens at the release changes.
        if self.under_hand() {
            self.note(if self.state == State::Playing { Place::PauseUnderHand } else { Place::PlayUnderHand });
            if self.state == State::Paused && self.len == Some(0) {
                // Rule 13. No hand can bring it back from its end.
                return;
            }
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
            // Rule 13, also while the last movement of the hand still sounds.
            State::Paused if self.following.is_some() && self.paused_at_end() && !self.has(Mistake::PlaysAtEnd) => {}
            // That movement still sounds, so there is nothing to start. As at a release.
            State::Paused if self.following.is_some() => {
                self.state = State::Playing;
                // Rule 59: that counts as for a still hand.
                self.retarget(true);
            }
            State::Paused if self.paused_at_end() => {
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
            State::Paused if self.paused_at_end() => {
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
        if self.plays() && !self.under_hand() && !self.seconds.is_empty() {
            self.note(Place::TempoBeforeTheReleaseIsOver);
        }
        if self.tempo_is_free() {
            self.turn_to_tempo();
        }
    }

    /// Whether a move of the tempo counts now. Rule 42: during a start it waits until that is over. Rule 65: under the
    /// hand it waits for the release, and during a release until both of its parts are over.
    fn tempo_is_free(&self) -> bool {
        self.plays() && !self.waits && self.frame >= self.full && !self.under_hand() && self.is_steady()
    }

    /// Rule 41.
    fn turn_to_tempo(&mut self) {
        self.line = self.line.turn(self.frame, self.wanted(), self.ms(TEMPO_MS));
        self.fresh = false;
        if self.locks && self.key_lock && self.following.is_none() {
            self.bent = Some(u64::MAX);
        }
    }

    /// Rule 59: after the release, the deck's own speed goes to the tempo, or to 0 when it doesn't play. Under the hand
    /// it stays 0. A `still` hand has no speed of its own.
    fn retarget(&mut self, still: bool) {
        let Some(Following { released: Some(_) }) = self.following else { return };
        let over = if self.has(Mistake::ReleaseJumps) { 1 } else { self.ms(RELEASE_MS) };
        let (now, wanted) = (self.frame, self.wanted());
        let (hand, rest) = self.path.speed_let_go(now);
        let hand = hand * f64::from(self.rate);
        // `w`: how fast the hand still is, as a part of the deck's own speed, forwards or backwards.
        let part = match self.mistake {
            _ if still || wanted == 0.0 => 0.0,
            Some(Mistake::ReleaseAddsUp) => 0.0,
            Some(Mistake::MoreThanTheDeck) => hand.abs() / wanted,
            Some(Mistake::OnlyForwards) => (hand / wanted).clamp(0.0, 1.0),
            _ => (hand.abs() / wanted).min(1.0),
        };
        self.change_to((1.0 - part) * wanted, over);
        if part > 0.0 {
            let at = now as f64 + if self.has(Mistake::SecondPartAtOnce) { 0.0 } else { self.path.gap };
            self.seconds.push(Second { at, change: part * wanted, over: rest, touched: None });
            self.note_release(hand, wanted);
        }
    }

    fn note_release(&mut self, hand: f64, wanted: f64) {
        if hand < 0.0 {
            self.note(Place::LetGoBackwards);
        } else if hand < 0.9 * wanted {
            self.note(Place::LetGoSlowerThanTheDeck);
        } else if hand > 1.1 * wanted {
            self.note(Place::LetGoFasterThanTheDeck);
        }
    }

    fn load(&mut self, loaded: Loaded) {
        // Rule 22. A paused track that sounds under the hand is heard too.
        if self.plays() || self.held || self.following.is_some() {
            self.deaf_until = self.frame;
        }
        if self.following.is_some() {
            self.note(Place::LoadUnderHand);
        }
        if self.is_bent() {
            self.note(Place::LoadWithKeyLock);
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
        self.mark = None;
        self.slack = 0.0;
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
            if !hand.on && self.plays() && total != self.path.last() {
                self.note(Place::LetGoWithItsPlaceOnly);
            }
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
        if let Some(second) = self.seconds.iter().find(|second| second.touched.is_none()) {
            let begun = second.at < now as f64;
            self.note(if begun { Place::TouchDuringTheSecondPart } else { Place::TouchBeforeTheSecondPart });
        }
        if self.path.runs_down(now) {
            self.note(Place::TouchBeforeTheHandRests);
        }
        if self.at_end() {
            self.note(Place::TouchPastEnd);
        }
        if self.len == Some(0) {
            self.note(Place::TouchOnEmptyTrack);
        }
        if self.is_bent() {
            let goes = self.bent != Some(u64::MAX);
            self.note(if goes { Place::TouchAfterKeyLockOff } else { Place::TouchWithKeyLock });
            // Rule 70: a blend of 10 ms to direct reading.
            self.bent = Some(now + self.ms(KEY_LOCK_BLEND_MS));
        }
        if self.moved_at == Some(now) {
            self.doubt("a touch at the frame at which the last one rests");
        }
        if !self.plays() && self.following.is_none() {
            // The deck was paused before the hand came. What was heard in its last start doesn't count any more.
            self.full = 0;
        }
        (self.touch, self.over) = (touch, false);
        self.touched_at = now;
        self.before = self.path.last();
        if self.following.is_none() {
            // Rule 59: the sound carries on from the place of this moment. A start that waits hasn't begun: the deck stands
            // at its starting point, and the hand takes it from there.
            self.way = self.way_at(now);
            if self.waits {
                // Nothing of it was heard.
                self.full = now;
            }
            // The rules say nothing about a sound that was away because of the decoder, or began to fall because of it. It
            // goes from the volume that it had to the one of rule 64 over 2 ms, so it doesn't click.
            if self.plays() && (self.rise_at.is_none() || self.runs_out.is_some()) {
                let (had, place) = (self.volume(), self.place(now));
                self.rise_at = Some(0);
                self.arrived = None;
                if self.edge_volume(place) > 0.0 {
                    self.arrived = Some(Arrival { at: now, had: Loud::new(had, had, 1.0), open: true });
                }
            }
            (self.waits, self.fresh, self.runs_out, self.falls_on) = (false, false, None, false);
            if self.has(Mistake::TouchGoesBack) && self.plays() {
                self.anchor -= f64::from(self.rate) / 100.0;
            }
        }
        self.ended = None;
        self.following = Some(Following { released: None });
        let over = self.ms(TOUCH_MS);
        if !self.has(Mistake::SecondPartStays) {
            // Rule 59: what is there of a second part, or still comes, is multiplied down to 0.
            for second in self.seconds.iter_mut().filter(|second| second.touched.is_none()) {
                second.touched = Some((now, over));
            }
        }
        self.change_to(0.0, over);
    }

    fn let_go(&mut self) {
        if self.touched_at == self.frame && self.at_end() {
            self.doubt("a touch and its release at the same frame at the end of the track");
        }
        if self.is_bent() {
            self.note(Place::LetGoWithKeyLock);
        }
        let volume = self.edge_volume(self.place(self.frame));
        if volume > 0.0 && volume < 1.0 {
            self.note(Place::LetGoInsideTheFall);
        }
        self.over = true;
        self.following = Some(Following { released: Some(self.frame) });
        self.retarget(false);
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
        let_go && self.is_steady() && self.path.rests(self.frame)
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
                // Rule 64: the volume goes on from where it is.
                self.falls_on = sounds && self.decoded_volume(place) < 1.0 && !self.has(Mistake::LetGoIsLoud);
                // Rule 70. How long the machine takes isn't said.
                if self.locks && self.key_lock {
                    self.bent = Some(u64::MAX);
                }
            } else {
                if self.len.is_some_and(|len| (place - len as f64).abs() < self.slack) {
                    self.doubt("a hand that lets go near the end, after another card");
                }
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
            if self.is_bent() {
                // Rule 54: a stretched sound falls here too.
                self.begin_fall();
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
        if self.falls_on {
            let hole = self.len.is_none() && place >= self.decoded as f64;
            if !hole && self.decoded_volume(place) < 1.0 {
                return;
            }
            self.falls_on = false;
            self.arrived = None;
            if hole {
                self.rise_at = None;
            }
        }
        if self.runs_out.is_some_and(|at| now >= at + self.ms(STOP_MS)) {
            (self.rise_at, self.runs_out) = (None, None);
        }
        if self.rise_at.is_none() {
            if self.ready(place) {
                (self.rise_at, self.back_at) = (Some(now), Some(now));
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

    /// Rule 64: the volume falls over the last 10 ms of the track that is decoded, and over 10 ms of time when the hand is
    /// faster than normal speed.
    fn decoded_volume(&self, place: f64) -> f64 {
        let whole = self.edge_volume(place);
        self.arrived.map_or(whole, |track| {
            let had = track.had.at((self.frame - track.at) as f64);
            had + (whole - had) * self.risen(track.at, self.frame)
        })
    }

    fn edge_volume(&self, place: f64) -> f64 {
        if self.len.is_some() {
            return 1.0;
        }
        soft((self.decoded as f64 - place) / self.fall_way())
    }

    /// How many track frames the fall of rule 64 takes.
    fn fall_way(&self) -> f64 {
        STOP_MS * self.file() / 1000.0 * self.speed(self.frame).abs().max(1.0)
    }

    /// Whether a filter can already need what isn't decoded, or the volume already falls because of it.
    fn near_edge(&self, place: f64) -> bool {
        let edge = self.decoded as f64;
        self.len.is_none() && place < edge && place + self.fall_way() + reach(self.speed(self.frame)) > edge
    }

    /// Whether the rules leave it open which part of the full volume the deck has now.
    fn part_is_open(&self) -> bool {
        let n = self.frame;
        self.arrived.is_some_and(|track| track.open && n < track.at + self.ms(START_MS))
            || self.back_at.is_some_and(|at| n < at + REACH as u64)
            || self.runs_out.is_some()
            || self.near_edge(self.place(n))
    }

    /// Rules 61 and 64: the volume under a hand.
    fn hand_loud(&self) -> f64 {
        let n = self.frame;
        let speed = if self.has(Mistake::VolumeOfHandOnly) { self.hand_speed(n) } else { self.speed(n) };
        hand_volume(speed) * self.decoded_volume(self.place(n))
    }

    /// The volume of what is on the deck now.
    fn volume(&self) -> f64 {
        let n = self.frame;
        if self.following.is_some() {
            return self.hand_loud() * self.rise_at.map_or(1.0, |at| self.risen(at, n));
        }
        match self.rise_at {
            Some(at) if self.falls_on => self.decoded_volume(self.place(n)) * self.risen(at, n),
            Some(at) if self.plays() && !self.waits => {
                self.risen(at, n) * self.runs_out.map_or(1.0, |fall| self.fallen(fall, n))
            }
            _ => 0.0,
        }
    }

    /// The volume that the deck would have if everything were decoded.
    fn full_volume(&self) -> f64 {
        if self.following.is_some() {
            let speed =
                if self.has(Mistake::VolumeOfHandOnly) { self.hand_speed(self.frame) } else { self.speed(self.frame) };
            return hand_volume(speed);
        }
        if self.plays() && !self.waits { 1.0 } else { 0.0 }
    }

    /// Everything that sounds at the next output frame (rule 6), and how close another right deck must be.
    fn sound(&self) -> (Frame, Near) {
        let n = self.frame;
        let times = |frame: [f64; 2], volume: f64| frame.map(|side| side * volume);
        let add = |a: [f64; 2], b: [f64; 2]| [a[0] + b[0], a[1] + b[1]];
        let sounds = |track: usize, place: f64, volume: f64| match self.tracks.get(track) {
            Some(Some(loaded)) if volume > 0.0 => read(&loaded.track, place),
            _ => [0.0; 2],
        };
        // The mistake: another sound than the one at this place.
        let sounds = |track: usize, place: f64, volume: f64| {
            let wrong = self.has(Mistake::LockedUnderHand) && self.following.is_some() && self.is_bent();
            sounds(track, if wrong { place - 200.0 } else { place }, volume)
        };
        let (volume, full_volume) = (self.volume(), self.full_volume());
        let full = match self.tracks.len().checked_sub(1) {
            Some(last) => times(sounds(last, self.place(n), full_volume), full_volume),
            None => [0.0; 2],
        };
        let part = if full_volume > 0.0 { volume / full_volume } else { 0.0 };
        let mut sum = times(full, part);
        // The least and the most that can sound, and how loud all of it is.
        let (mut low, mut high, mut loud) = (sum, sum, 0.0);
        let mut widen = |frame: [f64; 2]| {
            low = [0, 1].map(|side| low[side] + frame[side].min(0.0));
            high = [0, 1].map(|side| high[side] + frame[side].max(0.0));
        };
        let part_is_open = self.part_is_open();
        if part_is_open {
            widen(times(full, -part));
            widen(times(full, 1.0 - part));
        }
        let covered = |track: usize, speed: f64| {
            self.tracks.get(track).and_then(Option::as_ref).is_some_and(|loaded| covers(speed, &loaded.track))
        };
        let last = self.tracks.len().saturating_sub(1);
        let own = self.is_bent() || full_volume > 0.0 && covered(last, self.speed(n));
        let (mut between, mut bent) = (false, own);
        if bent {
            loud += if part_is_open { full_volume } else { volume };
        }
        for fall in self.falls.iter().filter(|fall| fall.rise_at != fall.at) {
            let most = self.risen(fall.rise_at, n)
                * self.fallen(fall.at, n)
                * fall.runs_out.map_or(1.0, |at| self.fallen(at, n));
            let volume = fall.loud.at((n - fall.at) as f64) * most;
            let file = self.tracks[fall.track].as_ref().map_or(1, |loaded| loaded.track.rate());
            let place = fall.place + fall.line.gone(n) * f64::from(file) / f64::from(self.rate);
            let frame = sounds(fall.track, place, most);
            sum = add(sum, times(frame, volume));
            if fall.open {
                between = true;
                widen(times(frame, most));
            } else {
                widen(times(frame, volume));
            }
            // Rule 24: a fall that has no room is cut short, and that can click.
            let cut = most > 0.0 && place + reach(fall.line.speed(n)) > fall.edge;
            bent |= fall.bent || cut || covered(fall.track, fall.line.speed(n));
            loud += if fall.open { most } else { volume };
        }
        if bent && !own {
            loud += if part_is_open { full_volume } else { volume };
        }
        let still = self.falls.is_empty() && volume == 0.0 && !part_is_open;
        let same_rate = self.file() == f64::from(self.rate);
        let exact = self.fresh && same_rate && self.falls.is_empty() && volume == 1.0 && !part_is_open;
        let speeds = self.falls.iter().map(|fall| fall.line.speed(n)).chain([self.speed(n)]);
        let fastest = speeds.map(f64::abs).fold(0.0, f64::max);
        let near = Near {
            by: match fastest {
                _ if !bent && (still || exact) => 0.0,
                _ if fastest >= 2.0 => FAST,
                _ => FILTERED,
            },
            open: match (bent, between, part_is_open) {
                (true, ..) => Open::Loud(loud),
                (_, true, _) => Open::Between(low, high),
                (_, _, true) => Open::Part,
                _ => Open::Nothing,
            },
            full,
            part,
            step: self.part_step(),
            since: self.jumped,
        };
        (sum.map(|side| side as f32), near)
    }

    /// How much the part of the full volume can change in one output frame: along the curve of rule 64 while the speed
    /// changes too, or in a rise or a fall. A half more, because the filter of another deck needs other frames.
    fn part_step(&self) -> f64 {
        let speed = self.speed(self.frame);
        let of_place = 1.875 / self.ms(STOP_MS) as f64;
        let of_speed = 1.875 * (speed - self.speed_before).abs() / speed.abs().max(1.0);
        let rises = [self.rise_at, self.arrived.map(|track| track.at)];
        let rises = rises.iter().flatten().any(|at| self.frame <= at + self.ms(START_MS)) || self.following.is_none();
        let steepest = self.up.windows(2).map(|two| f64::from(two[1] - two[0])).fold(0.0, f64::max);
        1.5 * (of_place + of_speed + if rises { steepest } else { 0.0 })
    }

    /// Rule 24: the decoder is looked at once in each block.
    pub fn begin_block(&mut self) {
        self.look();
        self.settle();
    }

    /// Makes one output frame, and says how close another right deck must be.
    pub fn step(&mut self) -> (Frame, Near) {
        self.before_frame();
        let (sound, near) = self.sound();
        self.watch();
        let place = if self.waits { self.from } else { self.place(self.frame) };
        self.places.push(place);
        (self.loud_before, self.speed_before) = (self.hand_loud(), self.speed(self.frame));
        self.part_before = self.decoded_volume(self.place(self.frame));
        self.frame += 1;
        let (now, fall) = (self.frame, self.ms(STOP_MS));
        self.falls.retain(|one| now < one.at + fall);
        self.settle();
        (sound, near)
    }

    /// Whether the rules leave it open if the track still follows the hand. After a touch and a release at the same frame,
    /// another deck can wait until the 10 ms of the release are over.
    pub fn hand_is_open(&self) -> bool {
        self.cancelled_at.is_some_and(|at| self.frame <= at + self.ms(RELEASE_MS))
    }

    /// Whether the track just ended or is just about to end, so that `slack` decides if it has.
    pub fn is_near_the_end(&self) -> bool {
        let place = self.place(self.frame);
        let near = self.len.is_some_and(|len| place != len as f64 && (place - len as f64).abs() < self.slack);
        let since = self.slack * f64::from(self.rate) / self.file() * 2.0;
        near || self.ended.is_some_and(|ended| ((self.frame - ended.0) as f64) < since)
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
        let volume = self.edge_volume(place);
        if (2.0..8.0).contains(&speed) && volume > 0.0 && volume < 1.0 {
            self.note(Place::FastIntoTheEdge);
        }
        if self.has(Mistake::LockedUnderHand) && self.locks && self.key_lock && n == self.touched_at + self.ms(70.0) {
            self.bent = Some(u64::MAX);
        }
        if speed.abs() > 12.0 {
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
            mark: self.mark,
            looping: None,
            loop_beats: None,
            slip: false,
            ghost: None,
            missing: self.missing,
        }
    }

    /// Rules 23 and 23a.
    fn take_back(&mut self) -> Option<Loaded> {
        // Beats have no fall, so they wait for nothing.
        if let Some(beats) = self.old_beats.pop_front() {
            return Some(beats);
        }
        let old = self.tracks.len().saturating_sub(1);
        let falls = &self.falls;
        let done = |i: usize| !falls.iter().any(|fall| fall.track == i);
        // In order: a newer one that is silent already waits for an older one that still falls.
        let oldest = self.tracks.iter_mut().enumerate().take(old).find(|(_, slot)| slot.is_some());
        oldest.filter(|(i, _)| done(*i))?.1.take()
    }

    /// Rules 26 and 68.
    fn set_rate(&mut self, rate: u32) {
        let now = self.frame;
        if !self.presses.is_empty() && !self.reports.is_empty() {
            self.note(Place::CardWithBothWaiting);
        }
        self.slack = 2.0;
        // How far a deck goes by itself while a touch or a release is on its way, at most.
        let change = 0.6 * TOUCH_MS / 1000.0 * (1.0 + TEMPO_MAX) * self.file();
        let second = (1.0 + TEMPO_MAX) * (self.path.gap + self.path.rest) / f64::from(self.rate) * self.file();
        self.slack += change * self.changes.len() as f64 + second * self.seconds.len() as f64;
        // What waits takes effect in the order of `at`, and at the same frame presses are done first (rule 55).
        loop {
            let hand = self.reports.front().map(|hand| hand.at);
            let press_first = |press: &Stamped| hand.is_none_or(|hand| press.at <= hand);
            if self.presses.front().is_some_and(|press| press_first(press) || self.has(Mistake::PressesFirst)) {
                let Some(next) = self.presses.pop_front() else { break };
                self.take_press(next);
            } else if let Some(next) = self.reports.pop_front() {
                let (touch, before) = (self.touch, self.path.last());
                self.take_report(next);
                if touch != self.touch || !next.on {
                    self.slack += change;
                }
                // The rules don't say what the speed of a hand is whose reports count all at once.
                let (gap, longer) = (self.path.gap, (self.path.rest - self.path.smooth) / 2.0);
                self.moved_while_waiting += (self.path.last() - before).abs();
                if !next.on {
                    self.slack += self.moved_while_waiting * (1.0 + longer / gap) * self.file();
                    // So it is open too how much of the deck's own speed comes back later.
                    self.slack += if self.moved_while_waiting > 0.0 { second } else { 0.0 };
                }
            } else {
                break;
            }
        }
        self.moved_while_waiting = 0.0;
        self.last_press = self.last_press.min(now);
        self.last_report = self.last_report.min(now);
        self.falls.clear();
        let place = self.place(now);
        let ratio = f64::from(rate) / f64::from(self.rate);
        let frames = |frames: u64| (frames as f64 * ratio).round() as u64;
        let line = self.line_from_here();
        self.line = Line { over: frames(line.over).max(1), ..line };
        for change in &mut self.changes {
            let gone = frames(now - change.at);
            *change = Change { at: now.saturating_sub(gone), over: frames(change.over).max(1), ..*change };
        }
        for second in &mut self.seconds {
            let touched = second.touched.map(|(at, over)| (now.saturating_sub(frames(now - at)), frames(over).max(1)));
            let at = now as f64 + (second.at - now as f64) * ratio;
            *second = Second { at, over: second.over * ratio, touched, ..*second };
        }
        self.path.other_rate(now, ratio);
        self.rate = rate;
        self.up = rise(frames_in(START_MS, rate) as usize);
        self.down = rise(frames_in(STOP_MS, rate) as usize);
        self.jumped = now;
        if self.following.is_some() {
            // The hand stays on, and the track stays where it is.
            self.full = self.full.min(now);
            (self.rise_at, self.arrived) = (self.rise_at.map(|_| 0), None);
            self.anchor += place - self.place(now);
        } else if self.plays() {
            // A new start, from a whole frame.
            let place = if self.waits || now < self.full { self.from } else { place };
            self.put(self.inside(place), 0.0);
            self.go(self.state);
        }
    }
}
