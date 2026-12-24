//! What the reference deck does with loops: "Exact rules: loops" in `engine/SPEC.md`, with the number of each rule.
//!
//! A [`Path`] is everything from one start to its stop. Without a jump, output frame `n` belongs to the *straight place*
//! [`Reference::straight`]. A lap plays the straight place minus a whole number of track frames, its *offset*. The path keeps
//! the list of its blends, and each one goes from one offset to another. The sound and the position at any output frame
//! come from that list alone.
//!
//! Where the rules can be read in two ways, `loop_rules.rs` says which one is taken here, and why.

use super::{Going, HAIR, Reference};
use deck_core::{LOOP_MS, LOOP_SHORT_MS, Loop, State, blend_at};

/// The shortest loop, in seconds (rule 28).
const SHORTEST: f64 = 0.010;
/// Places closer than this are the same place, as for [`deck_core::Beats::nearest`].
pub(super) const SAME: f64 = 1e-3;

/// One start of the deck and what the loops made of it.
#[derive(Debug, Clone, Copy)]
pub struct Path {
    /// Which track, counted from 0.
    pub track: usize,
    /// The rate of the file and of the card.
    pub file: u32,
    pub card: u32,
    /// The starting point, a whole track frame, and the output frame where it sounds.
    pub from: f64,
    pub full: u64,
    /// Its blends are `first..last` in the list of the deck, and so are its moves of the tempo.
    pub first: usize,
    pub last: usize,
    pub first_leg: usize,
    pub last_leg: usize,
}

/// One jump of a loop, or the way back after a late Exit (rules 29 and 31).
#[derive(Debug, Clone, Copy)]
pub struct Blend {
    /// The first output frame where both laps sound, and the first where only the new one does.
    pub at: u64,
    pub until: u64,
    /// The offsets of the old lap and of the new one.
    pub old: u64,
    pub new: u64,
    /// The start of the loop. `None` on the way back after a late Exit.
    pub start: Option<u64>,
    /// Where the blend that this one multiplies begins and ends, like `at` and `until` (rule 29).
    pub under: Option<(u64, u64)>,
    /// From this output frame on, only the new lap sounds, because the old one was silent (rule 37).
    pub alone: u64,
}

impl Blend {
    pub(super) fn new(at: u64, until: u64, old: u64, new: u64, start: Option<u64>) -> Blend {
        Blend { at, until, old, new, start, under: None, alone: u64::MAX }
    }

    /// The volumes of the old lap and of the new one at output frame `n`, which is not before `at`.
    fn volumes(&self, n: u64) -> [f64; 2] {
        if n >= self.alone {
            return [0.0, 1.0];
        }
        let volumes = |at: u64, until: u64| blend_at((n - at) as usize, (until - at) as usize).map(f64::from);
        let [old, new] = volumes(self.at, self.until);
        // Rule 29: on the way back, the old lap is the one that was still rising. The other one has the rest.
        self.under.map_or([old, new], |(at, until)| {
            let old = volumes(at, until)[1] * old;
            [old, 1.0 - old]
        })
    }
}

/// The laps that sound at an output frame, each with its offset and its volume.
pub type Laps = [(u64, f64); 2];

/// The loop that is on.
#[derive(Debug, Clone, Copy)]
pub struct Looping {
    pub shape: Loop,
    /// Whether both ends are simple fractions, so that no last digit can be wrong.
    pub simple: bool,
    /// Rule 74: how many beats it is long, when rule 28 counted them.
    pub beats: Option<f64>,
    /// The output frame where Loop out took effect.
    pub on_at: u64,
}

impl Looping {
    /// The first track frame that belongs to the next lap. Every rule that says "the end" of the loop means this frame
    /// here. See `loop_rules.rs` for the reason.
    pub fn next_lap(&self) -> f64 {
        (self.shape.start + self.shape.behind(1)) as f64
    }

    /// Rule 34: whether a deck at this place is inside the loop.
    pub fn has(&self, place: f64) -> bool {
        place >= self.shape.start as f64 && place < self.next_lap()
    }

    /// Rule 34: whether the loop stays on when the position goes to this cue point.
    pub fn keeps(&self, cue: u64) -> bool {
        cue as f64 + 1.0 < self.next_lap()
    }
}

/// Where a playing deck is among its laps.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lap {
    /// The offset of the newest lap that sounds.
    pub offset: u64,
    /// The offset of lap 0 of the loop that is on, and the number of the newest lap.
    pub base: u64,
    pub number: u64,
    /// Rule 77: the fraction that is carried on to the laps of this loop, or of the next one.
    pub rest: f64,
    /// While a way back waits: what `rest` is if a new loop cancels it.
    pub rest_here: f64,
    /// Rule 29: the offset to go back to, and the loop that was left.
    pub back: Option<(u64, Looping)>,
}

