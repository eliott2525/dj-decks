//! Uses what a listener heard: to choose between grids, and to find the first beat of the bar.

use crate::grid::Line;

/// What a listener that knows music hears at each moment of a track. It knows which beat is the first one of a bar, but
/// its times are only good to about 20 ms. So it chooses between our grids, and never moves one.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    /// Numbers per second in the lists.
    pub rate: f64,
    /// How likely it is that a beat is here. 0 means as likely as not, and above 0 is more likely.
    pub beat: Vec<f32>,
    /// The same for the first beat of a bar.
    pub first: Vec<f32>,
}

/// What we know about the first beat of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    /// Nobody listened, or nothing was heard. The grid starts on any beat.
    Unknown,
    /// The grid starts on the first beat of a bar of four.
    Sure,
    /// The grid starts on the best guess. Another beat is nearly as likely, or it changes on the way.
    Unsure,
    /// The bars seem to have this many beats, and not four. The grid starts on any beat.
    Other(usize),
}

/// A beat that was heard this close to a line of the grid, in seconds, is that beat.
const NEAR: f64 = 0.045;
/// Beats in a bar.
const BAR: usize = 4;
/// The second-best beat of the bar must have fewer votes than this part of the best one. A wrong first beat is the worst
/// mistake, so this is strict.
const CLOSE: f64 = 0.3;
/// The count has shifted in a part of the track where our first beat has fewer votes than this part of another one.
const SHIFTED: f64 = 0.5;
/// The track is looked at in this many parts.
const PARTS: usize = 8;

/// A grid in seconds.
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub first: f64,
    pub gap: f64,
}

impl Grid {
    /// `rate` is the number of steps per second of the line.
    pub fn of(line: Line, rate: f64) -> Grid {
        Grid { first: line.first / rate, gap: line.gap / rate }
    }
}

impl Heard {
    /// From 0 to 1: how likely it was heard at this time.
    fn at(&self, list: &[f32], time: f64) -> f64 {
        let from = ((time - NEAR) * self.rate).ceil().max(0.0) as usize;
        let to = (((time + NEAR) * self.rate).floor() + 1.0).max(0.0) as usize;
        let window = list.get(from..to.min(list.len())).unwrap_or(&[]);
        let most = window.iter().copied().fold(-50.0_f32, f32::max);
        1.0 / (1.0 + f64::from(-most).exp())
    }

    fn seconds(&self) -> f64 {
        self.beat.len() as f64 / self.rate
    }

    /// The times of all beats that were heard.
    pub fn beats(&self) -> Vec<f64> {
        let high = |i: usize| {
            let x = self.beat[i];
            let around = &self.beat[i.saturating_sub(3)..(i + 4).min(self.beat.len())];
            // Of two equal ones side by side, the first counts.
            x > 0.0 && around.iter().all(|y| *y <= x) && (i == 0 || self.beat[i - 1] < x)
        };
        (0..self.beat.len()).filter(|i| high(*i)).map(|i| i as f64 / self.rate).collect()
    }

    /// From 0 to 1: how well the grid and the beats that were heard are the same. `beats` is the answer of
    /// [`Heard::beats`]. Someone may count half or twice as many beats as the grid has. That is still the same grid.
    pub fn agrees(&self, beats: &[f64], grid: Grid) -> f64 {
        // Long parts where nobody hears a beat say nothing.
        let count = ((self.seconds() - grid.first) / grid.gap).max(0.0) as usize;
        let mut busy = vec![false; count / 8 + 1];
        for beat in beats {
            let n = ((beat - grid.first) / grid.gap).round().max(0.0) as usize;
            if let Some(busy) = busy.get_mut(n / 8) {
                *busy = true;
            }
        }
        let heard: Vec<(usize, f64)> = (0..count)
            .filter(|n| busy[n / 8])
            .map(|n| (n, self.at(&self.beat, grid.first + n as f64 * grid.gap)))
            .collect();
        if heard.is_empty() {
            return 0.0;
        }
        let half = |odd: usize| {
            let list = || heard.iter().filter(|(n, _)| n % 2 == odd).map(|(_, p)| p);
            list().sum::<f64>() / list().count().max(1) as f64
        };
        // How many lines of the grid were heard: all of them, or every second one.
        let (all, second) = ((half(0) + half(1)) / 2.0, half(0).max(half(1)));
        // How many of the beats that were heard are on the grid, or on the grid and halfway between its lines.
        let on = |gap: f64| {
            let off = |beat: &&f64| {
                let off = (**beat - grid.first).rem_euclid(gap);
                off.min(gap - off) <= NEAR.min(gap / 4.0)
            };
            beats.iter().filter(off).count() as f64 / beats.len().max(1) as f64
        };
        let (on_line, on_half) = (on(grid.gap), on(grid.gap / 2.0));
        let both = |a: f64, b: f64| 2.0 * a * b / (a + b).max(1e-9);
        both(all, on_line).max(0.95 * both(second, on_line)).max(0.95 * both(all, on_half))
    }

