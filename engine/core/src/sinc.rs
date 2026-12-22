use crate::{Frame, MAX_FRAMES, SILENCE, Track};
use std::f64::consts::PI;

/// Zero-crossings on each side of the sinc kernel at step <= 1.
const HALF_WINGS: usize = 20;

/// Table entries per zero-crossing for the 1D fallback table and upsampling bank.
/// 512 keeps linear interpolation error below -115 dB.
const OVERSAMPLE: usize = 512;

/// Kaiser beta for ~102 dB stopband attenuation.
const KAISER_BETA: f64 = 10.2;

/// Cutoff ratio when downsampling (step > 1). 0.97 keeps 18 kHz flat within 0.01 dB on a 44.1 kHz card
/// while attenuating aliased components by > 100 dB.
const DOWN_CUTOFF: f64 = 0.97;

/// Fractional bits for fixed-point table traversal in the 1D fallback loop.
const PHASE_FRAC_BITS: u32 = 16;
const PHASE_SCALE: f64 = (1u32 << PHASE_FRAC_BITS) as f64;
const PHASE_MASK: u32 = (1u32 << PHASE_FRAC_BITS) - 1;
const INV_PHASE_SCALE: f32 = 1.0 / ((1u32 << PHASE_FRAC_BITS) as f32);

/// Hard upper bound on half-taps so every filter loop has a fixed limit even for extreme sample-rate ratios.
/// 256 covers ratios up to ~10.2 (well above 192 kHz to 44.1 kHz at 4.35).
const MAX_HALF_TAPS: usize = 256;

/// Standard file rates for which exact contiguous polyphase banks are precomputed at `new` and `set_rate`.
const STANDARD_FILE_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

/// Upper limit on phases in one exact polyphase bank so non-standard card rates keep memory small.
const MAX_EXACT_PHASES: usize = 640;

/// Maximum total weight entries across all exact polyphase banks (~1 MB cap).
const MAX_EXACT_TOTAL_WEIGHTS: usize = 262_144;

/// Output frames rendered per `Track::read` batch.
const SUB_BLOCK: usize = 64;

/// Size of the per-deck scratch buffers for source frames.
/// Must hold at least `2 * MAX_HALF_TAPS + 16` for single-frame fallback at extreme ratios,
/// and `SUB_BLOCK * 10 + 2 * MAX_HALF_TAPS + 16` for normal rates.
const SCRATCH_LEN: usize = 2048;

/// Preallocated per-deck scratch buffers for source reads and deinterleaved SIMD dot products.
pub struct SincScratch {
    frames: Box<[Frame]>,
    left: Box<[f32]>,
    right: Box<[f32]>,
}

impl std::fmt::Debug for SincScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SincScratch").field("len", &self.frames.len()).finish()
    }
}

impl SincScratch {
    pub fn new() -> SincScratch {
        SincScratch {
            frames: vec![SILENCE; SCRATCH_LEN].into_boxed_slice(),
            left: vec![0.0; SCRATCH_LEN].into_boxed_slice(),
            right: vec![0.0; SCRATCH_LEN].into_boxed_slice(),
        }
    }

    fn deinterleave(&mut self, count: usize) {
        if let (Some(src), Some(dst_l), Some(dst_r)) =
            (self.frames.get(..count), self.left.get_mut(..count), self.right.get_mut(..count))
        {
            for ((&[l, r], dl), dr) in src.iter().zip(dst_l.iter_mut()).zip(dst_r.iter_mut()) {
                *dl = l;
                *dr = r;
            }
        }
    }
}

/// One precomputed polyphase bank for an exact `(file_rate, card_rate)` pair.
/// Each row `p in 0..phases` holds the normalized filter weights for `frac = p / phases`,
/// padded with trailing zeros to `stride` (a multiple of 8) for SIMD dot products.
struct PolyBank {
    file_rate: u32,
    /// Reduced rational step: `file_rate / card_rate == step_num / phases`.
    step_num: u64,
    phases: usize,
    half_taps: usize,
    stride: usize,
    weights: Box<[f32]>,
}