/// A way back that a new loop cancelled at output frame `at`.
#[derive(Debug, Clone, Copy)]
pub struct Cancelled {
    pub path: usize,
    pub offset: u64,
    pub at: u64,
}

/// The start that Loop in marked: the whole frame, and the place with its fraction (rule 28).
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub start: u64,
    pub exact: f64,
}

/// What happened in a script. The random scripts count these, to know that they reach the difficult places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Event {
    Blend,
    LateOut,
    SeveralLapsLate,
    ShortBlend,
    BlendCutShort,
    BlendAfterBlend,
    BlendEndsWithTheFile,
    FractionCarried,
    RestCarried,
    ExitDuringBlend,
    ExitGoesBack,
    ExitTurnsBlendBack,
    PauseDuringBlend,
    PauseInEarlierLap,
    CueDuringBlend,
    CueKeepsLoop,
    CueEndsLoop,
    LoadDuringLoop,
    CardDuringLoop,
    CardDuringBlend,
    OutWhilePaused,
    OutWithoutRoom,
    OutWithoutBeat,
    OutOffTheBeat,
    /// The start is before the first beat of the list, or the end after the last one.
    OutPastTheBeats,
    FewerBeats,
    EndAfterTrack,
    HoleInLoop,
    BackAlone,
    LoopCutByLength,
    PressAfterWayBack,
    CueOnTheEnd,
    CueOnTheTrackEnd,
    OtherBlendLength,
    FoldedOntoNextLap,
    CardDuringWayBack,
    MoveDuringStart,
    MoveDuringMove,
    MoveDuringBlend,
    MoveDuringFall,
    HeardBeforeMove,
    EndAtOtherSpeed,
    JumpAtOtherSpeed,
    StretchedStart,
    TempoLeavesZero,
    MoveStretched,
    KeyLockOn,
    KeyLockOff,
    KeyLockDuringBlend,
    JumpStretched,
    LateJumpStretched,
    StopStretched,
    EndStretched,
}

/// Every event.
pub const EVENTS: [Event; 53] = [
    Event::Blend,
    Event::LateOut,
    Event::SeveralLapsLate,
    Event::ShortBlend,
    Event::BlendCutShort,
    Event::BlendAfterBlend,
    Event::BlendEndsWithTheFile,
    Event::FractionCarried,
    Event::RestCarried,
    Event::ExitDuringBlend,
    Event::ExitGoesBack,
    Event::ExitTurnsBlendBack,
    Event::PauseDuringBlend,
    Event::PauseInEarlierLap,
    Event::CueDuringBlend,
    Event::CueKeepsLoop,
    Event::CueEndsLoop,
    Event::LoadDuringLoop,
    Event::CardDuringLoop,
    Event::CardDuringBlend,
    Event::OutWhilePaused,
    Event::OutWithoutRoom,
    Event::OutWithoutBeat,
    Event::OutOffTheBeat,
    Event::OutPastTheBeats,
    Event::FewerBeats,
    Event::EndAfterTrack,
    Event::HoleInLoop,
    Event::BackAlone,
    Event::LoopCutByLength,
    Event::PressAfterWayBack,
    Event::CueOnTheEnd,
    Event::CueOnTheTrackEnd,
    Event::OtherBlendLength,
    Event::FoldedOntoNextLap,
    Event::CardDuringWayBack,
    Event::MoveDuringStart,
    Event::MoveDuringMove,
    Event::MoveDuringBlend,
    Event::MoveDuringFall,
    Event::HeardBeforeMove,
    Event::EndAtOtherSpeed,
    Event::JumpAtOtherSpeed,
    Event::StretchedStart,
    Event::TempoLeavesZero,
    Event::MoveStretched,
    Event::KeyLockOn,
    Event::KeyLockOff,
    Event::KeyLockDuringBlend,
    Event::JumpStretched,
    Event::LateJumpStretched,
    Event::StopStretched,
    Event::EndStretched,
];

