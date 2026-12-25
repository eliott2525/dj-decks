//! Second attack on scratching, step 4: where the track is, with loops, tempo, key lock and every button.

use deck_bench::{guard, tracks};
use deck_core::{Beats, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, State, Track, Wheel, hand_volume};
use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::Arc;

/// The same numbers on every machine.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.roll(from.len() as u64) as usize]
    }
    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.roll(1_000_000) as f64 / 1e6
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Play,
    CueDown,
    CueUp,
    In,
    Out,
    Exit,
    Tempo(f64),
    Lock(bool),
    Quantize(bool),
    /// The same track again, from its beginning.
    Load,
}

/// A press: when it takes effect, what was heard, and what it is.
type Pressed = (u64, u64, Do);

fn stamped((at, heard, what): Pressed, track: &Loaded) -> Stamped {
    let press = match what {
        Do::Play => Press::Play,
        Do::CueDown => Press::CueDown,
        Do::CueUp => Press::CueUp,
        Do::In => Press::LoopIn,
        Do::Out => Press::LoopOut,
        Do::Exit => Press::LoopExit,
        Do::Tempo(to) => Press::Tempo(to),
        Do::Lock(on) => Press::KeyLock(on),
        Do::Quantize(on) => Press::Quantize(on),
        Do::Load => Press::Load(track.clone()),
    };
    Stamped { press, at, heard }
}

/// How far a speed that goes from 0 to 1 along `core::soft` over `span` has gone after `since`.
fn gone_soft(since: f64, span: f64) -> f64 {
    if since <= 0.0 {
        0.0
    } else if since < span {
        let x = since / span;
        span * x.powi(4) * (2.5 - 3.0 * x + x * x)
    } else {
        since - span / 2.0
    }
}

/// The second part of a release (rule 59): it goes from 0 to `change` along `core::soft`, from `at` on over `over`.
struct Second {
    at: f64,
    change: f64,
    over: f64,
    /// From this frame on, another touch multiplies it down to 0.
    touched: Option<f64>,
}

impl Second {
    fn speed(&self, t: f64, ramp: f64) -> f64 {
        let part = |since: f64, span: f64| if since < span { deck_core::soft(since.max(0.0) / span) } else { 1.0 };
        let left = self.touched.map_or(1.0, |touch| 1.0 - part(t - touch, ramp));
        self.change * part(t - self.at, self.over) * left
    }

    /// The sum of the speed up to `now`. The product of two such curves has the degree 10, and six points give that exactly.
    fn gone(&self, now: f64, ramp: f64) -> f64 {
        if now <= self.at {
            return 0.0;
        }
        let touch = self.touched.unwrap_or(now);
        let mut ends = [self.at, self.at + self.over, touch, touch + ramp, now].map(|t| t.clamp(self.at, now));
        ends.sort_unstable_by(f64::total_cmp);
        let points = [
            (0.238_619_186_083_196_9, 0.467_913_934_572_691),
            (0.661_209_386_466_264_5, 0.360_761_573_048_138_6),
            (0.932_469_514_203_152, 0.171_324_492_379_170_35),
        ];
        let mut sum = 0.0;
        for i in 1..ends.len() {
            let (middle, half) = ((ends[i] + ends[i - 1]) / 2.0, (ends[i] - ends[i - 1]) / 2.0);
            if half > 0.0 {
                for (x, share) in points {
                    let both = self.speed(middle - x * half, ramp) + self.speed(middle + x * half, ramp);
                    sum += half * share * both;
                }
            }
        }
        sum
    }

    fn is_over(&self, n: u64, ramp: f64) -> bool {
        n as f64 + 1e-6 >= self.touched.map_or(self.at + self.over, |touch| touch + ramp)
    }
}

/// Rule 57a: what is still to be heard of a hand, when a touch with another device has taken over.
struct Leaving {
    gap: f64,
    rest: f64,
    smooth: f64,
    changes: Vec<(f64, f64, f64)>,
    /// How much less than all its reports was heard when `changes` began.
    behind: f64,
}

/// Rules 56, 57 and 60 as changes of speed: when, how much, and how long that change takes to be heard.
/// Places are in seconds of music, and times in output frames.
struct Way {
    gap: f64,
    smooth: f64,
    rest: f64,
    changes: Vec<(f64, f64, f64)>,
    settled: f64,
    last: Option<f64>,
    total: f64,
    base: f64,
    touch: u64,
    on: bool,
    /// Other settings, for the next moment at which everything rests, or for the next touch (rule 57a).
    next: Option<Wheel>,
    old: Option<Leaving>,
    card: f64,
}

impl Way {
    fn new(wheel: Wheel, card: u32) -> Way {
        let frames = |ms: f64| ms * f64::from(card) / 1000.0;
        Way {
            gap: frames(wheel.gap),
            smooth: frames(wheel.smooth),
            rest: frames(wheel.smooth.max(20.0)),
            changes: Vec::new(),
            settled: 0.0,
            last: None,
            total: 0.0,
            base: 0.0,
            touch: 0,
            on: false,
            next: None,
            old: None,
            card: f64::from(card),
        }
    }

    fn change_wheel(&mut self, n: u64) {
        // Rule 57a: the hand of the device before that one can still go to its rest.
        if self.on || !all_over(&self.changes, self.gap, n) {
            return;
        }
        if let Some(wheel) = self.next.take() {
            let old = self.old.take_if(|old| !all_over(&old.changes, old.gap, n));
            self.stand(n);
            self.old = old;
            self.set(wheel);
        }
    }

    fn set(&mut self, wheel: Wheel) {
        self.last = None;
        let frames = |ms: f64| ms * self.card / 1000.0;
        (self.gap, self.smooth) = (frames(wheel.gap), frames(wheel.smooth));
        self.rest = frames(wheel.smooth.max(20.0));
    }

    /// Rule 57a: a touch with other settings begins. What the hand before it did is heard with the settings that it had, and
    /// the way of the new one begins where all those reports end. The place is the sum of both.
    fn hand_over(&mut self, n: u64) {
        // A third device waits while the first one still goes to its rest.
        let waits = !self.old_rests(n);
        let same =
            |wheel: &Wheel| [wheel.gap, wheel.smooth].map(|ms| ms * self.card / 1000.0) == [self.gap, self.smooth];
        let Some(wheel) = self.next.take_if(|wheel| !waits && !same(wheel)) else { return };
        // An old one that is over counts with its last place.
        self.settled += self.old.take().map_or(0.0, |old| old.heard(n as f64));
        let (gap, smooth, rest) = (self.gap, self.smooth, self.rest);
        let behind = self.settled - self.total;
        self.old = Some(Leaving { gap, smooth, rest, changes: std::mem::take(&mut self.changes), behind });
        self.settled = self.total;
        self.set(wheel);
    }

    /// Whether something is heard without a `smooth`.
    fn is_raw(&self) -> bool {
        self.smooth == 0.0 || self.old.as_ref().is_some_and(|old| old.smooth == 0.0)
    }

    fn old_rests(&self, n: u64) -> bool {
        self.old.as_ref().is_none_or(|old| all_over(&old.changes, old.gap, n))
    }

    /// Where the hand is at `t`, and its speed from there on.
    fn raw(&self, t: f64) -> (f64, f64) {
        let before = self.changes.iter().filter(|c| c.0 <= t);
        before.fold((self.settled, 0.0), |(y, v), c| (y + c.1 * (t - c.0), v + c.1))
    }

    fn heard(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        let old = self.old.as_ref().map_or(0.0, |old| old.heard(n as f64));
        self.settled + old + self.changes.iter().map(|c| c.1 * gone_soft(end - c.0, c.2)).sum::<f64>()
    }

    /// The place of the hand after its last report, with the glides of the releases before it.
    fn hand_place(&self, n: u64) -> f64 {
        let further = |changes: &[(f64, f64, f64)], end: f64, smooth: f64, rest: f64| {
            let glides = changes.iter().filter(|c| c.2 == rest);
            glides.map(|c| c.1 * (gone_soft(end - c.0, rest) - gone_soft(end - c.0, smooth))).sum::<f64>()
        };
        let old = self.old.as_ref().map_or(0.0, |o| further(&o.changes, n as f64 - o.gap, o.smooth, o.rest));
        self.total + old + further(&self.changes, n as f64 - self.gap, self.smooth, self.rest)
    }

    fn rests(&self, n: u64) -> bool {
        all_over(&self.changes, self.gap, n) && self.old_rests(n)
    }

