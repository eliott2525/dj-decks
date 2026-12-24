//! Puts a grid exactly on the starts of the drums.

use crate::loudness::Loudness;

/// A drum gets loud within this time. In steps of 1 ms.
const RISE: usize = 8;
/// How long a loud moment is remembered, so that the waves of a deep note don't look like new starts. One wave of 40 Hz
/// has two loud moments, 12.5 ms apart.
const HOLD: usize = 14;
/// A drum starts where its rise has done this part of its way.
const START: f32 = 0.15;

/// Where drums start, and how strongly.
pub struct Starts {
    /// Loudness that rises at once and stays for a moment.
    held: Vec<f32>,
    /// How much `held` grows in the next [`RISE`] steps.
    rise: Vec<f32>,
}

/// Only how strongly something starts at each moment. That takes half the memory of [`Starts`].
pub struct Rises(Vec<f32>);

impl Rises {
    pub fn of(list: &[f32]) -> Rises {
        Rises(rise(&hold(list, HOLD)))
    }

    /// The strongest start between two places.
    pub fn strongest(&self, from: f64, to: f64) -> f32 {
        // The steepest rise is seen about half a rise before the start.
        let [from, to] = [from, to].map(|x| ((x - RISE as f64 / 2.0).max(0.0) as usize).min(self.0.len()));
        self.0[from..to.max(from)].iter().fold(0.0, |a, b| a.max(*b))
    }
}

/// How much the loudness grows in the next [`RISE`] steps, at each step.
fn rise(held: &[f32]) -> Vec<f32> {
    (0..held.len()).map(|i| (held[(i + RISE).min(held.len() - 1)] - held[i]).max(0.0)).collect()
}

/// One drum: the time of its start in steps, and how much louder it gets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub at: f64,
    pub strength: f32,
}

impl Starts {
    pub fn of(list: &[f32]) -> Starts {
        let held = hold(list, HOLD);
        Starts { rise: rise(&held), held }
    }

    /// How long the track is, in steps.
    pub fn steps(&self) -> usize {
        self.rise.len()
    }

    /// The loudness at a place between two steps.
    fn held_at(&self, place: f64) -> f32 {
        let place = place.max(0.0);
        let i = place as usize;
        let get = |i: usize| self.held.get(i).copied().unwrap_or(0.0);
        get(i) + (place.fract() as f32) * (get(i + 1) - get(i))
    }

    /// The strongest start at most `reach` steps from `place`.
    pub fn near(&self, place: f64, reach: f64) -> Option<Hit> {
        let from = (place - reach - RISE as f64 / 2.0).floor().max(0.0) as usize;
        let to = ((place + reach - RISE as f64 / 2.0).ceil().max(0.0) as usize).min(self.rise.len());
        let window = self.rise.get(from..to)?;
        let (i, &strength) = window.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(&a.0)))?;
        if strength <= 0.0 {
            return None;
        }
        let i = from + i;
        // From the quietest moment just before, up to where the rise has begun for sure.
        let base = self.held[i];
        let line = base + START * (self.held[(i + RISE).min(self.held.len() - 1)] - base);
        let above = (i..=i + RISE).find(|&j| self.held.get(j).is_some_and(|x| *x > line))?;
        if above == 0 {
            return Some(Hit { at: 0.0, strength });
        }
        let (a, b) = (self.held[above - 1], self.held[above]);
        // The step before the line, and the part of the next one: a step that begins with the drum is nearly full.
        let part = if b > a { f64::from((line - a).max(0.0) / (b - a)) } else { 0.0 };
        Some(Hit { at: above as f64 + part, strength })
    }

    /// All starts of the track that are at least this strong.
    pub fn all(&self, least: f32) -> Vec<Hit> {
        const APART: usize = 20;
        let strongest = |i: usize| {
            let around = &self.rise[i.saturating_sub(APART)..(i + APART).min(self.rise.len())];
            around.iter().all(|x| *x <= self.rise[i])
        };
        let tops = (0..self.rise.len()).filter(|i| self.rise[*i] >= least && strongest(*i));
        let mut hits: Vec<Hit> = tops.filter_map(|i| self.near((i + RISE / 2) as f64, 1.0)).collect();
        // Two steps that are equally strong are one start.
        hits.dedup_by(|b, a| b.at - a.at < APART as f64);
        hits
    }

    /// The best places for the first beat of a grid with this gap. The kicks aren't always the first of them: a bass
    /// between the kicks also comes once in each beat.
    pub fn places(&self, gap: f64) -> Vec<f64> {
        const BIN: usize = 10;
        const COUNT: usize = 6;
        const APART: f64 = 30.0;
        // The loudest of a few steps, because the gap isn't exact yet.
        let coarse: Vec<f32> = self.rise.chunks(BIN).map(|c| c.iter().fold(0.0_f32, |a, b| a.max(*b))).collect();
        let sum = |first: f64| -> f64 {
            let count = ((self.rise.len() as f64 - first) / gap).max(0.0) as usize;
            (0..count).filter_map(|n| coarse.get((first + n as f64 * gap) as usize / BIN)).map(|x| f64::from(*x)).sum()
        };
        let mut all: Vec<(f64, f64)> =
            (0..(gap / 5.0) as usize).map(|i| 5.0 * i as f64).map(|first| (sum(first), first)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut best: Vec<f64> = Vec::new();
        for (_, first) in all {
            let apart = |other: &f64| {
                let off = (first - other).abs();
                off.min(gap - off) >= APART
            };
            if best.len() < COUNT && best.iter().all(apart) {
                best.push(first);
            }
        }
        best.into_iter().map(|first| (first + RISE as f64 / 2.0) % gap).collect()
    }

    /// How loud all starts of the track are together. Each one counts once, and loud ones count more.
    fn total(&self) -> f64 {
        let one = |c: &[f32]| f64::from(c.iter().fold(0.0_f32, |a, b| a.max(*b))).powi(2);
        self.rise.chunks(2 * RISE).map(one).sum()
    }
}

