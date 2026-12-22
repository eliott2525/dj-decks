use crate::history::HeardFrame;
use crate::loops::{ActiveBlend, Fade, PendingExit};
use crate::sinc::{SincTable, track_pos_lap};
use crate::{Loop, MAX_FRAMES, soft};

/// Double-double number (`hi + lo`, with `|lo| <= 0.5 ulp(hi)`).
/// Gives ~106 bits of significand so 3 hours with a tempo move every 10 ms stays far below 1 frame of error.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExactPos {
    pub hi: f64,
    pub lo: f64,
}

impl ExactPos {
    #[inline]
    pub const fn from_f64(x: f64) -> ExactPos {
        ExactPos { hi: x, lo: 0.0 }
    }

    #[inline]
    pub fn to_f64(self) -> f64 {
        self.hi + self.lo
    }

    #[inline]
    fn two_sum(a: f64, b: f64) -> (f64, f64) {
        let s = a + b;
        let v = s - a;
        let e = (a - (s - v)) + (b - v);
        (s, e)
    }

    #[inline]
    fn quick_two_sum(a: f64, b: f64) -> (f64, f64) {
        let s = a + b;
        let e = b - (s - a);
        (s, e)
    }

    #[inline]
    fn two_prod(a: f64, b: f64) -> (f64, f64) {
        let p = a * b;
        let e = a.mul_add(b, -p);
        (p, e)
    }

    #[inline]
    pub fn add(self, rhs: ExactPos) -> ExactPos {
        let (s1, s2) = Self::two_sum(self.hi, rhs.hi);
        let (t1, t2) = Self::two_sum(self.lo, rhs.lo);
        let (s1, s2) = Self::quick_two_sum(s1, s2 + t1);
        let (hi, lo) = Self::quick_two_sum(s1, s2 + t2);
        ExactPos { hi, lo }
    }

    #[inline]
    pub fn sub(self, rhs: ExactPos) -> ExactPos {
        self.add(ExactPos { hi: -rhs.hi, lo: -rhs.lo })
    }

    #[inline]
    pub fn mul(self, rhs: ExactPos) -> ExactPos {
        let (p1, p2) = Self::two_prod(self.hi, rhs.hi);
        let p2 = p2 + (self.hi * rhs.lo + self.lo * rhs.hi);
        let (hi, lo) = Self::quick_two_sum(p1, p2);
        ExactPos { hi, lo }
    }

    #[inline]
    pub fn div(self, rhs: ExactPos) -> ExactPos {
        if rhs.hi == 0.0 && rhs.lo == 0.0 {
            return ExactPos::from_f64(0.0);
        }
        let q1 = self.hi / rhs.hi;
        let r = self.sub(rhs.mul(ExactPos::from_f64(q1)));
        let q2 = r.hi / rhs.hi;
        let r = r.sub(rhs.mul(ExactPos::from_f64(q2)));
        let q3 = r.hi / rhs.hi;
        let (s1, s2) = Self::quick_two_sum(q1, q2);
        ExactPos { hi: s1, lo: s2 }.add(ExactPos::from_f64(q3))
    }
}

/// A change of the speed from `Line::speed` to `target` over `len` output frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SpeedRamp {
    pub target: f64,
    pub len: u64,
    /// Along the curve of `soft`, as at a touch (rule 59), and else in a straight line, as at a move of the tempo
    /// (rule 41).
    pub soft: bool,
}

impl SpeedRamp {
    /// How far the change has come `k` frames after it began, from 0 to 1.
    #[inline]
    fn part(&self, k: u64) -> f64 {
        let x = k as f64 / self.len as f64;
        if self.soft { soft(x) } else { x }
    }
}

/// The straight-line trajectory of a sound in track frames as a function of output frame (rules 41 to 44).
/// Has three parts: an anchor point, the speed there, and any ongoing ramp to a new speed.
/// When nothing has moved since a whole-frame start at 0% tempo, `exact_zero` keeps the exact integer rational path.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    pub start_at: u64,
    pub start_pos: f64,
    /// Output frame of the current anchor. Always `>= start_at + start_frames`.
    pub anchor_frame: u64,
    /// Track position at `anchor_frame`, before subtracting any loop `behind` offset.
    pub anchor_pos: ExactPos,
    /// Playback speed at `anchor_frame` (`1.0` at 0% tempo).
    pub speed: f64,
    /// Ongoing change of the speed.
    pub ramp: Option<SpeedRamp>,
    /// True only when started on a whole frame at 0% tempo and never moved since (rules 4 and 44).
    pub exact_zero: bool,
}

impl Line {
    /// Starts a new line whose starting point sounds at `start_at + start_frames` at `start_speed` (rules 4 and 42).
    pub fn new(start_at: u64, start_frames: u64, start_pos: f64, start_speed: f64) -> Line {
        let whole_start = start_pos.fract() == 0.0 && start_pos >= 0.0 && start_pos <= MAX_FRAMES as f64;
        Line {
            start_at,
            start_pos,
            anchor_frame: start_at.saturating_add(start_frames),
            anchor_pos: ExactPos::from_f64(start_pos),
            speed: start_speed,
            ramp: None,
            exact_zero: whole_start && start_speed == 1.0,
        }
    }

