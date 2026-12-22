//! The Bungee library (MPL-2.0) as a grain machine. It competes with two others in step 3, and the bench picks one.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod ffi;
mod level;
#[cfg(test)]
mod measure;
mod transient;

use deck_core::{Frame, SILENCE, Stretch};
use ffi::RawStretcher;
use level::BandLevel;
use transient::TransientGuard;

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
    cola_inv: Box<[f32]>,
    transients: TransientGuard,
    level: BandLevel,
    stride: usize,
    hop: usize,
    reach: usize,
    lead: usize,
    // Exact cumulative track coordinate of `material[reach]` for the current grain.
    track_pos: i64,
    // Last three grain track centers: `[current, prev, prev2]`.
    centers: [i64; 3],
    // Cumulative frame count fed to Bungee since its first active grain; exact in `f64` up to 2^53.
    bungee_pos: u64,
    // Grains seen since `begin()`, clamped at 4.
    grain_count: u8,
}

impl BungeeStretch {
    /// Creates a Bungee stretcher with a chosen `log2_hop_adjust` (`-1`, `0`, or `+1`) and `lead` count.
    #[allow(clippy::expect_used)]
    pub(crate) fn with_config(rate: u32, log2_hop_adjust: i32, lead: usize) -> Self {
        let clamped_rate = rate.clamp(MIN_RATE, MAX_RATE);
        let adjust = log2_hop_adjust.clamp(-1, 1);
        let mut raw =
            RawStretcher::new(clamped_rate as i32, adjust).expect("Bungee stretcher setup failed for valid rate");
        let hop = raw.hop();
        let reach = raw.reach();
        let stride = 2 * reach;

        // Measure Bungee's exact analysis-times-synthesis overlap-add sum on unit DC so every
        // grain output is COLA-normalized at all tempos (removes the +/-0.25% grain-rate ripple).
        let dc_in = vec![1.0f32; 2 * stride];
        let mut dc_out = vec![SILENCE; hop];
        for k in 0..4usize {
            let _ = raw.grain(&dc_in, stride, (k * hop) as f64, 1.0, k == 0, &mut dc_out);
        }
        let mut cola_inv = vec![1.0f32; hop].into_boxed_slice();
        for (inv, frame) in cola_inv.iter_mut().zip(dc_out.iter()) {
            if frame[0].is_finite() && frame[0] > 0.5 {
                *inv = 1.0 / frame[0];
            }
        }
        raw.reset();

        let planar = vec![0.0f32; 2 * stride].into_boxed_slice();
        let transients = TransientGuard::new(clamped_rate, reach);
        let level = BandLevel::new(clamped_rate, hop);
        Self {
            raw,
            planar,
            cola_inv,
            transients,
            level,
            stride,
            hop,
            reach,
            lead,
            track_pos: 0,
            centers: [0; 3],
            bungee_pos: 0,
            grain_count: 0,
        }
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
        self.transients.reset();
        self.level.reset();
        self.track_pos = 0;
        self.centers = [0; 3];
        self.bungee_pos = 0;
        self.grain_count = 0;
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

        let clamped_moved = moved.min(2 * self.hop);
        if self.grain_count == 0 {
            self.track_pos = 0;
            self.centers = [0, 0, 0];
        } else {
            self.track_pos = self.track_pos.wrapping_add(clamped_moved as i64);
            self.centers = [self.track_pos, self.centers[0], self.centers[1]];
        }
        let mat_start = self.track_pos - self.reach as i64;
        self.transients.scan_material(material, mat_start);

        let cur_grain = self.grain_count;
        if self.grain_count < 4 {
            self.grain_count += 1;
        }

        // Grain 0 after `begin()` carries an arbitrary `moved` and never contributes to the first
        // completed output (with `lead >= 4`). Skip Bungee so grain 1 initializes at the true tempo.
        if cur_grain == 0 && self.lead >= 4 {
            out_hop.fill(SILENCE);
            return;
        }

        let expected = self.stride;
        let (left_buf, right_buf) = match self.planar.split_at_mut_checked(expected) {
            Some((l, r)) => (l, r),
            None => {
                out_hop.fill(SILENCE);
                return;
            }
        };

        let copy_len = material.len().min(expected);
        let has_onset = self.transients.has_onset_in(mat_start, mat_start + copy_len as i64);
        if let (Some(mat), Some(l_dst), Some(r_dst)) =
            (material.get(..copy_len), left_buf.get_mut(..copy_len), right_buf.get_mut(..copy_len))
        {
            if has_onset {
                for (i, ((frame, l), r)) in mat.iter().zip(l_dst.iter_mut()).zip(r_dst.iter_mut()).enumerate() {
                    let keep = 1.0 - self.transients.attack_mask(mat_start + i as i64);
                    *l = sanitize(frame[0]) * keep;
                    *r = sanitize(frame[1]) * keep;
                }
            } else {
                for ((frame, l), r) in mat.iter().zip(l_dst.iter_mut()).zip(r_dst.iter_mut()) {
                    *l = sanitize(frame[0]);
                    *r = sanitize(frame[1]);
                }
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

        let min_live = if self.lead >= 4 { 3 } else { 2 };
        let lookahead = self.reach as i64;
        let need_pre_echo_cap =
            cur_grain >= min_live && self.transients.has_upcoming_onset(self.centers[2], self.centers[1], lookahead);
        if need_pre_echo_cap {
            self.transients.build_steady_prefix(left_buf, right_buf);
        }

        let (reset, speed) = if (self.lead >= 4 && cur_grain == 1) || (self.lead < 4 && cur_grain == 0) {
            let init_speed =
                if cur_grain == 1 { (clamped_moved as f64 / self.hop as f64).clamp(0.25, 2.0) } else { 1.0 };
            self.bungee_pos = 0;
            (true, init_speed)
        } else {
            self.bungee_pos = self.bungee_pos.wrapping_add(clamped_moved as u64);
            (false, clamped_moved as f64 / self.hop as f64)
        };

        if !self.raw.grain(&self.planar, self.stride, self.bungee_pos as f64, speed, reset, out_hop) {
            out_hop.fill(SILENCE);
            return;
        }

        for (frame, &inv) in out_hop.iter_mut().zip(self.cola_inv.iter()) {
            frame[0] *= inv;
            frame[1] *= inv;
        }

        if cur_grain >= min_live {
            let out_start = self.centers[2];
            let out_end = self.centers[1];
            let attack_near = self.transients.any_voice_active() || self.transients.has_onset_in(out_start, out_end);

            if need_pre_echo_cap || self.transients.cap_gain_active() {
                self.transients.cap_pre_echo(out_hop, mat_start, copy_len, out_start, out_end, lookahead);
            }

            // Restore overlap-add energy loss in incoherent bands (noise, highs) on steady regions.
            let ref_lo = (out_start - mat_start).clamp(0, copy_len as i64) as usize;
            let ref_hi = (out_end - mat_start).clamp(ref_lo as i64, copy_len as i64) as usize;
            let ref_l = self.planar.get(ref_lo..ref_hi).unwrap_or(&[]);
            let ref_r = self.planar.get(expected + ref_lo..expected + ref_hi).unwrap_or(&[]);
            self.level.process(out_hop, ref_l, ref_r, !attack_near && cur_grain >= self.lead as u8);

            self.transients.mix_attacks(out_hop, material, mat_start, out_start, out_end);
        }
    }
}
