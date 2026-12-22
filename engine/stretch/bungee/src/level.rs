//! Three-band overlap-add energy conservation for `BungeeStretch`.
//!
//! When time-stretching incoherent signals (noise, hi-hats, breath), overlapping grains add in
//! power rather than amplitude, attenuating those bands by 0.4 to 1.0 dB. Comparing the smoothed
//! power of each band in Bungee's output against the exact corresponding track segment restores
//! the lost energy while leaving coherent notes, loops, and 0% passthrough untouched (`gain = 1.0`).

use deck_core::{Frame, SILENCE};

/// Split frequencies (Hz) for the 3-band power-complementary filter bank:
/// low (< 400 Hz), mid (400..2500 Hz), high (> 2500 Hz).
const LOW_HZ: f64 = 400.0;
const HIGH_HZ: f64 = 2_500.0;

/// Maximum per-band boost (+1.4 dB) to compensate overlap-add cancellation without pumping.
const MAX_GAIN: f32 = 1.18;

/// Smooth C1 knee on power ratio `r / o`:
/// - Below `KNEE_LO` (<= 0.08 dB difference, typical of coherent notes/bass/chords/loops): gain stays 1.0.
/// - Above `KNEE_HI` (>= 0.25 dB difference, typical of noise and broadband highs): full `sqrt(r / o)`.
const KNEE_LO: f32 = 1.02;
const KNEE_HI: f32 = 1.06;

/// Flush subnormals below -300 dB so fade-outs stay fast.
const FLOOR: f32 = 1e-15;

/// Stereo 1-pole low-pass filter state.
#[derive(Clone, Copy)]
struct OnePole {
    a: f32,
    y: Frame,
}

impl OnePole {
    fn new(rate: u32, cutoff_hz: f64) -> Self {
        let a = (1.0 - (-2.0 * std::f64::consts::PI * cutoff_hz / rate as f64).exp()) as f32;
        Self { a, y: SILENCE }
    }

    fn reset(&mut self) {
        self.y = SILENCE;
    }

    #[inline]
    fn step(&mut self, x: Frame) -> Frame {
        self.y[0] += self.a * (x[0] - self.y[0]);
        self.y[1] += self.a * (x[1] - self.y[1]);
        self.y
    }

    #[inline]
    fn flush(&mut self) {
        if self.y[0].abs() < FLOOR {
            self.y[0] = 0.0;
        }
        if self.y[1].abs() < FLOOR {
            self.y[1] = 0.0;
        }
    }
}

/// Restores overlap-add energy loss in incoherent frequency bands (noise, cymbals, breath).
pub(crate) struct BandLevel {
    ref_lo: OnePole,
    ref_hi: OnePole,
    out_lo: OnePole,
    out_hi: OnePole,
    /// Precomputed C1 raised-cosine ramp `[0 -> 1]` across one hop so gain updates never click.
    ramp: Box<[f32]>,
    alpha: f32,
    gain_alpha: f32,
    ref_smooth: [f32; 3],
    out_smooth: [f32; 3],
    gain: [f32; 3],
}

impl BandLevel {
    pub(crate) fn new(rate: u32, hop: usize) -> Self {
        // ~120 ms energy smoother keeps loop joins and low-note beating completely steady.
        let alpha = (1.0 - (-(hop as f64) / (rate as f64 * 0.12)).exp()) as f32;
        // ~80 ms gain follower keeps transitions C1-smooth and well below roughness frequencies.
        let gain_alpha = (1.0 - (-(hop as f64) / (rate as f64 * 0.08)).exp()) as f32;
        let ramp: Box<[f32]> = (0..hop)
            .map(|i| {
                let p = std::f64::consts::PI * (i as f64 + 0.5) / hop.max(1) as f64;
                (0.5 * (1.0 - p.cos())) as f32
            })
            .collect();
        Self {
            ref_lo: OnePole::new(rate, LOW_HZ),
            ref_hi: OnePole::new(rate, HIGH_HZ),
            out_lo: OnePole::new(rate, LOW_HZ),
            out_hi: OnePole::new(rate, HIGH_HZ),
            ramp,
            alpha,
            gain_alpha,
            ref_smooth: [0.0; 3],
            out_smooth: [0.0; 3],
            gain: [1.0; 3],
        }
    }

    pub(crate) fn reset(&mut self) {
        self.ref_lo.reset();
        self.ref_hi.reset();
        self.out_lo.reset();
        self.out_hi.reset();
        self.ref_smooth = [0.0; 3];
        self.out_smooth = [0.0; 3];
        self.gain = [1.0; 3];
    }

