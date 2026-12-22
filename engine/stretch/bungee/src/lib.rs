//! The Bungee library (MPL-2.0) as a grain machine. It competes with two others in step 3, and the bench picks one.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod ffi;
#[cfg(test)]
mod measure;

use deck_core::{Frame, SILENCE, Stretch};
use ffi::RawStretcher;

/// Sample rate limits accepted by Bungee's PFFFT sizes (`log2SynthesisHop >= 3` and `<= 17`).
const MIN_RATE: u32 = 2_048;
const MAX_RATE: u32 = 1_000_000;

/// Inputs below -300 dB are flushed to zero before FFT so squaring energy never hits subnormals.
const INPUT_FLOOR: f32 = 1e-15;

/// Upper bound on input sample magnitude (+60 dBFS) so spectral energy cannot overflow `f32`.
const INPUT_CEIL: f32 = 1_024.0;

/// Default granularity adjustment (`-1`, `0`, or `+1`). Chosen from measurements.
const DEFAULT_HOP_ADJUST: i32 = 0;

/// Lead grains before the first complete overlap-add output frame.
const DEFAULT_LEAD_GRAINS: usize = 3;

/// Makes one for a sound card that runs at `rate`. Everything it will ever need is reserved here.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    Box::new(BungeeStretch::with_config(rate, DEFAULT_HOP_ADJUST, DEFAULT_LEAD_GRAINS))
}

/// Key lock built on Bungee's granular interface.
pub struct BungeeStretch {
    raw: RawStretcher,
    planar: Box<[f32]>,
    stride: usize,
    hop: usize,
    reach: usize,
    lead: usize,
    // Exact cumulative frame count from `begin()`; fits in `f64` without loss up to 2^53 frames.
    position: u64,
    started: bool,
}

impl BungeeStretch {
    /// Creates a Bungee stretcher with a chosen `log2_hop_adjust` (`-1`, `0`, or `+1`) and `lead` count.
    #[allow(clippy::expect_used)]
    pub(crate) fn with_config(rate: u32, log2_hop_adjust: i32, lead: usize) -> Self {
        let clamped_rate = rate.clamp(MIN_RATE, MAX_RATE) as i32;
        let adjust = log2_hop_adjust.clamp(-1, 1);
        let raw = RawStretcher::new(clamped_rate, adjust).expect("Bungee stretcher setup failed for valid rate");
        let hop = raw.hop();
        let reach = raw.reach();
        let stride = 2 * reach;
        let planar = vec![0.0f32; 2 * stride].into_boxed_slice();
        Self { raw, planar, stride, hop, reach, lead, position: 0, started: false }
    }
}

#[inline]
fn sanitize(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < INPUT_FLOOR { 0.0 } else { x.clamp(-INPUT_CEIL, INPUT_CEIL) }
}

impl Stretch for BungeeStretch {
    fn hop(&self) -> usize {
        self.hop
    }

    fn reach(&self) -> usize {
        self.reach
    }

    fn behind(&self) -> usize {
        // Bungee's 4-hop synthesis window outputs the segment from 2 hops before the
        // current grain's center (`grains[2]` to `grains[1]`).
        2 * self.hop
    }

    fn lead(&self) -> usize {
        self.lead
    }

    fn begin(&mut self) {
        self.raw.reset();
        self.position = 0;
        self.started = false;
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        if out.len() < self.hop {
            out.fill(SILENCE);
            return;
        }
        let out_hop = match out.get_mut(..self.hop) {
            Some(slice) => slice,
            None => return,
        };

        let expected = self.stride;
        let (left_buf, right_buf) = match self.planar.split_at_mut_checked(expected) {
            Some((l, r)) => (l, r),
            None => {
                out_hop.fill(SILENCE);
                return;
            }
        };

        let copy_len = material.len().min(expected);
        if let (Some(mat), Some(l_dst), Some(r_dst)) =
            (material.get(..copy_len), left_buf.get_mut(..copy_len), right_buf.get_mut(..copy_len))
        {
            for ((frame, l), r) in mat.iter().zip(l_dst.iter_mut()).zip(r_dst.iter_mut()) {
                *l = sanitize(frame[0]);
                *r = sanitize(frame[1]);
            }
        }
        if copy_len < expected {
            if let Some(tail) = left_buf.get_mut(copy_len..expected) {
                tail.fill(0.0);
            }
            if let Some(tail) = right_buf.get_mut(copy_len..expected) {
                tail.fill(0.0);
            }
        }

        let reset = !self.started;
        let speed = if reset {
            // `moved` on the first grain is arbitrary; start neutral at speed 1.0.
            self.position = 0;
            self.started = true;
            1.0
        } else {
            let clamped_moved = moved.min(2 * self.hop);
            self.position = self.position.wrapping_add(clamped_moved as u64);
            clamped_moved as f64 / self.hop as f64
        };

        if !self.raw.grain(&self.planar, self.stride, self.position as f64, speed, reset, out_hop) {
            out_hop.fill(SILENCE);
        }
    }
}