    /// Counts which beat of four the listener calls the first one, and gives its number from 0 to 3.
    pub fn bar(&self, grid: Grid) -> (Bar, usize) {
        let count = ((self.seconds() - grid.first) / grid.gap).ceil().max(0.0) as usize;
        let votes: Vec<f64> = (0..count).map(|n| self.at(&self.first, grid.first + n as f64 * grid.gap)).collect();
        let sums = |votes: &[f64], start: usize, bar: usize| {
            let mut sums = vec![0.0; bar];
            for (i, vote) in votes.iter().enumerate() {
                sums[(start + i) % bar] += vote;
            }
            sums
        };
        let best = |sums: &[f64]| (0..sums.len()).max_by(|a, b| sums[*a].total_cmp(&sums[*b])).unwrap_or(0);
        let all: f64 = votes.iter().sum();
        // Two bars are the least that can be called a count.
        if all < 2.0 {
            return (Bar::Unknown, 0);
        }
        // The part of the votes that the best beat of the bar gets, if a bar has this many beats.
        let share = |bar: usize| {
            let sums = sums(&votes, 0, bar);
            sums[best(&sums)] / all
        };
        if let Some(other) = [3, 5, 7].into_iter().find(|bar| share(*bar) > share(BAR) && share(*bar) > 0.6) {
            return (Bar::Other(other), 0);
        }
        let list = sums(&votes, 0, BAR);
        let first = best(&list);
        let second = (0..BAR).filter(|i| *i != first).map(|i| list[i]).fold(0.0, f64::max);
        // In a part of the track where another beat clearly wins, the count has shifted.
        let size = count.div_ceil(PARTS).max(1);
        let shifted = votes.chunks(size).enumerate().filter(|(i, part)| {
            let list = sums(part, i * size, BAR);
            let here = best(&list);
            here != first && list[here] >= 2.0 && list[first] < SHIFTED * list[here]
        });
        let sure = second < CLOSE * list[first] && shifted.count() == 0;
        (if sure { Bar::Sure } else { Bar::Unsure }, first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beats every half second, the first one at 0.2 s. `first` says which of them start a bar.
    fn heard(first: impl Fn(usize) -> bool) -> Heard {
        let mut heard = Heard { rate: 50.0, beat: vec![-8.0; 6000], first: vec![-8.0; 6000] };
        for n in 0..239 {
            let i = 10 + 25 * n;
            heard.beat[i] = 6.0;
            heard.first[i] = if first(n) { 5.0 } else { -5.0 };
        }
        heard
    }

    const GRID: Grid = Grid { first: 0.19, gap: 0.5 };

    #[test]
    fn the_right_grid_agrees_and_others_do_not() {
        let heard = heard(|n| n % 4 == 0);
        let beats = heard.beats();
        assert_eq!(beats.len(), 239);
        let agrees = |first: f64, gap: f64| heard.agrees(&beats, Grid { first, gap });
        assert!(agrees(0.19, 0.5) > 0.98);
        // Twice and half as fast is the same grid for a dancer.
        assert!(agrees(0.19, 0.25) > 0.9);
        assert!(agrees(0.19, 1.0) > 0.9);
        // Between the beats, and at 3/4 and 4/3 of the tempo.
        assert!(agrees(0.44, 0.5) < 0.1);
        assert!(agrees(0.19, 0.5 * 4.0 / 3.0) < 0.6);
        assert!(agrees(0.19, 0.5 * 3.0 / 4.0) < 0.6);
    }

    #[test]
    fn counts_the_first_beat_of_the_bar() {
        assert_eq!(heard(|n| n % 4 == 2).bar(GRID), (Bar::Sure, 2));
        assert_eq!(heard(|n| n % 3 == 1).bar(GRID).0, Bar::Other(3));
        assert_eq!(heard(|_| false).bar(GRID).0, Bar::Unknown);
        // Two beats of the bar are the first one equally often.
        assert_eq!(heard(|n| n % 2 == 0).bar(GRID).0, Bar::Unsure);
        // One beat too many in the middle of the track.
        assert_eq!(heard(|n| if n < 160 { n % 4 == 1 } else { n % 4 == 2 }).bar(GRID), (Bar::Unsure, 1));
    }
}
