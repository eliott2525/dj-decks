use crate::place::Line;
use crate::{Frame, MAX_FRAMES, SILENCE, Track};
use std::f64::consts::PI;
use std::ops::Range;

/// Minimum zero-crossings on each side of the sinc kernel (used for R >= 48 kHz).
const MIN_WINGS: usize = 20;

/// Zero-crossings on each side at R = 44.1 kHz (35 passes 20 kHz and stops >= 24.1 kHz).
const MID_WINGS: usize = 35;

/// Zero-crossings on each side for low sample rates (R < 42 kHz), where every false note is audible.
/// With cutoff at 0.9535 * R / 2, 70 wings pass 0.90 * R / 2 within 0.01 dB and reject >= R / 2 by > 100 dB.
const LOW_RATE_WINGS: usize = 70;

/// Cutoff fraction of R / 2 when R < 42 kHz (midpoint between 0.907 and 1.000).
const LOW_RATE_CUTOFF: f64 = 0.9535;

/// Kaiser beta for ~102 dB stopband attenuation (exact and upsampling banks).
const KAISER_BETA: f64 = 10.2;

/// Kaiser beta for the downsampling ladder (~98 dB stopband attenuation, 8 dB better than the -90 dB target).
const DOWN_KAISER_BETA: f64 = 9.8;

/// Table entries per zero-crossing for the fallback sinc table and 20/35-wing upsampling banks.
/// 512 keeps linear interpolation error below -115 dB.
const OVERSAMPLE: usize = 512;

/// Phase rows for the 70-wing upsampling banks.
/// 256 keeps linear interpolation error below -104 dB while holding memory to ~150 KB each.
const LOW_UP_PHASES: usize = 256;

/// Entries in the normalized Kaiser window lookup table for `r in [0, 1]`.
const KAISER_TABLE_STEPS: usize = 1024;

/// Resolution of the temporary `f64` Kaiser table used while building polyphase banks.
/// 4096 keeps window error below 1e-7 (-140 dB) and avoids repeated Bessel evaluations.
const KAISER_BUILD_STEPS: usize = 4096;

/// Fractional bits for fixed-point table traversal in the fallback loop.
const PHASE_FRAC_BITS: u32 = 16;
const PHASE_SCALE: f64 = (1u32 << PHASE_FRAC_BITS) as f64;
const PHASE_MASK: u32 = (1u32 << PHASE_FRAC_BITS) - 1;
const INV_PHASE_SCALE: f32 = 1.0 / ((1u32 << PHASE_FRAC_BITS) as f32);

/// Hard upper bound on half-taps so every filter loop has a fixed limit even for extreme sample-rate ratios.
/// 2048 covers 192 kHz on an 8 kHz Bluetooth headset (1762 half-taps) without truncating the filter.
const MAX_HALF_TAPS: usize = 2048;

/// Standard high file rates for which exact contiguous polyphase banks are precomputed at `new` and `set_rate`.
const STANDARD_FILE_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// Upper limit on phases in one exact polyphase bank so non-standard card rates keep memory small.
const MAX_EXACT_PHASES: usize = 640;

/// Maximum total weight entries across all exact polyphase banks (~1 MB cap).
const MAX_EXACT_TOTAL_WEIGHTS: usize = 262_144;

/// Maximum total weight entries across the variable-speed downsampling ladder (~4 MB cap).
const MAX_DOWN_TOTAL_WEIGHTS: usize = 1_050_000;

/// Maximum downsampling step covered by the precomputed SIMD ladder before 2x half-band pre-decimation.
const DOWN_LADDER_MAX_STEP: f64 = 3.0;

/// Half-band 2x pre-decimator: 63-tap symmetric Kaiser-windowed filter (`M = 16` odd pairs, `half = 31`).
/// For `step >= 2.47` and `f_eff >= 102 kHz`, passes up to 20.1 kHz within 0.001 dB and rejects all folded aliases
/// below 20 kHz by > 98 dB, halving filter taps for 96/176.4/192 kHz files on 44.1/48 kHz cards.
const HB_PAIRS: usize = 16;
const HB_HALF: usize = 2 * HB_PAIRS - 1;
/// It begins above the place where two filters of a 44.1 kHz card meet (2.456), because only two can fade at a time.
const HB_MIN_STEP: f64 = 2.47;
const HB_MIN_FEFF: f64 = 102_000.0;

/// Fast 31-tap half-band pre-decimator (`M = 8` odd pairs, `half = 15`) for early stages of multi-stage decimation
/// (`stages >= 2`), where the transition band is > 0.38 cycles/sample (> 91 dB rejection at half the SIMD cost).
const HB_FAST_PAIRS: usize = 8;
const HB_FAST_HALF: usize = 2 * HB_FAST_PAIRS - 1;

/// Most half-band stages in a row. 5 reach 16 times the speed of a 192 kHz file on a 44.1 kHz card.
const HB_STAGES: u32 = 5;

/// Up to this speed, the filter of a hand follows its speed (rule 62). Above it, the filter stays as it is there. By then the
/// sound is on its way to silence (rule 61), and only false notes near the end of what people hear come through. Following
/// up to `HAND_SILENT` would make the slowest block slower than 10%.
pub(crate) const HAND_FILTER: f64 = 12.0;

/// Below this part, a filter in a blend isn't calculated (-140 dB).
const FILTER_LEAST: f64 = 1e-7;

/// The part of the speed over which one filter fades into the next. They let the highest notes through at different
/// volumes, so a sudden change makes a false note of such a tone while the tempo moves. A hand uses the same part, so
/// nothing changes when it comes or goes. Smaller than the distance between any two of the places where filters meet,
/// except for one pair that only a hand reaches, with its own smaller blend.
const MEET: f64 = 0.005;

/// Just past the place where two filters meet.
const PAST: f64 = 1e-9;

/// Size of the per-deck decimation scratch buffer (holds half of what `SCRATCH_LEN` holds: the frames after the first half-band stage).
const DEC_SCRATCH_LEN: usize = 12_288;

/// Output frames rendered per `Track::read` batch. 256 lets a whole audio block read and deinterleave once.
const SUB_BLOCK: usize = 256;

/// Size of the per-deck scratch buffers for source frames.
/// Holds 256 frames at 12x on 192 kHz -> 44.1 kHz in a single pass, next to what its filter needs on both sides.
const SCRATCH_LEN: usize = 24_576;

/// One output frame's read request for the variable-speed resampler.
/// Supports any position, forward or backward motion, speed through 0, and speeds up to 8x+ (step 4).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReadPoint {
    /// Track frame to read at. Positions `< 0.0` yield exact silence (rules 8 and 36).
    pub pos: f64,
    /// Instantaneous speed `|d(pos)/d(out_frame)|` (`|speed| * file_rate / card_rate`), used to pick filter width.
    pub step: f64,
}

/// Filter geometry derived from effective input rate and card rate.
#[derive(Debug, Clone, Copy)]
struct FilterSpec {
    /// Cutoff in input-sample Nyquist units (`2 * f_c / file_rate`), in `(0, 1]`.
    scale: f64,
    /// Effective zero-crossings on each side (shrinks smoothly if `half_taps` hits `MAX_HALF_TAPS`).
    wings: f64,
    half_taps: usize,
}

fn filter_spec(file_rate: u32, card_rate: u32) -> FilterSpec {
    let f = f64::from(file_rate.max(1));
    let r = file_rate.min(card_rate).max(1);
    let r_f = f64::from(r);

    let (scale, target_wings) = if r >= 44_100 {
        // Middle at R / 2: passes up to 20 kHz, stops from R - 20 kHz so folded aliases land above 20 kHz.
        let scale = (r_f / f).min(1.0);
        let wings = ((3.25 * r_f) / (r_f - 40_000.0)).ceil() as usize;
        (scale, wings.clamp(MIN_WINGS, LOW_RATE_WINGS))
    } else {
        // Below 44.1 kHz, aliases below R / 2 are audible: stop from R / 2 and pass up to 0.907 * R / 2.
        let scale = (LOW_RATE_CUTOFF * r_f / f).min(1.0);
        (scale, LOW_RATE_WINGS)
    };

    spec_from(scale, target_wings)
}

/// Filter geometry for variable-speed reading at `step = |speed| * file_rate / card_rate`.
fn variable_filter_spec(card_rate: u32, step: f64) -> FilterSpec {
    let card_f = f64::from(card_rate.max(1));
    let step = if step.is_finite() && step > 0.0 { step } else { 0.0 };
    let f_eff = step * card_f;
    let r_eff = f_eff.min(card_f);

    let (scale, target_wings) = if step <= 1.0 {
        if r_eff >= 48_000.0 {
            (1.0, MIN_WINGS)
        } else if r_eff >= 44_100.0 {
            (1.0, MID_WINGS)
        } else if r_eff >= 42_000.0 {
            (1.0, LOW_RATE_WINGS)
        } else {
            (LOW_RATE_CUTOFF, LOW_RATE_WINGS)
        }
    } else if card_rate >= 44_100 {
        let scale = (1.0 / step).clamp(1e-6, 1.0);
        let wings = ((3.25 * card_f) / (card_f - 40_000.0)).ceil() as usize;
        (scale, wings.clamp(MIN_WINGS, LOW_RATE_WINGS))
    } else {
        let scale = (LOW_RATE_CUTOFF / step).clamp(1e-6, 1.0);
        (scale, LOW_RATE_WINGS)
    };

    spec_from(scale, target_wings)
}

fn spec_from(scale: f64, target_wings: usize) -> FilterSpec {
    let raw_half_taps = (target_wings as f64 / scale).ceil();
    let half_taps = if raw_half_taps >= MAX_HALF_TAPS as f64 { MAX_HALF_TAPS } else { (raw_half_taps as usize).max(1) };
    // Match the window width to `half_taps` so extreme ratios taper smoothly instead of truncating.
    let wings = (target_wings as f64).min(half_taps as f64 * scale);
    FilterSpec { scale, wings, half_taps }
}

/// Preallocated per-deck scratch buffers for source reads, 2x half-band decimation, and deinterleaved SIMD dot products.
pub struct SincScratch {
    frames: Box<[Frame]>,
    left: Box<[f32]>,
    right: Box<[f32]>,
    even_l: Box<[f32]>,
    even_r: Box<[f32]>,
    odd_l: Box<[f32]>,
    odd_r: Box<[f32]>,
    dec_l: Box<[f32]>,
    dec_r: Box<[f32]>,
}

impl std::fmt::Debug for SincScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SincScratch").field("len", &self.frames.len()).finish()
    }
}

impl SincScratch {
    pub fn new() -> SincScratch {
        let half = SCRATCH_LEN / 2 + 1;
        SincScratch {
            frames: vec![SILENCE; SCRATCH_LEN].into_boxed_slice(),
            left: vec![0.0; SCRATCH_LEN].into_boxed_slice(),
            right: vec![0.0; SCRATCH_LEN].into_boxed_slice(),
            even_l: vec![0.0; half].into_boxed_slice(),
            even_r: vec![0.0; half].into_boxed_slice(),
            odd_l: vec![0.0; half].into_boxed_slice(),
            odd_r: vec![0.0; half].into_boxed_slice(),
            dec_l: vec![0.0; DEC_SCRATCH_LEN].into_boxed_slice(),
            dec_r: vec![0.0; DEC_SCRATCH_LEN].into_boxed_slice(),
        }
    }

