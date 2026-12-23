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
use super::{FADED, Reference, Start};
use deck_core::{KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, STOP_MS, TEMPO_MAX, TEMPO_MS, blend_at, frames_in};

/// How long the sound can't be predicted after a press that a grain didn't know yet (rule 52). Only for grain machines
/// with grains of a few milliseconds.
const SURPRISE_MS: f64 = 20.0;
/// A jump that became known this long before is joined before the stretching, with those machines (rule 51).
const KNOWN_MS: f64 = 100.0;
/// More track frames than any filter or grain machine wants to have ahead of the place.
const FILTER_AHEAD: f64 = 800.0;
const GRAINS_AHEAD: f64 = 4000.0;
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
        if self.moved_at == Some(self.frame) {
            self.move_the_fall();
        } else {
            self.moved_fall = None;
        }
        self.moved_at = Some(self.frame);
        self.move_waits = path.is_some() || self.going.is_some_and(|going| going.since == self.frame);
        // Rule 40: two moves at the same output frame are one. When the first of them came before Play, that one did.
        if let Some(going) = self.going.as_mut().filter(|going| going.since == self.frame && going.moved) {
            going.speed = 1.0 + self.tempo;
        }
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

    /// Rule 40: a move, a stop and another move at the same output frame. The two moves are one, the last, and it came before
    /// the stop. So the sound falls on its line.
    fn move_the_fall(&mut self) {
        let now = self.frame;
        let Some(falls) = self.moved_fall else { return };
        let index = self.history[falls].path;
        let path = self.paths[index];
        if now < path.full {
            return;
        }
        let to = 1.0 + self.tempo;
        let leg = self.legs[path.last_leg - 1];
        if leg.at == now {
            self.legs[path.last_leg - 1].to = to;
        } else {
            let (from, place) = (self.speed_at(&path, now), self.straight(&path, now));
            self.legs.push(Leg { at: now, place, from, to });
            self.paths[index].last_leg = self.legs.len();
            self.history[falls].last_leg = Some(self.legs.len());
        }
        // Rules 49 and 52: with key lock it falls on a natural sound, or on grains that may not know the move.
        if self.voice != Voice::Direct {
            let start = &mut self.history[falls];
            let keep = start.first_way + self.ways[start.first_way..].partition_point(|way| way.at < now);
            self.ways.truncate(keep);
            self.ways.push(Way { at: now, how: How::Unknown });
            start.last_way = Some(self.ways.len());
        }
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
                // Rule 52: after a move while the machine gets ready, the sound is on its line once the blend is over.
                let blend = self.ready_at.saturating_sub(self.frame);
                self.unknown_for(self.ms(TEMPO_MS + SURPRISE_MS).max(blend), How::Loosely);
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

    /// Rule 51: a blend of two laps begins. When the grains already contain it, the machine never notices. When it became
    /// known shortly before, nobody can say whether they do: then the sound goes to a natural one, and a machine gets ready.
    pub(super) fn jump_stretched(&mut self, blend: &Blend) {
        if self.voice != Voice::Stretched {
            return;
        }
        let late = blend.start.is_none() || self.frame < self.loop_at + self.ms(KNOWN_MS);
        self.note(if late { Event::LateJumpStretched } else { Event::JumpStretched });
        if late || self.frame < self.ready_at {
            self.get_ready(blend.until - blend.at + self.ready_frames());
        }
    }

    /// Rule 51: a press for a loop took effect. The sound doesn't change here, but a machine that gets ready begins again.
    pub(super) fn laps_change(&mut self) {
        self.loop_at = self.frame;
        if self.voice == Voice::Stretched && self.frame < self.ready_at {
            self.get_ready(self.ready_frames());
        }
    }

    /// Rule 51: the next jump is cancelled or moved, and the grains may already contain it. Then the sound goes to a natural
    /// one where that jump would have been.
    pub(super) fn jump_changes(&mut self) {
        self.loop_at = self.frame;
        if let Some((from, frames)) = self.near_jump(KNOWN_MS) {
            let until = from + frames + self.ready_frames();
            self.ready_at = self.ready_at.max(until);
            self.unknown_between(from.saturating_sub(frames / 4), until, How::Loosely);
        }
    }

    /// The first frame and the length of the next blend, if a stretched sound comes to it soon.
    fn near_jump(&self, ms: f64) -> Option<(u64, u64)> {
        let going = self.going.filter(|_| self.voice == Voice::Stretched)?;
        let from = self.next_blend_at(&going, self.ms(ms))?;
        Some((from, self.ms(self.loop_blend)))
    }

    /// The sound begins to fall (rules 5, 24 and 54). A jump that the grains already contain goes on under the fall
    /// (rule 51), and nobody can say from outside whether they do.
    pub(super) fn fall_stretched(&mut self) {
        if let Some((from, frames)) = self.near_jump(STOP_MS) {
            self.unknown_between(from.saturating_sub(frames / 4), self.frame + self.fall() + 1, How::Unknown);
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

    /// How well the sound of a start is known at output frame `n`.
    pub(super) fn how_of(&self, start: &Start, n: u64) -> How {
        self.how_at(start.first_way, start.last_way.unwrap_or(self.ways.len()), n)
    }

    /// Nobody can say what sounds for the next `frames`, and after that it is known as `then`.
    pub(super) fn unknown_for(&mut self, frames: u64, then: How) {
        self.unknown_between(self.frame, self.frame + frames, then);
    }

    /// Nobody can say what sounds from output frame `from` to `until`, and after that it is known as `then`. `from` may be
    /// a little before now, and in the list too.
    fn unknown_between(&mut self, from: u64, mut until: u64, then: How) {
        let Some(first) = self.first_way() else { return };
        let from = from.max(self.ways.get(first).map_or(from, |way| way.at));
        let keep = first + self.ways[first..].partition_point(|way| way.at < from);
        // What was unknown before stays so for as long.
        for way in self.ways[keep..].iter().filter(|way| way.at > self.frame) {
            until = until.max(way.at);
        }
        self.ways.truncate(keep);
        if until > from {
            self.ways.push(Way { at: from, how: How::Unknown });
        }
        self.ways.push(Way { at: until.max(from), how: then });
    }

    /// How much the volumes of a blend may differ at output frame `n` when the laps are joined before the stretching: the
    /// blend can last its time in the track or in what is heard. Gives that difference, multiplied by the sound.
    pub(super) fn joined(&self, path: &Path, n: u64) -> f32 {
        let blends = &self.blends[path.first..path.last];
        let speed = self.speed_at(path, n);
        let near = |blend: &&Blend| n < blend.until.min(blend.alone) && n + (blend.until - blend.at) / 4 >= blend.at;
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
            (false, _) if self.key_lock || self.voice == Voice::Stretched => GRAINS_AHEAD,
            _ => FILTER_AHEAD,
        }
    }

    /// The same for the sound of one start at output frame `n`, when it isn't the file itself.
    pub(super) fn margin_at(&self, start: &Start, n: u64) -> f64 {
        if matches!(self.how_of(start, n), How::Exactly | How::Summed) { FILTER_AHEAD } else { GRAINS_AHEAD }
    }
}
