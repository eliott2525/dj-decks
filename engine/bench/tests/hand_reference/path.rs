//! The path of the hand (rules 56 and 57), straight from the definition.

use deck_core::soft;

/// Rule 57: how long the speed of a hand that lets go while it moves takes to end.
pub const REST_MS: f64 = 20.0;

/// A hand that let go while it moved: when, and how fast it was, in seconds of music for each output frame.
#[derive(Debug, Clone, Copy)]
struct LetGo {
    at: f64,
    speed: f64,
}

/// Where the hand was at each moment, in seconds of music, all touches added up. Time is in output frames.
#[derive(Debug, Clone)]
pub struct Path {
    /// Both in output frames, with their fraction.
    pub gap: f64,
    pub smooth: f64,
    /// The reports: when, and where the hand was. The first one stands for all the time before any touch.
    points: Vec<(f64, f64)>,
    /// How long a hand that let go while it moved takes to rest, in output frames.
    pub rest: f64,
    let_go: Vec<LetGo>,
}

impl Path {
    /// `room` reports are kept without reserving memory again.
    pub fn new(gap: f64, smooth: f64, room: usize) -> Path {
        let mut points = Vec::with_capacity(room);
        points.push((f64::NEG_INFINITY, 0.0));
        Path { gap, smooth, points, rest: 0.0, let_go: Vec::with_capacity(room) }
    }

    /// The hand is at `total` at output frame `at`. Rule 55: of two reports at the same frame, the last one counts.
    pub fn report(&mut self, at: u64, total: f64) {
        self.points.pop_if(|last| last.0 == at as f64);
        self.points.push((at as f64, total));
    }

    /// The hand lets go at `total` at output frame `at`. Rule 57: the last `gap` before that is one straight line, whatever
    /// was reported in it, and the speed of that line takes `rest` to end. Says whether the hand moved.
    pub fn let_go(&mut self, at: u64, total: f64) -> bool {
        let at = at as f64;
        let begins = at - self.gap;
        let i = self.before(begins);
        let (from, (was, leaves, _)) = (self.at(begins), self.piece(i));
        self.points.truncate(i + 1);
        if leaves > self.points[i].0 && leaves < begins {
            // The way up to there stays as it was: still, and then moving.
            self.points.push((leaves, was));
        }
        if begins > self.last_report().0 {
            self.points.push((begins, from));
        }
        self.points.push((at, total));
        // An earlier release in that time was only reported in between: the path no longer has its end.
        self.let_go.retain(|hand| hand.at <= begins);
        self.let_go.push(LetGo { at, speed: (total - from) / self.gap });
        self.let_go.pop_if(|hand| hand.speed == 0.0).is_none()
    }

    /// Rule 59: how fast the averaged path is `gap` after a hand that lets go now, at `at`, and how long that speed takes to
    /// end. In seconds of music for each output frame, and in output frames.
    pub fn speed_let_go(&self, at: u64) -> (f64, f64) {
        let at = at as f64;
        let begin = at - self.smooth;
        let average = if self.smooth == 0.0 {
            // The speed just before, and not the one after the corner.
            self.pieces(at - self.gap, at).last().map_or(0.0, |(from, to)| (self.at(to) - self.at(from)) / (to - from))
        } else {
            self.average_from(begin, at)
        };
        let earlier: f64 =
            self.let_go.iter().filter(|hand| hand.at < at).map(|hand| self.adds(hand, at - hand.at)).sum();
        let moved = self.let_go.last().is_some_and(|hand| hand.at == at);
        (average + earlier, if moved { self.rest } else { self.smooth })
    }

    /// Whether an earlier hand still moves the track `gap` after `at`, and none let go at `at` while it moved. Then the rules
    /// don't say how long the speed takes to end.
    pub fn glides_from_before(&self, at: u64) -> bool {
        let at = at as f64;
        self.let_go.iter().any(|hand| at < hand.at + self.rest) && self.let_go.iter().all(|hand| hand.at < at)
    }

    /// A mistake: only the way from the last report to the release counts.
    pub fn let_go_after_last_report(&mut self, at: u64, total: f64) {
        self.report(at, total);
        if let [.., (from, before), (at, total)] = self.points[..]
            && at - from <= self.gap
            && total != before
        {
            self.let_go.push(LetGo { at, speed: (total - before) / (at - from) });
        }
    }

    /// Whether the end of a movement that was let go still sounds at output frame `n`.
    pub fn runs_down(&self, n: u64) -> bool {
        self.let_go.iter().any(|hand| (n as f64) < hand.at + self.gap + self.rest)
    }

    /// How much further the track goes until output frame `n`, because the speed ends over `rest` and not over `smooth`.
    fn further(&self, n: u64) -> f64 {
        let one = |hand: &LetGo| {
            let since = (n as f64 - hand.at - self.gap).max(0.0);
            if since >= self.rest {
                return hand.speed * (self.rest - self.smooth) / 2.0;
            }
            // What is missing after `since` when a speed of 1 ends over `over`: the surface under `soft`.
            let missing = |over: f64| {
                let x = if over == 0.0 { 1.0 } else { (since / over).min(1.0) };
                over * (2.5 * x.powi(4) - 3.0 * x.powi(5) + x.powi(6)) + since - x * over
            };
            hand.speed * (missing(self.smooth) - missing(self.rest))
        };
        self.let_go.iter().map(one).sum()
    }

    /// The speed that belongs to [`Path::further`].
    fn faster(&self, n: u64) -> f64 {
        self.let_go.iter().map(|hand| self.adds(hand, n as f64 - hand.at - self.gap)).sum()
    }

