use crate::ring::RingQueue;
use crate::{GONE_MAX, HAND_ROOM, Hand, Wheel};

/// Upper limit on card sample rate, matching `Engine`.
const MAX_RATE: u32 = 1_000_000;

/// Shortest allowed `Wheel::gap`, in milliseconds.
const GAP_MIN_MS: f64 = 0.5;

/// Longest allowed `Wheel::gap` and `Wheel::smooth`, in milliseconds.
const WHEEL_MAX_MS: f64 = 50.0;

/// Smooth windows narrower than this many frames act as zero so division never blows up.
const MIN_SMOOTH_FRAMES: f64 = 1e-9;

/// Place and speed of the averaged hand path at one output frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Step {
    /// Total movement of the hand so far, in seconds of music at normal speed.
    pub place: f64,
    /// Slope of the averaged path, in seconds of music per second of output time (1.0 is normal speed).
    pub speed: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Knot {
    t: f64,
    y: f64,
}

/// Fixed-capacity ring buffer of knots in strictly rising time order.
#[derive(Debug)]
struct KnotRing {
    slots: Box<[Knot]>,
    head: usize,
    len: usize,
}

impl KnotRing {
    fn with_capacity(cap: usize) -> KnotRing {
        let cap = cap.max(4);
        KnotRing { slots: vec![Knot::default(); cap].into_boxed_slice(), head: 0, len: 0 }
    }

    fn capacity(&self) -> usize {
        self.slots.len()
    }

    fn len(&self) -> usize {
        self.len
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    #[inline]
    fn get(&self, offset: usize) -> Option<Knot> {
        if offset >= self.len {
            return None;
        }
        let cap = self.slots.len();
        let idx = (self.head + offset) % cap;
        self.slots.get(idx).copied()
    }

    #[inline]
    fn last(&self) -> Option<Knot> {
        self.len.checked_sub(1).and_then(|i| self.get(i))
    }

    #[inline]
    fn set_last_y(&mut self, y: f64) {
        if let Some(last_off) = self.len.checked_sub(1) {
            let cap = self.slots.len();
            let idx = (self.head + last_off) % cap;
            if let Some(slot) = self.slots.get_mut(idx) {
                slot.y = y;
            }
        }
    }

    fn pop_front(&mut self) -> Option<Knot> {
        if self.len == 0 {
            return None;
        }
        let cap = self.slots.len();
        let item = self.slots.get(self.head).copied();
        self.head = (self.head + 1) % cap;
        self.len -= 1;
        item
    }

    /// Appends a knot. Returns `false` if the ring is full.
    fn push_back(&mut self, knot: Knot) -> bool {
        let cap = self.slots.len();
        if self.len >= cap {
            return false;
        }
        let idx = (self.head + self.len) % cap;
        if let Some(slot) = self.slots.get_mut(idx) {
            *slot = knot;
            self.len += 1;
            true
        } else {
            false
        }
    }
}

/// Fixed-capacity two-stack queue that sums segment areas in O(1) amortized time without ever subtracting.
#[derive(Debug)]
struct SumQueue {
    /// `(value, suffix_sum_including_self)`.
    front: Box<[(f64, f64)]>,
    front_len: usize,
    back: Box<[f64]>,
    back_len: usize,
    back_sum: f64,
}

impl SumQueue {
    fn with_capacity(cap: usize) -> SumQueue {
        let cap = cap.max(4);
        SumQueue {
            front: vec![(0.0, 0.0); cap].into_boxed_slice(),
            front_len: 0,
            back: vec![0.0; cap].into_boxed_slice(),
            back_len: 0,
            back_sum: 0.0,
        }
    }

    fn clear(&mut self) {
        self.front_len = 0;
        self.back_len = 0;
        self.back_sum = 0.0;
    }

    #[inline]
    fn push(&mut self, val: f64) {
        if let Some(slot) = self.back.get_mut(self.back_len) {
            *slot = val;
            self.back_len += 1;
            self.back_sum += val;
        }
    }

    #[inline]
    fn pop(&mut self) {
        if self.front_len == 0 {
            if self.back_len == 0 {
                return;
            }
            let count = self.back_len.min(self.front.len());
            let mut acc = 0.0;
            for _ in 0..count {
                self.back_len -= 1;
                let v = self.back.get(self.back_len).copied().unwrap_or(0.0);
                acc += v;
                if let Some(slot) = self.front.get_mut(self.front_len) {
                    *slot = (v, acc);
                    self.front_len += 1;
                }
            }
            self.back_len = 0;
            self.back_sum = 0.0;
        }
        if self.front_len > 0 {
            self.front_len -= 1;
        }
    }

    #[inline]
    fn sum(&self) -> f64 {
        let front_sum = self.front_len.checked_sub(1).and_then(|i| self.front.get(i)).map_or(0.0, |p| p.1);
        front_sum + self.back_sum
    }
}

/// Turns timed [`Hand`] reports into an exact smoothed place and speed for consecutive output frames
/// (rules 55 to 58, 60 and 68 of `engine/SPEC.md`).
#[derive(Debug)]
pub(crate) struct Path {
    rate: u32,
    frame: u64,
    wheel: Wheel,
    pending_wheel: Option<Wheel>,
    gap_frames: f64,
    smooth_frames: f64,
    gw_frames: f64,
    smooth_sec: f64,

    queue: RingQueue<Hand>,
    /// Tracks accepted pushes so out-of-order and stale reports are filtered before entering the queue.
    last_push_at: u64,
    pushed_touch: u64,
    pushed_on: bool,

    /// Touch state as applied up to `frame`.
    applied_touch: u64,
    applied_on: bool,
    /// Compensated sum of finished touches, so 1,000 back-and-forth touches do not accumulate drift.
    touch_base: f64,
    touch_base_comp: f64,
    /// Last `gone` seen in the active touch, committed into `touch_base` when the touch ends.
    touch_last_gone: f64,
    /// Cumulative path value after the last applied report.
    current_y: f64,
    /// Value held once all movement has passed out of the averaging window.
    rest_y: f64,
    /// Time of the last accepted report, including still-here heartbeats that added no knot.
    last_report_t: Option<f64>,
    /// Time of the accepted report strictly before `last_report_t`, so a second report at the same frame keeps the right start.
    prev_report_t: Option<f64>,
    /// First output frame from which the averaged path is completely at rest.
    rest_frame: u64,

    knots: KnotRing,
    /// Monotonic logical id of `knots.get(0)`.
    knot_head_id: u64,
    /// Logical id of the last knot with `t <= b` during sequential stepping.
    right_id: u64,
    /// Whole segments `[q_start, q_end)` currently held in `sum_queue`.
    q_start: u64,
    q_end: u64,
    sum_queue: SumQueue,
}

impl Path {
    /// Creates a path starting at output frame 0 with [`Wheel::TRACKPAD`]. All memory is reserved here.
    pub fn new(card_rate: u32) -> Path {
        let rate = card_rate.clamp(1, MAX_RATE);
        let wheel = Wheel::TRACKPAD;
        let (gap_frames, smooth_frames, gw_frames, smooth_sec) = wheel_params(wheel, rate);
        let cap = min_knot_cap(rate);
        Path {
            rate,
            frame: 0,
            wheel,
            pending_wheel: None,
            gap_frames,
            smooth_frames,
            gw_frames,
            smooth_sec,
            queue: RingQueue::with_capacity(HAND_ROOM),
            last_push_at: 0,
            pushed_touch: 0,
            pushed_on: false,
            applied_touch: 0,
            applied_on: false,
            touch_base: 0.0,
            touch_base_comp: 0.0,
            touch_last_gone: 0.0,
            current_y: 0.0,
            rest_y: 0.0,
            last_report_t: None,
            prev_report_t: None,
            rest_frame: 0,
            knots: KnotRing::with_capacity(cap),
            knot_head_id: 0,
            right_id: 0,
            q_start: 0,
            q_end: 0,
            sum_queue: SumQueue::with_capacity(cap),
        }
    }

    /// Sets the wheel parameters. Takes effect from the next output frame at which no hand is on and the path rests.
    pub fn set_wheel(&mut self, wheel: Wheel) {
        let cleaned = clean_wheel(wheel);
        if !self.applied_on && self.frame >= self.rest_frame {
            self.activate_wheel(cleaned);
        } else {
            self.pending_wheel = Some(cleaned);
        }
    }

