//! cargo run -p deck-bench --example loop_lab -- OUTPUT [RECORDINGS]
//! The optional folder holds mono 44100 Hz little-endian f32 files. See notes/02-loop-blend.md.

#[path = "lab/clips.rs"]
mod clips;
#[path = "lab/music.rs"]
mod music;

use deck_bench::{
    measure::{
        self,
        smooth::{Change, Reference},
    },
    tracks,
};
use music::Music;
use std::{f64::consts::PI, path::PathBuf};

const RATE: f64 = 44100.0;
const SIDE: usize = 4410;
fn frames(ms: usize) -> usize {
    ms * 44100 / 1000
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    Cosine,
    Sum,
    Power,
    Matched,
    Split,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Before,
    Around,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Blend {
    ms: usize,
    curve: Curve,
    place: Place,
}
const fn before(ms: usize, curve: Curve) -> Blend {
    Blend { ms, curve, place: Place::Before }
}
const DRAWING: Blend = before(10, Curve::Cosine);
const HARD: Blend = before(0, Curve::Sum);
const SHORT: Blend = before(2, Curve::Sum);
const WINNER: Blend = before(40, Curve::Sum);
const SECOND: Blend = before(50, Curve::Sum);

fn gain(i: usize, n: usize, curve: Curve, similarity: f64) -> [f32; 2] {
    let t = i as f64 / n as f64;
    let b = if curve == Curve::Cosine { 0.5 - 0.5 * (PI * t).cos() } else { t * t * t * (10.0 + t * (6.0 * t - 15.0)) };
    let a = 1.0 - b;
    let scale = match curve {
        Curve::Matched | Curve::Power => (a * a + b * b + 2.0 * a * b * similarity).sqrt(),
        _ => 1.0,
    };
    [(a / scale) as f32, (b / scale) as f32]
}

impl Blend {
    // At a late press the earlier sound is already gone. Centre both recordings on the press instead.
    fn apply(self, old: &[f32], new: &[f32], late: bool) -> Vec<f32> {
        let n = frames(self.ms);
        let start = old.len() / 2
            - match self.place {
                _ if late => 0,
                Place::Before => n,
                Place::Around => n / 2,
                Place::After => 0,
            };
        let mut y = old.to_vec();
        let end = start + n;
        y[end..].copy_from_slice(&new[end..]);
        let similarity = if self.curve == Curve::Matched {
            let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
            for j in start..end {
                let (a, b) = (f64::from(old[j]), f64::from(new[j]));
                aa += a * a;
                ab += a * b;
                bb += b * b;
            }
            // Opposite waves can cancel completely. Never try to undo that with infinite gain.
            (ab / (aa * bb + 1e-30).sqrt()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut bass = 0.0;
        for i in 0..n {
            let j = start + i;
            let [a, b] = gain(i, n, self.curve, similarity);
            y[j] = a * old[j] + b * new[j];
            if self.curve == Curve::Split {
                // A 140 Hz low pass on the difference. Only the last third blends the rest.
                let difference = new[j] - old[j];
                bass += 0.01975 * (difference - bass);
                let quick = gain((i * 3).saturating_sub(2 * n), n, Curve::Sum, 0.0)[1];
                y[j] += (quick - b) * (difference - bass);
            }
        }
        y
    }
}

fn candidates() -> Vec<Blend> {
    let mut blends = vec![HARD, SHORT, DRAWING];
    for ms in [5, 10, 15, 20, 25, 30, 40, 50, 60] {
        for curve in [Curve::Sum, Curve::Power, Curve::Matched, Curve::Split] {
            for place in [Place::Before, Place::Around, Place::After] {
                blends.push(Blend { ms, curve, place });
            }
        }
    }
    blends
}

#[derive(Default)]
struct Scores {
    sum: f64,
    count: usize,
    worst: f64,
    where_at: String,
}
impl Scores {
    fn record(&mut self, change: Change, name: &str, beats: f64, offset: i32, late: usize) {
        let score = change.score();
        self.sum += score;
        self.count += 1;
        if score > self.worst {
            self.worst = score;
            self.where_at = format!("{name} {beats} beats {offset:+} ms late={late}");
        }
    }
    fn mean(&self) -> f64 {
        self.sum / self.count as f64
    }
    fn rank(&self) -> f64 {
        (2.0 * self.worst + self.mean()) / 3.0
    }
}

#[derive(Default)]
struct Results {
    laps: Scores,
    first: Scores,
}

fn sweep(music: &[Music], blends: &[Blend]) -> Vec<Results> {
    let mut worst_high = f64::NEG_INFINITY;
    let mut totals: Vec<_> = blends.iter().map(|_| Results::default()).collect();
    for song in music {
        let mut detail: Vec<_> = blends.iter().map(|_| Results::default()).collect();
        for beats in [0.5, 1.0, 4.0, 16.0] {
            let length = (song.beat * beats).round() as usize;
            for (offset, late) in
                [(-20, 0), (-5, 0), (0, 0), (5, 0), (20, 0), (0, 1), (0, 20), (0, 60), (0, 120), (0, 200)]
            {
                // Do not measure a second jump as part of a first one.
                if beats == 0.5 && late == 200 {
                    continue;
                }
                let start = (song.start as f64 + f64::from(offset) * RATE / 1000.0).round() as usize + frames(late);
                let old = &song.samples[start + length - SIDE..start + length + SIDE];
                let new = &song.samples[start - SIDE..start + SIDE];
                let reference = Reference::new(old, new);
                let high = |x: &[f32]| measure::click(&stereo(x), RATE as u32).db;
                if ["funk", "electronica", "edm"].contains(&song.name) {
                    let joined = WINNER.apply(old, new, late > 0);
                    worst_high = worst_high.max(high(&joined) - high(old).max(high(new)));
                }
                for ((&blend, total), case) in blends.iter().zip(&mut totals).zip(&mut detail) {
                    if late > 0 && blend.place != Place::Before {
                        continue;
                    }
                    let change = reference.compare(&blend.apply(old, new, late > 0));
                    for row in [total, case] {
                        let group = if late == 0 { &mut row.laps } else { &mut row.first };
                        group.record(change, song.name, beats, offset, late);
                    }
                    if [WINNER, SECOND, DRAWING].contains(&blend) && offset == 0 && beats == 1.0 && late == 0 {
                        println!("{} {blend:?} one beat {change:.3?}", song.name);
                    }
                }
            }
        }
        for (&blend, r) in blends.iter().zip(detail) {
            if [WINNER, SECOND, DRAWING].contains(&blend) {
                println!(
                    "{} {blend:?} laps {:.2}/{:.2} first {:.2}/{:.2}",
                    song.name,
                    r.laps.worst,
                    r.laps.mean(),
                    r.first.worst,
                    r.first.mean()
                );
            }
        }
    }
    if worst_high.is_finite() {
        println!("Worst recording above 3 kHz vs louder straight excerpt: {worst_high:.3} dB");
    }
    totals
}

fn stereo(y: &[f32]) -> Vec<[f32; 2]> {
    y.iter().map(|&x| [x, x]).collect()
}

fn click(blend: Blend) -> f64 {
    let notes = tracks::low_notes(RATE as u32, 2 * SIDE + 3333);
    let joined: [Vec<f32>; 2] = std::array::from_fn(|c| {
        let samples: Vec<_> = notes.iter().map(|x| x[c]).collect();
        blend.apply(&samples[..2 * SIDE], &samples[3333..], false)
    });
    let y: Vec<_> = joined[0].iter().zip(&joined[1]).map(|(&l, &r)| [l, r]).collect();
    measure::click(&y, RATE as u32).db
}

fn attack(blend: Blend, early: usize) -> (f64, f64, f64) {
    let onset = SIDE - frames(early);
    let kick = tracks::kicks(RATE as u32, 2 * SIDE, &[onset as f64]);
    let muted = vec![0.0; 2 * SIDE];
    let channels: [Vec<f32>; 2] = std::array::from_fn(|c| {
        let incoming: Vec<_> = kick.iter().map(|f| f[c]).collect();
        blend.apply(&muted, &incoming, false)
    });
    let y: Vec<_> = channels[0].iter().zip(&channels[1]).map(|(&l, &r)| [l, r]).collect();
    let hits = measure::kicks(&y, RATE as u32, 1.0);
    if hits.len() != 1 {
        return (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    }
    let k = hits[0];
    ((k.at - onset as f64).abs() * 1000.0 / RATE, k.db, k.rest)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let output = args.next().ok_or("usage: loop_lab OUTPUT [RECORDINGS]")?;
    let music = music::tracks(args.next().as_deref())?;
    clips::write(&output, &music)?;
    let blends = candidates();
    let results = sweep(&music, &blends);
    let mut rows = Vec::new();
    let bass = &music[1].samples;
    let a = &bass[..2 * SIDE];
    let b = &bass[22050..22050 + 2 * SIDE];
    let reference = Reference::new(a, b);
    println!("No jump {:.6}", reference.compare(a).score());
    for blend in [HARD, SHORT, DRAWING, WINNER] {
        let c = reference.compare(&blend.apply(a, b, false));
        println!("Bass control {blend:?}: {:.3} {c:.3?}", c.score());
    }
    let kick = &music[4].samples;
    let a = &kick[44100 - SIDE..44100 + SIDE];
    let b = &kick[132300 - SIDE..132300 + SIDE];
    println!("Identical bars {:.6}", Reference::new(a, b).compare(&WINNER.apply(a, b, false)).score());
    for (&blend, r) in blends.iter().zip(&results) {
        // Once the deadline passed all placements start at the press.
        let index = blends.iter().position(|&b| b == before(blend.ms, blend.curve)).unwrap();
        let first = &results[index].first;
        let (ms, db, rest) = attack(blend, 0);
        let high = click(blend);
        let pass = ms <= 0.1 && db.abs() <= 0.1 && rest < -60.0 && high < -80.0;
        let rank = (r.laps.rank() + first.rank()) / 2.0;
        rows.push((
            !pass,
            rank,
            format!(
                "{blend:?} laps {:.2}/{:.2} ({}) first {:.2}/{:.2} ({}) click {high:.1} kick {ms:.4}/{db:.2}/{rest:.1}",
                r.laps.worst,
                r.laps.mean(),
                r.laps.where_at,
                first.worst,
                first.mean(),
                first.where_at
            ),
        ));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (fail, rank, text) in rows {
        println!("{} {rank:.3} {text}", if fail { "fail" } else { "pass" });
    }
    for blend in [WINNER, SECOND, DRAWING] {
        for early in [5, 20] {
            println!("{blend:?} kick {early} ms early {:.3?}", attack(blend, early));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_uses_the_measured_winner_even_on_short_loops() {
        assert_eq!(deck_core::LOOP_MS, WINNER.ms as f64);
        for n in [0, 220, 441, frames(WINNER.ms), 192 * WINNER.ms] {
            let gains = deck_core::blend(n);
            assert_eq!(gains.len(), n);
            for (i, &pair) in gains.iter().enumerate() {
                assert_eq!(pair, gain(i, n, WINNER.curve, 0.0));
            }
        }
        let (ms, db, rest) = attack(WINNER, 0);
        assert!(ms < 0.1 && db.abs() < 0.1 && rest < -60.0);
        assert!(click(WINNER) < -80.0 && click(before(5, WINNER.curve)) < -80.0);
    }

    #[test]
    fn the_same_bar_stays_at_the_same_level() {
        let bar = tracks::kicks(44100, 88200, &[3528.0, 25578.0, 47628.0, 69678.0]);
        let repeated: Vec<_> = bar.iter().cycle().take(2 * bar.len()).map(|x| x[0]).collect();
        let a = &repeated[..2 * SIDE];
        let b = &repeated[bar.len()..bar.len() + 2 * SIDE];
        let reference = Reference::new(a, b);
        let score = |blend: Blend| reference.compare(&blend.apply(a, b, false)).score();
        assert!(score(WINNER) < 0.001, "{:?}", reference.compare(&WINNER.apply(a, b, false)));
        assert!(score(before(40, Curve::Power)) > 0.1);
    }
}
