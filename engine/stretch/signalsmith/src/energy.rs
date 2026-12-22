//! Two-band additive energy conservation for incoherent overlap-add loss.
//!
//! When time-stretching noisy or broadband signals, overlapping STFT synthesis windows with
//! partially decorrelated phases lose energy (-0.4 to -1.2 dB), while tonal signals stay at 0 dB.
//! Splitting both the time-aligned reference input and the stretched output into two exact
//! additive bands (`low + high == x` via a 1-pole crossover at 2 kHz) and slowly restoring the
//! smoothed energy ratio recovers broadband and hi-hat level without affecting tonal notes or 0%.

use deck_core::{Frame, QUIETEST, SILENCE};

const MIN_ENERGY: f32 = 1e-8;
const MAX_GAIN: f32 = 1.25;
const ANTI_DENORMAL: f32 = 1e-24;

#[inline]
fn flush_tiny(x: f32) -> f32 {
    if x.abs() >= QUIETEST { x } else { 0.0 }
}

pub(crate) struct EnergyComp {
    lp_alpha: f32,
    smooth_alpha: f32,
    in_lp: Frame,
    out_lp: Frame,
    e_in_lo: f32,
    e_out_lo: f32,
    e_in_hi: f32,
    e_out_hi: f32,
    prev_gain_lo: f32,
    prev_gain_hi: f32,
    gain_lo: f32,
    gain_hi: f32,
}

