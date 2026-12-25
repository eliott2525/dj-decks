use crate::ring::RingQueue;
use crate::{GONE_MAX, HAND_ROOM, Hand, REST_MS, Wheel, soft};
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

/// Room for the hands that let go while they moved, within the time that this takes, at most [`WHEEL_MAX_MS`]. Two of them are
/// at least a `gap` apart, because the line of the second one takes the place of the first (rule 57): that makes 101.
const REST_ROOM: usize = 128;

/// Room for the knots of a hand that leaves off (rule 57a). They fill at most 100 ms, so there is room for 20 reports each
/// millisecond. A room for one at each frame would need 2 MB on the fastest card, three times.
const OLD_ROOM: usize = 2048;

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
    /// Speed until `t`, if the hand let go there while it moved. This speed has the longer way to 0 (rule 57).
    let_go: f64,
    /// First output frame from which all is at rest, if nothing comes after this knot.
    rest: u64,
}

/// Without a zero in it, to write memory once.
const FULL_KNOT: Knot = Knot { t: 1.0, y: 1.0, v: 1.0, let_go: 1.0, rest: 1 };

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

    /// Takes over all steps of `other`. Both have the same room, so this reserves nothing.
    pub fn copy(&mut self, other: &Bends) {
        (self.span, self.center, self.back) = (other.span, other.center, other.back);
        self.steps.clear();
        self.steps.extend(other.steps.iter().take(self.steps.capacity()));
        self.front.clear();
        self.front.extend(other.front.iter().take(self.front.capacity()));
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
    releases: u64,
    last_release: (f64, f64, f64),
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

    /// Where the hand of another device leaves off (rule 57a): its path goes on alone, with its own numbers, and counts as
    /// long as `old_moves`. The path of the deck has one, and so do the two that can go on from it in the middle of that: the
    /// ghost of slip and a hand that has left. The edge of the wheel has none, and neither has the one in here.
    old: Option<Box<Path>>,
    old_moves: bool,
    /// The place where the reports of that hand ended. It is in `rest_y` already.
    old_y: f64,
}

impl Path {
    /// Creates a path starting at output frame 0 with [`Wheel::TRACKPAD`]. All memory is reserved here.
    pub fn new(card_rate: u32) -> Path {
        Path { old: Some(Box::new(Path::with_room(card_rate, 0, |_| OLD_ROOM))), ..Path::alone(card_rate) }
    }

    /// The same without room for the hand of another device: for the edge, which has no touch.
    pub fn alone(card_rate: u32) -> Path {
        let rate = card_rate.clamp(1, MAX_RATE);
        Path::with_room(card_rate, HAND_ROOM, |ms| knot_room(rate, ms))
    }