    /// Deinterleaves `frames[..2*pairs]` into even (`2*k`) and odd (`2*k+1`) channel arrays for SIMD half-band filtering.
    fn deinterleave_even_odd(&mut self, pairs: usize) {
        if let (Some(src), Some(el), Some(er), Some(ol), Some(or)) = (
            self.frames.get(..pairs * 2),
            self.even_l.get_mut(..pairs),
            self.even_r.get_mut(..pairs),
            self.odd_l.get_mut(..pairs),
            self.odd_r.get_mut(..pairs),
        ) {
            let (chunks, _) = src.as_chunks::<2>();
            for ((((&[[e_l, e_r], [o_l, o_r]], del), der), dol), dor) in
                chunks.iter().zip(el.iter_mut()).zip(er.iter_mut()).zip(ol.iter_mut()).zip(or.iter_mut())
            {
                *del = e_l;
                *der = e_r;
                *dol = o_l;
                *dor = o_r;
            }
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
    fn build(file_rate: u32, card_rate: u32, kaiser_f64: &[f64]) -> Option<PolyBank> {
        let g = gcd(file_rate, card_rate);
        let phases = (card_rate / g) as usize;
        if phases == 0 || phases > MAX_EXACT_PHASES {
            return None;
        }
        let step_num = u64::from(file_rate / g);
        let spec = filter_spec(file_rate, card_rate);
        let taps = 2 * spec.half_taps;
        let stride = taps.next_multiple_of(8);
        let total = phases.checked_mul(stride)?;
        if total > MAX_EXACT_TOTAL_WEIGHTS {
            return None;
        }

        let mut weights = vec![0.0_f32; total];
        let mut raw = vec![0.0_f64; taps];

        // Row `p` and row `phases - p` are exact reversals of each other, so evaluate only half.
        let half_phases = phases / 2;
        for p in 0..=half_phases {
            let frac = p as f64 / phases as f64;
            fill_row(&mut raw, spec, frac, kaiser_f64);
            write_row(&mut weights, p, stride, &raw);
            if p > 0 {
                let mirror = phases - p;
                if mirror > p && mirror < phases {
                    write_row_reversed(&mut weights, mirror, stride, &raw);
                }
            }
        }

        Some(PolyBank {
            file_rate,
            step_num,
            phases,
            half_taps: spec.half_taps,
            stride,
            weights: weights.into_boxed_slice(),
        })
    }

    fn row(&self, phase: usize) -> Option<&[f32]> {
        let start = phase.checked_mul(self.stride)?;
        self.weights.get(start..start + self.stride)
    }
}

/// Interpolated polyphase bank for a fixed `(scale, wings)` kernel across `phases + 1` rows.
struct InterpBank {
    phases: usize,
    half_taps: usize,
    stride: usize,
    weights: Box<[f32]>,
}

impl InterpBank {
    fn new(spec: FilterSpec, phases: usize, kaiser_f64: &[f64]) -> InterpBank {
        let taps = 2 * spec.half_taps;
        let stride = taps.next_multiple_of(8);
        let rows = phases + 1;
        let mut weights = vec![0.0_f32; rows * stride];
        let mut raw = vec![0.0_f64; taps];

        let half_phases = phases / 2;
        for p in 0..=half_phases {
            let frac = p as f64 / phases as f64;
            fill_row(&mut raw, spec, frac, kaiser_f64);
            write_row(&mut weights, p, stride, &raw);
            let mirror = phases - p;
            if mirror > p {
                write_row_reversed(&mut weights, mirror, stride, &raw);
            }
        }

        InterpBank { phases, half_taps: spec.half_taps, stride, weights: weights.into_boxed_slice() }
    }

    fn row(&self, phase: usize) -> Option<&[f32]> {
        let start = phase.checked_mul(self.stride)?;
        self.weights.get(start..start + self.stride)
    }
}

/// Geometric ladder of precomputed downsampling banks for one `card_rate`.
/// Because `phases ~ scale` and `taps ~ 1 / scale`, every bank has constant memory (~50-95 KB) and constant
/// linear-interpolation accuracy (< -104 dB) regardless of downsampling ratio.
struct DownLadder {
    /// Step ratio between adjacent banks (`> 1.0`).
    ratio: f64,
    inv_ln_ratio: f64,
    /// Maximum `step` covered by the last bank (`ratio^(banks.len())`).
    max_step: f64,
    banks: Box<[InterpBank]>,
}

impl DownLadder {
    fn build(card_rate: u32, kaiser_f64: &[f64]) -> DownLadder {
        let (wings, base_cutoff, ratio): (usize, f64, f64) = if card_rate >= 48_000 {
            // At 48 kHz: transition margin is +/-16.7%; 22 wings at beta 9.8 need +/-14.2%, leaving +/-2.5% (ratio 1.05).
            (22usize, 1.0, 1.05)
        } else if card_rate >= 44_100 {
            // At 44.1 kHz: transition margin is +/-9.3%; 39 wings at beta 9.8 need +/-8.0%, leaving +/-1.3% (ratio 1.026).
            (39usize, 1.0, 1.026)
        } else {
            // Below 44.1 kHz: pass 0.90 and stop 1.00; 72 wings leave +/-0.9% (ratio 1.018).
            (72usize, LOW_RATE_CUTOFF, 1.018)
        };

        let mut banks = Vec::new();
        let mut total_weights = 0usize;
        let sqrt_r = ratio.sqrt();
        let mut step_lo = 1.0_f64;

        // Bounded by 256 banks max.
        for _ in 0..256 {
            if step_lo >= DOWN_LADDER_MAX_STEP {
                break;
            }
            // Center of bin `[step_lo, step_lo * ratio]` in log-step space.
            let step_mid = step_lo * sqrt_r;
            let scale = (base_cutoff / step_mid).clamp(1e-4, 1.0);
            let spec = spec_from(scale, wings);
            // Scale phase count with `scale` so linear-interpolation error stays below -100 dB while staying cache-warm.
            let phases = ((160.0 * scale).ceil() as usize).clamp(32, 160);
            let taps = 2 * spec.half_taps;
            let stride = taps.next_multiple_of(8);
            let cost = (phases + 1) * stride;
            if total_weights + cost > MAX_DOWN_TOTAL_WEIGHTS {
                break;
            }
            banks.push(InterpBank::new(spec, phases, kaiser_f64));
            total_weights += cost;
            step_lo *= ratio;
        }

        let max_step = step_lo;
        DownLadder { ratio, inv_ln_ratio: 1.0 / ratio.ln(), max_step, banks: banks.into_boxed_slice() }
    }

    #[inline]
    fn covers(&self, step: f64) -> bool {
        !self.banks.is_empty() && step > 1.0 && step <= self.max_step
    }

    #[inline]
    fn index_of(&self, step: f64) -> Option<usize> {
        if !self.covers(step) {
            return None;
        }
        let idx = (step.ln() * self.inv_ln_ratio).floor().max(0.0) as usize;
        Some(idx.min(self.banks.len() - 1))
    }
}

/// A step near a place where two filters meet: a step on each side of it, and the share of the one above.
#[derive(Debug, Clone, Copy)]
struct Meeting {
    below: f64,
    above: f64,
    share: f32,
}

/// The share of the next filter, from 0 to 1, with `part` from 0 to 1 the way through the blend.
fn meeting_share(part: f64) -> f64 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// Identifies which precomputed bank (or fallback) a read point uses, for fast uniform-bank chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BankChoice {
    UpHigh,
    Up44k,
    Up42k,
    UpLow,
    Down(usize),
    Fallback,
}

/// Precomputed windowed sinc tables for reading between track frames at both fixed and variable speeds.
pub struct SincTable {
    card_rate: u32,
    exact: Box<[PolyBank]>,
    upsample_high: InterpBank,
    upsample_44k: InterpBank,
    upsample_42k: InterpBank,
    upsample_low: InterpBank,
    downsample: DownLadder,
    /// Full 32-element symmetric odd-tap weights `[w15, ..., w0, w0, ..., w15]` for 4-iteration SIMD `dot_stereo_8`.
    hb_full: [f32; 2 * HB_PAIRS],
    /// Fast 16-element symmetric odd-tap weights for early stages of multi-stage decimation (2-iteration SIMD).
    hb_fast: [f32; 2 * HB_FAST_PAIRS],
    sinc_tbl: Box<[(f32, f32)]>,
    kaiser_tbl: Box<[(f32, f32)]>,
}

impl std::fmt::Debug for SincTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SincTable")
            .field("card_rate", &self.card_rate)
            .field("exact_banks", &self.exact.len())
            .field("down_banks", &self.downsample.banks.len())
            .field("down_ratio", &self.downsample.ratio)
            .finish()
    }
}

impl SincTable {
    /// Builds all tables once when the deck is created.
    pub fn new(card_rate: u32) -> SincTable {
        let card_rate = card_rate.max(1);
        let kaiser_f64 = build_kaiser_f64();
        let sinc_tbl = build_sinc_table();
        let kaiser_tbl = build_kaiser_table(&kaiser_f64);

        let upsample_high = InterpBank::new(
            FilterSpec { scale: 1.0, wings: MIN_WINGS as f64, half_taps: MIN_WINGS },
            OVERSAMPLE,
            &kaiser_f64,
        );
        let upsample_44k = InterpBank::new(
            FilterSpec { scale: 1.0, wings: MID_WINGS as f64, half_taps: MID_WINGS },
            OVERSAMPLE,
            &kaiser_f64,
        );
        let upsample_42k = InterpBank::new(
            FilterSpec { scale: 1.0, wings: LOW_RATE_WINGS as f64, half_taps: LOW_RATE_WINGS },
            LOW_UP_PHASES,
            &kaiser_f64,
        );
        let low_spec = filter_spec(32_000, 44_100);
        let upsample_low = InterpBank::new(low_spec, LOW_UP_PHASES, &kaiser_f64);
        let exact = build_exact_banks(card_rate, &kaiser_f64);
        let down_kaiser = build_kaiser_f64_beta(DOWN_KAISER_BETA);
        let downsample = DownLadder::build(card_rate, &down_kaiser);
        let hb_full = build_halfband_full(&kaiser_f64);
        let hb_fast = build_halfband_fast(&kaiser_f64);

        SincTable {
            card_rate,
            exact,
            upsample_high,
            upsample_44k,
            upsample_42k,
            upsample_low,
            downsample,
            hb_full,
            hb_fast,
            sinc_tbl,
            kaiser_tbl,
        }
    }

    /// Rebuilds the card-rate-dependent banks when the sound card changes sample rate.
    pub fn set_rate(&mut self, card_rate: u32) {
        let card_rate = card_rate.max(1);
        if card_rate == self.card_rate {
            return;
        }
        // Release old banks first so peak memory does not hold both sets at once.
        self.exact = Box::new([]);
        self.downsample.banks = Box::new([]);
        self.card_rate = card_rate;
        let kaiser_f64 = build_kaiser_f64();
        self.exact = build_exact_banks(card_rate, &kaiser_f64);
        let down_kaiser = build_kaiser_f64_beta(DOWN_KAISER_BETA);
        self.downsample = DownLadder::build(card_rate, &down_kaiser);
    }

    /// How many track frames after a place are needed at normal speed with a whole-frame start.
    pub fn reach(file_rate: u32, card_rate: u32) -> u64 {
        if file_rate == card_rate { 0 } else { filter_spec(file_rate, card_rate).half_taps as u64 }
    }

    /// How many track frames after a place are needed while the speed goes from the one to the other (rule 24 with
    /// tempo). A slow track needs a longer filter below the file's own rate, and a fast one above it, so the most is
    /// always at one of the two ends.
    pub fn reach_for_speeds(&self, file_rate: u32, card_rate: u32, speeds: [f64; 2], exact_zero: bool) -> u64 {
        if exact_zero {
            return SincTable::reach(file_rate, card_rate);
        }
        let [a, b] = speeds.map(|speed| self.reach_for_speed(file_rate, card_rate, speed));
        a.max(b)
    }

    fn reach_for_speed(&self, file_rate: u32, card_rate: u32, abs_speed: f64) -> u64 {
        let step = abs_speed.abs() * f64::from(file_rate) / f64::from(card_rate.max(1));
        match self.meeting(card_rate, step) {
            Some(m) => self.reach_for_step(card_rate, m.below).max(self.reach_for_step(card_rate, m.above)),
            None => self.reach_for_step(card_rate, step),
        }
    }

    fn reach_for_step(&self, card_rate: u32, step: f64) -> u64 {
        if self.use_halfband(card_rate, step) {
            let dec_ht = self.half_taps_for_step(card_rate, step * 0.5);
            return (dec_ht * 2 + HB_HALF + 2) as u64;
        }
        self.half_taps_for_step(card_rate, step) as u64
    }

    #[inline]
    fn use_halfband(&self, card_rate: u32, step: f64) -> bool {
        card_rate == self.card_rate
            && card_rate >= 44_100
            && step.is_finite()
            && step >= HB_MIN_STEP
            && step * f64::from(card_rate) >= HB_MIN_FEFF
            && self.downsample.covers(step * 0.5)
    }

    /// Number of cascaded 2x half-band stages (`0..=HB_STAGES`) so high-speed scratching (up to 16x on 192 kHz)
    /// always lands in a precomputed SIMD `DownLadder` bank with > 98 dB alias rejection.
    #[inline]
    fn hb_stages(&self, card_rate: u32, step: f64) -> u32 {
        if card_rate != self.card_rate
            || card_rate < 44_100
            || !step.is_finite()
            || step < HB_MIN_STEP
            || step * f64::from(card_rate) < HB_MIN_FEFF
        {
            return 0;
        }
        // As few as possible: `use_halfband` takes one stage too wherever one is enough. So a point gets the same filter
        // alone and next to others, and the sound doesn't depend on the size of a block.
        let mut half = step * 0.5;
        for stages in 1..=HB_STAGES {
            if self.downsample.covers(half) {
                return stages;
            }
            half *= 0.5;
        }
        0
    }

    #[inline]
    fn choose_bank(&self, card_rate: u32, step: f64) -> BankChoice {
        let step = if step.is_finite() && step >= 0.0 { step } else { 0.0 };
        if step <= 1.0 {
            let f_eff = step * f64::from(card_rate);
            if f_eff >= 48_000.0 && card_rate >= 48_000 {
                BankChoice::UpHigh
            } else if f_eff >= 44_100.0 && card_rate >= 44_100 {
                BankChoice::Up44k
            } else if f_eff >= 42_000.0 && card_rate >= 42_000 {
                BankChoice::Up42k
            } else {
                BankChoice::UpLow
            }
        } else if card_rate == self.card_rate
            && let Some(idx) = self.downsample.index_of(step)
        {
            BankChoice::Down(idx)
        } else {
            BankChoice::Fallback
        }
    }

    #[inline]
    fn bank_for_choice(&self, choice: BankChoice) -> Option<&InterpBank> {
        match choice {
            BankChoice::UpHigh => Some(&self.upsample_high),
            BankChoice::Up44k => Some(&self.upsample_44k),
            BankChoice::Up42k => Some(&self.upsample_42k),
            BankChoice::UpLow => Some(&self.upsample_low),
            BankChoice::Down(idx) => self.downsample.banks.get(idx),
            BankChoice::Fallback => None,
        }
    }