impl EnergyComp {
    pub(crate) fn new(rate: u32, hop: usize) -> Self {
        let r = rate.clamp(8_000, 384_000) as f64;
        let lp_alpha = (1.0 - (-2.0 * core::f64::consts::PI * 2000.0 / r).exp()) as f32;
        let hop_sec = hop as f64 / r;
        let smooth_alpha = (1.0 - (-hop_sec / 0.070).exp()) as f32;
        Self {
            lp_alpha,
            smooth_alpha,
            in_lp: SILENCE,
            out_lp: SILENCE,
            e_in_lo: 0.0,
            e_out_lo: 0.0,
            e_in_hi: 0.0,
            e_out_hi: 0.0,
            prev_gain_lo: 1.0,
            prev_gain_hi: 1.0,
            gain_lo: 1.0,
            gain_hi: 1.0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.in_lp = SILENCE;
        self.out_lp = SILENCE;
        self.e_in_lo = 0.0;
        self.e_out_lo = 0.0;
        self.e_in_hi = 0.0;
        self.e_out_hi = 0.0;
        self.prev_gain_lo = 1.0;
        self.prev_gain_hi = 1.0;
        self.gain_lo = 1.0;
        self.gain_hi = 1.0;
    }

    /// Updates band energies from the time-aligned ducked input `[mat_start, mat_end)` in `ducked_ring`
    /// and applies a per-sample linearly ramped additive band gain to `out_slice` in a single pass.
    pub(crate) fn process(
        &mut self,
        ducked_ring: &[Frame],
        ring_mask: usize,
        mat_start: i64,
        mat_end: i64,
        freeze_update: bool,
        out_slice: &mut [Frame],
    ) {
        let out_len = out_slice.len();
        if out_len == 0 {
            return;
        }

        let lp_a = self.lp_alpha;
        let in_count = (mat_end - mat_start).clamp(0, 4096) as usize;
        let mut sum_in_lo = 0.0_f32;
        let mut sum_in_hi = 0.0_f32;
        let mut in_lp0 = self.in_lp[0];
        let mut in_lp1 = self.in_lp[1];
        for k in 0..in_count {
            let idx = ((mat_start + k as i64) as usize) & ring_mask;
            let f = ducked_ring.get(idx).copied().unwrap_or(SILENCE);
            in_lp0 = (in_lp0 + lp_a * (f[0] - in_lp0)) + ANTI_DENORMAL - ANTI_DENORMAL;
            in_lp1 = (in_lp1 + lp_a * (f[1] - in_lp1)) + ANTI_DENORMAL - ANTI_DENORMAL;
            let hi0 = f[0] - in_lp0;
            let hi1 = f[1] - in_lp1;
            sum_in_lo += in_lp0 * in_lp0 + in_lp1 * in_lp1;
            sum_in_hi += hi0 * hi0 + hi1 * hi1;
        }
        self.in_lp = [flush_tiny(in_lp0), flush_tiny(in_lp1)];

        // Single pass: measure unscaled band energy while ramping smoothly from `prev_gain` to `gain`.
        let g0_lo = self.prev_gain_lo;
        let g0_hi = self.prev_gain_hi;
        let g1_lo = self.gain_lo;
        let g1_hi = self.gain_hi;
        let unity = (g0_lo - 1.0).abs() < 1e-5
            && (g1_lo - 1.0).abs() < 1e-5
            && (g0_hi - 1.0).abs() < 1e-5
            && (g1_hi - 1.0).abs() < 1e-5;

        let mut out_lp0 = self.out_lp[0];
        let mut out_lp1 = self.out_lp[1];
        let mut sum_out_lo = 0.0_f32;
        let mut sum_out_hi = 0.0_f32;

        if unity {
            for &f in out_slice.iter() {
                out_lp0 = (out_lp0 + lp_a * (f[0] - out_lp0)) + ANTI_DENORMAL - ANTI_DENORMAL;
                out_lp1 = (out_lp1 + lp_a * (f[1] - out_lp1)) + ANTI_DENORMAL - ANTI_DENORMAL;
                let hi0 = f[0] - out_lp0;
                let hi1 = f[1] - out_lp1;
                sum_out_lo += out_lp0 * out_lp0 + out_lp1 * out_lp1;
                sum_out_hi += hi0 * hi0 + hi1 * hi1;
            }
        } else {
            let inv_n = 1.0 / out_len as f32;
            let step_lo = (g1_lo - g0_lo) * inv_n;
            let step_hi = (g1_hi - g0_hi) * inv_n;
            let mut g_lo = g0_lo;
            let mut g_hi = g0_hi;
            for f in out_slice.iter_mut() {
                out_lp0 = (out_lp0 + lp_a * (f[0] - out_lp0)) + ANTI_DENORMAL - ANTI_DENORMAL;
                out_lp1 = (out_lp1 + lp_a * (f[1] - out_lp1)) + ANTI_DENORMAL - ANTI_DENORMAL;
                let hi0 = f[0] - out_lp0;
                let hi1 = f[1] - out_lp1;
                sum_out_lo += out_lp0 * out_lp0 + out_lp1 * out_lp1;
                sum_out_hi += hi0 * hi0 + hi1 * hi1;
                f[0] = g_lo * out_lp0 + g_hi * hi0;
                f[1] = g_lo * out_lp1 + g_hi * hi1;
                g_lo += step_lo;
                g_hi += step_hi;
            }
        }
        self.out_lp = [flush_tiny(out_lp0), flush_tiny(out_lp1)];
        self.prev_gain_lo = g1_lo;
        self.prev_gain_hi = g1_hi;

        if !freeze_update && in_count > 0 {
            let inv_in = 1.0 / in_count as f32;
            let inv_out = 1.0 / out_len as f32;
            let sa = self.smooth_alpha;
            self.e_in_lo = flush_tiny(self.e_in_lo + sa * (sum_in_lo * inv_in - self.e_in_lo));
            self.e_out_lo = flush_tiny(self.e_out_lo + sa * (sum_out_lo * inv_out - self.e_out_lo));
            self.e_in_hi = flush_tiny(self.e_in_hi + sa * (sum_in_hi * inv_in - self.e_in_hi));
            self.e_out_hi = flush_tiny(self.e_out_hi + sa * (sum_out_hi * inv_out - self.e_out_hi));

            let target_lo = if self.e_out_lo > MIN_ENERGY && self.e_in_lo > MIN_ENERGY {
                (self.e_in_lo / self.e_out_lo).sqrt().clamp(1.0, MAX_GAIN)
            } else {
                1.0
            };
            let target_hi = if self.e_out_hi > MIN_ENERGY && self.e_in_hi > MIN_ENERGY {
                (self.e_in_hi / self.e_out_hi).sqrt().clamp(1.0, MAX_GAIN)
            } else {
                1.0
            };
            self.gain_lo += sa * (target_lo - self.gain_lo);
            self.gain_hi += sa * (target_hi - self.gain_hi);
        }
    }
}
