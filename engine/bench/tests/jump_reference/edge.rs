//! The path of the edge of the wheel (rule 84): rules 56 and 57 without touches and releases. Time is in output frames, and
//! the way in seconds of music.

use deck_core::{GONE_MAX, Nudge, Wheel, soft};

/// What the reports say, and the two times of the device.
#[derive(Debug, Clone)]
pub struct Edge {
    gap: f64,
    smooth: f64,
    /// When, and how far in all. The first one stands for the time before any report.
    reports: Vec<(f64, f64)>,
}

impl Edge {
    pub fn new(wheel: Wheel, rate: u32, room: usize) -> Edge {
        let mut reports = Vec::with_capacity(room + 1);
        reports.push((f64::NEG_INFINITY, 0.0));
        let mut edge = Edge { gap: 0.0, smooth: 0.0, reports };
        edge.set(wheel, rate);
        edge
    }

    pub fn set(&mut self, wheel: Wheel, rate: u32) {
        self.gap = wheel.gap * f64::from(rate) / 1000.0;
        self.smooth = wheel.smooth * f64::from(rate) / 1000.0;
    }

    pub fn report(&mut self, nudge: Nudge) {
        let at = nudge.at as f64;
        // Rule 55: of two at the same frame, the last one counts.
        self.reports.pop_if(|last| last.0 == at);
        self.reports.push((at, nudge.gone.clamp(-GONE_MAX, GONE_MAX)));
    }

    /// The straight pieces of the path between two moments: from when to when, and from where to where.
    fn pieces(&self, begin: f64, end: f64) -> impl Iterator<Item = [(f64, f64); 2]> {
        let first = self.reports.iter().rposition(|report| report.0 <= begin).unwrap_or(0);
        (first..self.reports.len()).flat_map(move |i| {
            let (at, gone) = self.reports[i];
            let next = self.reports.get(i + 1).copied().unwrap_or((f64::INFINITY, gone));
            // Rule 56: straight when they are near each other, and still until `gap` before the second one when not.
            let leaves = if next.0 == f64::INFINITY { f64::INFINITY } else { at.max(next.0 - self.gap) };
            let place = move |time: f64| {
                if time <= leaves { gone } else { gone + (next.1 - gone) * (time - leaves) / (next.0 - leaves) }
            };
            [(at, leaves), (leaves, next.0)].into_iter().filter_map(move |(from, to)| {
                let (from, to) = (from.max(begin), to.min(end));
                (from < to).then(|| [(from, place(from)), (to, place(to))])
            })
        })
    }

    /// Rule 57: the average over `smooth`, which ended `gap` ago.
    pub fn heard(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        let begin = end - self.smooth;
        let weight = |time: f64| {
            let x = (time - begin) / self.smooth;
            30.0 * x * x * (1.0 - x) * (1.0 - x)
        };
        let mut first = None;
        let mut sum = 0.0;
        for [(from, a), (to, b)] in self.pieces(begin, end) {
            let first = *first.get_or_insert(a);
            // The weight times the way is a curve of the fifth degree, and three points give its exact surface.
            for (x, share) in [(0.5 - 0.15_f64.sqrt(), 5.0), (0.5, 8.0), (0.5 + 0.15_f64.sqrt(), 5.0)] {
                sum += share / 18.0 * (to - from) * weight(from + x * (to - from)) * (a - first + x * (b - a));
            }
        }
        first.unwrap_or(0.0) + sum / self.smooth
    }

    /// How fast [`Edge::heard`] moves, in seconds of music for each output frame.
    pub fn speed(&self, n: u64) -> f64 {
        let end = n as f64 - self.gap;
        let begin = end - self.smooth;
        let part = |time: f64| soft((time - begin) / self.smooth);
        self.pieces(begin, end).map(|[(from, a), (to, b)]| (b - a) / (to - from) * (part(to) - part(from))).sum()
    }

    /// Whether a movement of the last `gap` and `smooth` before output frame `n` isn't heard to its end yet.
    pub fn moves(&self, n: u64) -> bool {
        let now = n as f64;
        self.reports.windows(2).any(|two| two[1].0 + self.gap + self.smooth > now && two[0].1 != two[1].1)
    }

    pub fn used(&self) -> bool {
        self.reports.len() > 1
    }
}
