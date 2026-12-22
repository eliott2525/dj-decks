//! Click measurement above 3 kHz using a zero-phase Kaiser-windowed FIR high-pass filter
//! with multi-candidate smooth boundary extension.

use super::fft::{Complex, fft_in_place};
use deck_core::Frame;
use std::f64::consts::{PI, TAU};

/// The loudest moment above 3 kHz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    pub db: f64,
    /// Where it is in the sound, to within 1 ms.
    pub frame: usize,
}

/// Transition band `[2200 Hz, 3000 Hz]` puts full 0 dB passband at 3 kHz and >125 dB stopband below 2.2 kHz.
const CUTOFF_HZ: f64 = 2600.0;
const KAISER_BETA: f64 = 13.0;
const HALF_LEN_SECONDS: f64 = 0.00525;
/// Residual threshold above which an edge window likely contains a discontinuity and should be split around it.
const EDGE_DIRTY_THRESHOLD: f64 = 1e-4;

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half = 0.5 * x;
    for k in 1..=40 {
        term *= half / f64::from(k);
        let sq = term * term;
        sum += sq;
        if sq < sum * 1e-18 {
            break;
        }
    }
    sum
}

/// Zero-phase symmetric high-pass FIR kernel of length `2 * half + 1`.
fn design_highpass(rate: u32) -> (Vec<f64>, usize) {
    let rate_f = f64::from(rate);
    let half = ((HALF_LEN_SECONDS * rate_f).ceil() as usize).max(16);
    let len = 2 * half + 1;
    let norm_fc = CUTOFF_HZ / rate_f;
    let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);

    let mut lp = vec![0.0_f64; len];
    let mut lp_sum = 0.0;
    for (idx, tap) in lp.iter_mut().enumerate() {
        let k = idx as isize - half as isize;
        let ratio = k as f64 / half as f64;
        let w = bessel_i0(KAISER_BETA * (1.0 - ratio * ratio).max(0.0).sqrt()) * inv_i0;
        let ideal = if k == 0 { 2.0 * norm_fc } else { (TAU * norm_fc * k as f64).sin() / (PI * k as f64) };
        *tap = w * ideal;
        lp_sum += *tap;
    }

    // Normalizing the low-pass sum to 1.0 guarantees exact 0 DC gain in the high-pass complement.
    let mut hp = vec![0.0_f64; len];
    for (dst, &src) in hp.iter_mut().zip(&lp) {
        *dst = -src / lp_sum;
    }
    hp[half] += 1.0;
    (hp, half)
}

/// Solves a symmetric positive-definite linear system `a * x = b` via Cholesky decomposition.
fn solve_spd(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0_f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i * n + j];
            for k in 0..j {
                sum -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if sum <= 0.0 || !sum.is_finite() {
                    return None;
                }
                l[i * n + j] = sum.sqrt();
            } else {
                l[i * n + j] = sum / l[j * n + j];
            }
        }
    }

    let mut y = vec![0.0_f64; n];
    for (i, &bi) in b.iter().enumerate() {
        let mut sum = bi;
        for (k, &yk) in y[..i].iter().enumerate() {
            sum -= l[i * n + k] * yk;
        }
        y[i] = sum / l[i * n + i];
    }

    let mut x = vec![0.0_f64; n];
    for i in (0..n).rev() {
        let mut sum = y[i];
        for (offset, &xk) in x[(i + 1)..n].iter().enumerate() {
            let k = i + 1 + offset;
            sum -= l[k * n + i] * xk;
        }
        x[i] = sum / l[i * n + i];
    }
    Some(x)
}

/// Precomputed low-frequency Fourier basis and normal matrix for smooth edge extrapolation.
struct FourierExtender {
    fit_len: usize,
    pad_len: usize,
    p: usize,
    /// `fit_len` rows of `p` basis values.
    basis_fit: Vec<f64>,
    /// `pad_len` rows of `p` basis values for `t = -pad_len .. -1`.
    basis_pad: Vec<f64>,
    /// Normal matrix `A^T A + lambda I`.
    ata: Vec<f64>,
}

