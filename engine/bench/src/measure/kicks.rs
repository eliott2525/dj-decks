//! Kick drum onset, level and residual measurement.
//!
//! Each channel is analysed independently using a short 15 ms full-band matched filter (short
//! enough to sit cleanly inside 20 ms loops without edge artifacts, while keeping the full body
//! and beater punch), iterative residual passes for quiet neighbours, a 2-kick split check for
//! overlapping close pairs (down to 1-2 ms), joint least-squares amplitude fitting and
//! Gauss-Newton onset refinement. Left and right kicks that agree within 0.02 ms merge into one
//! stereo kick; otherwise each side emits its own entry so a one-sided delay cannot hide.

use super::fft::{Complex, fft_in_place};
use crate::tracks::{KICK_DURATION, kick_sample};
use deck_core::Frame;
use std::f64::consts::PI;

/// Where a kick landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kick {
    /// Where it starts, in frames of the sound. Exact to 0.01 ms for a kick that wasn't changed.
    pub at: f64,
    /// How far left and right start from each other, in frames, with `at` in the middle. At most 0.02 ms: sides further
    /// apart are two kicks. 0 for a kick on one side only.
    pub apart: f64,
    /// Its level against the kick of [`crate::tracks::kicks`], in dB. 0 when it wasn't changed. When left and right
    /// differ, it is the side furthest from 0. A kick on one side only counts against the whole kick, so it is about
    /// 3 dB down.
    pub db: f64,
    /// What is left once all found kicks are taken away, against the kick itself, in dB. Below -60 dB for an unchanged
    /// kick. It looks from 5 ms before the kick to 5 ms before the next one, and at least until 80 ms after it. The first
    /// kick also counts what comes before it, and the last what comes after, so nothing in the sound can hide.
    pub rest: f64,
}

/// Detection floor (-22 dB) so -20 dB kicks are caught cleanly while hiss stays ignored.
const DETECT_THRESHOLD: f64 = 0.08;
/// Relative amplitude floor (-22 dB) kept after joint least-squares fitting.
const AMP_THRESHOLD: f64 = 0.08;
/// Left and right kicks within 0.02 ms merge into one stereo kick.
const STEREO_MERGE_SECONDS: f64 = 0.00002;
/// Short matched-filter window (20 ms) fits wholly inside 20 ms loops and truncated 20 ms recordings,
/// while spanning enough of the pitch sweep that a 1-cycle shift cannot beat the true onset even
/// when the first 3 ms are cut off.
const SHORT_TMPL_SECONDS: f64 = 0.020;
/// Minimum peak spacing within a single detection pass; closer neighbours are uncovered on the
/// next residual pass or by the 2-kick split check.
const PASS_MIN_SEP_SECONDS: f64 = 0.015;
/// Minimum spacing between distinct kicks across passes.
const MERGE_CLOSE_SECONDS: f64 = 0.0005;
/// Onset refinement window (first 20 ms) holds the sharp attack/punch and fits inside 20 ms loops.
const REFINE_WINDOW_SECONDS: f64 = 0.020;
/// Require at least 4 ms of a kick inside the recording so end-of-recording noise cannot blow up.
const MIN_VISIBLE_SECONDS: f64 = 0.004;
/// 4x oversampled cubic table gives < 1e-9 accuracy (far below f32 noise) with zero per-sample trig.
const OVERSAMPLE: usize = 4;
const LANCZOS_A: isize = 8;

/// Normalized Lanczos-8 interpolation of `data` at continuous index `x`.
fn lanczos_interp(data: &[f64], x: f64) -> f64 {
    let center = x.floor() as isize;
    let frac = x - center as f64;
    if frac.abs() < 1e-12 {
        return if (0..data.len() as isize).contains(&center) { data[center as usize] } else { 0.0 };
    }
    let a = LANCZOS_A as f64;
    let mut sum = 0.0;
    let mut weight_sum = 0.0;
    for k in (1 - LANCZOS_A)..=LANCZOS_A {
        let idx = center + k;
        if idx < 0 || idx as usize >= data.len() {
            continue;
        }
        let d = frac - k as f64;
        let px = PI * d;
        let w = (px.sin() / px) * ((px / a).sin() / (px / a));
        sum += data[idx as usize] * w;
        weight_sum += w;
    }
    if weight_sum > 0.0 { sum / weight_sum } else { 0.0 }
}

/// Refines a local peak in `data` around integer index `peak_idx` via golden-section search.
fn refine_corr_peak(data: &[f64], peak_idx: usize) -> (f64, f64) {
    let mut lo = (peak_idx as f64 - 1.5).max(0.0);
    let mut hi = (peak_idx as f64 + 1.5).min((data.len() - 1) as f64);
    let phi = 0.5 * (5.0_f64.sqrt() - 1.0);

    let mut x1 = hi - phi * (hi - lo);
    let mut x2 = lo + phi * (hi - lo);
    let mut f1 = lanczos_interp(data, x1);
    let mut f2 = lanczos_interp(data, x2);

    for _ in 0..32 {
        if f1 < f2 {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + phi * (hi - lo);
            f2 = lanczos_interp(data, x2);
        } else {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - phi * (hi - lo);
            f1 = lanczos_interp(data, x1);
        }
    }
    let x_best = 0.5 * (lo + hi);
    (x_best, lanczos_interp(data, x_best))
}

/// Single-channel kick template, oversampled cubic table, and precomputed 15 ms matched filter.
struct ChannelTemplate {
    rate: u32,
    speed: f64,
    len: usize,
    short_len: usize,
    energy: f64,
    fft_len: usize,
    /// 4x oversampled samples with 2 guard zeros on each side for branchless Catmull-Rom evaluation.
    table: Vec<f64>,
    /// Conjugated FFT of the first 15 ms of the kick, normalized by its energy.
    short_freq: Vec<Complex>,
    /// 2nd-difference beater-punch kernel over the first 6 ms, normalized by its energy.
    /// Rejects the 50-180 Hz body by ~70 dB so residual passes never trigger on smooth tail ghosts.
    punch_d2: Vec<f64>,
}