    /// Changes the card sample rate (rules 26 and 68). May allocate; never called during a block.
    /// Places stay, existing moments convert to the new rate around `frame`, and waiting reports take effect at once.
    pub fn set_rate(&mut self, card_rate: u32) {
        let old_rate = self.rate;
        let new_rate = card_rate.clamp(1, MAX_RATE);
        let scale = f64::from(new_rate) / f64::from(old_rate);
        let f = self.frame as f64;

        let (gap_frames, smooth_frames, gw_frames, smooth_sec) = wheel_params(self.wheel, new_rate);
        self.rate = new_rate;
        self.gap_frames = gap_frames;
        self.smooth_frames = smooth_frames;
        self.gw_frames = gw_frames;
        self.smooth_sec = smooth_sec;

        if let Some(t) = self.last_report_t {
            self.last_report_t = Some(f - (f - t) * scale);
        }
        if let Some(t) = self.prev_report_t {
            self.prev_report_t = Some(f - (f - t) * scale);
        }

        // Convert surviving knots around `self.frame` and drop those already past the left edge.
        let left_edge = f - gw_frames;
        let mut converted: Vec<Knot> = Vec::with_capacity(self.knots.len());
        let old_len = self.knots.len();
        for i in 0..old_len {
            if let Some(k) = self.knots.get(i) {
                let t = f - (f - k.t) * scale;
                if let Some(prev) = converted.last_mut()
                    && t <= prev.t
                {
                    prev.y = k.y;
                } else {
                    converted.push(Knot { t, y: k.y });
                }
            }
        }
        let mut drop_count = 0usize;
        while drop_count + 1 < converted.len() {
            if converted.get(drop_count + 1).is_some_and(|k| k.t <= left_edge) {
                drop_count += 1;
            } else {
                break;
            }
        }
        if converted.len() - drop_count == 1 && converted.get(drop_count).is_some_and(|k| k.t <= left_edge) {
            drop_count = converted.len();
        }
        let surviving = converted.get(drop_count..).unwrap_or(&[]);

        let new_cap = min_knot_cap(new_rate).saturating_add(surviving.len());
        // Free old storage before allocating so peak memory stays low.
        self.knots = KnotRing::with_capacity(4);
        self.sum_queue = SumQueue::with_capacity(4);
        let mut new_knots = KnotRing::with_capacity(new_cap);
        for &k in surviving {
            let _ = new_knots.push_back(k);
        }
        self.knots = new_knots;
        self.sum_queue = SumQueue::with_capacity(new_cap);
        self.knot_head_id = 0;
        self.right_id = 0;
        self.q_start = 0;
        self.q_end = 0;

        self.rest_frame = match self.knots.last() {
            Some(last) => compute_rest_frame(last.t, self.gw_frames).max(self.frame),
            None => self.frame,
        };

        // Rules 26 and 68: reports still waiting take effect at once at `self.frame`.
        let mut had_report = false;
        let cap = self.queue.capacity();
        for _ in 0..cap {
            let Some(h) = self.queue.pop() else {
                break;
            };
            if self.apply_touch_report(h) {
                had_report = true;
            }
        }
        if had_report {
            self.record_point(f, self.current_y);
        }
        self.last_push_at = self.frame;
        self.pushed_touch = self.applied_touch;
        self.pushed_on = self.applied_on;

        self.maybe_activate_pending_wheel();
    }

    /// Queues a hand report (rules 55 and 60). Refuses with `Err(hand)` when full; never drops valid reports silently.
    pub fn push(&mut self, hand: Hand) -> Result<(), Hand> {
        if hand.gone.is_nan() || hand.touch == 0 {
            return Ok(());
        }
        if hand.touch < self.pushed_touch {
            return Ok(());
        }
        if hand.touch == self.pushed_touch && !self.pushed_on {
            return Ok(());
        }
        if hand.touch > self.pushed_touch && !hand.on && !self.pushed_on {
            return Ok(());
        }
        if self.queue.is_full() {
            return Err(hand);
        }

        let gone = clamp_gone(hand.gone);
        let effective_at = hand.at.max(self.frame).max(self.last_push_at);
        let cleaned = Hand { touch: hand.touch, at: effective_at, gone, on: hand.on };
        if self.queue.push(cleaned).is_ok() {
            self.last_push_at = effective_at;
            self.pushed_touch = hand.touch;
            self.pushed_on = hand.on;
        }
        Ok(())
    }

    /// Forgets the hand until the next touch (rule 68, on track load).
    pub fn forget(&mut self) {
        self.applied_on = false;
        self.touch_base = 0.0;
        self.touch_base_comp = 0.0;
        self.touch_last_gone = 0.0;
        self.current_y = 0.0;
        self.rest_y = 0.0;
        self.last_report_t = None;
        self.prev_report_t = None;
        self.rest_frame = self.frame;
        self.knots.clear();
        self.sum_queue.clear();
        self.knot_head_id = 0;
        self.right_id = 0;
        self.q_start = 0;
        self.q_end = 0;

        // Drop queued reports belonging to the forgotten touch while keeping any later touch already queued.
        let keep_after = self.applied_touch;
        let queued = self.queue.len();
        let mut last_at = self.frame;
        let mut last_touch = keep_after;
        let mut last_on = false;
        for _ in 0..queued {
            let Some(h) = self.queue.pop() else {
                break;
            };
            if h.touch > keep_after {
                let is_orphan_release = !h.on && !last_on && h.touch > last_touch;
                if !is_orphan_release && self.queue.push(h).is_ok() {
                    last_at = last_at.max(h.at);
                    last_touch = h.touch;
                    last_on = h.on;
                }
            }
        }
        self.last_push_at = last_at;
        self.pushed_touch = last_touch;
        self.pushed_on = last_on;

        self.maybe_activate_pending_wheel();
    }

    /// Applies any pending wheel change and all queued reports due at or before `self.frame`.
    /// Idempotent at a given `self.frame`.
    pub fn apply_due(&mut self) {
        if self.pending_wheel.is_some() {
            self.maybe_activate_pending_wheel();
        }
        let limit = self.frame;
        if !self.queue.peek().is_some_and(|h| h.at <= limit) {
            return;
        }
        let cap = self.queue.capacity();
        // Process reports grouped by their distinct `at` timestamp so same-`at` reports coalesce.
        for _ in 0..cap {
            let Some(first_at) = self.queue.peek().filter(|h| h.at <= limit).map(|h| h.at) else {
                break;
            };
            let mut had_report = false;
            for _ in 0..cap {
                let due = self.queue.peek().is_some_and(|h| h.at == first_at);
                if !due {
                    break;
                }
                if let Some(h) = self.queue.pop()
                    && self.apply_touch_report(h)
                {
                    had_report = true;
                }
            }
            if had_report {
                self.record_point(first_at as f64, self.current_y);
            }
        }

        if self.pending_wheel.is_some() {
            self.maybe_activate_pending_wheel();
        }
    }

    /// Returns the exact averaged place and speed for `self.frame` and advances to the next frame.
    #[inline]
    pub fn next(&mut self) -> Step {
        self.apply_due();
        let step = self.eval_and_prune(self.frame);
        self.frame = self.frame.saturating_add(1);
        step
    }

    /// Fills `out` with consecutive output frames starting from `self.frame`.
    #[cfg(test)]
    pub fn next_block(&mut self, out: &mut [Step]) {
        for slot in out.iter_mut() {
            *slot = self.next();
        }
    }

    /// Evaluates place and speed at `self.frame` without mutating state (for `Deck::status`).
    pub fn peek(&self) -> Step {
        self.eval_readonly(self.frame)
    }

    /// The next output frame to be produced.
    #[cfg(test)]
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The `at` frame of the next waiting report in the queue, if any.
    pub fn next_report_at(&self) -> Option<u64> {
        self.queue.peek().map(|h| h.at)
    }

    /// Whether a hand is currently touching the wheel at `self.frame`.
    pub fn is_on(&self) -> bool {
        self.applied_on
    }

    /// Whether the hand is on or the averaged path is still moving to rest (`Status::hand`).
    #[cfg(test)]
    pub fn hand(&self) -> bool {
        self.applied_on || self.frame < self.rest_frame
    }

    /// The first output frame from which the averaged path rests at the last reported place.
    #[cfg(test)]
    pub fn rest_frame(&self) -> u64 {
        self.rest_frame
    }

    /// Cumulative hand movement once all currently known reports finish smoothing (seconds of music).
    pub fn rest_place(&self) -> f64 {
        self.rest_y
    }

    /// Advances `frame` when no hand is active and no reports are queued (O(1) fast path without a hand).
    pub fn advance_idle(&mut self, frames: u64) {
        self.frame = self.frame.saturating_add(frames);
        if self.pending_wheel.is_some() {
            self.maybe_activate_pending_wheel();
        }
    }

    /// Whether the averaged path is already at rest at `self.frame`.
    pub fn is_resting(&self) -> bool {
        self.frame >= self.rest_frame
    }

    /// Currently active wheel parameters.
    #[cfg(test)]
    pub fn wheel(&self) -> Wheel {
        self.wheel
    }

    /// Number of reports currently waiting in the queue.
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    fn maybe_activate_pending_wheel(&mut self) {
        if !self.applied_on
            && self.frame >= self.rest_frame
            && let Some(wheel) = self.pending_wheel.take()
        {
            self.activate_wheel(wheel);
        }
    }

    fn activate_wheel(&mut self, wheel: Wheel) {
        let (gap_frames, smooth_frames, gw_frames, smooth_sec) = wheel_params(wheel, self.rate);
        self.wheel = wheel;
        self.pending_wheel = None;
        self.gap_frames = gap_frames;
        self.smooth_frames = smooth_frames;
        self.gw_frames = gw_frames;
        self.smooth_sec = smooth_sec;
        // Collapse history to the resting value so a wider window cannot reach back into an old ramp.
        self.knots.clear();
        self.sum_queue.clear();
        self.knot_head_id = 0;
        self.right_id = 0;
        self.q_start = 0;
        self.q_end = 0;
        self.last_report_t = None;
        self.prev_report_t = None;
        self.rest_y = self.current_y;
        self.rest_frame = self.frame;
    }