impl FourierExtender {
    fn new(fit_len: usize, pad_len: usize, rate: u32, max_hz: f64, max_harmonics: usize) -> Self {
        let rate_f = f64::from(rate);
        // Period is twice the combined fit + pad span so the extrapolated region never wraps around.
        let period_samples = 2.0 * (fit_len + pad_len) as f64;
        let omega0 = TAU / period_samples;
        let max_k_by_freq = (max_hz * period_samples / rate_f).ceil() as usize;
        let max_k_by_len = fit_len.saturating_sub(2) / 4;
        let harmonics = max_k_by_freq.min(max_k_by_len).min(max_harmonics);
        let p = 2 * harmonics + 1;

        let mut basis_fit = vec![0.0_f64; fit_len * p];
        for (i, row) in basis_fit.chunks_exact_mut(p).enumerate() {
            row[0] = 1.0;
            for k in 1..=harmonics {
                let (s, c) = (omega0 * k as f64 * i as f64).sin_cos();
                row[2 * k - 1] = c;
                row[2 * k] = s;
            }
        }

        let mut basis_pad = vec![0.0_f64; pad_len * p];
        for (i, row) in basis_pad.chunks_exact_mut(p).enumerate() {
            let t = i as f64 - pad_len as f64;
            row[0] = 1.0;
            for k in 1..=harmonics {
                let (s, c) = (omega0 * k as f64 * t).sin_cos();
                row[2 * k - 1] = c;
                row[2 * k] = s;
            }
        }

        let mut ata = vec![0.0_f64; p * p];
        for row in basis_fit.chunks_exact(p) {
            for (r, &vr) in row.iter().enumerate() {
                for (c_off, &vc) in row[r..].iter().enumerate() {
                    ata[r * p + r + c_off] += vr * vc;
                }
            }
        }
        let ridge = (fit_len as f64).max(1.0) * 1e-12;
        for r in 0..p {
            ata[r * p + r] += ridge;
            for c in 0..r {
                ata[r * p + c] = ata[c * p + r];
            }
        }

        Self { fit_len, pad_len, p, basis_fit, basis_pad, ata }
    }

    fn extend_left_with_residual(&self, samples: &[f64]) -> (Vec<f64>, f64) {
        if self.p <= 1 || self.fit_len == 0 || samples.len() < self.fit_len {
            let fill = samples.first().copied().unwrap_or(0.0);
            return (vec![fill; self.pad_len], 0.0);
        }
        let mut aty = vec![0.0_f64; self.p];
        for (row, &val) in self.basis_fit.chunks_exact(self.p).zip(&samples[..self.fit_len]) {
            for (acc, &b) in aty.iter_mut().zip(row) {
                *acc += b * val;
            }
        }
        let Some(coeff) = solve_spd(&self.ata, &aty, self.p) else {
            return (vec![samples[0]; self.pad_len], f64::INFINITY);
        };

        let mut max_res = 0.0_f64;
        for (row, &val) in self.basis_fit.chunks_exact(self.p).zip(&samples[..self.fit_len]) {
            let pred: f64 = row.iter().zip(&coeff).map(|(&b, &c)| b * c).sum();
            max_res = max_res.max((val - pred).abs());
        }

        let mut pad = Vec::with_capacity(self.pad_len);
        for row in self.basis_pad.chunks_exact(self.p) {
            pad.push(row.iter().zip(&coeff).map(|(&b, &c)| b * c).sum());
        }
        (pad, max_res)
    }