impl ChannelTemplate {
    fn new(channel: usize, rate: u32, speed: f64) -> Option<Self> {
        let rate_f = f64::from(rate);
        let len = ((KICK_DURATION / speed) * rate_f).ceil() as usize;
        if len < 4 {
            return None;
        }
        let short_len = ((SHORT_TMPL_SECONDS / speed) * rate_f).ceil().clamp(4.0, len as f64) as usize;

        let inner = len * OVERSAMPLE + 2;
        let mut table = vec![0.0_f64; inner + 4];
        let step_t = speed / (rate_f * OVERSAMPLE as f64);
        for (i, slot) in table[2..2 + inner].iter_mut().enumerate() {
            *slot = kick_sample(i as f64 * step_t)[channel];
        }

        let mut energy = 0.0_f64;
        for m in 0..len {
            let v = table[2 + m * OVERSAMPLE];
            energy += v * v;
        }
        if energy <= 0.0 {
            return None;
        }

        // Smaller FFT size for the 15 ms kernel makes correlation ~3x faster than a 200 ms kernel.
        let fft_len = (4 * short_len).next_power_of_two().max(4096);
        let mut s_freq = vec![Complex::default(); fft_len];
        let mut short_energy = 0.0_f64;
        for (m, slot) in s_freq[..short_len].iter_mut().enumerate() {
            let v = table[2 + m * OVERSAMPLE];
            *slot = Complex::new(v, 0.0);
            short_energy += v * v;
        }
        if short_energy <= 0.0 {
            return None;
        }
        fft_in_place(&mut s_freq, false);

        let inv_se = 1.0 / short_energy;
        let short_freq: Vec<Complex> = s_freq.iter().map(|c| Complex::new(c.re * inv_se, -c.im * inv_se)).collect();

        // 2nd finite difference over the first 6 ms attenuates the 50-180 Hz body by ~70 dB while
        // preserving the 2.2/2.75 kHz beater punch cleanly with zero FFT truncation leakage.
        let punch_len =
            ((0.006 / speed) * rate_f).ceil().clamp(8.0, (short_len.saturating_sub(2)).max(8) as f64) as usize;
        let mut punch_d2 = Vec::with_capacity(punch_len);
        let mut punch_e = 0.0_f64;
        for m in 1..=punch_len {
            let ym1 = table[2 + (m - 1) * OVERSAMPLE];
            let y0 = table[2 + m * OVERSAMPLE];
            let yp1 = table[2 + (m + 1) * OVERSAMPLE];
            let d2 = yp1 - 2.0 * y0 + ym1;
            punch_d2.push(d2);
            punch_e += d2 * d2;
        }
        if punch_e > 1e-18 {
            for v in &mut punch_d2 {
                *v /= punch_e;
            }
        } else {
            punch_d2.clear();
        }

        Some(Self { rate, speed, len, short_len, energy, fft_len, table, short_freq, punch_d2 })
    }

    /// Projected amplitude of the 2nd-difference beater punch in `signal` starting at `at`.
    fn punch_amp(&self, signal: &[f64], at: f64) -> f64 {
        if self.punch_d2.is_empty() {
            return 0.0;
        }
        let s0 = at.round().max(0.0) as usize;
        let max_m = self.punch_d2.len().min(signal.len().saturating_sub(s0 + 2));
        if max_m < 4 {
            return 0.0;
        }
        let mut sum = 0.0;
        for (i, &p) in self.punch_d2[..max_m].iter().enumerate() {
            let idx = s0 + i + 1;
            let d2 = signal[idx + 1] - 2.0 * signal[idx] + signal[idx - 1];
            sum += d2 * p;
        }
        sum
    }

    #[inline]
    fn eval_at(&self, frame_offset: f64) -> f64 {
        if frame_offset < 0.0 || frame_offset >= self.len as f64 {
            return 0.0;
        }
        let u = frame_offset * OVERSAMPLE as f64;
        let i = u as usize;
        let f = u - i as f64;
        let base = i + 2;
        let y0 = self.table[base - 1];
        let y1 = self.table[base];
        let y2 = self.table[base + 1];
        let y3 = self.table[base + 2];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * f + c2) * f + c1) * f + c0
    }

    #[inline]
    fn eval_with_deriv(&self, frame_offset: f64) -> (f64, f64) {
        if frame_offset < 0.0 || frame_offset >= self.len as f64 {
            return (0.0, 0.0);
        }
        let u = frame_offset * OVERSAMPLE as f64;
        let i = u as usize;
        let f = u - i as f64;
        let base = i + 2;
        let y0 = self.table[base - 1];
        let y1 = self.table[base];
        let y2 = self.table[base + 1];
        let y3 = self.table[base + 2];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        let val = ((c3 * f + c2) * f + c1) * f + c0;
        let deriv = ((3.0 * c3 * f + 2.0 * c2) * f + c1) * OVERSAMPLE as f64;
        (val, deriv)
    }

    /// Evaluates the normalized 15 ms matched-filter correlation for lags `0..signal.len()`.
    fn correlate_short(&self, signal: &[f64]) -> Vec<f64> {
        let n = signal.len();
        let m = self.short_len;
        let step = self.fft_len - (m - 1);
        let mut buf = vec![Complex::default(); self.fft_len];
        let mut out = vec![0.0_f64; n];

        let mut pos = 0usize;
        while pos < n {
            let count = (n - pos).min(step);
            let fill = (count + m - 1).min(n - pos);
            for (slot, &v) in buf[..fill].iter_mut().zip(&signal[pos..pos + fill]) {
                *slot = Complex::new(v, 0.0);
            }
            buf[fill..].fill(Complex::default());

            fft_in_place(&mut buf, false);
            for (b, &f) in buf.iter_mut().zip(&self.short_freq) {
                *b = b.mul(f);
            }
            fft_in_place(&mut buf, true);

            for (dst, src) in out[pos..pos + count].iter_mut().zip(&buf[..count]) {
                *dst = src.re;
            }
            pos += count;
        }
        out
    }
}

