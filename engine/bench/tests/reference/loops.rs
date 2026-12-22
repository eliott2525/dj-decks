//! What the reference deck does with loops: "Exact rules: loops" in `engine/SPEC.md`, with the number of each rule.
//!
//! A [`Path`] is everything from one start to its stop. Without a jump, output frame `n` belongs to the *straight place*
//! [`Reference::straight`]. A lap plays the straight place minus a whole number of track frames, its *offset*. The path keeps
//! the list of its blends, and each one goes from one offset to another. The sound and the position at any output frame
//! come from that list alone.
//!
//! Where the rules can be read in two ways, `loop_rules.rs` says which one is taken here, and why.

use super::{HAIR, Reference};
use deck_core::{LOOP_MS, LOOP_SHORT_MS, Loop, State, blend_at};

/// The shortest loop, in seconds (rule 28).
const SHORTEST: f64 = 0.010;
/// Places closer than this are the same place, as for [`deck_core::Beats::nearest`].
const SAME: f64 = 1e-3;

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
}

/// The laps that sound at an output frame, each with its offset and its volume.
pub type Laps = [(u64, f64); 2];

/// The loop that is on.
#[derive(Debug, Clone, Copy)]
pub struct Looping {
    pub shape: Loop,
    /// Whether both ends are simple fractions, so that no last digit can be wrong.
    pub simple: bool,
    /// The output frame where Loop out took effect.
    pub on_at: u64,
}