    /// Whether two filters fade into each other at this step. Normal speed is never inside such a range, so it costs one
    /// filter: the range lies above it at that place, and below all others.
    fn meeting(&self, card_rate: u32, step: f64) -> Option<Meeting> {
        if card_rate != self.card_rate || !step.is_finite() || step <= 0.0 || step == 1.0 {
            return None;
        }
        let below = |place: f64| {
            let share = meeting_share((step / place - 1.0 + MEET) / MEET) as f32;
            let near = step < place && step > place * (1.0 - MEET);
            near.then_some(Meeting { below: place * (1.0 - PAST), above: place * (1.0 + PAST), share })
        };
        let card = f64::from(card_rate);
        if step < 1.0 {
            let places = [42_000.0, 44_100.0, 48_000.0].into_iter().filter(|rate| *rate <= card);
            return places.map(|rate| rate / card).find_map(below).map(|m| Meeting { above: m.above.min(1.0), ..m });
        }
        if step < 1.0 + MEET {
            return Some(Meeting { below: 1.0, above: 1.0 + PAST, share: meeting_share((step - 1.0) / MEET) as f32 });
        }
        let halfband = self.use_halfband(card_rate, step);
        if !halfband
            && card_rate >= 44_100
            && let Some(m) = below(HB_MIN_STEP.max(HB_MIN_FEFF / card))
        {
            return Some(m);
        }
        let unit = if halfband { 2.0 } else { 1.0 };
        let next = self.downsample.index_of(step / unit)? + 1;
        self.downsample.banks.get(next)?;
        below(unit * self.downsample.ratio.powi(i32::try_from(next).ok()?))
    }

    #[inline]
    fn half_taps_for_step(&self, card_rate: u32, step: f64) -> usize {
        match self.choose_bank(card_rate, step) {
            BankChoice::Fallback => variable_filter_spec(card_rate, step).half_taps,
            choice => self.bank_for_choice(choice).map_or(LOW_RATE_WINGS, |b| b.half_taps),
        }
    }

    /// Reads a sound that falls after a hand moved it. It can be as fast as a hand, and gets the same filters.
    #[allow(clippy::too_many_arguments)]
    pub fn read_fall(
        &self,
        track: &Track,
        line: &Line,
        behind: i64,
        frame0: u64,
        start_frames: u64,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let file_rate = track.rate();
        let ratio = f64::from(file_rate) / f64::from(card_rate.max(1));
        let mut points = [ReadPoint { pos: 0.0, step: 0.0 }; SUB_BLOCK];
        for (part, dst) in out.chunks_mut(SUB_BLOCK).enumerate() {
            let first = frame0.saturating_add((part * SUB_BLOCK) as u64);
            for (n, point) in (first..).zip(points.iter_mut().take(dst.len())) {
                point.pos = line.pos_minus(behind, n, start_frames, file_rate, card_rate);
                point.step = line.speed_at(n).abs().min(HAND_FILTER) * ratio;
            }
            self.read_hand(track, points.get(..dst.len()).unwrap_or(&[]), card_rate, dst, scratch);
        }
    }

    /// Reads points under a hand. Its speed is never the same number twice, and it can stay for long where two filters
    /// meet. There, one filter after the other at random would make false notes, and going over at once would click. So
    /// they blend over a small part of the speed, and the share of each depends on nothing but the speed.
    pub fn read_hand(
        &self,
        track: &Track,
        points: &[ReadPoint],
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        const NONE: ReadPoint = ReadPoint { pos: 0.0, step: 0.0 };
        // Between these steps, one filter does it alone.
        let mut alone = 0.0..0.0;
        for (points, out) in points.chunks(SUB_BLOCK).zip(out.chunks_mut(SUB_BLOCK)) {
            // First all points with their main filter, and then the ones that need a second filter too.
            let mut all = [NONE; 2 * SUB_BLOCK];
            let mut shares = [0.0_f32; SUB_BLOCK];
            let (main, second) = all.split_at_mut(points.len());
            let mut blends = 0;
            for ((point, main), share) in points.iter().zip(main).zip(&mut shares) {
                *main = *point;
                if alone.contains(&point.step) {
                    continue;
                }
                let beside;
                (beside, alone) = self.filter_beside(card_rate, point.step);
                let Some((step, part)) = beside else {
                    continue;
                };
                if part > 1.0 - FILTER_LEAST {
                    main.step = step;
                } else if part > FILTER_LEAST
                    && let Some(second) = second.get_mut(blends)
                {
                    *second = ReadPoint { step, ..*point };
                    *share = part as f32;
                    blends += 1;
                }
            }
            let (main, second) = all.split_at(points.len());
            if blends == 0 {
                self.read_points_mixed(track, main, card_rate, out, scratch);
                continue;
            }
            let mut sound = [SILENCE; 2 * SUB_BLOCK];
            // Both filters mostly need the same half-band stages, so these are calculated once for all.
            let stages = main.first().map_or(0, |point| self.hb_stages(card_rate, point.step));
            let both = all.get(..points.len() + blends).unwrap_or(&[]);
            if stages > 0 && both.iter().all(|point| self.hb_stages(card_rate, point.step) == stages) {
                self.read_points_halfband_multi(track, stages, both, card_rate, &mut sound, scratch);
            } else {
                let (first, rest) = sound.split_at_mut(points.len());
                self.read_points_mixed(track, main, card_rate, first, scratch);
                self.read_points_mixed(track, second.get(..blends).unwrap_or(&[]), card_rate, rest, scratch);
            }
            let (first, rest) = sound.split_at(points.len());
            let mut rest = rest.iter();
            for ((out, main), share) in out.iter_mut().zip(first).zip(&shares) {
                *out = *main;
                if *share > 0.0
                    && let Some(beside) = rest.next()
                {
                    out[0] += (beside[0] - main[0]) * share;
                    out[1] += (beside[1] - main[1]) * share;
                }
            }
        }
    }

    /// The filter on the other side of the nearest place where two filters meet, as a step that chooses it, and its share
    /// from 0 to 1. `None` where one filter does it alone. With it comes the range of steps around `step` where one does.
    ///
    /// The places and the shares are those of `meeting`, so a deck sounds the same with a hand at its speed and without.
    /// A hand is faster too, and there `meeting` has no places.
    #[inline]
    fn filter_beside(&self, card_rate: u32, step: f64) -> (Option<(f64, f64)>, Range<f64>) {
        let card = f64::from(card_rate);
        if !step.is_finite() || card_rate != self.card_rate {
            return (None, 0.0..f64::INFINITY);
        }
        // `begins` is where the filter of this step begins, and `ends` where the next one does.
        let (begins, ends) = if step < 1.0 {
            let places = [42_000.0, 44_100.0, 48_000.0].map(|hz| hz / card);
            let begins = places.into_iter().filter(|place| *place <= step).fold(0.0, f64::max);
            let Some(ends) = places.into_iter().find(|place| *place > step && *place <= 1.0) else {
                return (None, begins..1.0);
            };
            (begins, ends)
        } else if step < 1.0 + MEET {
            let share = 1.0 - meeting_share((step - 1.0) / MEET);
            return ((step > 1.0).then_some((1.0, share)), 0.0..0.0);
        } else {
            let stages = self.hb_stages(card_rate, step);
            let whole = f64::from(1u32 << stages);
            let ladder = &self.downsample;
            let Some(index) = ladder.index_of(step / whole) else {
                return (None, 0.0..0.0);
            };
            let first_stage = if card_rate >= 44_100 { HB_MIN_STEP.max(HB_MIN_FEFF / card) } else { f64::INFINITY };
            // The steps that this many stages are for.
            let (from, to) = match stages {
                0 => (1.0 + MEET, first_stage),
                1 => (first_stage, whole * ladder.max_step),
                HB_STAGES => (0.5 * whole * ladder.max_step, f64::INFINITY),
                _ => (0.5 * whole * ladder.max_step, whole * ladder.max_step),
            };
            let place = |index: usize| ladder.ratio.powi(i32::try_from(index).unwrap_or(0)) * whole;
            let next = if index + 1 < ladder.banks.len() { place(index + 1) } else { f64::INFINITY };
            (place(index).max(from), next.min(to))
        };
        let blend = (MEET * ends).min(ends - begins);
        if step >= ends - blend {
            let after = if step < 1.0 { (ends * (1.0 + PAST)).min(1.0) } else { ends * (1.0 + PAST) };
            return (Some((after, meeting_share((step - (ends - blend)) / blend))), 0.0..0.0);
        }
        (None, begins..ends - blend)
    }

    /// Reads `out.len()` frames along `line` shifted back by `behind` whole track frames, starting at output frame `frame0`.
    /// When `line.exact_zero`, uses the exact 0%-tempo path so output is bit-for-bit identical to step 1 and 2.
    #[allow(clippy::too_many_arguments)]
    pub fn read_line(
        &self,
        track: &Track,
        line: &Line,
        behind: i64,
        frame0: u64,
        start_frames: u64,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        if out.is_empty() {
            return;
        }
        if line.exact_zero {
            let k0 = frame0.saturating_sub(line.start_at);
            self.read_span(track, line.start_pos, behind, k0, start_frames, card_rate, out, scratch);
            return;
        }
        // During a nudge each frame comes alone, and to clear room for a whole block costs more than its one point.
        let none = ReadPoint { pos: 0.0, step: 0.0 };
        if let [_] = out {
            self.read_moved(track, line, behind, frame0, start_frames, card_rate, out, &mut [none], scratch);
        } else {
            self.read_moved(track, line, behind, frame0, start_frames, card_rate, out, &mut [none; SUB_BLOCK], scratch);
        }
    }

    /// `read_line` for a line that isn't at normal speed from a whole frame on. `points` is room for as many points as are
    /// read together.
    #[allow(clippy::too_many_arguments)]
    fn read_moved(
        &self,
        track: &Track,
        line: &Line,
        behind: i64,
        frame0: u64,
        start_frames: u64,
        card_rate: u32,
        out: &mut [Frame],
        points: &mut [ReadPoint],
        scratch: &mut SincScratch,
    ) {
        let file_rate = track.rate();
        let rate_ratio = f64::from(file_rate) / f64::from(card_rate.max(1));
        let mut done = 0usize;
        // Fast path when no speed ramp is active across this span: anchor at `ramp_end` or `anchor_frame`
        // (never at the block boundary `f0`), so every frame's `pos` is bit-for-bit independent of block size
        // while avoiding per-frame double-double divisions.
        let ramp_end = match line.ramp {
            Some(r) if r.len > 0 => line.anchor_frame.saturating_add(r.len),
            _ => line.anchor_frame,
        };
        let ratio_dd = crate::place::ExactPos::ratio(file_rate, card_rate);
        let behind_dd = crate::place::ExactPos::from_f64(behind as f64);
        // Bounded by `out.len()` because `chunk >= 1`.
        while done < out.len() && !points.is_empty() {
            let f0 = frame0.saturating_add(done as u64);
            // Each piece of the line has its own formula, so a chunk never crosses from one into the next. If it did, the
            // last digit would depend on the blocks.
            let piece_end = if f0 < line.anchor_frame {
                line.anchor_frame
            } else if f0 < ramp_end {
                ramp_end
            } else {
                u64::MAX
            };
            let until_piece_end = usize::try_from(piece_end - f0).unwrap_or(usize::MAX).max(1);
            let chunk = (out.len() - done).min(points.len()).min(until_piece_end);
            if let (Some(pts), Some(dst)) = (points.get_mut(..chunk), out.get_mut(done..done + chunk)) {
                if f0 >= ramp_end {
                    let speed = line.target_speed();
                    let base = line.pos_exact_at(ramp_end, file_rate, card_rate).sub(behind_dd);
                    let step_dd = crate::place::ExactPos::from_f64(speed).mul(ratio_dd);
                    let abs_step = (speed * rate_ratio).abs();
                    for (i, pt) in pts.iter_mut().enumerate() {
                        let k = f0.saturating_add(i as u64) - ramp_end;
                        pt.pos = base.add(step_dd.mul(crate::place::ExactPos::from_f64(k as f64))).to_f64();
                        pt.step = abs_step;
                    }
                } else if f0 < line.anchor_frame {
                    let speed = line.speed_at(f0);
                    let base = line.pos_exact_at(line.anchor_frame, file_rate, card_rate).sub(behind_dd);
                    let step_dd = crate::place::ExactPos::from_f64(speed).mul(ratio_dd);
                    let abs_step = (speed * rate_ratio).abs();
                    for (i, pt) in pts.iter_mut().enumerate() {
                        let before = line.anchor_frame - f0.saturating_add(i as u64);
                        pt.pos = base.sub(step_dd.mul(crate::place::ExactPos::from_f64(before as f64))).to_f64();
                        pt.step = abs_step;
                    }
                } else {
                    for (i, pt) in pts.iter_mut().enumerate() {
                        let n = f0.saturating_add(i as u64);
                        pt.pos = line.pos_minus(behind, n, start_frames, file_rate, card_rate);
                        pt.step = line.speed_at(n).abs() * rate_ratio;
                    }
                }
                self.read_points(track, pts, card_rate, dst, scratch);
            }
            done += chunk;
        }
    }

    /// General variable-speed reader: renders each output frame from its `(pos, step)` pair.
    /// Works for forward, backward, stopped (`step == 0`), ramping, and up to 8x+ scratching trajectories.
    pub fn read_points(
        &self,
        track: &Track,
        points: &[ReadPoint],
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let count = points.len().min(out.len());
        if count == 0 {
            return;
        }
        let mut done = 0usize;
        // Bounded by `count` because `chunk >= 1`.
        while done < count {
            let max_chunk = (count - done).min(SUB_BLOCK);
            let Some(rest) = points.get(done..done + max_chunk) else {
                break;
            };
            let (chunk, meeting) = self.same_way(rest, card_rate);
            if let (Some(pts), Some(dst)) = (rest.get(..chunk), out.get_mut(done..done + chunk)) {
                match meeting {
                    Some(m) => self.read_points_meeting(track, pts, card_rate, m, dst, scratch),
                    None => self.read_points_chunk(track, pts, card_rate, dst, scratch),
                }
            }
            done += chunk;
        }
    }