/// A mistake that the tests of the tests put in on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Planted {
    /// Every lap begins one frame early.
    OneEarly,
    /// The fraction of the length is lost at each lap.
    Drift,
    /// What is left when a loop ends is dropped (rule 77).
    RestDropped,
    /// A late Loop out lands on the start.
    LateOnStart,
    /// Exit jumps ahead by one lap, also when the lap that plays is the one that was heard.
    ExitJumps,
    /// Exit never goes back to the lap that was heard.
    ExitStays,
    /// Exit waits for the end of a blend that leaves the lap that was heard.
    ExitWaits,
    /// The blend begins at the jump instead of ending there.
    BlendAfter,
    /// A blend that begins late always lasts as long as any other, and runs into the first kick.
    NeverShort,
    /// A new track doesn't forget the loop.
    LoadKeepsLoop,
    /// A pause takes the lap that is made for the lap that was heard.
    PauseInNewestLap,
    /// With quantize, a loop ends on a beat, also when its start isn't on one.
    EndOnBeat,
    /// With quantize, a loop that has one beat too many for the track isn't made at all.
    NeverFewerBeats,
    /// After an Exit that goes back, a press still means the lap that was heard before it.
    HeardInLeftLap,
    /// With quantize, a Cue in a loop takes the beat that ends it, and the loop is off.
    CueTakesTheEnd,
    /// The length of the blend can't be changed.
    BlendStays,
    /// The way back after an Exit has the length that is set for a jump.
    WayBackAsSet,
    /// A pause can stand on the first frame of the next lap, when that lap is one frame longer.
    FoldedOnce,
    /// Another card forgets a way back that waits.
    CardForgetsWayBack,
    /// The new speed holds at once, without the 10 ms.
    MoveAtOnce,
    /// The place is calculated from the start with the new speed, so it jumps.
    MoveJumps,
    /// A move also changes a sound that falls.
    MoveTouchesFall,
    /// What was heard is calculated with the speed of now.
    HeardAtNewSpeed,
    /// Half a short loop is counted at the speed of now.
    BlendAtThisSpeed,
    /// Key lock moves the position a little.
    KeyLockMoves,
    /// A new track puts the tempo back to 0.
    LoadForgetsTempo,
}

impl Reference {
    pub(super) fn note(&self, event: Event) {
        // What happens after a doubt isn't compared with another deck.
        if self.unsure.get().is_none() {
            self.seen.set(self.seen.get() | 1 << event as u64);
        }
    }

    /// Whether this happened since the deck was made.
    pub fn saw(&self, event: Event) -> bool {
        self.seen.get() & 1 << event as u64 != 0
    }

    pub(super) fn has(&self, mistake: Planted) -> bool {
        self.planted == Some(mistake)
    }

    /// Rules 30 and 77: `O(k)`, how many whole track frames lap `k` lies behind lap 0.
    fn behind(&self, on: &Looping, rest: f64, lap: u64) -> u64 {
        // The rest is half a frame at most, so lap 0 is always the lap that plays.
        if lap == 0 {
            return 0;
        }
        let exact = lap as f64 * on.shape.length + rest;
        let simple = on.simple && (rest * 1024.0).fract() == 0.0;
        if !simple && (exact.fract() - 0.5).abs() < HAIR {
            self.doubt("a lap ends exactly between two frames");
        }
        if self.has(Planted::Drift) {
            return lap * on.shape.length.round() as u64;
        }
        (exact + 0.5).floor() as u64
    }

    /// Rule 77: what is left at lap `number` of the loop that is on.
    fn left_at(&self, on: &Looping, lap: Lap, number: u64) -> f64 {
        if self.has(Planted::RestDropped) || self.has(Planted::Drift) {
            return 0.0;
        }
        number as f64 * on.shape.length + lap.rest - self.behind(on, lap.rest, number) as f64
    }

    /// The last blend of a path that has begun at output frame `n`.
    pub(super) fn blend_at(&self, path: &Path, n: u64) -> Option<&Blend> {
        let blends = self.blends.get(path.first..path.last)?;
        blends.get(blends.partition_point(|blend| blend.at <= n).checked_sub(1)?)
    }

    /// Rule 31: what sounds at output frame `n`.
    pub(super) fn laps_at(&self, path: &Path, n: u64) -> Laps {
        let Some(blend) = self.blend_at(path, n) else { return [(0, 0.0), (0, 1.0)] };
        let [old, new] = blend.volumes(n);
        [(blend.old, old), (blend.new, new)]
    }

    /// Rule 32: the offset of the lap that gives the position at output frame `n`.
    fn offset_at(&self, path: &Path, n: u64) -> u64 {
        self.blend_at(path, n).map_or(0, |blend| self.offset_in(path, blend, n))
    }

