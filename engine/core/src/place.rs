use crate::history::HeardFrame;
use crate::laps::Laps;
use crate::loops::{ActiveBlend, Fade, PendingExit};
use crate::sinc::{SincTable, float, track_pos_lap};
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

    /// Track frames for each output frame at normal speed. This gives the same numbers as `div`, much faster: every place of
    /// every frame needs it.
    #[inline]
    pub fn ratio(file_rate: u32, card_rate: u32) -> ExactPos {
        let card_rate = card_rate.max(1);
        if file_rate == card_rate {
            return ExactPos::from_f64(1.0);
        }
        let (file, card) = (f64::from(file_rate), f64::from(card_rate));
        let hi = file / card;
        // What is left of a division is an exact number.
        ExactPos { hi, lo: hi.mul_add(-card, file) / card }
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

/// What the edge of the wheel adds to the speed of a line (rule 85). It goes on like this until it is set again.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Push {
    speed: f64,
    /// The output frame since when.
    since: u64,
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
    /// The nudge that goes on. Everything before it is in `anchor_pos` already.
    pub push: Push,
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
            push: Push::default(),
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
            push: Push::default(),
            exact_zero: false,
        }
    }

    /// Exact raw straight track position at signed output frame `n` (may lie before `anchor_frame` or before 0).
    /// Used when lead grains of a key lock machine look before the start of a sound.
    pub fn pos_exact_at_signed(&self, n: i64, file_rate: u32, card_rate: u32) -> ExactPos {
        if n >= 0 && (n as u64) >= self.anchor_frame {
            return self.pos_exact_at(n as u64, file_rate, card_rate);
        }
        let ratio = ExactPos::ratio(file_rate, card_rate);
        let before = (i128::from(self.anchor_frame) - i128::from(n)) as f64;
        let delta = ExactPos::from_f64(before).mul(ExactPos::from_f64(self.speed)).mul(ratio);
        self.pushed(self.anchor_pos.sub(delta), i128::from(n) - i128::from(self.push.since), ratio)
    }

    /// `pos` with the nudge that goes on, `frames` after it began.
    #[inline]
    fn pushed(&self, pos: ExactPos, frames: i128, ratio: ExactPos) -> ExactPos {
        if self.push.speed == 0.0 {
            return pos;
        }
        pos.add(ExactPos::from_f64(self.push.speed).mul(ExactPos::from_f64(float(frames))).mul(ratio))
    }

    /// From output frame `at` on, the edge of the wheel adds `speed` to the speed of this line (rule 85).
    pub fn push(&mut self, at: u64, speed: f64, file_rate: u32, card_rate: u32) {
        if speed == 0.0 && self.push.speed == 0.0 {
            return;
        }
        if self.exact_zero {
            self.anchor_pos = self.pos_exact_at(at, file_rate, card_rate);
            self.anchor_frame = at;
            self.exact_zero = false;
        } else {
            let ratio = ExactPos::ratio(file_rate, card_rate);
            self.anchor_pos = self.pushed(self.anchor_pos, i128::from(at) - i128::from(self.push.since), ratio);
        }
        self.push = Push { speed, since: at };
    }

    /// Speed that this line reaches once any ongoing ramp finishes.
    #[inline]
    pub fn target_speed(&self) -> f64 {
        self.push.speed
            + match self.ramp {
                Some(r) => r.target,
                None => self.speed,
            }
    }

    /// Playback speed at output frame `n`.
    #[inline]
    pub fn speed_at(&self, n: u64) -> f64 {
        self.own_speed_at(n) + self.push.speed
    }

    /// The same without the nudge.
    #[inline]
    pub fn own_speed_at(&self, n: u64) -> f64 {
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
        if self.frames_left_of_ramp(n) > 0 {
            [self.speed + self.push.speed, self.target_speed()]
        } else {
            [self.target_speed(); 2]
        }
    }

    /// Output frames from `n` until the ramp is over, or 0 when none goes on.
    #[inline]
    pub fn frames_left_of_ramp(&self, n: u64) -> usize {
        let end = self.anchor_frame.saturating_add(self.ramp.map_or(0, |r| r.len));
        usize::try_from(end.saturating_sub(n)).unwrap_or(usize::MAX)
    }

    /// Starts a new ramp from the speed reached at `at` to `new_speed` over `ramp_frames` (rule 41). A nudge goes on.
    pub fn move_to(&mut self, at: u64, new_speed: f64, ramp_frames: u64, file_rate: u32, card_rate: u32) {
        let cur_speed = self.own_speed_at(at);
        if self.exact_zero && new_speed == 1.0 && cur_speed == 1.0 {
            return;
        }
        let new_pos = self.pos_exact_at(at, file_rate, card_rate);
        self.anchor_frame = at;
        self.anchor_pos = new_pos;
        self.push.since = at;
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
        let ratio = ExactPos::ratio(file_rate, card_rate);
        self.pushed(self.own_pos_exact_at(n, ratio), i128::from(n) - i128::from(self.push.since), ratio)
    }

    /// The same without the nudge that goes on.
    fn own_pos_exact_at(&self, n: u64, ratio: ExactPos) -> ExactPos {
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
                // After `R`: b * (k - R).
                let d_after = ExactPos::from_f64(r.target).mul(ExactPos::from_f64((k - r.len) as f64));
                self.way_of_ramp(r).add(d_after)
            }
        };
        self.anchor_pos.add(d_out.mul(ratio))
    }

    /// Track position for a voice shifted back by `behind` whole track frames at output frame `n`.
    /// When `exact_zero`, delegates to the exact `i128` rational path so 0% tempo stays bit-for-bit unchanged.
    #[inline]
    pub fn pos_minus(&self, behind: i64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        if self.exact_zero {
            let k = n.saturating_sub(self.start_at);
            return track_pos_lap(self.start_pos, behind, k, start_frames, file_rate, card_rate);
        }
        let raw = self.pos_exact_at(n, file_rate, card_rate);
        if behind == 0 { raw.to_f64() } else { raw.sub(ExactPos::from_f64(behind as f64)).to_f64() }
    }

    /// The places of `out.len()` output frames from `n0` on. Each is the very number that `pos_minus` gives.
    pub fn places(&self, behind: i64, n0: u64, start_frames: u64, file_rate: u32, card_rate: u32, out: &mut [f64]) {
        if self.exact_zero {
            for (n, place) in (n0..).zip(out) {
                *place = self.pos_minus(behind, n, start_frames, file_rate, card_rate);
            }
            return;
        }
        let ratio = ExactPos::ratio(file_rate, card_rate);
        let place = |own: ExactPos, n: u64| {
            let raw = self.pushed(own, i128::from(n) - i128::from(self.push.since), ratio);
            if behind == 0 { raw.to_f64() } else { raw.sub(ExactPos::from_f64(behind as f64)).to_f64() }
        };
        // From the frame after this one on, the speed stays the same.
        let steady = self.anchor_frame.saturating_add(self.ramp.map_or(0, |r| r.len));
        let before = usize::try_from(steady.saturating_add(1).saturating_sub(n0)).unwrap_or(usize::MAX).min(out.len());
        let (first, rest) = out.split_at_mut_checked(before).unwrap_or_default();
        for (n, slot) in (n0..).zip(first) {
            *slot = place(self.own_pos_exact_at(n, ratio), n);
        }
        let n0 = n0.saturating_add(before as u64);
        let way = |speed: f64, frames: u64| ExactPos::from_f64(speed).mul(ExactPos::from_f64(frames as f64));
        // The formulas of `own_pos_exact_at`, with what is the same for all frames calculated once.
        match self.ramp.filter(|r| r.len > 0) {
            Some(r) => {
                let ramp = self.way_of_ramp(r);
                for (n, slot) in (n0..).zip(rest) {
                    *slot = place(self.anchor_pos.add(ramp.add(way(r.target, n - steady)).mul(ratio)), n);
                }
            }
            None => {
                let speed = self.ramp.map_or(self.speed, |r| r.target);
                for (n, slot) in (n0..).zip(rest) {
                    *slot = place(self.anchor_pos.add(way(speed, n - steady).mul(ratio)), n);
                }
            }
        }
    }

    /// How far a whole ramp takes the track, in output frames at normal speed: (a + b) * R / 2.
    #[inline]
    fn way_of_ramp(&self, r: SpeedRamp) -> ExactPos {
        let (a, b) = (ExactPos::from_f64(self.speed), ExactPos::from_f64(r.target));
        a.add(b).mul(ExactPos::from_f64(r.len as f64)).mul(ExactPos::from_f64(0.5))
    }

    /// First output frame `>= self.start_at` where `self.pos_minus(behind, n) >= target_pos`.
    pub fn first_frame_at_or_after(
        &self,
        behind: i64,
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
            let step = ((self.speed + self.push.speed) * rate_ratio).max(1e-12);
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

    /// Whether the place surely stays more than a track frame before `end` from output frame `n0` to `n`. That costs much less
    /// than an exact place, and the rounding here is far smaller than a frame.
    #[inline]
    fn stays_before(&self, end: f64, behind: i64, (n0, n): (u64, u64), file_rate: u32, card_rate: u32) -> bool {
        let fastest = self.ramp.map_or(self.speed, |r| r.target.max(self.speed)).max(0.0);
        let own = fastest * n.saturating_sub(self.anchor_frame) as f64;
        let pushed = self.push.speed.max(0.0) * n.saturating_sub(self.push.since) as f64;
        let most = self.anchor_pos.hi - behind as f64 + (own + pushed) * step_for(file_rate, card_rate);
        n0 >= self.anchor_frame && n0 >= self.push.since && most < end - 1.0
    }

    /// Whether `first_frame_at_or_after` surely gives a frame after `n`, asked at output frame `now`. A nudge asks that at every
    /// frame, and the frame itself takes many exact places.
    #[inline]
    pub fn comes_after(
        &self,
        behind: i64,
        target_pos: f64,
        (now, n): (u64, u64),
        file_rate: u32,
        card_rate: u32,
    ) -> bool {
        let slowest = self.ramp.map_or(self.speed, |r| r.target.min(self.speed)) + self.push.speed;
        // On a line that goes back, the target could lie behind.
        slowest >= 0.0 && self.stays_before(target_pos, behind, (now, n), file_rate, card_rate)
    }

    /// Number of frames in `0..=limit` from `n0` until `pos_minus(behind, n0 + m) >= end`.
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until(
        &self,
        behind: i64,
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
        let last = n0.saturating_add(limit as u64);
        if self.stays_before(end, behind, (n0, last), file_rate, card_rate) {
            return limit;
        }
        if self.pos_minus(behind, n0, start_frames, file_rate, card_rate) >= end {
            return 0;
        }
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
        behind: i64,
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
        behind: i64,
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

/// The lap before the newest one, while the position is still on it: until the newest lap comes to the start of the loop
/// (rule 32). With a slower tempo, that can be after the end of the blend.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LapBefore {
    pub behind: i64,
    pub lap: u64,
    /// The loop that it is a lap of, for rule 29. `0` when the laps were counted from 0 again since then.
    pub loop_id: u32,
    /// The start of the loop, where the position goes over.
    pub start: i64,
}

/// Where the playhead reads: straight line, loop lap offset, and any running blend.
/// Kept separate from volume envelopes so speed changes and jumps stay independent of loudness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Playhead {
    /// Straight-line trajectory in track frames (rules 41 to 44).
    pub line: Line,
    /// Target speed waiting for the 2 ms start rise to finish (rule 42), and the output frame of its press.
    pub pending_start_tempo: Option<(f64, u64)>,
    /// The newest lap of the deck, in the loop `loop_spec`. During the blend of a jump, that is the one that rises.
    pub laps: Laps,
    /// The place where the last blend leads, as whole track frames behind the line. It differs from the deck's own while a
    /// jump that nobody could foresee waits for another blend (rule 72).
    pub sound: i64,
    /// What was heard until the start had risen: its starting point (rule 10).
    pub point: f64,
    /// Output frame from which the current position voice has been active, for rule 13 after track end.
    pub voice_since: u64,
    /// Output frame when the last start's starting point was heard (`start_at + start_frames`, or `0` after a hand start).
    pub start_heard_at: u64,
    /// Until this output frame, the position is the starting point (rule 11). It is the same as `start_heard_at`, but a hand that
    /// comes earlier moves the track from there on, and a press can still mean the starting point (rule 10).
    pub still_until: u64,
    /// Output frame from which moves of the tempo and nudges count (rules 42 and 85): the end of the last start. After a return
    /// by Play it is earlier than `start_heard_at`, because the deck moves with the ghost from `at` on (rule 90).
    pub free_at: u64,
    /// Unique id of the current loop playback session (`0` when no loop is on).
    pub loop_id: u32,
    /// Loop geometry that produced the laps recorded under `loop_id`, for rule 29 history corrections.
    pub loop_spec: Loop,
    /// Currently running two-voice blend, if any.
    pub blend: Option<ActiveBlend>,
    /// Return blend waiting for `blend` to end after a late Exit (rule 29).
    pub pending_exit: Option<PendingExit>,
    pub before: Option<LapBefore>,
    /// The loop got another size since it was turned on. What was heard before that is no lap to go back to (rule 76).
    pub resized: bool,
    /// The lap that a jump nobody could foresee went straight to, or 0. An Exit goes back no further than to that lap (rule 76).
    pub straight_to: u64,
    /// The sound of a hand still goes on alone after a return. The deck comes in during this blend (rules 72 and 91).
    pub enters: Option<Fade>,
}