impl PolyBank {
    fn build(file_rate: u32, card_rate: u32) -> Option<PolyBank> {
        let g = gcd(file_rate, card_rate);
        let phases = (card_rate / g) as usize;
        if phases == 0 || phases > MAX_EXACT_PHASES {
            return None;
        }
        let step_num = u64::from(file_rate / g);
        let step = f64::from(file_rate) / f64::from(card_rate);
        let scale = if step > 1.0 { (DOWN_CUTOFF / step).min(1.0) } else { 1.0 };
        let half_taps = ((HALF_WINGS as f64 / scale).ceil() as usize).clamp(1, MAX_HALF_TAPS);
        let taps = 2 * half_taps;
        let stride = taps.next_multiple_of(8);
        let total = phases.checked_mul(stride)?;
        if total > MAX_EXACT_TOTAL_WEIGHTS {
            return None;
        }

        let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);
        let mut weights = vec![0.0_f32; total];
        let mut raw = vec![0.0_f64; taps];

        for p in 0..phases {
            let frac = p as f64 / phases as f64;
            fill_row(&mut raw, half_taps, frac, scale, inv_i0);
            if let Some(row) = weights.get_mut(p * stride..p * stride + taps) {
                for (dst, &val) in row.iter_mut().zip(&raw) {
                    *dst = val as f32;
                }
            }
        }

        Some(PolyBank { file_rate, step_num, phases, half_taps, stride, weights: weights.into_boxed_slice() })
    }

    fn row(&self, phase: usize) -> Option<&[f32]> {
        let start = phase.checked_mul(self.stride)?;
        self.weights.get(start..start + self.stride)
    }
}

/// Interpolated polyphase bank for any upsampling ratio (`step <= 1`, `scale = 1`).
/// Holds `OVERSAMPLE + 1` rows of 40 taps (multiple of 8) so any fractional phase interpolates two rows.
struct UpsampleBank {
    half_taps: usize,
    stride: usize,
    weights: Box<[f32]>,
}

impl UpsampleBank {
    fn new() -> UpsampleBank {
        let half_taps = HALF_WINGS;
        let taps = 2 * half_taps;
        let stride = taps.next_multiple_of(8);
        let rows = OVERSAMPLE + 1;
        let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);
        let mut weights = vec![0.0_f32; rows * stride];
        let mut raw = vec![0.0_f64; taps];

        for p in 0..rows {
            let frac = p as f64 / OVERSAMPLE as f64;
            fill_row(&mut raw, half_taps, frac, 1.0, inv_i0);
            if let Some(row) = weights.get_mut(p * stride..p * stride + taps) {
                for (dst, &val) in row.iter_mut().zip(&raw) {
                    *dst = val as f32;
                }
            }
        }

        UpsampleBank { half_taps, stride, weights: weights.into_boxed_slice() }
    }

    fn row(&self, phase: usize) -> Option<&[f32]> {
        let start = phase.checked_mul(self.stride)?;
        self.weights.get(start..start + self.stride)
    }
}

/// Precomputed windowed sinc tables for reading between track frames.
/// Uses exact contiguous polyphase banks for standard rate pairs, a contiguous interpolated
/// polyphase bank for arbitrary upsampling, and a 1D Kaiser-sinc table for arbitrary downsampling.
pub struct SincTable {
    card_rate: u32,
    exact: Box<[PolyBank]>,
    upsample: UpsampleBank,
    fallback: Box<[(f32, f32)]>,
}

impl std::fmt::Debug for SincTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SincTable")
            .field("card_rate", &self.card_rate)
            .field("exact_banks", &self.exact.len())
            .field("fallback_len", &self.fallback.len())
            .finish()
    }
}

