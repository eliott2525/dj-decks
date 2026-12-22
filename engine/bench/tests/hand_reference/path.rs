//! The path of the hand (rules 56 and 57), straight from the definition.

use deck_core::soft;

/// Where the hand was at each moment, in seconds of music, all touches added up. Time is in output frames.
#[derive(Debug, Clone)]
pub struct Path {
    /// Both in output frames, with their fraction.
    pub gap: f64,
    pub smooth: f64,
    /// The reports: when, and where the hand was. The first one stands for all the time before any touch.
    points: Vec<(f64, f64)>,
}

impl Path {
    /// `room` reports are kept without reserving memory again.
    pub fn new(gap: f64, smooth: f64, room: usize) -> Path {
        let mut points = Vec::with_capacity(room);
        points.push((f64::NEG_INFINITY, 0.0));
        Path { gap, smooth, points }
    }

    /// The hand is at `total` at output frame `at`. Rule 55: of two reports at the same frame, the last one counts.
    pub fn report(&mut self, at: u64, total: f64) {
        self.points.pop_if(|last| last.0 == at as f64);
        self.points.push((at as f64, total));
    }

    /// As if no hand had ever been there.
    pub fn clear(&mut self) {
        let total = self.last();
        self.points.clear();
        self.points.push((f64::NEG_INFINITY, total));
    }

    /// The hand stands where its last report was, and has always been there.
    pub fn forget(&mut self) {
        self.stand(self.last_report());
    }

    /// The hand is at one place at all times, and this was its last report.
    pub fn stand(&mut self, (at, total): (f64, f64)) {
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

    /// Whether the average no longer moves at output frame `n`: the last movement ended at least `gap` and `smooth` ago.
    pub fn rests(&self, n: u64) -> bool {
        let last_move = self.points.windows(2).rev().find(|two| two[0].1 != two[1].1);
        last_move.is_none_or(|two| n as f64 >= two[1].0 + self.gap + self.smooth)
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

    /// Rule 57: the average of the path over `smooth`, which ended `gap` before output frame `n`. The middle counts most.
    pub fn heard(&self, n: u64) -> f64 {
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

    /// How fast [`Path::heard`] moves at output frame `n`, in seconds of music for each output frame: the average of the
    /// speeds of the straight pieces. The weights from one moment to another add up to the difference of `soft`.
    pub fn speed(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        if self.smooth == 0.0 {
            return self.at(end + 1.0) - self.at(end);
        }
        let begin = end - self.smooth;
        self.pieces(begin, end)
            .map(|(from, to)| {
                let share = soft((to - begin) / self.smooth) - soft((from - begin) / self.smooth);
                (self.at(to) - self.at(from)) / (to - from) * share
            })
            .sum()
    }
}
