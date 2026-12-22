//! Reads a track between two frames, with a filter that is ten times longer than the ear needs.

use deck_core::{SILENCE, Track};
use std::f64::consts::PI;

/// Half the length of the filter, in frames of the slower rate.
const FILTER: f64 = 64.0;
const TAPS: usize = 640;

/// One frame of a track at any place, in 64-bit numbers.
/// `step` is how many track frames one output frame is (rule 47). `exact` places are whole, and give the file itself.
pub fn read(track: &Track, exact: bool, step: f64, place: f64) -> [f64; 2] {
    // Rule 8: silence before the first frame and after the last one.
    if place < 0.0 || track.len().is_some_and(|len| place >= len as f64) {
        return [0.0; 2];
    }
    if exact {
        let mut one = [SILENCE];
        track.read(place as i64, &mut one);
        return one[0].map(f64::from);
    }
    // When the file is read faster than the card plays, notes that the card can't play must go, or they come out as false ones.
    let cutoff = (1.0 / step).min(1.0);
    let half = (FILTER / cutoff).min(TAPS as f64 / 2.0);
    let first = (place - half).ceil();
    let mut taps = [SILENCE; TAPS];
    let count = ((place + half).floor() - first) as usize + 1;
    let taps = &mut taps[..count.min(TAPS)];
    track.read(first as i64, taps);

    // Each frame weighs sinc(cutoff * distance) times a Blackman-Harris window. The two turns advance by a fixed angle
    // from one frame to the next, so their sines are turned on instead of calculated again.
    let mut wave = Turning::new(PI * cutoff * (first - place), PI * cutoff);
    let mut window = Turning::new(PI * (first - place) / half, PI / half);
    let (mut sum, mut weights) = ([0.0; 2], 0.0);
    for (i, frame) in taps.iter().enumerate() {
        let x = PI * cutoff * (first + i as f64 - place);
        let sinc = if x.abs() < 1e-9 { 1.0 } else { wave.sin / x };
        let c = window.cos;
        let (c2, c3) = (2.0 * c * c - 1.0, 4.0 * c * c * c - 3.0 * c);
        let weight = sinc * (0.35875 + 0.48829 * c + 0.14128 * c2 + 0.01168 * c3);
        sum[0] += weight * f64::from(frame[0]);
        sum[1] += weight * f64::from(frame[1]);
        weights += weight;
        wave.step();
        window.step();
    }
    sum.map(|side| side / weights)
}

/// The sine and cosine of an angle that grows by the same step each time.
struct Turning {
    sin: f64,
    cos: f64,
    step_sin: f64,
    step_cos: f64,
}

impl Turning {
    fn new(angle: f64, step: f64) -> Turning {
        Turning { sin: angle.sin(), cos: angle.cos(), step_sin: step.sin(), step_cos: step.cos() }
    }

    fn step(&mut self) {
        let sin = self.sin * self.step_cos + self.cos * self.step_sin;
        self.cos = self.cos * self.step_cos - self.sin * self.step_sin;
        self.sin = sin;
    }
}

/// Whether a track starts or stops loudly, and whether it is too short to judge a filter on.
pub fn edges(track: &Track) -> (bool, bool) {
    let mut ends = [SILENCE; 2];
    track.read(0, &mut ends[..1]);
    if let Some(len) = track.len() {
        track.read(len as i64 - 1, &mut ends[1..]);
    }
    let loud = ends.iter().flatten().any(|n| n.abs() > 1e-3);
    (loud, track.len().is_some_and(|len| len < 2000))
}
