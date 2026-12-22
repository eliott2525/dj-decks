use crate::{Frame, MAX_FRAMES, SILENCE, Track};
use std::f64::consts::PI;

/// Zero-crossings on each side of the sinc kernel at step <= 1.
const HALF_WINGS: usize = 20;

/// Table entries per zero-crossing. 512 keeps linear interpolation error below -115 dB.
const OVERSAMPLE: usize = 512;

/// Kaiser beta for ~102 dB stopband attenuation.
const KAISER_BETA: f64 = 10.2;

/// Cutoff ratio when downsampling (step > 1). 0.97 keeps 18 kHz flat within 0.01 dB on a 44.1 kHz card
/// while attenuating aliased components by > 95 dB.
const DOWN_CUTOFF: f64 = 0.97;

/// Fractional bits for fixed-point table traversal inside the inner filter loop.
const PHASE_FRAC_BITS: u32 = 16;
const PHASE_SCALE: f64 = (1u32 << PHASE_FRAC_BITS) as f64;
const PHASE_MASK: u32 = (1u32 << PHASE_FRAC_BITS) - 1;
const INV_PHASE_SCALE: f32 = 1.0 / ((1u32 << PHASE_FRAC_BITS) as f32);

/// Hard upper bound on half-taps so every filter loop has a fixed limit even for extreme sample-rate ratios.
/// 256 covers ratios up to ~10.2 (well above 192 kHz to 44.1 kHz at 4.35).
const MAX_HALF_TAPS: usize = 256;

/// Output frames rendered per `Track::read` batch.
const SUB_BLOCK: usize = 64;

/// Size of the per-deck scratch buffer for source frames.
/// Must hold at least `2 * MAX_HALF_TAPS + 4` for single-frame fallback at extreme ratios,
/// and `SUB_BLOCK * 10 + 2 * MAX_HALF_TAPS + 4` for normal rates.
pub const SCRATCH_LEN: usize = 2048;

/// Precomputed Kaiser-windowed sinc table for reading between track frames.
/// Each entry stores `(value, next_value - value)` for one-lookup linear interpolation.
pub struct SincTable {
    entries: Box<[(f32, f32)]>,
}

impl std::fmt::Debug for SincTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SincTable").field("len", &self.entries.len()).finish()
    }
}

impl SincTable {
    /// Builds the windowed sinc table once when the deck is created.
    pub fn new() -> SincTable {
        let len = HALF_WINGS * OVERSAMPLE + 1;
        let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);
        let wings = HALF_WINGS as f64;
        let mut raw = Vec::with_capacity(len + 1);
        for i in 0..len {
            let x = i as f64 / OVERSAMPLE as f64;
            let val = if i == 0 {
                1.0
            } else if i + 1 == len {
                0.0
            } else {
                let pi_x = PI * x;
                let sinc = pi_x.sin() / pi_x;
                let r = x / wings;
                let win = bessel_i0(KAISER_BETA * (1.0 - r * r).max(0.0).sqrt()) * inv_i0;
                sinc * win
            };
            raw.push(val);
        }
        raw.push(0.0);