    /// How much faster the track is because of this one, `since` output frames after its speed began to go.
    fn adds(&self, hand: &LetGo, since: f64) -> f64 {
        let left = |over: f64| match since {
            _ if since < 0.0 => 1.0,
            _ if since >= over => 0.0,
            _ => 1.0 - soft(since / over),
        };
        hand.speed * (left(self.rest) - left(self.smooth))
    }

    /// Another sound card, with `ratio` times as many output frames in a second. The times are counted from `now`.
    pub fn other_rate(&mut self, now: u64, ratio: f64) {
        let moved = |at: f64| now as f64 + (at - now as f64) * ratio;
        self.points.iter_mut().for_each(|point| point.0 = moved(point.0));
        for hand in &mut self.let_go {
            *hand = LetGo { at: moved(hand.at), speed: hand.speed / ratio };
        }
        self.gap *= ratio;
        self.smooth *= ratio;
        self.rest *= ratio;
    }

    /// As if no hand had ever been there.
    pub fn clear(&mut self) {
        let total = self.last();
        self.let_go.clear();
        self.points.clear();
        self.points.push((f64::NEG_INFINITY, total));
    }

    /// The hand stands where its last report was, and has always been there.
    pub fn forget(&mut self) {
        self.stand(self.last_report());
    }

    /// The hand is at one place at all times, and this was its last report.
    pub fn stand(&mut self, (at, total): (f64, f64)) {
        self.let_go.clear();
        self.points.clear();
        self.points.push((f64::NEG_INFINITY, total));
        self.points.push((at, total));
    }

    /// When the last report was, and where the hand was then.
    pub fn last_report(&self) -> (f64, f64) {
        self.points[self.points.len() - 1]
    }

    /// Where the hand is after its last report.
    pub fn last(&self) -> f64 {
        self.points[self.points.len() - 1].1
    }

    /// Whether the track no longer moves at output frame `n`: the last movement ended at least `gap` and `smooth` ago, or
    /// `gap` and `rest` if it was let go.
    pub fn rests(&self, n: u64) -> bool {
        let last_move = self.points.windows(2).rev().find(|two| two[0].1 != two[1].1);
        last_move.is_none_or(|two| n as f64 >= two[1].0 + self.gap + self.smooth) && !self.runs_down(n)
    }

    /// The report before `time`, and the moment from which the hand moves to the next one.
    fn piece(&self, i: usize) -> (f64, f64, Option<(f64, f64)>) {
        let (at, total) = self.points[i];
        let next = self.points.get(i + 1).copied();
        // Rule 56: reports that are near each other are joined by a straight line. If they are further apart, the hand
        // is still until `gap` before the second one.
        let leaves = next.map_or(f64::INFINITY, |next| at.max(next.0 - self.gap));
        (total, leaves, next)
    }

    fn before(&self, time: f64) -> usize {
        self.points.iter().rposition(|point| point.0 <= time).unwrap_or(0)
    }

    /// Rule 56: where the hand was at `time`.
    pub fn at(&self, time: f64) -> f64 {
        let (total, leaves, next) = self.piece(self.before(time));
        match next {
            Some((arrives, to)) if time > leaves => total + (to - total) * (time - leaves) / (arrives - leaves),
            _ => total,
        }
    }

    /// The straight pieces of the path from `begin` to `end`: from when to when.
    fn pieces(&self, begin: f64, end: f64) -> impl Iterator<Item = (f64, f64)> {
        (self.before(begin)..self.points.len())
            .flat_map(|i| {
                let (_, leaves, next) = self.piece(i);
                [(self.points[i].0, leaves), (leaves, next.map_or(f64::INFINITY, |next| next.0))]
            })
            .map(move |(from, to)| (from.max(begin), to.min(end)))
            .filter(|(from, to)| from < to)
    }

    /// Rule 57: where the track is at output frame `n`, with what it goes further after a hand that let go.
    pub fn heard(&self, n: u64) -> f64 {
        self.average(n) + self.further(n)
    }

    /// The average of the path over `smooth`, which ended `gap` before output frame `n`. The middle counts most.
    fn average(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        if self.smooth == 0.0 {
            return self.at(end);
        }
        let begin = end - self.smooth;
        let weight = |time: f64| {
            let x = (time - begin) / self.smooth;
            30.0 * x * x * (1.0 - x) * (1.0 - x)
        };
        // Counted from the first place, so that a hand at rest gives exactly the place where it rests.
        let first = self.at(begin);
        let mut sum = 0.0;
        for (from, to) in self.pieces(begin, end) {
            // On a straight piece, the weight times the place is a curve of the fifth degree. Three points, at these
            // distances from the middle and with these shares, give its exact average (Gauss and Legendre).
            let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
            for (away, share) in [(-0.6_f64.sqrt(), 5.0 / 18.0), (0.0, 8.0 / 18.0), (0.6_f64.sqrt(), 5.0 / 18.0)] {
                let time = middle + away * half;
                sum += share * weight(time) * (self.at(time) - first) * (to - from);
            }
        }
        first + sum / self.smooth
    }

    /// How fast [`Path::heard`] moves at output frame `n`, in seconds of music for each output frame.
    pub fn speed(&self, n: u64) -> f64 {
        self.average_speed(n) + self.faster(n)
    }

    /// The average of the speeds of the straight pieces. The weights from one moment to another add up to the difference of `soft`.
    fn average_speed(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        if self.smooth == 0.0 {
            return self.at(end + 1.0) - self.at(end);
        }
        self.average_from(end - self.smooth, end)
    }

    fn average_from(&self, begin: f64, end: f64) -> f64 {
        self.pieces(begin, end)
            .map(|(from, to)| {
                let share = soft((to - begin) / self.smooth) - soft((from - begin) / self.smooth);
                (self.at(to) - self.at(from)) / (to - from) * share
            })
            .sum()
    }
}