    /// Rule 59, for a hand that lets go at `n`: the speed that is heard `gap` later, and how long it takes to go.
    fn let_go(&self, n: u64) -> (f64, f64) {
        let there = |c: &(f64, f64, f64), t: f64| match t - c.0 {
            since if since <= 0.0 => 0.0,
            since if since < c.2 => c.1 * deck_core::soft(since / c.2),
            _ => c.1,
        };
        // This hand or an earlier one let go while it moved, and that still goes on.
        let glides = |c: &(f64, f64, f64), t: f64, rest: f64| c.2 == rest && c.1.abs() > 1e-13 && t < c.0 + c.2;
        let t = n as f64;
        let mut speed = self.changes.iter().map(|c| there(c, t)).sum::<f64>();
        let mut on_its_way = self.changes.iter().any(|c| glides(c, t, self.rest));
        if let Some(old) = &self.old {
            // The moment is the same: a `gap` of the new device after the release.
            let t = t + self.gap - old.gap;
            let its = old.changes.iter().map(|c| there(c, t)).sum::<f64>();
            speed += its;
            // Rule 57a: that one counts like a glide as long as it moves, also when it never let go.
            on_its_way |= its.abs() > 1e-13;
        }
        // A rounding error isn't a movement.
        let speed = if speed.abs() < 1e-13 { 0.0 } else { speed * self.card };
        (speed, if on_its_way { self.rest } else { self.smooth })
    }

    fn stand(&mut self, n: u64) {
        self.settled = self.heard(n);
        self.total = self.settled;
        self.base = self.settled;
        self.changes.clear();
        self.old = None;
    }

    /// The reports of one frame. Says whether one of them counted.
    fn reports(&mut self, all: &[Hand]) -> bool {
        let mut counted = false;
        let held = self.on.then_some(self.touch);
        let mut line = None;
        for hand in all {
            if hand.touch < self.touch || hand.touch == self.touch && !self.on {
                continue;
            }
            counted = true;
            if hand.touch > self.touch && hand.on && self.next.is_some() {
                // What came before it at this frame belongs to the hand that leaves.
                self.line_to(line.take());
                self.hand_over(hand.at);
            }
            if hand.touch > self.touch && self.on {
                self.base = line.map_or(self.total, |(_, to)| to);
            }
            let t = hand.at as f64;
            let to = self.base + hand.gone;
            (self.touch, self.on) = (hand.touch, hand.on);
            if !hand.on {
                self.base = to;
            }
            if !hand.on && held == Some(hand.touch) {
                let from = t - self.gap;
                // A release exactly one `gap` earlier keeps its glide (rule 57).
                self.changes.retain(|c| c.0 <= from);
                let (y, v) = self.raw(from);
                let speed = (to - y) / self.gap;
                self.changes.extend([(from, speed - v, self.smooth), (t, -speed, self.rest)]);
                (self.last, self.total) = (Some(t), to);
                line = None;
            } else {
                line = Some((t, to));
            }
        }
        self.line_to(line);
        counted
    }

    /// Rule 56: a straight line to the last report of a frame.
    fn line_to(&mut self, line: Option<(f64, f64)>) {
        let Some((t, to)) = line else { return };
        let from = self.last.unwrap_or(f64::MIN).max(t - self.gap);
        if to != self.total {
            let speed = (to - self.total) / (t - from);
            self.changes.extend([(from, speed, self.smooth), (t, -speed, self.smooth)]);
        }
        (self.last, self.total) = (Some(t), to);
    }
}

impl Leaving {
    /// How much further than its reports the track is at `t` because of this hand: less than nothing, until all is heard.
    fn heard(&self, t: f64) -> f64 {
        self.behind + self.changes.iter().map(|c| c.1 * gone_soft(t - self.gap - c.0, c.2)).sum::<f64>()
    }
}

/// Whether everything that these changes do has been heard at `n`.
fn all_over(changes: &[(f64, f64, f64)], gap: f64, n: u64) -> bool {
    // A rounding error isn't a movement.
    changes.iter().all(|c| c.1.abs() < 1e-13 || n as f64 + 1e-6 >= c.0 + gap + c.2)
}

/// What was heard at one frame: the place, the loop and the lap.
type Heard = (f64, u32, u64);

/// Where the deck must be, calculated from the rules, one output frame after the other.
struct Model {
    file: f64,
    ratio: f64,
    rise: u64,
    ramp: f64,
    len: f64,
    beats: Vec<f64>,
    quantize: bool,
    tempo: f64,
    state: State,
    rest: f64,
    cue: f64,
    held: bool,
    ended: Option<u64>,
    /// The line: the place at output frame `at`, and the speed that goes from `a` to `b`.
    at: u64,
    pos: f64,
    a: f64,
    b: f64,
    wait: Option<f64>,
    from: f64,
    sounds: u64,
    /// Before it, the starting point was heard.
    heard_from: u64,
    base: f64,
    lap: u64,
    /// The fraction of rule 77.
    left: f64,
    looping: Option<(f64, f64)>,
    mark: Option<(f64, f64)>,
    /// Rule 22: presses for the track before.
    ignore: u64,
    session: u32,
    ring: Vec<Heard>,
    way: Way,
    /// The deck follows the hand: from the touch until everything rests.
    under: bool,
    origin: f64,
    /// The touches and the first parts of the releases (rule 59), and the speed after all of them.
    steps: Vec<(f64, f64)>,
    seconds: Vec<Second>,
    /// How many second parts a new touch took away.
    taken: u32,
    own: f64,
    /// A jump that had begun before the touch: its end, the start of the loop, and how far the old lap is ahead.
    jump: Option<(u64, f64, f64)>,
}

impl Model {
    fn new(room: &Room, wheel: Wheel) -> Model {
        let card = room.card;
        Model {
            file: f64::from(room.file),
            ratio: f64::from(room.file) / f64::from(card),
            rise: deck_core::frames_in(2.0, card),
            ramp: deck_core::frames_in(10.0, card) as f64,
            len: room.len as f64,
            beats: room.beats(),
            quantize: false,
            tempo: 0.0,
            state: State::Paused,
            rest: 0.0,
            cue: 0.0,
            held: false,
            ended: None,
            at: 0,
            pos: 0.0,
            a: 1.0,
            b: 1.0,
            wait: None,
            from: 0.0,
            sounds: 0,
            heard_from: 0,
            base: 0.0,
            lap: 0,
            left: 0.0,
            looping: None,
            mark: None,
            ignore: 0,
            session: 0,
            ring: vec![(0.0, 0, 0); card as usize + 1],
            way: Way::new(wheel, card),
            under: false,
            origin: 0.0,
            steps: Vec::new(),
            seconds: Vec::new(),
            taken: 0,
            own: 0.0,
            jump: None,
        }
    }

    fn line(&self, n: u64) -> f64 {
        let k = n as f64 - self.at as f64;
        let r = self.ramp;
        let gone = if k <= 0.0 || self.a == self.b {
            self.a * k
        } else if k <= r {
            self.a * k + (self.b - self.a) * k * k / (2.0 * r)
        } else {
            (self.a + self.b) * r / 2.0 + self.b * (k - r)
        };
        self.pos + gone * self.ratio
    }

    fn own_steps(&self, n: u64) -> f64 {
        let steps = self.steps.iter().map(|s| s.1 * gone_soft(n as f64 - s.0, self.ramp)).sum::<f64>();
        (steps + self.seconds.iter().map(|s| s.gone(n as f64, self.ramp)).sum::<f64>()) * self.ratio
    }

    /// Whether no touch and no release is on its way.
    fn is_steady(&self) -> bool {
        self.steps.is_empty() && self.seconds.is_empty()
    }

    fn straight(&self, n: u64) -> f64 {
        let hand = if self.under { (self.way.heard(n) - self.origin) * self.file } else { 0.0 };
        self.line(n) + self.own_steps(n) + hand
    }

    fn reached(&self, n: u64) -> f64 {
        self.a + (self.b - self.a) * ((n as f64 - self.at as f64) / self.ramp).clamp(0.0, 1.0)
    }

    fn turn(&mut self, n: u64, to: f64) {
        (self.pos, self.a, self.b) = (self.line(n), self.reached(n), to);
        self.at = n;
    }

    /// How far lap `lap` of the track that plays is behind lap 0: `O(k)` of rule 77.
    fn gone(&self, lap: u64) -> f64 {
        self.looping.map_or(0.0, |(_, length)| (lap as f64 * length + self.left + 0.5).floor())
    }

    /// The laps count from 0 again, from lap `lap`, and what is left of it is carried on (rule 77).
    fn count_from(&mut self, lap: u64) {
        let gone = self.gone(lap);
        self.left += lap as f64 * self.looping.map_or(0.0, |(_, length)| length) - gone;
        self.base += gone;
        self.lap = 0;
    }

    /// The same without a rest, as for a deck that is paused (rule 33).
    fn behind(&self, lap: u64) -> f64 {
        self.looping.map_or(0.0, |(_, length)| (lap as f64 * length + 0.5).floor())
    }