    /// Extrapolates `pad_len` samples before `samples[0]`, refitting on the clean side if a sharp
    /// jump falls inside the fit window.
    fn extend_left(&self, samples: &[f64], rate: u32, max_hz: f64, max_harmonics: usize) -> Vec<f64> {
        let (pad, max_res) = self.extend_left_with_residual(samples);
        if max_res <= EDGE_DIRTY_THRESHOLD || self.fit_len < 16 || samples.len() < self.fit_len {
            return pad;
        }
        let win = &samples[..self.fit_len];
        let mut best_d3 = 0.0_f64;
        let mut jump_at = 0usize;
        for (i, w) in win.windows(4).enumerate() {
            let d3 = (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs();
            if d3 > best_d3 {
                best_d3 = d3;
                jump_at = i + 2;
            }
        }
        if jump_at >= 24 {
            let prefix_len = jump_at - 2;
            let local = FourierExtender::new(prefix_len, self.pad_len, rate, max_hz, max_harmonics);
            let (local_pad, local_res) = local.extend_left_with_residual(samples);
            if local_res < EDGE_DIRTY_THRESHOLD && local_res < 0.25 * max_res {
                return local_pad;
            }
        } else if jump_at + 3 < samples.len() {
            let post_start = jump_at + 2;
            let post_len = self.fit_len.min(samples.len() - post_start);
            if post_len >= 16 {
                let local = FourierExtender::new(post_len, self.pad_len + post_start, rate, max_hz, max_harmonics);
                let (local_pad, local_res) = local.extend_left_with_residual(&samples[post_start..]);
                if local_res < EDGE_DIRTY_THRESHOLD && local_res < 0.25 * max_res {
                    return local_pad[..self.pad_len].to_vec();
                }
            }
        }
        pad
    }
}

/// Smooth polynomial continuation fitted on `samples[..fit_len]` and extrapolated to `t = -pad_len .. -1`.
/// Using normalized coordinates `u = t / fit_len` keeps the normal matrix well-conditioned.
struct PolyExtender {
    fit_len: usize,
    pad_len: usize,
    p: usize,
    basis_fit: Vec<f64>,
    basis_pad: Vec<f64>,
    ata: Vec<f64>,
}

impl PolyExtender {
    fn new(fit_len: usize, pad_len: usize, degree: usize) -> Self {
        let deg = degree.min(fit_len.saturating_sub(2) / 4);
        let p = deg + 1;
        let scale = (fit_len.max(1)) as f64;

        let mut basis_fit = vec![0.0_f64; fit_len * p];
        for (i, row) in basis_fit.chunks_exact_mut(p).enumerate() {
            let u = i as f64 / scale;
            let mut pow = 1.0;
            for slot in row.iter_mut() {
                *slot = pow;
                pow *= u;
            }
        }

        let mut basis_pad = vec![0.0_f64; pad_len * p];
        for (i, row) in basis_pad.chunks_exact_mut(p).enumerate() {
            let u = (i as f64 - pad_len as f64) / scale;
            let mut pow = 1.0;
            for slot in row.iter_mut() {
                *slot = pow;
                pow *= u;
            }
        }

        let mut ata = vec![0.0_f64; p * p];
        for row in basis_fit.chunks_exact(p) {
            for (r, &vr) in row.iter().enumerate() {
                for (c_off, &vc) in row[r..].iter().enumerate() {
                    ata[r * p + r + c_off] += vr * vc;
                }
            }
        }
        let ridge = (fit_len as f64).max(1.0) * 1e-13;
        for r in 0..p {
            ata[r * p + r] += ridge;
            for c in 0..r {
                ata[r * p + c] = ata[c * p + r];
            }
        }

        Self { fit_len, pad_len, p, basis_fit, basis_pad, ata }
    }

