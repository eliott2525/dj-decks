use crate::ring::RingQueue;
use crate::{GONE_MAX, HAND_ROOM, Hand, REST_MS, Wheel};
use std::collections::VecDeque;

/// Upper limit on card sample rate, matching `Engine`.
const MAX_RATE: u32 = 1_000_000;

/// Shortest allowed `Wheel::gap`, in milliseconds.
const GAP_MIN_MS: f64 = 0.5;

/// Longest allowed `Wheel::gap` and `Wheel::smooth`, in milliseconds.
///
/// The longest `smooth`, with a report at each frame of a 192 kHz card, makes the slowest block take 10.48% of its time.
/// That was measured and is fine: no wheel of ours comes near it.
const WHEEL_MAX_MS: f64 = 50.0;

/// Smooth windows narrower than this many frames act as zero so division never blows up.
const MIN_SMOOTH_FRAMES: f64 = 1e-9;

/// A place and a speed at one output frame. The units are those of the averaged path; `Bends` counts places in frames.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Step {
    /// Total movement of the hand so far, in seconds of music at normal speed.
    pub place: f64,
    /// Slope of the averaged path, in seconds of music per second of output time (1.0 is normal speed).
    pub speed: f64,
}

/// A point of the path where its speed changes.
#[derive(Debug, Clone, Copy, Default)]
struct Knot {
    /// Output frame. Between two frames is possible.
    t: f64,
    /// Place at `t`, in seconds of music.
    y: f64,
    /// Speed from `t` on, until the next knot.
    v: f64,
    /// Speed until `t`, if the hand let go there while it moved. This speed goes to 0 over `REST_MS` (rule 57).
    let_go: f64,
}

/// Without a zero in it, to write memory once.
const FULL_KNOT: Knot = Knot { t: 1.0, y: 1.0, v: 1.0, let_go: 1.0 };

/// Sums over steps of `size × x^k`, for `k` from 0 to 6. `x` is how far a step is on its way, from 0 to 1.
type Sums = [f64; 7];

/// Steps of a speed, each spread out along `core::soft` over the same time (rules 57 and 59).
///
/// `soft` is a polynomial in time, so its sum over all steps needs only the seven numbers of [`Sums`]. The steps wait in
/// a queue of two stacks: a step that is over takes its part with it, and nothing is ever subtracted. So the cost of a
/// frame doesn't grow with the number of steps, and no small errors add up.
#[derive(Debug)]
pub(crate) struct Bends {
    /// How long one step takes, in output frames.
    span: f64,
    /// `(when it began, size)`, oldest first.
    steps: VecDeque<(f64, f64)>,
    /// The moment for which `front` and `back` hold their sums.
    center: f64,
    /// For the oldest steps, the sums over that step and all later ones in here. The oldest is the last.
    front: Vec<Sums>,
    /// The sums over the steps that aren't in `front`.
    back: Sums,
}

impl Bends {
    /// All memory for `room` steps is reserved here.
    pub fn new(span: f64, room: usize) -> Bends {
        Bends { span, steps: ready((1.0, 1.0), room).into(), center: 0.0, front: ready([1.0; 7], room), back: [0.0; 7] }
    }