/// The drums of a track.
pub struct Drums {
    /// Up to 800 Hz: kicks, and the body of snares. The grid is put on these.
    pub main: Starts,
    /// Above that: snares, claps and hats. They only help to choose between grids.
    high: Starts,
    main_total: f64,
    high_total: f64,
}

impl Drums {
    pub fn of(sound: &Loudness) -> Drums {
        let high: Vec<f32> =
            sound.full.iter().zip(&sound.drums).map(|(f, d)| (f * f - d * d).max(0.0).sqrt()).collect();
        let (main, high) = (Starts::of(&sound.drums), Starts::of(&high));
        Drums { main_total: main.total(), high_total: high.total(), main, high }
    }
}

/// The number that this part of the list is below.
fn above(part: f64, mut list: Vec<f32>) -> f32 {
    list.sort_by(f32::total_cmp);
    list.get((list.len() as f64 * part) as usize).copied().unwrap_or(0.0)
}

/// The loudest of the last `steps` steps, at each step.
fn hold(list: &[f32], steps: usize) -> Vec<f32> {
    let size = steps + 1;
    // Any `size` steps in a row are the end of one block and the start of the next. So with the loudest up to the end of
    // its block for each step, and the loudest since the start of its block, two numbers are enough.
    let mut to_end = list.to_vec();
    for block in to_end.chunks_mut(size) {
        for i in (1..block.len()).rev() {
            block[i - 1] = block[i - 1].max(block[i]);
        }
    }
    let mut since_start = 0.0_f32;
    (0..list.len())
        .map(|i| {
            since_start = if i % size == 0 { list[i] } else { since_start.max(list[i]) };
            if i < steps { since_start } else { since_start.max(to_end[i - steps]) }
        })
        .collect()
}

/// Beats with equal gaps, in steps: beat number `n` is at `first + n * gap`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub first: f64,
    pub gap: f64,
}

impl Line {
    pub fn at(&self, n: usize) -> f64 {
        self.first + n as f64 * self.gap
    }