    fn offset_in(&self, path: &Path, blend: &Blend, n: u64) -> u64 {
        // A slower tempo can move `J` to after the end of the blend, and the position still goes over at `J`.
        let begun = blend.start.is_none_or(|start| {
            let past = self.straight(path, n) - (start + blend.new) as f64;
            if past.abs() < HAIR && !self.exact_step(path) {
                self.doubt("a lap begins exactly on an output frame, and the rates differ");
            }
            past >= 0.0
        });
        if begun { blend.new } else { blend.old }
    }

    /// The place at output frame `n`, once the start is over.
    pub(super) fn lap_place(&self, path: &Path, n: u64) -> f64 {
        self.straight(path, n) - self.offset_at(path, n) as f64
    }

    /// The jump that begins at output frame `n`, if one does, and where the deck is among its laps from then on.
    pub(super) fn next_blend(&self, path: &Path, lap: Lap, n: u64) -> Option<(Blend, Lap)> {
        // Rule 31: never two blends at once.
        if self.blend_until(path, n).is_some() {
            return None;
        }
        // Rule 29.
        if let Some((offset, left)) = lap.back {
            let frames = self.way_back_frames(path, &left, n);
            let blend = Blend::new(n, n + frames, lap.offset, offset, None);
            return Some((blend, Lap { offset, back: None, ..lap }));
        }
        let on = self.looping?;
        let frames = self.blend_frames(path, &on, n);
        // Rule 30: the output frame `J` is the first one whose straight place is not before the start of the lap.
        let early = f64::from(u8::from(self.has(Planted::OneEarly)));
        let begins =
            |lap_number: u64| (on.shape.start + lap.base + self.behind(&on, lap.rest, lap_number)) as f64 - early;
        let not_before = |n: u64, begin: f64| {
            let place = self.straight(path, n);
            if (place - begin).abs() < HAIR && !self.exact_step(path) {
                self.doubt("a lap begins exactly on an output frame, and the rates differ");
            }
            place >= begin
        };
        // Rule 31: a blend that ends at `J` begins at `J - B`.
        let ahead = if self.has(Planted::BlendAfter) { 0 } else { frames };
        if !not_before(n + ahead, begins(lap.number + 1)) {
            return None;
        }
        // Rule 31: at least the lap after this one, and the last one that has begun.
        let mut number = lap.number + 1;
        while not_before(n, begins(number + 1)) {
            number += 1;
            self.note(Event::SeveralLapsLate);
        }
        let mut offset = lap.base + self.behind(&on, lap.rest, number);
        if self.has(Planted::LateOnStart) && self.straight(path, n) >= begins(number) {
            offset = self.straight(path, n) as u64 - on.shape.start;
        }
        // Rule 31: a blend that begins too late for `B` frames still ends at `J`, or a little later if `J` is very near.
        // At `J` or after it, there is nothing left to end at.
        let jump = (n..n + frames).find(|m| not_before(*m, begins(lap.number + 1))).unwrap_or(n + frames);
        let short = self.shortest_blend();
        let mut until = match jump {
            _ if self.has(Planted::NeverShort) || jump == n => n + frames,
            _ => jump.max(n + short).min(n + frames),
        };
        if until < n + frames {
            self.note(Event::BlendCutShort);
        } else if jump < n + short {
            // Rule 31: a late blend ends where the old lap has no more file, if that leaves enough.
            let over = |margin: f64| {
                let missing = (self.decoded + lap.offset) as f64 - margin;
                (n..until).find(|m| not_before(*m, missing)).unwrap_or(until)
            };
            // After the last frame of the track comes silence, and that is known.
            if self.len.is_none() && over(0.0) != over(self.margin()) {
                self.doubt(
                    "a late blend near the end of the decoded part, and the rules don't say how much a filter needs",
                );
            }
            let over = over(0.0);
            if over < until && over >= n + short {
                self.note(Event::BlendEndsWithTheFile);
                until = over;
            }
        }
        let blend = Blend::new(n, until, lap.offset, offset, Some(on.shape.start));
        Some((blend, Lap { offset, number, ..lap }))
    }

    /// The first output frame of the next blend, on the line known now, when it comes within `most` output frames.
    pub(super) fn next_blend_at(&self, going: &Going, most: u64) -> Option<u64> {
        let path = &self.paths[going.path?];
        let from = self.blend_until(path, self.frame).unwrap_or(self.frame);
        if going.lap.back.is_some() {
            return Some(from);
        }
        let on = self.looping?;
        let begin = (on.shape.start + going.lap.base + self.behind(&on, going.lap.rest, going.lap.number + 1)) as f64;
        let frames = self.blend_frames(path, &on, from);
        (from..from + most).find(|n| self.straight(path, n + frames) >= begin)
    }