    /// A steady speed-1.0 line passing through `pos` at `frame` (used for key lock natural reading).
    pub fn steady_one(frame: u64, pos: f64) -> Line {
        Line {
            start_at: frame,
            start_pos: pos,
            anchor_frame: frame,
            anchor_pos: ExactPos::from_f64(pos),
            speed: 1.0,
            ramp: None,
            exact_zero: false,
        }
    }

    /// Exact raw straight track position at signed output frame `n` (may lie before `anchor_frame` or before 0).
    /// Used when lead grains of a key lock machine look before the start of a sound.
    pub fn pos_exact_at_signed(&self, n: i64, file_rate: u32, card_rate: u32) -> ExactPos {
        if n >= 0 && (n as u64) >= self.anchor_frame {
            return self.pos_exact_at(n as u64, file_rate, card_rate);
        }
        let ratio = ExactPos::from_f64(f64::from(file_rate)).div(ExactPos::from_f64(f64::from(card_rate.max(1))));
        let before = (i128::from(self.anchor_frame) - i128::from(n)) as f64;
        let delta = ExactPos::from_f64(before).mul(ExactPos::from_f64(self.speed)).mul(ratio);
        self.anchor_pos.sub(delta)
    }

    /// Speed that this line reaches once any ongoing ramp finishes.
    #[inline]
    pub fn target_speed(&self) -> f64 {
        match self.ramp {
            Some(r) => r.target,
            None => self.speed,
        }
    }

    /// Playback speed at output frame `n`.
    #[inline]
    pub fn speed_at(&self, n: u64) -> f64 {
        if n <= self.anchor_frame {
            return self.speed;
        }
        match self.ramp {
            Some(r) if r.len > 0 => {
                let k = n - self.anchor_frame;
                if k >= r.len { r.target } else { self.speed + (r.target - self.speed) * r.part(k) }
            }
            Some(r) => r.target,
            None => self.speed,
        }
    }

    /// The speeds between which this line stays from output frame `n` on. During a ramp that is the whole ramp, so they
    /// are the same at each of its frames, and what follows from them can't depend on the blocks.
    #[inline]
    pub fn speeds_from(&self, n: u64) -> [f64; 2] {
        if self.frames_left_of_ramp(n) > 0 { [self.speed, self.target_speed()] } else { [self.target_speed(); 2] }
    }

    /// Output frames from `n` until the ramp is over, or 0 when none goes on.
    #[inline]
    pub fn frames_left_of_ramp(&self, n: u64) -> usize {
        let end = self.anchor_frame.saturating_add(self.ramp.map_or(0, |r| r.len));
        usize::try_from(end.saturating_sub(n)).unwrap_or(usize::MAX)
    }

    /// Starts a new ramp from the speed reached at `at` to `new_speed` over `ramp_frames` (rule 41).
    pub fn move_to(&mut self, at: u64, new_speed: f64, ramp_frames: u64, file_rate: u32, card_rate: u32) {
        let cur_speed = self.speed_at(at);
        if self.exact_zero && new_speed == 1.0 && cur_speed == 1.0 {
            return;
        }
        let new_pos = self.pos_exact_at(at, file_rate, card_rate);
        self.anchor_frame = at;
        self.anchor_pos = new_pos;
        self.exact_zero = false;
        if ramp_frames == 0 || new_speed == cur_speed {
            self.speed = new_speed;
            self.ramp = None;
        } else {
            self.speed = cur_speed;
            self.ramp = Some(SpeedRamp { target: new_speed, len: ramp_frames, soft: false });
        }
    }

    /// The same along the curve of `soft` (rule 59).
    pub fn bend_to(&mut self, at: u64, new_speed: f64, frames: u64, file_rate: u32, card_rate: u32) {
        self.move_to(at, new_speed, frames, file_rate, card_rate);
        if let Some(ramp) = &mut self.ramp {
            ramp.soft = true;
        }
    }