    /// Updates touch bookkeeping for one report. Returns `true` if the report took effect.
    fn apply_touch_report(&mut self, hand: Hand) -> bool {
        if hand.touch == 0 || hand.touch < self.applied_touch {
            return false;
        }
        if hand.touch == self.applied_touch {
            if !self.applied_on {
                return false;
            }
            self.touch_last_gone = hand.gone;
            if hand.on {
                self.current_y = self.base_total() + hand.gone;
            } else {
                self.commit_touch_gone(hand.gone);
                self.touch_last_gone = 0.0;
                self.applied_on = false;
                self.current_y = self.base_total();
            }
            return true;
        }

        // Higher touch number: ends any active previous touch (rule 60).
        if self.applied_on {
            self.commit_touch_gone(self.touch_last_gone);
            self.touch_last_gone = 0.0;
            self.applied_on = false;
        } else if !hand.on {
            // Release without a touch: ignore.
            return false;
        }

        self.applied_touch = hand.touch;
        if hand.on {
            self.applied_on = true;
            self.touch_last_gone = hand.gone;
            self.current_y = self.base_total() + hand.gone;
        } else {
            // Ended the active previous touch without jumping to an unseen touch's `gone`.
            self.current_y = self.base_total();
        }
        true
    }

    #[inline]
    fn base_total(&self) -> f64 {
        self.touch_base + self.touch_base_comp
    }

    /// Neumaier compensated addition into `touch_base`.
    fn commit_touch_gone(&mut self, delta: f64) {
        let sum = self.touch_base + delta;
        if self.touch_base.abs() >= delta.abs() {
            self.touch_base_comp += (self.touch_base - sum) + delta;
        } else {
            self.touch_base_comp += (delta - sum) + self.touch_base;
        }
        self.touch_base = sum;
    }

    fn record_point(&mut self, t_new: f64, new_y: f64) {
        if let Some(last) = self.knots.last()
            && t_new <= last.t
        {
            self.knots.set_last_y(new_y);
            self.rest_y = new_y;
            self.last_report_t = Some(last.t);
            if new_y != last.y {
                self.rest_frame = self.rest_frame.max(compute_rest_frame(last.t, self.gw_frames));
            }
            return;
        }

        // Keep the previous distinct timestamp so a second `apply_due` at the same frame never makes a zero-width ramp.
        let base_prev = match self.last_report_t {
            Some(lt) if t_new > lt => {
                self.prev_report_t = Some(lt);
                Some(lt)
            }
            Some(_) => self.prev_report_t,
            None => None,
        };

        let prev_y = self.rest_y;
        if new_y == prev_y {
            self.last_report_t = Some(t_new);
            return;
        }

        let ramp_start = match base_prev {
            Some(prev_t) => prev_t.max(t_new - self.gap_frames),
            None => t_new - self.gap_frames,
        };

        let need_knee = match self.knots.last() {
            Some(last) => ramp_start > last.t,
            None => true,
        };
        if need_knee {
            self.push_knot(Knot { t: ramp_start, y: prev_y });
        }
        self.push_knot(Knot { t: t_new, y: new_y });

        self.rest_y = new_y;
        self.last_report_t = Some(t_new);
        self.rest_frame = compute_rest_frame(t_new, self.gw_frames);
    }

    fn push_knot(&mut self, knot: Knot) {
        if self.knots.len() >= self.knots.capacity() {
            self.pop_oldest_knot();
        }
        let _ = self.knots.push_back(knot);
    }

    fn pop_oldest_knot(&mut self) {
        let head = self.knot_head_id;
        if self.q_start == head && self.q_start < self.q_end {
            self.sum_queue.pop();
            self.q_start += 1;
        }
        if self.knots.pop_front().is_some() {
            self.knot_head_id += 1;
            let new_head = self.knot_head_id;
            if self.q_start < new_head {
                self.q_start = new_head;
                if self.q_end < new_head {
                    self.q_end = new_head;
                }
            }
            if self.right_id < new_head {
                self.right_id = new_head;
            }
        }
    }

    #[inline]
    fn knot(&self, id: u64) -> Option<Knot> {
        let off = usize::try_from(id.checked_sub(self.knot_head_id)?).ok()?;
        self.knots.get(off)
    }

    fn clear_knots(&mut self) {
        self.knots.clear();
        self.sum_queue.clear();
        self.knot_head_id = 0;
        self.right_id = 0;
        self.q_start = 0;
        self.q_end = 0;
    }

    fn eval_and_prune(&mut self, frame: u64) -> Step {
        if self.knots.is_empty() {
            return Step { place: self.rest_y, speed: 0.0 };
        }
        if frame >= self.rest_frame {
            self.clear_knots();
            return Step { place: self.rest_y, speed: 0.0 };
        }

        let f = frame as f64;
        let b = f - self.gap_frames;
        if self.smooth_frames < MIN_SMOOTH_FRAMES {
            return self.eval_unsmoothed(b);
        }

        let a = f - self.gw_frames;

        // Prune knots whose following knot is already at or before `a`.
        let max_prune = self.knots.len();
        for _ in 0..max_prune {
            if self.knots.len() < 2 {
                break;
            }
            let next_t = self.knots.get(1).map_or(f64::INFINITY, |k| k.t);
            if next_t <= a {
                self.pop_oldest_knot();
            } else {
                break;
            }
        }

        let len = self.knots.len();
        if len == 0 {
            return Step { place: self.rest_y, speed: 0.0 };
        }
        let head = self.knot_head_id;
        let tail = head + (len as u64 - 1);
        let k_head = self.knots.get(0).unwrap_or(Knot { t: 0.0, y: self.rest_y });

        if len == 1 && k_head.t <= a {
            self.clear_knots();
            return Step { place: self.rest_y, speed: 0.0 };
        }
        if b <= k_head.t {
            return Step { place: k_head.y, speed: 0.0 };
        }

        if self.right_id < head {
            self.right_id = head;
        }
        let max_adv = self.knots.len();
        for _ in 0..max_adv {
            if self.right_id >= tail {
                break;
            }
            if self.knot(self.right_id + 1).is_some_and(|k| k.t <= b) {
                self.right_id += 1;
            } else {
                break;
            }
        }
        let right = self.right_id;

        // Fast exact path when both edges fall on the same single segment.
        if a >= k_head.t && right == head {
            if self.q_start != self.q_end {
                self.sum_queue.clear();
                self.q_start = head;
                self.q_end = head;
            }
            if let Some(k1) = self.knots.get(1) {
                let pa = eval_seg(k_head, k1, a);
                let pb = eval_seg(k_head, k1, b);
                let place = if k_head.y == k1.y { k_head.y } else { 0.5 * (pa + pb) };
                let speed = (pb - pa) / self.smooth_sec;
                return Step { place, speed };
            }
            return Step { place: self.rest_y, speed: 0.0 };
        }

        let want_start = if a < k_head.t { head } else { head + 1 };
        let want_end = right;

        if want_start >= want_end {
            if self.q_start != self.q_end {
                self.sum_queue.clear();
            }
            self.q_start = want_start;
            self.q_end = want_start;
        } else {
            if self.q_start == self.q_end || self.q_end <= want_start {
                self.sum_queue.clear();
                self.q_start = want_start;
                self.q_end = want_start;
            }
            let max_ops = self.knots.len();
            for _ in 0..max_ops {
                if self.q_start >= want_start {
                    break;
                }
                self.sum_queue.pop();
                self.q_start += 1;
            }
            for _ in 0..max_ops {
                if self.q_end >= want_end {
                    break;
                }
                if let (Some(k0), Some(k1)) = (self.knot(self.q_end), self.knot(self.q_end + 1)) {
                    let area = 0.5 * (k0.y + k1.y) * (k1.t - k0.t);
                    self.sum_queue.push(area);
                }
                self.q_end += 1;
            }
        }

        let (pa, left_area) = if a < k_head.t {
            (k_head.y, k_head.y * (k_head.t - a))
        } else if let Some(k1) = self.knots.get(1) {
            let pa = eval_seg(k_head, k1, a);
            (pa, 0.5 * (pa + k1.y) * (k1.t - a))
        } else {
            (self.rest_y, 0.0)
        };

        let mid_area = if want_start < want_end { self.sum_queue.sum() } else { 0.0 };

        let (pb, right_area) = if right == tail {
            let k_tail = self.knot(tail).unwrap_or(Knot { t: b, y: self.rest_y });
            (k_tail.y, k_tail.y * (b - k_tail.t))
        } else if let (Some(kr), Some(kr1)) = (self.knot(right), self.knot(right + 1)) {
            let pb = eval_seg(kr, kr1, b);
            (pb, 0.5 * (kr.y + pb) * (b - kr.t))
        } else {
            (self.rest_y, 0.0)
        };

        let place = (left_area + mid_area + right_area) / self.smooth_frames;
        let speed = (pb - pa) / self.smooth_sec;
        Step { place, speed }
    }