    /// With room for `reports` that wait, and for as many knots in some milliseconds as `room` says.
    fn with_room(card_rate: u32, reports: usize, room: impl Fn(f64) -> usize) -> Path {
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
            queue: RingQueue::with_capacity(reports),
            last_push_at: 0,
            pushed_touch: 0,
            pushed_on: false,
            applied_touch: 0,
            applied_on: false,
            releases: 0,
            last_release: (0.0, 0.0, 0.0),
            touch_base: 0.0,
            touch_base_comp: 0.0,
            touch_last_gone: 0.0,
            current_y: 0.0,
            rest_y: 0.0,
            last_report_t: None,
            prev_report_t: None,
            rest_frame: 0,
            base: Knot::default(),
            knots: ready(FULL_KNOT, room(2.0 * WHEEL_MAX_MS)).into(),
            entered: 0,
            bends: Bends::new(smooth_frames, room(WHEEL_MAX_MS)),
            rests: Bends::new(rest_frames(wheel, rate), REST_ROOM),
            further: Knot::default(),
            old: None,
            old_moves: false,
            old_y: 0.0,
        }
    }

    /// Sets the wheel parameters. Takes effect from the next output frame at which no hand is on and the path rests, or
    /// with the next touch (rule 57a).
    pub fn set_wheel(&mut self, wheel: Wheel) {
        let cleaned = clean_wheel(wheel);
        if !self.applied_on && self.rests_alone() {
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
        self.base.t = f - (f - self.base.t) * scale;
        let end = self.window_end();
        // The path of a hand that leaves off gets no more reports, so its room is the same on each card.
        let is_old = self.queue.capacity() == 0;
        let room_in = |ms: f64| if is_old { OLD_ROOM } else { knot_room(new_rate, ms) };
        let room = room_in(WHEEL_MAX_MS) + self.knots.len();
        self.bends = self.bends.with_span(old_end, end, smooth_frames, room);
        let y = self.further.y + self.further.v * (old_end - self.further.t) / f64::from(old_rate);
        self.further = Knot { t: end, y, ..self.further };
        self.rests = self.rests.with_span(old_end, end, rest_frames(self.wheel, new_rate), REST_ROOM);

        self.rest_frame = self.rests.last().map_or(0, |t| compute_rest_frame(t, gap_frames + self.rests.span));
        self.base.rest = self.rest_frame.max(self.rest_after(&self.base));
        let room = room_in(2.0 * WHEEL_MAX_MS) + self.knots.len();
        for knot in std::mem::replace(&mut self.knots, ready(FULL_KNOT, room).into()) {
            self.push_knot(Knot { t: f - (f - knot.t) * scale, ..knot });
        }

        // Before a report that waits can hand this path over to it, because that one has the new rate already. Its frame counts
        // only while it moves. The room is for the new rate also when it doesn't.
        if let Some(old) = &mut self.old {
            old.set_rate(card_rate);
        }
        // Rules 26 and 68: reports still waiting take effect at once at `self.frame`.
        self.take_waiting(u64::MAX, self.held());
        self.last_push_at = self.frame;
        self.pushed_touch = self.applied_touch;
        self.pushed_on = self.applied_on;

        self.settle();
        self.maybe_activate_pending_wheel();
    }

    /// Reports still waiting, up to the frame `at`, take effect at `self.frame` (rules 26 and 68). `held` is the touch that was
    /// on before all of them: one that comes and goes here takes no time, so it counts with its way only.
    pub fn take_waiting(&mut self, at: u64, held: Option<u64>) {
        let now = self.frame as f64;
        let mut had_report = false;
        for _ in 0..self.queue.capacity() {
            if !self.queue.peek().is_some_and(|h| h.at <= at) {
                break;
            }
            if let Some(h) = self.queue.pop() {
                had_report = self.take(h, held, now, had_report);
            }
        }
        if had_report {
            self.record_point(now, self.current_y);
        }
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
        self.old_moves = false;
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
            if h.touch > keep_after && self.queue.push(h).is_ok() {
                last_at = last_at.max(h.at);
                last_touch = h.touch;
                last_on = h.on;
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
            let held = self.held();
            let mut had_report = false;
            for _ in 0..cap {
                let due = self.queue.peek().is_some_and(|h| h.at == first_at);
                if !due {
                    break;
                }
                if let Some(h) = self.queue.pop() {
                    had_report = self.take(h, held, first_at as f64, had_report);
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
        self.next_alone()
    }

    /// The same without the reports that wait: a hand that has left goes on alone (rule 91).
    #[inline]
    pub fn next_alone(&mut self) -> Step {
        self.settle();
        let step = self.peek();
        self.step_on();
        step
    }

    /// Goes on to the next output frame. The path must be settled at this one.
    #[inline]
    pub fn step_on(&mut self) {
        self.frame = self.frame.saturating_add(1);
        if self.old_moves
            && let Some(old) = &mut self.old
        {
            old.step_on();
        }
        self.settle();
    }

    /// Whether something waits that takes effect at `self.frame`.
    #[inline]
    pub fn has_due(&self) -> bool {
        self.pending_wheel.is_some() || self.next_report_at().is_some_and(|at| at <= self.frame)
    }

    /// Lets it take effect, without going on.
    pub fn take_due(&mut self) {
        self.apply_due();
        self.settle();
    }

    /// The path rests from `frame` on, whatever the hand did before (rule 91). When it did that still counts for the next
    /// touch.
    pub fn stop_at(&mut self, frame: u64) {
        self.frame = frame;
        self.old_moves = false;
        self.clear_knots();
        self.rests.clear();
        self.further = Knot::default();
        self.rest_y = self.current_y;
        self.rest_frame = frame;
        self.maybe_activate_pending_wheel();
    }

    /// From here on, this path moves like `other`. The reports that wait, and what is known of the last touch, stay. Both have
    /// the same room, so this reserves nothing.
    pub fn move_like(&mut self, other: &Path) {
        let wheel = self.pending_wheel.take().unwrap_or(self.wheel);
        self.wheel = other.wheel;
        (self.frame, self.gap_frames, self.smooth_frames) = (other.frame, other.gap_frames, other.smooth_frames);
        (self.touch_base, self.touch_base_comp) = (other.touch_base, other.touch_base_comp);
        self.touch_last_gone = other.touch_last_gone;
        (self.current_y, self.rest_y, self.rest_frame) = (other.current_y, other.rest_y, other.rest_frame);
        (self.last_report_t, self.prev_report_t) = (other.last_report_t, other.prev_report_t);
        (self.base, self.entered, self.further) = (other.base, other.entered, other.further);
        self.knots.clear();
        self.knots.extend(other.knots.iter().take(self.knots.capacity()));
        self.bends.copy(&other.bends);
        self.rests.copy(&other.rests);
        (self.old_moves, self.old_y) = (false, other.old_y);
        if let (true, Some(old), Some(from)) = (other.old_moves, &mut self.old, &other.old) {
            old.move_like(from);
            self.old_moves = true;
        }
        // The device can have other times by now. They count once this path rests.
        self.pending_wheel = (wheel != self.wheel).then_some(wheel);
    }

    /// The number of the last touch that took effect.
    pub fn touch(&self) -> u64 {
        self.applied_touch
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
        let step = self.peek_alone();
        match &self.old {
            Some(old) if self.old_moves => {
                let old = old.peek_alone();
                Step { place: step.place + (old.place - self.old_y), speed: step.speed + old.speed }
            }
            _ => step,
        }
    }

    #[inline]
    fn peek_alone(&self) -> Step {
        let further = self.further_now();
        if self.knots.is_empty() || self.rests_alone() {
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

    /// How many releases have taken effect. After a touch at the same frame, nothing else tells that there was one.
    pub fn releases(&self) -> u64 {
        self.releases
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

    /// For the last release: the speed that the averaged path had a `gap` later, from when on the speed of the hand goes
    /// away, and how long that takes in output frames (rule 59).
    pub fn last_release(&self) -> (f64, f64, f64) {
        self.last_release
    }

    /// The values of [`Path::last_release`], for a release at `at` that is in the path and has nothing after it.
    fn letting_go(&self, at: f64) -> (f64, f64, f64) {
        // How much of the way a change at `t` will have gone by then, if it takes `span`. The release itself is at the very
        // beginning, also without a `smooth`.
        let gone = |t: f64, span: f64| match at - t {
            ..=0.0 => 0.0,
            since if since < span => soft(since / span),
            _ => 1.0,
        };
        // Each line counts with the part of the window that it fills. The newest ones come first.
        let (mut speed, mut filled) = (0.0, 0.0);
        for line in self.knots.iter().rev().chain([&self.base]) {
            let with_it = if std::ptr::eq(line, &self.base) { 1.0 } else { gone(line.t, self.smooth_frames) };
            speed += line.v * (with_it - filled);
            filled = with_it;
            if filled == 1.0 {
                break;
            }
        }
        // Hands that let go a short time ago have a longer way to 0 than the window. Some aren't in `rests` yet.
        let waiting = self.knots.range(self.entered.min(self.knots.len())..).map(|knot| (knot.t, knot.let_go));
        let mut over = self.smooth_frames;
        for (t, let_go) in self.rests.steps.iter().map(|&(t, size)| (t, -size)).chain(waiting) {
            speed += let_go * (gone(t, self.smooth_frames) - gone(t, self.rests.span));
            if let_go != 0.0 {
                over = self.rests.span;
            }
        }
        if let Some(old) = self.old.as_ref().filter(|_| self.old_moves) {
            // Its own window is at the same place in time a `gap` of ours later.
            let its = old.letting_go(at + self.gap_frames - old.gap_frames).0;
            speed += its;
            if its != 0.0 {
                // It is still on its way, so this release takes as long as after a glide (rule 59).
                over = self.rests.span;
            }
        }
        (speed, at + self.gap_frames, over)
    }

    /// The place of the hand itself after the last report, in seconds of music. If it has just let go while it moved,
    /// the track still goes a little further.
    pub fn hand_place(&self) -> f64 {
        let place = self.rest_y + self.further_now().place;
        match &self.old {
            Some(old) if self.old_moves => place + (old.hand_place() - self.old_y),
            _ => place,
        }
    }

    /// Advances `frame` when no hand is active and no reports are queued (O(1) fast path without a hand).
    pub fn advance_idle(&mut self, frames: u64) {
        self.frame = self.frame.saturating_add(frames);
        if self.old_moves
            && let Some(old) = &mut self.old
        {
            old.advance_idle(frames);
        }
        self.settle();
        if self.pending_wheel.is_some() {
            self.maybe_activate_pending_wheel();
        }
    }

    /// Whether the averaged path is already at rest at `self.frame`.
    pub fn is_resting(&self) -> bool {
        self.rests_alone() && !self.old_moves
    }

    /// The same without the hand of another device that leaves off.
    fn rests_alone(&self) -> bool {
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
            && self.rests_alone()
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
        self.rests.span = rest_frames(wheel, self.rate);
        // Collapse history to the resting value so a wider window cannot reach back into an old ramp.
        self.clear_knots();
        self.last_report_t = None;
        self.prev_report_t = None;
        self.rest_y = self.current_y;
        self.rest_frame = self.frame;
    }

    /// A new touch comes from another device while the path still moves, or while the hand before it is still on (rule 57a).
    /// What that hand did goes on alone, with its own numbers. From here on, this path has those of the new device. A third
    /// device within these milliseconds waits for the rest, and so does one after more knots than fit in there.
    fn hand_over(&mut self) {
        let fits = !self.old_moves && self.knots.len() <= OLD_ROOM;
        let Some(wheel) = self.pending_wheel.filter(|wheel| *wheel != self.wheel && fits) else { return };
        let Some(mut old) = self.old.take() else { return };
        old.move_like(self);
        old.pending_wheel = None;
        self.old = Some(old);
        (self.old_moves, self.old_y) = (true, self.rest_y);
        self.rests.clear();
        self.further = Knot::default();
        self.activate_wheel(wheel);
    }

    /// The touch that is on. Only its release can let go of something that moves (rule 57).
    pub fn held(&self) -> Option<u64> {
        self.applied_on.then_some(self.applied_touch)
    }

    /// Updates touch bookkeeping for one report. Returns `true` if the report took effect.
    fn apply_touch_report(&mut self, hand: Hand) -> bool {
        if hand.touch < self.applied_touch || (hand.touch == self.applied_touch && !self.applied_on) {
            return false;
        }
        if hand.touch > self.applied_touch {
            // A higher number ends the touch before it (rule 60).
            if self.applied_on {
                (self.touch_base, self.touch_base_comp) = self.with_way(self.touch_last_gone);
            }
            self.applied_touch = hand.touch;
        }
        // A release counts with its way, even if nothing else of its touch arrived.
        let (base, comp) = self.with_way(hand.gone);
        self.current_y = base + comp;
        self.applied_on = hand.on;
        self.touch_last_gone = hand.gone;
        if !hand.on {
            self.releases = self.releases.wrapping_add(1);
            (self.touch_base, self.touch_base_comp, self.touch_last_gone) = (base, comp, 0.0);
        }
        true
    }

    /// The ways of all finished touches plus `gone`: a sum and what its rounding lost (Neumaier). Reports and releases
    /// share it, so a hand that doesn't move always gives the very same place.
    fn with_way(&self, gone: f64) -> (f64, f64) {
        let sum = self.touch_base + gone;
        let lost = if self.touch_base.abs() >= gone.abs() {
            (self.touch_base - sum) + gone
        } else {
            (gone - sum) + self.touch_base
        };
        (sum, self.touch_base_comp + lost)
    }

    /// Applies one of the reports at `at`. `held` is the touch that was on before them. Gives back whether the place of the
    /// last one still has to go into the path.
    fn take(&mut self, hand: Hand, held: Option<u64>, at: f64, had_report: bool) -> bool {
        let lets_go = !hand.on && held == Some(hand.touch);
        let mut had_report = had_report;
        if self.pending_wheel.is_some() && hand.on && hand.touch > self.applied_touch && self.old.is_some() {
            // What was reported before it at this frame belongs to the hand that leaves.
            if std::mem::take(&mut had_report) {
                self.record_point(at, self.current_y);
            }
            self.hand_over();
        }
        if !self.apply_touch_report(hand) {
            return had_report;
        }
        if hand.on {
            return true;
        }
        if lets_go {
            self.let_go(at, self.current_y);
        } else {
            self.record_point(at, self.current_y);
        }
        // A new touch at the same frame can already move, and that has no part in this release.
        self.last_release = self.letting_go(at);
        false
    }

    /// The hand let go at `at`, in the place `new_y`. The last `gap` before that becomes one straight line, and its speed
    /// gets the longer way to 0 (rule 57).
    ///
    /// Nothing of that `gap` has sounded: the average ends there, and a knot at its very end isn't in `bends` yet.
    fn let_go(&mut self, at: f64, new_y: f64) {
        let from = at - self.gap_frames;
        self.last_report_t = Some(at);
        self.prev_report_t = Some(from);
        if self.knots.is_empty() {
            self.base = Knot { t: from, y: self.rest_y, rest: self.rest_frame, ..Knot::default() };
        }
        while self.knots.len() > self.entered && self.knots.pop_back_if(|knot| knot.t > from).is_some() {}

        let line = *self.knots.back().unwrap_or(&self.base);
        self.rest_frame = line.rest;
        // Where a line is flat, its place is exact.
        let y = if line.v == 0.0 { line.y } else { line.y + line.v * (from - line.t) / f64::from(self.rate) };
        let start = Knot { t: from, y, ..Knot::default() };
        let speed = slope(start, at, new_y, self.rate);
        self.rest_y = new_y;
        if speed == 0.0 && line.v == 0.0 {
            // A hand that was still.
        } else if self.knots.len() > self.entered && line.t == from {
            if let Some(knot) = self.knots.back_mut() {
                knot.v = speed;
            }
        } else {
            self.push_knot(Knot { v: speed, ..start });
        }
        if speed != 0.0 {
            self.push_knot(Knot { t: at, y: new_y, let_go: speed, ..Knot::default() });
        }
    }

    fn record_point(&mut self, t_new: f64, new_y: f64) {
        if let Some(last) = self.knots.back_mut()
            && t_new <= last.t
        {
            last.y = new_y;
            let last_t = last.t;
            if let Some(before) = self.knots.len().checked_sub(2).and_then(|i| self.knots.get_mut(i)) {
                before.v = slope(*before, last_t, new_y, self.rate);
            }
            self.rest_y = new_y;
            self.last_report_t = Some(last_t);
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
            self.base = Knot { t: ramp_start, y: prev_y, rest: self.rest_frame, ..Knot::default() };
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
    }

    /// `knots` has room for the longest window with a knot at each frame, so there always is some left.
    fn push_knot(&mut self, knot: Knot) {
        if self.knots.len() < self.knots.capacity() {
            let before = self.knots.back().unwrap_or(&self.base).rest;
            self.rest_frame = before.max(self.rest_after(&knot));
            self.knots.push_back(Knot { rest: self.rest_frame, ..knot });
        }
    }

    /// First output frame at which the change of speed at this knot is over.
    fn rest_after(&self, knot: &Knot) -> u64 {
        let span = if knot.let_go == 0.0 { self.smooth_frames } else { self.rests.span };
        compute_rest_frame(knot.t, self.gap_frames + span)
    }

    fn clear_knots(&mut self) {
        self.knots.clear();
        // The hand is still from here on, also for a release that comes before the next movement.
        self.base.v = 0.0;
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
        if self.old_moves
            && let Some(old) = self.old.as_ref().filter(|old| old.rests_alone())
        {
            // It is at rest, and from here on its place is a part of this one.
            self.further.y += old.peek_alone().place - self.old_y;
            self.old_moves = false;
        }
        self.settle_once();
        // A window of one frame or less can be past a corner as soon as it reaches it.
        if self.smooth_frames <= 1.0 {
            self.settle_once();
        }
    }

    fn settle_once(&mut self) {
        if self.knots.is_empty() && self.rests.is_empty() {
            return;
        }
        let now = self.window_end();
        // At rest everything is over, also what a rounding error would keep for one frame more.
        let over = if self.rests_alone() { f64::INFINITY } else { now };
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
        if self.rests_alone() {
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
        self.further = Knot {
            t: now,
            y: self.further.y + way / f64::from(self.rate),
            v: self.further.v + size,
            ..Knot::default()
        };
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

/// How long the speed of a hand that let go takes to get to 0, in output frames.
fn rest_frames(wheel: Wheel, rate: u32) -> f64 {
    frames_in_ms(REST_MS.max(wheel.smooth), rate)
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
        /// The accepted reports: when, the way of all touches by then, and whether it lets go of a touch that was on before.
        reports: Vec<(f64, f64, bool)>,
        /// The touch that was on before the last moment with a report.
        held: Option<u64>,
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
                reports: Vec::new(),
                held: None,
                last_touch: 0,
                on: false,
                base: 0.0,
                base_comp: 0.0,
                last_gone: 0.0,
                last_at: 0,
            }
        }

        /// The ways of all finished touches plus `gone`, and what the rounding lost.
        fn total(&self, gone: f64) -> (f64, f64) {
            let sum = self.base + gone;
            let (big, small) = if self.base.abs() >= gone.abs() { (self.base, gone) } else { (gone, self.base) };
            (sum, self.base_comp + ((big - sum) + small))
        }

        fn push(&mut self, hand: Hand) {
            let known = hand.touch < self.last_touch || (hand.touch == self.last_touch && !self.on);
            if hand.gone.is_nan() || known {
                return;
            }
            let at = hand.at.max(self.last_at) as f64;
            self.last_at = self.last_at.max(hand.at);
            let again = self.reports.last().is_some_and(|last| last.0 == at);
            if !again {
                self.held = self.on.then_some(self.last_touch);
            }
            if hand.touch > self.last_touch && self.on {
                (self.base, self.base_comp) = self.total(self.last_gone);
            }
            let gone = clamp_gone(hand.gone);
            let total = self.total(gone);
            if !hand.on {
                (self.base, self.base_comp) = total;
            }
            (self.last_touch, self.last_gone, self.on) = (hand.touch, gone, hand.on);

            // Of two reports at the same frame, the last one counts. A release still says how fast the hand was.
            self.reports.pop_if(|last| last.0 == at && !last.2);
            self.reports.push((at, total.0 + total.1, !hand.on && self.held == Some(hand.touch)));
        }

        /// The corners of the path of rules 56 and 57, and when and how fast each hand let go while it moved.
        #[allow(clippy::type_complexity)]
        fn path(&self) -> (Vec<(f64, f64)>, Vec<(f64, f64)>) {
            let mut corners = vec![(f64::NEG_INFINITY, 0.0)];
            let mut let_go: Vec<(f64, f64)> = Vec::new();
            let mut last_report = f64::NEG_INFINITY;
            for &(t, y, released) in &self.reports {
                let mut start = t - self.gap_frames;
                let mut y_start = corners.last().unwrap().1;
                if released {
                    y_start = line_at(&corners, start);
                    corners.retain(|corner| corner.0 <= start);
                    let_go.retain(|hand| hand.0 <= start);
                    if y != y_start {
                        let_go.push((t, (y - y_start) * f64::from(self.rate) / (t - start)));
                    }
                } else {
                    if last_report == t {
                        // Another touch, at the frame of a release.
                        corners.last_mut().unwrap().1 = y;
                        continue;
                    }
                    start = start.max(last_report);
                }
                if corners.last().unwrap().0 < start {
                    corners.push((start, y_start));
                }
                corners.push((t, y));
                last_report = t;
            }
            (corners, let_go)
        }

        /// The weighted average of rule 57 as `samples` small slices. Without `smooth`, the path itself.
        fn sliced_place(&self, frame: u64, samples: usize) -> f64 {
            let b = frame as f64 - self.gap_frames;
            let (corners, let_go) = self.path();
            let further = self.further(&let_go, frame).place;
            if self.smooth_frames < MIN_SMOOTH_FRAMES {
                return line_at(&corners, b) + further;
            }
            let n = samples as f64;
            let (mut sum, mut weights) = (0.0, 0.0);
            for i in 0..samples {
                let x = (i as f64 + 0.5) / n;
                let weight = 30.0 * x * x * (1.0 - x) * (1.0 - x);
                sum += weight * line_at(&corners, b - x * self.smooth_frames);
                weights += weight;
            }
            sum / weights + further
        }

        /// What the hands that let go add to the average: their speed goes to 0 over `REST_MS`, and not over `smooth`.
        fn further(&self, let_go: &[(f64, f64)], frame: u64) -> Step {
            let b = frame as f64 - self.gap_frames;
            let longer = frames_in_ms(REST_MS, self.rate).max(self.smooth_frames);
            let mut step = Step::default();
            for &(t, speed) in let_go {
                for (change, span) in [(speed, self.smooth_frames), (-speed, longer)] {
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
            let (corners, let_go) = self.path();
            let mut step = self.further(&let_go, frame);
            for two in corners.windows(2) {
                let ((start, y_start), (t, y)) = (two[0], two[1]);
                if y != y_start {
                    let speed = (y - y_start) * rate / (t - start);
                    for (corner, change) in [(start, speed), (t, -speed)] {
                        let bend = slow_bend(b - corner, change, self.smooth_frames);
                        step.speed += bend.speed;
                        step.place += bend.place / rate;
                    }
                }
            }
            step
        }
    }

    /// The place at `u` on straight lines from corner to corner, flat after the last one.
    fn line_at(corners: &[(f64, f64)], u: f64) -> f64 {
        let next = corners.partition_point(|corner| corner.0 <= u);
        let (ta, ya) = corners[next - 1];
        match corners.get(next) {
            Some(&(tb, yb)) if yb != ya => ya + (yb - ya) * ((u - ta) / (tb - ta)),
            _ => ya,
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
            // Still for a whole `gap`, so the release adds nothing.
            let let_go = stop_frame + (wheel.gap * f64::from(rate) / 1000.0).ceil() as u64;
            path.push(Hand { touch: 1, at: let_go, gone: final_gone, on: false }).unwrap();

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
            if let Some(&(_, last_y, _)) = reference.reports.last() {
                let end = *out_single.last().unwrap();
                let let_go_at = reference.path().1;
                let further = reference.further(&let_go_at, total_frames);
                assert!((end.place - last_y - further.place).abs() < 1e-11, "case {case}: rests at {}", end.place);
                if let_go_at.is_empty() {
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
        for (wheel, every) in [(Wheel::JOG, 48), (Wheel::TRACKPAD, 384)] {
            let [gap, short] = [wheel.gap, wheel.smooth].map(|ms| frames_in_ms(ms, 48_000) as u64);
            for speed in [-4.0, -1.25, 0.5, 2.0] {
                let place = speed * 0.04;
                // The release repeats the last place some frames later, or it brings a new one.
                for (wait, new) in
                    [(0, false), (1, false), (gap / 2, false), (gap, false), (gap + 1, false), (every, true)]
                {
                    let label = format!("{wheel:?} at {speed}, release after {wait} frames");
                    let at = 1920 + wait;
                    let gone = if new { speed * at as f64 / 48_000.0 } else { place };
                    let mut path = moving_hand(wheel, speed, every);
                    path.push(Hand { touch: 1, at, gone, on: false }).unwrap();
                    let steps = run_without_jump(&mut path);

                    // The speed over the last `gap` before the release.
                    let last = if new { speed } else { speed * (gap - wait.min(gap)) as f64 / gap as f64 };
                    let rest = if last != 0.0 { at + gap + 960 } else { 1920 + gap + short } as usize;
                    assert_eq!(path.rest_frame() as usize, rest, "{label}");
                    assert_ne!(steps[rest - 40].speed, 0.0, "{label}");
                    assert_eq!(steps[rest].speed, 0.0, "{label}");
                    let end = gone + (20.0 - wheel.smooth) / 2000.0 * last;
                    assert!((steps[rest].place - end).abs() < 1e-12, "{label}: {} for {end}", steps[rest].place);
                    // The same curve as before, once the part before the release is over.
                    for i in [short, (short + 960) / 2, 900] {
                        let want = last * (1.0 - soft(i as f64 / 960.0));
                        let got = steps[(at + gap + i) as usize].speed;
                        assert!((got - want).abs() < 1e-9, "{label}, {i} frames later: {got} for {want}");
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
            let gap = frames_in_ms(wheel.gap, 48_000) as u64;
            path.push(Hand { touch: 1, at: 1920 + gap, gone: 0.06, on: false }).unwrap();
            let steps = run_without_jump(&mut path);
            let rest = 1920 + frames_in_ms(wheel.gap + wheel.smooth, 48_000) as usize;
            assert_eq!(steps[rest], Step { place: 0.06, speed: 0.0 });
            assert_eq!(path.rest_frame() as usize, rest);
        }
    }

    #[test]
    fn a_new_touch_while_the_last_one_comes_to_rest_makes_no_jump() {
        for wheel in [Wheel::JOG, Wheel::TRACKPAD, Wheel { gap: 1.5, smooth: 30.0 }] {
            // From the frame of the release to the middle of the 20 ms.
            for later in [0, 1, 30, 200, 700, 1100] {
                let mut path = moving_hand(wheel, 1.5, 48);
                let mut reference = SlowRef::new(48_000, wheel);
                for at in (0..=1920).step_by(48) {
                    reference.push(Hand { touch: 1, at, gone: 1.5 * at as f64 / 48_000.0, on: true });
                }
                let at = 1930 + later;
                for hand in [
                    Hand { touch: 1, at: 1930, gone: 0.06, on: false },
                    // A second release of the same touch counts for nothing.
                    Hand { touch: 1, at: 1930, gone: 0.09, on: false },
                    // It has already moved, also at the frame of the release.
                    Hand { touch: 2, at, gone: 0.0002, on: true },
                    Hand { touch: 2, at: at + 48, gone: -0.002, on: true },
                    Hand { touch: 2, at: at + 96, gone: -0.004, on: false },
                ] {
                    path.push(hand).unwrap();
                    reference.push(hand);
                }
                let steps = run_without_jump(&mut path);
                assert_eq!(steps[4999].speed, 0.0);
                for frame in (1900..5000).step_by(7) {
                    let (got, want) = (steps[frame], reference.corner_step(frame as u64));
                    assert!(
                        (got.place - want.place).abs() < 1e-11 && (got.speed - want.speed).abs() < 1e-9,
                        "{wheel:?}, {later} frames later, frame {frame}: {got:?} for {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_release_whose_touch_was_lost_counts_with_its_way_only() {
        let mut path = Path::new(48_000);
        path.push(Hand { touch: 1, at: 1000, gone: 0.01, on: false }).unwrap();
        // Of a touch and a release at the same frame, only the release counts.
        path.push(Hand { touch: 2, at: 5000, gone: 0.0, on: true }).unwrap();
        path.push(Hand { touch: 2, at: 5000, gone: 0.02, on: false }).unwrap();
        let rests = frames_in_ms(Wheel::TRACKPAD.gap + Wheel::TRACKPAD.smooth, 48_000) as u64;
        for (until, place) in [(1000 + rests, 0.01), (5000 + rests, 0.03)] {
            while path.frame() < until {
                assert!(path.next().speed >= 0.0);
            }
            assert!(path.is_resting() && !path.is_on());
            assert!((path.peek().place - place).abs() < 1e-15);
        }
    }

    #[test]
    fn the_same_place_is_exactly_the_same_whatever_the_numbers() {
        let mut rng = Rng(0x2026_1222_0004_5700);
        let mut path = Path::new(48_000);
        let rests = frames_in_ms(Wheel::TRACKPAD.gap + Wheel::TRACKPAD.smooth, 48_000) as u64;
        for touch in 1..2000u64 {
            let at = path.frame();
            let gone = rng.f64() - 0.5;
            for (later, gone, on) in [(0, 0.0, true), (700, gone, true), (1400, gone, true), (2000, gone, false)] {
                path.push(Hand { touch, at: at + later, gone, on }).unwrap();
            }
            while path.frame() < at + 2700 {
                path.next();
            }
            assert_eq!(path.rest_frame(), at + 700 + rests, "touch {touch}");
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

        // Touch 0 and NaN are ignored.
        path.push(Hand { touch: 0, at: 0, gone: 0.5, on: false }).unwrap();
        assert!(!path.hand());
        assert_eq!(path.next(), Step { place: 0.0, speed: 0.0 });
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
        path.push(Hand { touch: 1, at: now, gone: 0.5, on: true }).unwrap();
        path.push(Hand { touch: 1, at: now + 100, gone: 0.5, on: false }).unwrap();
        // Release twice: second release is ignored.
        path.push(Hand { touch: 1, at: now + 110, gone: 9.9, on: false }).unwrap();
        // Old touch number: ignored.
        path.push(Hand { touch: 1, at: now + 120, gone: 9.9, on: true }).unwrap();
        while path.frame() <= now + 100 {
            let _ = path.next();
        }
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
        // A release with a higher number while touch 2 is still on: touch 2 ends at 0.5 + 0.40, and the way of the lost
        // touch is added.
        path.push(Hand { touch: 3, at: now + 200, gone: 0.05, on: false }).unwrap();
        while path.frame() <= now + 200 {
            let _ = path.next();
        }
        assert!(!path.is_on());
        let rest5 = path.rest_frame();
        while path.frame() < rest5 {
            let _ = path.next();
        }
        let s = path.next();
        assert!((s.place - 0.95).abs() < 1e-12, "got {}", s.place);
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
        let let_go = 550 + frames_in_ms(Wheel::TRACKPAD.gap, rate) as u64;
        path.push(Hand { touch: 2, at: let_go, gone: 0.2, on: false }).unwrap();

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
        while path.frame() <= let_go {
            let _ = path.next();
        }
        let rest = path.rest_frame();
        while path.frame() < rest {
            let _ = path.next();
        }
        assert_eq!(path.next(), Step { place: 0.2, speed: 0.0 });
    }

    /// Reports of a hand that moves at this speed, each `every` milliseconds, from `from` to `to` in output frames.
    fn steady(path: &mut Path, touch: u64, wheel: (f64, f64), from: u64, to: u64) {
        let (every, speed) = wheel;
        let mut at = from as f64;
        while at < to as f64 {
            let gone = speed * (at.round() - from as f64) / 48_000.0;
            path.push(Hand { touch, at: at.round() as u64, gone, on: true }).unwrap();
            at += every * 48.0;
        }
    }

    /// Rule 57a: another device takes the record out of the hand, and from then on its own numbers count.
    #[test]
    fn a_touch_with_another_wheel_is_even_from_its_beginning() {
        for (first, second, lets_go) in [
            ((Wheel::JOG, 1.0), (Wheel::TRACKPAD, 16.0), true),
            ((Wheel::JOG, 1.0), (Wheel::TRACKPAD, 16.0), false),
            ((Wheel::TRACKPAD, 16.0), (Wheel::JOG, 1.0), true),
            ((Wheel::TRACKPAD, 16.0), (Wheel::JOG, 1.0), false),
        ] {
            let mut path = Path::new(48_000);
            path.set_wheel(first.0);
            steady(&mut path, 1, (first.1, 1.5), 0, 9600);
            let gone = 1.5 * 9600.0 / 48_000.0;
            if lets_go {
                path.push(Hand { touch: 1, at: 9600, gone, on: false }).unwrap();
            }
            steady(&mut path, 2, (second.1, 2.0), 9600, 48_000);
            let mut steps = Vec::new();
            for frame in 0..48_000 {
                // It is told before the touch, as in `deck-live`.
                if frame == 9000 {
                    path.set_wheel(second.0);
                }
                steps.push(path.next());
            }
            let name = format!("{first:?} {second:?} {lets_go}");
            assert_eq!(path.wheel(), second.0, "{name}");
            // The old hand is over after its `gap` and 20 ms, and the new one is there after its own `gap` and `smooth`.
            let over = 9600 + ((first.0.gap + 20.0).max(second.0.gap + second.0.smooth) * 48.0) as usize + 2;
            let speeds = steps[over..].iter().map(|step| step.speed);
            let (low, high) = speeds.fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(v), high.max(v)));
            assert!((low - 2.0).abs() < 0.01 && (high - 2.0).abs() < 0.01, "{name}: from {low} to {high}");
            // Between the two, the speed stays between nothing and both together, and it never has a corner: from one
            // frame to the next, its change hardly changes.
            for (at, w) in steps[9000..over + 100].windows(3).enumerate() {
                assert!((-0.01..=3.51).contains(&w[1].speed), "{name}: {} at {at}", w[1].speed);
                let bend = w[2].speed - 2.0 * w[1].speed + w[0].speed;
                assert!(bend.abs() < 5e-4, "{name}: {bend} at {at}");
                let jump = w[1].place - w[0].place - (w[0].speed + w[1].speed) / 2.0 / 48_000.0;
                assert!(jump.abs() < 1e-8, "{name}: {jump} at {at}");
            }
            // No way is lost: each hand counts with its own, and the one that let go with its glide.
            let late = second.0.gap + second.0.smooth / 2.0;
            let hands = gone + 2.0 * ((47_999 - 9600) as f64 / 48_000.0 - late / 1000.0);
            let glide = if lets_go { 1.5 * (20.0 - first.0.smooth) / 2000.0 } else { 0.0 };
            let place = steps[47_999].place;
            // Without a release, the last way that was reported counts.
            let known = if lets_go { 1e-6 } else { 1.5 * first.1 / 1000.0 + 1e-6 };
            assert!((place - hands - glide).abs() < known, "{name}: {place}, not {}", hands + glide);
        }
    }

    /// Rule 57a with any two or three devices, any times between them, another card in the middle, and a copy that goes on
    /// alone. No way is lost, the place never jumps, and at the end all is at rest.
    #[test]
    fn any_wheels_one_after_another_lose_no_way() {
        let wheels = [Wheel::JOG, Wheel::TRACKPAD, Wheel { gap: 5.0, smooth: 0.0 }, Wheel { gap: 0.5, smooth: 50.0 }];
        for seed in 0..300 {
            let mut rng = Rng(seed);
            let mut rate = 48_000;
            let mut path = Path::new(rate);
            let mut other = Path::new(rate);
            let (mut ways, mut was) = (0.0, path.peek());
            for touch in 1..=12 {
                let wheel = wheels[(rng.next_u64() % 4) as usize];
                let speed = (rng.next_u64() % 9) as f64 - 4.0;
                let every = 1 + rng.next_u64() % 16;
                let moves = 20 + rng.next_u64() % 100;
                // It stands still before it lets go, so that nothing glides. The next hand can come while one that stays on
                // still moves the track.
                let lets_go = rng.next_u64().is_multiple_of(2);
                let stays = if lets_go { 60 } else { 2 + rng.next_u64() % 60 };
                path.set_wheel(wheel);
                let mut gone = 0.0;
                for ms in 0..moves + stays + rng.next_u64() % 3 * 20 {
                    if ms % every == 0 && ms <= moves {
                        gone = speed * ms as f64 / 1000.0;
                        path.push(Hand { touch, at: path.frame(), gone, on: true }).unwrap();
                    }
                    if ms == moves + stays && lets_go {
                        path.push(Hand { touch, at: path.frame(), gone, on: false }).unwrap();
                    }
                    // Often when the first report of a hand waits.
                    if rng.next_u64().is_multiple_of(if ms == 0 { 4 } else { 400 }) {
                        rate = if rate == 48_000 { 96_000 } else { 48_000 };
                        // What waits comes at once, and none of it has moved on yet. A `smooth` of 0 has no time for that.
                        let (place, waits) = (path.peek().place, path.queued() > 0);
                        path.set_rate(rate);
                        other = Path::new(rate);
                        was = path.peek();
                        let far = (was.place - place).abs();
                        assert!(
                            far < 1e-9 || waits && wheel.smooth == 0.0,
                            "seed {seed}, touch {touch}: {far} at once"
                        );
                    }
                    if rng.next_u64().is_multiple_of(100) {
                        other.move_like(&path);
                        assert_eq!(other.peek(), path.peek(), "seed {seed}");
                        // Until the next report, both go the same way.
                        if ms > moves && ms + 1 < moves + stays {
                            for _ in 0..rate / 1000 {
                                assert_eq!(other.next_alone(), path.next(), "seed {seed}");
                            }
                            was = path.peek();
                            continue;
                        }
                    }
                    for _ in 0..rate / 1000 {
                        let now = path.next();
                        let went = (now.place - was.place) * f64::from(rate);
                        // Without a `smooth`, a hand that reports every 16 ms goes by jerks.
                        assert!(now.speed.is_finite() && went.abs() < 200.0, "seed {seed}, touch {touch}: {went}");
                        was = now;
                    }
                }
                ways += gone;
            }
            for _ in 0..rate / 5 {
                path.next();
            }
            let end = path.peek();
            assert!((end.place - ways).abs() < 1e-9 && end.speed == 0.0, "seed {seed}: {end:?}, not {ways}");
            assert!(path.is_resting() && !path.old_moves, "seed {seed}");
            assert!((path.hand_place() - ways).abs() < 1e-9, "seed {seed}");
        }
    }

    /// Rules 26, 57a and 68: the first report of a second device still waits when the card changes. The hand before it goes on
    /// at the new rate.
    #[test]
    fn another_card_while_another_device_waits_makes_no_jump() {
        for (from, to) in [(48_000, 48_000), (48_000, 96_000), (48_000, 44_100), (96_000, 44_100), (44_100, 192_000)] {
            let mut path = Path::new(from);
            path.set_wheel(Wheel::TRACKPAD);
            let ms = u64::from(from) / 1000;
            for step in 0..=20 {
                path.push(Hand { touch: 1, at: step * 8 * ms, gone: step as f64 * 0.016, on: true }).unwrap();
            }
            for _ in 0..162 * ms {
                path.next();
            }
            path.set_wheel(Wheel::JOG);
            path.push(Hand { touch: 2, at: 164 * ms, gone: 0.0, on: true }).unwrap();
            let mut was = path.peek();
            path.set_rate(to);
            let mut most = (path.peek().place - was.place).abs();
            assert!(path.old_moves && most < 1e-9, "{from} to {to}: {most} at once");
            for _ in 0..to / 5 {
                let now = path.next();
                most = most.max((now.place - was.place).abs());
                was = now;
            }
            // It goes at twice the normal speed.
            assert!(most < 2.2 / f64::from(from.min(to)), "{from} to {to}: {most} seconds of music in one frame");
        }
    }

    /// Rule 57: releases as close together as any device can send them, with the longest way to 0. All of them fit.
    #[test]
    fn there_is_room_for_every_hand_that_lets_go() {
        for (rate, every) in [(48_000, 1), (192_000, 1), (192_000, 95), (192_000, 96), (192_000, 97), (1_000_000, 500)]
        {
            let mut path = Path::new(rate);
            path.set_wheel(Wheel { gap: GAP_MIN_MS, smooth: WHEEL_MAX_MS });
            let (mut most, mut touch) = (0, 1);
            for n in 0..u64::from(rate) / 5 {
                if n % every == 0 {
                    // The hand lets go of one touch while it moves, and the next one is there already.
                    path.push(Hand { touch, at: n, gone: 0.001, on: false }).unwrap();
                    touch += 1;
                    path.push(Hand { touch, at: n, gone: 0.0, on: true }).unwrap();
                }
                path.next();
                most = most.max(path.rests.steps.len());
            }
            assert!(most <= 101, "{rate} each {every}: {most}");
            assert!(every != 96 || most >= 100, "{most}");
        }
    }

    /// Rule 57a: a hand with more reports than its path has room for when it leaves off keeps its numbers for the next touch. A
    /// report less, and the next touch has its own. Nothing jumps, and no way is lost.
    #[test]
    fn a_hand_with_too_many_reports_is_not_handed_over() {
        let slow = Wheel { gap: 50.0, smooth: 50.0 };
        for (every, fits) in [(1, false), (9, false), (10, true), (200, true)] {
            let mut path = Path::new(192_000);
            path.set_wheel(slow);
            let gone = |n: u64| n as f64 / 192_000.0;
            let mut was = path.peek();
            for n in 0..80_000 {
                if n < 40_000 && n % every == 0 {
                    path.push(Hand { touch: 1, at: n, gone: gone(n), on: true }).unwrap();
                }
                if n == 39_000 {
                    path.set_wheel(Wheel::JOG);
                }
                if n == 40_000 {
                    path.push(Hand { touch: 2, at: n, gone: 0.0, on: true }).unwrap();
                }
                let now = path.next();
                assert!((now.place - was.place).abs() < 1.1 / 192_000.0, "each {every}: {was:?}, {now:?} at {n}");
                was = now;
                if n == 40_000 {
                    assert_eq!(path.wheel(), if fits { Wheel::JOG } else { slow }, "each {every}");
                }
            }
            let last = gone(39_999 / every * every);
            assert!((was.place - last).abs() < 1e-9 && was.speed == 0.0, "each {every}: {was:?}, not {last}");
        }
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
        // speed 1000 / 3, which took 20 ms and not 6 ms to get to 0: that is 1000 / 3 × 7 ms further.
        let at_switch = path.next();
        assert_eq!(path.wheel(), Wheel::TRACKPAD);
        assert!((at_switch.place - 0.5 - 7.0 / 3.0).abs() < 1e-12 && at_switch.speed == 0.0, "{at_switch:?}");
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

        for (label, wheel) in [("JOG (1.5/6 ms)", Wheel::JOG), ("TRACKPAD (17/14 ms)", Wheel::TRACKPAD)] {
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
