//! What the reference deck does with the tempo and with key lock: "Exact rules: tempo and key lock" in `engine/SPEC.md`,
//! with the number of each rule.
//!
//! A path keeps the list of its [`Leg`]s, one for each move of the tempo. The place at any output frame comes from that
//! list alone, so what was heard before a move is still known after it (rule 45).
//!
//! This deck doesn't stretch. With key lock it gives the sound without it, and says in a list of [`Way`]s how far another
//! right deck may be from that. Where `tempo_rules.rs` or `key_lock_rules.rs` take one of two readings, they say so.

use super::filter::read;
use super::loops::{Blend, Event, Path, Planted};
use super::{FADED, Reference};
use deck_core::{KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, LOOP_MS, TEMPO_MAX, TEMPO_MS, blend_at, frames_in};

/// How long the sound can't be predicted after a press that a grain didn't know yet (rule 52). Only for grain machines
/// with grains of a few milliseconds.
const SURPRISE_MS: f64 = 20.0;
/// A jump that became known this long before is joined before the stretching, with those machines (rule 51).
const KNOWN_MS: f64 = 100.0;
/// The first grains are made while the machine gets ready, so a move that comes then can put them far off the line. They
/// catch up by at most one hop for each grain, and small machines have small hops (rule 52).
const CATCH_UP_MS: f64 = 25.0;
/// How fast the loudest of the test notes change, for each second (see `tracks::low_notes`).
const STEEPEST: f64 = 770.0;
/// Two places in those notes are never further apart than this.
const FURTHEST: f64 = 2.0;

/// A straight line of the speed, and what follows it (rule 41).
#[derive(Debug, Clone, Copy)]
pub struct Leg {
    /// The output frame where it begins, and the place there.
    pub at: u64,
    pub place: f64,
    /// The speed at `at`, and the one it goes to.
    pub from: f64,
    pub to: f64,
}

/// How well the sound of a start is known from output frame `at` on.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    pub at: u64,
    pub how: How,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// Read directly, or at normal speed on the line.
    Exactly,
    /// The same, but it is the sum of two equal sounds whose volumes add up to 1.
    Summed,
    /// Made of grains, each one on the line at its middle.
    Loosely,
    /// Nobody can say from outside which moment the machine is ready.
    Unknown,
}

/// The three ways of reading (rule 49).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Voice {
    Direct,
    /// Natural at 0%, so no machine is needed.
    Natural,
    /// Stretched, or on the way there.
    Stretched,
}

impl Reference {
    fn legs_of(&self, path: &Path) -> &[Leg] {
        &self.legs[path.first_leg..path.last_leg]
    }

    /// The leg that holds at output frame `n`. The first one also holds before it begins (rule 42).
    fn leg_at(&self, path: &Path, n: u64) -> Leg {
        let legs = self.legs_of(path);
        legs[legs.partition_point(|leg| leg.at <= n).max(1) - 1]
    }

    /// Rules 25, 30 and 41: where the track would be at output frame `n` if it had never jumped.
    pub(super) fn straight(&self, path: &Path, n: u64) -> f64 {
        let leg = self.leg_at(path, n);
        let k = n as f64 - leg.at as f64;
        let frames = if leg.from == leg.to || k < 0.0 {
            leg.from * k
        } else {
            let line = frames_in(TEMPO_MS, path.card) as f64;
            let slow = k.min(line);
            leg.from * slow + (leg.to - leg.from) * slow * slow / (2.0 * line) + leg.to * (k - slow)
        };
        // The product is exact at normal speed, and it is divided once, so nothing adds up.
        leg.place + frames * f64::from(path.file) / f64::from(path.card)
    }

    /// Rule 41: how fast the track moves at output frame `n`.
    pub(super) fn speed_at(&self, path: &Path, n: u64) -> f64 {
        let leg = self.leg_at(path, n);
        let line = frames_in(TEMPO_MS, path.card) as f64;
        let share = ((n as f64 - leg.at as f64) / line).clamp(0.0, 1.0);
        if share == 1.0 { leg.to } else { leg.from + (leg.to - leg.from) * share }
    }