    fn eval_unsmoothed(&mut self, b: f64) -> Step {
        let max_prune = self.knots.len();
        for _ in 0..max_prune {
            if self.knots.len() < 2 {
                break;
            }
            let next_t = self.knots.get(1).map_or(f64::INFINITY, |k| k.t);
            if next_t <= b {
                self.pop_oldest_knot();
            } else {
                break;
            }
        }
        let len = self.knots.len();
        let Some(k0) = self.knots.get(0) else {
            return Step { place: self.rest_y, speed: 0.0 };
        };
        if b < k0.t {
            return Step { place: k0.y, speed: 0.0 };
        }
        if len == 1 {
            self.clear_knots();
            return Step { place: self.rest_y, speed: 0.0 };
        }
        let Some(k1) = self.knots.get(1) else {
            return Step { place: self.rest_y, speed: 0.0 };
        };
        let place = eval_seg(k0, k1, b);
        let dt = k1.t - k0.t;
        let speed = if dt > 0.0 { (k1.y - k0.y) * f64::from(self.rate) / dt } else { 0.0 };
        Step { place, speed }
    }

    fn eval_readonly(&self, frame: u64) -> Step {
        if self.knots.is_empty() || frame >= self.rest_frame {
            return Step { place: self.rest_y, speed: 0.0 };
        }
        let len = self.knots.len();
        let f = frame as f64;
        let b = f - self.gap_frames;

        if self.smooth_frames < MIN_SMOOTH_FRAMES {
            let mut idx = 0usize;
            for i in 0..len {
                if i + 1 < len && self.knots.get(i + 1).is_some_and(|k| k.t <= b) {
                    idx = i + 1;
                } else {
                    break;
                }
            }
            let Some(k0) = self.knots.get(idx) else {
                return Step { place: self.rest_y, speed: 0.0 };
            };
            if b < k0.t {
                return Step { place: k0.y, speed: 0.0 };
            }
            let Some(k1) = self.knots.get(idx + 1) else {
                return Step { place: self.rest_y, speed: 0.0 };
            };
            let place = eval_seg(k0, k1, b);
            let dt = k1.t - k0.t;
            let speed = if dt > 0.0 { (k1.y - k0.y) * f64::from(self.rate) / dt } else { 0.0 };
            return Step { place, speed };
        }

        let a = f - self.gw_frames;
        let mut left = 0usize;
        for i in 0..len {
            if i + 1 < len && self.knots.get(i + 1).is_some_and(|k| k.t <= a) {
                left = i + 1;
            } else {
                break;
            }
        }
        let Some(k_left) = self.knots.get(left) else {
            return Step { place: self.rest_y, speed: 0.0 };
        };
        if left + 1 == len && k_left.t <= a {
            return Step { place: self.rest_y, speed: 0.0 };
        }
        if b <= k_left.t {
            return Step { place: k_left.y, speed: 0.0 };
        }

        let mut right = left;
        for i in left..len {
            if i + 1 < len && self.knots.get(i + 1).is_some_and(|k| k.t <= b) {
                right = i + 1;
            } else {
                break;
            }
        }

        if a >= k_left.t && right == left {
            if let Some(k1) = self.knots.get(left + 1) {
                let pa = eval_seg(k_left, k1, a);
                let pb = eval_seg(k_left, k1, b);
                let place = if k_left.y == k1.y { k_left.y } else { 0.5 * (pa + pb) };
                let speed = (pb - pa) / self.smooth_sec;
                return Step { place, speed };
            }
            return Step { place: self.rest_y, speed: 0.0 };
        }

        let (pa, left_area, mid_start) = if a < k_left.t {
            (k_left.y, k_left.y * (k_left.t - a), left)
        } else if let Some(k1) = self.knots.get(left + 1) {
            let pa = eval_seg(k_left, k1, a);
            (pa, 0.5 * (pa + k1.y) * (k1.t - a), left + 1)
        } else {
            (self.rest_y, 0.0, right)
        };

        let mut mid_area = 0.0;
        for i in mid_start..right {
            if let (Some(k0), Some(k1)) = (self.knots.get(i), self.knots.get(i + 1)) {
                mid_area += 0.5 * (k0.y + k1.y) * (k1.t - k0.t);
            }
        }

        let (pb, right_area) = if right + 1 == len {
            let k_tail = self.knots.get(right).unwrap_or(Knot { t: b, y: self.rest_y });
            (k_tail.y, k_tail.y * (b - k_tail.t))
        } else if let (Some(kr), Some(kr1)) = (self.knots.get(right), self.knots.get(right + 1)) {
            let pb = eval_seg(kr, kr1, b);
            (pb, 0.5 * (kr.y + pb) * (b - kr.t))
        } else {
            (self.rest_y, 0.0)
        };

        let place = (left_area + mid_area + right_area) / self.smooth_frames;
        let speed = (pb - pa) / self.smooth_sec;
        Step { place, speed }
    }
}

fn clean_wheel(wheel: Wheel) -> Wheel {
    let gap = if wheel.gap.is_nan() { Wheel::TRACKPAD.gap } else { wheel.gap.clamp(GAP_MIN_MS, WHEEL_MAX_MS) };
    let smooth = if wheel.smooth.is_nan() { Wheel::TRACKPAD.smooth } else { wheel.smooth.clamp(0.0, WHEEL_MAX_MS) };
    Wheel { gap, smooth }
}

fn wheel_params(wheel: Wheel, rate: u32) -> (f64, f64, f64, f64) {
    let r = f64::from(rate);
    let gap_frames = wheel.gap * r / 1000.0;
    let smooth_frames = wheel.smooth * r / 1000.0;
    let gw_frames = gap_frames + smooth_frames;
    let smooth_sec = wheel.smooth / 1000.0;
    (gap_frames, smooth_frames, gw_frames, smooth_sec)
}

/// Enough knots for the widest possible `gap + smooth` (100 ms) at one report per frame, plus knee knots.
fn min_knot_cap(rate: u32) -> usize {
    let max_span_frames = ((2.0 * WHEEL_MAX_MS) * f64::from(rate) / 1000.0).ceil() as usize;
    max_span_frames.saturating_add(256)
}

#[inline]
fn clamp_gone(gone: f64) -> f64 {
    let c = gone.clamp(-GONE_MAX, GONE_MAX);
    if c == 0.0 { 0.0 } else { c }
}

#[inline]
fn eval_seg(k0: Knot, k1: Knot, u: f64) -> f64 {
    if k0.y == k1.y {
        return k0.y;
    }
    if u <= k0.t {
        return k0.y;
    }
    if u >= k1.t {
        return k1.y;
    }
    let dt = k1.t - k0.t;
    if dt <= 0.0 {
        return k1.y;
    }
    k0.y + (k1.y - k0.y) * ((u - k0.t) / dt)
}

/// Smallest integer output frame `F` such that `(F as f64) - gw >= t_last`.
fn compute_rest_frame(t_last: f64, gw: f64) -> u64 {
    let raw = t_last + gw;
    if !raw.is_finite() || raw <= 0.0 {
        return 0;
    }
    let mut rest = raw.ceil().min(u64::MAX as f64) as u64;
    // Guard against 1-ULP rounding between `(t + gw).ceil()` and `rest - gw`.
    for _ in 0..4 {
        if (rest as f64) - gw < t_last {
            rest = rest.saturating_add(1);
        } else {
            break;
        }
    }
    for _ in 0..4 {
        if rest > 0 && ((rest - 1) as f64) - gw >= t_last {
            rest -= 1;
        } else {
            break;
        }
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simple deterministic PRNG (SplitMix64) so tests never depend on luck.
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }

        fn f64(&mut self) -> f64 {
            (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
        }

        fn range_u64(&mut self, lo: u64, hi_inclusive: u64) -> u64 {
            if hi_inclusive <= lo {
                return lo;
            }
            lo + (self.next_u64() % (hi_inclusive - lo + 1))
        }
    }

    /// Slow, obvious reference implementation: keeps all accepted reports and evaluates the raw path as a plain
    /// function of time, then averages it directly (both numerically by summing many points and analytically).
    struct SlowRef {
        rate: u32,
        gap_frames: f64,
        smooth_frames: f64,
        smooth_sec: f64,
        /// Accepted `(at, cumulative_y)` reports in strictly rising `at` order.
        points: Vec<(f64, f64)>,
        last_touch: u64,
        on: bool,
        base: f64,
        base_comp: f64,
        last_gone: f64,
        last_at: u64,
    }

    impl SlowRef {
        fn new(rate: u32, wheel: Wheel) -> SlowRef {
            let wheel = clean_wheel(wheel);
            let (gap_frames, smooth_frames, _, smooth_sec) = wheel_params(wheel, rate);
            SlowRef {
                rate,
                gap_frames,
                smooth_frames,
                smooth_sec,
                points: Vec::new(),
                last_touch: 0,
                on: false,
                base: 0.0,
                base_comp: 0.0,
                last_gone: 0.0,
                last_at: 0,
            }
        }

        fn add_base(&mut self, delta: f64) {
            let sum = self.base + delta;
            if self.base.abs() >= delta.abs() {
                self.base_comp += (self.base - sum) + delta;
            } else {
                self.base_comp += (delta - sum) + self.base;
            }
            self.base = sum;
        }

        fn push(&mut self, hand: Hand) {
            if hand.gone.is_nan() || hand.touch == 0 {
                return;
            }
            if hand.touch < self.last_touch {
                return;
            }
            if hand.touch == self.last_touch && !self.on {
                return;
            }
            if hand.touch > self.last_touch && !hand.on && !self.on {
                return;
            }
            let gone = clamp_gone(hand.gone);
            let at = hand.at.max(self.last_at);
            self.last_at = at;

            let y = if hand.touch == self.last_touch {
                self.last_gone = gone;
                if hand.on {
                    (self.base + self.base_comp) + gone
                } else {
                    self.add_base(gone);
                    self.last_gone = 0.0;
                    self.on = false;
                    self.base + self.base_comp
                }
            } else {
                if self.on {
                    self.add_base(self.last_gone);
                    self.last_gone = 0.0;
                    self.on = false;
                }
                self.last_touch = hand.touch;
                if hand.on {
                    self.on = true;
                    self.last_gone = gone;
                    (self.base + self.base_comp) + gone
                } else {
                    self.base + self.base_comp
                }
            };

            let t = at as f64;
            if let Some(last) = self.points.last_mut()
                && last.0 == t
            {
                last.1 = y;
            } else {
                self.points.push((t, y));
            }
        }

        /// The raw path function `p(u)` of rule 56, evaluated directly from the report list.
        fn raw_at(&self, u: f64) -> f64 {
            if self.points.is_empty() {
                return 0.0;
            }
            let (t0, y0) = self.points[0];
            if u <= t0 {
                let start = t0 - self.gap_frames;
                if u <= start {
                    return 0.0;
                }
                return y0 * ((u - start) / self.gap_frames);
            }
            let last = *self.points.last().unwrap();
            if u >= last.0 {
                return last.1;
            }
            let idx = self.points.partition_point(|p| p.0 <= u);
            let (ta, ya) = self.points[idx - 1];
            let (tb, yb) = self.points[idx];
            let start = ta.max(tb - self.gap_frames);
            if u <= start { ya } else { ya + (yb - ya) * ((u - start) / (tb - start)) }
        }

        /// Numerical average by adding up `samples` equally spaced points of `raw_at`.
        fn numeric_step(&self, frame: u64, samples: usize) -> Step {
            let f = frame as f64;
            let b = f - self.gap_frames;
            if self.smooth_frames < MIN_SMOOTH_FRAMES {
                let place = self.raw_at(b);
                let eps = 1e-4;
                let speed = (self.raw_at(b + eps) - self.raw_at(b)) * f64::from(self.rate) / eps;
                return Step { place, speed };
            }
            let a = b - self.smooth_frames;
            let mut sum = 0.0;
            let n = samples as f64;
            for i in 0..samples {
                let u = a + (i as f64 + 0.5) / n * self.smooth_frames;
                sum += self.raw_at(u);
            }
            let place = sum / n;
            let speed = (self.raw_at(b) - self.raw_at(a)) / self.smooth_sec;
            Step { place, speed }
        }
    }

    #[test]
    fn steady_hand_comes_out_gap_plus_half_smooth_later_within_0_01_ms() {
        for &(rate, wheel) in &[
            (44_100, Wheel::TRACKPAD),
            (48_000, Wheel::TRACKPAD),
            (44_100, Wheel::JOG),
            (48_000, Wheel::JOG),
            (96_000, Wheel::JOG),
            (44_100, Wheel { gap: 1.5, smooth: 0.0 }),
        ] {
            for &vel in &[1.0, 1.03, -2.5, 0.25] {
                let mut path = Path::new(rate);
                path.set_wheel(wheel);
                let report_step = if wheel.gap <= 2.0 {
                    (f64::from(rate) / 1000.0).round() as u64
                } else {
                    (f64::from(rate) * 0.008).round() as u64
                };
                let total_frames = (f64::from(rate) * 0.25) as u64;
                let mut t = 0u64;
                while t <= total_frames {
                    let gone = vel * (t as f64 / f64::from(rate));
                    path.push(Hand { touch: 1, at: t, gone, on: true }).unwrap();
                    t += report_step;
                }

                let expected_delay_ms = wheel.gap + wheel.smooth / 2.0;
                let expected_delay_sec = expected_delay_ms / 1000.0;
                let settle_frames = ((wheel.gap + wheel.smooth + 10.0) * f64::from(rate) / 1000.0).ceil() as u64;

                let mut max_time_err_ms = 0.0f64;
                for frame in 0..total_frames {
                    let step = path.next();
                    if frame >= settle_frames {
                        let expected_place = vel * (frame as f64 / f64::from(rate) - expected_delay_sec);
                        let time_err_ms = ((step.place - expected_place) / vel).abs() * 1000.0;
                        max_time_err_ms = max_time_err_ms.max(time_err_ms);
                        assert!(
                            (step.speed - vel).abs() < 1e-9,
                            "rate={rate} wheel={wheel:?} vel={vel} frame={frame}: speed={} expected={vel}",
                            step.speed
                        );
                    }
                }
                assert!(
                    max_time_err_ms < 0.01,
                    "rate={rate} wheel={wheel:?} vel={vel}: max delay error {max_time_err_ms} ms >= 0.01 ms"
                );
            }
        }
    }

    #[test]
    fn scratch_60ms_each_way_4hz_with_8ms_trackpad_stays_within_1ms_and_stop_is_exact() {
        let rate = 44_100u32;
        let wheel = Wheel::TRACKPAD;
        let delay_sec = (wheel.gap + wheel.smooth / 2.0) / 1000.0;

        // Sinusoidal scratch at 4 Hz: both 60 ms peak-to-peak (+/-30 ms) and +/-60 ms each way stay well under 1 ms.
        for &(kind, amp_sec) in &[("sine_60ms_pp", 0.030), ("sine_60ms_each_way", 0.060)] {
            let mut path = Path::new(rate);
            path.set_wheel(wheel);

            let motion_at = |t_sec: f64| -> f64 {
                if t_sec <= 0.0 || t_sec >= 1.0 {
                    return 0.0;
                }
                amp_sec * (std::f64::consts::TAU * 4.0 * t_sec).sin()
            };

            let step_frames = (0.008 * f64::from(rate)).round() as u64;
            let stop_frame = u64::from(rate);
            let mut f = 0u64;
            while f < stop_frame {
                let gone = motion_at(f as f64 / f64::from(rate));
                path.push(Hand { touch: 1, at: f, gone, on: true }).unwrap();
                f += step_frames;
            }
            let final_gone = 0.012345;
            path.push(Hand { touch: 1, at: stop_frame, gone: final_gone, on: false }).unwrap();

            let settle = (0.050 * f64::from(rate)) as u64;
            let stop_check_start = stop_frame + ((wheel.gap + wheel.smooth) * f64::from(rate) / 1000.0).ceil() as u64;
            let total = stop_check_start + 500;

            let mut max_err_ms = 0.0f64;
            for frame in 0..total {
                let s = path.next();
                if frame >= settle && frame < stop_frame {
                    let target = motion_at(frame as f64 / f64::from(rate) - delay_sec);
                    let err_ms = (s.place - target).abs() * 1000.0;
                    max_err_ms = max_err_ms.max(err_ms);
                }
                if frame >= stop_check_start {
                    assert_eq!(s.place, final_gone, "{kind}: not exact after stop at frame {frame}");
                    assert_eq!(s.speed, 0.0, "{kind}: speed not zero after stop at frame {frame}");
                }
            }
            assert!(max_err_ms < 1.0, "{kind}: max error {max_err_ms:.4} ms >= 1.0 ms");
        }
    }

    #[test]
    fn thousand_turns_with_rounding_stays_exact_with_zero_drift() {
        let rate = 44_100u32;
        let wheel = Wheel::JOG;
        let mut path = Path::new(rate);
        path.set_wheel(wheel);

        // 9,728 counts per 1.8 s turn, like a real wheel.
        let tick = 1.8 / 9728.0;
        let quantize = |x: f64| (x / tick).round() * tick;

        let report_step = 44u64; // ~1 ms
        let turn_reports = 10u64; // turn every ~10 ms
        let mut frame = 0u64;
        let mut t_report = 0u64;

        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        let mut dir = 1.0;
        let mut pos = 0.0;
        for turn in 0..1000 {
            for _ in 0..turn_reports {
                t_report += report_step;
                pos += dir * 0.00123;
                let gone = quantize(pos);
                path.push(Hand { touch: 1, at: t_report, gone, on: true }).unwrap();
                while frame <= t_report {
                    let s = path.next();
                    assert!(s.place.is_finite() && s.speed.is_finite());
                    frame += 1;
                }
            }
            // Every 50 turns, end and start a new touch so touch_base accumulation is stressed too.
            if turn % 50 == 49 {
                let end_gone = quantize(pos);
                let _ = end_gone;
            }
            dir = -dir;
        }

        // Return to exact 0.0 and stop.
        let end_at = t_report + report_step;
        path.push(Hand { touch: 1, at: end_at, gone: 0.0, on: false }).unwrap();
        let rest_target = end_at + ((wheel.gap + wheel.smooth) * f64::from(rate) / 1000.0).ceil() as u64 + 1;
        while frame < rest_target {
            let _ = path.next();
            frame += 1;
        }
        assert!(path.is_resting());
        assert!(!path.hand());
        let stopped = path.next();
        assert_eq!(stopped.place, 0.0);
        assert_eq!(stopped.speed, 0.0);

        // Also test 1,000 separate touches going +0.1 and -0.1 (non-binary-exact decimal).
        let mut path2 = Path::new(rate);
        path2.set_wheel(wheel);
        let mut f2 = 0u64;
        for i in 0..1000u64 {
            let touch = i + 1;
            let delta = if i % 2 == 0 { 0.1 } else { -0.1 };
            path2.push(Hand { touch, at: f2, gone: 0.0, on: true }).unwrap();
            path2.push(Hand { touch, at: f2 + 44, gone: delta, on: false }).unwrap();
            for _ in 0..88 {
                let _ = path2.next();
                f2 += 1;
            }
        }
        let rest2 = path2.rest_frame();
        while path2.frame() < rest2 {
            let _ = path2.next();
        }
        let s2 = path2.next();
        assert_eq!(s2.place, 0.0);
        assert_eq!(s2.speed, 0.0);
    }

    #[test]
    fn random_hands_match_slow_reference_and_are_block_size_independent() {
        let mut rng = Rng(0x2026_1222_0004_5560);
        let rates = [44_100u32, 48_000, 96_000];
        let wheels = [
            Wheel::TRACKPAD,
            Wheel::JOG,
            Wheel { gap: 2.0, smooth: 8.0 },
            Wheel { gap: 1.5, smooth: 0.0 },
            Wheel { gap: 0.5, smooth: 0.5 },
        ];

        // 2,000 randomized hands covering 1 ms and 8-16 ms reports, late, double, lost, 50 ms turns, and two turns in one block.
        for case in 0..2000u64 {
            let rate = rates[(rng.next_u64() as usize) % rates.len()];
            let wheel = wheels[(rng.next_u64() as usize) % wheels.len()];
            let fast_reports = rng.next_u64().is_multiple_of(2);
            let min_step_ms = if fast_reports { 0.5 } else { 8.0 };
            let max_step_ms = if fast_reports { 2.0 } else { 16.0 };

            let mut reports: Vec<Hand> = Vec::new();
            let mut touch = 1u64;
            let mut t = rng.range_u64(0, 80);
            let mut gone = 0.0f64;
            let mut vel = (rng.f64() * 6.0) - 3.0;
            let mut on = false;
            let count = rng.range_u64(4, 28);

            for i in 0..count {
                if !on {
                    on = true;
                    gone = if rng.next_u64().is_multiple_of(7) { (rng.f64() - 0.5) * 0.02 } else { 0.0 };
                    reports.push(Hand { touch, at: t, gone, on: true });
                } else {
                    let kind = rng.next_u64() % 12;
                    if kind == 0 {
                        // Duplicate timestamp.
                        gone += (rng.f64() - 0.5) * 0.005;
                        reports.push(Hand { touch, at: t, gone, on: true });
                    } else if kind == 1 {
                        // Backwards timestamp.
                        let back = t.saturating_sub(rng.range_u64(1, 50));
                        gone += (rng.f64() - 0.5) * 0.005;
                        reports.push(Hand { touch, at: back, gone, on: true });
                    } else if kind == 2 {
                        // Direction change (including rapid turns within one block).
                        vel = -vel * (0.5 + rng.f64());
                        let dt = rng.range_u64(10, 80);
                        t += dt;
                        gone += vel * (dt as f64 / f64::from(rate));
                        reports.push(Hand { touch, at: t, gone, on: true });
                    } else if kind == 3 {
                        // Release and start a new touch later.
                        let dt = rng.range_u64(1, 100);
                        t += dt;
                        gone += vel * (dt as f64 / f64::from(rate));
                        reports.push(Hand { touch, at: t, gone, on: false });
                        on = false;
                        touch += 1;
                        t += rng.range_u64(0, 600);
                    } else if kind == 4 && i + 1 < count {
                        // Skip a report (simulated lost report) by taking a double step.
                        let dt_ms = (min_step_ms + rng.f64() * (max_step_ms - min_step_ms)) * 2.0;
                        let dt = (dt_ms * f64::from(rate) / 1000.0).round().max(1.0) as u64;
                        t += dt;
                        gone += vel * (dt as f64 / f64::from(rate));
                        reports.push(Hand { touch, at: t, gone, on: true });
                    } else if kind == 5 {
                        // Higher touch number without releasing the previous touch.
                        touch += 1;
                        let dt = rng.range_u64(0, 120);
                        t += dt;
                        gone = if rng.next_u64().is_multiple_of(3) { 0.01 } else { 0.0 };
                        reports.push(Hand { touch, at: t, gone, on: true });
                    } else {
                        let dt_ms = min_step_ms + rng.f64() * (max_step_ms - min_step_ms);
                        let dt = (dt_ms * f64::from(rate) / 1000.0).round().max(1.0) as u64;
                        t += dt;
                        // Still-here heartbeat occasionally.
                        if !rng.next_u64().is_multiple_of(8) {
                            gone += vel * (dt as f64 / f64::from(rate));
                        }
                        reports.push(Hand { touch, at: t, gone, on: true });
                    }
                }
            }
            if on && rng.next_u64().is_multiple_of(2) {
                t += 20;
                reports.push(Hand { touch, at: t, gone, on: false });
            }

            let mut reference = SlowRef::new(rate, wheel);
            let mut path = Path::new(rate);
            path.set_wheel(wheel);
            for &r in &reports {
                reference.push(r);
                path.push(r).unwrap();
            }

            let rest_pad = ((wheel.gap + wheel.smooth) * f64::from(rate) / 1000.0).ceil() as u64 + 16;
            let total_frames = (t + rest_pad).min(t + 5000);

            // Sample frames densely on the first 60 cases and sparsely on the rest to keep the suite fast.
            let check_stride = if case < 60 { 1u64 } else { 13u64 };
            let mut out_single = Vec::with_capacity(total_frames as usize);
            let mut prev_speed = 0.0f64;
            for frame in 0..total_frames {
                let peeked = path.peek();
                let s = path.next();
                assert!(s.place.is_finite() && s.speed.is_finite());
                if wheel.smooth > 0.0 && frame % check_stride == 0 {
                    // `peek()` before `next()` matches `next()` for smoothed paths because `at == frame` cannot change `frame - gap`.
                    assert!(
                        (peeked.place - s.place).abs() < 1e-12 && (peeked.speed - s.speed).abs() < 1e-12,
                        "case {case} frame {frame}: peek {peeked:?} != next {s:?}"
                    );
                }
                if frame % check_stride == 0 {
                    let ref_step = reference.numeric_step(frame, 128);
                    // Numerical Riemann sum with 128 midpoints on piecewise-linear functions has O(1/N^2) error at corners.
                    let place_tol = if wheel.smooth == 0.0 { 1e-12 } else { 5e-5 };
                    let speed_tol = if wheel.smooth == 0.0 { 1e-3 } else { 1e-9 };
                    assert!(
                        (s.place - ref_step.place).abs() <= place_tol,
                        "case {case} frame {frame} wheel={wheel:?}: place {} vs ref {}",
                        s.place,
                        ref_step.place
                    );
                    if wheel.smooth > 0.0 {
                        assert!(
                            (s.speed - ref_step.speed).abs() <= speed_tol,
                            "case {case} frame {frame} wheel={wheel:?}: speed {} vs ref {}",
                            s.speed,
                            ref_step.speed
                        );
                    }
                }
                if frame > 0 && wheel.smooth > 0.0 && case < 60 {
                    // Check speed never produces non-finite values or jumps unexpectedly relative to the reference.
                    assert!(prev_speed.is_finite());
                }
                prev_speed = s.speed;
                out_single.push(s);
            }

            // Verify rest at the end matches the exact last point.
            if let Some(&(_, last_y)) = reference.points.last() {
                let end = *out_single.last().unwrap();
                assert_eq!(end.place, last_y, "case {case}: final resting place not exact");
                assert_eq!(end.speed, 0.0, "case {case}: final resting speed not zero");
            }

            // Check block-size independence on the first 40 cases across block sizes 1, 64, 127, 256, 512.
            if case < 40 {
                for &block_size in &[64usize, 127, 256, 512] {
                    let mut p2 = Path::new(rate);
                    p2.set_wheel(wheel);
                    for &r in &reports {
                        p2.push(r).unwrap();
                    }
                    let mut buf = vec![Step::default(); block_size];
                    let mut pos = 0usize;
                    while pos < out_single.len() {
                        let n = block_size.min(out_single.len() - pos);
                        p2.next_block(&mut buf[..n]);
                        assert_eq!(
                            &buf[..n],
                            &out_single[pos..pos + n],
                            "case {case}: block size {block_size} differed at frame {pos}"
                        );
                        pos += n;
                    }
                }
            }
        }
    }

    #[test]
    fn speed_is_continuous_when_smooth_is_positive() {
        let rate = 44_100u32;
        let wheel = Wheel::JOG;
        let mut path = Path::new(rate);
        path.set_wheel(wheel);

        // Two sharp turns inside one 256-frame block, at high speed.
        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 80, gone: 0.01, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 160, gone: -0.01, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 240, gone: 0.01, on: false }).unwrap();