    /// The place without the edges of the track.
    fn real(&self, n: u64) -> f64 {
        if !self.under && !self.plays() {
            return self.rest;
        }
        if !self.under && n < self.sounds {
            return self.from;
        }
        let place = self.straight(n) - self.base - self.gone(self.lap);
        match self.jump {
            Some((end, start, ahead)) if n < end && place < start => place + ahead,
            _ => place,
        }
    }

    fn place(&self, n: u64) -> f64 {
        let place = self.real(n).max(0.0);
        if self.under { place.min(self.len) } else { place }
    }

    fn plays(&self) -> bool {
        matches!(self.state, State::Playing | State::Previewing)
    }

    fn step(&mut self, n: u64, to: f64) {
        if self.is_steady() {
            self.turn(n, 0.0);
            self.b = self.a;
            self.own = self.a;
        }
        if to != self.own {
            self.steps.push((n as f64, to - self.own));
            self.own = to;
        }
    }

    /// The end of what the hand did, the laps and the end of the track, just before output frame `n`.
    fn advance(&mut self, n: u64) {
        if self.jump.is_some_and(|j| n >= j.0) {
            self.jump = None;
        }
        if self.under {
            if !self.is_steady()
                && self.steps.iter().all(|s| n as f64 >= s.0 + self.ramp)
                && self.seconds.iter().all(|s| s.is_over(n, self.ramp))
            {
                self.pos = self.line(n) + self.own_steps(n);
                let seconds = self.seconds.iter().filter(|s| s.touched.is_none()).map(|s| s.change);
                let speed = self.own + seconds.sum::<f64>();
                // The two parts of 1 can add up to a little less in the last digit.
                let whole = 1.0 + self.tempo;
                let speed = if (speed - whole).abs() < 1e-12 { whole } else { speed };
                (self.at, self.a, self.b) = (n, speed, speed);
                self.steps.clear();
                self.seconds.clear();
            }
            if self.way.on || !self.is_steady() {
                return;
            }
            if self.plays() && self.b != 1.0 + self.tempo {
                self.turn(n, 1.0 + self.tempo);
            }
            if !self.way.rests(n) {
                return;
            }
            let real = self.real(n);
            self.pos += (self.way.heard(n) - self.origin) * self.file;
            self.under = false;
            self.way.stand(n);
            self.sounds = n;
            if !self.plays() {
                self.rest = self.wrap(if real >= self.len { self.len } else { self.whole(real) });
            }
        }
        if !self.plays() || n < self.sounds {
            return;
        }
        if let Some(to) = self.wait.take() {
            self.turn(n, to);
        }
        if let Some((start, _)) = self.looping {
            while self.straight(n) - self.base >= start + self.gone(self.lap + 1) - 1e-9 {
                self.lap += 1;
            }
        } else if self.place(n) >= self.len {
            let mut end = n;
            while end > self.heard_from && self.ring[(end as usize - 1) % self.ring.len()].0 >= self.len {
                end -= 1;
            }
            self.ended = (self.state == State::Playing).then_some(end);
            self.held = self.state == State::Previewing;
            self.state = State::Paused;
            self.rest = self.len;
        }
    }

    fn record(&mut self, n: u64) {
        let session = if self.looping.is_some() && self.plays() && !self.under { self.session } else { 0 };
        let i = n as usize % self.ring.len();
        self.ring[i] = (self.place(n), session, self.lap);
    }

    fn whole(&self, place: f64) -> f64 {
        (place + 0.5 + 1e-7).floor().clamp(0.0, self.len - 1.0)
    }

    fn heard(&self, n: u64, heard: u64) -> f64 {
        if heard < self.heard_from {
            self.from
        } else if heard >= n {
            self.whole(self.place(n))
        } else {
            self.whole(self.ring[heard as usize % self.ring.len()].0)
        }
    }

    fn wrap(&self, place: f64) -> f64 {
        let Some((start, _)) = self.looping else {
            return place;
        };
        let end = start + self.behind(1);
        let mut lap = 0;
        while place >= start + self.behind(lap + 1) {
            lap += 1;
        }
        let place = place - self.behind(lap);
        if place >= end || place >= self.len { start } else { place }
    }

    fn start(&mut self, n: u64, from: f64, state: State) {
        self.state = state;
        self.sounds = n + self.rise;
        self.heard_from = self.sounds;
        (self.from, self.pos, self.at) = (from, from, self.sounds);
        (self.a, self.b) = (1.0 + self.tempo, 1.0 + self.tempo);
        (self.base, self.lap, self.wait, self.ended, self.held) = (0.0, 0, None, None, false);
        self.session += 1;
        self.left = 0.0;
    }

    fn go_to_cue(&mut self) {
        self.state = State::Paused;
        self.rest = self.cue;
        self.held = false;
        self.ended = None;
        if let Some((start, _)) = self.looping
            && self.cue + 1.0 >= start + self.behind(1)
        {
            self.looping = None;
            self.mark = None;
        }
    }

    fn nearest(&self, place: f64) -> Option<f64> {
        let list: Vec<f64> = self.beats.iter().copied().filter(|b| *b < self.len - 1e-3).collect();
        let (i, beat) = list.iter().enumerate().min_by(|a, b| {
            let away = |b: &f64| (b - place).abs();
            away(a.1).total_cmp(&away(b.1))
        })?;
        let gap = if place < *beat { i.max(1) - 1 } else { i.min(list.len() - 2) };
        ((beat - place).abs() <= (list[gap + 1] - list[gap]) / 2.0 + 1e-3).then_some(*beat)
    }

    /// Rules 65 and 68: the hand is forgotten, and what it did stays.
    fn let_be(&mut self, n: u64) {
        self.under = false;
        self.steps.clear();
        self.seconds.clear();
        self.jump = None;
        self.way.stand(n);
        self.way.last = None;
    }

    fn set_mark(&mut self, place: f64) {
        let beat = if self.quantize { self.nearest(place) } else { None };
        let exact = beat.unwrap_or(place);
        self.mark = Some((self.whole(exact), exact));
        self.cue = self.whole(exact);
    }

    fn loop_to(&mut self, place: f64) -> bool {
        let (Some((start, exact)), None) = (self.mark, self.looping) else {
            return false;
        };
        let mut length = place - exact;
        if self.quantize {
            // All gaps are the same here.
            let gap = self.beats[1] - self.beats[0];
            let mut beats = (length / gap - 0.5 - 1e-3 / gap).ceil().max(1.0);
            while start + beats * gap > self.len + 1.0 {
                beats -= 1.0;
            }
            length = beats * gap;
        }
        if length < 0.01 * self.file {
            return false;
        }
        self.looping = Some((start, length));
        self.mark = None;
        self.lap = 0;
        self.session += 1;
        true
    }

    /// Rules 65 to 67, and the time after a release in which the track still follows the hand.
    fn press_under(&mut self, n: u64, press: Pressed) {
        let (_, heard, what) = press;
        let on = self.way.on;
        let at_end = self.state == State::Paused && self.looping.is_none() && self.place(n) >= self.len;
        match what {
            Do::Lock(_) | Do::Load => {}
            Do::Quantize(on) => self.quantize = on,
            Do::Tempo(to) => {
                self.tempo = to;
                if !on && self.is_steady() && self.plays() {
                    self.turn(n, 1.0 + to);
                }
            }
            Do::Play => match self.state {
                State::Playing if on => self.state = State::Paused,
                State::Playing => {
                    self.rest = self.wrap(self.heard(n, heard));
                    self.let_be(n);
                    self.state = State::Paused;
                }
                State::Previewing => self.state = State::Playing,
                _ if self.held || at_end && !on => {}
                _ => {
                    self.state = State::Playing;
                    if !on {
                        self.step(n, 1.0 + self.tempo);
                    }
                }
            },
            Do::CueDown if on => {
                if self.state != State::Previewing {
                    let place = self.heard(n, heard);
                    let beat = if self.quantize { self.nearest(place) } else { None };
                    self.cue = self.whole(beat.unwrap_or(place));
                    self.held = false;
                }
            }
            Do::CueDown => match self.state {
                State::Previewing => {}
                State::Playing => {
                    self.let_be(n);
                    self.go_to_cue();
                }
                _ => {
                    let place = self.place(n);
                    self.rest = if place >= self.len { self.len } else { self.whole(place) };
                    self.let_be(n);
                    self.press(n, press);
                }
            },
            Do::CueUp if on => {
                if self.state == State::Previewing {
                    self.state = State::Paused;
                }
                self.held = false;
            }
            Do::CueUp => {
                if self.state == State::Previewing || self.held {
                    self.let_be(n);
                    self.go_to_cue();
                }
            }
            Do::In => {
                if self.looping.is_none() && !at_end {
                    self.set_mark(self.heard(n, heard));
                }
            }
            Do::Out => {
                self.loop_to(self.heard(n, heard));
            }
            Do::Exit => (self.mark, self.looping) = (None, None),
        }
    }