    /// Exact raw straight track position (before subtracting `behind`) at output frame `n`.
    pub fn pos_exact_at(&self, n: u64, file_rate: u32, card_rate: u32) -> ExactPos {
        let ratio = ExactPos::from_f64(f64::from(file_rate)).div(ExactPos::from_f64(f64::from(card_rate.max(1))));
        if n < self.anchor_frame {
            // Before the anchor (e.g. during the 2 ms start rise): linear at `self.speed` (rule 42).
            let before = ExactPos::from_f64((self.anchor_frame - n) as f64);
            let delta = before.mul(ExactPos::from_f64(self.speed)).mul(ratio);
            return self.anchor_pos.sub(delta);
        }
        let k = n - self.anchor_frame;
        if k == 0 {
            return self.anchor_pos;
        }
        let d_out = match self.ramp {
            None => ExactPos::from_f64(self.speed).mul(ExactPos::from_f64(k as f64)),
            Some(r) if r.len == 0 => ExactPos::from_f64(r.target).mul(ExactPos::from_f64(k as f64)),
            Some(r) if r.soft && k < r.len => {
                // The sum of `soft` up to `x` is 2.5 x^4 - 3 x^5 + x^6. At 1 it is a half, as for the straight line.
                let x = k as f64 / r.len as f64;
                let sum = x * x * x * x * (2.5 + x * (x - 3.0));
                let bent = ExactPos::from_f64((r.target - self.speed) * r.len as f64 * sum);
                ExactPos::from_f64(self.speed).mul(ExactPos::from_f64(k as f64)).add(bent)
            }
            Some(r) if k <= r.len => {
                // Rule 41: a * k + (b - a) * k^2 / (2 * R).
                let a = ExactPos::from_f64(self.speed);
                let b = ExactPos::from_f64(r.target);
                let kf = ExactPos::from_f64(k as f64);
                let two_r = ExactPos::from_f64((2 * r.len) as f64);
                let lin = a.mul(kf);
                let quad = b.sub(a).mul(kf.mul(kf)).div(two_r);
                lin.add(quad)
            }
            Some(r) => {
                // Over `[0, R]`: (a + b) * R / 2. After `R`: b * (k - R).
                let a = ExactPos::from_f64(self.speed);
                let b = ExactPos::from_f64(r.target);
                let rf = ExactPos::from_f64(r.len as f64);
                let d_ramp = a.add(b).mul(rf).mul(ExactPos::from_f64(0.5));
                let d_after = b.mul(ExactPos::from_f64((k - r.len) as f64));
                d_ramp.add(d_after)
            }
        };
        self.anchor_pos.add(d_out.mul(ratio))
    }

    /// Track position for a voice shifted back by `behind` whole track frames at output frame `n`.
    /// When `exact_zero`, delegates to the exact `i128` rational path so 0% tempo stays bit-for-bit unchanged.
    #[inline]
    pub fn pos_minus(&self, behind: u64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        if self.exact_zero {
            let k = n.saturating_sub(self.start_at);
            return track_pos_lap(self.start_pos, behind, k, start_frames, file_rate, card_rate);
        }
        let raw = self.pos_exact_at(n, file_rate, card_rate);
        if behind == 0 { raw.to_f64() } else { raw.sub(ExactPos::from_f64(behind as f64)).to_f64() }
    }