impl SincTable {
    /// Builds all tables once when the deck is created.
    pub fn new(card_rate: u32) -> SincTable {
        let card_rate = card_rate.max(1);
        let fallback = build_fallback_table();
        let upsample = UpsampleBank::new();
        let exact = build_exact_banks(card_rate);
        SincTable { card_rate, exact, upsample, fallback }
    }

    /// Rebuilds the exact polyphase banks when the sound card changes sample rate.
    pub fn set_rate(&mut self, card_rate: u32) {
        let card_rate = card_rate.max(1);
        if card_rate == self.card_rate {
            return;
        }
        // Release old banks first so peak memory does not hold both sets at once.
        self.exact = Box::new([]);
        self.card_rate = card_rate;
        self.exact = build_exact_banks(card_rate);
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
        scratch: &mut SincScratch,
    ) {
        if out.is_empty() {
            return;
        }
        let file_rate = track.rate();
        let whole_start = start_pos.fract() == 0.0 && start_pos >= 0.0 && start_pos <= MAX_FRAMES as f64;

        // Exact bit-for-bit path when step is 1 and every position is a whole frame.
        if file_rate == card_rate && whole_start {
            read_exact(track, start_pos as i64, k0, start_frames, out);
            return;
        }

        // Fast SIMD path: exact contiguous polyphase bank for standard rate pairs on a whole start frame.
        if whole_start
            && card_rate == self.card_rate
            && let Some(bank) = self.find_exact_bank(file_rate)
        {
            read_exact_poly(track, bank, start_pos as i64, k0, start_frames, out, scratch);
            return;
        }

        let step = f64::from(file_rate) / f64::from(card_rate);
        // Fast SIMD path: interpolated polyphase bank for any upsampling ratio (or fractional start at step <= 1).
        if step <= 1.0 {
            read_upsample_poly(track, &self.upsample, start_pos, k0, start_frames, file_rate, card_rate, out, scratch);
            return;
        }

        // General fallback for non-standard downsampling ratios or fractional starts at step > 1.
        self.read_fallback(track, start_pos, k0, start_frames, file_rate, card_rate, out, scratch);
    }

    fn find_exact_bank(&self, file_rate: u32) -> Option<&PolyBank> {
        self.exact.iter().find(|b| b.file_rate == file_rate)
    }