    /// The speed that the line known at output frame `n` leads to.
    pub(super) fn goal_at(&self, path: &Path, n: u64) -> f64 {
        self.leg_at(path, n).to
    }

    /// Whether the speed was 1 from the start until output frame `n`.
    pub(super) fn always_normal(&self, path: &Path, n: u64) -> bool {
        self.legs_of(path)
            .iter()
            .enumerate()
            .all(|(i, leg)| (i > 0 && leg.at > n) || (leg.from == 1.0 && leg.to == 1.0))
    }

    /// Rule 44: whether output frame `n` is a whole frame of the file.
    pub(super) fn exact_copy(&self, path: &Path, n: u64) -> bool {
        path.file == path.card && self.always_normal(path, n)
    }

    /// Rule 40.
    pub(super) fn set_tempo(&mut self, tempo: f64) {
        if tempo.is_nan() {
            return;
        }
        self.tempo = tempo.clamp(-TEMPO_MAX, TEMPO_MAX);
        // Rule 42: during a start the move waits. When nothing moves yet, the new speed is simply the one it starts at.
        // Presses count in their order, so a move at the very output frame of Play comes during its start.
        let path = self.going.and_then(|going| going.path).map(|index| self.paths[index]);
        self.move_waits = path.is_some() || self.going.is_some_and(|going| going.since == self.frame);
        if self.has(Planted::MoveTouchesFall)
            && self.going.is_none()
            && let Some(path) = self.paths.last().copied()
        {
            let from = self.speed_at(&path, self.frame);
            let place = self.straight(&path, self.frame);
            self.legs.push(Leg { at: self.frame, place, from, to: 1.0 + self.tempo });
            self.paths.last_mut().unwrap().last_leg = self.legs.len();
        }
        if path.is_some_and(|path| self.frame < path.full) {
            self.note(Event::MoveDuringStart);
        }
        self.begin_move();
    }

    /// Rule 41: begins the move that waits, once the start is over.
    pub(super) fn begin_move(&mut self) {
        let now = self.frame;
        let Some(index) = self.going.and_then(|going| going.path).filter(|_| self.move_waits) else { return };
        let path = self.paths[index];
        if now < path.full {
            return;
        }
        self.move_waits = false;
        let (from, to) = (self.speed_at(&path, now), 1.0 + self.tempo);
        if from == to && self.goal_at(&path, now) == to {
            return;
        }
        if self.blending() {
            self.note(Event::MoveDuringBlend);
        }
        if from != self.goal_at(&path, now) {
            self.note(Event::MoveDuringMove);
        }
        let place = if self.has(Planted::MoveJumps) {
            path.from + (now - path.full) as f64 * to * f64::from(path.file) / f64::from(path.card)
        } else {
            self.straight(&path, now)
        };
        let from = if self.has(Planted::MoveAtOnce) { to } else { from };
        self.legs.push(Leg { at: now, place, from, to });
        self.paths[index].last_leg = self.legs.len();
        self.moved_at = now;
        // Rules 49 and 52.
        match self.voice {
            Voice::Direct => {}
            Voice::Natural => {
                self.note(Event::TempoLeavesZero);
                self.voice = Voice::Stretched;
                self.get_ready(self.ready_frames() + self.ms(TEMPO_MS));
            }
            Voice::Stretched => {
                self.note(Event::MoveStretched);
                let catches_up = (self.ready_at + self.ms(CATCH_UP_MS)).saturating_sub(now);
                let late = if now < self.ready_at { catches_up } else { 0 };
                self.unknown_for(late.max(self.ms(TEMPO_MS + SURPRISE_MS)), How::Loosely);
            }
        }
    }

    fn ms(&self, ms: f64) -> u64 {
        frames_in(ms, self.rate)
    }

    /// Rule 49: after this, a start is surely stretched. One grain of the small machines is less than 2 ms.
    fn ready_frames(&self) -> u64 {
        self.ms(KEY_LOCK_READY_MS + KEY_LOCK_BLEND_MS + 4.0)
    }