    fn extend_left(&self, samples: &[f64]) -> Option<Vec<f64>> {
        if self.p <= 1 || self.fit_len == 0 || samples.len() < self.fit_len {
            return None;
        }
        let mut aty = vec![0.0_f64; self.p];
        for (row, &val) in self.basis_fit.chunks_exact(self.p).zip(&samples[..self.fit_len]) {
            for (acc, &b) in aty.iter_mut().zip(row) {
                *acc += b * val;
            }
        }
        let coeff = solve_spd(&self.ata, &aty, self.p)?;
        // Reject polynomial continuations that do not fit the local edge smoothly so a click
        // inside the short fit window cannot produce an artificial counter-oscillation.
        let mut max_res = 0.0_f64;
        let mut max_sig = 0.0_f64;
        for (row, &val) in self.basis_fit.chunks_exact(self.p).zip(&samples[..self.fit_len]) {
            let pred: f64 = row.iter().zip(&coeff).map(|(&b, &c)| b * c).sum();
            max_res = max_res.max((val - pred).abs());
            max_sig = max_sig.max(val.abs());
        }
        if max_res > (1e-3 * max_sig).max(1e-4) {
            return None;
        }

        let mut pad = Vec::with_capacity(self.pad_len);
        for row in self.basis_pad.chunks_exact(self.p) {
            pad.push(row.iter().zip(&coeff).map(|(&b, &c)| b * c).sum());
        }
        Some(pad)
    }
}

/// Set of smooth continuation candidates covering low notes, fast low notes up to 1 kHz,
/// and recordings that end shortly after a blend.
struct EdgeCandidates {
    rate: u32,
    fourier: Vec<(FourierExtender, f64, usize)>,
    poly: Vec<PolyExtender>,
}

impl EdgeCandidates {
    fn new(sound_len: usize, pad_len: usize, rate: u32) -> Self {
        let rate_f = f64::from(rate);
        let ms_len = |ms: f64| ((ms * 1e-3 * rate_f).round() as usize).clamp(1, sound_len);

        // Long low-frequency, medium and short wideband (up to ~1 kHz) Fourier continuations.
        let specs = [(25.0, 300.0, 16), (15.0, 1050.0, 36), (6.0, 1050.0, 24), (3.0, 800.0, 12)];
        let mut fourier = Vec::with_capacity(specs.len());
        for (ms, max_hz, max_h) in specs {
            let fit_len = ms_len(ms);
            fourier.push((FourierExtender::new(fit_len, pad_len, rate, max_hz, max_h), max_hz, max_h));
        }

        // Local polynomial continuations handle clean blends that end 0 to 5 ms before the edge.
        let poly_specs = [(3.5, 4), (2.0, 3), (1.0, 2)];
        let mut poly = Vec::new();
        for (ms, deg) in poly_specs {
            let fit_len = ms_len(ms);
            if fit_len >= (deg + 1) * 4 {
                poly.push(PolyExtender::new(fit_len, pad_len, deg));
            }
        }

        Self { rate, fourier, poly }
    }

    fn left_pads(&self, samples: &[f64]) -> Vec<Vec<f64>> {
        let mut pads = Vec::with_capacity(self.fourier.len() + self.poly.len());
        for (ext, max_hz, max_h) in &self.fourier {
            pads.push(ext.extend_left(samples, self.rate, *max_hz, *max_h));
        }
        for ext in &self.poly {
            if let Some(pad) = ext.extend_left(samples) {
                pads.push(pad);
            }
        }
        pads
    }

