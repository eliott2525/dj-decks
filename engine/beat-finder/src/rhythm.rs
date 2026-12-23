//! Which grid has the beats, and not the notes between them.
//!
//! A bass between the kicks can be louder than they are. So loudness is only one of several witnesses here. Each of them
//! says something that a loud bass can't change, and none of them is always right. We add them up.

use crate::grid::{Fit, Line, Starts};
use crate::loudness::Loudness;

/// The beats of a bar.
const BEATS: usize = 4;
/// A sixteenth, the shortest step of most dance music.
const STEPS: usize = 4 * BEATS;
/// How strongly drums start on each sixteenth of a bar, in each band.
type Bar = [[f64; STEPS]; 4];

/// What the witnesses say about a grid. More is better, but for `between`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Witnesses {
    /// How loud the drums on the grid are: the logarithm of [`Fit::score`].
    pub loud: f64,
    /// New parts of the music begin on a beat. This is the part of them that begins on this grid, from 0 to 1.
    pub parts: f64,
    /// The same, for the ones that begin half a beat away.
    pub parts_half: f64,
    /// A snare or a clap has middle and high sounds, but nothing deep. It is on a beat, and a bass never sounds like it.
    pub snare: f64,
    /// A kick is the same sound each time. A bass changes its notes, or its waves start at another point.
    pub same: f64,
    /// Every second beat of a bar has another drum than the first one, mostly a snare or a clap with a lot of air. This is
    /// how much louder the highest sounds are on one pair of beats than on the other.
    pub backbeat: f64,
    /// How much happens on the sixteenths right beside the beats and the half beats. Mostly soft notes, no drums.
    pub between: f64,
}

impl Witnesses {
    /// All of them together. The difference between two grids says how much more likely one of them is, as a logarithm.
    /// The weights are fitted to about 590 tracks with known beats, made-up and real ones, so that the right grids get as
    /// likely as possible.
    pub fn together(&self) -> f64 {
        0.6 * self.loud + 3.3 * self.parts - 2.1 * self.parts_half
            + 4.3 * self.snare
            + 4.4 * self.backbeat
            + 2.5 * self.same
            - 5.6 * self.between
    }
}

/// The sound of a track, split up for the witnesses.
pub struct Rhythm {
    /// Up to 150 Hz, up to 800 Hz, up to 4 kHz, and above.
    bands: [Vec<f32>; 4],
    /// Where something starts in each of them.
    pub starts: [Starts; 4],
    /// The deepest sounds, as a wave and not only how loud they are.
    wave: Vec<f32>,
}

impl Rhythm {
    pub fn of(sound: &Loudness) -> Rhythm {
        let above = |all: &[f32], low: &[f32]| -> Vec<f32> {
            all.iter().zip(low).map(|(a, l)| (a * a - l * l).max(0.0).sqrt()).collect()
        };
        let bands = [
            sound.low.clone(),
            above(&sound.drums, &sound.low),
            above(&sound.click, &sound.drums),
            above(&sound.full, &sound.click),
        ];
        Rhythm { starts: [0, 1, 2, 3].map(|i| Starts::of(&bands[i])), bands, wave: sound.wave.clone() }
    }

    pub fn ask(&self, fit: &Fit) -> Witnesses {
        let usual = self.usual_bar(fit.line);
        let [short, long] = [8, 16].map(|beats| self.new_parts(fit.line, beats));
        Witnesses {
            loud: fit.score.max(1e-9).ln(),
            parts: (short[0] + long[0]) / 2.0,
            parts_half: (short[2] + long[2]) / 2.0,
            snare: snare(&usual),
            same: self.same_wave(fit.line),
            backbeat: backbeat(&usual),
            between: between(&usual),
        }
    }

    /// How strongly drums start on each sixteenth of a bar, in each band. The strongest one has 1.
    fn usual_bar(&self, line: Line) -> Bar {
        let bars = (self.wave.len() as f64 - line.first) / line.gap / BEATS as f64;
        self.starts.each_ref().map(|starts| {
            let mut sums = [0.0; STEPS];
            for bar in 0..bars.max(0.0) as usize {
                for (i, sum) in sums.iter_mut().enumerate() {
                    let at = line.at(bar * BEATS) + i as f64 * line.gap / 4.0;
                    // Swing plays each second sixteenth later.
                    let late = if i % 2 == 1 { 0.1 } else { WIDE };
                    let hit = starts.strongest(at - WIDE * line.gap, at + late * line.gap);
                    *sum += f64::from(hit).powi(2);
                }
            }
            let most = sums.iter().fold(0.0_f64, |a, b| a.max(*b)).max(1e-20);
            sums.map(|x| (x / most).sqrt())
        })
    }

    /// Looks for the moments where a new part of the music begins. Gives the share of them that is on the grid, and one,
    /// two and three sixteenths after it.
    fn new_parts(&self, line: Line, beats: usize) -> [f64; 4] {
        let wide = 4 * beats;
        let change = self.changes(line, wide);
        let mut votes = [0.0; 4];
        for (i, here) in change.iter().enumerate() {
            let around = &change[i.saturating_sub(wide / 2)..(i + wide / 2 + 1).min(change.len())];
            if *here > LEAST_CHANGE && around.iter().all(|x| x <= here) {
                votes[i % 4] += here;
            }
        }
        // With few changes, the witness says little.
        let all = votes.iter().sum::<f64>() + 1.0;
        votes.map(|x| x / all)
    }