    /// First output frame `>= self.start_at` where `self.pos_minus(behind, n) >= target_pos`.
    pub fn first_frame_at_or_after(
        &self,
        behind: u64,
        target_pos: f64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
    ) -> u64 {
        let place = |n: u64| self.pos_minus(behind, n, start_frames, file_rate, card_rate);
        if place(self.start_at) >= target_pos {
            return self.start_at;
        }
        let rate_ratio = step_for(file_rate, card_rate);

        // Piece 1: before `anchor_frame`, linear at `self.speed`.
        let p_anchor = place(self.anchor_frame);
        if target_pos <= p_anchor {
            let step = (self.speed * rate_ratio).max(1e-12);
            let before = ((p_anchor - target_pos) / step).floor().max(0.0);
            let mut n = self.anchor_frame.saturating_sub(before as u64).max(self.start_at);
            return refine_first(place, target_pos, self.start_at, self.anchor_frame, &mut n);
        }

        // Piece 2: inside any ongoing speed ramp `[anchor_frame, ramp_end]`.
        let ramp_end = match self.ramp {
            Some(r) if r.len > 0 => self.anchor_frame.saturating_add(r.len),
            _ => self.anchor_frame,
        };
        if ramp_end > self.anchor_frame {
            let p_end = place(ramp_end);
            if target_pos <= p_end {
                let mut lo = self.anchor_frame;
                let mut hi = ramp_end;
                // Ramp is at most 10 ms (<= 10_000 frames at 1 MHz), so 20 bisections always finish.
                for _ in 0..24 {
                    if hi - lo <= 1 {
                        break;
                    }
                    let mid = lo + (hi - lo) / 2;
                    if place(mid) < target_pos {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                return if place(lo) >= target_pos { lo } else { hi };
            }
        }

        // Piece 3: after `ramp_end`, linear at `target_speed`.
        let p_base = place(ramp_end);
        let step = (self.target_speed() * rate_ratio).max(1e-12);
        let max_add = u64::MAX - ramp_end;
        let about = ((target_pos - p_base) / step).ceil().max(0.0);
        let mut n = if about >= max_add as f64 { u64::MAX } else { ramp_end + about as u64 };
        refine_first(place, target_pos, ramp_end, u64::MAX, &mut n)
    }

    /// Number of frames in `0..=limit` from `n0` until `pos_minus(behind, n0 + m) >= end`.
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until(
        &self,
        behind: u64,
        n0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        end: f64,
        limit: usize,
    ) -> usize {
        if limit == 0 {
            return 0;
        }
        if self.pos_minus(behind, n0, start_frames, file_rate, card_rate) >= end {
            return 0;
        }
        let last = n0.saturating_add(limit as u64);
        if self.pos_minus(behind, last, start_frames, file_rate, card_rate) < end {
            return limit;
        }
        let target_frame = self.first_frame_at_or_after(behind, end, start_frames, file_rate, card_rate);
        usize::try_from(target_frame.saturating_sub(n0)).unwrap_or(limit).min(limit)
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` on this line reaches `len`.
    /// During the 2 ms of a start the position doesn't move yet (rule 11).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_end(
        &self,
        behind: u64,
        n0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: u64,
        limit: usize,
    ) -> usize {
        let rise_end = self.start_at.saturating_add(start_frames).min(self.anchor_frame);
        let len_f = len as f64;
        if n0 >= rise_end {
            return self.frames_until(behind, n0, start_frames, file_rate, card_rate, len_f, limit);
        }
        if self.start_pos - behind as f64 >= len_f {
            return 0;
        }
        let rest = usize::try_from(rise_end - n0).unwrap_or(usize::MAX);
        if rest >= limit {
            return limit;
        }
        rest + self.frames_until(behind, rise_end, start_frames, file_rate, card_rate, len_f, limit - rest)
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` runs out of file (rule 31): at the end of
    /// a finished track, and before that at the end of the decoded part, less what the rate converter needs after it.
    /// `extra_reach` adds any key lock grain lookahead on top (rule 53).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_file_end(
        &self,
        behind: u64,
        n0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        sinc: &SincTable,
        extra_reach: f64,
        len: Option<u64>,
        decoded: u64,
        limit: usize,
    ) -> usize {
        let end = match len {
            Some(l) => l as f64,
            None => {
                let speeds = self.speeds_from(n0);
                let reach = sinc.reach_for_speeds(file_rate, card_rate, speeds, self.exact_zero);
                decoded as f64 - reach as f64 - extra_reach
            }
        };
        self.frames_until(behind, n0, start_frames, file_rate, card_rate, end, limit)
    }
}

/// Fixed 8-step local refinement for `first_frame_at_or_after` around a linear estimate.
fn refine_first(place: impl Fn(u64) -> f64, target_pos: f64, min_n: u64, max_n: u64, n: &mut u64) -> u64 {
    *n = (*n).clamp(min_n, max_n);
    for _ in 0..8 {
        if *n < max_n && place(*n) < target_pos {
            *n += 1;
        } else if *n > min_n && place(*n - 1) >= target_pos {
            *n -= 1;
        } else {
            break;
        }
    }
    *n
}

/// The lap before the one that plays, while the position is still on it (rule 32). Only after a loop became shorter
/// (rule 37): its laps count from 0 again, so the count doesn't tell that there was one before.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LapBefore {
    old_behind: u64,
    /// The lap that plays. Once another one plays, all this is over.
    behind: u64,
    /// The start of the loop, where the position goes over.
    start: u64,
}

/// Where the playhead reads: straight line, loop lap offset, and any running blend.
/// Kept separate from volume envelopes so speed changes and jumps stay independent of loudness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Playhead {
    /// Straight-line trajectory in track frames (rules 41 to 44).
    pub line: Line,
    /// Target speed waiting for the 2 ms start rise to finish (rule 42), and the output frame of its press.
    pub pending_start_tempo: Option<(f64, u64)>,
    /// Whole track frames behind the original straight line when lap 0 of the current loop began (or after Exit).
    pub base_behind: u64,
    /// Current lap of the active loop (`0` when no loop is on).
    pub lap: u64,
    /// Active single-voice behind offset (`base_behind + O(lap)`).
    pub behind: u64,
    /// Output frame from which the current position voice has been active, for rule 13 after track end.
    pub voice_since: u64,
    /// Output frame when the last start's starting point was heard (`start_at + start_frames`, or `0` after a hand start).
    pub start_heard_at: u64,
    /// Unique id of the current loop playback session (`0` when no loop is on).
    pub loop_id: u32,
    /// Loop geometry that produced the laps recorded under `loop_id`, for rule 29 history corrections.
    pub loop_spec: Loop,
    /// Currently running two-voice blend, if any.
    pub blend: Option<ActiveBlend>,
    /// Return blend waiting for `blend` to end after a late Exit (rule 29).
    pub pending_exit: Option<PendingExit>,
    /// The lap that the position is still on after the loop became shorter.
    pub lap_before: Option<LapBefore>,
}

impl Playhead {
    pub fn new(
        start_at: u64,
        start_frames: u64,
        start_pos: f64,
        start_speed: f64,
        loop_id: u32,
        loop_spec: Loop,
    ) -> Playhead {
        Playhead {
            line: Line::new(start_at, start_frames, start_pos, start_speed),
            pending_start_tempo: None,
            base_behind: 0,
            lap: 0,
            behind: 0,
            voice_since: start_at,
            start_heard_at: start_at.saturating_add(start_frames),
            loop_id,
            loop_spec,
            blend: None,
            pending_exit: None,
            lap_before: None,
        }
    }

    /// A deck that stands at `pos` when a hand comes. Nothing was started, so there is no starting point to go back to.
    pub fn standing(now: u64, pos: f64) -> Playhead {
        let line = Line { speed: 0.0, ..Line::steady_one(now, pos) };
        let no_loop = Loop { start: 0, length: 0.0 };
        Playhead { line, start_heard_at: 0, ..Playhead::new(now, 0, pos, 0.0, 0, no_loop) }
    }