    fn right_pads(&self, samples: &[f64]) -> Vec<Vec<f64>> {
        let max_fit = self.fourier.iter().map(|(e, _, _)| e.fit_len).max().unwrap_or(0);
        let take = (max_fit + 64).min(samples.len());
        let reversed: Vec<f64> = samples[samples.len() - take..].iter().rev().copied().collect();
        let mut pads = self.left_pads(&reversed);
        for pad in &mut pads {
            pad.reverse();
        }
        pads
    }
}

/// Evaluates the high-pass filter peak on a single edge zone `out_start..out_end` using a single FFT.
fn edge_zone_peak(
    signal: &[f64],
    left_pad: &[f64],
    right_pad: &[f64],
    hp_freq: &[Complex],
    half: usize,
    out_start: usize,
    out_end: usize,
) -> (f64, usize) {
    let n = signal.len();
    let count = out_end.saturating_sub(out_start);
    if count == 0 {
        return (0.0, out_start);
    }
    let fft_len = hp_freq.len();
    let mut buf = vec![Complex::default(); fft_len];
    let in_start = out_start as isize - half as isize;
    let fill_len = count + 2 * half;
    for (k, slot) in buf[..fill_len].iter_mut().enumerate() {
        let idx = in_start + k as isize;
        let val = if idx < 0 {
            left_pad[(idx + half as isize).max(0) as usize]
        } else if (idx as usize) < n {
            signal[idx as usize]
        } else {
            right_pad[(idx as usize - n).min(half - 1)]
        };
        *slot = Complex::new(val, 0.0);
    }

    fft_in_place(&mut buf, false);
    for (b, &h) in buf.iter_mut().zip(hp_freq) {
        *b = b.mul(h);
    }
    fft_in_place(&mut buf, true);

    let mut best_amp = 0.0_f64;
    let mut best_frame = out_start;
    for (j, c) in buf[2 * half..2 * half + count].iter().enumerate() {
        let amp = c.re.abs();
        if amp > best_amp {
            best_amp = amp;
            best_frame = out_start + j;
        }
    }
    (best_amp, best_frame)
}

/// Runs overlap-save FFT convolution of `signal` and picks the quietest smooth continuation on each edge.
fn channel_peak(signal: &[f64], candidates: &EdgeCandidates, hp_freq: &[Complex], half: usize) -> (f64, usize) {
    let n = signal.len();
    let left_pads = candidates.left_pads(signal);
    let right_pads = candidates.right_pads(signal);

    // When the sound is shorter than twice the filter half-length, left and right zones overlap;
    // evaluate each candidate pair directly on the whole short slice.
    if n <= 2 * half {
        let mut best = (f64::INFINITY, 0usize);
        for lp in &left_pads {
            for rp in &right_pads {
                let res = edge_zone_peak(signal, lp, rp, hp_freq, half, 0, n);
                if res.0 < best.0 {
                    best = res;
                }
            }
        }
        return best;
    }

    // Interior `[half .. n - half]` does not depend on either boundary continuation.
    let fft_len = hp_freq.len();
    let kernel_len = 2 * half + 1;
    let step = fft_len - (kernel_len - 1);
    let mut buf = vec![Complex::default(); fft_len];
    let mut interior_amp = 0.0_f64;
    let mut interior_frame = half;

    let mut out_pos = half;
    let interior_end = n - half;
    while out_pos < interior_end {
        let count = (interior_end - out_pos).min(step);
        let in_start = out_pos - half;
        let fill_len = count + 2 * half;
        for (slot, &val) in buf[..fill_len].iter_mut().zip(&signal[in_start..in_start + fill_len]) {
            *slot = Complex::new(val, 0.0);
        }
        buf[fill_len..].fill(Complex::default());

        fft_in_place(&mut buf, false);
        for (b, &h) in buf.iter_mut().zip(hp_freq) {
            *b = b.mul(h);
        }
        fft_in_place(&mut buf, true);

        for (j, c) in buf[2 * half..2 * half + count].iter().enumerate() {
            let amp = c.re.abs();
            if amp > interior_amp {
                interior_amp = amp;
                interior_frame = out_pos + j;
            }
        }
        out_pos += count;
    }

    // On each edge zone, try every smooth continuation and take the quietest one.
    // A real click near an edge has no smooth continuation, so it stays at its true level.
    let mut left_best = (f64::INFINITY, 0usize);
    for lp in &left_pads {
        let res = edge_zone_peak(signal, lp, &right_pads[0], hp_freq, half, 0, half);
        if res.0 < left_best.0 {
            left_best = res;
        }
        if left_best.0 <= interior_amp || left_best.0 < 1e-6 {
            break;
        }
    }

    let mut right_best = (f64::INFINITY, n - half);
    for rp in &right_pads {
        let res = edge_zone_peak(signal, &left_pads[0], rp, hp_freq, half, n - half, n);
        if res.0 < right_best.0 {
            right_best = res;
        }
        if right_best.0 <= interior_amp.max(left_best.0) || right_best.0 < 1e-6 {
            break;
        }
    }

    let mut best = (interior_amp, interior_frame);
    if left_best.0 > best.0 {
        best = left_best;
    }
    if right_best.0 > best.0 {
        best = right_best;
    }
    best
}

/// Looks for a click in the sound of a [`crate::tracks::low_notes`] track, where nothing above 3 kHz is in the music.
/// Hears full level above 3 kHz, less and less from 3 kHz down to 2.2 kHz, and nothing below.
/// Takes the louder of left and right. The start and the end of `sound` are not jumps: what comes before and after is
/// taken as unknown, and not as silence, so cutting a piece out of a recording doesn't make a click. In return, a real
/// click in the first or last 10 ms can measure up to 2 dB too quiet, and on the first or last 3 frames up to 10 dB.
/// Cut at least 10 ms away from a jump, a start or a stop, and keep the notes under 1 kHz (5 times normal speed): the
/// ends of anything else can sound like a click that isn't there.
/// A sound shorter than 5 ms is too short to judge and gives `f64::NEG_INFINITY`, unless it holds a non-finite number,
/// which always gives `f64::INFINITY`.
/// What is measured doesn't depend on `rate`, from 44.1 to 96 kHz.
pub fn click(sound: &[Frame], rate: u32) -> Click {
    for (i, &[l, r]) in sound.iter().enumerate() {
        if !l.is_finite() || !r.is_finite() {
            return Click { db: f64::INFINITY, frame: i };
        }
    }
    if rate <= 6000 || (sound.len() as u64) * 200 < u64::from(rate) {
        return Click { db: f64::NEG_INFINITY, frame: 0 };
    }

    let (hp, half) = design_highpass(rate);
    let kernel_len = hp.len();
    let fft_len = (kernel_len * 4).next_power_of_two().max(4096);
    let mut hp_freq = vec![Complex::default(); fft_len];
    for (dst, &tap) in hp_freq.iter_mut().zip(&hp) {
        *dst = Complex::new(tap, 0.0);
    }
    fft_in_place(&mut hp_freq, false);

    let left: Vec<f64> = sound.iter().map(|f| f64::from(f[0])).collect();
    let right: Vec<f64> = sound.iter().map(|f| f64::from(f[1])).collect();

    let candidates = EdgeCandidates::new(sound.len(), half, rate);
    let (amp_l, frame_l) = channel_peak(&left, &candidates, &hp_freq, half);
    let (amp_r, frame_r) = channel_peak(&right, &candidates, &hp_freq, half);

    let (amp, frame) = if amp_l >= amp_r { (amp_l, frame_l) } else { (amp_r, frame_r) };
    let db = if amp > 0.0 { 20.0 * amp.log10() } else { f64::NEG_INFINITY };
    Click { db, frame }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks;

    #[test]
    fn clean_low_notes_floor_below_minus_100_db_at_all_rates() {
        for rate in [44_100, 48_000, 96_000] {
            let full = tracks::low_notes(rate, rate as usize);
            let c_full = click(&full, rate);
            assert!(c_full.db < -110.0, "rate {rate} full floor too high: {:.2} dB", c_full.db);

            let slice = &full[1234..full.len() - 2345];
            let c_slice = click(slice, rate);
            assert!(c_slice.db < -110.0, "rate {rate} slice floor too high: {:.2} dB", c_slice.db);

            let short = &full[5000..5000 + (rate as usize / 100)];
            let c_short = click(short, rate);
            assert!(c_short.db < -105.0, "rate {rate} 10ms slice floor too high: {:.2} dB", c_short.db);
            eprintln!(
                "click floor @ {rate}Hz: full={:.1} dB slice={:.1} dB 10ms={:.1} dB",
                c_full.db, c_slice.db, c_short.db
            );
        }
    }

    #[test]
    fn short_sound_and_non_finite_handling() {
        for rate in [44_100, 48_000, 96_000] {
            let music = tracks::low_notes(rate, 2000);
            for len in [0, 1, 2, 5, 39, (rate as usize / 200).saturating_sub(1)] {
                let c = click(&music[..len], rate);
                assert_eq!(c.db, f64::NEG_INFINITY, "rate {rate} len {len}: {c:?}");
            }
            assert_eq!(click(&[[0.0, f32::NAN]], rate).db, f64::INFINITY);
            assert_eq!(click(&[[f32::INFINITY, 0.0]], rate).db, f64::INFINITY);
        }
    }

    #[test]
    fn sweep_ends_after_blend_and_low_notes_speeds() {
        for rate in [44_100, 48_000, 96_000] {
            let n = rate as usize;
            let a = tracks::low_notes(rate, n);
            let b = tracks::low_notes(rate, n + 5000);
            let jump = n / 2;
            let len10 = (rate as usize) * 10 / 1000;
            let mut blended = a.clone();
            for i in 0..len10 {
                let u = i as f64 / len10 as f64;
                let t = (u * u * u * (u * (6.0 * u - 15.0) + 10.0)) as f32;
                let idx = jump - len10 + i;
                let other = b[idx + 3333];
                blended[idx] = [a[idx][0] * (1.0 - t) + other[0] * t, a[idx][1] * (1.0 - t) + other[1] * t];
            }
            blended[jump..].copy_from_slice(&b[jump + 3333..n + 3333]);

            // Sweep ending at every distance from 0 to 30 ms after the 10 ms blend.
            let mut worst_db = f64::NEG_INFINITY;
            for ms_after in 0..=30 {
                let end = jump + (rate as usize) * ms_after / 1000;
                let c = click(&blended[..end], rate);
                worst_db = worst_db.max(c.db);
                assert!(c.db < -80.0, "rate {rate} +{ms_after}ms after blend: {:.2} dB at {}", c.db, c.frame);
            }

            // Sweep playback speeds from 0.25x to 4.0x on low_notes.
            let mut worst_speed_db = f64::NEG_INFINITY;
            for speed in [0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0] {
                let src_rate = ((f64::from(rate) / speed).round() as u32).max(1);
                let fast = tracks::low_notes(src_rate, (rate as usize) / 2);
                let c = click(&fast, rate);
                worst_speed_db = worst_speed_db.max(c.db);
                assert!(c.db < -80.0, "rate {rate} speed {speed}x: {:.2} dB at {}", c.db, c.frame);
            }
            eprintln!(
                "click sweep @ {rate}Hz: worst_after_blend={worst_db:.1} dB worst_speed_0.25_to_4x={worst_speed_db:.1} dB"
            );
        }
    }

    #[test]
    fn smooth_10ms_blend_stays_quiet_while_2ms_linear_clicks() {
        let rate = 48_000;
        let n = rate as usize / 2;
        let a = tracks::low_notes(rate, n);
        let b = tracks::low_notes(rate, n + 4000);
        let jump = n / 2;

        let mut lin2 = a.clone();
        let len2 = (rate as usize) * 2 / 1000;
        for i in 0..len2 {
            let t = i as f32 / len2 as f32;
            let idx = jump - len2 + i;
            let other = b[idx + 3333];
            lin2[idx] = [a[idx][0] * (1.0 - t) + other[0] * t, a[idx][1] * (1.0 - t) + other[1] * t];
        }
        lin2[jump..].copy_from_slice(&b[jump + 3333..n + 3333]);
        let c_lin2 = click(&lin2, rate);
        assert!(c_lin2.db > -65.0, "2 ms linear blend should click: {:.2} dB", c_lin2.db);

        let mut smooth10 = a.clone();
        let len10 = (rate as usize) * 10 / 1000;
        for i in 0..len10 {
            let u = i as f64 / len10 as f64;
            let t = (u * u * u * (u * (6.0 * u - 15.0) + 10.0)) as f32;
            let idx = jump - len10 + i;
            let other = b[idx + 3333];
            smooth10[idx] = [a[idx][0] * (1.0 - t) + other[0] * t, a[idx][1] * (1.0 - t) + other[1] * t];
        }
        smooth10[jump..].copy_from_slice(&b[jump + 3333..n + 3333]);
        let c_smooth10 = click(&smooth10, rate);
        assert!(c_smooth10.db < -90.0, "10 ms smooth blend should be < -90 dB: {:.2} dB", c_smooth10.db);
    }

    #[test]
    fn detects_cut_step_wrong_frame_and_hole_everywhere() {
        let rate = 48_000;
        let n = rate as usize / 2;
        let base = tracks::low_notes(rate, n);
        let tol = (rate as usize) / 1000;

        let mut cut = base.clone();
        let jump_at = n / 2;
        let tail = tracks::low_notes(rate, n + 1234);
        cut[jump_at..].copy_from_slice(&tail[jump_at + 1234..n + 1234]);
        let c = click(&cut, rate);
        assert!(c.db > -20.0, "cut too quiet: {:.2} dB", c.db);
        assert!(c.frame.abs_diff(jump_at) <= tol, "cut frame {} vs {}", c.frame, jump_at);

        for pos in [1, 2, 10, 100, 200, 600, n / 2, n - 600, n - 200, n - 100, n - 10, n - 2, n - 1] {
            let mut stepped = base.clone();
            for f in &mut stepped[pos..] {
                f[0] += 0.001;
            }
            let c = click(&stepped, rate);
            assert!((-72.0..=-58.0).contains(&c.db), "step at {pos} wrong level: {:.2} dB (frame {})", c.db, c.frame);
            assert!(c.frame.abs_diff(pos) <= tol, "step at {pos} wrong frame: {}", c.frame);
        }

        for pos in [20, 100, 200, 600, n - 600, n - 200, n - 100, n - 20] {
            let mut edge_cut = base.clone();
            edge_cut[pos..].copy_from_slice(&tail[pos + 1234..n + 1234]);
            let c = click(&edge_cut, rate);
            assert!(c.db > -25.0, "edge cut at {pos} too quiet: {:.2} dB", c.db);
            assert!(c.frame.abs_diff(pos) <= tol, "edge cut at {pos} wrong frame: {} (db {:.2})", c.frame, c.db);
        }

        for pos in [0, 1, 5, 50, n / 2, n - 50, n - 5, n - 2, n - 1] {
            let mut spiked = base.clone();
            spiked[pos][1] += 0.001;
            let c = click(&spiked, rate);
            assert!((-64.0..=-58.0).contains(&c.db), "spike at {pos} wrong level: {:.2} dB (frame {})", c.db, c.frame);
            assert!(c.frame.abs_diff(pos) <= tol, "spike at {pos} wrong frame: {}", c.frame);
        }

        for pos in [1, 5, n / 2, n - 5, n - 2] {
            let mut holed = base.clone();
            let orig = holed[pos][0].abs().max(holed[pos][1].abs());
            if orig < 0.05 {
                continue;
            }
            holed[pos] = [0.0, 0.0];
            let expected_db = 20.0 * f64::from(orig).log10();
            let c = click(&holed, rate);
            assert!(
                (c.db - expected_db).abs() < 3.0,
                "hole at {pos}: got {:.2} dB, expected ~{:.2} dB",
                c.db,
                expected_db
            );
            assert!(c.frame.abs_diff(pos) <= tol, "hole at {pos} wrong frame: {}", c.frame);
        }
    }

    #[test]
    fn rate_independent_across_44k_48k_96k() {
        let mut step_dbs = Vec::new();
        let mut tone_dbs = Vec::new();
        for rate in [44_100, 48_000, 96_000] {
            let n = rate as usize / 4;
            let mut s = tracks::low_notes(rate, n);
            for f in &mut s[n / 2..] {
                f[0] += 0.001;
            }
            step_dbs.push(click(&s, rate).db);

            let tone = tracks::note(rate, n, 5000.0, 0.01);
            tone_dbs.push(click(&tone, rate).db);
        }
        let step_span = step_dbs.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - step_dbs.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(step_span < 1.5, "step dB varied too much across rates: {step_dbs:?}");
        for &db in &tone_dbs {
            assert!((db - (-40.0)).abs() < 0.8, "5 kHz -40 dB tone measured {db:.3} dB");
        }
    }

    #[test]
    fn damage_near_edge_never_quieter_than_middle() {
        let mut seed = 7u64;
        let mut next = || -> f64 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let u = ((seed >> 11) as f64) / ((1u64 << 53) as f64);
            2.0 * u - 1.0
        };
        for rate in [44_100, 48_000, 96_000] {
            let music = tracks::low_notes(rate, 40_000);
            for turn in 0..90 {
                let near = 1 + ((next().abs() * 399.0) as usize);
                let long = 1 + ((next().abs() * 59.0) as usize);
                let at = if turn % 2 == 0 { 15_000 + near } else { 20_000 - near - long };
                let height = 10.0_f64.powf((-10.0 - 50.0 * next().abs()) / 20.0);
                let mut sound = music.clone();
                match turn % 3 {
                    0 => sound[at][1] += height as f32,
                    1 => sound[at..at + long].fill([0.0, 0.0]),
                    _ => sound[at..at + long].iter_mut().for_each(|f| f[0] += (height * next()) as f32),
                }
                let cut = click(&sound[15_000..20_000], rate).db;
                let whole = click(&sound, rate).db;
                assert!(
                    cut > whole - 1.0,
                    "{rate} Hz turn {turn}: {cut:.1} dB at the end vs {whole:.1} dB in the middle"
                );
            }
        }
    }
}