    /// Rules 21 and 68.
    fn load(&mut self, n: u64) {
        if self.plays() || self.held || self.under {
            self.ignore = n;
        }
        self.let_be(n);
        self.way.on = false;
        (self.state, self.rest, self.cue, self.held) = (State::Paused, 0.0, 0.0, false);
        (self.mark, self.looping, self.ended) = (None, None, None);
    }

    fn press(&mut self, n: u64, press: Pressed) {
        if press.2 == Do::Load {
            return self.load(n);
        }
        let for_track = matches!(press.2, Do::Play | Do::CueDown | Do::In | Do::Out | Do::Exit);
        if for_track && press.1 < self.ignore {
            return;
        }
        if self.under {
            self.press_under(n, press);
            self.advance(n);
            return;
        }
        let (_, heard, what) = press;
        let at_end = !self.plays() && self.rest >= self.len;
        match what {
            Do::Lock(_) | Do::Load => {}
            Do::Quantize(on) => self.quantize = on,
            Do::Tempo(to) => {
                self.tempo = to.clamp(-0.16, 0.16);
                if self.plays() && n < self.sounds {
                    self.wait = Some(1.0 + self.tempo);
                } else if self.plays() {
                    self.turn(n, 1.0 + self.tempo);
                }
            }
            Do::Play => match self.state {
                State::Playing => {
                    self.rest = self.wrap(self.heard(n, heard));
                    self.state = State::Paused;
                }
                State::Previewing => self.state = State::Playing,
                _ if self.held => {}
                _ if at_end => {
                    let there = self.ring[heard as usize % self.ring.len()].0 < self.len || heard < self.heard_from;
                    if self.ended.is_some_and(|end| heard < end) && there {
                        self.rest = self.heard(n, heard);
                        self.ended = None;
                    }
                }
                _ => self.start(n, self.rest, State::Playing),
            },
            Do::CueDown => match self.state {
                State::Previewing => {}
                State::Playing => self.go_to_cue(),
                _ if at_end => self.go_to_cue(),
                _ if (self.rest - self.cue).abs() < 0.5 => self.start(n, self.cue, State::Previewing),
                _ => {
                    let place = self.rest;
                    self.cue = place;
                    if self.quantize
                        && let Some(beat) = self.nearest(place)
                    {
                        self.cue = self.whole(beat);
                        if let Some((start, _)) = self.looping {
                            let end = start + self.behind(1);
                            if (start..end).contains(&place) && self.cue + 1.0 >= end {
                                self.cue = start;
                            }
                        }
                    }
                    self.go_to_cue();
                }
            },
            Do::CueUp => {
                if self.state == State::Previewing || self.held {
                    self.go_to_cue();
                }
            }
            Do::In => {
                if self.looping.is_some() || at_end {
                    return;
                }
                self.set_mark(if self.plays() { self.heard(n, heard) } else { self.rest });
                if !self.plays() {
                    self.rest = self.cue;
                }
            }
            Do::Out => {
                if self.loop_to(if self.plays() { self.heard(n, heard) } else { self.rest }) && !self.plays() {
                    let place = self.wrap(self.rest);
                    if place != self.rest {
                        (self.rest, self.ended) = (place, None);
                    }
                }
            }
            Do::Exit => {
                self.mark = None;
                if self.looping.is_some() && self.plays() {
                    let len = self.ring.len();
                    let (_, session, lap) = self.ring[heard as usize % len];
                    let to = match () {
                        () if heard >= n => self.lap,
                        () if heard < self.heard_from || session != self.session => 0,
                        () => lap,
                    };
                    for x in n.saturating_sub(len as u64 - 1).max(self.sounds)..n {
                        let (place, session, lap) = self.ring[x as usize % len];
                        if session == self.session && lap > to {
                            let back = self.gone(lap) - self.gone(to);
                            self.ring[x as usize % len] = (place + back, 0, 0);
                        }
                    }
                    self.count_from(to);
                }
                self.looping = None;
            }
        }
        self.advance(n);
    }

    /// The reports of output frame `n`, after its presses.
    fn hands(&mut self, n: u64, all: &[Hand]) {
        self.way.change_wheel(n);
        if all.is_empty() {
            return;
        }
        let was_on = self.way.on;
        if !self.under {
            self.origin = self.way.heard(n);
        }
        let counted = self.way.reports(all);
        if !self.under {
            if !self.way.on && self.way.rests(n) {
                return;
            }
            self.come(n);
        } else if !counted || was_on && self.way.on {
            return;
        }
        if !was_on {
            // Rule 59: the touch multiplies the second part too. A release whose touch was lost is both at once.
            for second in self.seconds.iter_mut().filter(|s| s.touched.is_none()) {
                second.touched = Some(n as f64);
                self.taken += 1;
            }
        }
        if self.way.on {
            self.step(n, 0.0);
            return;
        }
        let (speed, over) = self.way.let_go(n);
        let own = if self.plays() { 1.0 + self.tempo } else { 0.0 };
        let still = if own == 0.0 { 0.0 } else { (speed.abs() / own).min(1.0) };
        self.step(n, (1.0 - still) * own);
        if still > 0.0 {
            self.seconds.push(Second { at: n as f64 + self.way.gap, change: still * own, over, touched: None });
        }
        // Rule 69: the place where the hand let go.
        let real = self.line(n) + self.own_steps(n) + (self.way.hand_place(n) - self.origin) * self.file - self.base;
        self.session += 1;
        if self.looping.is_some_and(|(start, length)| real >= start + length) {
            (self.looping, self.mark) = (None, None);
        }
    }

    /// A hand comes.
    fn come(&mut self, n: u64) {
        self.ended = None;
        self.wait = None;
        if self.plays() {
            // The blend of a short loop can begin while the start still rises (rule 31).
            if let Some((start, length)) = self.looping {
                let ahead = self.gone(self.lap + 1) - self.gone(self.lap);
                let left = start + self.gone(self.lap + 1) - (self.line(n) - self.base);
                let end = n + (left / self.ratio / self.b - 1e-9).ceil() as u64;
                let blend = self.ramp.min((length / self.ratio / 2.0).floor()) as u64;
                if end - n < blend {
                    self.jump = Some((end, start, ahead));
                    self.lap += 1;
                }
            }
            self.count_from(self.lap);
        } else {
            (self.pos, self.at, self.a, self.b) = (self.rest, n, 0.0, 0.0);
            (self.base, self.lap, self.left, self.heard_from) = (0.0, 0, 0.0, 0);
        }
        self.under = true;
    }

    /// The output frame of the next jump, or of `place` when no loop is on.
    fn when(&self, n: u64, place: f64) -> u64 {
        let place = self.looping.map_or(place, |(start, _)| start + self.gone(self.lap + 1));
        n + ((place - (self.straight(n) - self.base)) / self.ratio / self.b.max(0.5)).clamp(0.0, 1e9) as u64
    }
}

/// One improvised piece of playing.
struct Take {
    presses: Vec<Pressed>,
    hands: Vec<Hand>,
    wheels: Vec<(u64, Wheel)>,
    /// Where the model is at each output frame, and whether it follows the hand.
    places: Vec<f64>,
    real: Vec<f64>,
    under: Vec<bool>,
    /// Frames at which the sound isn't one lap alone at the volume of its speed.
    busy: Vec<bool>,
    sound: Vec<Frame>,
    /// What the deck said before each block of 256: its state, its place, the hand, the cue point and the loop.
    said: Vec<Said>,
    wanted: Vec<Said>,
}

type Said = (State, f64, bool, u64, Option<u64>, Option<(u64, f64)>);

fn say(deck: &Engine) -> Said {
    let s = deck.status();
    (s.state, s.position, s.hand, s.cue, s.mark, s.looping.map(|l| (l.start, l.length)))
}

struct Room {
    file: u32,
    card: u32,
    len: usize,
    gap: f64,
    /// Output frames between what is heard and what is made.
    late: u64,
}

const TURN: f64 = 2048.0;

/// A slow turn: its angle says the place, and its size the volume.
fn turning(len: usize) -> Vec<Frame> {
    (0..len).map(|i| TAU * i as f64 / TURN).map(|a| [a.cos() as f32, a.sin() as f32]).collect()
}