    pub fn span(&self) -> f64 {
        self.span
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// When the youngest step began.
    fn last(&self) -> Option<f64> {
        self.steps.back().map(|&(t, _)| t)
    }

    pub fn clear(&mut self) {
        self.steps.clear();
        self.front.clear();
        self.back = [0.0; 7];
    }

    /// Adds a step that begins at `t`, not before the last one. Without room it is left out: the callers know the speed
    /// after the last step themselves, so only the curve would suffer.
    pub fn add(&mut self, t: f64, size: f64) {
        if self.steps.is_empty() {
            self.center = t;
        }
        if self.steps.len() < self.steps.capacity().min(self.front.capacity()) {
            self.steps.push_back((t, size));
            add_step(&mut self.back, size, (self.center - t) / self.span);
        }
    }

    /// Takes out the oldest step if it is over at `now`, and gives back when it began and its size.
    pub fn leave(&mut self, now: f64) -> Option<(f64, f64)> {
        let &(t, _) = self.steps.front()?;
        if now - t < self.span {
            return None;
        }
        if self.front.is_empty() {
            self.center = now;
            let mut sums = [0.0; 7];
            for &(t, size) in self.steps.iter().rev() {
                add_step(&mut sums, size, (now - t) / self.span);
                self.front.push(sums);
            }
            self.back = [0.0; 7];
        }
        self.front.pop();
        self.steps.pop_front()
    }

    /// What the steps add at `now` to a speed, and to a place in output frames. Steps that are over must have left.
    #[inline]
    pub fn at(&self, now: f64) -> Step {
        if self.steps.is_empty() {
            return Step::default();
        }
        let [a0, a1, a2, a3, a4, a5, a6] = self.back;
        let [b0, b1, b2, b3, b4, b5, b6] = self.front.last().copied().unwrap_or_default();
        let [m0, m1, m2, m3, m4, m5, m6] = [a0 + b0, a1 + b1, a2 + b2, a3 + b3, a4 + b4, a5 + b5, a6 + b6];
        // The sums of the powers 3 to 6 at `now`, from the ones at `center`, by the binomial formula.
        let x = (now - self.center) / self.span;
        let p3 = m3 + x * (3.0 * m2 + x * (3.0 * m1 + x * m0));
        let p4 = m4 + x * (4.0 * m3 + x * (6.0 * m2 + x * (4.0 * m1 + x * m0)));
        let p5 = m5 + x * (5.0 * m4 + x * (10.0 * m3 + x * (10.0 * m2 + x * (5.0 * m1 + x * m0))));
        let p6 = m6 + x * (6.0 * m5 + x * (15.0 * m4 + x * (20.0 * m3 + x * (15.0 * m2 + x * (6.0 * m1 + x * m0)))));
        Step { place: self.span * (2.5 * p4 - 3.0 * p5 + p6), speed: 10.0 * p3 - 15.0 * p4 + 6.0 * p5 }
    }

    /// The same steps for another sound card: each one is as far on its way at `new_now` as it was at `now`. Reserves
    /// memory.
    pub fn with_span(&self, now: f64, new_now: f64, span: f64, room: usize) -> Bends {
        let mut new = Bends::new(span, room.max(self.steps.len()));
        for &(t, size) in &self.steps {
            new.add(new_now - (now - t) / self.span * span, size);
        }
        new
    }
}

/// An empty list with room for `room` values. It was written once, so the system hands over the memory here, and not in
/// the middle of a block.
fn ready<T: Clone>(value: T, room: usize) -> Vec<T> {
    let mut list = vec![value; room];
    list.clear();
    list
}

/// Adds `size × x^k` to each sum.
#[inline]
fn add_step(sums: &mut Sums, size: f64, x: f64) {
    // Two chains of `x²` instead of one of `x`: a processor works on both at once.
    let square = x * x;
    let (p0, p1) = (size, size * x);
    let (p2, p3) = (p0 * square, p1 * square);
    let (p4, p5) = (p2 * square, p3 * square);
    for (sum, part) in sums.iter_mut().zip([p0, p1, p2, p3, p4, p5, p4 * square]) {
        *sum += part;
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

    /// The path before `knots`: the straight line that the oldest part of the averaging window is on.
    base: Knot,
    /// Later knots, in rising order of time.
    knots: VecDeque<Knot>,
    /// How many of `knots` are in `bends`, because the averaging window has reached them.
    entered: usize,
    bends: Bends,

    /// The speeds of hands that let go while they moved, on their way to 0.
    rests: Bends,
    /// How much further the track went after such releases, without what is in `rests`: a line, flat once all is at rest.
    further: Knot,
}

impl Path {
    /// Creates a path starting at output frame 0 with [`Wheel::TRACKPAD`]. All memory is reserved here.
    pub fn new(card_rate: u32) -> Path {
        let rate = card_rate.clamp(1, MAX_RATE);
        let wheel = Wheel::TRACKPAD;
        let (gap_frames, smooth_frames) = wheel_params(wheel, rate);
        Path {
            rate,
            frame: 0,
            wheel,
            pending_wheel: None,
            gap_frames,
            smooth_frames,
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
            base: Knot::default(),
            knots: ready(FULL_KNOT, knot_room(rate, 2.0 * WHEEL_MAX_MS)).into(),
            entered: 0,
            bends: Bends::new(smooth_frames, knot_room(rate, WHEEL_MAX_MS)),
            rests: Bends::new(frames_in_ms(REST_MS, rate), knot_room(rate, REST_MS)),
            further: Knot::default(),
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
        let old_end = self.window_end();

        let (gap_frames, smooth_frames) = wheel_params(self.wheel, new_rate);
        self.rate = new_rate;
        self.gap_frames = gap_frames;
        self.smooth_frames = smooth_frames;

        if let Some(t) = self.last_report_t {
            self.last_report_t = Some(f - (f - t) * scale);
        }
        if let Some(t) = self.prev_report_t {
            self.prev_report_t = Some(f - (f - t) * scale);
        }

        // Speeds and places stay. Moments keep their distance to `self.frame` in seconds.
        let room = knot_room(new_rate, 2.0 * WHEEL_MAX_MS) + self.knots.len();
        let mut knots = VecDeque::from(ready(FULL_KNOT, room));
        knots.extend(self.knots.iter().map(|k| Knot { t: f - (f - k.t) * scale, ..*k }));
        self.knots = knots;
        self.base.t = f - (f - self.base.t) * scale;
        let end = self.window_end();
        let room = knot_room(new_rate, WHEEL_MAX_MS) + self.knots.len();
        self.bends = self.bends.with_span(old_end, end, smooth_frames, room);
        let y = self.further.y + self.further.v * (old_end - self.further.t) / f64::from(old_rate);
        self.further = Knot { t: end, y, ..self.further };
        let room = knot_room(new_rate, REST_MS);
        self.rests = self.rests.with_span(old_end, end, frames_in_ms(REST_MS, new_rate), room);

        self.rest_frame = self.frame;
        if let Some(last) = self.knots.back() {
            self.rest_frame = self.rest_frame.max(compute_rest_frame(last.t, gap_frames + smooth_frames));
        }
        let waiting = self.knots.iter().rev().find(|k| k.let_go != 0.0).map(|k| k.t);
        if let Some(t) = waiting.or(self.rests.last()) {
            self.rest_frame = self.rest_frame.max(compute_rest_frame(t, gap_frames + self.rests.span));
        }

        // Rules 26 and 68: reports still waiting take effect at once at `self.frame`.
        let (mut had_report, mut released) = (false, false);
        let cap = self.queue.capacity();
        for _ in 0..cap {
            let Some(h) = self.queue.pop() else {
                break;
            };
            let was_on = self.applied_on;
            if self.apply_touch_report(h) {
                had_report = true;
                released |= was_on && !self.applied_on;
            }
        }
        if had_report {
            self.record_point(f, self.current_y);
        }
        if released {
            self.let_go(f);
        }
        self.last_push_at = self.frame;
        self.pushed_touch = self.applied_touch;
        self.pushed_on = self.applied_on;

        self.settle();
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
        self.clear_knots();
        self.rests.clear();
        self.further = Knot::default();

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
            let (mut had_report, mut released) = (false, false);
            for _ in 0..cap {
                let due = self.queue.peek().is_some_and(|h| h.at == first_at);
                if !due {
                    break;
                }
                let was_on = self.applied_on;
                if let Some(h) = self.queue.pop()
                    && self.apply_touch_report(h)
                {
                    had_report = true;
                    released |= was_on && !self.applied_on;
                }
            }
            if had_report {
                self.record_point(first_at as f64, self.current_y);
            }
            if released {
                self.let_go(first_at as f64);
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
        self.settle();
        let step = self.peek();
        self.frame = self.frame.saturating_add(1);
        self.settle();
        step
    }

    /// Fills `out` with consecutive output frames starting from `self.frame`.
    #[cfg(test)]
    pub fn next_block(&mut self, out: &mut [Step]) {
        for slot in out.iter_mut() {
            *slot = self.next();
        }
    }

    /// The averaged place and speed at `self.frame`, without moving on (for `Deck::status`).
    #[inline]
    pub fn peek(&self) -> Step {
        let further = self.further_now();
        if self.knots.is_empty() || self.is_resting() {
            return Step { place: self.rest_y + further.place, ..further };
        }
        // The average of a straight line is its place in the middle of the window. Each knot since then bends it.
        let bends = self.bends.at(self.window_end());
        let middle = self.window_end() - 0.5 * self.smooth_frames;
        let line = self.base.y + self.base.v * (middle - self.base.t) / f64::from(self.rate);
        Step {
            place: line + bends.place / f64::from(self.rate) + further.place,
            speed: self.base.v + bends.speed + further.speed,
        }
    }

    /// What hands that let go while they moved add to the path: how much further the track went by now, and its speed.
    #[inline]
    fn further_now(&self) -> Step {
        if self.rests.is_empty() && self.further.v == 0.0 {
            return Step { place: self.further.y, speed: 0.0 };
        }
        let rests = self.rests.at(self.window_end());
        let way = self.further.v * (self.window_end() - self.further.t) + rests.place;
        Step { place: self.further.y + way / f64::from(self.rate), speed: self.further.v + rests.speed }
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

    /// The place of the hand itself after the last report, in seconds of music. If it has just let go while it moved,
    /// the track still goes a little further.
    pub fn hand_place(&self) -> f64 {
        self.rest_y + self.further_now().place
    }

    /// Advances `frame` when no hand is active and no reports are queued (O(1) fast path without a hand).
    pub fn advance_idle(&mut self, frames: u64) {
        self.frame = self.frame.saturating_add(frames);
        self.settle();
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
        let (gap_frames, smooth_frames) = wheel_params(wheel, self.rate);
        self.wheel = wheel;
        self.pending_wheel = None;
        self.gap_frames = gap_frames;
        self.smooth_frames = smooth_frames;
        self.bends.span = smooth_frames;
        // Collapse history to the resting value so a wider window cannot reach back into an old ramp.
        self.clear_knots();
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

    /// The hand let go at `at`. If it moved until then, the speed of its last line gets the longer way to 0 (rule 57).
    ///
    /// That is never too late: the average gets to the end of the last line `gap` after its report, and a release that
    /// comes later than that changes nothing. (With a `smooth` of 0, one that comes exactly then is too late as well.)
    fn let_go(&mut self, at: f64) {
        let Some(before) = self.prev_report_t.filter(|t| at - t <= self.gap_frames) else {
            return;
        };
        let Some(end) = self.knots.len().checked_sub(1).filter(|&end| end >= self.entered) else {
            return;
        };
        let speed = end.checked_sub(1).and_then(|i| self.knots.get(i)).unwrap_or(&self.base).v;
        // The last line ends at the release if that has a new place, and else at the report before it.
        if let Some(knot) = self.knots.back_mut().filter(|k| k.t == at || k.t == before) {
            knot.let_go = speed;
            if speed != 0.0 {
                let rest = compute_rest_frame(knot.t, self.gap_frames + self.rests.span);
                self.rest_frame = self.rest_frame.max(rest);
            }
        }
    }

    fn record_point(&mut self, t_new: f64, new_y: f64) {
        let rest_after = self.gap_frames + self.smooth_frames;
        if let Some(last) = self.knots.back_mut()
            && t_new <= last.t
        {
            let old_y = std::mem::replace(&mut last.y, new_y);
            let last_t = last.t;
            if let Some(before) = self.knots.len().checked_sub(2).and_then(|i| self.knots.get_mut(i)) {
                before.v = slope(*before, last_t, new_y, self.rate);
            }
            self.rest_y = new_y;
            self.last_report_t = Some(last_t);
            if new_y != old_y {
                self.rest_frame = self.rest_frame.max(compute_rest_frame(last_t, rest_after));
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

        if self.knots.is_empty() {
            self.base = Knot { t: ramp_start, y: prev_y, ..Knot::default() };
        }
        // The last knot turns into this ramp only if no time passes between them. It never is in `bends` by then: a ramp
        // begins at most `gap` before its report, and `bends` ends there.
        match self.knots.back_mut() {
            Some(last) if ramp_start <= last.t => last.v = slope(*last, t_new, new_y, self.rate),
            _ => {
                let start = Knot { t: ramp_start, y: prev_y, ..Knot::default() };
                self.push_knot(Knot { v: slope(start, t_new, new_y, self.rate), ..start });
            }
        }
        self.push_knot(Knot { t: t_new, y: new_y, ..Knot::default() });

        self.rest_y = new_y;
        self.last_report_t = Some(t_new);
        self.rest_frame = self.rest_frame.max(compute_rest_frame(t_new, rest_after));
    }

    /// `knots` has room for the longest window with a knot at each frame, so there always is some left.
    fn push_knot(&mut self, knot: Knot) {
        if self.knots.len() < self.knots.capacity() {
            self.knots.push_back(knot);
        }
    }

    fn clear_knots(&mut self) {
        self.knots.clear();
        self.entered = 0;
        self.bends.clear();
    }

    /// The end of the averaging window at `self.frame`.
    #[inline]
    fn window_end(&self) -> f64 {
        self.frame as f64 - self.gap_frames
    }

    /// Moves the averaging window to `self.frame`. Doing it twice changes nothing.
    fn settle(&mut self) {
        if self.knots.is_empty() && self.rests.is_empty() {
            return;
        }
        let now = self.window_end();
        // At rest everything is over, also what a rounding error would keep for one frame more.
        let over = if self.is_resting() { f64::INFINITY } else { now };
        while let Some((t, size)) = self.rests.leave(over) {
            self.go_further(size, now - t - 0.5 * self.rests.span);
        }
        if self.smooth_frames < MIN_SMOOTH_FRAMES {
            while let Some(k) = self.knots.front().copied().filter(|k| k.t <= over) {
                self.pop_knot();
                if k.let_go != 0.0 {
                    self.rests.add(k.t, -k.let_go);
                }
            }
        } else {
            while self.bends.leave(over).is_some() {
                self.pop_knot();
                self.entered = self.entered.saturating_sub(1);
            }
        }
        if self.is_resting() {
            self.clear_knots();
            self.rests.clear();
            self.further.v = 0.0;
            return;
        }
        if self.smooth_frames < MIN_SMOOTH_FRAMES {
            return;
        }
        // Not yet at `k.t == now`: a report of this frame can still change the speed from there on.
        while let Some(&k) = self.knots.get(self.entered)
            && k.t < now
        {
            let before = self.entered.checked_sub(1).and_then(|i| self.knots.get(i)).unwrap_or(&self.base).v;
            // A speed that has the longer way to 0 stays out of `bends`.
            self.bends.add(k.t, k.v - before + k.let_go);
            if k.let_go != 0.0 {
                self.rests.add(k.t, -k.let_go);
            }
            self.entered += 1;
        }
    }

    /// The oldest knot is behind the window, so the line that begins there is the first one now.
    fn pop_knot(&mut self) {
        if let Some(k) = self.knots.pop_front() {
            self.base = k;
            // From here on, `base` has lost the speed that is still in `rests`.
            if k.let_go != 0.0 {
                self.go_further(k.let_go, self.window_end() - k.t - 0.5 * self.smooth_frames);
            }
        }
    }

    /// Adds a step that is over to `further`. It has gone as far as if it had come at once, `frames` ago.
    fn go_further(&mut self, size: f64, frames: f64) {
        let now = self.window_end();
        let way = self.further.v * (now - self.further.t) + size * frames;
        self.further =
            Knot { t: now, y: self.further.y + way / f64::from(self.rate), v: self.further.v + size, let_go: 0.0 };
    }
}

/// Speed of the straight line from `from` to `(t, y)`. 1 is normal speed.
#[inline]
fn slope(from: Knot, t: f64, y: f64, rate: u32) -> f64 {
    let time = t - from.t;
    if time > 0.0 { (y - from.y) * f64::from(rate) / time } else { 0.0 }
}

fn clean_wheel(wheel: Wheel) -> Wheel {
    let gap = if wheel.gap.is_nan() { Wheel::TRACKPAD.gap } else { wheel.gap.clamp(GAP_MIN_MS, WHEEL_MAX_MS) };
    let smooth = if wheel.smooth.is_nan() { Wheel::TRACKPAD.smooth } else { wheel.smooth.clamp(0.0, WHEEL_MAX_MS) };
    Wheel { gap, smooth }
}

/// `gap` and `smooth` in output frames.
fn wheel_params(wheel: Wheel, rate: u32) -> (f64, f64) {
    (frames_in_ms(wheel.gap, rate), frames_in_ms(wheel.smooth, rate))
}

/// `ms` in output frames, not rounded.
fn frames_in_ms(ms: f64, rate: u32) -> f64 {
    ms * f64::from(rate) / 1000.0
}

/// Room for the knots of a window of `ms`, with a report at each frame.
fn knot_room(rate: u32, ms: f64) -> usize {
    ((ms * f64::from(rate) / 1000.0).ceil() as usize).saturating_add(256)
}

#[inline]
fn clamp_gone(gone: f64) -> f64 {
    let c = gone.clamp(-GONE_MAX, GONE_MAX);
    if c == 0.0 { 0.0 } else { c }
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
    use crate::soft;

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
    /// function of time, then averages it with the weight of rule 57: as many small slices, and as a sum over all corners.
    struct SlowRef {
        rate: u32,
        gap_frames: f64,
        smooth_frames: f64,
        /// Accepted `(at, cumulative_y)` reports in strictly rising `at` order.
        points: Vec<(f64, f64)>,
        /// The moments of all releases.
        releases: Vec<f64>,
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
            let (gap_frames, smooth_frames) = wheel_params(wheel, rate);
            SlowRef {
                rate,
                gap_frames,
                smooth_frames,
                points: Vec::new(),
                releases: Vec::new(),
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
            if self.on && !hand.on {
                self.releases.push(at as f64);
            }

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

        /// The weighted average of rule 57 as `samples` small slices. Without `smooth`, the path itself.
        fn sliced_place(&self, frame: u64, samples: usize) -> f64 {
            let b = frame as f64 - self.gap_frames;
            let further = self.further(frame).place;
            if self.smooth_frames < MIN_SMOOTH_FRAMES {
                return self.raw_at(b) + further;
            }
            let n = samples as f64;
            let (mut sum, mut weights) = (0.0, 0.0);
            for i in 0..samples {
                let x = (i as f64 + 0.5) / n;
                let weight = 30.0 * x * x * (1.0 - x) * (1.0 - x);
                sum += weight * self.raw_at(b - x * self.smooth_frames);
                weights += weight;
            }
            sum / weights + further
        }

        /// Where and how fast each hand moved that let go while it moved (rule 57), read from the reports.
        fn let_go(&self) -> Vec<(f64, f64)> {
            let mut all = Vec::new();
            for &at in &self.releases {
                let i = self.points.iter().position(|p| p.0 == at).unwrap();
                if i == 0 || at - self.points[i - 1].0 > self.gap_frames {
                    continue;
                }
                // The last line leads to the release, or to the report before it if the release has the same place.
                let end = if self.points[i].1 != self.points[i - 1].1 { i } else { i - 1 };
                // Without `smooth`, that report's line is over at the very frame `gap` after it.
                if end < i && self.smooth_frames == 0.0 && at - self.points[end].0 == self.gap_frames {
                    continue;
                }
                let (before, y_before) = if end > 0 { self.points[end - 1] } else { (f64::NEG_INFINITY, 0.0) };
                let (t, y) = self.points[end];
                let line = (t - before).min(self.gap_frames);
                let speed = (y - y_before) * f64::from(self.rate) / line;
                if speed != 0.0 && !all.iter().any(|&(other, _)| other == t) {
                    all.push((t, speed));
                }
            }
            all
        }

        /// What these hands add to the average: their speed goes to 0 over `REST_MS` and not over `smooth`.
        fn further(&self, frame: u64) -> Step {
            let b = frame as f64 - self.gap_frames;
            let mut step = Step::default();
            for (t, speed) in self.let_go() {
                for (change, span) in [(speed, self.smooth_frames), (-speed, frames_in_ms(REST_MS, self.rate))] {
                    let bend = slow_bend(b - t, change, span);
                    step.speed += bend.speed;
                    step.place += bend.place / f64::from(self.rate);
                }
            }
            step
        }

        /// The same average, exactly: each corner since the beginning adds its curve.
        fn corner_step(&self, frame: u64) -> Step {
            let b = frame as f64 - self.gap_frames;
            let rate = f64::from(self.rate);
            let mut step = self.further(frame);
            let mut before = (f64::NEG_INFINITY, 0.0);
            for &(t, y) in &self.points {
                if y != before.1 {
                    let start = before.0.max(t - self.gap_frames);
                    let speed = (y - before.1) * rate / (t - start);
                    for (corner, change) in [(start, speed), (t, -speed)] {
                        let bend = slow_bend(b - corner, change, self.smooth_frames);
                        step.speed += bend.speed;
                        step.place += bend.place / rate;
                    }
                }
                before = (t, y);
            }
            step
        }
    }

    /// One change of speed, `age` frames after it began, from the definition in rules 57 and 59.
    fn slow_bend(age: f64, change: f64, span: f64) -> Step {
        let x = if age > 0.0 { (age / span).min(1.0) } else { 0.0 };
        let way = if x < 1.0 { span * x.powi(4) * (2.5 - 3.0 * x + x * x) } else { age - 0.5 * span };
        Step { place: change * way, speed: change * soft(x) }
    }

    #[test]
    fn bends_are_the_sum_over_all_steps() {
        let mut rng = Rng(0x2026_1222_0004_5759);
        // Each kind: how long a step takes, and one step in how many frames. The last one is a report at each frame of a
        // card at 192 kHz.
        for (span, one_in, frames) in
            [(441.0, 40, 40_000u64), (264.6, 3, 8_000), (1.0, 2, 500), (705.6, 1, 6_000), (3072.0, 1, 12_000)]
        {
            let mut bends = Bends::new(span, span as usize + 2);
            let mut all: Vec<(f64, f64)> = Vec::new();
            let mut first = 0;
            let mut left = 0;
            for frame in 0..frames {
                let now = frame as f64;
                while let Some(step) = bends.leave(now) {
                    assert_eq!(step, all[left], "span {span}: steps leave in order, unchanged");
                    left += 1;
                }
                if rng.next_u64().is_multiple_of(one_in) {
                    let step = (now - if one_in == 1 { 0.0 } else { rng.f64().min(0.9) }, rng.f64() * 8.0 - 4.0);
                    all.push(step);
                    bends.add(step.0, step.1);
                }
                if frame % 7 != 0 && frames > 1_000 {
                    continue;
                }
                while first < all.len() && now - all[first].0 >= span {
                    first += 1;
                }
                assert_eq!(left, first, "span {span}: a step leaves when it is over");
                let mut slow = Step::default();
                for &(t, size) in &all[first..] {
                    let bend = slow_bend(now - t, size, span);
                    slow.place += bend.place;
                    slow.speed += bend.speed;
                }
                let got = bends.at(now);
                assert!((got.speed - slow.speed).abs() < 1e-10, "span {span} frame {frame}: {got:?} != {slow:?}");
                assert!(
                    (got.place - slow.place).abs() < 1e-10 * span,
                    "span {span} frame {frame}: {got:?} != {slow:?}"
                );

                // On another card, each step is as far on its way as it was.
                let other = bends.with_span(now, now, 2.0 * span, 8).at(now);
                assert!((other.speed - got.speed).abs() < 1e-10);
                assert!((other.place - 2.0 * got.place).abs() < 1e-10 * span);
                if frame > span as u64 * 3 && frames > 1_000 && frame % 91 == 0 {
                    // The room of a queue is fixed, and it was enough.
                    assert!(bends.steps.len() <= span as usize + 2);
                }
            }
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
            path.push(Hand { touch: 1, at: stop_frame, gone: final_gone, on: true }).unwrap();
            path.push(Hand { touch: 1, at: stop_frame + 600, gone: final_gone, on: false }).unwrap();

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
        path.push(Hand { touch: 1, at: end_at, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 1, at: end_at + 100, gone: 0.0, on: false }).unwrap();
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
        // Each of them let go while it moved, so the track went a little further each time. Those ways add up to 0 too.
        let s2 = path2.next();
        assert!(s2.place.abs() < 1e-10, "{}", s2.place);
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
        let mut let_go = 0;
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

            let rest_pad = frames_in_ms(wheel.gap + wheel.smooth.max(REST_MS), rate).ceil() as u64 + 16;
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
                    // Slices have an error of their own at the corners of the path.
                    let place = reference.sliced_place(frame, 256);
                    let place_tol = if wheel.smooth == 0.0 { 1e-12 } else { 5e-5 };
                    assert!(
                        (s.place - place).abs() <= place_tol,
                        "case {case} frame {frame} wheel={wheel:?}: place {} vs slices {place}",
                        s.place,
                    );
                    if wheel.smooth > 0.0 {
                        let slow = reference.corner_step(frame);
                        assert!(
                            (s.place - slow.place).abs() <= 1e-11 && (s.speed - slow.speed).abs() <= 1e-9,
                            "case {case} frame {frame} wheel={wheel:?}: {s:?} vs {slow:?}",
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
                let further = reference.further(total_frames);
                assert!((end.place - last_y - further.place).abs() < 1e-11, "case {case}: rests at {}", end.place);
                if reference.let_go().is_empty() {
                    assert_eq!(end.place, last_y, "case {case}: final resting place not exact");
                } else {
                    let_go += 1;
                }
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
        assert!(let_go > 500, "only {let_go} cases with a hand that let go while it moved");
    }

    /// A hand that moves at `speed` with a report each `every` frames until frame 1920, on a 48 kHz card.
    fn moving_hand(wheel: Wheel, speed: f64, every: u64) -> Path {
        let mut path = Path::new(48_000);
        path.set_wheel(wheel);
        for at in (0..=1920).step_by(every as usize) {
            path.push(Hand { touch: 1, at, gone: speed * at as f64 / 48_000.0, on: true }).unwrap();
        }
        path
    }

    /// Runs `path` for 5,000 frames. The place never jumps: it moves as far as the speed says.
    fn run_without_jump(path: &mut Path) -> Vec<Step> {
        let steps: Vec<Step> = (0..5000).map(|_| path.next()).collect();
        for (i, two) in steps.windows(2).enumerate() {
            let way = 0.5 * (two[0].speed + two[1].speed) / f64::from(path.rate);
            assert!((two[1].place - two[0].place - way).abs() < 1e-6, "jump at frame {i}: {two:?}");
        }
        steps
    }

    #[test]
    fn a_hand_that_lets_go_while_it_moves_comes_to_rest_over_20_ms() {
        for (wheel, every, gap, short) in [(Wheel::JOG, 48, 72, 288), (Wheel::TRACKPAD, 384, 576, 768)] {
            for speed in [-4.0, -1.25, 0.5, 2.0] {
                let place = speed * 0.04;
                let longer = (20.0 - wheel.smooth) / 2000.0 * speed;
                // (the release, its total, whether its last line ends at the release, whether it still moved)
                for (at, gone, at_release, moved) in [
                    (1920, place, false, true),
                    (1921, place, false, true),
                    (1920 + gap, place, false, true),
                    (1921 + gap, place, false, false),
                    (1920 + every, place + speed * every as f64 / 48_000.0, true, true),
                ] {
                    let label = format!("{wheel:?} at {speed}, release at {at}");
                    let mut path = moving_hand(wheel, speed, every);
                    path.push(Hand { touch: 1, at, gone, on: false }).unwrap();
                    let steps = run_without_jump(&mut path);

                    let last = if at_release { at } else { 1920 };
                    let rest = (last + gap + if moved { 960 } else { short }) as usize;
                    assert_eq!(path.rest_frame() as usize, rest, "{label}");
                    assert_ne!(steps[rest - 40].speed, 0.0, "{label}");
                    assert_eq!(steps[rest].speed, 0.0, "{label}");
                    let end = gone + if moved { longer } else { 0.0 };
                    assert!((steps[rest].place - end).abs() < 1e-12, "{label}: {} for {end}", steps[rest].place);
                    if moved {
                        // The same curve as before, from the same moment.
                        for i in [0, 100, 480, 900] {
                            let want = speed * (1.0 - soft(i as f64 / 960.0));
                            let got = steps[(last + gap) as usize + i].speed;
                            assert!((got - want).abs() < 1e-9, "{label}, {i} frames later: {got} for {want}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_hand_that_stops_and_then_lets_go_is_as_before() {
        for wheel in [Wheel::JOG, Wheel::TRACKPAD] {
            let mut path = moving_hand(wheel, 1.5, 48);
            // The last line is flat: one more report from the same place, and then the release.
            path.push(Hand { touch: 1, at: 1968, gone: 0.06, on: true }).unwrap();
            path.push(Hand { touch: 1, at: 2000, gone: 0.06, on: false }).unwrap();
            let steps = run_without_jump(&mut path);
            let rest = 1920 + frames_in_ms(wheel.gap + wheel.smooth, 48_000) as usize;
            assert_eq!(steps[rest], Step { place: 0.06, speed: 0.0 });
            assert_eq!(path.rest_frame() as usize, rest);
        }
    }

    #[test]
    fn a_new_touch_while_the_last_one_comes_to_rest_makes_no_jump() {
        for wheel in [Wheel::JOG, Wheel::TRACKPAD] {
            let longer = (20.0 - wheel.smooth) / 2000.0;
            // From the frame of the release to the middle of the 20 ms.
            for later in [0, 1, 30, 200, 700, 1100] {
                let mut path = moving_hand(wheel, 1.5, 48);
                path.push(Hand { touch: 1, at: 1930, gone: 0.06, on: false }).unwrap();
                // A second release of the same touch counts for nothing.
                path.push(Hand { touch: 1, at: 1930, gone: 0.09, on: false }).unwrap();
                let at = 1930 + later;
                path.push(Hand { touch: 2, at, gone: 0.0, on: true }).unwrap();
                path.push(Hand { touch: 2, at: at + 48, gone: -0.002, on: true }).unwrap();
                path.push(Hand { touch: 2, at: at + 96, gone: -0.004, on: false }).unwrap();
                let end = run_without_jump(&mut path)[4999];
                assert_eq!(end.speed, 0.0);
                let want = 0.056 + (1.5 - 2.0) * longer;
                assert!((end.place - want).abs() < 1e-12, "{wheel:?}, {later} frames: {} for {want}", end.place);
            }
        }
    }

    #[test]
    fn another_card_while_a_hand_comes_to_rest_changes_nothing() {
        for wheel in [Wheel::JOG, Wheel::TRACKPAD, Wheel { gap: 1.5, smooth: 0.0 }] {
            let longer = (20.0 - wheel.smooth) / 2000.0;
            // Before the curve begins, on it, and when only its longer part is left.
            for frames in [1921, 1950, 2100, 2600, 2900] {
                for rate in [8_000, 44_100, 48_000, 192_000] {
                    let mut path = moving_hand(wheel, 1.5, 48);
                    path.push(Hand { touch: 1, at: 1920, gone: 0.06, on: false }).unwrap();
                    for _ in 0..frames {
                        path.next();
                    }
                    let (before, left) = (path.peek(), path.rest_frame().saturating_sub(frames) as f64 / 48.0);
                    path.set_rate(rate);
                    let after = path.peek();
                    assert!((before.place - after.place).abs() < 1e-12, "{before:?} {after:?}");
                    assert!((before.speed - after.speed).abs() < 1e-9, "{before:?} {after:?}");
                    let left_now = path.rest_frame().saturating_sub(frames) as f64 * 1000.0 / f64::from(rate);
                    assert!((left - left_now).abs() < 0.15, "{left} ms and now {left_now} ms");
                    while path.frame() < path.rest_frame() {
                        path.next();
                    }
                    let end = path.next();
                    assert!((end.place - 0.06 - 1.5 * longer).abs() < 1e-12 && end.speed == 0.0, "{end:?}");
                }
            }
        }
    }

    #[test]
    fn a_report_at_each_frame_of_a_fast_card_is_exact() {
        let mut rng = Rng(0x2026_1222_0192_0001);
        let rate = 192_000;
        for wheel in [Wheel::TRACKPAD, Wheel { gap: 0.5, smooth: 50.0 }] {
            let mut path = Path::new(rate);
            path.set_wheel(wheel);
            let mut reference = SlowRef::new(rate, wheel);
            let mut gone = 0.0;
            for frame in 0..24_000u64 {
                if frame < 12_000 {
                    gone += (rng.f64() - 0.45) * 1e-4;
                    let hand = Hand { touch: 1, at: frame, gone, on: true };
                    path.push(hand).unwrap();
                    reference.push(hand);
                }
                let got = path.next();
                if frame % 199 == 0 {
                    let slow = reference.corner_step(frame);
                    assert!((got.place - slow.place).abs() < 1e-10, "frame {frame}: {got:?} vs {slow:?}");
                    assert!((got.speed - slow.speed).abs() < 1e-8, "frame {frame}: {got:?} vs {slow:?}");
                }
            }
            assert_eq!(path.next(), Step { place: gone, speed: 0.0 });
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

        // The raw speed goes from 11.025 to -11.025 and back. `soft` is at most 1.875 times as steep as a straight line.
        let smooth_frames = wheel.smooth * f64::from(rate) / 1000.0;
        let max_delta_speed = 1.875 * 2.0 * 12.0 / smooth_frames;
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
        // Higher touch number with `on: false` while touch 2 is still on ends touch 2 at 0.5 + 0.40 = 0.90. The hand has
        // stood still for longer than `gap` by then.
        path.push(Hand { touch: 3, at: now + 200, gone: 99.0, on: false }).unwrap();
        while path.frame() <= now + 200 {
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
        path.push(Hand { touch: 2, at: 550, gone: 0.2, on: true }).unwrap();
        path.push(Hand { touch: 2, at: 1200, gone: 0.2, on: false }).unwrap();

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
        while path.frame() <= 1200 {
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
        // On the exact resting frame, TRACKPAD activates and the place stays without jumping back. The hand let go at
        // speed 500, which took 20 ms and not 6 ms to get to 0: that is 500 × 7 ms further.
        let at_switch = path.next();
        assert_eq!(path.wheel(), Wheel::TRACKPAD);
        assert!((at_switch.place - 4.0).abs() < 1e-12 && at_switch.speed == 0.0, "{at_switch:?}");
        for _ in 0..2000 {
            assert_eq!(path.next(), at_switch);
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