    /// Rules 29 and 31: the output frames of `LOOP_SHORT_MS`.
    fn shortest_blend(&self) -> u64 {
        (LOOP_SHORT_MS * f64::from(self.rate) / 1000.0).floor() as u64
    }

    /// Rules 31 and 46: `B`, how many output frames the blend at a jump lasts.
    fn blend_frames(&self, path: &Path, on: &Looping, n: u64) -> u64 {
        self.frames_or_half(self.loop_blend, path, on, n)
    }

    /// Rule 29: how many output frames a way back lasts, but for the one that doesn't wait.
    pub(super) fn way_back_frames(&self, path: &Path, left: &Looping, n: u64) -> u64 {
        let ms = if self.has(Planted::WayBackAsSet) { self.loop_blend } else { LOOP_SHORT_MS };
        self.frames_or_half(ms, path, left, n)
    }

    /// This many milliseconds in output frames, or half the loop, counted at normal speed.
    fn frames_or_half(&self, ms: f64, path: &Path, on: &Looping, n: u64) -> u64 {
        let usual = ms * f64::from(self.rate) / 1000.0;
        let exact = on.simple && exact_step(path.file, path.card);
        let normal = on.shape.length * f64::from(path.card) / (2.0 * f64::from(path.file));
        let half = if self.has(Planted::BlendAtThisSpeed) { normal / self.goal_at(path, n) } else { normal };
        if half < usual {
            self.note(Event::ShortBlend);
            if (half - half.round()).abs() < HAIR && !exact {
                self.doubt("half a loop is exactly a whole number of output frames");
            }
        }
        usual.min(half).floor() as u64
    }

    fn exact_step(&self, path: &Path) -> bool {
        exact_step(path.file, path.card) && self.always_normal(path, u64::MAX)
    }

    /// The place at output frame `n` when a jump begins there.
    pub(super) fn next_place(&self, path: &Path, lap: Lap, n: u64) -> Option<f64> {
        let (blend, _) = self.next_blend(path, lap, n)?;
        Some(self.straight(path, n) - self.offset_in(path, &blend, n) as f64)
    }

    /// Where the blend ends that is going on at output frame `n`.
    pub(super) fn blend_until(&self, path: &Path, n: u64) -> Option<u64> {
        self.blend_at(path, n).map(|blend| blend.until).filter(|until| *until > n)
    }

    /// Whether two laps sound at the next output frame, before any press there.
    pub(super) fn blending(&self) -> bool {
        let path = self.going.and_then(|going| going.path).map(|index| &self.paths[index]);
        path.is_some_and(|path| self.blend_until(path, self.frame).is_some())
    }

    /// Rule 29: the offset of the lap that the deck went back to after output frame `n`, or that it still has to go back to.
    /// Rule 28: also when a new loop cancelled that. What was heard at `n` counts as a place on that lap, unless it was an
    /// even earlier one.
    pub(super) fn went_back(&self, going: &Going, path: &Path, n: u64) -> Option<u64> {
        let blends = &self.blends[path.first..path.last];
        let later = blends.iter().filter(|blend| blend.start.is_none() && blend.at > n).map(|blend| blend.new);
        let cancelled = self.cancelled.iter().filter(|c| Some(c.path) == going.path && c.at > n).map(|c| c.offset);
        later
            .chain(going.lap.back.map(|back| back.0))
            .chain(cancelled)
            .min()
            .filter(|offset| *offset < self.offset_at(path, n))
    }

    /// Counts what the owner paused.
    pub(super) fn note_pause(&self, heard: u64) {
        if self.blending() {
            self.note(Event::PauseDuringBlend);
        }
        if let Some(going) = self.going
            && let Some(path) = going.path.map(|index| &self.paths[index])
            && self.offset_at(path, heard) != going.lap.offset
        {
            self.note(Event::PauseInEarlierLap);
        }
    }

    /// Begins the jump that is due, if there is one.
    pub(super) fn follow_laps(&mut self) {
        let now = self.frame;
        let Some(mut going) = self.going else { return };
        let Some(index) = going.path else { return };
        let path = self.paths[index];
        let Some((blend, lap)) = self.next_blend(&path, going.lap, now) else { return };
        self.note(Event::Blend);
        if self.loop_blend != LOOP_MS && blend.start.is_some() {
            self.note(Event::OtherBlendLength);
        }
        if self.blend_at(&path, now).is_some_and(|before| before.until == now) {
            self.note(Event::BlendAfterBlend);
        }
        if self.looping.is_some_and(|on| on.shape.length.fract() != 0.0) && lap.number > 1 {
            self.note(Event::FractionCarried);
        }
        if self.speed_at(&path, now) != 1.0 {
            self.note(Event::JumpAtOtherSpeed);
        }
        self.jump_stretched(&blend);
        self.blends.push(blend);
        self.paths[index].last = self.blends.len();
        going.lap = lap;
        self.going = Some(going);
    }