/// Output frames whose places are calculated together.
const HEARD_CHUNK: usize = 64;

/// What `Playhead::loop_spec` is without a loop.
pub(crate) const NO_LOOP: Loop = Loop { start: 0, length: 0.0 };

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
            laps: Laps::default(),
            sound: 0,
            point: start_pos,
            voice_since: start_at,
            start_heard_at: start_at.saturating_add(start_frames),
            still_until: start_at.saturating_add(start_frames),
            free_at: start_at.saturating_add(start_frames),
            loop_id,
            loop_spec,
            blend: None,
            pending_exit: None,
            before: None,
            resized: false,
            straight_to: 0,
            enters: None,
        }
    }

    /// A deck that stands at `pos` when a hand comes. Nothing was started, so there is no starting point to go back to.
    pub fn standing(now: u64, pos: f64) -> Playhead {
        let line = Line { speed: 0.0, ..Line::steady_one(now, pos) };
        Playhead { line, start_heard_at: 0, still_until: 0, free_at: 0, ..Playhead::new(now, 0, pos, 0.0, 0, NO_LOOP) }
    }

    #[inline]
    pub fn start_at(&self) -> u64 {
        self.line.start_at
    }

    /// How many track frames the deck is behind its line: the newest lap.
    #[inline]
    pub fn behind(&self) -> i64 {
        self.laps.behind(self.loop_spec.length)
    }

    /// The laps as they count from the end of any running blend on, seen from lap 0. A loop that was made shorter counts them
    /// from 0 again there (rule 37).
    pub fn future_laps(&self) -> Laps {
        let mut laps = self.laps;
        if self.is_rebased() {
            laps.count_again(self.loop_spec.length);
        }
        laps.in_lap_0()
    }

    fn is_rebased(&self) -> bool {
        self.blend.is_some_and(|b| b.rebase_on_end.is_some())
    }

    /// The laps count from 0 again, from the newest one, and what is left of it is carried on (rule 77).
    pub fn count_again(&mut self) {
        self.laps.count_again(self.loop_spec.length);
        self.straight_to = 0;
        if let Some(before) = &mut self.before {
            before.loop_id = 0;
        }
    }

    /// The loop became shorter, and no blend is running (rule 37). The position can still be on the lap before.
    pub fn shorten_loop(&mut self, loop_id: u32, loop_spec: Loop) {
        self.count_again();
        (self.loop_id, self.loop_spec, self.pending_exit) = (loop_id, loop_spec, None);
    }

    /// Starts counting laps from 0 on the newest lap (rules 30 and 37).
    pub fn start_loop(&mut self, loop_id: u32, loop_spec: Loop) {
        self.shorten_loop(loop_id, loop_spec);
        self.leave_before();
        self.resized = false;
    }

    /// The loop is off. The track goes on straight from the lap that has begun.
    pub fn end_loop(&mut self) {
        self.count_again();
        self.loop_id = 0;
        self.leave_before();
    }

    /// The loop is off, and the deck goes to the ghost of slip (rule 90). The sound follows as soon as it can (rule 72).
    pub fn leave_loop_to(&mut self, now: u64, to: Laps) {
        (self.laps, self.loop_id, self.voice_since) = (to, 0, now);
        (self.before, self.pending_exit, self.resized) = (None, None, false);
        if let Some(b) = &mut self.blend {
            b.rebase_on_end = None;
        }
    }

    /// The deck is in another place of its line. If it still stands at its starting point at `now`, that is on the line too: where
    /// the deck is at the end of the start (rules 80 and 90).
    pub fn point_from_line(&mut self, now: u64, start_frames: u64, file_rate: u32, card_rate: u32) {
        if now < self.still_until {
            self.point = self.line.pos_minus(self.behind(), self.still_until, start_frames, file_rate, card_rate);
        }
    }

    /// The track moves from `now` on, also when the 2 ms of its start aren't over. A press can still mean the starting point.
    pub fn move_from(&mut self, now: u64) {
        self.still_until = self.still_until.min(now);
    }

    /// Without a blend, the position is on the newest lap from now on.
    fn leave_before(&mut self) {
        if self.blend.is_none() {
            self.before = None;
        }
    }

    /// The output frame where the deck jumps next in the loop `lp`.
    pub fn next_jump(&self, lp: Loop, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        let laps = self.future_laps();
        let next = if self.is_rebased() { 1 } else { self.laps.lap.saturating_add(1) };
        let place = laps.start_of(&lp, next);
        self.line.first_frame_at_or_after(laps.base, place, start_frames, file_rate, card_rate)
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
        self.voice_since = at;
        self.blend = None;
        let goes_on = b.loop_id != 0 && b.loop_id == self.loop_id;
        if !goes_on {
            self.before = None;
        } else if let Some((new_id, new_lp)) = b.rebase_on_end {
            self.shorten_loop(new_id, new_lp);
        }
    }

    /// Begins the blend from the sound to the place where the deck is now (rules 31 and 72).
    pub fn blend_to_deck(&mut self, fade: Fade, of_loop: bool) {
        let new_behind = self.behind();
        self.blend = Some(ActiveBlend {
            old_behind: self.sound,
            new_behind,
            loop_id: self.loop_id,
            fade,
            of_loop,
            rebase_on_end: None,
            alone: false,
        });
        self.sound = new_behind;
    }

    /// The deck comes in during `fade`, which has begun, and the sound of a hand falls by itself (rules 72 and 91).
    pub fn come_in(&mut self, fade: Fade) {
        self.blend = Some(ActiveBlend {
            old_behind: self.sound,
            new_behind: self.sound,
            loop_id: self.loop_id,
            fade,
            of_loop: false,
            rebase_on_end: None,
            alone: true,
        });
    }

    /// The deck goes on to lap `lap` of its loop. The position follows where that reaches the start of the loop (rule 32).
    pub fn go_to_lap(&mut self, lap: u64) {
        let (behind, start) = (self.behind(), i64::try_from(self.loop_spec.start).unwrap_or(i64::MAX));
        self.before = Some(LapBefore { behind, lap: self.laps.lap, loop_id: self.loop_id, start });
        self.laps.lap = lap;
    }

    /// A jump that nobody could foresee goes straight to lap `lap`, which begins too soon for a blend of its own (rule 72).
    pub fn go_straight_to_lap(&mut self, lap: u64) {
        self.go_to_lap(lap);
        self.straight_to = lap;
    }

    /// The deck jumps by `distance` frames, and its loop with it. The laps go on, and the sound follows later (rules 72 and 79).
    pub fn jump(&mut self, distance: i64) {
        self.laps.jump(distance);
        self.loop_spec.start = self.loop_spec.start.saturating_add_signed(distance);
        if let Some(before) = &mut self.before {
            before.behind = before.behind.saturating_sub(distance);
            before.start = before.start.saturating_add(distance);
        }
        if let Some(exit) = &mut self.pending_exit {
            exit.to.jump(distance);
        }
        if let Some((_, lp)) = self.blend.as_mut().and_then(|b| b.rebase_on_end.as_mut()) {
            lp.start = lp.start.saturating_add_signed(distance);
        }
    }

    /// The loop gets another size (rule 76). `straight` is the place on the line at this frame. Gives how many frames the deck
    /// goes back.
    pub fn resize_loop(&mut self, loop_id: u32, straight: f64, new: Loop) -> i64 {
        let old = self.loop_spec.length;
        self.count_again();
        // While the position is still on the lap before, the newest lap hasn't come to the start yet, so it stays.
        let back = self.laps.resize(straight, old, &new);
        (self.loop_id, self.loop_spec, self.resized) = (loop_id, new, true);
        if let Some(b) = &mut self.blend {
            b.rebase_on_end = None;
        }
        // Without a blend only the newest lap sounds, so the position is there, also before the start of the loop.
        self.leave_before();
        if let Some(before) = &mut self.before {
            // What is heard until the blend is over comes before every jump of the new size. An Exit that heard it goes back as far
            // as it can: to lap 0 (rules 29 and 76).
            (before.loop_id, before.lap) = (loop_id, 0);
        }
        back
    }

    /// The starting point goes along with a jump during the 2 ms of the start (rule 80).
    pub fn shift_point(&mut self, distance: i64) {
        self.point += distance as f64;
    }

    /// The deck makes no sound, or not yet: so there is nothing to blend.
    pub fn be_there(&mut self) {
        (self.blend, self.enters) = (None, None);
        self.sound = self.behind();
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
        if frame >= self.free_at
            && let Some((target_speed, pressed_at)) = self.pending_start_tempo.take()
        {
            self.line.move_to(frame, target_speed, tempo_frames, file_rate, card_rate);
            return Some(pressed_at);
        }
        None
    }

    /// Starts a way back of rule 29 at `now`, from the lap that plays. Without a length it is there at once.
    pub fn begin_way_back(&mut self, now: u64, exit: PendingExit) {
        (self.pending_exit, self.before) = (None, None);
        (self.laps, self.loop_id) = (exit.to, 0);
        self.voice_since = now;
        if exit.blend_len == 0 {
            self.sound = self.behind();
        } else {
            self.blend_to_deck(Fade::new(now, exit.blend_len), false);
        }
    }

    /// Whether what sounds is on the lap of the deck, or on its way there. If not, a jump of rule 72 still waits.
    pub fn sound_is_there(&self) -> bool {
        self.blend.map_or(self.sound, |b| b.new_behind) == self.behind()
    }

    /// The sound comes back at this frame after a hole: an old lap that was silent takes no part in a blend (rule 37).
    pub fn come_back_alone(&mut self) {
        if let Some(b) = &mut self.blend {
            b.alone = true;
        }
    }

    /// Raw straight place of the current loop (relative to lap 0) at output frame `n`, not clamped at rise.
    pub fn straight_place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        self.line.pos_minus(self.laps.base, n, start_frames, file_rate, card_rate)
    }

    /// Track frame for a specific `behind` offset at output frame `n`. During the 2 ms rise it stays at the starting point.
    pub fn voice_place_at(&self, behind: i64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        let clamped_n = n.max(self.still_until);
        self.line.pos_minus(behind, clamped_n, start_frames, file_rate, card_rate)
    }

    /// The straight place where the newest lap reaches the start of the loop, seen from lap 0.
    fn goes_over_at(&self, before: LapBefore) -> f64 {
        before.start.saturating_add(self.behind()).saturating_sub(self.laps.base) as f64
    }

    /// The lap that the position is on at output frame `n`: how far it lies behind the line, its loop and its number.
    ///
    /// The lap is the one that the position is on (rule 32). It goes over where the next lap reaches the start of the loop,
    /// and not where the blend ends: a slower tempo can move that moment to after the blend.
    fn lap_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> (i64, u32, u32) {
        let at = |behind: i64, loop_id: u32, lap: u64| {
            (behind, loop_id, if loop_id == 0 { 0 } else { u32::try_from(lap).unwrap_or(u32::MAX) })
        };
        if let Some(exit) = self.pending_exit
            && self.blend.is_none_or(|b| n >= b.end_frame())
        {
            return at(exit.to.base, 0, 0);
        }
        // Asked of the straight place, as `next_jump` does. The place of the lap itself is a smaller number, so it can be
        // rounded the other way, and the position would go over one frame after the jump.
        if let Some(last) = self.before
            && (self.line.stays_before(self.goes_over_at(last), self.laps.base, (n, n), file_rate, card_rate)
                || self.voice_place_at(self.laps.base, n, start_frames, file_rate, card_rate) < self.goes_over_at(last))
        {
            return at(last.behind, last.loop_id, last.lap);
        }
        // While a way back waits for the blend to finish, frames heard until then are corrected once it begins (rule 29).
        let loop_id = self.pending_exit.map_or(self.loop_id, |exit| exit.loop_id);
        at(self.behind(), loop_id, self.laps.lap)
    }

    /// Position and lap belonging to output frame `n` (rules 11 and 32).
    pub fn heard_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> HeardFrame {
        if n < self.still_until {
            let lap = u32::try_from(self.laps.lap).unwrap_or(u32::MAX);
            return HeardFrame { pos: self.point, loop_id: self.loop_id, lap };
        }
        let (behind, loop_id, lap) = self.lap_at(n, start_frames, file_rate, card_rate);
        HeardFrame { pos: self.voice_place_at(behind, n, start_frames, file_rate, card_rate), loop_id, lap }
    }

    /// What was heard in `out.len()` output frames from `n0` on: `heard_at` for each of them, calculated together.
    pub fn heard_from(&self, n0: u64, start_frames: u64, file_rate: u32, card_rate: u32, out: &mut [HeardFrame]) {
        // A nudge goes on frame by frame.
        if let [heard] = out {
            *heard = self.heard_at(n0, start_frames, file_rate, card_rate);
            return;
        }
        let mut places = [0.0; HEARD_CHUNK];
        for (part, out) in out.chunks_mut(HEARD_CHUNK).enumerate() {
            let first = n0.saturating_add((part * HEARD_CHUNK) as u64);
            let last = first.saturating_add(out.len() as u64 - 1);
            let lap_at = |n: u64| self.lap_at(n, start_frames, file_rate, card_rate);
            let lap = lap_at(first);
            // The position never goes back to a lap that it has left. So if it is on one lap at both ends, it is there in
            // between too. A way back that waits is a third lap.
            let one_lap =
                first >= self.still_until && self.pending_exit.is_none() && (last == first || lap_at(last) == lap);
            if one_lap && let Some(places) = places.get_mut(..out.len()) {
                let (behind, loop_id, lap) = lap;
                self.line.places(behind, first, start_frames, file_rate, card_rate, places);
                for (heard, pos) in out.iter_mut().zip(places) {
                    *heard = HeardFrame { pos: *pos, loop_id, lap };
                }
            } else {
                for (n, heard) in (first..).zip(out) {
                    *heard = self.heard_at(n, start_frames, file_rate, card_rate);
                }
            }
        }
    }

    /// Behind offset of the voice that defines the position at output frame `n`.
    pub fn position_behind_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> i64 {
        self.lap_at(n, start_frames, file_rate, card_rate).0
    }

    /// Track position belonging to output frame `n` for `status()` (rules 11 and 32).
    pub fn place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        if n < self.still_until {
            return self.point;
        }
        // When blend length is 0 (e.g. 1 Hz card), wrap immediately at `J` so `status()` stays block-size invariant.
        if self.loop_id != 0 && self.blend.is_none() && self.pending_exit.is_none() {
            let straight = self.straight_place_at(n, start_frames, file_rate, card_rate);
            let lap = self.laps.last_begun(&self.loop_spec, straight);
            if lap > self.laps.lap {
                let behind = self.laps.behind_at(self.loop_spec.length, lap);
                return self.voice_place_at(behind, n, start_frames, file_rate, card_rate);
            }
        }
        self.heard_at(n, start_frames, file_rate, card_rate).pos
    }

    /// Whether the position at output frame `n` is at `len` or past it: `place_at` without its cost far from there.
    pub fn is_past(&self, len: u64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> bool {
        let len = len as f64;
        if n >= self.still_until && self.loop_id == 0 {
            let behind = self.position_behind_at(n, start_frames, file_rate, card_rate);
            if self.line.stays_before(len, behind, (n, n), file_rate, card_rate) {
                return false;
            }
        }
        self.place_at(n, start_frames, file_rate, card_rate) >= len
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
    ) -> i64 {
        let Some(b) = self.blend.filter(|b| !b.alone) else {
            return self.sound;
        };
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
        self.line.first_frame_at_or_after(self.laps.base, target_pos, start_frames, file_rate, card_rate)
    }

    /// The frame where the position goes over from the old lap of a loop jump to the new one, if that is still ahead of
    /// `now` (rule 32). With a slower tempo it can come after the end of the blend.
    pub fn next_position_jump(&self, now: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> Option<u64> {
        let place = self.goes_over_at(self.before?);
        let jump = self.first_frame_for_straight(place, start_frames, file_rate, card_rate);
        (jump > now).then_some(jump)
    }

    /// Forgets the lap before once the position has left it.
    pub fn forget_lap_before(&mut self, now: u64, start_frames: u64, file_rate: u32, card_rate: u32) {
        if let Some(before) = self.before
            && !self.line.comes_after(self.laps.base, self.goes_over_at(before), (now, now), file_rate, card_rate)
            && self.next_position_jump(now, start_frames, file_rate, card_rate).is_none()
        {
            self.before = None;
        }
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` reaches `len`.
    /// During the 2 ms of a start the track can't end, because the position doesn't move yet (rule 11).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_end(
        &self,
        behind: i64,
        n0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: u64,
        limit: usize,
    ) -> usize {
        if self.still_until <= self.free_at {
            return self.line.frames_until_end(behind, n0, start_frames, file_rate, card_rate, len, limit);
        }
        // The line moves already, but the position still stands at the starting point (rule 90).
        let rest = usize::try_from(self.still_until.saturating_sub(n0)).unwrap_or(usize::MAX);
        if rest >= limit {
            return limit;
        }
        let from = n0.saturating_add(rest as u64);
        rest + self.line.frames_until(behind, from, start_frames, file_rate, card_rate, len as f64, limit - rest)
    }

    /// The laps of the lap that the position is on, for a ghost that begins here (rule 88).
    pub fn laps_of_position(&self) -> Laps {
        if let Some(exit) = self.pending_exit {
            return exit.to;
        }
        let mut laps = self.laps;
        if let Some(before) = self.before.filter(|before| before.loop_id != 0 && before.loop_id == self.loop_id) {
            laps.lap = before.lap;
        }
        if self.is_rebased() {
            laps.count_again(self.loop_spec.length);
        }
        laps
    }

    /// Output frames from `now` until moves of the tempo count, if one waits for that.
    pub fn frames_until_free(&self, now: u64) -> usize {
        match self.pending_start_tempo {
            Some(_) => usize::try_from(self.free_at.saturating_sub(now)).unwrap_or(usize::MAX),
            None => usize::MAX,
        }
    }

    /// Number of frames in `0..=limit` from `n0` until the voice at `behind` has only one fall left in the decoded part.
    /// `extra_reach` adds any key lock grain lookahead on top (rule 53).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_underrun(
        &self,
        behind: i64,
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

    /// All places of a track hang on it, so not even the last digit may differ.
    #[test]
    fn the_ratio_of_two_rates_is_the_exact_division() {
        let cards = [1, 8_000, 11_025, 22_050, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 1_000_000];
        for card in (0..50_000).map(|n| n * 7 + 1).chain(cards) {
            for file in [1, 3, 8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000]
            {
                let slow = ExactPos::from_f64(f64::from(file)).div(ExactPos::from_f64(f64::from(card)));
                let fast = ExactPos::ratio(file, card);
                let bits = |x: ExactPos| (x.hi.to_bits(), x.lo.to_bits());
                assert_eq!(bits(fast), bits(slow), "{file} / {card}");
            }
        }
    }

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

    /// The sound may not depend on the blocks, so not even the last digit may differ.
    #[test]
    fn places_of_many_frames_are_the_ones_of_each_frame() {
        for (file, card) in [(44_100, 44_100), (44_100, 48_000), (96_000, 44_100)] {
            let start = Line::new(1000, 88, 5000.0, 1.0);
            let mut lines = vec![start, Line::new(1000, 88, 5000.25, 1.04)];
            for (soft, frames) in [(false, 441), (true, 480), (false, 0)] {
                for line in lines.clone() {
                    let mut moved = line;
                    moved.move_to(1300, 0.93, frames, file, card);
                    if let Some(ramp) = &mut moved.ramp {
                        ramp.soft = soft;
                    }
                    let mut pushed = moved;
                    pushed.push(1400, 0.013, file, card);
                    pushed.push(1500, -0.007, file, card);
                    lines.extend([moved, pushed]);
                }
            }
            for (line, behind) in lines.iter().flat_map(|line| [0, 777, -12_345].map(|behind| (line, behind))) {
                for (n0, count) in [(1000, 1500), (1088, 1), (1300, 64), (1741, 2), (900_000_000, 64)] {
                    let mut places = vec![0.0; count];
                    line.places(behind, n0, 88, file, card, &mut places);
                    for (n, got) in (n0..).zip(places) {
                        let wanted = line.pos_minus(behind, n, 88, file, card);
                        assert_eq!(got.to_bits(), wanted.to_bits(), "{line:?}, {behind} behind, frame {n}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_line_reaches_an_end_at_the_first_frame_that_is_there() {
        let (file, card) = (44_100, 48_000);
        let start = Line::new(1000, 88, 5000.0, 1.0);
        let (mut slower, mut pushed) = (start, start);
        slower.move_to(1300, 0.5, 480, file, card);
        pushed.push(1400, 0.5, file, card);
        let mut both = slower;
        both.push(1400, -0.5, file, card);
        for (line, behind) in [start, slower, pushed, both].iter().flat_map(|line| [(line, 0), (line, -700)]) {
            let place = |n: u64| line.pos_minus(behind, n, 88, file, card);
            for n0 in [1000, 1088, 1299, 1400, 1500, 1780, 2000] {
                for end in [-2.0, -1.0, -0.1, 0.0, 0.1, 0.9, 1.0, 1.1, 30.0, 200.0, 1e6].map(|way| place(n0) + way) {
                    for limit in [1, 2, 64] {
                        let there = (0..limit).find(|m| place(n0 + *m as u64) >= end).unwrap_or(limit);
                        let got = line.frames_until(behind, n0, 88, file, card, end, limit);
                        assert_eq!(got, there, "{line:?}, {behind} behind, from {n0} to {end}, {limit}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_line_that_comes_after_a_frame_is_not_there_before() {
        let (file, card) = (44_100, 48_000);
        let start = Line::new(1000, 88, 5000.0, 1.0);
        let mut lines = vec![start];
        for (speed, frames) in [(0.5, 480), (1.5, 480), (0.0, 100), (0.93, 0)] {
            let mut moved = start;
            moved.move_to(1300, speed, frames, file, card);
            lines.push(moved);
        }
        for line in lines.clone() {
            for speeds in [[0.5, 0.013], [-0.5, -0.007], [0.2, -0.5]] {
                let mut pushed = line;
                pushed.push(1400, speeds[0], file, card);
                pushed.push(1500, speeds[1], file, card);
                lines.push(pushed);
            }
        }
        let (mut after, mut asked) = (0, 0);
        for (line, behind) in lines.iter().flat_map(|line| [(line, 0), (line, -700)]) {
            for (now, more) in
                [1000, 1088, 1299, 1400, 1500, 1501, 1780, 2500].iter().flat_map(|n| [(*n, 0), (*n, 1), (*n, 300)])
            {
                let here = line.pos_minus(behind, now + more, 88, file, card);
                for way in [-300.0, -2.0, -1.0, 0.0, 0.1, 0.9, 1.0, 1.1, 2.0, 30.0, 400.0, 1e6] {
                    let first = line.first_frame_at_or_after(behind, here + way, 88, file, card);
                    asked += 1;
                    if line.comes_after(behind, here + way, (now, now + more), file, card) {
                        after += 1;
                        assert!(first > now + more, "{line:?}, {behind} behind, {way} after {now} + {more}: {first}");
                    }
                }
            }
        }
        assert!(after * 10 > asked, "{after} of {asked}");
    }

    /// Against the exact places, near the frame where the position goes over and far from it.
    #[test]
    fn a_nudged_position_leaves_the_lap_before_at_the_exact_frame() {
        let (file, card, lp) = (44_100, 48_000, Loop { start: 5000, length: 700.4 });
        for (speed, nudges) in [(1.0, [0.013, -0.007]), (0.93, [0.5, -0.5]), (1.07, [-0.5, 0.3]), (1.0, [0.0, 0.0])] {
            let mut head = Playhead::new(1000, 88, 5000.0, speed, 1, lp);
            head.line.push(1100, nudges[0], file, card);
            head.go_to_lap(1);
            head.blend_to_deck(Fade::new(1500, 300), true);
            for n in 1200..3500 {
                head.line.push(n, nudges[usize::from(n % 200 < 100)], file, card);
                let before = head.before.expect("still there");
                let place = head.voice_place_at(head.laps.base, n, 88, file, card);
                let on_it = place < head.goes_over_at(before);
                assert_eq!(head.lap_at(n, 88, file, card).2, if on_it { 0 } else { 1 }, "{speed}, frame {n}");
                let left = head.next_position_jump(n, 88, file, card).is_none();
                head.forget_lap_before(n, 88, file, card);
                assert_eq!(head.before.is_none(), left, "{speed}, frame {n}");
                assert_eq!(left, !on_it, "{speed}, frame {n}");
                if left {
                    break;
                }
            }
            assert!(head.before.is_none());
        }
    }

    #[test]
    fn a_run_was_heard_like_each_of_its_frames() {
        let lp = Loop { start: 5000, length: 700.4 };
        for speed in [1.0, 0.93, 1.07] {
            let mut head = Playhead::new(1000, 88, 5000.0, speed, 1, lp);
            let mut heads = vec![head];
            for lap in 1..4 {
                head.go_to_lap(lap);
                heads.push(head);
                head.blend_to_deck(Fade::new(1500, 300), true);
                heads.push(head);
                let to = Laps { base: 17, lap: 0, rest: 0.0 };
                heads.push(Playhead { pending_exit: Some(PendingExit { to, blend_len: 10, loop_id: 1 }), ..head });
            }
            for head in heads {
                let mut heard = vec![HeardFrame::default(); 3000];
                head.heard_from(1000, 88, 44_100, 48_000, &mut heard);
                for (n, got) in (1000..).zip(heard) {
                    let wanted = head.heard_at(n, 88, 44_100, 48_000);
                    assert_eq!(got.pos.to_bits(), wanted.pos.to_bits(), "{head:?}, frame {n}");
                    assert_eq!((got.loop_id, got.lap), (wanted.loop_id, wanted.lap), "{head:?}, frame {n}");
                }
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
        head.go_to_lap(1);
        let laps = [jump - 1, jump].map(|n| head.heard_at(n, 0, 48_000, 48_000).lap);
        assert_eq!(laps, [0, 1]);
    }
}
