//! Are the drums of every part of the track on the grid?
//!
//! A piece that is cut out moves all beats after it, and people who play without a click change their tempo all the time.
//! The rest of the track can still fit one grid very well. So we look at each stretch of 16 beats alone. It misses the
//! grid when two things come together: its beats have lost their usual drums, and there are new drums beside them. A
//! break has only the first, and a bass between the kicks only the second.

use crate::grid::{Hit, Line, Starts};

/// Beats in a stretch.
const LONG: usize = 16;
/// A new stretch begins after this many beats.
const STEP: usize = 4;
/// A drum this close to a line is on it, in steps.
const ON: f64 = 5.0;
/// A beat has this many places.
const PLACES: usize = 128;
/// Softer starts than this part of a usual drum don't count.
const LEAST: f64 = 0.3;

/// When a stretch has this part of its drums at the same place between our lines each time, or on the lines of another
/// tempo, that is a doubt. Of 531 made-up and real tracks where a part misses the grid, 82 of 100 have more, and of the
/// right grids 2 of 100.
const OTHER: f64 = 0.6;
/// The same for drums that are nowhere: not even on a sixteenth of our grid. Nobody played them to this grid. The two
/// together see 95 of 100 such tracks, and doubt 6 of 100 right grids.
const NOWHERE: f64 = 0.7;

struct Stretch {
    /// The part of the usual drums that the beats have lost.
    lost: f64,
    /// The part of the beats with a new drum on the lines of one other grid.
    other: f64,
    /// The part of the beats with a new drum that isn't on a sixteenth of our grid.
    nowhere: f64,
}

/// What speaks against one grid for the whole track.
pub struct Misses {
    /// How much the worst stretch misses the grid. At 1, that is a doubt.
    pub worst: f64,
    /// The part of all stretches that miss it as much as that.
    pub share: f64,
}

impl Misses {
    pub fn of(starts: &Starts, line: Line) -> Misses {
        let one = |s: &Stretch| f64::max(s.lost.min(s.other) / OTHER, s.lost.min(s.nowhere) / NOWHERE);
        let all: Vec<f64> = stretches(starts, line).iter().map(one).collect();
        let many = all.iter().filter(|x| **x >= 1.0).count();
        Misses { worst: all.iter().fold(0.0, |a, b| a.max(*b)), share: many as f64 / all.len().max(1) as f64 }
    }
}

fn stretches(starts: &Starts, line: Line) -> Vec<Stretch> {
    let beats = ((starts.steps() as f64 - line.first) / line.gap).max(0.0) as usize;
    let firsts: Vec<usize> = (0..(beats + 1).saturating_sub(LONG)).step_by(STEP).collect();
    // How loud the drums on the lines are.
    let on: Vec<f64> = (0..beats)
        .map(|n| starts.near(line.at(n), ON).filter(|hit| (hit.at - line.at(n)).abs() <= ON))
        .map(|hit| hit.map_or(0.0, |hit| f64::from(hit.strength)))
        .collect();
    let on: Vec<f64> = firsts.iter().map(|n| on[*n..n + LONG].iter().sum::<f64>() / LONG as f64).collect();
    let usual = most_have(on.clone()).max(1e-9);

    let hits = starts.all((LEAST * usual) as f32);
    let within = |n: usize| {
        let [from, to] = [n, n + LONG].map(|n| hits.partition_point(|hit| hit.at < line.at(n) - line.gap / 2.0));
        &hits[from..to]
    };
    let good: Vec<&[Hit]> =
        firsts.iter().zip(&on).filter(|(_, on)| **on > 0.6 * usual).map(|(n, _)| within(*n)).collect();
    let known = known(&good, line);
    let miss = |(n, on): (&usize, &f64)| {
        let lost = 1.0 - on / usual;
        // Most stretches are fine, and the rest takes time.
        if lost < 0.2 {
            return Stretch { lost, other: 0.0, nowhere: 0.0 };
        }
        // How much louder than usual a hit is at its place, compared with a usual drum.
        let new = |hit: &Hit| ((f64::from(hit.strength) - known[place(line, hit)]) / usual).min(1.0);
        let new: Vec<(f64, f64)> = within(*n).iter().map(|hit| (hit.at - line.at(*n), new(hit))).collect();
        let new: Vec<(f64, f64)> = new.into_iter().filter(|(_, loud)| *loud > 0.0).collect();
        Stretch { lost, other: other(&new, line.gap), nowhere: nowhere(&new, line.gap) }
    };
    firsts.iter().zip(&on).map(miss).collect()
}

/// Four of five numbers in the list are below this.
fn most_have(mut list: Vec<f64>) -> f64 {
    list.sort_by(f64::total_cmp);
    list.get(list.len() * 4 / 5).copied().unwrap_or(0.0)
}

