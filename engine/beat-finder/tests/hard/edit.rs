//! Work on the finished sound: pieces that are cut out or repeated, and a record player with an unsteady speed. The truth
//! moves along with the sound.

use super::plan::{Drift, Edit};
use crate::truth::Truth;
use deck_core::Frame;

fn move_all(truth: &mut Truth, to: impl Fn(f64) -> Option<f64>) {
    for list in [&mut truth.beats, &mut truth.kicks, &mut truth.bars] {
        *list = list.iter().filter_map(|t| to(*t)).collect();
    }
}

/// Glues what comes before `end` to what comes from `start` on. The end is blended into what comes before `start`, so that
/// the first kick after the edit stays whole.
fn blend(frames: &mut [Frame], end: usize, start: usize, rate: f64) {
    let long = ((0.002 * rate) as usize).min(end).min(start);
    for i in 1..=long {
        let part = 1.0 - i as f32 / (long + 1) as f32;
        let new = frames[start - i];
        let old = &mut frames[end - i];
        *old = [0, 1].map(|side| old[side] * (1.0 - part) + new[side] * part);
    }
}

/// The places of the edit are in frames here.
pub fn cut(frames: &mut Vec<Frame>, truth: &mut Truth, edit: Edit, rate: f64) {
    // Half a frame of room, because a kick that starts exactly on the cut belongs to what comes after it.
    let half = 0.5 / rate;
    match edit {
        Edit::Remove(from, to) => {
            let (first, last) = (from.round() as usize, (to.round() as usize).min(frames.len()));
            let (start, end) = (first as f64 / rate - half, last as f64 / rate - half);
            let long = (last - first) as f64 / rate;
            blend(frames, first, last, rate);
            frames.drain(first..last);
            move_all(truth, |t| match t {
                t if t < start => Some(t),
                t if t < end => None,
                t => Some((t - long).max(0.0)),
            });
        }
        Edit::Repeat(from, to) => {
            let (first, last) = (from.round() as usize, (to.round() as usize).min(frames.len()));
            let (start, end) = (first as f64 / rate - half, last as f64 / rate - half);
            let long = (last - first) as f64 / rate;
            let piece = frames[first..last].to_vec();
            // The blend changes the end of the first time only.
            blend(frames, last, first, rate);
            frames.splice(last..last, piece);
            for list in [&mut truth.beats, &mut truth.kicks, &mut truth.bars] {
                let before = list.iter().copied().filter(|t| *t < end);
                *list = before.chain(list.iter().filter(|t| **t >= start).map(|t| t + long)).collect();
            }
        }
    }
}

/// How far the record is at a time, both in seconds.
fn turned(drift: Drift, long: f64, time: f64) -> f64 {
    let x = time / long;
    let ahead = if drift.waves == 0.0 {
        (x * x - x) / 2.0
    } else {
        let turns = std::f64::consts::TAU * drift.waves;
        0.5 * (1.0 - (turns * x).cos()) / turns
    };
    time + drift.much * long * ahead
}

/// Plays the sound with a speed that changes slowly. The pitch changes too, as on a record player.
pub fn drift(frames: &[Frame], truth: &mut Truth, drift: Drift, rate: f64) -> Vec<Frame> {
    let long = frames.len() as f64 / rate;
    let read = |i: i64| frames.get(i.max(0) as usize).copied().unwrap_or([0.0; 2]);
    let mut out = Vec::with_capacity(frames.len());
    for i in 0..frames.len() {
        let place = turned(drift, long, i as f64 / rate) * rate;
        if place >= frames.len() as f64 {
            break;
        }
        let (whole, x) = (place.floor() as i64, place.fract() as f32);
        let near = [read(whole - 1), read(whole), read(whole + 1), read(whole + 2)];
        // A smooth curve through four numbers.
        out.push([0, 1].map(|s| {
            let [a, b, c, d] = near.map(|f| f[s]);
            let slope = (c - a) / 2.0;
            let next = (d - b) / 2.0;
            let bend = 3.0 * (c - b) - 2.0 * slope - next;
            (b + x * (slope + x * (bend + x * (2.0 * (b - c) + slope + next)))).clamp(-1.0, 1.0)
        }));
    }
    let end = out.len() as f64 / rate;
    move_all(truth, |t| {
        // A few steps are enough, because the speed changes so little.
        let time = (0..20).fold(t, |guess, _| guess + t - turned(drift, long, guess));
        (time < end).then_some(time)
    });
    out
}