/// The reports of one touch that begins at `from`. The times are uneven, some reports are lost, and some come together.
fn gesture(dice: &mut Dice, card: u32, wheel: Wheel, touch: u64, from: u64) -> Vec<Hand> {
    let ms = f64::from(card) / 1000.0;
    let kind = dice.roll(9);
    let time = match kind {
        0 => dice.pick(&[0.1, 1.0, 3.0, 5.0, 9.9, 10.0, 12.0, 30.0]),
        1 => dice.between(20.0, 60.0),
        _ => dice.between(60.0, 900.0),
    };
    let size = dice.pick(&[0.02, 0.05, 0.1, 0.2, 0.3]);
    let period = dice.between(90.0, 400.0);
    let speed: f64 = dice.pick(&[-2.0, -1.0, -0.5, -0.2, 0.1, 0.5, 1.0, 1.0, 2.0, 4.0]);
    let stops = dice.between(0.2, 1.2) * time;
    let place = |t: f64| match kind {
        0 => 0.0,
        2..=4 => size * (std::f64::consts::PI * t / period).sin().powi(2) * speed.signum(),
        5 => speed * t.min(stops) / 1000.0,
        6 => 4.0 * speed * t / 1000.0,
        _ => speed * t / 1000.0,
    };
    let lost = dice.pick(&[0, 0, 5, 20]);
    let every = if wheel.gap < 2.0 { 1.0 } else { dice.pick(&[8.0, 8.33, 16.7]) };
    let at = |t: f64| from + (t * ms) as u64;
    let hand = |t: f64, on: bool| Hand { touch, at: at(t), gone: place(t), on };
    let mut all = vec![hand(0.0, true)];
    let mut t = every;
    while t < time {
        if dice.roll(100) >= lost {
            let uneven = dice.between(0.0, 0.3 * every);
            all.push(hand((t + uneven).min(time), true));
            if dice.roll(30) == 0 {
                // Two reports of the same moment: the last one counts.
                let again = all[all.len() - 1];
                all.push(Hand { gone: again.gone + dice.between(-0.002, 0.002), ..again });
            }
        }
        t += every;
    }
    if dice.roll(12) == 0 && all.len() > 1 {
        all.remove(0);
    }
    if dice.roll(15) > 0 {
        // Often the release only repeats the last place.
        let last = all[all.len() - 1];
        let gone = if dice.roll(2) == 0 { last.gone } else { place(time) };
        all.push(Hand { on: false, gone, ..hand(time + dice.pick(&[0.0, 0.5, 3.0]), false) });
    }
    all
}

impl Room {
    fn beats(&self) -> Vec<f64> {
        let first = self.gap / 4.0;
        (0..).map(|i| first + f64::from(i) * self.gap).take_while(|b| *b <= self.len as f64).collect()
    }

    fn loaded(&self, track: Arc<Track>) -> Loaded {
        Loaded { track, beats: Arc::new(Beats::new(self.beats())) }
    }

    fn deck(&self, track: &Loaded, lock: bool, wheel: Wheel) -> Engine {
        let mut deck = Engine::with_key_lock(self.card, Some(stretch_own::make));
        for what in [Do::Load, Do::Lock(lock)] {
            deck.press(stamped((0, 0, what), track)).unwrap();
        }
        deck.set_wheel(wheel);
        deck
    }

    /// Plays like a restless hand on the buttons and on the wheel. It aims at the jumps, the beats and the end of the track.
    fn improvise(&self, seed: u64, frames: usize) -> Take {
        let track = self.loaded(Track::from_frames(self.file, &turning(self.len)));
        let mut wheel = first_wheel(seed);
        let mut deck = self.deck(&track, false, wheel);
        let mut model = Model::new(self, wheel);
        let mut dice = Dice(seed);
        let ms = u64::from(self.card) / 1000;
        let blend = 16 * ms as usize;
        let mut take = Take {
            presses: Vec::new(),
            hands: Vec::new(),
            wheels: Vec::new(),
            places: Vec::with_capacity(frames),
            real: Vec::with_capacity(frames),
            under: Vec::with_capacity(frames),
            busy: vec![false; frames + 48 * ms as usize],
            sound: vec![SILENCE; frames],
            said: Vec::new(),
            wanted: Vec::new(),
        };
        let (mut aimed, mut touch, mut quiet_until, mut touch_at) = (0, 0, 0, 0);
        let mut waiting = VecDeque::new();
        let mut reports: VecDeque<Hand> = VecDeque::new();
        for from in (0..frames).step_by(256) {
            let n = from as u64;
            let mut plan: Vec<(u64, Do)> = Vec::new();
            if from.is_multiple_of(4096) && dice.roll(8) == 0 {
                let others = [Wheel { gap: 8.0, smooth: 6.0 }, Wheel { gap: 50.0, smooth: 50.0 }];
                let more = [Wheel { gap: 0.5, smooth: 0.0 }, Wheel::TRACKPAD, Wheel::JOG];
                wheel = if dice.roll(3) == 0 { dice.pick(&others) } else { dice.pick(&more) };
                deck.set_wheel(wheel);
                take.wheels.push((n, wheel));
                model.way.next = Some(wheel);
            }
            if waiting.is_empty() && dice.roll(if model.under { 100 } else { 500 }) == 0 {
                plan.push((n + 1 + dice.roll(255), Do::Load));
            }
            let near = n + 1 + dice.roll(255);
            let tempo = Do::Tempo([-0.16, -0.06, 0.06, 0.16, 0.0, 0.01, -0.013, 0.0471][dice.roll(8) as usize]);
            let hurry = [0, 1, 5, 24, 96, 200, 480, 700][dice.roll(8) as usize];
            let next = model.when(n, model.mark.map_or(self.len as f64, |(start, _)| start + self.gap));
            let aim = next > n + 20 * ms && next < n + 27 * ms && aimed + 40 * ms < next;
            let aim = aim && model.plays() && !model.under;
            if waiting.is_empty() {
                if !model.plays() && dice.roll(12) == 0 {
                    plan.push((near, dice.pick(&[Do::Play, Do::Play, Do::Play, Do::CueDown, Do::Out, Do::In, tempo])));
                    plan.push((near + hurry * 5, dice.pick(&[Do::Play, Do::CueUp, tempo])));
                }
                if aim && dice.roll(3) == 0 {
                    aimed = next;
                    let off = dice.pick(&[-15.0, -10.02, -9.98, -7.0, -3.0, -0.02, 0.0, 0.02, 2.0, 5.0, 14.0, 25.0]);
                    let at = (next as f64 + off * ms as f64) as u64;
                    let first = match (model.looping, model.mark) {
                        (Some(_), _) => dice.pick(&[Do::Exit, Do::Exit, tempo, tempo, Do::Play, Do::CueDown]),
                        (None, Some(_)) => dice.pick(&[Do::Out, Do::Out, Do::Out, Do::Out, tempo]),
                        _ => dice.pick(&[Do::Play, tempo, Do::In, Do::CueDown]),
                    };
                    let then = dice.pick(&[tempo, tempo, Do::Out, Do::Exit, Do::In, Do::Play]);
                    plan.extend([(at, first), (at + hurry, then)]);
                } else if (model.plays() || model.under) && dice.roll(if model.under { 12 } else { 25 }) == 0 {
                    let on = dice.roll(2) == 0;
                    let what =
                        [tempo, tempo, Do::In, Do::In, Do::Out, Do::Out, Do::Lock(on), Do::Quantize(on), Do::Play];
                    let more = [Do::CueDown, Do::CueUp, Do::Exit, Do::Play, tempo];
                    plan.push((near, if model.under && on { dice.pick(&more) } else { dice.pick(&what) }));
                }
            }
            if reports.is_empty() && n > quiet_until {
                let wants = if aim && aimed != next && dice.roll(3) > 0 {
                    aimed = next;
                    let off = dice.pick(&[-12.0, -9.5, -7.0, -5.0, -3.0, -1.0, 0.1, 2.0, 5.0, 9.0, 14.0]);
                    Some((next as f64 + off * ms as f64) as u64)
                } else {
                    (dice.roll(40) == 0 || model.under && dice.roll(8) == 0).then_some(near)
                };
                if let Some(at) = wants {
                    // The model doesn't know a blend that waits, or one that a move of the tempo makes longer.
                    let slow = |p: &&Pressed| !matches!(p.2, Do::In | Do::Lock(_) | Do::Quantize(_));
                    let after = take.presses.iter().rev().find(slow).map_or(0, |p| p.0 + 60 * ms + self.late);
                    // A Loop out that still waits counts like a loop: its late jump can make the next one wait.
                    let looped = model.looping.is_some() || waiting.iter().any(|p: &Pressed| p.2 == Do::Out);
                    let at = if model.under || !looped { at } else { at.max(after) };
                    touch += 1;
                    touch_at = at;
                    let all = gesture(&mut dice, self.card, wheel, touch, at);
                    let last = all[all.len() - 1].at;
                    quiet_until = last + dice.pick(&[1, 5, 12, 40, 200, 400, 900]) * ms;
                    for hand in &all {
                        deck.hand(*hand).unwrap();
                    }
                    take.hands.extend(&all);
                    reports.extend(all);
                }
            }
            for (at, what) in plan {
                let last = take.presses.last().map_or(0, |p: &Pressed| p.0);
                let mut at = at.max(n).max(last);
                // A loop from the first frames would blend with the silence before the track.
                if what == Do::In && model.place(n) < 12_000.0 {
                    continue;
                }
                // No hand presses a button of the loop and then another button within 30 ms.
                if !matches!(what, Do::Tempo(_) | Do::Lock(_) | Do::Quantize(_)) {
                    let of_loop = |p: &&Pressed| matches!(p.2, Do::In | Do::Out | Do::Exit);
                    at = at.max(take.presses.iter().rev().find(of_loop).map_or(0, |p| p.0 + 30 * ms + self.late));
                }
                // A Loop out at the very frame of a touch begins no jump any more. The model doesn't know that.
                if touch_at >= n {
                    at = at.max(touch_at + 1);
                }
                let press = (at, at.saturating_sub(self.late), what);
                // This deck reads directly. `again` presses the button of key lock too.
                if !matches!(what, Do::Lock(_)) {
                    deck.press(stamped(press, &track)).unwrap();
                }
                take.presses.push(press);
                waiting.push_back(press);
            }
            let (mut lap, mut under) = (model.lap, model.under);
            model.advance(n);
            take.said.push(say(&deck));
            take.wanted.push((
                model.state,
                model.place(n),
                model.under,
                model.cue as u64,
                model.mark.map(|m| m.0 as u64),
                model.looping.map(|l| (l.0 as u64, l.1)),
            ));
            let out = &mut take.sound[from..(from + 256).min(frames)];
            deck.render(out);
            while deck.take_back().is_some() {}
            for i in from..from + out.len() {
                let n = i as u64;
                model.advance(n);
                let mut busy = 0;
                if model.lap != lap {
                    let out = take.presses.iter().any(|p| p.2 == Do::Out && p.0 <= n && p.0 + 30 * ms > n);
                    // After a hand, the jump can be late, and its blend begins here.
                    let hand = (n.saturating_sub(2 * ms)..n).any(|x| take.under[x as usize]);
                    busy = if out || hand { 34 * ms } else { 5 * ms };
                    take.busy[i.saturating_sub(blend)..i].fill(true);
                }
                while let Some(press) = waiting.pop_front_if(|p: &mut Pressed| p.0 == n) {
                    model.press(n, press);
                    if !matches!(press.2, Do::Tempo(_) | Do::Lock(_) | Do::Quantize(_)) {
                        // The press can also cancel a jump whose blend has begun.
                        busy = 17 * ms;
                        take.busy[i.saturating_sub(blend)..i].fill(true);
                    }
                }
                let mut all = Vec::new();
                while let Some(hand) = reports.pop_front_if(|h| h.at == n) {
                    all.push(hand);
                }
                model.hands(n, &all);
                if model.jump.is_some() || model.under && !under && model.looping.is_some() {
                    busy = 12 * ms;
                    take.busy[i.saturating_sub(blend)..i].fill(true);
                }
                take.busy[i..i + busy as usize].fill(true);
                (lap, under) = (model.lap, model.under);
                model.record(n);
                take.places.push(model.place(n));
                take.real.push(model.real(n));
                take.under.push(model.under);
                // Without `smooth` the volume jumps, and the model only knows it between two frames.
                take.busy[i] |= model.under && model.way.is_raw();
                if !model.plays() && !model.under {
                    take.busy[i] = true;
                }
            }
        }
        // The blend of a jump after the last frame.
        take.busy[frames - blend..].fill(true);
        take
    }