    /// A machine gets ready, and nobody can say what sounds until it is.
    fn get_ready(&mut self, frames: u64) {
        self.ready_at = self.frame + frames;
        self.unknown_for(frames, How::Loosely);
    }

    /// Rule 49, for a start that was just added to the history.
    pub(super) fn begin_voice(&mut self, path: usize) {
        let path = self.paths[path];
        let now = self.frame;
        self.ways.push(Way { at: now, how: How::Exactly });
        self.voice = if !self.key_lock {
            Voice::Direct
        } else if self.tempo == 0.0 && self.speed_at(&path, now) == 1.0 {
            Voice::Natural
        } else {
            self.note(Event::StretchedStart);
            Voice::Stretched
        };
        if self.voice == Voice::Stretched {
            self.get_ready(self.ready_frames());
        }
        // Presses count in their order. After Play, key lock is switched while the deck plays already (rule 50).
        if self.going.is_some_and(|going| going.since == now && going.locked && !self.key_lock) {
            self.unknown_for(self.ms(KEY_LOCK_BLEND_MS), How::Exactly);
        }
    }

    /// Rule 50.
    pub(super) fn set_key_lock(&mut self, on: bool) {
        if self.key_lock == on {
            return;
        }
        self.key_lock = on;
        let Some(path) = self.going.and_then(|going| going.path).map(|index| self.paths[index]) else { return };
        if self.blending() {
            self.note(Event::KeyLockDuringBlend);
        }
        self.voice = match (on, self.voice) {
            (true, _) if self.always_normal(&path, self.frame + 1) => Voice::Natural,
            (true, _) => {
                self.note(Event::KeyLockOn);
                self.unknown_for(0, How::Loosely);
                self.ready_at = self.frame + self.ready_frames();
                Voice::Stretched
            }
            (false, Voice::Stretched) => {
                self.note(Event::KeyLockOff);
                self.unknown_for(self.ms(KEY_LOCK_BLEND_MS), How::Exactly);
                Voice::Direct
            }
            (false, _) => {
                self.ways.push(Way { at: self.frame, how: How::Summed });
                self.ways.push(Way { at: self.frame + self.ms(KEY_LOCK_BLEND_MS), how: How::Exactly });
                Voice::Direct
            }
        };
    }

    /// A blend of two laps begins, and lasts `frames` (rule 51).
    pub(super) fn jump_stretched(&mut self, frames: u64, way_back: bool) {
        if self.voice != Voice::Stretched {
            return;
        }
        let news = self.moved_at.max(self.loop_at);
        let late = way_back || self.frame < news + self.ms(KNOWN_MS);
        self.note(if late { Event::LateJumpStretched } else { Event::JumpStretched });
        if late || self.how_now() == How::Unknown {
            self.get_ready(frames + self.ready_frames());
        }
    }

    /// A press for a loop: the grains that are already made don't know it (rule 52).
    pub(super) fn loop_changes(&mut self) {
        self.loop_at = self.frame;
        if self.voice != Voice::Stretched {
            return;
        }
        if self.looping.is_some() {
            // An Exit just before a jump: grains that already hold the jump are given up as in rule 51.
            self.maybe_blending();
            self.get_ready(self.ms(LOOP_MS) + self.ready_frames());
        } else {
            self.unknown_for(self.ms(SURPRISE_MS), How::Loosely);
        }
    }

    /// Joined laps can blend a little earlier than this deck does (see [`Reference::joined`]). When the jump then never
    /// comes, this deck has no blend at all. So what was just made isn't known either.
    fn maybe_blending(&mut self) {
        let Some(first) = self.first_way() else { return };
        let from = self.frame.saturating_sub(self.ms(LOOP_MS / 4.0)).max(self.ways[first].at);
        for way in self.ways[first..].iter_mut().filter(|way| way.at >= from && way.at <= self.frame) {
            way.how = How::Unknown;
        }
        let place = first + self.ways[first..].partition_point(|way| way.at < from);
        self.ways.insert(place, Way { at: from, how: How::Unknown });
    }