    #[inline]
    pub fn start_at(&self) -> u64 {
        self.line.start_at
    }

    #[inline]
    pub fn start_pos(&self) -> f64 {
        self.line.start_pos
    }

    /// Straight-line `base_behind` for future laps of the current loop (accounts for a pending `rebase_on_end`).
    pub fn future_base_behind(&self) -> u64 {
        if self.blend.is_some_and(|b| b.rebase_on_end.is_some()) { self.target_behind() } else { self.base_behind }
    }

    /// The loop became shorter, and no blend is running (rule 37).
    pub fn shorten_loop(&mut self, loop_id: u32, loop_spec: Loop) {
        let old_behind = self.lap.checked_sub(1).map(|lap| self.base_behind.saturating_add(self.loop_spec.behind(lap)));
        self.start_loop(loop_id, loop_spec);
        self.lap_before =
            old_behind.map(|old_behind| LapBefore { old_behind, behind: self.behind, start: loop_spec.start });
    }

    /// Starts counting laps from 0 on the currently targeted reading line (rules 30 and 37).
    pub fn start_loop(&mut self, loop_id: u32, loop_spec: Loop) {
        self.lap_before = None;
        let target = self.target_behind();
        self.base_behind = target;
        self.lap = 0;
        if self.blend.is_none() {
            self.behind = target;
        }
        self.loop_id = loop_id;
        self.loop_spec = loop_spec;
        self.pending_exit = None;
    }

    /// The loop is off. The track goes on straight from the lap that has begun.
    pub fn end_loop(&mut self) {
        self.lap_before = None;
        self.base_behind = self.target_behind();
        self.lap = 0;
        self.loop_id = 0;
    }

    /// The output frame where the deck jumps next in the loop `lp`.
    pub fn next_jump(&self, lp: Loop, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        // A loop that was made shorter counts its laps from 0 after the blend (rule 37).
        let rebased = self.blend.is_some_and(|b| b.rebase_on_end.is_some());
        let next = if rebased { 1 } else { self.target_lap().saturating_add(1) };
        let place = lp.start.saturating_add(lp.behind(next)) as f64;
        self.line.first_frame_at_or_after(self.future_base_behind(), place, start_frames, file_rate, card_rate)
    }

    /// The behind offset that will be active once any running blend finishes.
    pub fn target_behind(&self) -> u64 {
        match self.blend {
            Some(b) => b.dest_behind(),
            None => self.behind,
        }
    }

    /// The lap that has begun (the new lap if a loop blend for this loop is running, else the current lap).
    pub fn target_lap(&self) -> u64 {
        match self.blend {
            Some(b) if b.loop_id != 0 && b.loop_id == self.loop_id => b.new_lap,
            _ => self.lap,
        }
    }

    /// Finishes `self.blend` if `frame` has reached its end.
    pub fn finish_blend_if_done(&mut self, frame: u64) {
        if let Some(b) = self.blend
            && frame >= b.end_frame()
        {
            self.finish_blend(b, b.end_frame());
        }
    }

    /// Before a hand comes: a blend that has lost its old lap has nothing left to blend (rule 37).
    pub fn finish_blend_if_alone(&mut self, now: u64) {
        if let Some(b) = self.blend.filter(|b| b.alone) {
            self.finish_blend(b, now);
        }
    }

    fn finish_blend(&mut self, b: ActiveBlend, at: u64) {
        let dest = b.dest_behind();
        self.behind = dest;
        self.voice_since = at;
        if let Some((new_id, new_lp)) = b.rebase_on_end {
            self.base_behind = dest;
            self.lap = 0;
            if self.loop_id != 0 {
                self.loop_id = new_id;
                self.loop_spec = new_lp;
                self.lap_before =
                    b.guard_start.map(|start| LapBefore { old_behind: b.old_behind, behind: dest, start });
            }
        } else if b.loop_id != 0 && b.loop_id == self.loop_id {
            self.lap = b.new_lap;
        }
        self.blend = None;
    }

    /// Applies any tempo move deferred during the 2 ms start rise once `frame` reaches its end (rule 42).
    /// Gives the output frame of its press.
    pub fn apply_pending_start_tempo(
        &mut self,
        frame: u64,
        tempo_frames: u64,
        file_rate: u32,
        card_rate: u32,
    ) -> Option<u64> {
        if frame >= self.start_heard_at
            && let Some((target_speed, pressed_at)) = self.pending_start_tempo.take()
        {
            self.line.move_to(frame, target_speed, tempo_frames, file_rate, card_rate);
            return Some(pressed_at);
        }
        None
    }

    /// Starts a way back of rule 29 at `now`, from the lap that plays. Without a length it is there at once.
    pub fn begin_way_back(&mut self, now: u64, exit: PendingExit) {
        self.pending_exit = None;
        if exit.blend_len == 0 {
            self.behind = exit.target_behind;
        } else {
            self.blend = Some(ActiveBlend {
                old_behind: self.behind,
                new_behind: exit.target_behind,
                old_lap: self.lap,
                new_lap: 0,
                loop_id: 0,
                fade: Fade::new(now, exit.blend_len),
                guard_start: None,
                rebase_on_end: None,
                alone: false,
            });
        }
        self.base_behind = exit.target_behind;
        self.voice_since = now;
        self.lap = 0;
    }