    /// Rule 37: the sound comes back at this output frame. An old lap that was silent takes no part in a blend. The next
    /// blend still waits for the end of this one, because the laps go on at the same moments.
    pub(super) fn back_alone(&mut self, index: usize) {
        let (path, now) = (self.paths[index], self.frame);
        if let Some(blend) = self.blends[path.first..path.last].last_mut()
            && blend.until > now
        {
            blend.alone = now;
            self.note(Event::BackAlone);
        }
    }

    /// Rule 33: a deck that stands at the end of a loop, or after it, goes back by whole laps.
    pub(super) fn folded(&self, position: f64) -> f64 {
        let Some(on) = self.looping else { return position };
        let start = on.shape.start as f64;
        let mut lap = 0;
        // Rule 77: without a rest, because the next start begins with that.
        while start + self.behind(&on, 0.0, lap + 1) as f64 <= position {
            lap += 1;
        }
        let place = position - self.behind(&on, 0.0, lap) as f64;
        // Two laps can differ by one frame, so this can still be the first frame of the next lap.
        if place >= on.next_lap() && !self.has(Planted::FoldedOnce) {
            self.note(Event::FoldedOntoNextLap);
            return start;
        }
        // The loop may end one frame after the track (rules 28 and 37). A deck at the very end goes to the start then too.
        if self.len.is_some_and(|len| place >= len as f64) { start } else { place }
    }

    /// Rule 34: the position goes to the cue point. The loop only stays on when the cue point is more than a
    /// frame before its end.
    pub(super) fn go_to_cue(&mut self) -> f64 {
        let cue = self.cue as f64;
        if let Some(on) = self.looping {
            let stays = on.keeps(self.cue);
            self.note(if stays { Event::CueKeepsLoop } else { Event::CueEndsLoop });
            if !stays {
                self.jump_changes();
                self.looping = None;
                self.mark = None;
            }
        }
        cue
    }

    /// Rule 27: the place that a press for a loop means. `None` when nothing is on the deck.
    fn place_meant(&mut self, heard: u64) -> Option<f64> {
        match (self.state, self.going) {
            (State::Empty, _) => None,
            (_, Some(going)) => Some(self.heard_place(going, heard)),
            _ => Some(self.position),
        }
    }

    /// Rule 27.
    pub(super) fn loop_in(&mut self, heard: u64) {
        let paused = self.going.is_none();
        if self.looping.is_some() || (paused && self.at_end()) {
            return;
        }
        let Some(place) = self.place_meant(heard) else { return };
        let beats = self.track().filter(|_| self.quantize).map(|loaded| &loaded.beats);
        let exact = beats.and_then(|beats| beats.nearest(place, self.len)).unwrap_or(place);
        // Rule 18: rounded to a whole frame, and never past the last one.
        let last = self.len.map_or(u64::MAX, |len| len.saturating_sub(1));
        let start = (exact.round() as u64).min(last);
        self.mark = Some(Mark { start, exact });
        self.cue = start;
        if paused {
            self.position = start as f64;
            self.ended = None;
        }
    }