    /// The sound begins to fall (rules 5, 24 and 54). Grains made before may already hold a jump that never begins.
    pub(super) fn fall_stretched(&mut self) {
        if self.voice == Voice::Stretched && (self.how_now() == How::Unknown || self.looping.is_some()) {
            if self.looping.is_some() {
                self.maybe_blending();
            }
            self.unknown_for(self.fall() + 1, How::Unknown);
        }
    }

    fn first_way(&self) -> Option<usize> {
        let sounding = self.going?.sounding?;
        Some(self.history.get(sounding)?.first_way)
    }

    pub(super) fn how_now(&self) -> How {
        self.first_way().map_or(How::Exactly, |first| self.how_at(first, self.ways.len(), self.frame))
    }

    /// How well the sound is known at output frame `n`, from a part of the list.
    pub(super) fn how_at(&self, first: usize, last: usize, n: u64) -> How {
        let ways = &self.ways[first..last];
        ways[..ways.partition_point(|way| way.at <= n)].last().map_or(How::Exactly, |way| way.how)
    }

    /// Nobody can say what sounds for the next `frames`, and after that it is known as `then`.
    pub(super) fn unknown_for(&mut self, frames: u64, then: How) {
        let Some(first) = self.first_way() else { return };
        let mut until = self.frame + frames;
        // What was unknown before stays so for as long.
        while self.ways.len() > first
            && let Some(way) = self.ways.last()
            && way.at > self.frame
        {
            until = until.max(way.at);
            self.ways.pop();
        }
        if until > self.frame {
            self.ways.push(Way { at: self.frame, how: How::Unknown });
        }
        self.ways.push(Way { at: until, how: then });
    }

    /// How much the volumes of a blend may differ at output frame `n` when the laps are joined before the stretching: the
    /// blend can last its time in the track or in what is heard. Gives that difference, multiplied by the sound.
    pub(super) fn joined(&self, path: &Path, n: u64) -> f32 {
        let blends = &self.blends[path.first..path.last];
        let speed = self.speed_at(path, n);
        let near = |blend: &&Blend| n < blend.until && n + (blend.until - blend.at) / 4 >= blend.at;
        let Some(blend) = blends.iter().find(near) else { return 0.0 };
        let frames = (blend.until - blend.at) as f64;
        let left = (blend.until - n) as f64;
        let share = |left: f64| f64::from(blend_at((frames - left).max(0.0) as usize, frames as usize)[1]);
        let step = f64::from(path.file) * speed / f64::from(path.card);
        // A track that was given back can't be asked any more.
        let most = self.tracks[path.track].as_ref().map_or(FURTHEST, |loaded| {
            let lap = |offset: u64| read(&loaded.track, false, step, self.straight(path, n) - offset as f64);
            let (old, new) = (lap(blend.old), lap(blend.new));
            (old[0] - new[0]).abs().max((old[1] - new[1]).abs())
        });
        ((share(left) - share(left * speed)).abs() * most) as f32 + self.loose(path.card)
    }

    /// How far a right deck may be at output frame `n`, for a sound of small grains whose places are off by less than
    /// `self.loose` output frames.
    pub(super) fn loose(&self, card: u32) -> f32 {
        (self.loose * STEEPEST / f64::from(card)) as f32 + FADED
    }

    /// How many more track frames a right deck may want to have decoded (rules 24 and 53). They depend on its filter and
    /// on its grain machine, so the rules don't say how many.
    pub(super) fn margin(&self) -> f64 {
        let normal = match self.going.and_then(|going| going.path) {
            Some(index) => self.exact_copy(&self.paths[index], u64::MAX),
            None => self.tempo == 0.0 && self.file() == self.rate,
        };
        match (normal && !self.move_waits, self.voice) {
            (true, _) => 0.0,
            (false, _) if self.key_lock || self.voice == Voice::Stretched => 4000.0,
            _ => 800.0,
        }
    }
}