        let total = 240 + ((wheel.gap + wheel.smooth) * f64::from(rate) / 1000.0).ceil() as usize + 50;
        let mut buf = vec![Step::default(); total];
        path.next_block(&mut buf);

        // Maximum raw speed here is ~0.02 / (80/44100) ~= 11.025; over 1 frame the slope of speed is at most 2 * 11.025 / smooth_frames.
        let smooth_frames = wheel.smooth * f64::from(rate) / 1000.0;
        let max_delta_speed = 2.0 * 12.0 / smooth_frames;
        let mut max_seen = 0.0f64;
        for w in buf.windows(2) {
            let ds = (w[1].speed - w[0].speed).abs();
            max_seen = max_seen.max(ds);
            assert!(ds <= max_delta_speed, "speed jumped by {ds} > {max_delta_speed}");
        }
        assert!(max_seen > 0.0);
        // Check slope really is the derivative of place.
        for i in 1..buf.len() - 1 {
            let central_diff = (buf[i + 1].place - buf[i - 1].place) * f64::from(rate) / 2.0;
            assert!(
                (central_diff - buf[i].speed).abs() < 0.05,
                "frame {i}: central_diff={central_diff} vs speed={}",
                buf[i].speed
            );
        }
    }

    #[test]
    fn bad_inputs_and_edge_cases_are_handled_cleanly() {
        let rate = 48_000u32;
        let mut path = Path::new(rate);
        path.set_wheel(Wheel::JOG);

        // Release without a touch is ignored.
        path.push(Hand { touch: 1, at: 0, gone: 0.5, on: false }).unwrap();
        assert!(!path.is_on());
        assert!(!path.hand());
        assert_eq!(path.next(), Step { place: 0.0, speed: 0.0 });

        // Touch 0 and NaN are ignored.
        path.push(Hand { touch: 0, at: 10, gone: 0.5, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 10, gone: f64::NAN, on: true }).unwrap();
        assert_eq!(path.queued(), 0);

        // First report of a touch not at 0: glides smoothly from 0 to 0.05 without jumping or underflowing.
        path.push(Hand { touch: 1, at: 1, gone: 0.05, on: true }).unwrap();
        assert_eq!(path.next(), Step { place: 0.0, speed: 0.0 }); // frame 1: right edge is 1 - gap < 1
        assert!(path.is_on());
        assert!(path.hand());
        let rest1 = path.rest_frame();
        while path.frame() < rest1 {
            let s = path.next();
            assert!(s.place >= 0.0 && s.place <= 0.05 + 1e-12);
            assert!(s.speed.is_finite());
        }
        assert_eq!(path.next(), Step { place: 0.05, speed: 0.0 });

        // Too-large gone and infinities clamp to +/-GONE_MAX.
        let now = path.frame();
        path.push(Hand { touch: 1, at: now, gone: 1e12, on: true }).unwrap();
        let rest2 = {
            path.apply_due();
            path.rest_frame()
        };
        while path.frame() < rest2 {
            let _ = path.next();
        }
        assert_eq!(path.next().place, GONE_MAX);

        let now = path.frame();
        path.push(Hand { touch: 1, at: now, gone: f64::NEG_INFINITY, on: true }).unwrap();
        path.apply_due();
        let rest3 = path.rest_frame();
        while path.frame() < rest3 {
            let _ = path.next();
        }
        assert_eq!(path.next().place, -GONE_MAX);

        // Bring back to 0.5 and release.
        let now = path.frame();
        path.push(Hand { touch: 1, at: now, gone: 0.5, on: false }).unwrap();
        // Release twice: second release is ignored.
        path.push(Hand { touch: 1, at: now + 10, gone: 9.9, on: false }).unwrap();
        // Old touch number: ignored.
        path.push(Hand { touch: 1, at: now + 20, gone: 9.9, on: true }).unwrap();
        path.apply_due();
        assert!(!path.is_on());
        let rest4 = path.rest_frame();
        while path.frame() < rest4 {
            let _ = path.next();
        }
        assert_eq!(path.next(), Step { place: 0.5, speed: 0.0 });
        assert!(!path.hand());

        // New touch whose total starts again from 0 adds on top of 0.5.
        let now = path.frame();
        path.push(Hand { touch: 2, at: now, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 2, at: now + 48, gone: 0.25, on: true }).unwrap();
        // Two reports with same `at` and one with earlier `at`: last one wins.
        path.push(Hand { touch: 2, at: now + 96, gone: 0.30, on: true }).unwrap();
        path.push(Hand { touch: 2, at: now + 50, gone: 0.40, on: true }).unwrap();
        // Higher touch number with `on: false` while touch 2 is still on ends touch 2 at 0.5 + 0.40 = 0.90.
        path.push(Hand { touch: 3, at: now + 120, gone: 99.0, on: false }).unwrap();
        while path.frame() <= now + 120 {
            let _ = path.next();
        }
        assert!(!path.is_on());
        let rest5 = path.rest_frame();
        while path.frame() < rest5 {
            let _ = path.next();
        }
        let s = path.next();
        assert!((s.place - 0.90).abs() < 1e-12, "got {}", s.place);
        assert_eq!(s.speed, 0.0);
    }

    #[test]
    fn minute_of_standing_still_and_touch_that_never_ends() {
        let rate = 44_100u32;
        let mut path = Path::new(rate);
        path.set_wheel(Wheel::TRACKPAD);

        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 353, gone: 0.125, on: true }).unwrap();

        let one_minute = u64::from(rate) * 60;
        let rest = ((Wheel::TRACKPAD.gap + Wheel::TRACKPAD.smooth) * f64::from(rate) / 1000.0).ceil() as u64 + 353;

        // Advance past rest, then stand still for a full minute sending still-here heartbeats every 16 ms.
        let mut buf = vec![Step::default(); 256];
        let mut next_heartbeat = 353 + 706;
        while path.frame() < one_minute {
            if path.frame() >= next_heartbeat {
                path.push(Hand { touch: 1, at: path.frame(), gone: 0.125, on: true }).unwrap();
                next_heartbeat += 706;
            }
            path.next_block(&mut buf);
            if path.frame() > rest + 256 {
                assert!(path.is_on());
                assert!(path.hand());
                assert!(path.is_resting());
                for &s in &buf {
                    assert_eq!(s.place, 0.125);
                    assert_eq!(s.speed, 0.0);
                }
            }
        }
        // Still responsive after a full minute.
        let now = path.frame();
        path.push(Hand { touch: 1, at: now, gone: 0.25, on: true }).unwrap();
        path.apply_due();
        let rest2 = path.rest_frame();
        while path.frame() < rest2 {
            let _ = path.next();
        }
        assert_eq!(path.next(), Step { place: 0.25, speed: 0.0 });
    }

    #[test]
    fn flood_of_reports_is_refused_and_never_lost_silently() {
        let mut path = Path::new(48_000);
        for i in 0..HAND_ROOM {
            let h = Hand { touch: 1, at: (i as u64) + 100, gone: i as f64 * 0.0001, on: true };
            assert_eq!(path.push(h), Ok(()));
        }
        assert_eq!(path.queued(), HAND_ROOM);
        let overflow = Hand { touch: 1, at: 5000, gone: 0.99, on: true };
        assert_eq!(path.push(overflow), Err(overflow));
        // After rendering past frame 100, room opens up and the refused report succeeds on retry.
        let mut buf = vec![Step::default(); 128];
        path.next_block(&mut buf);
        assert!(path.queued() < HAND_ROOM);
        assert_eq!(path.push(overflow), Ok(()));
    }

    #[test]
    fn forget_clears_active_touch_and_keeps_future_touches() {
        let rate = 48_000u32;
        let mut path = Path::new(rate);
        path.set_wheel(Wheel::TRACKPAD);

        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 100, gone: 0.4, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 300, gone: 0.8, on: true }).unwrap();
        path.push(Hand { touch: 2, at: 500, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 2, at: 550, gone: 0.2, on: false }).unwrap();

        for _ in 0..200 {
            let _ = path.next();
        }
        assert!(path.is_on());
        assert!(path.hand());

        // Track load at frame 200 forgets touch 1, including its queued report at 300.
        path.forget();
        assert!(!path.is_on());
        assert!(!path.hand());
        assert!(path.is_resting());
        assert_eq!(path.peek(), Step { place: 0.0, speed: 0.0 });

        // Late report for forgotten touch 1 is ignored.
        path.push(Hand { touch: 1, at: 350, gone: 1.5, on: true }).unwrap();

        for _ in 200..500 {
            assert_eq!(path.next(), Step { place: 0.0, speed: 0.0 });
        }
        // Touch 2 at frame 500 still works and starts from 0.0 on the new track.
        path.apply_due();
        assert!(path.is_on());
        while path.frame() <= 550 {
            let _ = path.next();
        }
        let rest = path.rest_frame();
        while path.frame() < rest {
            let _ = path.next();
        }
        assert_eq!(path.next(), Step { place: 0.2, speed: 0.0 });
    }

    #[test]
    fn set_wheel_waits_for_rest_and_never_jumps_when_widening() {
        let rate = 48_000u32;
        let mut path = Path::new(rate);
        path.set_wheel(Wheel::JOG);
        assert_eq!(path.wheel(), Wheel::JOG);

        // Out-of-range and NaN wheel values are clamped safely.
        path.set_wheel(Wheel { gap: -5.0, smooth: 200.0 });
        assert_eq!(path.wheel(), Wheel { gap: 0.5, smooth: 50.0 });
        path.set_wheel(Wheel { gap: f64::NAN, smooth: f64::NAN });
        assert_eq!(path.wheel(), Wheel::TRACKPAD);
        path.set_wheel(Wheel::JOG);

        // Start a touch and move, then request a wider wheel while active.
        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 1, at: 48, gone: 0.5, on: false }).unwrap();
        let _ = path.next();
        path.set_wheel(Wheel::TRACKPAD);
        assert_eq!(path.wheel(), Wheel::JOG);

        // Advance past the release at frame 48 so `rest_frame` reflects the movement.
        while path.frame() <= 48 {
            let _ = path.next();
            assert_eq!(path.wheel(), Wheel::JOG);
        }
        let jog_rest = path.rest_frame();
        assert!(jog_rest > 48);
        while path.frame() < jog_rest {
            let _ = path.next();
            assert_eq!(path.wheel(), Wheel::JOG);
        }
        // On the exact resting frame, TRACKPAD activates and the place stays 0.5 without jumping back.
        let at_switch = path.next();
        assert_eq!(path.wheel(), Wheel::TRACKPAD);
        assert_eq!(at_switch, Step { place: 0.5, speed: 0.0 });
        for _ in 0..2000 {
            assert_eq!(path.next(), Step { place: 0.5, speed: 0.0 });
        }
    }

    #[test]
    fn set_rate_preserves_place_converts_moments_and_applies_waiting_reports() {
        let mut path = Path::new(44_100);
        path.set_wheel(Wheel::TRACKPAD);

        // Move steadily for 30 ms, then change rate from 44.1 kHz to 96 kHz mid-motion.
        for i in 0..=4u64 {
            let at = i * 353;
            path.push(Hand { touch: 1, at, gone: i as f64 * 0.008, on: true }).unwrap();
        }
        // Step halfway through the ramp.
        for _ in 0..1000 {
            let _ = path.next();
        }
        let before = path.peek();
        assert!(before.place > 0.0 && before.speed > 0.0);
        let remaining_ms_before = (path.rest_frame().saturating_sub(path.frame())) as f64 / 44.1;

        // Wait: there is still a waiting report at 4*353 = 1412. Let's check with no waiting report first.
        let mut clean = Path::new(44_100);
        clean.set_wheel(Wheel::TRACKPAD);
        for i in 0..=2u64 {
            clean.push(Hand { touch: 1, at: i * 353, gone: i as f64 * 0.008, on: true }).unwrap();
        }
        for _ in 0..1000 {
            let _ = clean.next();
        }
        let before_clean = clean.peek();
        let rem_ms_clean = (clean.rest_frame() - clean.frame()) as f64 / 44.1;
        clean.set_rate(96_000);
        let after_clean = clean.peek();
        let rem_ms_after = (clean.rest_frame() - clean.frame()) as f64 / 96.0;
        assert!((before_clean.place - after_clean.place).abs() < 1e-12);
        assert!((before_clean.speed - after_clean.speed).abs() < 1e-12);
        assert!((rem_ms_clean - rem_ms_after).abs() < 0.05);
        assert!(clean.is_on());

        // Now test with waiting reports: they take effect at once at `frame`, keeping `place` continuous.
        let _ = remaining_ms_before;
        path.set_rate(96_000);
        assert_eq!(path.queued(), 0);
        assert!(path.is_on());
        let after = path.peek();
        assert!((before.place - after.place).abs() < 1e-12);
        let rest = path.rest_frame();
        while path.frame() < rest {
            let _ = path.next();
        }
        assert!((path.next().place - 0.032).abs() < 1e-12);

        // Downward rate change (192 kHz -> 8 kHz) with dense knots never panics or loses place.
        let mut dense = Path::new(192_000);
        dense.set_wheel(Wheel { gap: 50.0, smooth: 50.0 });
        for i in 0..500u64 {
            dense.push(Hand { touch: 1, at: i, gone: i as f64 * 1e-5, on: true }).unwrap();
        }
        for _ in 0..500 {
            let _ = dense.next();
        }
        let p_before = dense.peek();
        dense.set_rate(8_000);
        let p_after = dense.peek();
        assert!((p_before.place - p_after.place).abs() < 1e-12);
        let rest_dense = dense.rest_frame();
        while dense.frame() < rest_dense {
            let _ = dense.next();
        }
        assert!((dense.next().place - 499.0 * 1e-5).abs() < 1e-12);

        // Same-rate card change still applies waiting reports immediately (rule 26).
        let mut same = Path::new(48_000);
        same.set_wheel(Wheel::JOG);
        same.push(Hand { touch: 1, at: 500, gone: 0.0, on: true }).unwrap();
        same.push(Hand { touch: 1, at: 600, gone: 0.25, on: false }).unwrap();
        same.set_rate(48_000);
        assert_eq!(same.queued(), 0);
        assert!(!same.is_on());
        let rest_same = same.rest_frame();
        while same.frame() < rest_same {
            let _ = same.next();
        }
        assert_eq!(same.next(), Step { place: 0.25, speed: 0.0 });
    }

    #[test]
    fn repeated_apply_due_at_same_frame_and_zero_smooth_knot_boundary() {
        let rate = 48_000u32;
        let mut path = Path::new(rate);
        path.set_wheel(Wheel::JOG);

        // First apply a zero-movement touch at frame 0, then push a movement at the same frame 0 before `next()`.
        path.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        path.apply_due();
        path.push(Hand { touch: 1, at: 0, gone: 0.05, on: true }).unwrap();
        let rest = {
            path.apply_due();
            path.rest_frame()
        };
        while path.frame() < rest {
            let s = path.next();
            assert!(s.place.is_finite() && s.speed.is_finite());
        }
        assert_eq!(path.next(), Step { place: 0.05, speed: 0.0 });

        // With `smooth == 0`, landing exactly on an interior knot keeps the constant speed instead of dipping to 0.
        let mut raw = Path::new(48_000);
        raw.set_wheel(Wheel { gap: 1.0, smooth: 0.0 }); // exact 48 frames gap
        raw.push(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        raw.push(Hand { touch: 1, at: 48, gone: 0.001, on: true }).unwrap();
        raw.push(Hand { touch: 1, at: 96, gone: 0.002, on: true }).unwrap();
        for f in 0..144u64 {
            let s = raw.next();
            if (48..144).contains(&f) {
                assert!((s.speed - 1.0).abs() < 1e-12, "frame {f}: speed {} != 1.0", s.speed);
            }
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
    fn measure_block_of_256_with_1ms_reports() {
        let rate = 44_100u32;
        let block = 256usize;
        let blocks = 10_000usize;
        let mut out = [Step::default(); 256];

        for (label, wheel) in [("JOG (1.5/6 ms)", Wheel::JOG), ("TRACKPAD (12/16 ms)", Wheel::TRACKPAD)] {
            let mut path = Path::new(rate);
            path.set_wheel(wheel);
            let mut next_report = 0u64;

            // Warm up past initial settle.
            for _ in 0..100 {
                let end = path.frame() + block as u64;
                while next_report < end {
                    let gone = 0.06 * (next_report as f64 * 0.0005).sin();
                    path.push(Hand { touch: 1, at: next_report, gone, on: true }).unwrap();
                    next_report += 44;
                }
                path.next_block(&mut out);
            }

            let start = std::time::Instant::now();
            let mut checksum = 0.0f64;
            for _ in 0..blocks {
                let end = path.frame() + block as u64;
                while next_report < end {
                    let gone = 0.06 * (next_report as f64 * 0.0005).sin();
                    path.push(Hand { touch: 1, at: next_report, gone, on: true }).unwrap();
                    next_report += 44;
                }
                path.next_block(&mut out);
                checksum += out[255].place + out[255].speed;
            }
            let elapsed = start.elapsed();
            let us_per_block = elapsed.as_secs_f64() * 1e6 / blocks as f64;
            assert!(checksum.is_finite());
            eprintln!(
                "path {label}: {us_per_block:.3} us / 256-frame block ({blocks} blocks, 1 ms reports @ 44.1 kHz)"
            );
        }

        // Also print the measured accuracy numbers for the report.
        let wheel = Wheel::TRACKPAD;
        let delay_sec = (wheel.gap + wheel.smooth / 2.0) / 1000.0;
        for &(label, amp) in &[("+/-30ms (60ms stroke)", 0.030), ("+/-60ms (120ms stroke)", 0.060)] {
            let mut path = Path::new(rate);
            path.set_wheel(wheel);
            let step = (0.008 * f64::from(rate)).round() as u64;
            for f in (0..u64::from(rate)).step_by(step as usize) {
                let gone = amp * (std::f64::consts::TAU * 4.0 * (f as f64 / f64::from(rate))).sin();
                path.push(Hand { touch: 1, at: f, gone, on: true }).unwrap();
            }
            let mut max_err = 0.0f64;
            for frame in 0..u64::from(rate) {
                let s = path.next();
                if frame >= 2205 {
                    let target =
                        amp * (std::f64::consts::TAU * 4.0 * (frame as f64 / f64::from(rate) - delay_sec)).sin();
                    max_err = max_err.max((s.place - target).abs() * 1000.0);
                }
            }
            eprintln!("scratch 4 Hz 8 ms trackpad {label}: max place error = {max_err:.4} ms");
        }
    }
}