impl Looping {
    /// The first track frame that belongs to the next lap. Every rule that says "the end" of the loop means this frame
    /// here. See `loop_rules.rs` for the reason.
    pub fn next_lap(&self) -> f64 {
        (self.shape.start + self.shape.behind(1)) as f64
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
    /// Rule 29: the offset to go back to, and the length of the loop that is left, in track frames.
    pub back: Option<(u64, f64)>,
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
    FractionCarried,
    ExitDuringBlend,
    ExitGoesBack,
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
    HoleInLoop,
    LoopCutByLength,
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
pub const EVENTS: [Event; 38] = [
    Event::Blend,
    Event::LateOut,
    Event::SeveralLapsLate,
    Event::ShortBlend,
    Event::BlendCutShort,
    Event::BlendAfterBlend,
    Event::FractionCarried,
    Event::ExitDuringBlend,
    Event::ExitGoesBack,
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
    Event::HoleInLoop,
    Event::LoopCutByLength,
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
    /// A late Loop out lands on the start.
    LateOnStart,
    /// Exit jumps ahead by one lap, also when the lap that plays is the one that was heard.
    ExitJumps,
    /// Exit never goes back to the lap that was heard.
    ExitStays,
    /// The blend begins at the jump instead of ending there.
    BlendAfter,
    /// A blend that begins late always lasts as long as any other, and runs into the first kick.
    NeverShort,
    /// A new track doesn't forget the loop.
    LoadKeepsLoop,
    /// A pause takes the lap that is made for the lap that was heard.
    PauseInNewestLap,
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

    /// Rule 30: `O(k)`, how many whole track frames lap `k` lies behind lap 0.
    fn behind(&self, on: &Looping, lap: u64) -> u64 {
        let exact = lap as f64 * on.shape.length;
        if !on.simple && (exact.fract() - 0.5).abs() < HAIR {
            self.doubt("a lap ends exactly between two frames");
        }
        if self.has(Planted::Drift) {
            return lap * on.shape.length.round() as u64;
        }
        on.shape.behind(lap)
    }

    /// The last blend of a path that has begun at output frame `n`.
    pub(super) fn blend_at(&self, path: &Path, n: u64) -> Option<&Blend> {
        let blends = self.blends.get(path.first..path.last)?;
        blends.get(blends.partition_point(|blend| blend.at <= n).checked_sub(1)?)
    }

    /// Rule 31: what sounds at output frame `n`.
    pub(super) fn laps_at(&self, path: &Path, n: u64) -> Laps {
        let Some(blend) = self.blend_at(path, n) else { return [(0, 0.0), (0, 1.0)] };
        let [old, new] = blend_at((n - blend.at) as usize, (blend.until - blend.at) as usize).map(f64::from);
        [(blend.old, old), (blend.new, new)]
    }

    /// Rule 32: the offset of the lap that gives the position at output frame `n`.
    fn offset_at(&self, path: &Path, n: u64) -> u64 {
        self.blend_at(path, n).map_or(0, |blend| self.offset_in(path, blend, n))
    }

    fn offset_in(&self, path: &Path, blend: &Blend, n: u64) -> u64 {
        // After the blend only the new lap sounds, also when the track became slower meanwhile (rule 46).
        let begun = n >= blend.until
            || blend.start.is_none_or(|start| {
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
        if let Some((offset, length)) = lap.back {
            let frames = self.blend_frames(path, length, true, n);
            let blend = Blend { at: n, until: n + frames, old: lap.offset, new: offset, start: None };
            return Some((blend, Lap { offset, back: None, ..lap }));
        }
        let on = self.looping?;
        let frames = self.blend_frames(path, on.shape.length, on.simple, n);
        // Rule 30: the output frame `J` is the first one whose straight place is not before the start of the lap.
        let early = f64::from(u8::from(self.has(Planted::OneEarly)));
        let begins = |lap_number: u64| (on.shape.start + lap.base + self.behind(&on, lap_number)) as f64 - early;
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
        let mut offset = lap.base + self.behind(&on, number);
        if self.has(Planted::LateOnStart) && self.straight(path, n) >= begins(number) {
            offset = self.straight(path, n) as u64 - on.shape.start;
        }
        // Rule 31: a blend that begins too late for `B` frames still ends at `J`, unless `J` is very near or past.
        let jump = (n..n + frames).find(|m| not_before(*m, begins(lap.number + 1))).unwrap_or(n + frames);
        let short = (LOOP_SHORT_MS * f64::from(self.rate) / 1000.0).floor() as u64;
        let until = if jump >= n + short && !self.has(Planted::NeverShort) { jump } else { n + frames };
        if until < n + frames {
            self.note(Event::BlendCutShort);
        }
        let blend = Blend { at: n, until, old: lap.offset, new: offset, start: Some(on.shape.start) };
        Some((blend, Lap { offset, number, ..lap }))
    }

    /// Rules 31 and 46: `B`, how many output frames a blend lasts. Half the loop is counted at normal speed.
    fn blend_frames(&self, path: &Path, length: f64, simple: bool, n: u64) -> u64 {
        let usual = LOOP_MS * f64::from(self.rate) / 1000.0;
        let exact = simple && exact_step(path.file, path.card);
        let normal = length * f64::from(path.card) / (2.0 * f64::from(path.file));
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
        if self.blend_at(&path, now).is_some_and(|before| before.until == now) {
            self.note(Event::BlendAfterBlend);
        }
        if self.looping.is_some_and(|on| on.shape.length.fract() != 0.0) && lap.number > 1 {
            self.note(Event::FractionCarried);
        }
        // The old lap reads on for the whole blend. When it began late, that is past the end of the loop.
        let late = blend.start.is_none_or(|start| self.straight(&path, blend.until - 1) >= (start + blend.new) as f64);
        if late && self.len.is_none() && self.straight(&path, blend.until) - blend.old as f64 >= self.decoded as f64 {
            self.doubt("a late jump just before the decoded part runs out");
        }
        if self.speed_at(&path, now) != 1.0 {
            self.note(Event::JumpAtOtherSpeed);
        }
        self.jump_stretched(blend.until - blend.at, blend.start.is_none());
        self.blends.push(blend);
        self.paths[index].last = self.blends.len();
        going.lap = lap;
        self.going = Some(going);
    }

    /// Rule 33: a deck that stands at the end of a loop, or after it, goes back by whole laps.
    pub(super) fn folded(&self, position: f64) -> f64 {
        let Some(on) = self.looping else { return position };
        let start = on.shape.start as f64;
        let mut lap = 0;
        while start + self.behind(&on, lap + 1) as f64 <= position {
            lap += 1;
        }
        position - self.behind(&on, lap) as f64
    }

    /// Rule 34: the position goes to the cue point. The loop only stays on when the cue point is before its end.
    pub(super) fn go_to_cue(&mut self) -> f64 {
        let cue = self.cue as f64;
        if let Some(on) = self.looping {
            let stays = cue < on.next_lap();
            self.note(if stays { Event::CueKeepsLoop } else { Event::CueEndsLoop });
            if !stays {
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
        let mut end = place;
        let mut length = end - mark.exact;
        if self.quantize
            && let Some(loaded) = self.track()
        {
            // Here a beat on the very end of the track counts too. Later ones don't exist.
            let all = loaded.beats.places();
            let inside = self.len.map_or(all.len(), |len| all.partition_point(|beat| *beat <= len as f64 + SAME));
            let beats = &all[..inside];
            end = nearest(beats, place).unwrap_or(place);
            length = end - mark.exact;
            if let Some(gap) = gap_at(beats, mark.exact) {
                length = length.max(gap);
            }
        }
        if let Some(len) = self.len {
            length = length.min(len as f64 - mark.start as f64);
        }
        if length / f64::from(self.file()) < SHORTEST {
            self.note(Event::OutWithoutRoom);
            return;
        }
        self.loop_changes();
        let simple = [mark.exact, length].iter().all(|n| (n * 1024.0).fract() == 0.0);
        let now = self.frame;
        self.looping = Some(Looping { shape: Loop { start: mark.start, length }, simple, on_at: now });
        self.mark = None;
        if let Some(going) = &mut self.going {
            // Rule 30: lap 0 is what plays now. An Exit that still had to go back is forgotten.
            let base = going.lap.offset;
            going.lap = Lap { offset: base, base, number: 0, back: None };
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
    }

    /// Rule 29.
    pub(super) fn loop_exit(&mut self, heard: u64) {
        self.mark = None;
        let Some(on) = self.looping else { return };
        self.loop_changes();
        self.looping = None;
        let now = self.frame;
        let Some(mut going) = self.going else { return };
        let Some(path) = going.path.map(|index| self.paths[index]) else { return };
        if self.blending() {
            self.note(Event::ExitDuringBlend);
        }
        if going.lap.number > 0 {
            // What was heard before the loop was on was lap 0.
            let heard_lap = if heard < on.on_at { going.lap.base } else { self.offset_at(&path, heard) };
            let back = if self.has(Planted::ExitStays) {
                false
            } else {
                heard_lap < going.lap.offset || self.has(Planted::ExitJumps)
            };
            if back {
                self.note(Event::ExitGoesBack);
                let before = going.lap.base + self.behind(&on, going.lap.number - 1);
                going.lap.back = Some((heard_lap.min(before), on.shape.length));
            }
        }
        // Now what follows the loop must be decoded, and there may be too little time left for a whole fall.
        let next = going.lap.back.map_or(going.lap.offset, |back| back.0);
        let soon = now + 2 * self.blend_frames(&path, on.shape.length, on.simple, now) + 2 * self.fall();
        if self.len.is_none() && self.straight(&path, soon) - next as f64 >= self.decoded as f64 {
            self.doubt("an exit just before the decoded part runs out");
        }
        self.going = Some(going);
        // Presses take effect in order, also at the same output frame. So the way back begins before a stop there.
        self.follow_laps();
    }

    /// Rule 37, when the real length becomes known.
    pub(super) fn cut_loop(&mut self, len: u64) {
        if self.mark.is_some_and(|mark| mark.start >= len) {
            self.mark = None;
        }
        let Some(mut on) = self.looping else { return };
        if on.shape.end() <= len as f64 {
            return;
        }
        self.note(Event::LoopCutByLength);
        // The laps so far were as long as the loop was then. From here they count from 0 again.
        if let Some(going) = &mut self.going {
            let base = going.lap.offset;
            going.lap = Lap { base, number: 0, ..going.lap };
        }
        on.shape.length = len as f64 - on.shape.start as f64;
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
fn nearest(beats: &[f64], place: f64) -> Option<f64> {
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

/// Rule 28: how long one beat is at the start of a loop.
fn gap_at(beats: &[f64], start: f64) -> Option<f64> {
    if beats.len() < 2 {
        return None;
    }
    // The last beat at or before the start. The first gap also holds before the list, and the last one after it.
    let before = beats.iter().filter(|beat| **beat <= start + SAME).count().saturating_sub(1).min(beats.len() - 2);
    Some(beats[before + 1] - beats[before])
}