    /// Moves the line from the loudest rise of the drums to their very start, as a DJ would put it. Some drums begin
    /// with a small click, 10 or 20 ms before their body. A sound counts when at least 6 of 10 beats have it. So notes,
    /// which come at other moments each time, don't count, and neither does a snare that begins early on every second
    /// beat.
    pub fn to_start(self, drums: &Drums, on: &[(usize, Hit)]) -> Line {
        const BEFORE: i32 = 30;
        const AFTER: i32 = 12;
        let row: Vec<f32> = (-BEFORE..=AFTER)
            .map(|j| above(0.4, on.iter().map(|(n, _)| drums.main.held_at(self.at(*n) + f64::from(j))).collect()))
            .collect();
        // How loud it usually is before the drums. The very quietest moment can be a wave of a deep bass.
        let quiet = above(0.4, row[..BEFORE as usize - 4].to_vec());
        let top = row.iter().fold(0.0_f32, |a, b| a.max(*b));
        let loudest = row.iter().position(|x| *x == top).unwrap_or(0);
        // The last time, before it is loudest, that the rise does this part of its way. In a loud mix, where the kick
        // adds only a little, the bass goes up and down by a few percent too. That is no start.
        let when = |part: f32, end: usize| {
            let line = quiet + (part * (top - quiet)).max(0.05 * top);
            let above = (0..end).rev().find(|&i| row[i] <= line)? + 1;
            Some((above, above as f64 - 1.0 + f64::from((line - row[above - 1]) / (row[above] - row[above - 1]))))
        };
        let Some((middle, half)) = when(0.5, loudest) else { return self };
        let Some((_, start)) = when(START, middle) else { return self };
        // A drum that gets loud slowly began a bit before we can see it.
        let start = start - (0.5 * (half - start)).min(2.0);
        Line { first: self.first + start - f64::from(BEFORE), ..self }
    }
}

/// A line with everything that says how good it is.
#[derive(Debug, Clone)]
pub struct Fit {
    pub line: Line,
    /// The drums on the line, with the number of their beat.
    pub on: Vec<(usize, Hit)>,
    /// How many clear drums are near a beat, on the line or beside it.
    pub near: usize,
    /// How much of all drums in the track is on the line, and how many of its beats have a drum. From 0 to 1.
    pub score: f64,
}

/// How far from a beat we look for its drum: first, and once we know better. In steps.
const REACH: [f64; 2] = [25.0, 12.0];
/// A drum this close to the line is on it.
const ON: f64 = 4.0;
/// The part of all drums that would be on the line if they came at any time.
const CHANCE: f64 = ON / REACH[0];

impl Fit {
    /// Moves a grid with about this gap and this first beat until as many drums as possible are on it.
    pub fn of(drums: &Drums, gap: f64, first: f64) -> Option<Fit> {
        let starts = &drums.main;
        let steps = starts.rise.len() as f64;
        let mut line = Line { first, gap };
        let near = clear_hits(starts, line, steps, REACH[0]);
        line = most_agree(&near, line)?;
        for reach in [REACH[0], REACH[1], REACH[1]] {
            let near = clear_hits(starts, line, steps, reach);
            for on in [2.0 * ON, ON, ON] {
                line = straight(&near, line, on)?;
            }
        }
        // Beats start in the track, not before it.
        line.first = line.first.rem_euclid(line.gap);
        let near = clear_hits(starts, line, steps, REACH[0]);
        let on: Vec<(usize, Hit)> = near.iter().copied().filter(|(n, h)| (h.at - line.at(*n)).abs() <= ON).collect();
        // Long parts without drums say nothing about a grid, so only groups of beats with a drum count.
        let mut groups: Vec<usize> = near.iter().map(|(n, _)| n / 8).collect();
        groups.dedup();
        let full = (on.len() as f64 / (8 * groups.len()).max(1) as f64).min(1.0);
        let share = |starts: &Starts, total: f64| {
            let one = |n: usize| starts.near(line.at(n), ON + 2.0).map_or(0.0, |h| f64::from(h.strength).powi(2));
            on.iter().map(|(n, _)| one(*n)).sum::<f64>() / total.max(1e-20)
        };
        let share = share(&drums.main, drums.main_total) + share(&drums.high, drums.high_total);
        Some(Fit { line, score: full.sqrt() * share / 2.0, on, near: near.len() })
    }

    /// How far the number of drums on the line is above what chance gives, in standard deviations.
    pub fn sharp(&self) -> f64 {
        let (on, near) = (self.on.len() as f64, self.near.max(1) as f64);
        (on / near - CHANCE) * (near / (CHANCE * (1.0 - CHANCE))).sqrt()
    }

    /// Whether the two only differ in where their beats are.
    pub fn same_tempo(&self, other: &Fit) -> bool {
        (self.line.gap / other.line.gap - 1.0).abs() < 0.003
    }

    /// Whether this is another grid, and not the same one found a second time.
    pub fn differs(&self, other: &Fit) -> bool {
        let gap = other.line.gap;
        let off = (self.line.first - other.line.first).rem_euclid(gap);
        (self.line.gap / gap - 1.0).abs() > 0.001 || off.min(gap - off) > 10.0
    }