/// In which of the places of its beat a drum is.
fn place(line: Line, hit: &Hit) -> usize {
    let beat = ((hit.at - line.first) / line.gap).rem_euclid(1.0);
    (beat * PLACES as f64) as usize % PLACES
}

/// How loud it usually is at each place of a beat, in the stretches that are on the grid.
fn known(stretches: &[&[Hit]], line: Line) -> Vec<f64> {
    let mut all = vec![Vec::new(); PLACES];
    for hits in stretches {
        let mut sums = [0.0; PLACES];
        for hit in *hits {
            // No drum is always at exactly the same place.
            for beside in [PLACES - 1, 0, 1] {
                sums[(place(line, hit) + beside) % PLACES] += f64::from(hit.strength) / LONG as f64;
            }
        }
        all.iter_mut().zip(sums).for_each(|(all, sum)| all.push(sum));
    }
    all.into_iter().map(most_have).collect()
}

/// The part of the beats of one other grid that has a new drum. It can have a slightly different tempo.
fn other(new: &[(f64, f64)], gap: f64) -> f64 {
    const TEMPOS: i32 = 50;
    let one = |tempo: i32| {
        let gap = gap * (1.0 + 0.1 * f64::from(tempo) / f64::from(TEMPOS));
        let count = (gap / 4.0) as usize + 1;
        let mut sums = vec![0.0; count];
        // Each beat counts once at each place.
        let mut last = vec![usize::MAX; count];
        for (at, loud) in new {
            let place = ((at / gap + 1.0) * count as f64).max(0.0) as usize;
            // The place after the last one is the first one of the next beat.
            for place in [place, place + 1] {
                let (beat, place) = (place / count, place % count);
                if last[place] != beat {
                    last[place] = beat;
                    sums[place] += loud;
                }
            }
        }
        sums.into_iter().fold(0.0, f64::max)
    };
    ((-TEMPOS..=TEMPOS).map(one).fold(0.0, f64::max) / LONG as f64).min(1.0)
}

/// The part of the beats with a new drum near them that isn't on a sixteenth.
fn nowhere(new: &[(f64, f64)], gap: f64) -> f64 {
    let mut beats = [0.0_f64; LONG];
    for (at, loud) in new {
        let sixteenths = at / (gap / 4.0);
        let beat = (at / gap).round().max(0.0) as usize;
        if beat < LONG && (sixteenths - sixteenths.round()).abs() * gap / 4.0 > ON {
            beats[beat] = beats[beat].max(*loud);
        }
    }
    beats.iter().sum::<f64>() / LONG as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEAT: usize = 500;
    const LINE: Line = Line { first: 0.0, gap: BEAT as f64 };

    /// A drum at each of these times, in steps, in a track of 300 beats.
    fn track(drums: impl Iterator<Item = usize>) -> Starts {
        let mut sound = vec![0.0; 300 * BEAT];
        drums.for_each(|at| sound[at..][..50].fill(1.0));
        Starts::of(&sound)
    }

    #[test]
    fn a_part_beside_the_grid_is_a_doubt() {
        // From beat 128 to 160, all drums come this many steps later.
        for (late, misses) in [(0, false), (12, true), (BEAT / 4, true), (BEAT / 2, true)] {
            let drums = (0..300).map(|n| n * BEAT + if (128..160).contains(&n) { late } else { 0 });
            let found = Misses::of(&track(drums), LINE).worst;
            assert_eq!(found > 1.0, misses, "{late} steps: {found}");
        }
        // The last 32 beats are 4% faster.
        let faster = (0..268).map(|n| n * BEAT).chain((0..32).map(|n| 268 * BEAT + n * BEAT * 24 / 25));
        assert!(Misses::of(&track(faster), LINE).worst > 1.0);
        // For 32 beats, the drums come at any time.
        let anywhere = (0..300).map(|n| n * BEAT + if (128..160).contains(&n) { n * 7919 % 400 } else { 0 });
        assert!(Misses::of(&track(anywhere), LINE).worst > 1.0);
    }

    #[test]
    fn a_break_is_no_doubt() {
        // Between the drums there is always a bass. For 32 beats, it plays alone. Later, nothing plays.
        let drums = (0..300).filter(|n| !(128..160).contains(n)).map(|n| n * BEAT);
        let bass = (0..300).map(|n| n * BEAT + BEAT / 2);
        let quiet = 200 * BEAT..230 * BEAT;
        let found = Misses::of(&track(drums.chain(bass).filter(|at| !quiet.contains(at))), LINE).worst;
        assert!(found < 0.2, "{found}");
    }
}