    /// The sound comes back at this frame after a hole: an old lap that was silent takes no part in a blend (rule 37).
    pub fn come_back_alone(&mut self) {
        if let Some(b) = &mut self.blend {
            b.alone = true;
        }
    }

    /// Raw straight place of the current loop (relative to `base_behind`) at output frame `n`, not clamped at rise.
    pub fn straight_place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        self.line.pos_minus(self.base_behind, n, start_frames, file_rate, card_rate)
    }

    /// Track frame for a specific `behind` offset at output frame `n`. During the 2 ms rise it stays at `start_pos`.
    pub fn voice_place_at(&self, behind: u64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        let clamped_n = n.max(self.start_heard_at);
        self.line.pos_minus(behind, clamped_n, start_frames, file_rate, card_rate)
    }

    /// Where the deck is at output frame `n`: how far behind the line, and what was heard then.
    ///
    /// The lap is the one that the position is on (rule 32). It goes over where the next lap reaches the start of the loop,
    /// and not where the blend ends: a slower tempo can move that moment to after the blend.
    fn whereabouts(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> (u64, HeardFrame) {
        let place = |behind: u64| self.voice_place_at(behind, n, start_frames, file_rate, card_rate);
        // Asked of the straight place, as `next_jump` does. The place of the lap itself is a smaller number, so it can be
        // rounded the other way, and the position would go over one frame after the jump.
        let before = |start: u64, behind: u64| {
            place(self.base_behind) < start.saturating_add(behind).saturating_sub(self.base_behind) as f64
        };
        let at = |behind: u64, pos: f64, loop_id: u32, lap: u64| {
            let lap = if loop_id == 0 { 0 } else { u32::try_from(lap).unwrap_or(u32::MAX) };
            (behind, HeardFrame { pos, loop_id, lap })
        };
        if let Some(b) = self.blend.filter(|b| n < b.end_frame()) {
            if b.fade.back.is_some() {
                return at(b.old_behind, place(b.old_behind), self.loop_id, 0);
            }
            // Keep `b.loop_id` while a `pending_exit` waits for `b` to finish, so frames heard during `b`
            // are corrected once that way back begins (rule 29).
            let known = b.loop_id == self.loop_id || self.pending_exit.is_some();
            let loop_id = if known { b.loop_id } else { 0 };
            if b.guard_start.is_some_and(|start| before(start, b.new_behind)) {
                return at(b.old_behind, place(b.old_behind), loop_id, b.old_lap);
            }
            return at(b.new_behind, place(b.new_behind), loop_id, b.new_lap);
        }
        if let Some(pe) = self.pending_exit {
            return at(pe.target_behind, place(pe.target_behind), 0, 0);
        }
        let lap_before = self.lap_before.filter(|last| last.behind == self.behind);
        if let Some(last) = lap_before.filter(|last| before(last.start, last.behind)) {
            return at(last.old_behind, place(last.old_behind), 0, 0);
        }
        if self.loop_id != 0 && self.lap > 0 && before(self.loop_spec.start, self.behind) {
            let behind = self.base_behind.saturating_add(self.loop_spec.behind(self.lap - 1));
            return at(behind, place(behind), self.loop_id, self.lap - 1);
        }
        at(self.behind, place(self.behind), self.loop_id, self.lap)
    }

    /// Position and lap belonging to output frame `n` (rules 11 and 32).
    pub fn heard_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> HeardFrame {
        if n < self.start_heard_at {
            let lap = u32::try_from(self.lap).unwrap_or(u32::MAX);
            return HeardFrame { pos: self.line.start_pos, loop_id: self.loop_id, lap };
        }
        self.whereabouts(n, start_frames, file_rate, card_rate).1
    }

    /// Behind offset of the voice that defines the position at output frame `n`.
    pub fn position_behind_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        self.whereabouts(n, start_frames, file_rate, card_rate).0
    }

    /// Track position belonging to output frame `n` for `status()` (rules 11 and 32).
    pub fn place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        if n < self.start_heard_at {
            return self.line.start_pos;
        }
        // When blend length is 0 (e.g. 1 Hz card), wrap immediately at `J` so `status()` stays block-size invariant.
        if self.loop_id != 0 && self.blend.is_none() && self.pending_exit.is_none() {
            let straight = self.straight_place_at(n, start_frames, file_rate, card_rate);
            let lap = crate::loops::lap_at_place(self.loop_spec, straight);
            if lap > self.lap {
                let behind = self.base_behind.saturating_add(self.loop_spec.behind(lap));
                return self.voice_place_at(behind, n, start_frames, file_rate, card_rate);
            }
        }
        self.heard_at(n, start_frames, file_rate, card_rate).pos
    }

    /// Behind offset of the voice that could run out of decoded audio first (rules 24, 37 and 53).
    /// An outgoing blend voice that finishes before reaching `decoded - reach` will not underrun.
    #[allow(clippy::too_many_arguments)]
    pub fn underrun_behind(
        &self,
        now: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        sinc: &SincTable,
        extra_reach: f64,
        decoded: u64,
    ) -> u64 {
        let Some(b) = self.blend else {
            return self.behind;
        };
        if b.alone {
            return b.dest_behind();
        }
        let speeds = self.line.speeds_from(now);
        let reach = sinc.reach_for_speeds(file_rate, card_rate, speeds, self.line.exact_zero) as f64 + extra_reach;
        let out_behind = if b.fade.back.is_some() { b.new_behind } else { b.old_behind };
        let in_behind = b.dest_behind();
        let last = b.end_frame().saturating_sub(1);
        let out_at_last = self.line.pos_minus(out_behind, last, start_frames, file_rate, card_rate);
        if out_at_last >= decoded as f64 - reach { out_behind.min(in_behind) } else { in_behind }
    }

    /// First output frame `>= self.line.start_at` where the loop's straight place reaches `target_pos` (rules 30 and 46).
    pub fn first_frame_for_straight(&self, target_pos: f64, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        self.line.first_frame_at_or_after(self.base_behind, target_pos, start_frames, file_rate, card_rate)
    }

    /// The frame where the position goes over from the old lap of a loop jump to the new one, if that is still ahead of
    /// `now` (rule 32). With a slower tempo it can come after the end of the blend.
    pub fn next_position_jump(&self, now: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> Option<u64> {
        let (start, behind) = match (self.blend, self.lap_before) {
            (Some(b), _) if b.fade.back.is_some() => return None,
            (Some(b), _) => (b.guard_start?, b.new_behind),
            (None, Some(before)) if before.behind == self.behind => (before.start, self.behind),
            (None, _) if self.loop_id != 0 && self.lap > 0 => (self.loop_spec.start, self.behind),
            (None, _) => return None,
        };
        let begin = start.saturating_add(behind).saturating_sub(self.base_behind);
        let jump = self.first_frame_for_straight(begin as f64, start_frames, file_rate, card_rate);
        (jump > now).then_some(jump)
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` reaches `len`.
    /// During the 2 ms of a start the track can't end, because the position doesn't move yet (rule 11).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_end(
        &self,
        behind: u64,
        n0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: u64,
        limit: usize,
    ) -> usize {
        self.line.frames_until_end(behind, n0, start_frames, file_rate, card_rate, len, limit)
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` has only one fall left in the decoded part.
    /// `extra_reach` adds any key lock grain lookahead on top (rule 53).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_underrun(
        &self,
        behind: u64,
        n0: u64,
        start_frames: u64,
        stop_frames: usize,
        file_rate: u32,
        card_rate: u32,
        sinc: &SincTable,
        extra_reach: f64,
        decoded: u64,
        limit: usize,
    ) -> usize {
        if self.line.exact_zero && extra_reach == 0.0 {
            let end = decoded as f64 - fall_before_underrun(stop_frames, file_rate, card_rate);
            return self.line.frames_until(behind, n0, start_frames, file_rate, card_rate, end, limit);
        }
        let speeds = self.line.speeds_from(n0);
        let reach = sinc.reach_for_speeds(file_rate, card_rate, speeds, self.line.exact_zero) as f64 + extra_reach;
        let end = decoded as f64 - reach;
        // Check `pos(n0 + m + stop_frames) >= decoded - reach`.
        let future_n0 = n0.saturating_add(stop_frames as u64);
        self.line.frames_until(behind, future_n0, start_frames, file_rate, card_rate, end, limit)
    }
}