    /// Dance music is nearly always made at a round tempo. So when a whole number, a half or a number with one decimal
    /// fits the drums as well as the measured tempo, the grid gets that one.
    pub fn rounded(&self, line: Line, rate: f64) -> Line {
        /// How far the first and the last drum may move, in steps.
        const MOVE: f64 = 2.5;
        let (Some(first), Some(last)) = (self.on.first(), self.on.last()) else { return line };
        let bpm = 60.0 * rate / line.gap;
        let half = (last.0 - first.0) as f64 / 2.0;
        let middle = first.0 as f64 + half;
        [1.0, 2.0, 10.0]
            .into_iter()
            .map(|parts| 60.0 * rate / ((bpm * parts).round() / parts))
            .find(|gap| (gap - line.gap).abs() * half <= MOVE)
            // The middle of the track stays where it is.
            .map_or(line, |gap| Line { first: line.first + middle * (line.gap - gap), gap })
    }
}

/// The drum near each beat, without the weak ones: they are hats, notes and noise.
fn clear_hits(starts: &Starts, line: Line, steps: f64, reach: f64) -> Vec<(usize, Hit)> {
    let count = ((steps - line.first) / line.gap).ceil().max(0.0) as usize;
    let mut hits: Vec<(usize, Hit)> =
        (0..count).filter_map(|n| starts.near(line.at(n), reach).map(|hit| (n, hit))).collect();
    let mut strengths: Vec<f32> = hits.iter().map(|(_, h)| h.strength).collect();
    strengths.sort_by(f32::total_cmp);
    let strong = strengths.get(strengths.len() * 4 / 5).copied().unwrap_or(0.0);
    hits.retain(|(_, h)| h.strength > 0.3 * strong);
    hits
}

/// Tries every small change of the tempo, and takes the line with the most drums on it. Drums beside the line, and
/// a second kind of drum that starts later, don't pull at it as they would in an average.
fn most_agree(hits: &[(usize, Hit)], line: Line) -> Option<Line> {
    const SIDE: usize = 60;
    let last = hits.last()?.0.max(1) as f64;
    let mut best = (0.0, line);
    for drift in -50..=50 {
        let gap = line.gap + f64::from(drift) / last;
        let mut bins = [0.0_f64; 2 * SIDE + 1];
        for (n, hit) in hits {
            let off = hit.at - line.first - *n as f64 * gap;
            let bin = off.round() + SIDE as f64;
            if (0.0..bins.len() as f64).contains(&bin) {
                bins[bin as usize] += 1.0;
            }
        }
        for i in 2..bins.len() - 2 {
            let sum = bins[i] + 0.8 * (bins[i - 1] + bins[i + 1]) + 0.4 * (bins[i - 2] + bins[i + 2]);
            if sum > best.0 {
                best = (sum, Line { first: line.first + i as f64 - SIDE as f64, gap });
            }
        }
    }
    (best.0 > 0.0).then_some(best.1)
}

/// The straight line through the drums that are at most `on` steps from the old one.
fn straight(hits: &[(usize, Hit)], line: Line, on: f64) -> Option<Line> {
    let chosen: Vec<(f64, f64)> =
        hits.iter().map(|(n, h)| (*n as f64, h.at - line.at(*n))).filter(|(_, off)| off.abs() <= on).collect();
    if chosen.len() < 4 {
        return None;
    }
    let count = chosen.len() as f64;
    let n = chosen.iter().map(|c| c.0).sum::<f64>() / count;
    let off = chosen.iter().map(|c| c.1).sum::<f64>() / count;
    let wide = chosen.iter().map(|c| (c.0 - n).powi(2)).sum::<f64>();
    let slope = chosen.iter().map(|c| (c.0 - n) * (c.1 - off)).sum::<f64>() / wide;
    slope.is_finite().then_some(Line { first: line.first + off - slope * n, gap: line.gap + slope })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_way_to_hold_a_loud_moment_gives_the_same_as_the_simple_one() {
        let list: Vec<f32> = (0..200).map(|i| ((i * 7919) % 101) as f32).collect();
        for steps in [0, 1, 5, HOLD, 300] {
            let simple: Vec<f32> = (0..list.len())
                .map(|i| list[i.saturating_sub(steps)..=i].iter().copied().fold(0.0, f32::max))
                .collect();
            assert_eq!(hold(&list, steps), simple, "{steps}");
        }
    }
}