        let mut entries = Vec::with_capacity(len);
        for pair in raw.windows(2) {
            if let [a, b] = *pair {
                entries.push((a as f32, (b - a) as f32));
            }
        }
        SincTable { entries: entries.into_boxed_slice() }
    }

    /// Reads `out.len()` frames from `track`, where output `i` is at offset `k0 + i` from a start at `start_pos`
    /// with `start_frames` rise frames. Positions are always calculated from `start_pos`, never accumulated.
    #[allow(clippy::too_many_arguments)]
    pub fn read_span(
        &self,
        track: &Track,
        start_pos: f64,
        k0: u64,
        start_frames: u64,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut [Frame],
    ) {
        if out.is_empty() {
            return;
        }
        let file_rate = track.rate();
        // Exact bit-for-bit path when step is 1 and every position is a whole frame.
        if file_rate == card_rate && start_pos.fract() == 0.0 && start_pos >= 0.0 && start_pos <= MAX_FRAMES as f64 {
            read_exact(track, start_pos as i64, k0, start_frames, out);
            return;
        }

        let step = f64::from(file_rate) / f64::from(card_rate);
        let scale = if step > 1.0 { (DOWN_CUTOFF / step).min(1.0) } else { 1.0 };
        let half_taps = ((HALF_WINGS as f64 / scale).ceil() as usize).clamp(1, MAX_HALF_TAPS);
        let dt = scale * OVERSAMPLE as f64;
        let max_bound = MAX_FRAMES as f64 + half_taps as f64 + 2.0;
        let min_bound = -(half_taps as f64 + 2.0);

        // Choose a sub-block length whose source span always fits inside `scratch`.
        let usable = scratch.len().saturating_sub(2 * half_taps + 4);
        let max_chunk = if step > 0.0 && usable > 0 {
            let est = (usable as f64 / step).floor();
            if est >= SUB_BLOCK as f64 {
                SUB_BLOCK
            } else if est >= 1.0 {
                est as usize
            } else {
                1
            }
        } else {
            1
        };

        let mut done = 0usize;
        // Bounded by `out.len()` because `chunk >= 1` on every iteration.
        while done < out.len() {
            let chunk = (out.len() - done).min(max_chunk);
            let k_first = k0.saturating_add(done as u64);
            let k_last = k_first.saturating_add((chunk - 1) as u64);
            let pos_first = track_pos(start_pos, k_first, start_frames, file_rate, card_rate);
            let pos_last = track_pos(start_pos, k_last, start_frames, file_rate, card_rate);

            if pos_last < min_bound || pos_first > max_bound {
                if let Some(dst) = out.get_mut(done..done + chunk) {
                    dst.fill(SILENCE);
                }
                done += chunk;
                continue;
            }

            let center_first = pos_first.floor() as i64;
            let center_last = pos_last.floor() as i64;
            let src_first = center_first.saturating_sub(half_taps as i64 - 1);
            let src_last = center_last.saturating_add(half_taps as i64);
            let span = usize::try_from(src_last.saturating_sub(src_first).saturating_add(1)).unwrap_or(usize::MAX);

            if span <= scratch.len() {
                if let Some(buf) = scratch.get_mut(..span) {
                    let _ = track.read(src_first, buf);
                    for i in 0..chunk {
                        let k = k_first.saturating_add(i as u64);
                        let pos = track_pos(start_pos, k, start_frames, file_rate, card_rate);
                        let frame = if pos < min_bound || pos > max_bound {
                            SILENCE
                        } else {
                            self.sample_from_buf(pos, src_first, buf, half_taps, dt)
                        };
                        if let Some(slot) = out.get_mut(done + i) {
                            *slot = frame;
                        }
                    }
                }
            } else {
                // Fallback for extreme step values: read one output frame at a time.
                let single_span = 2 * half_taps;
                for i in 0..chunk {
                    let k = k_first.saturating_add(i as u64);
                    let pos = track_pos(start_pos, k, start_frames, file_rate, card_rate);
                    let frame = if pos < min_bound || pos > max_bound {
                        SILENCE
                    } else {
                        let c = pos.floor() as i64;
                        let s0 = c.saturating_sub(half_taps as i64 - 1);
                        if let Some(buf) = scratch.get_mut(..single_span) {
                            let _ = track.read(s0, buf);
                            self.sample_from_buf(pos, s0, buf, half_taps, dt)
                        } else {
                            SILENCE
                        }
                    };
                    if let Some(slot) = out.get_mut(done + i) {
                        *slot = frame;
                    }
                }
            }
            done += chunk;
        }
    }

    fn sample_from_buf(&self, pos: f64, src_first: i64, buf: &[Frame], half_taps: usize, dt: f64) -> Frame {
        let center = pos.floor();
        let frac = pos - center;
        let center_i = center as i64;
        let Ok(offset) = usize::try_from(center_i.saturating_sub(src_first)) else {
            return SILENCE;
        };
        let left_start = offset.saturating_sub(half_taps - 1);
        let right_end = offset.saturating_add(half_taps);

        let mut sum_l = 0.0_f32;
        let mut sum_r = 0.0_f32;
        let mut w_sum = 0.0_f32;
        let dt_fix = (dt * PHASE_SCALE).round() as u32;
        let max_t = ((HALF_WINGS * OVERSAMPLE) as u32) << PHASE_FRAC_BITS;

        if let Some(left) = buf.get(left_start..=offset) {
            let mut t = (frac * dt * PHASE_SCALE).round() as u32;
            // Bounded by `half_taps <= MAX_HALF_TAPS`.
            for &[l, r] in left.iter().rev() {
                if t > max_t {
                    break;
                }
                let idx = (t >> PHASE_FRAC_BITS) as usize;
                if let Some(&(val, diff)) = self.entries.get(idx) {
                    let f = (t & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let w = val + f * diff;
                    sum_l += l * w;
                    sum_r += r * w;
                    w_sum += w;
                }
                t = t.saturating_add(dt_fix);
            }
        }

        if let Some(right) = buf.get(offset + 1..=right_end) {
            let mut t = ((1.0 - frac) * dt * PHASE_SCALE).round() as u32;
            // Bounded by `half_taps <= MAX_HALF_TAPS`.
            for &[l, r] in right {
                if t > max_t {
                    break;
                }
                let idx = (t >> PHASE_FRAC_BITS) as usize;
                if let Some(&(val, diff)) = self.entries.get(idx) {
                    let f = (t & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let w = val + f * diff;
                    sum_l += l * w;
                    sum_r += r * w;
                    w_sum += w;
                }
                t = t.saturating_add(dt_fix);
            }
        }

        if w_sum != 0.0 {
            let inv = 1.0 / w_sum;
            [sum_l * inv, sum_r * inv]
        } else {
            SILENCE
        }
    }
}

/// Exact track position at offset `k` from a start at `start_pos` with `start_frames` rise frames.
/// Always calculated from `start_pos`, never accumulated.
pub fn track_pos(start_pos: f64, k: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
    if file_rate == card_rate {
        if k < start_frames { start_pos - (start_frames - k) as f64 } else { start_pos + (k - start_frames) as f64 }
    } else if k < start_frames {
        let before = (start_frames - k) as f64;
        start_pos - (before * f64::from(file_rate)) / f64::from(card_rate)
    } else {
        let after = (k - start_frames) as f64;
        start_pos + (after * f64::from(file_rate)) / f64::from(card_rate)
    }
}

/// Exact track position `elapsed` output frames after `origin_pos`.
pub fn track_pos_forward(origin_pos: f64, elapsed: u64, file_rate: u32, card_rate: u32) -> f64 {
    if file_rate == card_rate {
        origin_pos + elapsed as f64
    } else {
        origin_pos + (elapsed as f64 * f64::from(file_rate)) / f64::from(card_rate)
    }
}

fn read_exact(track: &Track, start_pos: i64, k0: u64, start_frames: u64, out: &mut [Frame]) {
    let first = if k0 < start_frames {
        let before = i64::try_from(start_frames - k0).unwrap_or(i64::MAX);
        start_pos.saturating_sub(before)
    } else {
        let after = i64::try_from(k0 - start_frames).unwrap_or(i64::MAX);
        start_pos.saturating_add(after)
    };
    let _ = track.read(first, out);
}

/// Modified Bessel function of the first kind, order 0.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half_sq = (x * 0.5) * (x * 0.5);
    // Converges to f64 precision in under 35 terms for |x| <= 20.
    for k in 1..=50 {
        let kf = k as f64;
        term *= half_sq / (kf * kf);
        sum += term;
        if term <= sum * 1e-16 {
            break;
        }
    }
    sum
}