    /// For each sixteenth on this grid: how much the `wide` ones after it differ from the `wide` ones before it.
    fn changes(&self, line: Line, wide: usize) -> Vec<f64> {
        let step = line.gap / 4.0;
        let count = ((self.wave.len() as f64 - line.first) / step).max(0.0) as usize;
        let power = |list: &[f32]| list.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / list.len().max(1) as f64;
        let mut change = vec![0.0; count];
        for band in &self.bands {
            let usual = power(band).max(1e-20);
            // All steps up to here together, so that the sum of any part is one difference.
            let mut sums = vec![0.0];
            for i in 0..count {
                let [from, to] = [i, i + 1].map(|i| ((line.first + i as f64 * step) as usize).min(band.len()));
                // As the ear hears it, and with a floor, or silence would be the biggest change of all.
                sums.push(sums[i] + (power(&band[from..to]) / usual + 0.003).ln());
            }
            for i in wide..count.saturating_sub(wide) {
                change[i] += ((sums[i + wide] - 2.0 * sums[i] + sums[i - wide]) / wide as f64).powi(2);
            }
        }
        change.iter().map(|x| x.sqrt()).collect()
    }

    /// How much the deepest sound after each beat is the same wave. 1 is always the same.
    fn same_wave(&self, line: Line) -> f64 {
        const LONG: usize = 80;
        let beats = ((self.wave.len() as f64 - line.first) / line.gap).max(0.0) as usize;
        let least = 0.05 * f64::from(self.bands[0].iter().fold(0.0_f32, |a, b| a.max(*b))) * (LONG as f64).sqrt();
        let (mut sum, mut count) = ([0.0; LONG], 0.0);
        for beat in 0..beats {
            let at = line.at(beat);
            let (i, part) = (at as usize, at.fract());
            let Some(wave) = self.wave.get(i..=i + LONG) else { continue };
            let one: [f64; LONG] =
                std::array::from_fn(|k| f64::from(wave[k]) * (1.0 - part) + f64::from(wave[k + 1]) * part);
            let size = one.iter().map(|x| x * x).sum::<f64>().sqrt();
            // Silence is always the same too.
            if size > least {
                count += 1.0;
                sum.iter_mut().zip(one).for_each(|(sum, x)| *sum += x / size);
            }
        }
        // Waves with nothing in common still add up to one of them.
        let alike = sum.iter().map(|x| x * x).sum::<f64>() / f64::max(count * count, 1.0) - 1.0 / f64::max(count, 1.0);
        alike.max(0.0).sqrt() * count / beats.max(1) as f64
    }
}

/// A drum on a sixteenth can be this far beside it, in beats.
const WIDE: f64 = 1.0 / 16.0;
/// A smaller change of the music is no new part.
const LEAST_CHANGE: f64 = 0.3;

/// The clearest snare on one of the four beats.
fn snare([low, body, click, _]: &Bar) -> f64 {
    (0..STEPS).step_by(4).map(|i| body[i].min(click[i]) - low[i]).fold(0.0, f64::max)
}

fn backbeat([.., air]: &Bar) -> f64 {
    (air[0] + air[8] - air[4] - air[12]).abs() / 2.0
}

fn between(bar: &Bar) -> f64 {
    let loudest = |i: usize| bar.iter().map(|band| band[i]).fold(0.0, f64::max);
    (1..STEPS).step_by(2).map(loudest).sum::<f64>() / (STEPS / 2) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Drums;

    /// A kick on each beat, a clap on every second one, and between them a hat, and a bass that is louder than the kick.
    #[test]
    fn a_loud_bass_between_the_kicks_is_not_the_beat() {
        const BEAT: usize = 480;
        let mut bands = [0; 4].map(|_| vec![0.0_f32; 400 * BEAT]);
        let mut add = |at: usize, loud: [f32; 4]| {
            for (band, loud) in bands.iter_mut().zip(loud) {
                (0..100).for_each(|i| band[at + i] = loud * (1.0 - i as f32 / 100.0));
            }
        };
        for beat in 0..400 {
            // The bass is alone in the first 32 beats.
            if beat >= 32 {
                add(beat * BEAT, if beat % 2 == 0 { [0.5, 0.3, 0.2, 0.0] } else { [0.5, 0.4, 0.4, 0.4] });
            }
            add(beat * BEAT + BEAT / 2, [0.9, 0.5, 0.2, 0.45]);
        }
        let up_to = |last: usize| -> Vec<f32> {
            (0..400 * BEAT).map(|i| bands[..=last].iter().map(|b| b[i] * b[i]).sum::<f32>().sqrt()).collect()
        };
        let [low, drums, click, full] = [0, 1, 2, 3].map(up_to);
        let sound = Loudness { rate: 1000.0, wave: low.clone(), low, drums, click, full };
        let (drums, rhythm) = (Drums::of(&sound), Rhythm::of(&sound));
        let [kick, bass] = [0.0, BEAT as f64 / 2.0].map(|first| Fit::of(&drums, BEAT as f64, first).unwrap());
        assert!(bass.score > kick.score, "{} {}", bass.score, kick.score);
        let [kick, bass] = [kick, bass].map(|fit| rhythm.ask(&fit));
        assert!(kick.together() > bass.together() + 2.0, "{kick:?} {bass:?}");
    }
}