    /// Rule 28.
    pub(super) fn loop_out(&mut self, heard: u64) {
        let (None, Some(mark)) = (self.looping, self.mark) else { return };
        let Some(place) = self.place_meant(heard) else { return };
        let mut length = place - mark.exact;
        let mut simple = true;
        let mut counted = None;
        if self.quantize
            && let Some(loaded) = self.track()
        {
            // Here a beat on the very end of the track counts too. Later ones don't exist.
            let all = loaded.beats.places();
            let inside = self.len.map_or(all.len(), |len| all.partition_point(|beat| *beat <= len as f64 + SAME));
            let beats = &all[..inside];
            if beats.len() >= 2 {
                let mut from = beat_number(beats, mark.exact);
                if from.fract() != 0.0 {
                    self.note(Event::OutOffTheBeat);
                    simple = false;
                    if self.has(Planted::EndOnBeat) {
                        from = from.floor();
                    }
                }
                let end = |count: u64| beat_place(beats, from + count as f64);
                // The nearest end. Exactly between two, the smaller number of beats.
                let mut count = 1;
                loop {
                    let nearer = (place - end(count)) - (end(count + 1) - place) - SAME;
                    if nearer.abs() < HAIR {
                        self.doubt("Loop out exactly between two numbers of beats");
                    }
                    if nearer <= 0.0 {
                        break;
                    }
                    count += 1;
                }
                // The biggest number that fits in the track.
                let fits = |count: u64| {
                    let end = mark.start as f64 + end(count) - mark.exact;
                    self.len.is_none_or(|len| !self.too_far(end, len, simple))
                };
                while count > 0 && !fits(count) {
                    count = if self.has(Planted::NeverFewerBeats) { 0 } else { count - 1 };
                    self.note(if count > 0 { Event::FewerBeats } else { Event::OutWithoutBeat });
                }
                if count == 0 {
                    return;
                }
                if from < 0.0 || from + count as f64 > (beats.len() - 1) as f64 {
                    self.note(Event::OutPastTheBeats);
                }
                length = end(count) - mark.exact;
                counted = Some(count as f64);
            }
        }
        simple &= [mark.exact, length].iter().all(|n| (n * 1024.0).fract() == 0.0);
        if let Some(len) = self.len {
            if self.too_far(mark.start as f64 + length, len, simple) {
                length = len as f64 - mark.start as f64;
                counted = None;
            }
            if mark.start as f64 + length > len as f64 {
                self.note(Event::EndAfterTrack);
            }
        }
        if length.min(self.len.map_or(f64::MAX, |len| len as f64 - mark.start as f64)) / f64::from(self.file())
            < SHORTEST
        {
            self.note(Event::OutWithoutRoom);
            return;
        }
        let now = self.frame;
        self.jump_changes();
        self.looping = Some(Looping { shape: Loop { start: mark.start, length }, simple, beats: counted, on_at: now });
        self.mark = None;
        if let Some(mut going) = self.going {
            // Rule 30: lap 0 is what plays now. An Exit that still had to go back is forgotten.
            let base = going.lap.offset;
            if let (Some(path), Some((offset, _))) = (going.path, going.lap.back) {
                self.cancelled.push(Cancelled { path, offset, at: now });
            }
            let rest = if going.lap.back.is_some() { going.lap.rest_here } else { going.lap.rest };
            if rest != 0.0 {
                self.note(Event::RestCarried);
            }
            going.lap = Lap { offset: base, base, number: 0, rest, rest_here: rest, back: None };
            self.going = Some(going);
            let straight = going.path.map(|index| self.straight(&self.paths[index], now));
            if straight.is_some_and(|place| place - base as f64 >= mark.start as f64 + length) {
                self.note(Event::LateOut);
            }
        } else {
            self.note(Event::OutWhilePaused);
            // Rule 33 holds for Loop out on a paused deck too.
            self.position = self.folded(self.position);
            self.ended = None;
        }
        self.laps_change();
    }

    /// Rule 29.
    pub(super) fn loop_exit(&mut self, heard: u64) {
        self.mark = None;
        let Some(on) = self.looping else { return };
        self.jump_changes();
        self.looping = None;
        self.laps_change();
        let now = self.frame;
        let Some(mut going) = self.going else { return };
        let Some(path) = going.path.map(|index| self.paths[index]) else { return };
        if self.blending() {
            self.note(Event::ExitDuringBlend);
        }
        // The real end can cut the loop during a jump (rule 37). The laps count from 0 again then, but the jump had begun.
        let jumping = self.blend_at(&path, now).is_some_and(|b| b.until > now && b.start.is_some() && b.old < b.new);
        let lap = going.lap;
        going.lap.rest_here = self.left_at(&on, lap, lap.number);
        going.lap.rest = going.lap.rest_here;
        if going.lap.number > 0 || (jumping && heard >= on.on_at) {
            // What was heard before the loop was on was lap 0.
            let heard_lap = match heard {
                _ if heard < on.on_at => going.lap.base,
                // Rules 10, 11 and 32: during a start it is the starting point, also when a lap begins in those 2 ms.
                _ if heard < path.full => 0,
                _ => self.offset_at(&path, heard),
            };
            let back = if self.has(Planted::ExitStays) {
                false
            } else {
                heard_lap < going.lap.offset || self.has(Planted::ExitJumps)
            };
            if back {
                self.note(Event::ExitGoesBack);
                let before =
                    going.lap.number.checked_sub(1).map(|number| lap.base + self.behind(&on, lap.rest, number));
                let to = before.map_or(heard_lap, |before| heard_lap.min(before));
                going.lap.back = Some((to, on));
                // Rule 77: the rest is the one of the lap that it goes back to.
                let number = (0..lap.number).rev().find(|number| lap.base + self.behind(&on, lap.rest, *number) <= to);
                going.lap.rest = self.left_at(&on, lap, number.unwrap_or(0));
            }
        }
        // One way back doesn't wait: when the blend that is going on leaves the lap that was heard.
        if let Some((offset, _)) = going.lap.back
            && let Some(index) = going.path
            && let Some(first) = self.blend_at(&path, now).copied()
            && first.until > now
            && first.old == offset
            && !self.has(Planted::ExitWaits)
        {
            self.note(Event::ExitTurnsBlendBack);
            let mut blend = Blend::new(now, first.until.max(now + self.shortest_blend()), first.new, offset, None);
            // When the new lap sounds alone already, there is nothing to multiply.
            blend.under = (now < first.alone).then_some((first.at, first.until));
            self.jump_stretched(&blend);
            self.blends.push(blend);
            self.paths[index].last = self.blends.len();
            going.lap = Lap { offset, back: None, ..going.lap };
        }
        self.going = Some(going);
        // Presses take effect in order, also at the same output frame. So the way back begins before a stop there, and a
        // way back past the end of the track pauses the deck before the next press.
        self.follow_laps();
        self.end();
    }

