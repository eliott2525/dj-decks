//! The path of the hand (rules 56 and 57), straight from the definition.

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

    /// Rule 68: as if no hand had ever been there.
    pub fn forget(&mut self) {
        self.points.truncate(1);
    }

    /// Where the hand is after its last report.
    pub fn last(&self) -> f64 {
        self.points[self.points.len() - 1].1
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

    /// Rule 57: the average of the path over `smooth`, which ended `gap` before output frame `n`. It is the surface under
    /// the path, one straight piece after the other, divided by the time.
    pub fn heard(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        if self.smooth == 0.0 {
            return self.at(end);
        }
        let begin = end - self.smooth;
        // Counted from the first place, so that a hand at rest gives exactly the place where it rests.
        let first = self.at(begin);
        let mut surface = 0.0;
        for i in self.before(begin)..self.points.len() {
            let (_, leaves, next) = self.piece(i);
            let arrives = next.map_or(f64::INFINITY, |next| next.0);
            for (from, to) in [(self.points[i].0, leaves), (leaves, arrives)] {
                let (from, to) = (from.max(begin), to.min(end));
                if from < to {
                    // The middle of a straight piece is its average.
                    surface += (self.at((from + to) / 2.0) - first) * (to - from);
                }
            }
        }
        first + surface / self.smooth
    }

    /// How fast [`Path::heard`] moves at output frame `n`, in seconds of music for each output frame.
    pub fn speed(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        if self.smooth == 0.0 {
            return self.at(end + 1.0) - self.at(end);
        }
        (self.at(end) - self.at(end - self.smooth)) / self.smooth
    }
}