    /// Plays a script again. The presses and reports come with the block in which they take effect.
    fn again(&self, track: &Loaded, take: &Take, wheel: Wheel, block: usize, lock: bool) -> (Vec<Frame>, Vec<Said>) {
        let mut deck = self.deck(track, lock, wheel);
        let mut sound = vec![SILENCE; take.sound.len()];
        let mut said = Vec::with_capacity(sound.len() / 256 + 2);
        let mut next = take.presses.iter().filter(|p| lock || !matches!(p.2, Do::Lock(_))).peekable();
        let mut hands = take.hands.iter().peekable();
        let mut wheels = take.wheels.iter().peekable();
        guard::forbid(|| {
            // The settings of the wheel count from the next block, so each 4096 frames a block begins in every size.
            for (big, part) in sound.chunks_mut(4096).enumerate() {
                if let Some((_, wheel)) = wheels.next_if(|w| w.0 == big as u64 * 4096) {
                    deck.set_wheel(*wheel);
                }
                for (i, out) in part.chunks_mut(block).enumerate() {
                    let from = big * 4096 + i * block;
                    if from.is_multiple_of(256) {
                        said.push(say(&deck));
                    }
                    let end = (from + out.len()) as u64;
                    while let Some(press) = next.next_if(|p| p.0 < end) {
                        deck.press(stamped(*press, track)).unwrap();
                    }
                    while let Some(hand) = hands.next_if(|h| h.at < end) {
                        deck.hand(*hand).unwrap();
                    }
                    deck.render(out);
                    while deck.take_back().is_some() {}
                }
            }
        });
        (sound, said)
    }
}

/// How far the sound is from a place of the turning track, in track frames, and its volume.
fn compare(frame: Frame, place: f64) -> (f64, f64) {
    let [x, y] = frame.map(f64::from);
    let turn = (y.atan2(x) / TAU - place / TURN).rem_euclid(1.0);
    (turn.min(1.0 - turn) * TURN, x.hypot(y))
}

fn first_wheel(seed: u64) -> Wheel {
    if seed.is_multiple_of(2) { Wheel::JOG } else { Wheel::TRACKPAD }
}

fn rooms() -> [Room; 6] {
    [
        Room { file: 44_100, card: 44_100, len: 130_000, gap: 20_671.875, late: 0 },
        Room { file: 44_100, card: 48_000, len: 130_000, gap: 20_671.875, late: 700 },
        Room { file: 48_000, card: 44_100, len: 130_000, gap: 10_000.25, late: 1300 },
        Room { file: 96_000, card: 44_100, len: 260_000, gap: 24_001.5, late: 700 },
        Room { file: 48_000, card: 48_000, len: 130_000, gap: 3000.125, late: 900 },
        Room { file: 88_200, card: 96_000, len: 260_000, gap: 41_343.75, late: 1500 },
    ]
}