    #[allow(clippy::too_many_arguments)]
    fn read_fallback(
        &self,
        track: &Track,
        start_pos: f64,
        k0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let step = f64::from(file_rate) / f64::from(card_rate);
        let scale = (DOWN_CUTOFF / step).min(1.0);
        let half_taps = ((HALF_WINGS as f64 / scale).ceil() as usize).clamp(1, MAX_HALF_TAPS);
        let dt = scale * OVERSAMPLE as f64;
        let max_bound = MAX_FRAMES as f64 + half_taps as f64 + 2.0;
        let min_bound = -(half_taps as f64 + 2.0);

        let usable = scratch.frames.len().saturating_sub(2 * half_taps + 4);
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

            if span <= scratch.frames.len() {
                if let Some(buf) = scratch.frames.get_mut(..span) {
                    let _ = track.read(src_first, buf);
                    for i in 0..chunk {
                        let k = k_first.saturating_add(i as u64);
                        let pos = track_pos(start_pos, k, start_frames, file_rate, card_rate);
                        let frame = if pos < min_bound || pos > max_bound {
                            SILENCE
                        } else {
                            self.sample_fallback(pos, src_first, buf, half_taps, dt)
                        };
                        if let Some(slot) = out.get_mut(done + i) {
                            *slot = frame;
                        }
                    }
                }
            } else {
                let single_span = 2 * half_taps;
                for i in 0..chunk {
                    let k = k_first.saturating_add(i as u64);
                    let pos = track_pos(start_pos, k, start_frames, file_rate, card_rate);
                    let frame = if pos < min_bound || pos > max_bound {
                        SILENCE
                    } else {
                        let c = pos.floor() as i64;
                        let s0 = c.saturating_sub(half_taps as i64 - 1);
                        if let Some(buf) = scratch.frames.get_mut(..single_span) {
                            let _ = track.read(s0, buf);
                            self.sample_fallback(pos, s0, buf, half_taps, dt)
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

    fn sample_fallback(&self, pos: f64, src_first: i64, buf: &[Frame], half_taps: usize, dt: f64) -> Frame {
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
                if let Some(&(val, diff)) = self.fallback.get(idx) {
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
                if let Some(&(val, diff)) = self.fallback.get(idx) {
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

/// Stereo dot product of `left[..n]` and `right[..n]` with `weights[..n]`, where `n` is a multiple of 8.
/// Two 4-wide lanes per channel let LLVM emit SIMD multiply-add on both x86_64 and ARM64 without unsafe code.
#[inline]
fn dot_stereo_8(left: &[f32], right: &[f32], weights: &[f32]) -> Frame {
    let (l_chunks, _) = left.as_chunks::<8>();
    let (r_chunks, _) = right.as_chunks::<8>();
    let (w_chunks, _) = weights.as_chunks::<8>();

    let mut al0 = [0.0_f32; 4];
    let mut al1 = [0.0_f32; 4];
    let mut ar0 = [0.0_f32; 4];
    let mut ar1 = [0.0_f32; 4];

    // Bounded by `stride / 8 <= (2 * MAX_HALF_TAPS + 8) / 8 = 65`.
    for ((lc, rc), wc) in l_chunks.iter().zip(r_chunks).zip(w_chunks) {
        let [l0, l1, l2, l3, l4, l5, l6, l7] = *lc;
        let [r0, r1, r2, r3, r4, r5, r6, r7] = *rc;
        let [w0, w1, w2, w3, w4, w5, w6, w7] = *wc;

        al0[0] += l0 * w0;
        al0[1] += l1 * w1;
        al0[2] += l2 * w2;
        al0[3] += l3 * w3;
        al1[0] += l4 * w4;
        al1[1] += l5 * w5;
        al1[2] += l6 * w6;
        al1[3] += l7 * w7;

        ar0[0] += r0 * w0;
        ar0[1] += r1 * w1;
        ar0[2] += r2 * w2;
        ar0[3] += r3 * w3;
        ar1[0] += r4 * w4;
        ar1[1] += r5 * w5;
        ar1[2] += r6 * w6;
        ar1[3] += r7 * w7;
    }

    let sl = (al0[0] + al1[0]) + (al0[1] + al1[1]) + (al0[2] + al1[2]) + (al0[3] + al1[3]);
    let sr = (ar0[0] + ar1[0]) + (ar0[1] + ar1[1]) + (ar0[2] + ar1[2]) + (ar0[3] + ar1[3]);
    [sl, sr]
}

/// Stereo dot product linearly interpolated between two adjacent polyphase weight rows.
#[inline]
fn dot_stereo_interp_8(left: &[f32], right: &[f32], w_a: &[f32], w_b: &[f32], alpha: f32) -> Frame {
    let a = dot_stereo_8(left, right, w_a);
    let b = dot_stereo_8(left, right, w_b);
    [a[0] + alpha * (b[0] - a[0]), a[1] + alpha * (b[1] - a[1])]
}

/// Renders `out` using an exact rational polyphase bank.
/// Phase indices are computed with exact integer arithmetic from `k0` so long plays never drift
/// and output never depends on block boundaries.
fn read_exact_poly(
    track: &Track,
    bank: &PolyBank,
    start_pos: i64,
    k0: u64,
    start_frames: u64,
    out: &mut [Frame],
    scratch: &mut SincScratch,
) {
    let den = bank.phases as i128;
    let step_num = bank.step_num as i128;
    let step_q = (bank.step_num / bank.phases as u64) as i64;
    let step_r = (bank.step_num % bank.phases as u64) as usize;
    let half_taps = bank.half_taps;
    let stride = bank.stride;
    let max_center = MAX_FRAMES as i64 + half_taps as i64 + 2;
    let min_center = -(half_taps as i64 + 2);

    let step_ceil = (bank.step_num.div_ceil(bank.phases as u64)) as usize;
    let usable = scratch.frames.len().saturating_sub(stride + 4);
    let max_chunk = if step_ceil > 0 && usable > 0 { (usable / step_ceil).clamp(1, SUB_BLOCK) } else { 1 };

    let mut done = 0usize;
    // Bounded by `out.len()` because `chunk >= 1` on every iteration.
    while done < out.len() {
        let chunk = (out.len() - done).min(max_chunk);
        let k_first = k0.saturating_add(done as u64);
        let rel_first = i128::from(k_first) - i128::from(start_frames);
        let num_first = rel_first * step_num;
        let q_first = num_first.div_euclid(den);
        let r_first = num_first.rem_euclid(den) as usize;

        let rel_last = rel_first + (chunk - 1) as i128;
        let q_last = (rel_last * step_num).div_euclid(den);

        let Ok(c_first_off) = i64::try_from(q_first) else {
            if let Some(dst) = out.get_mut(done..done + chunk) {
                dst.fill(SILENCE);
            }
            done += chunk;
            continue;
        };
        let Ok(c_last_off) = i64::try_from(q_last) else {
            if let Some(dst) = out.get_mut(done..done + chunk) {
                dst.fill(SILENCE);
            }
            done += chunk;
            continue;
        };
        let center_first = start_pos.saturating_add(c_first_off);
        let center_last = start_pos.saturating_add(c_last_off);

        if center_last < min_center || center_first > max_center {
            if let Some(dst) = out.get_mut(done..done + chunk) {
                dst.fill(SILENCE);
            }
            done += chunk;
            continue;
        }

        let src_first = center_first.saturating_sub(half_taps as i64 - 1);
        let span_end = center_last.saturating_sub(half_taps as i64 - 1).saturating_add(stride as i64);
        let span = usize::try_from(span_end.saturating_sub(src_first)).unwrap_or(usize::MAX);

        if span <= scratch.frames.len() {
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
            }
            scratch.deinterleave(span);

            let mut center = center_first;
            let mut phase = r_first;
            if let Some(dst) = out.get_mut(done..done + chunk) {
                for slot in dst.iter_mut() {
                    let frame = if center < min_center || center > max_center {
                        SILENCE
                    } else if let Ok(off) = usize::try_from(center.saturating_sub(half_taps as i64 - 1) - src_first)
                        && let (Some(l), Some(r), Some(w)) =
                            (scratch.left.get(off..off + stride), scratch.right.get(off..off + stride), bank.row(phase))
                    {
                        dot_stereo_8(l, r, w)
                    } else {
                        SILENCE
                    };
                    *slot = frame;
                    center = center.saturating_add(step_q);
                    phase += step_r;
                    if phase >= bank.phases {
                        phase -= bank.phases;
                        center = center.saturating_add(1);
                    }
                }
            }
        } else if let Some(dst) = out.get_mut(done..done + chunk) {
            dst.fill(SILENCE);
        }
        done += chunk;
    }
}

/// Renders `out` using the contiguous interpolated upsampling polyphase bank (`step <= 1`).
#[allow(clippy::too_many_arguments)]
fn read_upsample_poly(
    track: &Track,
    bank: &UpsampleBank,
    start_pos: f64,
    k0: u64,
    start_frames: u64,
    file_rate: u32,
    card_rate: u32,
    out: &mut [Frame],
    scratch: &mut SincScratch,
) {
    let half_taps = bank.half_taps;
    let stride = bank.stride;
    let max_bound = MAX_FRAMES as f64 + half_taps as f64 + 2.0;
    let min_bound = -(half_taps as f64 + 2.0);
    let oversample_f = OVERSAMPLE as f64;

    let mut done = 0usize;
    // Bounded by `out.len()` because `chunk >= 1` on every iteration.
    while done < out.len() {
        let chunk = (out.len() - done).min(SUB_BLOCK);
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
        let span_end = center_last.saturating_sub(half_taps as i64 - 1).saturating_add(stride as i64);
        let span = usize::try_from(span_end.saturating_sub(src_first)).unwrap_or(usize::MAX);

        if span <= scratch.frames.len() {
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
            }
            scratch.deinterleave(span);

            if let Some(dst) = out.get_mut(done..done + chunk) {
                for (i, slot) in dst.iter_mut().enumerate() {
                    let k = k_first.saturating_add(i as u64);
                    let pos = track_pos(start_pos, k, start_frames, file_rate, card_rate);
                    let frame = if pos < min_bound || pos > max_bound {
                        SILENCE
                    } else {
                        let center = pos.floor();
                        let frac = pos - center;
                        let center_i = center as i64;
                        let scaled = frac * oversample_f;
                        let p = (scaled.floor() as usize).min(OVERSAMPLE - 1);
                        let alpha = (scaled - p as f64) as f32;
                        if let Ok(off) = usize::try_from(center_i.saturating_sub(half_taps as i64 - 1) - src_first)
                            && let (Some(l), Some(r), Some(wa), Some(wb)) = (
                                scratch.left.get(off..off + stride),
                                scratch.right.get(off..off + stride),
                                bank.row(p),
                                bank.row(p + 1),
                            )
                        {
                            dot_stereo_interp_8(l, r, wa, wb, alpha)
                        } else {
                            SILENCE
                        }
                    };
                    *slot = frame;
                }
            }
        } else if let Some(dst) = out.get_mut(done..done + chunk) {
            dst.fill(SILENCE);
        }
        done += chunk;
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

fn build_exact_banks(card_rate: u32) -> Box<[PolyBank]> {
    let mut banks = Vec::new();
    let mut total_weights = 0usize;
    for file_rate in STANDARD_FILE_RATES {
        if file_rate == card_rate {
            continue;
        }
        if let Some(bank) = PolyBank::build(file_rate, card_rate)
            && total_weights + bank.weights.len() <= MAX_EXACT_TOTAL_WEIGHTS
        {
            total_weights += bank.weights.len();
            banks.push(bank);
        }
    }
    banks.into_boxed_slice()
}

fn build_fallback_table() -> Box<[(f32, f32)]> {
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
    entries.into_boxed_slice()
}

/// Evaluates one normalized Kaiser-windowed sinc row in `f64` for fractional offset `frac in [0, 1]`.
fn fill_row(out: &mut [f64], half_taps: usize, frac: f64, scale: f64, inv_i0: f64) {
    let wings = HALF_WINGS as f64;
    let base = half_taps as isize - 1;
    let mut sum = 0.0_f64;
    for (m, slot) in out.iter_mut().enumerate() {
        let k_rel = m as isize - base;
        let x = (k_rel as f64 - frac).abs() * scale;
        let w = if x < 1e-12 {
            1.0
        } else if x >= wings {
            0.0
        } else {
            let pi_x = PI * x;
            let sinc = pi_x.sin() / pi_x;
            let r = x / wings;
            let win = bessel_i0(KAISER_BETA * (1.0 - r * r).max(0.0).sqrt()) * inv_i0;
            sinc * win
        };
        *slot = w;
        sum += w;
    }
    if sum != 0.0 {
        let inv = 1.0 / sum;
        for slot in out.iter_mut() {
            let v = *slot * inv;
            *slot = if v.abs() < 1e-30 { 0.0 } else { v };
        }
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    // Euclidean algorithm terminates in at most 32 steps for `u32`.
    for _ in 0..48 {
        if b == 0 {
            return a.max(1);
        }
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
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