    /// Rules 28 and 37: whether the end of a loop is more than one frame after the end of the track.
    fn too_far(&self, end: f64, len: u64, simple: bool) -> bool {
        let after = end - len as f64;
        if !simple && (after - 1.0).abs() < HAIR {
            self.doubt("a loop ends exactly one frame after the track");
        }
        after > 1.0
    }

    /// Rule 37, when the real length becomes known.
    pub(super) fn cut_loop(&mut self, len: u64) {
        if self.mark.is_some_and(|mark| mark.start >= len) {
            self.mark = None;
        }
        let Some(mut on) = self.looping else { return };
        if !self.too_far(on.shape.end(), len, on.simple) {
            return;
        }
        self.note(Event::LoopCutByLength);
        // The laps so far were as long as the loop was then. From here they count from 0 again.
        if let Some(mut going) = self.going {
            let base = going.lap.offset;
            let rest = self.left_at(&on, going.lap, going.lap.number);
            going.lap = Lap { base, number: 0, rest, rest_here: rest, ..going.lap };
            self.going = Some(going);
        }
        on.shape.length = len as f64 - on.shape.start as f64;
        on.beats = None;
        let long_enough = on.shape.length / f64::from(self.file()) >= SHORTEST;
        self.looping = long_enough.then_some(on);
    }

    /// Rule 37: whether the whole loop is decoded, so that nothing in it can run out.
    pub(super) fn loop_is_ready(&self, margin: f64) -> bool {
        self.looping.is_some_and(|on| on.shape.end() + margin <= self.decoded as f64)
    }
}

/// Steps like 1, 2 or 1/2 are exact in binary numbers, so there is no last digit to get wrong.
fn exact_step(file: u32, card: u32) -> bool {
    (f64::from(file) / f64::from(card) * 1024.0).fract() == 0.0
}

/// Rule 18 on a list of beats: the nearest one, if it is at most half a beat away. Between two, the earlier one.
pub(super) fn nearest(beats: &[f64], place: f64) -> Option<f64> {
    let [first, second, ..] = beats else { return None };
    let [.., before_last, last] = beats else { return None };
    if place < *first {
        return (first - place <= (second - first) / 2.0 + SAME).then_some(*first);
    }
    if place > *last {
        return (place - last <= (last - before_last) / 2.0 + SAME).then_some(*last);
    }
    let mut best = *first;
    for beat in beats {
        if (beat - place).abs() < (best - place).abs() - SAME {
            best = *beat;
        }
    }
    Some(best)
}

/// Rule 28: the gap that a place belongs to, by its first beat. The first gap also holds before the list, and the last one
/// after it.
fn gap_at(beats: &[f64], place: f64) -> usize {
    beats.iter().filter(|beat| **beat <= place).count().saturating_sub(1).min(beats.len() - 2)
}

/// Rule 28: how many beats a place is after the first one. Between two beats, it is a fraction of that gap.
fn beat_number(beats: &[f64], place: f64) -> f64 {
    let i = gap_at(beats, place);
    i as f64 + (place - beats[i]) / (beats[i + 1] - beats[i])
}

/// The place that is `number` beats after the first one.
fn beat_place(beats: &[f64], number: f64) -> f64 {
    let i = (number.max(0.0) as usize).min(beats.len() - 2);
    beats[i] + (number - i as f64) * (beats[i + 1] - beats[i])
}