    /// How many of the first points are read in the same way, and whether two filters meet there. The step of a point
    /// alone decides it, never its neighbours: they depend on how the output is cut into blocks.
    fn same_way(&self, pts: &[ReadPoint], card_rate: u32) -> (usize, Option<Meeting>) {
        let way = |step: f64| (self.use_halfband(card_rate, step), self.meeting(card_rate, step));
        let mut step = pts.first().map_or(0.0, |pt| pt.step);
        let (halfband, meeting) = way(step);
        let place = meeting.map(|m| m.above);
        let other = pts.iter().position(|pt| {
            // At a steady tempo all steps are the same, and there is nothing to calculate.
            if pt.step.to_bits() == step.to_bits() {
                return false;
            }
            step = pt.step;
            let (next_halfband, next) = way(step);
            next_halfband != halfband || next.map(|m| m.above) != place
        });
        (other.unwrap_or(pts.len()).max(1), meeting)
    }

    /// Reads points between two filters with both of them, and mixes the two.
    fn read_points_meeting(
        &self,
        track: &Track,
        pts: &[ReadPoint],
        card_rate: u32,
        meeting: Meeting,
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let mut points = [ReadPoint { pos: 0.0, step: 0.0 }; SUB_BLOCK];
        let mut above = [SILENCE; SUB_BLOCK];
        let (Some(points), Some(above)) = (points.get_mut(..pts.len()), above.get_mut(..pts.len())) else {
            return;
        };
        for (point, pt) in points.iter_mut().zip(pts) {
            *point = ReadPoint { pos: pt.pos, step: meeting.below };
        }
        self.read_points_chunk(track, points, card_rate, dst, scratch);
        points.iter_mut().for_each(|point| point.step = meeting.above);
        self.read_points_chunk(track, points, card_rate, above, scratch);
        let mut step = f64::NAN;
        let mut share = 0.0;
        for ((out, above), pt) in dst.iter_mut().zip(above.iter()).zip(pts) {
            if pt.step.to_bits() != step.to_bits() {
                step = pt.step;
                share = self.meeting(card_rate, step).map_or(meeting.share, |m| m.share);
            }
            out[0] += (above[0] - out[0]) * share;
            out[1] += (above[1] - out[1]) * share;
        }
    }

    /// Reads points that `same_way` puts together.
    fn read_points_chunk(
        &self,
        track: &Track,
        pts: &[ReadPoint],
        card_rate: u32,
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        // Fast 2x half-band pre-decimation for high-rate downsampling steps (e.g. 96 kHz -> 44.1 kHz at +16%), halving
        // filter length and keeping banks in L1/L2 cache.
        let halfband = pts.first().is_some_and(|pt| self.use_halfband(card_rate, pt.step));
        if halfband && self.read_points_halfband_2x(track, pts, dst, scratch) {
            return;
        }
        self.read_points_mixed(track, pts, card_rate, dst, scratch);
    }

    /// Reads any points, each with the filter of its own step alone.
    fn read_points_mixed(
        &self,
        track: &Track,
        pts: &[ReadPoint],
        card_rate: u32,
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        // Variable-speed high-step chunks (e.g. scratching at 2x to 8x): split into runs by cascaded half-band stage.
        if pts.iter().any(|pt| self.hb_stages(card_rate, pt.step) > 0) {
            let mut pos = 0usize;
            let total = pts.len().min(dst.len());
            // Bounded by `total` because each run consumes at least 1 point.
            for _ in 0..total {
                if pos >= total {
                    break;
                }
                let Some(first) = pts.get(pos) else {
                    break;
                };
                let stages = self.hb_stages(card_rate, first.step);
                let mut end = pos + 1;
                while end < total {
                    if pts.get(end).is_some_and(|p| self.hb_stages(card_rate, p.step) == stages) {
                        end += 1;
                    } else {
                        break;
                    }
                }
                if let (Some(run_pts), Some(run_dst)) = (pts.get(pos..end), dst.get_mut(pos..end)) {
                    if stages == 0 {
                        self.read_points_direct(track, run_pts, card_rate, run_dst, scratch);
                    } else {
                        self.read_points_halfband_multi(track, stages, run_pts, card_rate, run_dst, scratch);
                    }
                }
                pos = end;
            }
            return;
        }

        self.read_points_direct(track, pts, card_rate, dst, scratch);
    }

    fn read_points_direct(
        &self,
        track: &Track,
        pts: &[ReadPoint],
        card_rate: u32,
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let mut any_valid = false;
        let mut min_center = i64::MAX;
        let mut max_center = i64::MIN;
        let mut max_half_taps = 1usize;
        let mut max_stride = 8usize;
        let mut first_choice: Option<BankChoice> = None;
        let mut uniform_bank = true;

        let mut prev_step = None;
        let mut max_bound = 0.0;

        for pt in pts {
            // At a steady tempo all steps are the same, and there is nothing to choose.
            if prev_step != Some(pt.step.to_bits()) {
                prev_step = Some(pt.step.to_bits());
                let c = self.choose_bank(card_rate, pt.step);
                let (h, s) = match self.bank_for_choice(c) {
                    Some(b) => (b.half_taps, b.stride),
                    None => {
                        let h = variable_filter_spec(card_rate, pt.step).half_taps;
                        (h, (2 * h).next_multiple_of(8))
                    }
                };
                uniform_bank &= *first_choice.get_or_insert(c) == c;
                max_half_taps = max_half_taps.max(h);
                max_stride = max_stride.max(s);
                max_bound = MAX_FRAMES as f64 + h as f64 + 2.0;
            }
            if pt.pos >= 0.0 && pt.pos <= max_bound {
                let c = pt.pos as i64;
                min_center = min_center.min(c);
                max_center = max_center.max(c);
                any_valid = true;
            }
        }

        if !any_valid {
            dst.fill(SILENCE);
            return;
        }

        let src_first = min_center.saturating_sub(max_half_taps as i64 - 1);
        let span_end = max_center.saturating_sub(max_half_taps as i64 - 1).saturating_add(max_stride as i64);
        let span = usize::try_from(span_end.saturating_sub(src_first)).unwrap_or(usize::MAX);

        if span <= scratch.frames.len() {
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
            }
            if uniform_bank
                && let Some(choice) = first_choice
                && let Some(bank) = self.bank_for_choice(choice)
            {
                scratch.deinterleave(span);
                render_uniform_bank(bank, src_first, pts, dst, scratch);
                return;
            }
            // Mixed banks or fallback: deinterleave once if any point uses a SIMD bank.
            let uses_simd = pts.iter().any(|pt| !matches!(self.choose_bank(card_rate, pt.step), BankChoice::Fallback));
            if uses_simd {
                scratch.deinterleave(span);
            }
            let raw_buf = scratch.frames.get(..span).unwrap_or(&[]);
            for (pt, slot) in pts.iter().zip(dst.iter_mut()) {
                *slot = self.eval_point_in_buf(pt, card_rate, src_first, raw_buf, &scratch.left, &scratch.right);
            }
            return;
        }