/// Solves a small linear system `a * x = b` via Gaussian elimination with partial pivoting.
fn solve_linear(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for col in 0..n {
        let mut piv = col;
        let mut best = a[col * n + col].abs();
        for row in (col + 1)..n {
            let v = a[row * n + col].abs();
            if v > best {
                best = v;
                piv = row;
            }
        }
        if best < 1e-18 || !best.is_finite() {
            return None;
        }
        if piv != col {
            for k in col..n {
                a.swap(col * n + k, piv * n + k);
            }
            b.swap(col, piv);
        }
        let diag = a[col * n + col];
        for row in (col + 1)..n {
            let factor = a[row * n + col] / diag;
            if factor == 0.0 {
                continue;
            }
            for k in col..n {
                a[row * n + k] -= factor * a[col * n + k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0_f64; n];
    for row in (0..n).rev() {
        let mut sum = b[row];
        for (off, &xk) in x[(row + 1)..n].iter().enumerate() {
            sum -= a[row * n + row + 1 + off] * xk;
        }
        x[row] = sum / a[row * n + row];
    }
    Some(x)
}

/// Jointly fits kick amplitudes by least squares on connected overlap clusters, clipped to `[0, signal.len())`.
/// Clipping each template to the recorded slice keeps truncated end kicks at 0 dB.
fn fit_amplitudes(signal: &[f64], tmpl: &ChannelTemplate, ats: &[f64]) -> Vec<f64> {
    let k = ats.len();
    if k == 0 {
        return Vec::new();
    }
    let n = signal.len();
    let m_f = tmpl.len as f64;
    let mut amps = vec![0.0_f64; k];

    let mut start = 0usize;
    while start < k {
        let mut end = start + 1;
        while end < k && ats[end] - ats[end - 1] < m_f {
            end += 1;
        }
        let c = end - start;
        let mut slices: Vec<(usize, Vec<f64>)> = Vec::with_capacity(c);
        for &at in &ats[start..end] {
            let s0 = at.ceil().max(0.0) as usize;
            let s1 = (at + m_f).ceil().min(n as f64).max(0.0) as usize;
            let mut vals = Vec::with_capacity(s1.saturating_sub(s0));
            for i in s0..s1 {
                vals.push(tmpl.eval_at(i as f64 - at));
            }
            slices.push((s0, vals));
        }

        let mut g = vec![0.0_f64; c * c];
        let mut rhs = vec![0.0_f64; c];
        for i in 0..c {
            let (si0, ref vi) = slices[i];
            let si1 = si0 + vi.len();
            rhs[i] = vi.iter().zip(&signal[si0..si1]).map(|(&tv, &xv)| tv * xv).sum();
            g[i * c + i] = vi.iter().map(|&tv| tv * tv).sum::<f64>() + 1e-18;

            for j in (i + 1)..c {
                let (sj0, ref vj) = slices[j];
                let sj1 = sj0 + vj.len();
                let o0 = si0.max(sj0);
                let o1 = si1.min(sj1);
                if o0 < o1 {
                    let dot: f64 =
                        vi[o0 - si0..o1 - si0].iter().zip(&vj[o0 - sj0..o1 - sj0]).map(|(&a, &b)| a * b).sum();
                    g[i * c + j] = dot;
                    g[j * c + i] = dot;
                }
            }
        }

        if let Some(sol) = solve_linear(g, rhs, c) {
            for (dst, val) in amps[start..end].iter_mut().zip(sol) {
                *dst = val;
            }
        } else {
            for (i, dst) in amps[start..end].iter_mut().enumerate() {
                let (si0, ref vi) = slices[i];
                let denom: f64 = vi.iter().map(|v| v * v).sum();
                if denom > 1e-18 {
                    let num: f64 = vi.iter().zip(&signal[si0..si0 + vi.len()]).map(|(a, b)| a * b).sum();
                    *dst = num / denom;
                }
            }
        }
        start = end;
    }
    amps
}

/// Subtracts all fitted kicks from `signal` to obtain the residual waveform.
fn compute_residual(signal: &[f64], tmpl: &ChannelTemplate, kicks: &[(f64, f64)]) -> Vec<f64> {
    let mut res = signal.to_vec();
    let n = res.len();
    let m_f = tmpl.len as f64;
    for &(at, amp) in kicks {
        let s0 = at.ceil().max(0.0) as usize;
        let s1 = (at + m_f).ceil().min(n as f64).max(0.0) as usize;
        for (off, slot) in res[s0..s1].iter_mut().enumerate() {
            *slot -= amp * tmpl.eval_at((s0 + off) as f64 - at);
        }
    }
    res
}

/// Runs Gauss-Newton refinement on a single kick `(at, amp)` against `target[s0..s1]`.
fn refine_one_kick(target: &[f64], s0: usize, tmpl: &ChannelTemplate, mut at: f64, mut amp: f64) -> (f64, f64, f64) {
    let init_at = at;
    let mut best_err = f64::INFINITY;
    for _iter in 0..5 {
        let mut g00 = 0.0;
        let mut g01 = 0.0;
        let mut g11 = 0.0;
        let mut b0 = 0.0;
        let mut b1 = 0.0;
        let mut err = 0.0;

        for (off, &y) in target.iter().enumerate() {
            let x = (s0 + off) as f64 - at;
            let (t_val, d_val) = tmpl.eval_with_deriv(x);
            let dt = -amp * d_val;
            let r = y - amp * t_val;
            err += r * r;
            g00 += t_val * t_val;
            g01 += t_val * dt;
            g11 += dt * dt;
            b0 += t_val * r;
            b1 += dt * r;
        }
        if err > best_err {
            break;
        }
        best_err = err;
        let det = g00 * g11 - g01 * g01;
        if det <= 1e-24 || !det.is_finite() {
            break;
        }
        let d_amp = (g11 * b0 - g01 * b1) / det;
        let d_at = (g00 * b1 - g01 * b0) / det;
        let step_at = d_at.clamp(-1.0, 1.0);
        let next_at = (at + step_at).clamp(init_at - 8.0, init_at + 8.0);
        let next_amp = (amp + d_amp).max(0.0);

        let mut next_err = 0.0;
        for (off, &y) in target.iter().enumerate() {
            let r = y - next_amp * tmpl.eval_at((s0 + off) as f64 - next_at);
            next_err += r * r;
        }
        if next_err < err {
            at = next_at;
            amp = next_amp;
            best_err = next_err;
            if step_at.abs() < 1e-6 && d_amp.abs() < 1e-7 {
                break;
            }
        } else {
            break;
        }
    }
    (at, amp, best_err)
}

/// Refines each kick's onset by Gauss-Newton on the attack + early body (`0..15 ms`),
/// comparing against both the isolated residual (`res + self`, exact for summed overlapping kicks)
/// and the raw signal (exact for cut-off loop laps where the prior kick's tail is absent),
/// then updates amplitudes on the full kick.
fn refine_kicks_gauss_newton(signal: &[f64], tmpl: &ChannelTemplate, kicks: &mut [(f64, f64)]) {
    if kicks.is_empty() {
        return;
    }
    let n = signal.len();
    let m_f = tmpl.len as f64;
    let win_f = ((REFINE_WINDOW_SECONDS / tmpl.speed) * f64::from(tmpl.rate)).min(m_f);

    let mut res = compute_residual(signal, tmpl, kicks);

    for _pass in 0..3 {
        let mut max_shift = 0.0_f64;
        for idx in 0..kicks.len() {
            let (at, amp) = kicks[idx];
            if amp <= 1e-6 {
                continue;
            }
            let next_gap = kicks.get(idx + 1).map(|&(next_at, _)| next_at - at).unwrap_or(win_f);
            let local_win = if next_gap > 0.0 && next_gap < win_f && next_gap >= tmpl.short_len as f64 {
                next_gap - 1.0
            } else {
                win_f
            };

            let old_s0 = at.ceil().max(0.0) as usize;
            let old_s1 = (at + m_f).ceil().min(n as f64).max(0.0) as usize;
            for (off, slot) in res[old_s0..old_s1].iter_mut().enumerate() {
                *slot += amp * tmpl.eval_at((old_s0 + off) as f64 - at);
            }

            let s0 = (at - 2.0).ceil().max(0.0) as usize;
            // A kick that starts before the recording is placed by its first 20 ms that can be heard.
            let s1 = (at.max(0.0) + local_win).min(at + m_f).ceil().min(n as f64).max(0.0) as usize;
            let (new_at, new_amp) = if s0 < s1 {
                let (a_res, g_res, err_res) = refine_one_kick(&res[s0..s1], s0, tmpl, at, amp);
                // If an earlier kick overlapped in the template model, also test raw `signal`
                // in case the earlier kick was cut off by a loop instead of summed.
                let has_prev_overlap = idx > 0 && at - kicks[idx - 1].0 < m_f;
                if has_prev_overlap {
                    let (a_raw, g_raw, err_raw) = refine_one_kick(&signal[s0..s1], s0, tmpl, at, amp);
                    if err_raw < 0.25 * err_res { (a_raw, g_raw) } else { (a_res, g_res) }
                } else {
                    (a_res, g_res)
                }
            } else {
                (at, amp)
            };
            max_shift = max_shift.max((new_at - at).abs());
            kicks[idx] = (new_at, new_amp);

            let new_s0 = new_at.ceil().max(0.0) as usize;
            let new_s1 = (new_at + m_f).ceil().min(n as f64).max(0.0) as usize;
            for (off, slot) in res[new_s0..new_s1].iter_mut().enumerate() {
                *slot -= new_amp * tmpl.eval_at((new_s0 + off) as f64 - new_at);
            }
        }
        if max_shift < 1e-5 {
            break;
        }
    }

    let ats: Vec<f64> = kicks.iter().map(|&(at, _)| at).collect();
    let amps = fit_amplitudes(signal, tmpl, &ats);
    for (k, amp) in kicks.iter_mut().zip(amps) {
        k.1 = amp;
    }
}

struct SplitKick {
    idx: usize,
    first: (f64, f64),
    second: (f64, f64),
}

/// Checks whether a kick with large local residual is actually two closely spaced overlapping kicks
/// (e.g. half-volume doubles 1-8 ms apart that blurred into one peak in the 15 ms matched filter).
/// Only accepts a split when residual energy drops by at least 75% (6 dB), so softened or
/// attack-cut single kicks never falsely split.
fn try_split_close_doubles(signal: &[f64], tmpl: &ChannelTemplate, kicks: &mut Vec<(f64, f64)>) -> bool {
    if kicks.is_empty() {
        return false;
    }
    let n = signal.len();
    let rate_f = f64::from(tmpl.rate);
    let m_f = tmpl.len as f64;
    let check_win = ((0.015 / tmpl.speed) * rate_f).min(m_f);
    let min_split_sep = (0.0005 / tmpl.speed) * rate_f;

    let res = compute_residual(signal, tmpl, kicks);
    let mut additions: Vec<SplitKick> = Vec::new();

    for (idx, &(at, amp)) in kicks.iter().enumerate() {
        let s0 = (at - 0.003 * rate_f).round().max(0.0) as usize;
        let s1 = (at + check_win).round().clamp(0.0, n as f64) as usize;
        if s1.saturating_sub(s0) < 16 {
            continue;
        }
        // Compute local residual energy vs this kick's own energy in `[s0..s1]`.
        let mut res_e = 0.0_f64;
        let mut kick_e = 0.0_f64;
        for (off, &rv) in res[s0..s1].iter().enumerate() {
            res_e += rv * rv;
            let kv = amp * tmpl.eval_at((s0 + off) as f64 - at);
            kick_e += kv * kv;
        }
        if kick_e <= 1e-18 || res_e < 0.02 * kick_e {
            continue;
        }

        // If the raw signal already matches a single kick cleanly here (e.g. a 20 ms loop lap
        // whose preceding kick was cut off rather than summed), never split it.
        let mut raw_dot = 0.0;
        let mut raw_te = 0.0;
        let mut raw_xe = 0.0;
        for (off, &xv) in signal[s0..s1].iter().enumerate() {
            let tv = tmpl.eval_at((s0 + off) as f64 - at);
            raw_dot += xv * tv;
            raw_te += tv * tv;
            raw_xe += xv * xv;
        }
        if raw_te > 1e-18 && raw_xe > 1e-18 && (raw_dot * raw_dot) / (raw_te * raw_xe) > 0.96 {
            continue;
        }

        // Reconstruct isolated target around this kick (`res + this kick`).
        let mut target = res[s0..s1].to_vec();
        for (off, slot) in target.iter_mut().enumerate() {
            *slot += amp * tmpl.eval_at((s0 + off) as f64 - at);
        }

        let mut best_err = res_e;
        let mut best_pair: Option<SplitKick> = None;

        // Try symmetric initial separations from 0.5 ms to 5 ms, then alternate 2-kick coordinate descent.
        for half_ms in [0.5, 1.0, 2.0, 3.5] {
            let d = (half_ms * 1e-3 / tmpl.speed) * rate_f;
            let mut a1 = (at - d).max(0.0);
            let mut a2 = (at + d).min((n - 1) as f64);
            let mut g1 = 0.5 * amp;
            let mut g2 = 0.5 * amp;

            for _ in 0..5 {
                // Fit linear amplitudes (g1, g2) jointly on `target`.
                let mut m00 = 1e-18;
                let mut m01 = 0.0;
                let mut m11 = 1e-18;
                let mut r0 = 0.0;
                let mut r1 = 0.0;
                for (off, &y) in target.iter().enumerate() {
                    let t1 = tmpl.eval_at((s0 + off) as f64 - a1);
                    let t2 = tmpl.eval_at((s0 + off) as f64 - a2);
                    m00 += t1 * t1;
                    m01 += t1 * t2;
                    m11 += t2 * t2;
                    r0 += t1 * y;
                    r1 += t2 * y;
                }
                let det = m00 * m11 - m01 * m01;
                if det <= 1e-24 {
                    break;
                }
                g1 = ((m11 * r0 - m01 * r1) / det).max(0.0);
                g2 = ((m00 * r1 - m01 * r0) / det).max(0.0);
                if g1 < AMP_THRESHOLD || g2 < AMP_THRESHOLD {
                    break;
                }

                // Refine a1 with kick 2 subtracted, then a2 with kick 1 subtracted.
                let mut sub1 = target.clone();
                for (off, slot) in sub1.iter_mut().enumerate() {
                    *slot -= g2 * tmpl.eval_at((s0 + off) as f64 - a2);
                }
                let (na1, ng1, _) = refine_one_kick(&sub1, s0, tmpl, a1, g1);
                a1 = na1;
                g1 = ng1;

                let mut sub2 = target.clone();
                for (off, slot) in sub2.iter_mut().enumerate() {
                    *slot -= g1 * tmpl.eval_at((s0 + off) as f64 - a1);
                }
                let (na2, ng2, _) = refine_one_kick(&sub2, s0, tmpl, a2, g2);
                a2 = na2;
                g2 = ng2;
            }

            if g1 < AMP_THRESHOLD || g2 < AMP_THRESHOLD || (a2 - a1).abs() < min_split_sep {
                continue;
            }
            let err: f64 = target
                .iter()
                .enumerate()
                .map(|(off, &y)| {
                    let r = y - g1 * tmpl.eval_at((s0 + off) as f64 - a1) - g2 * tmpl.eval_at((s0 + off) as f64 - a2);
                    r * r
                })
                .sum();
            if err < best_err {
                best_err = err;
                let (first, second) = if a1 <= a2 { ((a1, g1), (a2, g2)) } else { ((a2, g2), (a1, g1)) };
                best_pair = Some(SplitKick { idx, first, second });
            }
        }

        // Accept split only when it eliminates at least 75% (6 dB) of the local residual energy
        // AND leaves a genuinely clean 2-kick fit (< 5% of kick energy).
        if best_err < 0.25 * res_e
            && best_err < 0.05 * kick_e
            && let Some(split) = best_pair
        {
            additions.push(split);
        }
    }

    if additions.is_empty() {
        return false;
    }

    let mut next_kicks = Vec::with_capacity(kicks.len() + additions.len());
    let mut add_iter = additions.into_iter().peekable();
    for (idx, &orig) in kicks.iter().enumerate() {
        if let Some(split) = add_iter.peek()
            && split.idx == idx
        {
            next_kicks.push(split.first);
            next_kicks.push(split.second);
            add_iter.next();
        } else {
            next_kicks.push(orig);
        }
    }
    next_kicks.sort_by(|a, b| a.0.total_cmp(&b.0));
    *kicks = next_kicks;
    true
}

/// Cosine similarity between `signal[at..at + short_len]` and the 15 ms kick template.
/// Real kicks (even quiet -20 dB ones or softened ones) match with high similarity, while
/// residual tail ringing from a cut kick scores low.
fn short_cosine_sim(signal: &[f64], tmpl: &ChannelTemplate, at: f64) -> f64 {
    let n = signal.len();
    let s0 = at.ceil().max(0.0) as usize;
    let s1 = (at + tmpl.short_len as f64).ceil().min(n as f64).max(0.0) as usize;
    if s0 >= s1 {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut te = 0.0;
    let mut xe = 0.0;
    for (off, &xv) in signal[s0..s1].iter().enumerate() {
        let tv = tmpl.eval_at((s0 + off) as f64 - at);
        dot += xv * tv;
        te += tv * tv;
        xe += xv * xv;
    }
    if te <= 1e-18 || xe <= 1e-18 { 0.0 } else { dot / (te * xe).sqrt() }
}

struct PeakConfig {
    min_sep: usize,
    existing_sep: f64,
    max_idx: usize,
    min_cos: f64,
    require_punch: bool,
    /// Suppress quieter neighbours within this window until louder kicks are subtracted on the next pass.
    gate_win: usize,
}

/// Extracts well-separated local maxima from `corr` in one pass, rejecting candidates whose local
/// waveform does not resemble a kick (e.g. residual tail ringing after subtracting a cut kick).
fn pick_peaks(corr: &[f64], signal: &[f64], tmpl: &ChannelTemplate, existing: &[f64], cfg: &PeakConfig) -> Vec<f64> {
    let limit = corr.len().min(cfg.max_idx);
    if limit == 0 {
        return Vec::new();
    }
    let mut raw: Vec<(usize, f64)> = Vec::new();
    for i in 0..limit {
        let v = corr[i];
        if v < DETECT_THRESHOLD {
            continue;
        }
        let left_ok = i == 0 || v >= corr[i - 1];
        let right_ok = i + 1 == corr.len() || v > corr[i + 1];
        if left_ok && right_ok {
            raw.push((i, v));
        }
    }
    raw.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chosen: Vec<(usize, f64, f64)> = Vec::new();
    for &(idx, peak_v) in &raw {
        if existing.iter().any(|&ex| (idx as f64 - ex).abs() < cfg.existing_sep) {
            continue;
        }
        if chosen.iter().any(|&(c_idx, _, _)| c_idx.abs_diff(idx) < cfg.min_sep) {
            continue;
        }
        if cfg.gate_win > 0 {
            let local_max = chosen
                .iter()
                .filter(|&&(c_idx, _, _)| c_idx.abs_diff(idx) < cfg.gate_win)
                .map(|&(_, _, cv)| cv)
                .fold(0.0_f64, f64::max);
            if peak_v < 0.5 * local_max {
                continue;
            }
        }
        let (at, _) = refine_corr_peak(corr, idx);
        if short_cosine_sim(signal, tmpl, at) < cfg.min_cos {
            continue;
        }
        if cfg.require_punch && tmpl.punch_amp(signal, at) < 0.35 * peak_v {
            continue;
        }
        chosen.push((idx, at, peak_v));
    }

    chosen.into_iter().map(|(_, at, _)| at).collect()
}

/// Checks if the recording begins mid-kick (an abrupt nonzero value at frame 0), and returns
/// the negative onset frame if a start-cut kick matches cleanly.
fn detect_start_cut_kick(signal: &[f64], tmpl: &ChannelTemplate) -> Option<f64> {
    let n = signal.len();
    if n < 16 {
        return None;
    }
    // A kick starting at frame >= 0 begins at 0.0 with a smooth 0.5 ms ramp, so frames 0..4 stay tiny.
    let head_peak = signal[..4].iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
    if head_peak < 0.02 {
        return None;
    }
    let rate_f = f64::from(tmpl.rate);
    let max_neg = ((0.030 / tmpl.speed) * rate_f).round().min((tmpl.len - 1) as f64) as isize;
    let mut best_cos = 0.0_f64;
    let mut best_lag = 0isize;
    for lag in -max_neg..0 {
        let s1 = (lag + tmpl.len as isize).min(n as isize) as usize;
        if s1 < 16 {
            continue;
        }
        let mut dot = 0.0;
        let mut te = 0.0;
        let mut xe = 0.0;
        for (i, &xv) in signal[..s1].iter().enumerate() {
            let tv = tmpl.eval_at(i as f64 - lag as f64);
            dot += xv * tv;
            te += tv * tv;
            xe += xv * xv;
        }
        if te > 0.1 * tmpl.energy && xe > 1e-12 {
            let cos_sim = dot / (te * xe).sqrt();
            let amp = dot / te;
            if cos_sim > best_cos && amp >= AMP_THRESHOLD {
                best_cos = cos_sim;
                best_lag = lag;
            }
        }
    }
    if best_lag < 0 && best_cos > 0.65 { Some(best_lag as f64) } else { None }
}

/// Finds all kicks on a single channel (left or right).
fn find_channel_kicks(signal: &[f64], tmpl: &ChannelTemplate) -> Vec<(f64, f64)> {
    let n = signal.len();
    if n == 0 {
        return Vec::new();
    }
    let rate_f = f64::from(tmpl.rate);
    let min_vis = ((MIN_VISIBLE_SECONDS / tmpl.speed) * rate_f).round().max(4.0) as usize;
    if n < min_vis {
        return Vec::new();
    }
    let max_idx = n - min_vis + 1;
    let pass_sep = ((PASS_MIN_SEP_SECONDS / tmpl.speed) * rate_f).round().max(4.0) as usize;
    let merge_close = (MERGE_CLOSE_SECONDS * rate_f / tmpl.speed).max(1.0);

    let mut kicks: Vec<(f64, f64)> = Vec::new();
    let mut residual = signal.to_vec();

    // If the recording starts abruptly mid-kick, lock onto that start-cut kick first so its tail
    // does not spawn a false peak a few milliseconds into the recording.
    if let Some(neg_at) = detect_start_cut_kick(signal, tmpl) {
        let amps = fit_amplitudes(signal, tmpl, &[neg_at]);
        if amps[0] >= AMP_THRESHOLD {
            kicks.push((neg_at, amps[0]));
            refine_kicks_gauss_newton(signal, tmpl, &mut kicks);
            kicks.retain(|&(_, amp)| amp >= AMP_THRESHOLD);
            residual = compute_residual(signal, tmpl, &kicks);
        }
    }

    // Multi-pass detection on the shrinking residual: Pass 1 finds every kick >= 15 ms apart
    // (including 20 ms loops), and subsequent passes uncover quieter neighbours (e.g. -10 dB at
    // 8..74 ms) once louder kicks are subtracted.
    for round in 0..6 {
        let res_peak = residual.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
        if res_peak < 0.02 {
            break;
        }
        let corr = tmpl.correlate_short(&residual);
        let existing_ats: Vec<f64> = kicks.iter().map(|&(at, _)| at).collect();
        let cfg = PeakConfig {
            min_sep: pass_sep,
            existing_sep: if round == 0 { merge_close } else { (0.006 / tmpl.speed) * rate_f },
            max_idx,
            min_cos: if round == 0 { 0.45 } else { 0.65 },
            require_punch: round > 0,
            gate_win: if round == 0 { ((0.080 / tmpl.speed) * rate_f).round() as usize } else { 0 },
        };
        let new_ats = pick_peaks(&corr, &residual, tmpl, &existing_ats, &cfg);
        if new_ats.is_empty() {
            break;
        }

        let mut all_ats = existing_ats;
        all_ats.extend(new_ats);
        all_ats.sort_by(f64::total_cmp);
        all_ats.dedup_by(|b, a| (*b - *a).abs() < merge_close);

        let amps = fit_amplitudes(signal, tmpl, &all_ats);
        let kept_ats: Vec<f64> =
            all_ats.into_iter().zip(amps).filter(|&(_, amp)| amp >= AMP_THRESHOLD).map(|(at, _)| at).collect();
        if kept_ats.len() <= kicks.len() {
            break;
        }

        let clean_amps = fit_amplitudes(signal, tmpl, &kept_ats);
        let mut kept: Vec<(f64, f64)> =
            kept_ats.into_iter().zip(clean_amps).filter(|&(_, amp)| amp >= AMP_THRESHOLD).collect();

        refine_kicks_gauss_newton(signal, tmpl, &mut kept);
        kept.retain(|&(_, amp)| amp >= AMP_THRESHOLD);
        kept.sort_by(|a, b| a.0.total_cmp(&b.0));

        let prev_len = kicks.len();
        kicks = kept;
        residual = compute_residual(signal, tmpl, &kicks);
        if kicks.len() <= prev_len {
            break;
        }
    }

    // Split any single detected peak that hides two closely overlapping kicks (e.g. 2 ms apart).
    if try_split_close_doubles(signal, tmpl, &mut kicks) {
        refine_kicks_gauss_newton(signal, tmpl, &mut kicks);
        kicks.retain(|&(_, amp)| amp >= AMP_THRESHOLD);
        kicks.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    kicks
}

/// A kick on one side: where it starts, and how loud it is.
type Side = (f64, f64);

/// Computes `Kick::rest` in dB for the window `from..until` around a kick, in frames, against the energy of that kick
/// itself inside the same window.
fn rest_db(
    res_l: &[f64],
    res_r: &[f64],
    tmpl_l: &ChannelTemplate,
    tmpl_r: &ChannelTemplate,
    (from, until): (f64, f64),
    left_kick: Option<Side>,
    right_kick: Option<Side>,
) -> f64 {
    let n = res_l.len();
    let w0 = from.round().max(0.0) as usize;
    let w1 = until.round().clamp(0.0, n as f64) as usize;
    if w0 >= w1 {
        return f64::NEG_INFINITY;
    }

    let mut res_e = 0.0_f64;
    for (&rl, &rr) in res_l[w0..w1].iter().zip(&res_r[w0..w1]) {
        res_e += rl * rl + rr * rr;
    }

    let mut kick_e = 0.0_f64;
    if let Some((at_l, amp_l)) = left_kick {
        for i in w0..w1 {
            let v = amp_l * tmpl_l.eval_at(i as f64 - at_l);
            kick_e += v * v;
        }
    }
    if let Some((at_r, amp_r)) = right_kick {
        for i in w0..w1 {
            let v = amp_r * tmpl_r.eval_at(i as f64 - at_r);
            kick_e += v * v;
        }
    }

    if res_e <= 0.0 {
        f64::NEG_INFINITY
    } else if kick_e <= 0.0 {
        f64::INFINITY
    } else {
        10.0 * (res_e / kick_e).log10()
    }
}

/// Every kick in the sound of a [`crate::tracks::kicks`] track, in order. It finds them without being told where they
/// should be, so a kick that is missing, doubled or far too late can't hide. `speed` is how fast the track was played:
/// 1.0 is normal, and a kick played faster is shorter and higher. Outside 0.1 to 10 it finds nothing.
/// Left and right are measured apart: kicks that agree within 0.02 ms merge into one, and kicks that don't each appear
/// in the list.
///
/// Level and rest are exact for whole kicks at least 80 ms apart. A kick cut short by the next one, as in a very short
/// loop, still has the right count and place, but its level is approximate. Two kicks less than 15 ms apart can come
/// out as more than two, and never as one.
pub fn kicks(sound: &[Frame], rate: u32, speed: f64) -> Vec<Kick> {
    if sound.is_empty() || rate == 0 || !(0.1..=10.0).contains(&speed) {
        return Vec::new();
    }
    if sound.iter().any(|&[l, r]| !l.is_finite() || !r.is_finite()) {
        return Vec::new();
    }

    let Some(tmpl_l) = ChannelTemplate::new(0, rate, speed) else {
        return Vec::new();
    };
    let Some(tmpl_r) = ChannelTemplate::new(1, rate, speed) else {
        return Vec::new();
    };

    let left: Vec<f64> = sound.iter().map(|f| f64::from(f[0])).collect();
    let right: Vec<f64> = sound.iter().map(|f| f64::from(f[1])).collect();

    let found_l = find_channel_kicks(&left, &tmpl_l);
    let found_r = find_channel_kicks(&right, &tmpl_r);

    let res_l = compute_residual(&left, &tmpl_l, &found_l);
    let res_r = compute_residual(&right, &tmpl_r, &found_r);

    // Pair left and right kicks that agree within 0.02 ms, closest pairs first.
    let merge_tol = STEREO_MERGE_SECONDS * f64::from(rate);
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (li, &(at_l, _)) in found_l.iter().enumerate() {
        for (ri, &(at_r, _)) in found_r.iter().enumerate() {
            let diff = (at_l - at_r).abs();
            if diff <= merge_tol {
                pairs.push((diff, li, ri));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut used_l = vec![false; found_l.len()];
    let mut used_r = vec![false; found_r.len()];
    // Each kick with what was found on its left and on its right: where, and how loud.
    let mut out: Vec<(Kick, Option<Side>, Option<Side>)> = Vec::new();
    let total_e = tmpl_l.energy + tmpl_r.energy;

    for &(_, li, ri) in &pairs {
        if used_l[li] || used_r[ri] {
            continue;
        }
        used_l[li] = true;
        used_r[ri] = true;
        let ((at_l, amp_l), (at_r, amp_r)) = (found_l[li], found_r[ri]);
        let (db_l, db_r) = (20.0 * amp_l.log10(), 20.0 * amp_r.log10());
        let db = if db_l.abs() > db_r.abs() { db_l } else { db_r };
        let kick = Kick { at: at_l.midpoint(at_r), apart: (at_l - at_r).abs(), db, rest: 0.0 };
        out.push((kick, Some(found_l[li]), Some(found_r[ri])));
    }

    // A kick without a partner within 0.02 ms: the other side is missing, so the level of the whole kick drops.
    let alone = |at: f64, amp: f64, energy: f64| {
        let db = 10.0 * (energy * amp * amp / total_e).log10();
        Kick { at, apart: 0.0, db, rest: 0.0 }
    };
    for (&(at, amp), _) in found_l.iter().zip(&used_l).filter(|(_, used)| !**used) {
        out.push((alone(at, amp, tmpl_l.energy), Some((at, amp)), None));
    }
    for (&(at, amp), _) in found_r.iter().zip(&used_r).filter(|(_, used)| !**used) {
        out.push((alone(at, amp, tmpl_r.energy), None, Some((at, amp))));
    }
    out.sort_by(|a, b| a.0.at.total_cmp(&b.0.at));

    let frames = |seconds: f64| seconds * f64::from(rate);
    (0..out.len())
        .map(|i| {
            let (kick, left_kick, right_kick) = out[i];
            let from = if i == 0 { 0.0 } else { kick.at - frames(0.005) };
            let next = out.get(i + 1).map_or(f64::INFINITY, |next| next.0.at - frames(0.005));
            let window = (from, next.max(kick.at + frames(0.080)));
            let rest = rest_db(&res_l, &res_r, &tmpl_l, &tmpl_r, window, left_kick, right_kick);
            Kick { rest, ..kick }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks;

    #[test]
    fn unchanged_kicks_exact_to_0_01_ms_0_db_and_quiet_rest() {
        for rate in [44_100, 48_000, 96_000] {
            let rate_f = f64::from(rate);
            let ats = [0.25 * rate_f + 0.37, 0.75 * rate_f + 0.83, 1.25 * rate_f + 0.12];
            let sound = tracks::kicks(rate, 2 * rate as usize, &ats);
            let found = kicks(&sound, rate, 1.0);
            assert_eq!(found.len(), ats.len(), "rate {rate}: {found:?}");
            for (got, &want) in found.iter().zip(&ats) {
                let err_ms = (got.at - want).abs() / rate_f * 1000.0;
                assert!(err_ms < 0.005, "rate {rate}: err {err_ms:.5} ms (got {}, want {want})", got.at);
                assert!(got.db.abs() < 0.05, "rate {rate}: db = {:.4}", got.db);
                assert!(got.rest < -60.0, "rate {rate}: rest = {:.2} dB", got.rest);
            }
        }
    }

    #[test]
    fn close_kicks_2_ms_apart_and_minus_10_db_doubles() {
        let rate = 48_000;

        // Two half-volume kicks 2 ms apart must not merge into one.
        let early = tracks::kicks(rate, 12_000, &[1000.0]);
        let late = tracks::kicks(rate, 12_000, &[1096.0]);
        let mix: Vec<Frame> =
            early.iter().zip(&late).map(|(a, b)| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]).collect();
        let found = kicks(&mix, rate, 1.0);
        assert_eq!(found.len(), 2, "2 ms pair: {found:?}");
        assert!((found[0].at - 1000.0).abs() < 0.5 && (found[1].at - 1096.0).abs() < 0.5, "{found:?}");

        // Second kick at -10 dB at distances from 8 to 80 ms across 44.1 and 48 kHz.
        let gain = 10.0_f32.powf(-10.0 / 20.0);
        for r in [44_100, 48_000] {
            let rf = f64::from(r);
            for apart_ms in [8.0, 12.0, 20.0, 30.0, 50.0, 70.0, 80.0] {
                let a = tracks::kicks(r, r as usize, &[5000.0]);
                let b = tracks::kicks(r, r as usize, &[5000.0 + apart_ms * 1e-3 * rf]);
                let s: Vec<Frame> = a.iter().zip(&b).map(|(x, y)| [x[0] + gain * y[0], x[1] + gain * y[1]]).collect();
                let f = kicks(&s, r, 1.0);
                assert_eq!(f.len(), 2, "{r} Hz {apart_ms} ms -10 dB double: {f:?}");
            }
        }
    }

    #[test]
    fn one_sided_delay_and_missing_side() {
        for rate in [44_100, 48_000, 96_000] {
            let rate_f = f64::from(rate);
            let a = tracks::kicks(rate, rate as usize, &[5000.0]);
            let b = tracks::kicks(rate, rate as usize, &[5000.0 + 0.0003 * rate_f]);
            let delayed_r: Vec<Frame> = a.iter().zip(&b).map(|(x, y)| [x[0], y[1]]).collect();
            let f = kicks(&delayed_r, rate, 1.0);
            assert_eq!(f.len(), 2, "{rate} Hz: 0.3 ms right delay should emit two kicks: {f:?}");

            // Missing right side shows in db (~ -3 dB).
            let only_l: Vec<Frame> = a.iter().map(|&[l, _]| [l, 0.0]).collect();
            let fl = kicks(&only_l, rate, 1.0);
            assert_eq!(fl.len(), 1, "{rate} Hz only left: {fl:?}");
            assert!(fl[0].db < -2.0, "{rate} Hz only left db should show missing side: {:?}", fl[0]);
        }
    }

    #[test]
    fn rest_exposes_cut_attack_softening_and_quiet_ghost() {
        let rate = 48_000;
        let rate_f = f64::from(rate);
        let clean = tracks::kicks(rate, rate as usize, &[5000.0]);

        // First 3 ms cut off.
        let mut cut3 = clean.clone();
        let cut_len = (0.003 * rate_f).round() as usize;
        cut3[5000..5000 + cut_len].fill([0.0, 0.0]);
        let fc = kicks(&cut3, rate, 1.0);
        assert_eq!(fc.len(), 1, "cut 3 ms: {fc:?}");
        assert!(fc[0].rest > -20.0, "cut 3 ms should show in rest: {:?}", fc[0]);

        // Softened kick (1-pole lowpass).
        let mut soft = vec![[0.0_f32; 2]; clean.len()];
        let mut st = [0.0_f32; 2];
        for (dst, &src) in soft.iter_mut().zip(&clean) {
            st[0] += 0.05 * (src[0] - st[0]);
            st[1] += 0.05 * (src[1] - st[1]);
            *dst = st;
        }
        let fs = kicks(&soft, rate, 1.0);
        assert_eq!(fs.len(), 1, "softened: {fs:?}");
        assert!(fs[0].rest > -30.0, "softened kick should show in rest: {:?}", fs[0]);

        // Quiet ghost kick (-30 dB, below detection threshold) 25 ms later shows in rest.
        let ghost = tracks::kicks(rate, rate as usize, &[5000.0 + 0.025 * rate_f]);
        let g = 10.0_f32.powf(-30.0 / 20.0);
        let with_ghost: Vec<Frame> =
            clean.iter().zip(&ghost).map(|(x, y)| [x[0] + g * y[0], x[1] + g * y[1]]).collect();
        let fg = kicks(&with_ghost, rate, 1.0);
        assert_eq!(fg.len(), 1, "ghost kick: {fg:?}");
        assert!(fg[0].rest > -35.0 && fg[0].rest < -25.0, "ghost kick rest = {:?}", fg[0]);
        eprintln!(
            "kick rest: clean={:.1} dB cut3ms={:.1} dB soft={:.1} dB ghost-30dB={:.1} dB",
            kicks(&clean, rate, 1.0)[0].rest,
            fc[0].rest,
            fs[0].rest,
            fg[0].rest
        );
    }

    #[test]
    fn truncated_end_keeps_level_and_short_20ms_laps_find_all_ten() {
        let rate = 48_000;
        let sound = tracks::kicks(rate, 12_000, &[1000.0]);
        let trunc = kicks(&sound[..1960], rate, 1.0);
        assert_eq!(trunc.len(), 1, "{trunc:?}");
        assert!(trunc[0].db.abs() < 0.05, "20 ms truncated db: {:?}", trunc[0]);

        let lap = tracks::kicks(rate, 960, &[0.0]);
        let laps = kicks(&lap.repeat(10), rate, 1.0);
        assert_eq!(laps.len(), 10, "10 x 20ms laps: {laps:?}");
        for (i, k) in laps.iter().enumerate() {
            assert!((k.at - (960 * i) as f64).abs() <= 4.8, "lap {i}: {k:?}");
        }
    }

    #[test]
    fn speed_scaled_and_start_cut_kicks() {
        let rate = 48_000;
        let rate_f = f64::from(rate);
        let speed = 1.08;
        let true_out_at = 12_000.4;
        let mut played = vec![[0.0_f32; 2]; rate as usize];
        for (i, slot) in played.iter_mut().enumerate() {
            let t = speed * (i as f64 - true_out_at) / rate_f;
            let [l, r] = kick_sample(t);
            *slot = [l as f32, r as f32];
        }
        let found = kicks(&played, rate, speed);
        assert_eq!(found.len(), 1);
        let err_ms = (found[0].at - true_out_at).abs() / rate_f * 1000.0;
        assert!(err_ms < 0.005, "speed {speed} err {err_ms:.5} ms");
        assert!(found[0].db.abs() < 0.05, "speed {speed} db {:.4}", found[0].db);
        assert!(found[0].rest < -60.0, "speed {speed} rest {:.2}", found[0].rest);

        // Start-cut kick (-5 ms).
        let cut_at = -240.37;
        let cut = tracks::kicks(rate, rate as usize, &[cut_at]);
        let fc = kicks(&cut, rate, 1.0);
        assert_eq!(fc.len(), 1, "start-cut: {fc:?}");
        let err_ms = (fc[0].at - cut_at).abs() / rate_f * 1000.0;
        assert!(err_ms < 0.05, "start-cut err {err_ms:.4} ms");
    }

    #[test]
    fn silence_gives_no_kicks() {
        let silent = vec![[0.0_f32; 2]; 48_000];
        assert!(kicks(&silent, 48_000, 1.0).is_empty());
    }
}
