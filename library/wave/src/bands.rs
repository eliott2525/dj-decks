//! Cuts the sound into low, middle and high, without any delay.
//!
//! A filter normally answers a little late. So each filter runs twice, once forwards and once backwards: the second run
//! takes back the delay of the first one. The middle is what lies between the two filters, and the high sounds are what
//! is left over. So the three together are always the whole sound.
//!
//! Running backwards needs the sound that comes later. After [`SETTLE`] seconds, nothing of the start of a run is left:
//! the lower filter has fallen by more than 300 dB. So the track goes through in blocks, and little memory is needed.

use deck_core::{CHUNK, Frame, SILENCE, Track};
use std::f64::consts::{PI, SQRT_2};

/// Where low becomes middle, and middle becomes high, in Hz.
const CUTS: [f64; 2] = [200.0, 2000.0];
/// Seconds after which a filter has forgotten where it started.
const SETTLE: f64 = 0.05;
/// Below this, a number in a filter is 0. A processor is slow with extremely small numbers.
const NOTHING: f64 = 1e-30;

/// Four filters side by side: the lower cut, left and right, then the higher cut, left and right.
type Four = [f64; 4];

/// A filter of second order after Butterworth, that keeps what is below its cut.
#[derive(Clone)]
struct Below {
    /// The numbers of the filter: how much of the new sound, and how much of its own last two answers.
    new: Four,
    last: Four,
    older: Four,
    memory: [Four; 2],
}

impl Below {
    fn new(rate: f64) -> Below {
        let mut below = Below { new: [0.0; 4], last: [0.0; 4], older: [0.0; 4], memory: [[0.0; 4]; 2] };
        for lane in 0..4 {
            // A very low sample rate has no room for the higher cut.
            let k = (PI * (CUTS[lane / 2] / rate).min(0.45)).tan();
            let whole = 1.0 + SQRT_2 * k + k * k;
            below.new[lane] = k * k / whole;
            below.last[lane] = 2.0 * (k * k - 1.0) / whole;
            below.older[lane] = (1.0 - SQRT_2 * k + k * k) / whole;
        }
        below
    }

    #[inline(always)]
    fn next(&mut self, x: Four) -> Four {
        let mut y = [0.0; 4];
        let [first, second] = &mut self.memory;
        for i in 0..4 {
            let new = self.new[i] * x[i];
            y[i] = new + first[i];
            first[i] = 2.0 * new - self.last[i] * y[i] + second[i];
            second[i] = new - self.older[i] * y[i];
        }
        y
    }

    fn forget(&mut self, below: f64) {
        self.memory.as_flattened_mut().iter_mut().filter(|x| x.abs() < below).for_each(|x| *x = 0.0);
    }
}

/// Gives each frame of a track to `hear`, in order, with how loud its low, middle and high sounds are.
pub fn each(track: &Track, frames: u64, mut hear: impl FnMut(Frame, [f32; 3])) {
    let rate = f64::from(track.rate());
    let settle = (SETTLE * rate).ceil() as usize;
    let mut forwards = Below::new(rate);
    let backwards = forwards.clone();
    // The sound, and what the run forwards made of it. Both reach `settle` frames past the block.
    let mut sound: Vec<Frame> = Vec::with_capacity(CHUNK + settle);
    let mut half: Vec<Four> = Vec::with_capacity(CHUNK + settle);
    let mut done = 0;
    while done < frames {
        let from = sound.len();
        sound.resize(CHUNK + settle, SILENCE);
        // After the end of the track, `read` gives silence.
        track.read((done + from as u64) as i64, &mut sound[from..]);
        half.extend(sound[from..].iter().map(|&[l, r]| {
            let (l, r) = (f64::from(l), f64::from(r));
            forwards.next([l, r, l, r])
        }));
        forwards.forget(NOTHING);

        let now = (frames - done).min(CHUNK as u64) as usize;
        let mut back = backwards.clone();
        let mut below: Vec<Four> = half.iter().rev().map(|&x| back.next(x)).skip(half.len() - now).collect();
        below.reverse();
        for (&[l, r], [low_l, low_r, up_to_l, up_to_r]) in sound.iter().zip(below) {
            let louder = |a: f64, b: f64| a.abs().max(b.abs()) as f32;
            let low = louder(low_l, low_r);
            let mid = louder(up_to_l - low_l, up_to_r - low_r);
            let high = louder(f64::from(l) - up_to_l, f64::from(r) - up_to_r);
            hear([l, r], [low, mid, high]);
        }
        sound.drain(..CHUNK);
        half.drain(..CHUNK);
        done += now as u64;
    }
}