/// Track frames advanced per output frame at normal speed.
pub(crate) fn step_for(file_rate: u32, card_rate: u32) -> f64 {
    f64::from(file_rate) / f64::from(card_rate.max(1))
}

/// Track frames that one fall needs before the decoded part runs out at normal speed.
pub(crate) fn fall_before_underrun(stop_frames: usize, file_rate: u32, card_rate: u32) -> f64 {
    stop_frames as f64 * step_for(file_rate, card_rate) + SincTable::reach(file_rate, card_rate) as f64
}

/// Track frames that one fall needs before the decoded part runs out at these speeds.
pub(crate) fn fall_before_underrun_speed(
    stop_frames: usize,
    file_rate: u32,
    card_rate: u32,
    speeds: [f64; 2],
    exact_zero: bool,
    sinc: &SincTable,
) -> f64 {
    if exact_zero {
        return fall_before_underrun(stop_frames, file_rate, card_rate);
    }
    stop_frames as f64 * speeds[0].max(speeds[1]) * step_for(file_rate, card_rate)
        + sinc.reach_for_speeds(file_rate, card_rate, speeds, false) as f64
}

/// Rounds a raw track position to a valid paused whole frame (rules 9 and 10).
pub(crate) fn round_pause_pos(raw: f64, len: Option<u64>) -> u64 {
    let whole = if raw.is_finite() && raw >= 0.0 { raw.round().min(MAX_FRAMES as f64) as u64 } else { 0 };
    match len {
        Some(0) => 0,
        Some(l) => whole.min(l - 1),
        None => whole.min(MAX_FRAMES - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the area under the speed, added up in small slices.
    #[test]
    fn a_bent_change_of_speed_covers_the_area_under_its_curve() {
        for (from, to, len) in [(1.06, 0.0, 441_u64), (0.0, 0.84, 1920), (1.16, 0.84, 7), (1.0, 0.0, 1)] {
            let (file_rate, card_rate, at) = (48_000, 44_100, 1000);
            let mut line = Line::new(0, 88, 0.0, from);
            let begin = line.pos_exact_at(at, file_rate, card_rate).to_f64();
            line.bend_to(at, to, len, file_rate, card_rate);
            let speed = |k: f64| from + (to - from) * soft(k / len as f64);
            let mut area = 0.0;
            for k in 0..=len + 50 {
                let got = line.pos_exact_at(at + k, file_rate, card_rate).to_f64();
                let wanted = begin + area * f64::from(file_rate) / f64::from(card_rate);
                assert!((got - wanted).abs() < 1e-4, "{from} to {to}, frame {k}: {got} and not {wanted}");
                assert!((line.speed_at(at + k) - speed(k as f64)).abs() < 1e-12, "{from} to {to}, frame {k}");
                area += (0..64).map(|i| speed(k as f64 + (f64::from(i) + 0.5) / 64.0) / 64.0).sum::<f64>();
            }
        }
    }

    #[test]
    fn three_hours_with_move_every_10ms_matches_exact_sum() {
        let card_rate = 44_100u32;
        let file_rate = 96_000u32;
        let r = 441u64; // 10 ms at 44.1 kHz
        let start_frames = 88u64;
        let mut line = Line::new(0, start_frames, 0.0, 1.0);

        // 3 hours = 1_080_000 moves of 10 ms each, alternating between +16% and -16%.
        // Exact displacement per 10 ms ramp from a to b is (a + b) * R / 2 * (file_rate / card_rate).
        // Alternating 1.0 -> 1.16 -> 0.84 -> 1.16 -> ...:
        // Move 0 (1.0 -> 1.16): avg speed 1.08.
        // Moves 1..1_079_999 (alternating 1.16 <-> 0.84): avg speed exact 1.0!
        let moves = 3 * 3600 * 100u64;
        let mut frame = start_frames;
        let mut exact_num = 0_i128; // in units of (1 / (200 * card_rate)) * file_rate * R
        let mut cur_s_pct = 100_i128; // speed * 100

        for i in 0..moves {
            let next_s_pct = if i % 2 == 0 { 116_i128 } else { 84_i128 };
            line.move_to(frame, next_s_pct as f64 / 100.0, r, file_rate, card_rate);
            exact_num += (cur_s_pct + next_s_pct) * i128::from(r);
            cur_s_pct = next_s_pct;
            frame += r;
        }
        let got = line.pos_minus(0, frame, start_frames, file_rate, card_rate);
        let exact = (exact_num as f64 * f64::from(file_rate)) / (200.0 * f64::from(card_rate));
        let err = (got - exact).abs();
        assert!(err < 1e-4, "3-hour error {err} frames (got {got}, exact {exact})");
    }

    #[test]
    fn line_ramp_formula_matches_rule_41() {
        let card_rate = 44_100u32;
        let file_rate = 48_000u32;
        let s = 88u64;
        let r = 441u64;
        let mut line = Line::new(100, s, 500.0, 1.0);
        let at = 100 + s + 1000;
        let pos_at = line.pos_minus(0, at, s, file_rate, card_rate);
        line.move_to(at, 1.12, r, file_rate, card_rate);

        for k in [0u64, 1, 100, 220, 441, 1000] {
            let got = line.pos_minus(0, at + k, s, file_rate, card_rate);
            let ratio = f64::from(file_rate) / f64::from(card_rate);
            let want = if k <= r {
                pos_at + (1.0 * k as f64 + 0.12 * (k * k) as f64 / (2.0 * r as f64)) * ratio
            } else {
                pos_at + (1.06 * r as f64 + 1.12 * (k - r) as f64) * ratio
            };
            assert!((got - want).abs() < 1e-9, "k={k}: got {got} want {want}");
        }
    }

    /// A hand can leave the deck a very small part of a frame before a whole one. That part is lost when the place is
    /// written as a big number, and stays when it is written as a small one.
    #[test]
    fn the_position_goes_over_at_the_jump_when_the_place_is_rounded() {
        let lp = Loop { start: 5000, length: 10_000.0 };
        let mut head = Playhead::new(0, 0, 0.0, 1.0, 1, lp);
        head.line = Line::steady_one(1000, 5000.0);
        head.line.anchor_pos = ExactPos::from_f64(5000.0).sub(ExactPos::from_f64(8e-13));
        let jump = head.next_jump(lp, 0, 48_000, 48_000);
        assert_eq!(jump, 11_000);
        head.lap = 1;
        head.behind = lp.behind(1);
        let laps = [jump - 1, jump].map(|n| head.heard_at(n, 0, 48_000, 48_000).lap);
        assert_eq!(laps, [0, 1]);
    }
}