    /// Single-pass 3-band measurement and C1-ramped energy restoration.
    /// `ref_l` and `ref_r` are already sanitized steady reference channels for `[out_start, out_end)`.
    pub(crate) fn process(&mut self, out_hop: &mut [Frame], ref_l: &[f32], ref_r: &[f32], update: bool) {
        let hop = out_hop.len();
        let ref_len = ref_l.len().min(ref_r.len());
        if hop == 0 {
            return;
        }

        // Measure reference 3-band mean power across `[out_start, out_end)`.
        let mut ref_pow = [0.0f32; 3];
        if ref_len > 0 {
            let mut idx = 0usize;
            for (&l, &r) in ref_l.iter().zip(ref_r.iter()).take(ref_len) {
                let x = [l, r];
                let lo = self.ref_lo.step(x);
                let hi_lp = self.ref_hi.step(x);
                let mid0 = hi_lp[0] - lo[0];
                let mid1 = hi_lp[1] - lo[1];
                let hi0 = x[0] - hi_lp[0];
                let hi1 = x[1] - hi_lp[1];
                ref_pow[0] += lo[0] * lo[0] + lo[1] * lo[1];
                ref_pow[1] += mid0 * mid0 + mid1 * mid1;
                ref_pow[2] += hi0 * hi0 + hi1 * hi1;
                idx += 1;
                if idx & 31 == 0 {
                    self.ref_lo.flush();
                    self.ref_hi.flush();
                }
            }
            self.ref_lo.flush();
            self.ref_hi.flush();
            let inv = 0.5 / ref_len as f32;
            for p in &mut ref_pow {
                *p *= inv;
            }
        }

        // Apply previous hop's target ramp and measure pre-gain output power in a single pass.
        let prev_gain = self.gain;
        let mut next_gain = prev_gain;
        if update && ref_len > 0 {
            for (((&r, &o), &pg), ng) in
                self.ref_smooth.iter().zip(self.out_smooth.iter()).zip(prev_gain.iter()).zip(next_gain.iter_mut())
            {
                let target = if o > 1e-10 && r > o * KNEE_LO {
                    let ratio = r / o;
                    let full_g = ratio.sqrt().clamp(1.0, MAX_GAIN);
                    if ratio >= KNEE_HI {
                        full_g
                    } else {
                        let t = (ratio - KNEE_LO) / (KNEE_HI - KNEE_LO);
                        let s = t * t * (3.0 - 2.0 * t);
                        1.0 + s * (full_g - 1.0)
                    }
                } else {
                    1.0
                };
                let g = pg + self.gain_alpha * (target - pg);
                *ng = if (g - 1.0).abs() < 1e-5 && target == 1.0 { 1.0 } else { g };
            }
            self.gain = next_gain;
        }

        let unity = prev_gain[0] == 1.0
            && prev_gain[1] == 1.0
            && prev_gain[2] == 1.0
            && next_gain[0] == 1.0
            && next_gain[1] == 1.0
            && next_gain[2] == 1.0;

        let mut out_pow = [0.0f32; 3];
        if unity {
            for (idx, &x) in out_hop.iter().enumerate() {
                let lo = self.out_lo.step(x);
                let hi_lp = self.out_hi.step(x);
                let mid0 = hi_lp[0] - lo[0];
                let mid1 = hi_lp[1] - lo[1];
                let hi0 = x[0] - hi_lp[0];
                let hi1 = x[1] - hi_lp[1];
                out_pow[0] += lo[0] * lo[0] + lo[1] * lo[1];
                out_pow[1] += mid0 * mid0 + mid1 * mid1;
                out_pow[2] += hi0 * hi0 + hi1 * hi1;
                if idx & 31 == 31 {
                    self.out_lo.flush();
                    self.out_hi.flush();
                }
            }
        } else {
            let dg = [next_gain[0] - prev_gain[0], next_gain[1] - prev_gain[1], next_gain[2] - prev_gain[2]];
            for (idx, (frame, &w)) in out_hop.iter_mut().zip(self.ramp.iter()).enumerate() {
                let x = *frame;
                let lo = self.out_lo.step(x);
                let hi_lp = self.out_hi.step(x);
                let mid0 = hi_lp[0] - lo[0];
                let mid1 = hi_lp[1] - lo[1];
                let hi0 = x[0] - hi_lp[0];
                let hi1 = x[1] - hi_lp[1];
                out_pow[0] += lo[0] * lo[0] + lo[1] * lo[1];
                out_pow[1] += mid0 * mid0 + mid1 * mid1;
                out_pow[2] += hi0 * hi0 + hi1 * hi1;

                let g0 = prev_gain[0] + dg[0] * w;
                let g1 = prev_gain[1] + dg[1] * w;
                let g2 = prev_gain[2] + dg[2] * w;
                frame[0] = lo[0] * g0 + mid0 * g1 + hi0 * g2;
                frame[1] = lo[1] * g0 + mid1 * g1 + hi1 * g2;
                if idx & 31 == 31 {
                    self.out_lo.flush();
                    self.out_hi.flush();
                }
            }
        }
        self.out_lo.flush();
        self.out_hi.flush();

        let inv_hop = 0.5 / hop as f32;
        for p in &mut out_pow {
            *p *= inv_hop;
        }

        if update && ref_len > 0 {
            for ((rs, &rp), (os, &op)) in
                self.ref_smooth.iter_mut().zip(ref_pow.iter()).zip(self.out_smooth.iter_mut().zip(out_pow.iter()))
            {
                *rs += self.alpha * (rp - *rs);
                *os += self.alpha * (op - *os);
                if *rs < 1e-20 {
                    *rs = 0.0;
                }
                if *os < 1e-20 {
                    *os = 0.0;
                }
            }
        }
    }
}