        // Span exceeds scratch (e.g. huge jump or extreme downsampling): process one frame at a time.
        for (pt, slot) in pts.iter().zip(dst.iter_mut()) {
            *slot = self.eval_point_single(track, pt, card_rate, scratch);
        }
    }

    /// Multi-stage cascaded 2x half-band pre-decimation for variable-speed runs, keeping every
    /// decimation pass inside existing `SincScratch` buffers with zero extra memory.
    fn read_points_halfband_multi(
        &self,
        track: &Track,
        stages: u32,
        pts: &[ReadPoint],
        card_rate: u32,
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let total = pts.len().min(dst.len());
        let mut done = 0usize;
        // Bounded by `total` because each iteration advances by at least 1 frame.
        for _ in 0..total {
            if done >= total {
                break;
            }
            let rem = total - done;
            let mut try_len = rem;
            let mut rendered = false;
            // At most 9 halvings bring any chunk `<= 256` down to 1.
            for _ in 0..10 {
                if let (Some(sub_pts), Some(sub_dst)) =
                    (pts.get(done..done + try_len), dst.get_mut(done..done + try_len))
                    && self.try_halfband_multi_chunk(track, stages, sub_pts, sub_dst, scratch)
                {
                    done += try_len;
                    rendered = true;
                    break;
                }
                if try_len <= 1 {
                    break;
                }
                try_len /= 2;
            }
            if !rendered {
                if let (Some(pt), Some(slot)) = (pts.get(done), dst.get_mut(done)) {
                    *slot = self.eval_point_single(track, pt, card_rate, scratch);
                }
                done += 1;
            }
        }
    }

    fn try_halfband_multi_chunk(
        &self,
        track: &Track,
        stages: u32,
        pts: &[ReadPoint],
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) -> bool {
        let k = stages.clamp(1, HB_STAGES) as usize;
        let scale = 1i64 << k;
        let inv_scale = 1.0 / (scale as f64);

        let mut max_ht = 1usize;
        let mut max_stride = 8usize;
        let mut any_valid = false;
        let mut min_dec_c = i64::MAX;
        let mut max_dec_c = i64::MIN;
        let mut prev_step_bits = u64::MAX;
        let mut prev_idx = 0usize;

        for pt in pts {
            let bits = pt.step.to_bits();
            let idx = if bits == prev_step_bits {
                prev_idx
            } else {
                let Some(i) = self.downsample.index_of(pt.step * inv_scale) else {
                    return false;
                };
                prev_step_bits = bits;
                prev_idx = i;
                i
            };
            let Some(bank) = self.downsample.banks.get(idx) else {
                return false;
            };
            max_ht = max_ht.max(bank.half_taps);
            max_stride = max_stride.max(bank.stride);
            let max_bound = MAX_FRAMES as f64 + ((bank.half_taps << k) + (HB_HALF << k)) as f64 + 2.0;
            if pt.pos.is_finite() && pt.pos >= 0.0 && pt.pos <= max_bound {
                let c = (pt.pos * inv_scale).floor() as i64;
                min_dec_c = min_dec_c.min(c);
                max_dec_c = max_dec_c.max(c);
                any_valid = true;
            }
        }
        if !any_valid {
            dst.fill(SILENCE);
            return true;
        }

        // Compute `(first, span)` backwards from level `k` down to level `0`.
        // Stage `k` (final decimation) uses 63-tap `hb_full`; earlier stages `1..k` use 31-tap `hb_fast`.
        let mut first = [0i64; HB_STAGES as usize + 1];
        let mut span = [0usize; HB_STAGES as usize + 1];
        let dec_first = min_dec_c.saturating_sub(max_ht as i64 - 1);
        let dec_end = max_dec_c.saturating_sub(max_ht as i64 - 1).saturating_add(max_stride as i64);
        let Ok(dec_span) = usize::try_from(dec_end.saturating_sub(dec_first)) else {
            return false;
        };
        if dec_span == 0 {
            return false;
        }
        if let (Some(f_slot), Some(s_slot)) = (first.get_mut(k), span.get_mut(k)) {
            *f_slot = dec_first;
            *s_slot = dec_span;
        }
        for s in (1..=k).rev() {
            let cur_span = span.get(s).copied().unwrap_or(0);
            let cur_first = first.get(s).copied().unwrap_or(0);
            let (hb_pairs, hb_half) = if s == k { (HB_PAIRS, HB_HALF) } else { (HB_FAST_PAIRS, HB_FAST_HALF) };
            let pairs = cur_span.saturating_add(2 * hb_pairs);
            let prev_span = pairs.saturating_mul(2);
            if pairs > scratch.even_l.len() {
                return false;
            }
            if s == 1 && prev_span > scratch.frames.len() {
                return false;
            }
            if s > 1 {
                let buf_cap = if s % 2 == 0 { scratch.dec_l.len() } else { scratch.left.len() };
                if prev_span > buf_cap {
                    return false;
                }
            }
            if let (Some(f_slot), Some(s_slot)) = (first.get_mut(s - 1), span.get_mut(s - 1)) {
                *f_slot = cur_first.saturating_mul(2).saturating_sub(hb_half as i64);
                *s_slot = prev_span;
            }
        }
        let dst_cap = if k % 2 == 1 { scratch.dec_l.len() } else { scratch.left.len() };
        if span.get(k).copied().unwrap_or(0) > dst_cap {
            return false;
        }

        // Stage 1: read from track -> even/odd -> `dec_l`/`dec_r`.
        let first0 = first.first().copied().unwrap_or(0);
        let span0 = span.first().copied().unwrap_or(0);
        let span1 = span.get(1).copied().unwrap_or(0);
        if let Some(buf) = scratch.frames.get_mut(..span0) {
            let _ = track.read(first0, buf);
        }
        scratch.deinterleave_even_odd(span0 / 2);
        let w1: &[f32] = if k == 1 { &self.hb_full } else { &self.hb_fast };
        halfband_run_slice(
            w1,
            &scratch.even_l,
            &scratch.even_r,
            &scratch.odd_l,
            &scratch.odd_r,
            &mut scratch.dec_l,
            &mut scratch.dec_r,
            span1,
        );

        // Stages 2..=k: ping-pong between `(dec_l, dec_r)` and `(left, right)`.
        for s in 2..=k {
            let pairs = span.get(s - 1).copied().unwrap_or(0) / 2;
            let out_len = span.get(s).copied().unwrap_or(0);
            let w: &[f32] = if s == k { &self.hb_full } else { &self.hb_fast };
            if s % 2 == 0 {
                split_planar_even_odd(
                    &scratch.dec_l,
                    &scratch.dec_r,
                    pairs,
                    &mut scratch.even_l,
                    &mut scratch.even_r,
                    &mut scratch.odd_l,
                    &mut scratch.odd_r,
                );
                halfband_run_slice(
                    w,
                    &scratch.even_l,
                    &scratch.even_r,
                    &scratch.odd_l,
                    &scratch.odd_r,
                    &mut scratch.left,
                    &mut scratch.right,
                    out_len,
                );
            } else {
                split_planar_even_odd(
                    &scratch.left,
                    &scratch.right,
                    pairs,
                    &mut scratch.even_l,
                    &mut scratch.even_r,
                    &mut scratch.odd_l,
                    &mut scratch.odd_r,
                );
                halfband_run_slice(
                    w,
                    &scratch.even_l,
                    &scratch.even_r,
                    &scratch.odd_l,
                    &scratch.odd_r,
                    &mut scratch.dec_l,
                    &mut scratch.dec_r,
                    out_len,
                );
            }
        }

        let (src_l, src_r): (&[f32], &[f32]) =
            if k % 2 == 1 { (&scratch.dec_l, &scratch.dec_r) } else { (&scratch.left, &scratch.right) };
        let mut prev_bits = u64::MAX;
        let mut cached_idx = 0usize;
        for (pt, slot) in pts.iter().zip(dst.iter_mut()) {
            let bits = pt.step.to_bits();
            let idx = if bits == prev_bits {
                cached_idx
            } else {
                let Some(i) = self.downsample.index_of(pt.step * inv_scale) else {
                    *slot = SILENCE;
                    continue;
                };
                prev_bits = bits;
                cached_idx = i;
                i
            };
            let Some(bank) = self.downsample.banks.get(idx) else {
                *slot = SILENCE;
                continue;
            };
            let max_bound = MAX_FRAMES as f64 + ((bank.half_taps << k) + (HB_HALF << k)) as f64 + 2.0;
            if !pt.pos.is_finite() || pt.pos < 0.0 || pt.pos > max_bound {
                *slot = SILENCE;
                continue;
            }
            let pos_d = pt.pos * inv_scale;
            let center = pos_d.floor();
            let frac = pos_d - center;
            let tap_first = (center as i64).saturating_sub(bank.half_taps as i64 - 1);
            let scaled = frac * bank.phases as f64;
            let p = (scaled.floor() as usize).min(bank.phases.saturating_sub(1));
            let alpha = (scaled - p as f64) as f32;
            *slot = if let Ok(off) = usize::try_from(tap_first.saturating_sub(dec_first))
                && let (Some(l), Some(r), Some(wa), Some(wb)) =
                    (src_l.get(off..off + bank.stride), src_r.get(off..off + bank.stride), bank.row(p), bank.row(p + 1))
            {
                dot_stereo_interp_8(l, r, wa, wb, alpha)
            } else {
                SILENCE
            };
        }
        true
    }

    /// Pre-decimates the chunk's source span by 2x with the 63-tap symmetric half-band filter, then resamples each point
    /// with the bank for half its step. Returns `false` if the span exceeds scratch, which only a jump inside the chunk
    /// can cause.
    fn read_points_halfband_2x(
        &self,
        track: &Track,
        pts: &[ReadPoint],
        dst: &mut [Frame],
        scratch: &mut SincScratch,
    ) -> bool {
        let bank_for = |step: f64| self.downsample.index_of(step * 0.5).and_then(|idx| self.downsample.banks.get(idx));
        let bound = |bank: &InterpBank| MAX_FRAMES as f64 + (bank.half_taps * 2 + HB_HALF) as f64 + 2.0;
        let Some(first_pt) = pts.first() else {
            return true;
        };
        let Some(first_bank) = bank_for(first_pt.step) else {
            return false;
        };

        let mut any_valid = false;
        let mut min_dec_c = i64::MAX;
        let mut max_dec_c = i64::MIN;
        let (mut half_taps, mut stride) = (first_bank.half_taps, first_bank.stride);
        let (mut step, mut bank) = (first_pt.step, first_bank);
        for pt in pts {
            if pt.step.to_bits() != step.to_bits() {
                let Some(next) = bank_for(pt.step) else {
                    return false;
                };
                (step, bank) = (pt.step, next);
                half_taps = half_taps.max(bank.half_taps);
                stride = stride.max(bank.stride);
            }
            let max_bound = bound(bank);
            if pt.pos.is_finite() && pt.pos >= 0.0 && pt.pos <= max_bound {
                let c = (pt.pos * 0.5).floor() as i64;
                min_dec_c = min_dec_c.min(c);
                max_dec_c = max_dec_c.max(c);
                any_valid = true;
            }
        }
        if !any_valid {
            dst.fill(SILENCE);
            return true;
        }

        let dec_first = min_dec_c.saturating_sub(half_taps as i64 - 1);
        let dec_end = max_dec_c.saturating_sub(half_taps as i64 - 1).saturating_add(stride as i64);
        let Ok(dec_span) = usize::try_from(dec_end.saturating_sub(dec_first)) else {
            return false;
        };
        if dec_span == 0 || dec_span > scratch.dec_l.len() {
            return false;
        }

        let src_first = dec_first.saturating_mul(2).saturating_sub(HB_HALF as i64);
        let pairs = dec_span.saturating_add(2 * HB_PAIRS);
        let src_span = pairs.saturating_mul(2);
        if src_span > scratch.frames.len() || pairs > scratch.even_l.len() {
            return false;
        }

        if let Some(buf) = scratch.frames.get_mut(..src_span) {
            let _ = track.read(src_first, buf);
        }
        scratch.deinterleave_even_odd(pairs);

        // `odd[j + HB_PAIRS - 1]` is the center sample (`2 * j + HB_HALF`) and `even[j..j + 32]` are all 32 odd-offset
        // neighbors in contiguous order, so each decimated sample is one 4-iteration SIMD `dot_stereo_8`.
        const HB_TAPS: usize = 2 * HB_PAIRS;
        let center_bias = HB_PAIRS - 1;
        let w = &self.hb_full;
        if let (Some(el), Some(er), Some(ol), Some(or), Some(dst_l), Some(dst_r)) = (
            scratch.even_l.get(..pairs),
            scratch.even_r.get(..pairs),
            scratch.odd_l.get(center_bias..center_bias + dec_span),
            scratch.odd_r.get(center_bias..center_bias + dec_span),
            scratch.dec_l.get_mut(..dec_span),
            scratch.dec_r.get_mut(..dec_span),
        ) {
            for ((((j, dl), dr), &cl), &cr) in
                dst_l.iter_mut().enumerate().zip(dst_r.iter_mut()).zip(ol.iter()).zip(or.iter())
            {
                if let (Some(wl), Some(wr)) = (el.get(j..j + HB_TAPS), er.get(j..j + HB_TAPS)) {
                    let [fl, fr] = dot_stereo_8(wl, wr, w);
                    *dl = 0.5 * cl + fl;
                    *dr = 0.5 * cr + fr;
                }
            }
        }

        (step, bank) = (first_pt.step, first_bank);
        for (pt, slot) in pts.iter().zip(dst.iter_mut()) {
            if pt.step.to_bits() != step.to_bits() {
                (step, bank) = (pt.step, bank_for(pt.step).unwrap_or(bank));
            }
            if !pt.pos.is_finite() || pt.pos < 0.0 || pt.pos > bound(bank) {
                *slot = SILENCE;
                continue;
            }
            let stride = bank.stride;
            let phases_f = bank.phases as f64;
            let last_phase = bank.phases.saturating_sub(1);
            let tap_bias = bank.half_taps as i64 - 1;
            let pos_d = pt.pos * 0.5;
            let center = pos_d.floor();
            let frac = pos_d - center;
            let tap_first = (center as i64).saturating_sub(tap_bias);
            let scaled = frac * phases_f;
            let p = (scaled.floor() as usize).min(last_phase);
            let alpha = (scaled - p as f64) as f32;
            *slot = if let Ok(off) = usize::try_from(tap_first.saturating_sub(dec_first))
                && let (Some(l), Some(r), Some(wa), Some(wb)) = (
                    scratch.dec_l.get(off..off + stride),
                    scratch.dec_r.get(off..off + stride),
                    bank.row(p),
                    bank.row(p + 1),
                ) {
                dot_stereo_interp_8(l, r, wa, wb, alpha)
            } else {
                SILENCE
            };
        }
        true
    }

    fn eval_point_in_buf(
        &self,
        pt: &ReadPoint,
        card_rate: u32,
        src_first: i64,
        raw_buf: &[Frame],
        left: &[f32],
        right: &[f32],
    ) -> Frame {
        if !pt.pos.is_finite() || pt.pos < 0.0 {
            return SILENCE;
        }
        let choice = self.choose_bank(card_rate, pt.step);
        if let Some(bank) = self.bank_for_choice(choice) {
            let max_bound = MAX_FRAMES as f64 + bank.half_taps as f64 + 2.0;
            if pt.pos > max_bound {
                return SILENCE;
            }
            let center = pt.pos.floor();
            let frac = pt.pos - center;
            let tap_first = (center as i64).saturating_sub(bank.half_taps as i64 - 1);
            let Ok(off) = usize::try_from(tap_first.saturating_sub(src_first)) else {
                return SILENCE;
            };
            let phases_f = bank.phases as f64;
            let last_phase = bank.phases.saturating_sub(1);
            let scaled = frac * phases_f;
            let p = (scaled.floor() as usize).min(last_phase);
            let alpha = (scaled - p as f64) as f32;
            if let (Some(l), Some(r), Some(wa), Some(wb)) =
                (left.get(off..off + bank.stride), right.get(off..off + bank.stride), bank.row(p), bank.row(p + 1))
            {
                dot_stereo_interp_8(l, r, wa, wb, alpha)
            } else {
                SILENCE
            }
        } else {
            let spec = variable_filter_spec(card_rate, pt.step);
            let max_bound = MAX_FRAMES as f64 + spec.half_taps as f64 + 2.0;
            if pt.pos > max_bound {
                return SILENCE;
            }
            let dt_sinc = spec.scale * OVERSAMPLE as f64;
            let dt_kaiser = if spec.wings > 0.0 { spec.scale * KAISER_TABLE_STEPS as f64 / spec.wings } else { 0.0 };
            self.sample_fallback(pt.pos, src_first, raw_buf, spec.half_taps, dt_sinc, dt_kaiser)
        }
    }

    fn eval_point_single(&self, track: &Track, pt: &ReadPoint, card_rate: u32, scratch: &mut SincScratch) -> Frame {
        if !pt.pos.is_finite() || pt.pos < 0.0 {
            return SILENCE;
        }
        let choice = self.choose_bank(card_rate, pt.step);
        if let Some(bank) = self.bank_for_choice(choice) {
            let max_bound = MAX_FRAMES as f64 + bank.half_taps as f64 + 2.0;
            if pt.pos > max_bound {
                return SILENCE;
            }
            let center = pt.pos.floor() as i64;
            let src_first = center.saturating_sub(bank.half_taps as i64 - 1);
            let span = bank.stride;
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
            } else {
                return SILENCE;
            }
            scratch.deinterleave(span);
            let raw_buf = scratch.frames.get(..span).unwrap_or(&[]);
            self.eval_point_in_buf(pt, card_rate, src_first, raw_buf, &scratch.left, &scratch.right)
        } else {
            let spec = variable_filter_spec(card_rate, pt.step);
            let max_bound = MAX_FRAMES as f64 + spec.half_taps as f64 + 2.0;
            if pt.pos > max_bound {
                return SILENCE;
            }
            let center = pt.pos.floor() as i64;
            let src_first = center.saturating_sub(spec.half_taps as i64 - 1);
            let span = 2 * spec.half_taps;
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
                let dt_sinc = spec.scale * OVERSAMPLE as f64;
                let dt_kaiser =
                    if spec.wings > 0.0 { spec.scale * KAISER_TABLE_STEPS as f64 / spec.wings } else { 0.0 };
                self.sample_fallback(pt.pos, src_first, buf, spec.half_taps, dt_sinc, dt_kaiser)
            } else {
                SILENCE
            }
        }
    }

    /// Reads `out.len()` material frames at normal pitch and `card_rate`, starting at signed material index `m0`,
    /// where material frame `m` is track frame `m * file_rate / card_rate - behind`.
    pub fn read_material(
        &self,
        track: &Track,
        behind: i64,
        m0: i64,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        if out.is_empty() {
            return;
        }
        let file_rate = track.rate();
        let rel_first = i128::from(m0);
        if file_rate == card_rate {
            let first = (rel_first - i128::from(behind)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
            let _ = track.read(first, out);
            return;
        }
        if card_rate == self.card_rate
            && let Some(bank) = self.find_exact_bank(file_rate)
        {
            read_exact_poly_rel(track, bank, 0, behind, rel_first, out, scratch);
            return;
        }
        let step = f64::from(file_rate) / f64::from(card_rate.max(1));
        let mut points = [ReadPoint { pos: 0.0, step }; SUB_BLOCK];
        let mut done = 0usize;
        while done < out.len() {
            let chunk = (out.len() - done).min(SUB_BLOCK);
            if let (Some(pts), Some(dst)) = (points.get_mut(..chunk), out.get_mut(done..done + chunk)) {
                for (i, pt) in pts.iter_mut().enumerate() {
                    let m = rel_first + (done + i) as i128;
                    let (whole, rest) = at_normal_speed(m, behind, file_rate, card_rate);
                    pt.pos = whole + rest;
                }
                self.read_points(track, pts, card_rate, dst, scratch);
            }
            done += chunk;
        }
    }

    /// Reads `out.len()` frames from `track`, where output `i` is at offset `k0 + i` from a start at `start_pos`,
    /// shifted back by `behind` whole track frames (rule 30), with `start_frames` rise frames. Positions are always
    /// calculated from `start_pos`, never accumulated. Output frames before track frame 0 are exact silence (rules 8, 36).
    #[allow(clippy::too_many_arguments)]
    pub fn read_span(
        &self,
        track: &Track,
        start_pos: f64,
        behind: i64,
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
            read_exact(track, start_pos as i64, behind, k0, start_frames, out);
            return;
        }

        // Fast SIMD path: exact contiguous polyphase bank for standard file rates on a whole start frame.
        if whole_start
            && card_rate == self.card_rate
            && let Some(bank) = self.find_exact_bank(file_rate)
        {
            let rel_first = i128::from(k0) - i128::from(start_frames);
            read_exact_poly_rel(track, bank, start_pos as i64, behind, rel_first, out, scratch);
            return;
        }

        let spec = filter_spec(file_rate, card_rate);
        // Fast SIMD paths for all upsampling pairs (and fractional starts at step <= 1).
        if file_rate <= card_rate {
            let bank = if file_rate < 44_100 {
                Some(&self.upsample_low)
            } else if spec.half_taps == MIN_WINGS && spec.scale == 1.0 {
                Some(&self.upsample_high)
            } else if spec.half_taps == MID_WINGS && spec.scale == 1.0 {
                Some(&self.upsample_44k)
            } else {
                None
            };
            if let Some(bank) = bank {
                read_interp_poly(track, bank, start_pos, behind, k0, start_frames, file_rate, card_rate, out, scratch);
                return;
            }
        }

        // General fallback for non-standard downsampling ratios or fractional starts at step > 1.
        self.read_fallback(track, spec, start_pos, behind, k0, start_frames, file_rate, card_rate, out, scratch);
    }

    fn find_exact_bank(&self, file_rate: u32) -> Option<&PolyBank> {
        self.exact.iter().find(|b| b.file_rate == file_rate)
    }

    #[allow(clippy::too_many_arguments)]
    fn read_fallback(
        &self,
        track: &Track,
        spec: FilterSpec,
        start_pos: f64,
        behind: i64,
        k0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        out: &mut [Frame],
        scratch: &mut SincScratch,
    ) {
        let step = f64::from(file_rate) / f64::from(card_rate);
        let half_taps = spec.half_taps;
        let dt_sinc = spec.scale * OVERSAMPLE as f64;
        let dt_kaiser = if spec.wings > 0.0 { spec.scale * KAISER_TABLE_STEPS as f64 / spec.wings } else { 0.0 };
        let max_bound = MAX_FRAMES as f64 + half_taps as f64 + 2.0;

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
            let pos_first = track_pos_lap(start_pos, behind, k_first, start_frames, file_rate, card_rate);
            let pos_last = track_pos_lap(start_pos, behind, k_last, start_frames, file_rate, card_rate);

            // Rule 8: output frames before track frame 0 are exact silence.
            if pos_last < 0.0 || pos_first > max_bound {
                if let Some(dst) = out.get_mut(done..done + chunk) {
                    dst.fill(SILENCE);
                }
                done += chunk;
                continue;
            }

            let center_first = pos_first.max(0.0).floor() as i64;
            let center_last = pos_last.min(max_bound).floor() as i64;
            let src_first = center_first.saturating_sub(half_taps as i64 - 1);
            let src_last = center_last.saturating_add(half_taps as i64);
            let span = usize::try_from(src_last.saturating_sub(src_first).saturating_add(1)).unwrap_or(usize::MAX);

            if span <= scratch.frames.len() {
                if let Some(buf) = scratch.frames.get_mut(..span) {
                    let _ = track.read(src_first, buf);
                    for i in 0..chunk {
                        let k = k_first.saturating_add(i as u64);
                        let pos = track_pos_lap(start_pos, behind, k, start_frames, file_rate, card_rate);
                        let frame = if pos < 0.0 || pos > max_bound {
                            SILENCE
                        } else {
                            self.sample_fallback(pos, src_first, buf, half_taps, dt_sinc, dt_kaiser)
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
                    let pos = track_pos_lap(start_pos, behind, k, start_frames, file_rate, card_rate);
                    let frame = if pos < 0.0 || pos > max_bound {
                        SILENCE
                    } else {
                        let c = pos.floor() as i64;
                        let s0 = c.saturating_sub(half_taps as i64 - 1);
                        if let Some(buf) = scratch.frames.get_mut(..single_span) {
                            let _ = track.read(s0, buf);
                            self.sample_fallback(pos, s0, buf, half_taps, dt_sinc, dt_kaiser)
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

    fn sample_fallback(
        &self,
        pos: f64,
        src_first: i64,
        buf: &[Frame],
        half_taps: usize,
        dt_sinc: f64,
        dt_kaiser: f64,
    ) -> Frame {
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
        let ds_fix = (dt_sinc * PHASE_SCALE).round() as u32;
        let dk_fix = (dt_kaiser * PHASE_SCALE).round() as u32;
        let max_s = ((LOW_RATE_WINGS * OVERSAMPLE) as u32) << PHASE_FRAC_BITS;
        let max_k = (KAISER_TABLE_STEPS as u32) << PHASE_FRAC_BITS;

        if let Some(left) = buf.get(left_start..=offset) {
            let mut ts = (frac * dt_sinc * PHASE_SCALE).round() as u32;
            let mut tk = (frac * dt_kaiser * PHASE_SCALE).round() as u32;
            // Bounded by `half_taps <= MAX_HALF_TAPS`.
            for &[l, r] in left.iter().rev() {
                if tk > max_k || ts > max_s {
                    break;
                }
                let is = (ts >> PHASE_FRAC_BITS) as usize;
                let ik = (tk >> PHASE_FRAC_BITS) as usize;
                if let (Some(&(sv, sd)), Some(&(kv, kd))) = (self.sinc_tbl.get(is), self.kaiser_tbl.get(ik)) {
                    let fs = (ts & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let fk = (tk & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let w = (sv + fs * sd) * (kv + fk * kd);
                    sum_l += l * w;
                    sum_r += r * w;
                    w_sum += w;
                }
                ts = ts.saturating_add(ds_fix);
                tk = tk.saturating_add(dk_fix);
            }
        }

        if let Some(right) = buf.get(offset + 1..=right_end) {
            let mut ts = ((1.0 - frac) * dt_sinc * PHASE_SCALE).round() as u32;
            let mut tk = ((1.0 - frac) * dt_kaiser * PHASE_SCALE).round() as u32;
            // Bounded by `half_taps <= MAX_HALF_TAPS`.
            for &[l, r] in right {
                if tk > max_k || ts > max_s {
                    break;
                }
                let is = (ts >> PHASE_FRAC_BITS) as usize;
                let ik = (tk >> PHASE_FRAC_BITS) as usize;
                if let (Some(&(sv, sd)), Some(&(kv, kd))) = (self.sinc_tbl.get(is), self.kaiser_tbl.get(ik)) {
                    let fs = (ts & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let fk = (tk & PHASE_MASK) as f32 * INV_PHASE_SCALE;
                    let w = (sv + fs * sd) * (kv + fk * kd);
                    sum_l += l * w;
                    sum_r += r * w;
                    w_sum += w;
                }
                ts = ts.saturating_add(ds_fix);
                tk = tk.saturating_add(dk_fix);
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

/// Fast SIMD loop when every point in a chunk shares one `InterpBank`.
fn render_uniform_bank(bank: &InterpBank, src_first: i64, pts: &[ReadPoint], dst: &mut [Frame], scratch: &SincScratch) {
    let half_taps = bank.half_taps;
    let stride = bank.stride;
    let max_bound = MAX_FRAMES as f64 + half_taps as f64 + 2.0;
    let phases_f = bank.phases as f64;
    let last_phase = bank.phases.saturating_sub(1);
    let tap_bias = half_taps as i64 - 1;

    for (pt, slot) in pts.iter().zip(dst.iter_mut()) {
        // Not a number is in no range.
        if !(0.0..=max_bound).contains(&pt.pos) {
            *slot = SILENCE;
            continue;
        }
        // A place isn't negative here, so the cast rounds down. `floor` is a call on an Intel without SSE 4.1.
        let center = pt.pos as i64;
        let frac = pt.pos - center as f64;
        let tap_first = center.saturating_sub(tap_bias);
        let scaled = frac * phases_f;
        let p = (scaled as usize).min(last_phase);
        let alpha = (scaled - p as f64) as f32;
        *slot = if let Ok(off) = usize::try_from(tap_first.saturating_sub(src_first))
            && let (Some(l), Some(r), Some(wa), Some(wb)) = (
                scratch.left.get(off..off + stride),
                scratch.right.get(off..off + stride),
                bank.row(p),
                bank.row(p + 1),
            ) {
            dot_stereo_interp_8(l, r, wa, wb, alpha)
        } else {
            SILENCE
        };
    }
}

/// Splits planar stereo arrays `[0..2*pairs)` into even (`2*k`) and odd (`2*k+1`) arrays for cascaded half-band passes.
fn split_planar_even_odd(
    src_l: &[f32],
    src_r: &[f32],
    pairs: usize,
    even_l: &mut [f32],
    even_r: &mut [f32],
    odd_l: &mut [f32],
    odd_r: &mut [f32],
) {
    if let (Some(sl), Some(sr), Some(el), Some(er), Some(ol), Some(or)) = (
        src_l.get(..pairs * 2),
        src_r.get(..pairs * 2),
        even_l.get_mut(..pairs),
        even_r.get_mut(..pairs),
        odd_l.get_mut(..pairs),
        odd_r.get_mut(..pairs),
    ) {
        let (cl, _) = sl.as_chunks::<2>();
        let (cr, _) = sr.as_chunks::<2>();
        for (((((&[el0, ol0], &[er0, or0]), del), der), dol), dor) in
            cl.iter().zip(cr.iter()).zip(el.iter_mut()).zip(er.iter_mut()).zip(ol.iter_mut()).zip(or.iter_mut())
        {
            *del = el0;
            *der = er0;
            *dol = ol0;
            *dor = or0;
        }
    }
}

/// Applies a symmetric half-band filter (`w.len() == 2 * hb_pairs`, multiple of 8) across `out_len` output samples.
#[allow(clippy::too_many_arguments)]
fn halfband_run_slice(
    w: &[f32],
    even_l: &[f32],
    even_r: &[f32],
    odd_l: &[f32],
    odd_r: &[f32],
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    out_len: usize,
) {
    let hb_taps = w.len();
    let hb_pairs = hb_taps / 2;
    let center_bias = hb_pairs.saturating_sub(1);
    let pairs = out_len.saturating_add(hb_taps);
    if let (Some(el), Some(er), Some(ol), Some(or), Some(dl_buf), Some(dr_buf)) = (
        even_l.get(..pairs),
        even_r.get(..pairs),
        odd_l.get(center_bias..center_bias + out_len),
        odd_r.get(center_bias..center_bias + out_len),
        dst_l.get_mut(..out_len),
        dst_r.get_mut(..out_len),
    ) {
        for ((((j, dl), dr), &cl), &cr) in
            dl_buf.iter_mut().enumerate().zip(dr_buf.iter_mut()).zip(ol.iter()).zip(or.iter())
        {
            if let (Some(wl), Some(wr)) = (el.get(j..j + hb_taps), er.get(j..j + hb_taps)) {
                let [fl, fr] = dot_stereo_8(wl, wr, w);
                *dl = 0.5 * cl + fl;
                *dr = 0.5 * cr + fr;
            }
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

    // Bounded by `stride / 8 <= (2 * MAX_HALF_TAPS + 8) / 8 = 513`.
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

/// Stereo dot product with weights linearly interpolated between two adjacent polyphase rows in one pass.
/// Uses 4 vector accumulators to avoid register spills on 16-register SSE2 targets.
#[inline]
fn dot_stereo_interp_8(left: &[f32], right: &[f32], w_a: &[f32], w_b: &[f32], alpha: f32) -> Frame {
    if alpha == 0.0 {
        return dot_stereo_8(left, right, w_a);
    }
    let (l_chunks, _) = left.as_chunks::<8>();
    let (r_chunks, _) = right.as_chunks::<8>();
    let (wa_chunks, _) = w_a.as_chunks::<8>();
    let (wb_chunks, _) = w_b.as_chunks::<8>();

    let mut al0 = [0.0_f32; 4];
    let mut al1 = [0.0_f32; 4];
    let mut ar0 = [0.0_f32; 4];
    let mut ar1 = [0.0_f32; 4];

    // Bounded by `stride / 8 <= (2 * MAX_HALF_TAPS + 8) / 8 = 513`.
    for (((lc, rc), wac), wbc) in l_chunks.iter().zip(r_chunks).zip(wa_chunks).zip(wb_chunks) {
        let [l0, l1, l2, l3, l4, l5, l6, l7] = *lc;
        let [r0, r1, r2, r3, r4, r5, r6, r7] = *rc;
        let [a0, a1, a2, a3, a4, a5, a6, a7] = *wac;
        let [b0, b1, b2, b3, b4, b5, b6, b7] = *wbc;

        let w0 = a0 + alpha * (b0 - a0);
        let w1 = a1 + alpha * (b1 - a1);
        let w2 = a2 + alpha * (b2 - a2);
        let w3 = a3 + alpha * (b3 - a3);
        let w4 = a4 + alpha * (b4 - a4);
        let w5 = a5 + alpha * (b5 - a5);
        let w6 = a6 + alpha * (b6 - a6);
        let w7 = a7 + alpha * (b7 - a7);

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

/// Renders `out` using an exact rational polyphase bank starting at signed offset `rel_base`.
/// Phase indices are computed with exact integer arithmetic so long plays never drift and blocks stay identical.
fn read_exact_poly_rel(
    track: &Track,
    bank: &PolyBank,
    start_pos: i64,
    behind: i64,
    rel_base: i128,
    out: &mut [Frame],
    scratch: &mut SincScratch,
) {
    let den = bank.phases as i128;
    let step_num = bank.step_num as i128;
    let step_q = (bank.step_num / bank.phases as u64) as i64;
    let step_q_u = step_q as usize;
    let step_r = (bank.step_num % bank.phases as u64) as usize;
    let half_taps = bank.half_taps;
    let stride = bank.stride;
    let max_center = MAX_FRAMES as i64 + half_taps as i64 + 2;

    let step_ceil = (bank.step_num.div_ceil(bank.phases as u64)) as usize;
    let usable = scratch.frames.len().saturating_sub(stride + 4);
    let max_chunk = if step_ceil > 0 && usable > 0 { (usable / step_ceil).clamp(1, SUB_BLOCK) } else { 1 };

    let mut done = 0usize;
    // Bounded by `out.len()` because `chunk >= 1` on every iteration.
    while done < out.len() {
        let chunk = (out.len() - done).min(max_chunk);
        let rel_first = rel_base + done as i128;
        let num_first = rel_first * step_num;
        let q_first = num_first.div_euclid(den) - i128::from(behind);
        let r_first = num_first.rem_euclid(den) as usize;

        let rel_last = rel_first + (chunk - 1) as i128;
        let q_last = (rel_last * step_num).div_euclid(den) - i128::from(behind);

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

        // Rule 8: output frames whose position is below 0 (center < 0) are exact silence.
        if center_last < 0 || center_first > max_center {
            if let Some(dst) = out.get_mut(done..done + chunk) {
                dst.fill(SILENCE);
            }
            done += chunk;
            continue;
        }

        let read_first = center_first.max(0);
        let read_last = center_last.min(max_center);
        let src_first = read_first.saturating_sub(half_taps as i64 - 1);
        let span_end = read_last.saturating_sub(half_taps as i64 - 1).saturating_add(stride as i64);
        let span = usize::try_from(span_end.saturating_sub(src_first)).unwrap_or(usize::MAX);

        if span <= scratch.frames.len() {
            if let Some(buf) = scratch.frames.get_mut(..span) {
                let _ = track.read(src_first, buf);
            }
            scratch.deinterleave(span);

            if let Some(dst) = out.get_mut(done..done + chunk) {
                if center_first >= 0 && center_last <= max_center {
                    // Common case: every frame in the chunk is inside `[0, max_center]`.
                    let mut off = 0usize;
                    let mut phase = r_first;
                    for slot in dst.iter_mut() {
                        *slot = if let (Some(l), Some(r), Some(w)) =
                            (scratch.left.get(off..off + stride), scratch.right.get(off..off + stride), bank.row(phase))
                        {
                            dot_stereo_8(l, r, w)
                        } else {
                            SILENCE
                        };
                        off += step_q_u;
                        phase += step_r;
                        if phase >= bank.phases {
                            phase -= bank.phases;
                            off += 1;
                        }
                    }
                } else {
                    // Boundary chunk straddling frame 0 or `max_center`.
                    let mut center = center_first;
                    let mut phase = r_first;
                    for slot in dst.iter_mut() {
                        *slot = if center < 0 || center > max_center {
                            SILENCE
                        } else if let Ok(off) = usize::try_from(center - read_first)
                            && let (Some(l), Some(r), Some(w)) = (
                                scratch.left.get(off..off + stride),
                                scratch.right.get(off..off + stride),
                                bank.row(phase),
                            )
                        {
                            dot_stereo_8(l, r, w)
                        } else {
                            SILENCE
                        };
                        center = center.saturating_add(step_q);
                        phase += step_r;
                        if phase >= bank.phases {
                            phase -= bank.phases;
                            center = center.saturating_add(1);
                        }
                    }
                }
            }
        } else if let Some(dst) = out.get_mut(done..done + chunk) {
            dst.fill(SILENCE);
        }
        done += chunk;
    }
}

/// Renders `out` using a contiguous interpolated polyphase bank (`step <= 1`).
#[allow(clippy::too_many_arguments)]
fn read_interp_poly(
    track: &Track,
    bank: &InterpBank,
    start_pos: f64,
    behind: i64,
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
    let phases_f = bank.phases as f64;
    let last_phase = bank.phases.saturating_sub(1);

    let mut done = 0usize;
    // Bounded by `out.len()` because `chunk >= 1` on every iteration.
    while done < out.len() {
        let chunk = (out.len() - done).min(SUB_BLOCK);
        let k_first = k0.saturating_add(done as u64);
        let k_last = k_first.saturating_add((chunk - 1) as u64);
        let pos_first = track_pos_lap(start_pos, behind, k_first, start_frames, file_rate, card_rate);
        let pos_last = track_pos_lap(start_pos, behind, k_last, start_frames, file_rate, card_rate);

        if pos_last < 0.0 || pos_first > max_bound {
            if let Some(dst) = out.get_mut(done..done + chunk) {
                dst.fill(SILENCE);
            }
            done += chunk;
            continue;
        }

        let center_first = pos_first.max(0.0).floor() as i64;
        let center_last = pos_last.min(max_bound).floor() as i64;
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
                    let pos = track_pos_lap(start_pos, behind, k, start_frames, file_rate, card_rate);
                    let frame = if pos < 0.0 || pos > max_bound {
                        SILENCE
                    } else {
                        let center = pos.floor();
                        let frac = pos - center;
                        let center_i = center as i64;
                        let scaled = frac * phases_f;
                        let p = (scaled.floor() as usize).min(last_phase);
                        let alpha = (scaled - p as f64) as f32;
                        if let Ok(off) = usize::try_from(center_i - center_first)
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

/// Exact track position at offset `k` from a start at `start_pos`, moved back by `behind` whole track frames
/// (rule 30). Always calculated from `start_pos`, never accumulated, so laps never touch the fraction.
pub fn track_pos_lap(start_pos: f64, behind: i64, k: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
    if behind == 0 {
        return track_pos(start_pos, k, start_frames, file_rate, card_rate);
    }
    let rel = i128::from(k) - i128::from(start_frames);
    if file_rate == card_rate {
        start_pos + float(rel - i128::from(behind))
    } else {
        let (whole, rest) = at_normal_speed(rel, behind, file_rate, card_rate);
        start_pos + whole + rest
    }
}

/// `n` as the nearest `f64`. Almost every number here fits in 64 bits, and a processor converts those by itself.
#[inline]
pub(crate) fn float(n: i128) -> f64 {
    match i64::try_from(n) {
        Ok(n) => n as f64,
        Err(_) => n as f64,
    }
}

/// Where normal speed leads in `frames` output frames, moved back by `behind`: the whole track frames, and the part of one
/// after them. Both are the exact numbers, rounded once.
#[inline]
pub(crate) fn at_normal_speed(frames: i128, behind: i64, file_rate: u32, card_rate: u32) -> (f64, f64) {
    let card_rate = card_rate.max(1);
    let parts = |rest: f64| rest / f64::from(card_rate);
    // A division of 128 bits is many times slower, and only a deck that has played for years needs it.
    if let Ok(frames) = i64::try_from(frames)
        && let Some(num) = frames.checked_mul(i64::from(file_rate))
        && let Some(whole) = num.div_euclid(i64::from(card_rate)).checked_sub(behind)
    {
        return (whole as f64, parts(num.rem_euclid(i64::from(card_rate)) as f64));
    }
    let (num, den) = (frames * i128::from(file_rate), i128::from(card_rate));
    ((num.div_euclid(den) - i128::from(behind)) as f64, parts(num.rem_euclid(den) as f64))
}

fn read_exact(track: &Track, start_pos: i64, behind: i64, k0: u64, start_frames: u64, out: &mut [Frame]) {
    let rel = i128::from(k0) - i128::from(start_frames) - i128::from(behind);
    let first = (i128::from(start_pos) + rel).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    let _ = track.read(first, out);
}

fn build_exact_banks(card_rate: u32, kaiser_f64: &[f64]) -> Box<[PolyBank]> {
    let mut banks = Vec::new();
    let mut total_weights = 0usize;
    for file_rate in STANDARD_FILE_RATES {
        if file_rate == card_rate {
            continue;
        }
        if let Some(bank) = PolyBank::build(file_rate, card_rate, kaiser_f64)
            && total_weights + bank.weights.len() <= MAX_EXACT_TOTAL_WEIGHTS
        {
            total_weights += bank.weights.len();
            banks.push(bank);
        }
    }
    banks.into_boxed_slice()
}

/// Builds the 32 contiguous odd-tap weights `[w15, ..., w0, w0, ..., w15]` of the 63-tap symmetric
/// Kaiser-windowed half-band filter (center = 0.5) for 4-iteration SIMD `dot_stereo_8`.
fn build_halfband_full(kaiser_f64: &[f64]) -> [f32; 2 * HB_PAIRS] {
    let mut raw = [0.0_f64; HB_PAIRS];
    let mut sum = 0.5_f64;
    let max_d = (HB_HALF + 1) as f64;
    for (m, slot) in raw.iter_mut().enumerate() {
        let d = (2 * m + 1) as f64;
        let x = 0.5 * d;
        let pi_x = PI * x;
        let sinc = 0.5 * (pi_x.sin() / pi_x);
        let r = d / max_d;
        let w = sinc * lookup_kaiser(kaiser_f64, r);
        *slot = w;
        sum += 2.0 * w;
    }
    // Normalize odd taps so DC gain is exact 1.0 (`0.5 + 2 * sum(w) == 1.0`).
    let scale = 0.5 / (sum - 0.5);
    let mut out = [0.0_f32; 2 * HB_PAIRS];
    for (m, &v) in raw.iter().enumerate() {
        let val = (v * scale) as f32;
        if let Some(left) = out.get_mut(HB_PAIRS - 1 - m) {
            *left = val;
        }
        if let Some(right) = out.get_mut(HB_PAIRS + m) {
            *right = val;
        }
    }
    out
}

fn build_halfband_fast(kaiser_f64: &[f64]) -> [f32; 2 * HB_FAST_PAIRS] {
    let mut raw = [0.0_f64; HB_FAST_PAIRS];
    let mut sum = 0.5_f64;
    let max_d = (HB_FAST_HALF + 1) as f64;
    for (m, slot) in raw.iter_mut().enumerate() {
        let d = (2 * m + 1) as f64;
        let x = 0.5 * d;
        let pi_x = PI * x;
        let sinc = 0.5 * (pi_x.sin() / pi_x);
        let r = d / max_d;
        let w = sinc * lookup_kaiser(kaiser_f64, r);
        *slot = w;
        sum += 2.0 * w;
    }
    let scale = 0.5 / (sum - 0.5);
    let mut out = [0.0_f32; 2 * HB_FAST_PAIRS];
    for (m, &v) in raw.iter().enumerate() {
        let val = (v * scale) as f32;
        if let Some(left) = out.get_mut(HB_FAST_PAIRS - 1 - m) {
            *left = val;
        }
        if let Some(right) = out.get_mut(HB_FAST_PAIRS + m) {
            *right = val;
        }
    }
    out
}

/// High-resolution `f64` Kaiser window table on `r in [0, 1]` used while constructing banks.
fn build_kaiser_f64() -> Vec<f64> {
    build_kaiser_f64_beta(KAISER_BETA)
}

fn build_kaiser_f64_beta(beta: f64) -> Vec<f64> {
    let len = KAISER_BUILD_STEPS + 1;
    let inv_i0 = 1.0 / bessel_i0(beta);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let r = i as f64 / KAISER_BUILD_STEPS as f64;
        out.push(bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) * inv_i0);
    }
    out
}

#[inline]
fn lookup_kaiser(kaiser_f64: &[f64], r: f64) -> f64 {
    let u = r * KAISER_BUILD_STEPS as f64;
    let idx = u as usize;
    let frac = u - idx as f64;
    match (kaiser_f64.get(idx), kaiser_f64.get(idx + 1)) {
        (Some(&a), Some(&b)) => a + frac * (b - a),
        (Some(&a), None) => a,
        _ => 0.0,
    }
}

/// Builds `sinc(x)` for `x in [0, LOW_RATE_WINGS]` as `(val, next - val)` pairs for linear lookup.
fn build_sinc_table() -> Box<[(f32, f32)]> {
    let len = LOW_RATE_WINGS * OVERSAMPLE + 1;
    let mut raw = Vec::with_capacity(len + 1);
    for i in 0..len {
        let x = i as f64 / OVERSAMPLE as f64;
        let val = if i == 0 {
            1.0
        } else if i + 1 == len {
            0.0
        } else {
            let pi_x = PI * x;
            pi_x.sin() / pi_x
        };
        raw.push(val);
    }
    raw.push(0.0);
    pairs_from_raw(&raw)
}

/// Builds the Kaiser window table for `r in [0, 1]` by subsampling `kaiser_f64`.
fn build_kaiser_table(kaiser_f64: &[f64]) -> Box<[(f32, f32)]> {
    let step = KAISER_BUILD_STEPS / KAISER_TABLE_STEPS;
    let len = KAISER_TABLE_STEPS + 1;
    let mut raw = Vec::with_capacity(len + 1);
    for i in 0..len {
        raw.push(kaiser_f64.get(i * step).copied().unwrap_or(0.0));
    }
    raw.push(0.0);
    pairs_from_raw(&raw)
}

fn pairs_from_raw(raw: &[f64]) -> Box<[(f32, f32)]> {
    let mut entries = Vec::with_capacity(raw.len().saturating_sub(1));
    for pair in raw.windows(2) {
        if let [a, b] = *pair {
            entries.push((a as f32, (b - a) as f32));
        }
    }
    entries.into_boxed_slice()
}

fn write_row(weights: &mut [f32], phase: usize, stride: usize, raw: &[f64]) {
    if let Some(row) = weights.get_mut(phase * stride..phase * stride + raw.len()) {
        for (dst, &val) in row.iter_mut().zip(raw) {
            *dst = val as f32;
        }
    }
}

fn write_row_reversed(weights: &mut [f32], phase: usize, stride: usize, raw: &[f64]) {
    if let Some(row) = weights.get_mut(phase * stride..phase * stride + raw.len()) {
        for (dst, &val) in row.iter_mut().zip(raw.iter().rev()) {
            *dst = val as f32;
        }
    }
}

/// Evaluates one normalized Kaiser-windowed sinc row in `f64` for fractional offset `frac in [0, 1]`.
fn fill_row(out: &mut [f64], spec: FilterSpec, frac: f64, kaiser_f64: &[f64]) {
    let base = spec.half_taps as isize - 1;
    let mut sum = 0.0_f64;
    for (m, slot) in out.iter_mut().enumerate() {
        let k_rel = m as isize - base;
        let x = (k_rel as f64 - frac).abs() * spec.scale;
        let w = if x < 1e-12 {
            1.0
        } else if x >= spec.wings {
            0.0
        } else {
            let pi_x = PI * x;
            let sinc = pi_x.sin() / pi_x;
            let r = x / spec.wings;
            sinc * lookup_kaiser(kaiser_f64, r)
        };
        *slot = w;
        sum += w;
    }
    if sum != 0.0 {
        let inv = 1.0 / sum;
        for slot in out.iter_mut() {
            let v = *slot * inv;
            // Flush tiny residuals (including sin(pi * k) noise at integer taps) so subnormals never form.
            *slot = if v.abs() < 1e-12 { 0.0 } else { v };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// Every place of a track at normal speed hangs on it, so not even the last digit may differ from the wide numbers.
    #[test]
    fn a_place_at_normal_speed_is_the_same_with_64_and_with_128_bits() {
        let behinds = [0, 1, -1, 44_100, -5_292_000, i64::MAX, i64::MIN];
        let far = [0, 1 << 20, 1 << 40, 1 << 47, i128::from(i64::MAX), i128::from(i64::MIN), i128::from(u64::MAX)];
        for (file, card) in [(44_100, 48_000), (48_000, 44_100), (96_000, 44_100), (22_050, 192_000), (1, 7), (7, 1)] {
            for frames in far.into_iter().flat_map(|n| (-300..300).map(move |i| n + i * 7)) {
                for behind in behinds {
                    let (num, den) = (frames * i128::from(file), i128::from(card));
                    let whole = (num.div_euclid(den) - i128::from(behind)) as f64;
                    let rest = num.rem_euclid(den) as f64 / den as f64;
                    let got = at_normal_speed(frames, behind, file, card);
                    assert_eq!(
                        (got.0.to_bits(), got.1.to_bits()),
                        (whole.to_bits(), rest.to_bits()),
                        "{frames} {behind}"
                    );
                }
                assert_eq!(float(frames).to_bits(), (frames as f64).to_bits(), "{frames}");
            }
        }
    }

    fn sine_track(rate: u32, len: usize, freq: f64) -> std::sync::Arc<Track> {
        let frames: Vec<Frame> = (0..len)
            .map(|i| {
                let s = (TAU * freq * i as f64 / f64::from(rate)).sin() as f32;
                [s, -s]
            })
            .collect();
        Track::from_frames(rate, &frames)
    }

    #[test]
    fn variable_reader_handles_reverse_zero_and_8x_speed() {
        let rate = 44_100u32;
        let track = sine_track(rate, 100_000, 440.0);
        let sinc = SincTable::new(rate);
        let mut scratch = SincScratch::new();

        // Sweep backwards at -8x, slow through 0, then accelerate to +8x.
        let mut points = Vec::with_capacity(512);
        let mut pos = 50_000.0_f64;
        for i in 0..512 {
            let speed = -8.0 + 16.0 * (i as f64 / 511.0);
            points.push(ReadPoint { pos, step: speed.abs() });
            pos += speed;
        }
        let mut out = vec![SILENCE; 512];
        sinc.read_points(&track, &points, rate, &mut out, &mut scratch);
        assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
        // Check a point near speed 0 matches the exact sine value closely.
        let mid_pos = points[256].pos;
        let expected = (TAU * 440.0 * mid_pos / f64::from(rate)).sin() as f32;
        assert!((out[256][0] - expected).abs() < 1e-3, "got {}, want {expected}", out[256][0]);
    }

    /// Rule 62: a hand can stay for long where two filters meet, and its speed trembles in its last digits.
    #[test]
    fn filters_go_over_into_each_other_under_a_hand() {
        let mut noise = 1u32;
        let frames: Vec<Frame> = (0..20_000)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                [(noise >> 8) as f32 / 8_388_608.0 - 1.0; 2]
            })
            .collect();
        let track = Track::from_frames(192_000, &frames);
        let mut scratch = SincScratch::new();
        for card in [44_100, 48_000] {
            let sinc = SincTable::new(card);
            let mut meets: Vec<f64> = [42_000.0, 44_100.0, 48_000.0].map(|hz| hz / f64::from(card)).to_vec();
            meets.push(HB_MIN_STEP);
            for stages in 0..=HB_STAGES as i32 {
                let whole = 2.0_f64.powi(stages);
                meets.push(0.5 * whole * sinc.downsample.max_step);
                let banks = 0..=sinc.downsample.banks.len() as i32;
                meets.extend(banks.map(|i| whole * sinc.downsample.ratio.powi(i)));
            }
            meets.retain(|step| *step < HAND_FILTER * 192_000.0 / f64::from(card));
            for step in meets.iter().flat_map(|step| [step * (1.0 - MEET), *step, step * (1.0 + MEET)]) {
                let points = [step * (1.0 - 1e-8), step * (1.0 + 1e-8)].map(|step| ReadPoint { pos: 10_000.3, step });
                let mut out = [SILENCE; 2];
                sinc.read_hand(&track, &points, card, &mut out, &mut scratch);
                let jump = (out[0][0] - out[1][0]).abs();
                assert!(jump < 1e-5, "{jump} at step {step} on a card of {card} Hz");
            }
        }
    }

    /// At a speed that a deck can have too, it doesn't matter to the sound whether a hand is there.
    #[test]
    fn a_hand_and_a_steady_deck_have_the_same_filters() {
        for card in [44_100, 48_000, 96_000, 192_000] {
            let sinc = SincTable::new(card);
            // Two places can be closer together than a blend is long. A steady deck starts in the middle of the second
            // blend then. A hand can stay there and tremble, so for a hand that blend is shorter.
            let first_stage = HB_MIN_STEP.max(HB_MIN_FEFF / f64::from(card));
            let close = first_stage..first_stage * (1.0 + 2.0 * MEET);
            // From 0.1 to 5.1: a file of 192 kHz on a card of 44.1 kHz, 16% faster. None of these steps is exactly a place
            // where two filters meet: there the last digit of a fraction says which one comes.
            for step in (0..500_000).map(|i| 0.1 + (f64::from(i) + 0.37) * 1e-5) {
                if close.contains(&step) {
                    continue;
                }
                let steady = sinc.meeting(card, step);
                let (hand, alone) = sinc.filter_beside(card, step);
                let share = match hand {
                    Some((beside, share)) if beside > step => share,
                    Some((_, share)) => 1.0 - share,
                    None => 0.0,
                };
                let expected = steady.map_or(0.0, |m| f64::from(m.share));
                assert!((share - expected).abs() < 1e-6, "{share} and not {expected} at {step} on a card of {card} Hz");
                if let (Some(m), Some((beside, _))) = (steady, hand) {
                    let other = if beside > step { m.above } else { m.below };
                    assert!((beside - other).abs() < 1e-7, "{beside} and not {other} at {step}");
                }
                assert!(hand.is_some() || alone.is_empty() || alone.contains(&step));
            }
        }
    }

    /// The filter of a point depends on its own speed only. So the same points give the same sound in blocks of any size.
    #[test]
    fn a_point_sounds_the_same_alone_and_next_to_others() {
        let track = sine_track(44_100, 100_000, 440.0);
        for rate in [44_100, 48_000, 192_000] {
            let sinc = SincTable::new(rate);
            let mut scratch = SincScratch::new();
            // From 0.5 to 16 track frames for each output frame, some of them twice in a row.
            let points: Vec<_> = (0..256u32)
                .map(|i| ReadPoint {
                    pos: 30_000.0 + 7.3 * f64::from(i),
                    step: 0.5 * 32_f64.powf(f64::from(i / 2) / 127.0),
                })
                .collect();
            let mut together = vec![SILENCE; points.len()];
            sinc.read_points(&track, &points, rate, &mut together, &mut scratch);
            for (point, all) in points.iter().zip(&together) {
                let mut alone = [SILENCE];
                sinc.read_points(&track, &[*point], rate, &mut alone, &mut scratch);
                assert_eq!(alone[0], *all, "{rate}: a step of {}", point.step);
            }
        }
    }

    #[test]
    fn variable_reader_noise_and_alias_below_90db_across_rates_and_tempos() {
        let rates = [44_100u32, 48_000, 96_000];
        let tempos = [-0.16_f64, -0.05, 0.04, 0.16];
        let mut scratch = SincScratch::new();

        for card_rate in rates {
            let sinc = SincTable::new(card_rate);
            for file_rate in rates {
                // Pure 1 kHz tone: measure residual noise against exact sine.
                let track = sine_track(file_rate, file_rate as usize / 2, 1000.0);
                for tempo in tempos {
                    let speed = 1.0 + tempo;
                    let step = speed * f64::from(file_rate) / f64::from(card_rate);
                    let n = 4096usize;
                    let start = 2000.0_f64;
                    let pts: Vec<ReadPoint> =
                        (0..n).map(|i| ReadPoint { pos: start + i as f64 * step, step }).collect();
                    let mut out = vec![SILENCE; n];
                    sinc.read_points(&track, &pts, card_rate, &mut out, &mut scratch);

                    let mut err_sq = 0.0_f64;
                    let mut sig_sq = 0.0_f64;
                    for (i, f) in out.iter().enumerate() {
                        let p = start + i as f64 * step;
                        let want = (TAU * 1000.0 * p / f64::from(file_rate)).sin();
                        let diff = f64::from(f[0]) - want;
                        err_sq += diff * diff;
                        sig_sq += want * want;
                    }
                    let db = 10.0 * (err_sq / sig_sq.max(1e-30)).log10();
                    assert!(
                        db < -90.0,
                        "noise {db:.1} dB for {file_rate}->{card_rate} at tempo {tempo:+.2} (step {step:.3})"
                    );
                }

                // Alias test: a tone that folds below 20 kHz when downsampled must be rejected below -90 dB.
                let speed = 1.16_f64;
                let step = speed * f64::from(file_rate) / f64::from(card_rate);
                if step > 1.0 {
                    // Output frequency = card_rate - 15 kHz -> folds to 15 kHz if unfiltered.
                    let alias_out = f64::from(card_rate) - 15_000.0;
                    let alias_in = alias_out / speed;
                    if alias_in < f64::from(file_rate) * 0.49 {
                        let hi_track = sine_track(file_rate, file_rate as usize / 2, alias_in);
                        let n = 4096usize;
                        let start = 2000.0_f64;
                        let pts: Vec<ReadPoint> =
                            (0..n).map(|i| ReadPoint { pos: start + i as f64 * step, step }).collect();
                        let mut out = vec![SILENCE; n];
                        sinc.read_points(&hi_track, &pts, card_rate, &mut out, &mut scratch);
                        let rms =
                            (out.iter().map(|f| f64::from(f[0]) * f64::from(f[0])).sum::<f64>() / n as f64).sqrt();
                        let db = 20.0 * (rms * std::f64::consts::SQRT_2).max(1e-12).log10();
                        assert!(
                            db < -90.0,
                            "alias {db:.1} dB for {file_rate}->{card_rate} at +16% (in {alias_in:.0} Hz)"
                        );
                    }
                }
            }
        }
    }

    /// One place of a high tone, read at all speeds: the volume may change only little by little. A sudden change is a
    /// false note while the tempo moves.
    #[test]
    fn no_speed_changes_the_volume_of_a_high_tone_suddenly() {
        let mut scratch = SincScratch::new();
        for card_rate in [44_100u32, 48_000, 96_000] {
            let sinc = SincTable::new(card_rate);
            let track = sine_track(card_rate, 4000, 18_000.0);
            const STEP: f64 = 2e-5;
            let mut out = vec![SILENCE; 256];
            let mut before: Option<f32> = None;
            let mut worst = (0.0f32, 0.0);
            for block in 0..(2.4 / STEP) as usize / 256 {
                let step = |i: usize| 0.4 + (block * 256 + i) as f64 * STEP;
                let points: Vec<ReadPoint> = (0..256).map(|i| ReadPoint { pos: 2000.3, step: step(i) }).collect();
                sinc.read_points(&track, &points, card_rate, &mut out, &mut scratch);
                for (i, f) in out.iter().enumerate() {
                    let change = (f[0] - before.unwrap_or(f[0])).abs();
                    if change > worst.0 {
                        worst = (change, step(i));
                    }
                    before = Some(f[0]);
                }
            }
            assert!(worst.0 < 2e-3, "{card_rate}: {} at a step of {}", worst.0, worst.1);
        }
    }
}