/// Rules 55 to 60, 63 and 65 to 69, with 27 to 34, 41 and 77. The model above knows nothing of the engine. The deck must say
/// the place, the cue point and the loop that it calculates, and the sound must come from that place.
#[test]
fn the_place_follows_the_rules_with_a_hand_and_loops() {
    let mut bad = Vec::new();
    for (r, room) in rooms().iter().enumerate() {
        let (mut heard, mut loops, mut under) = (0, 0, 0);
        for seed in 0..12 {
            let take = room.improvise(seed * 7919 + r as u64, 6 * room.card as usize);
            if let Some(fault) = fault(room, &take, &mut heard, &mut loops, &mut under) {
                bad.push(format!("room {r} seed {seed} {fault}"));
            }
        }
        println!("room {r}: {heard} frames of sound, {under} blocks under a hand, {loops} of them in a loop");
    }
    assert!(bad.is_empty(), "{} faults\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}

/// The first moment at which the deck isn't where the model is.
fn fault(room: &Room, take: &Take, heard: &mut u64, loops: &mut u64, under: &mut u64) -> Option<String> {
    let ms = u64::from(room.card) / 1000;
    let near = |n: u64| {
        let presses: Vec<_> = take.presses.iter().filter(|p| p.0 + 9000 > n && p.0 < n + 300).collect();
        let hands: Vec<_> = take.hands.iter().filter(|h| h.at + 9000 > n && h.at < n + 300).collect();
        let ends: Vec<_> = hands.iter().filter(|h| !h.on || h.gone == 0.0).collect();
        format!("after {presses:?}, {} reports, {ends:?}", hands.len())
    };
    for (i, (got, wanted)) in take.said.iter().zip(&take.wanted).enumerate().skip(1) {
        let n = i as u64 * 256;
        // A way back or a late jump can wait for a blend. A press at this very frame hasn't come yet for the deck.
        let waits = |p: &Pressed| matches!(p.2, Do::Out | Do::Exit) && p.0 < n && p.0 + 25 * ms > n;
        if take.presses.iter().any(|p| waits(p) || p.0 == n) || take.hands.iter().any(|h| h.at == n) {
            continue;
        }
        *under += u64::from(wanted.2);
        *loops += u64::from(wanted.2 && wanted.5.is_some());
        // At normal play, the deck may say the last frame it made. A move of the tempo begins between two frames.
        let before = take.places[n as usize - 1];
        let mut off = (got.1 - wanted.1).abs().min(if wanted.2 { f64::MAX } else { (got.1 - before).abs() });
        // The late jump after a hand can come while the next one is already due, which then waits for it (rule 31).
        let chain = !wanted.2 && take.under[(n - (25 * ms).min(n)) as usize..n as usize].contains(&true);
        if let (true, Some((_, length))) = (chain, wanted.5) {
            off = off.min((got.1 - wanted.1 - length).abs());
        }
        let same = (got.0, got.2, got.3, got.4) == (wanted.0, wanted.2, wanted.3, wanted.4)
            && got.5.map(|l| l.0) == wanted.5.map(|l| l.0)
            && (got.5.map_or(0.0, |l| l.1) - wanted.5.map_or(0.0, |l| l.1)).abs() < 1e-6;
        if !same || off > 0.01 {
            return Some(format!("at {n}: {got:?}, not {wanted:?}, {}", near(n)));
        }
    }
    for i in 1..take.sound.len() - 1 {
        if take.busy[i] || take.real[i] < 400.0 || take.real[i] > room.len as f64 - 400.0 {
            continue;
        }
        let speed = (take.real[i + 1] - take.real[i - 1]) / 2.0 / f64::from(room.file) * f64::from(room.card);
        let volume = if take.under[i] { hand_volume(speed) } else { 1.0 };
        // A touch at the first frame of rest begins from a whole frame.
        let touched = take.hands.iter().any(|h| (i as u64..i as u64 + 2).contains(&h.at));
        if touched
            || !take.under[i - 1..=i + 1].iter().all(|u| *u == take.under[i])
            || volume < 0.05
            || speed.abs() > 6.0
        {
            continue;
        }
        *heard += 1;
        let (away, level) = compare(take.sound[i], take.real[i]);
        let late = away * 1000.0 / f64::from(room.file);
        if late > 0.1 || (level - volume).abs() > 0.01 {
            return Some(format!("sound at {i}: {late} ms off, level {level}, not {volume}, {}", near(i as u64)));
        }
    }
    None
}

/// Rules 55 and 70, and the fifth rule for the code that makes sound. The same presses and reports in blocks from 1 to
/// 4096 frames, with key lock, reserve no memory and give the same sound. Key lock moves nothing.
#[test]
fn blocks_and_key_lock_change_nothing_under_a_hand() {
    for (r, room) in rooms().iter().enumerate() {
        let music = room.loaded(Track::from_frames(room.file, &tracks::kicks(room.file, room.len, &room.beats())));
        for seed in 0..8 {
            let take = room.improvise(seed * 104_729 + r as u64, 6 * room.card as usize);
            let wheel = first_wheel(seed * 104_729 + r as u64);
            let whole = room.again(&music, &take, wheel, 4096, true);
            for block in [1, 64, 127, 256, 1000] {
                let other = room.again(&music, &take, wheel, block, true);
                let differs = whole.0.iter().zip(&other.0).position(|(a, b)| a != b);
                assert_eq!(differs, None, "room {r} seed {seed}, blocks of {block}");
                if block == 256 {
                    let differs = other.1.iter().zip(&take.said).position(|(a, b)| a != b);
                    let at = differs.unwrap_or(0);
                    let both = (other.1[at], take.said[at]);
                    assert_eq!(differs, None, "room {r} seed {seed}, key lock moved the track: {both:?}");
                }
            }
        }
    }
}

/// Rules 24, 63 and 64. The decoder is late, and the end isn't known yet. The hand goes in and out of what is decoded, with
/// loops and moves of the tempo. The deck must be at the same places as with the whole track.
#[test]
fn a_late_decoder_moves_nothing_under_a_hand() {
    let mut compared = 0;
    for (r, room) in rooms().iter().enumerate() {
        let sound = turning(room.len);
        for seed in 0..12 {
            let seed = seed * 15_485_863 + r as u64;
            let take = room.improvise(seed, 4 * room.card as usize);
            let mut dice = Dice(seed);
            let (mut writer, track) = Track::new(room.file, None);
            let mut ready = 2 * deck_core::CHUNK;
            writer.push(&sound[..ready]).unwrap();
            let track = room.loaded(track);
            let mut deck = room.deck(&track, false, first_wheel(seed));
            let mut presses = take.presses.iter().filter(|p| !matches!(p.2, Do::Lock(_))).peekable();
            let mut hands = take.hands.iter().peekable();
            let mut wheels = take.wheels.iter().peekable();
            let mut out = [SILENCE; 256];
            for (i, whole) in take.said.iter().enumerate() {
                let n = i as u64 * 256;
                if dice.roll(150) == 0 && ready + deck_core::CHUNK < room.len {
                    writer.push(&sound[ready..ready + deck_core::CHUNK]).unwrap();
                    ready += deck_core::CHUNK;
                }
                // Near the end the deck can't know what it knows with the whole track. A start waits for the decoder.
                let places = &take.places[n as usize..(n as usize + 256).min(take.places.len())];
                let starts = |p: &Pressed| matches!(p.2, Do::Play | Do::CueDown | Do::Load) && p.0 / 256 == i as u64;
                let far = |edge: usize| places.iter().any(|p| *p > edge as f64 - 7000.0);
                if far(room.len)
                    || far(ready) && take.presses.iter().any(starts)
                    || whole.5.is_some_and(|l| l.0 as f64 + l.1 > ready as f64)
                {
                    break;
                }
                let got = say(&deck);
                assert!(
                    (got.0, got.3, got.4, got.5) == (whole.0, whole.3, whole.4, whole.5)
                        && (got.1 - whole.1).abs() < 1e-6,
                    "room {r} seed {seed} at {n}, {ready} decoded: {got:?}, not {whole:?}, {:?}",
                    take.presses.iter().filter(|p| p.0 < n && p.0 + 20_000 > n).collect::<Vec<_>>()
                );
                compared += u64::from(whole.2 && far(ready));
                if let Some((_, wheel)) = wheels.next_if(|w| w.0 == n) {
                    deck.set_wheel(*wheel);
                }
                while let Some(press) = presses.next_if(|p| p.0 < n + 256) {
                    deck.press(stamped(*press, &track)).unwrap();
                }
                while let Some(hand) = hands.next_if(|h| h.at < n + 256) {
                    deck.hand(*hand).unwrap();
                }
                deck.render(&mut out);
                while deck.take_back().is_some() {}
            }
        }
    }
    println!("{compared} blocks under a hand where nothing is decoded");
    assert!(compared > 200, "only {compared} blocks");
}

/// Rules 58, 59, 65 and 69. Ten minutes of a set with a scratch almost every second, in loops and out of them, while the
/// tempo moves and key lock is on. No memory is reserved, and the deck stays within a thousandth of a frame of the sum.
#[test]
fn ten_minutes_with_hundreds_of_scratches() {
    let (file, card) = (44_100, 48_000);
    let piece = 5 * deck_core::CHUNK;
    let times = 13 * 60 * file as usize / piece;
    let room = Room { file, card, len: times * piece, gap: 20_480.0, late: 900 };
    let track = room.loaded(Track::repeating(file, &turning(piece), times));
    let wheel = Wheel::TRACKPAD;
    let mut deck = room.deck(&track, true, wheel);
    let mut model = Model::new(&room, wheel);
    let mut dice = Dice(11);
    let ms = u64::from(card) / 1000;
    let mut waiting: VecDeque<Pressed> = VecDeque::new();
    let mut reports: VecDeque<Hand> = VecDeque::new();
    let (mut touch, mut quiet, mut unsure, mut worst, mut loops) = (0, 0, 0, 0.0_f64, 0);
    let mut out = [SILENCE; 256];
    for n in (0..600 * u64::from(card)).step_by(256) {
        let near = n + 1 + dice.roll(255);
        let mut what = match dice.roll(400) {
            _ if n == 0 => Some(Do::Play),
            _ if !waiting.is_empty() || near < unsure => None,
            0..=5 => Some(Do::Tempo(dice.pick(&[-0.08, -0.02, 0.0, 0.013, 0.05, 0.1]))),
            6..=8 if model.looping.is_none() => Some(Do::In),
            9..=20 if model.mark.is_some() && model.place(n) > model.mark.unwrap().0 + 10_000.0 => Some(Do::Out),
            21..=22 if model.looping.is_some() => Some(Do::Exit),
            23 => Some(Do::Quantize(dice.roll(2) == 0)),
            _ => None,
        };
        // A touch waits until the blends of the buttons are over.
        if reports.is_empty() && what.is_none() && waiting.is_empty() && n > quiet.max(unsure) && dice.roll(60) == 0 {
            touch += 1;
            let all = gesture(&mut dice, card, wheel, touch, near);
            quiet = all[all.len() - 1].at + dice.pick(&[2, 30, 300, 900]) * ms;
            all.iter().for_each(|hand| deck.hand(*hand).unwrap());
            reports.extend(all);
        }
        if let Some(what) = what.take() {
            let press = (near, near.saturating_sub(room.late), what);
            deck.press(stamped(press, &track)).unwrap();
            waiting.push_back(press);
            unsure = near + 60 * ms;
        }
        guard::forbid(|| deck.render(&mut out));
        for i in n..n + 256 {
            model.advance(i);
            while let Some(press) = waiting.pop_front_if(|p: &mut Pressed| p.0 == i) {
                model.press(i, press);
            }
            let mut all = Vec::new();
            while let Some(hand) = reports.pop_front_if(|h| h.at == i) {
                all.push(hand);
            }
            model.hands(i, &all);
            model.record(i);
        }
        let end = n + 256;
        model.advance(end);
        let status = deck.status();
        assert_eq!(status.hand, model.under, "at {end}");
        assert_eq!(status.state, State::Playing, "at {end}");
        loops += u64::from(model.under && model.looping.is_some());
        if end > unsure {
            let error = (status.position - model.place(end)).abs();
            worst = worst.max(error);
            assert!(error < 0.001, "off by {error} at {end} after {touch} touches: {status:?}");
        }
    }
    let taken = model.taken;
    println!("{touch} touches, {loops} blocks of them in a loop, {taken} second parts cut, at most {worst} frames off");
    assert!(touch > 400 && loops > 1000 && taken > 5, "{touch} touches, {loops} in a loop, {taken} second parts cut");
}

/// Rules 29 and 69. A late Exit in a very short loop: the way back waits for the blend of another jump, and a hand comes at
/// each moment around it. If the way back never begins, the track stays on its lap, and a Cue finds what was heard there.
#[test]
fn a_touch_while_a_way_back_waits() {
    let room = Room { file: 48_000, card: 48_000, len: 200_000, gap: 20_000.0, late: 0 };
    let track = room.loaded(Track::from_frames(room.file, &turning(room.len)));
    let (mut waited, mut begun) = (0, 0);
    let mut bad = Vec::new();
    for length in [700_u64, 1100, 1500] {
        for exit in (0..length).step_by(97) {
            for touch in (0..1500).step_by(41) {
                let (out, late) = (40_000 + length, 1200);
                let exit = out + 5000 + exit;
                let touch = exit + touch;
                let mut deck = room.deck(&track, false, Wheel::JOG);
                let presses =
                    [(0, 0, Do::Play), (40_000, 40_000, Do::In), (out, out, Do::Out), (exit, exit - late, Do::Exit)];
                presses.iter().for_each(|p| deck.press(stamped(*p, &track)).unwrap());
                for (at, on) in [(touch, true), (touch + 6000, false)] {
                    deck.hand(Hand { touch: 1, at, gone: 0.0, on }).unwrap();
                }
                let cue_at = touch + 700;
                let heard = touch - 5;
                deck.press(stamped((cue_at, heard, Do::CueDown), &track)).unwrap();
                let mut places = vec![0.0; 1];
                let mut out = [SILENCE; 1];
                for _ in 0..cue_at + 2000 {
                    deck.render(&mut out);
                    places.push(deck.status().position);
                }
                // Where the position went over to the lap before.
                let from = exit as usize - 3;
                let back = (from..places.len() - 1).find(|i| places[i + 1] - places[*i] > length as f64 / 2.0);
                let place = places[heard as usize];
                let cue = deck.status().cue as f64;
                let laps = (cue - place) / length as f64;
                let ok = match back {
                    None => {
                        waited += 1;
                        laps.abs() * (length as f64) < 2.0
                    }
                    // It took place, so what was heard since the jump counts as places on the lap before.
                    Some(_) => {
                        begun += 1;
                        (laps - laps.round()).abs() * (length as f64) < 2.0 && laps > -0.5
                    }
                };
                if !ok {
                    bad.push(format!(
                        "length {length}, exit {exit}, touch {touch}: cue {cue}, heard {place}, back {back:?}"
                    ));
                }
            }
        }
    }
    println!("{waited} touches without a way back, {begun} with one");
    assert!(
        bad.is_empty() && waited > 50 && begun > 50,
        "{} faults\n{}",
        bad.len(),
        bad[..bad.len().min(12)].join("\n")
    );
}

/// Rules 57a and 59. Two or three devices one after another within milliseconds: a touch often comes while the hand before it
/// is still on, or while its way goes to its rest. The deck must be where the model is, paused and while it plays.
#[test]
fn other_devices_within_milliseconds_follow_the_rules() {
    let all = [Wheel::JOG, Wheel::TRACKPAD, Wheel { gap: 0.5, smooth: 0.0 }, Wheel { gap: 50.0, smooth: 50.0 }];
    let (mut taken, mut thirds, mut halves, mut worst) = (0, 0, 0, 0.0_f64);
    for (r, room) in rooms().iter().enumerate() {
        let track = room.loaded(Track::from_frames(room.file, &turning(room.len)));
        for seed in 0..40 {
            let mut dice = Dice(seed * 6_700_417 + r as u64);
            let first = dice.pick(&all);
            let (mut deck, mut model) = (room.deck(&track, false, first), Model::new(room, first));
            let ms = u64::from(room.card) / 1000;
            let mut reports: VecDeque<Hand> = VecDeque::new();
            // It begins in the middle, where no edge of the track is near.
            let middle = room.len as f64 / 2.0 / f64::from(room.file);
            let to_middle =
                [(0, middle, true), (1, middle, false)].map(|(at, gone, on)| Hand { touch: 1, at, gone, on });
            to_middle.iter().for_each(|hand| deck.hand(*hand).unwrap());
            reports.extend(to_middle);
            let (mut touch, mut next, mut place) = (1, 200 * ms, 0.0);
            let plays = (100 * ms, 100 * ms, Do::Play);
            if seed % 2 == 0 {
                deck.press(stamped(plays, &track)).unwrap();
            }
            let mut out = [SILENCE; 32];
            for n in (0..1200 * ms).step_by(out.len()) {
                if n >= next && reports.is_empty() {
                    let wheel = dice.pick(&all);
                    deck.set_wheel(wheel);
                    model.way.next = Some(wheel);
                    let (from, every) = (n + dice.roll(32), dice.pick(&[ms, 8 * ms, 13 * ms]));
                    // Back towards the middle, so that it stays there.
                    let speed = dice.pick(&[0.0, 0.2, 1.0, 1.0, 3.0]) * if place > 0.0 { -1.0 } else { 1.0 };
                    let last = from + dice.pick(&[1, 3, 10, 30, 80]) * ms;
                    touch += 1;
                    let gone = |at: u64| speed * (at - from) as f64 / f64::from(room.card);
                    let mut hands: Vec<_> = (from..=last).step_by(every as usize).collect();
                    hands.push(last);
                    let mut hands: Vec<_> =
                        hands.iter().map(|&at| Hand { touch, at, gone: gone(at), on: true }).collect();
                    // Without a release, the next touch ends this one.
                    if dice.roll(3) > 0 {
                        hands.push(Hand { touch, at: last, gone: gone(last), on: false });
                    }
                    hands.iter().for_each(|hand| deck.hand(*hand).unwrap());
                    reports.extend(hands);
                    place += gone(last);
                    next = last + dice.pick(&[0, 0, 1, 3, 10, 25, 70]) * ms;
                }
                guard::forbid(|| deck.render(&mut out));
                for i in n..n + out.len() as u64 {
                    model.advance(i);
                    if seed % 2 == 0 && i == plays.0 {
                        model.press(i, plays);
                    }
                    let mut now = Vec::new();
                    while let Some(hand) = reports.pop_front_if(|h| h.at == i) {
                        now.push(hand);
                    }
                    let new = now.iter().any(|h| h.on && h.touch > model.way.touch) && model.way.next.is_some();
                    thirds += u64::from(new && !model.way.old_rests(i));
                    let had = model.way.old.is_some();
                    model.hands(i, &now);
                    taken += u64::from(new && !had && model.way.old.is_some());
                    model.record(i);
                }
                let end = n + out.len() as u64;
                model.advance(end);
                let status = deck.status();
                let away = (status.position - model.place(end)).abs();
                // A paused deck comes to rest on a whole frame. From exactly between two of them, both are right.
                if away == 1.0 && !status.hand && !model.under && !model.plays() {
                    halves += 1;
                    break;
                }
                worst = worst.max(away);
                assert!(
                    away < 0.01 && status.hand == model.under,
                    "room {r} seed {seed} at {end}, touch {touch}: {status:?}, not {} {}",
                    model.place(end),
                    model.under
                );
            }
        }
    }
    println!(
        "{taken} hands taken over, {thirds} third devices while the first still moved, at most {worst} frames off"
    );
    assert!(taken > 500 && thirds > 500 && halves < 4, "{taken}, {thirds}, {halves}");
}
