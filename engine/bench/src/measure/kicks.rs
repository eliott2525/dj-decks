//! Kick drum onset and level measurement via FFT matched filtering and iterative matching pursuit.

use super::fft::{Complex, fft_in_place};
use crate::tracks::{KICK_DURATION, kick_sample};
use deck_core::Frame;
use std::f64::consts::PI;

/// Where a kick landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kick {
    /// Where it starts, in frames of the sound. Exact to 0.01 ms for a kick that wasn't changed.
    pub at: f64,
    /// Its level against the kick of [`crate::tracks::kicks`], in dB. 0 when it wasn't changed.
    pub db: f64,
}

/// Base normalized correlation threshold (-20 dB) for well-separated kicks.
const BASE_THRESHOLD: f64 = 0.10;
/// Kicks closer than 75 ms to an already-detected kick must have a strong residual peak so
/// smeared single kicks (e.g. from key lock) are not miscounted as doubled kicks.
const CLOSE_WINDOW_SECONDS: f64 = 0.075;
const CLOSE_REL_THRESHOLD: f64 = 0.35;
const CLOSE_ABS_THRESHOLD: f64 = 0.25;
const LANCZOS_A: isize = 8;
const LANCZOS_TAPS: usize = (2 * LANCZOS_A) as usize;

/// Precomputes normalized Lanczos-8 weights for a fractional offset `frac` in `[0, 1)`.
fn lanczos_weights(frac: f64) -> [f64; LANCZOS_TAPS] {
    let mut weights = [0.0_f64; LANCZOS_TAPS];
    if frac.abs() < 1e-12 {
        weights[(LANCZOS_A - 1) as usize] = 1.0;
        return weights;
    }
    let a = LANCZOS_A as f64;
    let mut w_sum = 0.0;
    for (slot, k) in weights.iter_mut().zip((1 - LANCZOS_A)..=LANCZOS_A) {
        let d = frac - k as f64;
        let px = PI * d;
        let w = (px.sin() / px) * ((px / a).sin() / (px / a));
        *slot = w;
        w_sum += w;
    }
    if w_sum > 0.0 {
        for slot in &mut weights {
            *slot /= w_sum;
        }
    }
    weights
}

/// Evaluates the normalized Lanczos-8 windowed sinc interpolation of `data` at continuous index `x`.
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

fn interp_prefix(prefix: &[f64], x: f64) -> f64 {
    let max_i = prefix.len() - 1;
    let clamped = x.clamp(0.0, max_i as f64);
    let i = clamped.floor() as usize;
    if i >= max_i {
        return prefix[max_i];
    }
    let frac = clamped - i as f64;
    prefix[i] + frac * (prefix[i + 1] - prefix[i])
}

/// Evaluates the fraction of template energy that falls inside `[0, sound_len)` for a kick at `at`.
fn visible_energy_ratio(prefix_energy: &[f64], total_energy: f64, at: f64, sound_len: usize) -> f64 {
    let m = (prefix_energy.len() - 1) as f64;
    let lo = (-at).clamp(0.0, m);
    let hi = (sound_len as f64 - at).clamp(0.0, m);
    if lo >= hi {
        return 0.0;
    }
    (interp_prefix(prefix_energy, hi) - interp_prefix(prefix_energy, lo)) / total_energy
}

/// Refines a peak near integer index `peak_idx` in `corr` using golden-section search.
/// For kicks cut by the start or end of `sound`, maximizes the Cauchy-Schwarz score so the
/// decaying envelope does not bias the onset, while still returning the unnormalized amplitude.
fn refine_peak(
    corr: &[f64],
    peak_idx: usize,
    offset: usize,
    sound_len: usize,
    prefix_energy: &[f64],
    total_energy: f64,
) -> (f64, f64) {
    let m = prefix_energy.len() - 1;
    let approx_at = peak_idx as isize - offset as isize;
    let is_cut = approx_at < 2 || approx_at + m as isize + 2 > sound_len as isize;

    let score = |x: f64| -> f64 {
        let c = lanczos_interp(corr, x);
        if !is_cut {
            return c;
        }
        let at = x - offset as f64;
        let vis = visible_energy_ratio(prefix_energy, total_energy, at, sound_len);
        if vis > 1e-6 { c / vis.sqrt() } else { 0.0 }
    };

    let mut center = peak_idx;
    if is_cut {
        // Unnormalized correlation shifts slightly on a cut kick's decaying tail,
        // so recenter on the Cauchy-Schwarz maximum before sub-sample refinement.
        let scan_lo = peak_idx.saturating_sub(32);
        let scan_hi = (peak_idx + 32).min(corr.len() - 1);
        let mut best_s = f64::NEG_INFINITY;
        for idx in scan_lo..=scan_hi {
            let s = score(idx as f64);
            if s > best_s {
                best_s = s;
                center = idx;
            }
        }
    }

    let mut lo = (center as f64 - 1.5).max(0.0);
    let mut hi = (center as f64 + 1.5).min((corr.len() - 1) as f64);
    let phi = 0.5 * (5.0_f64.sqrt() - 1.0);

    let mut x1 = hi - phi * (hi - lo);
    let mut x2 = lo + phi * (hi - lo);
    let mut f1 = score(x1);
    let mut f2 = score(x2);

    for _ in 0..40 {
        if f1 < f2 {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + phi * (hi - lo);
            f2 = score(x2);
        } else {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - phi * (hi - lo);
            f1 = score(x1);
        }
    }
    let x_best = 0.5 * (lo + hi);
    let y_best = lanczos_interp(corr, x_best);
    (x_best, y_best)
}

/// Computes the exact correlation footprint of a kick at `at` that is clipped to `[0, sound_len)`
/// against the full template, so subtracting a cut kick leaves no ghost sidelobes.
fn cut_kick_corr(
    at: f64,
    sound_len: usize,
    rate: u32,
    speed: f64,
    tl: &[f64],
    tr: &[f64],
    energy: f64,
) -> (isize, Vec<f64>) {
    let m = tl.len();
    let rate_f = f64::from(rate);
    let vis_start = at.ceil().max(0.0) as usize;
    let vis_end = (at + m as f64).ceil().min(sound_len as f64).max(0.0) as usize;
    if vis_start >= vis_end {
        return (0, Vec::new());
    }
    let vis_len = vis_end - vis_start;
    let fft_len = (vis_len + m).next_power_of_two().max(1024);

    let mut xl = vec![Complex::default(); fft_len];
    let mut xr = vec![Complex::default(); fft_len];
    let mut fl = vec![Complex::default(); fft_len];
    let mut fr = vec![Complex::default(); fft_len];

    for (i, (lx, rx)) in xl[..vis_len].iter_mut().zip(&mut xr[..vis_len]).enumerate() {
        let t = speed * ((vis_start + i) as f64 - at) / rate_f;
        let [l, r] = kick_sample(t);
        *lx = Complex::new(l, 0.0);
        *rx = Complex::new(r, 0.0);
    }
    for ((lf, rf), (&l, &r)) in fl.iter_mut().zip(&mut fr).zip(tl.iter().zip(tr)) {
        *lf = Complex::new(l, 0.0);
        *rf = Complex::new(r, 0.0);
    }
    fft_in_place(&mut xl, false);
    fft_in_place(&mut xr, false);
    fft_in_place(&mut fl, false);
    fft_in_place(&mut fr, false);

    // Correlation of visible signal (starting at `vis_start`) with template (length `m`):
    // lag `lag` relative to `vis_start` in `[-(m - 1), vis_len - 1]`.
    for (((lx, &lf), &rx), &rf) in xl.iter_mut().zip(&fl).zip(&xr).zip(&fr) {
        *lx = lx.mul_conj(lf).add(rx.mul_conj(rf));
    }
    fft_in_place(&mut xl, true);

    let inv_e = 1.0 / energy;
    let out_len = vis_len + m - 1;
    let mut out = vec![0.0_f64; out_len];
    let first_lag = vis_start as isize - (m as isize - 1);
    for (idx, slot) in out.iter_mut().enumerate() {
        let rel_lag = idx as isize - (m as isize - 1);
        let fft_idx = if rel_lag >= 0 { rel_lag as usize } else { (fft_len as isize + rel_lag) as usize };
        *slot = xl[fft_idx].re * inv_e;
    }
    (first_lag, out)
}

/// Computes `corr[i] = sum_m (L[i - offset + m] * tl[m] + R[i - offset + m] * tr[m]) / energy`
/// for `i` in `0..(sound.len() + offset)`, where `offset = tmpl_len - 1`.
/// Lag `lag = i as isize - offset as isize` ranges over `[-(tmpl_len - 1), sound.len() - 1]`.
fn stereo_matched_filter(sound: &[Frame], tl: &[f64], tr: &[f64], energy: f64) -> Vec<f64> {
    let n = sound.len();
    let m = tl.len();
    let offset = m - 1;
    let out_len = n + offset;
    let fft_len = (2 * m).next_power_of_two().max(4096);
    let step = fft_len - (m - 1);

    // Precompute conjugated FFTs of the templates.
    let mut tl_freq = vec![Complex::default(); fft_len];
    let mut tr_freq = vec![Complex::default(); fft_len];
    for ((lf, rf), (&l, &r)) in tl_freq.iter_mut().zip(&mut tr_freq).zip(tl.iter().zip(tr)) {
        *lf = Complex::new(l, 0.0);
        *rf = Complex::new(r, 0.0);
    }
    fft_in_place(&mut tl_freq, false);
    fft_in_place(&mut tr_freq, false);

    let mut z_buf = vec![Complex::default(); fft_len];
    let mut out = vec![0.0_f64; out_len];
    let inv_energy = 1.0 / energy;

    // Pack real L and R into one complex FFT `z = L + i R` and unpack via conjugate symmetry.
    let mut out_pos = 0usize;
    while out_pos < out_len {
        let count = (out_len - out_pos).min(step);
        let fill_len = count + m - 1;
        let lag_start = out_pos as isize - offset as isize;

        for (k, slot) in z_buf[..fill_len].iter_mut().enumerate() {
            let s_idx = lag_start + k as isize;
            if s_idx >= 0 && (s_idx as usize) < n {
                let frame = sound[s_idx as usize];
                *slot = Complex::new(f64::from(frame[0]), f64::from(frame[1]));
            } else {
                *slot = Complex::default();
            }
        }
        for slot in &mut z_buf[fill_len..] {
            *slot = Complex::default();
        }

        fft_in_place(&mut z_buf, false);

        // Unpack L_freq[k] and R_freq[k] in place, then form L*conj(TL) + R*conj(TR).
        let half = fft_len / 2;
        let z0 = z_buf[0];
        z_buf[0] = Complex::new(z0.re, 0.0).mul_conj(tl_freq[0]).add(Complex::new(z0.im, 0.0).mul_conj(tr_freq[0]));
        let zh = z_buf[half];
        z_buf[half] =
            Complex::new(zh.re, 0.0).mul_conj(tl_freq[half]).add(Complex::new(zh.im, 0.0).mul_conj(tr_freq[half]));

        for k in 1..half {
            let zk = z_buf[k];
            let znk = z_buf[fft_len - k];
            let lk = Complex::new(0.5 * (zk.re + znk.re), 0.5 * (zk.im - znk.im));
            let rk = Complex::new(0.5 * (zk.im + znk.im), 0.5 * (znk.re - zk.re));
            let lnk = Complex::new(lk.re, -lk.im);
            let rnk = Complex::new(rk.re, -rk.im);
            z_buf[k] = lk.mul_conj(tl_freq[k]).add(rk.mul_conj(tr_freq[k]));
            z_buf[fft_len - k] = lnk.mul_conj(tl_freq[fft_len - k]).add(rnk.mul_conj(tr_freq[fft_len - k]));
        }

        fft_in_place(&mut z_buf, true);

        for (dst, src) in out[out_pos..out_pos + count].iter_mut().zip(&z_buf[..count]) {
            *dst = src.re * inv_energy;
        }
        out_pos += count;
    }

    out
}

/// Computes the normalized stereo autocorrelation of the template for lags `-(m - 1)..=(m - 1)`.
/// Index `k` corresponds to lag `k as isize - (m - 1) as isize`.
fn template_autocorr(tl: &[f64], tr: &[f64], energy: f64) -> Vec<f64> {
    let m = tl.len();
    let fft_len = (2 * m).next_power_of_two();
    let mut fl = vec![Complex::default(); fft_len];
    let mut fr = vec![Complex::default(); fft_len];
    for ((lf, rf), (&l, &r)) in fl.iter_mut().zip(&mut fr).zip(tl.iter().zip(tr)) {
        *lf = Complex::new(l, 0.0);
        *rf = Complex::new(r, 0.0);
    }
    fft_in_place(&mut fl, false);
    fft_in_place(&mut fr, false);
    for (lf, &rf) in fl.iter_mut().zip(&fr) {
        *lf = Complex::new(lf.norm_sq() + rf.norm_sq(), 0.0);
    }
    fft_in_place(&mut fl, true);

    let inv_e = 1.0 / energy;
    let mut auto = vec![0.0_f64; 2 * m - 1];
    let center = m - 1;
    auto[center] = fl[0].re * inv_e;
    for lag in 1..m {
        let v = fl[lag].re * inv_e;
        auto[center + lag] = v;
        auto[center - lag] = v;
    }
    auto
}

/// Every kick in the sound of a [`crate::tracks::kicks`] track, in order. It finds them without being told where they
/// should be, so a kick that is missing, doubled or far too late can't hide. `speed` is how fast the track was played:
/// 1.0 is normal, and a kick played faster is shorter and higher.
pub fn kicks(sound: &[Frame], rate: u32, speed: f64) -> Vec<Kick> {
    if sound.is_empty() || rate == 0 || !speed.is_finite() || speed <= 0.0 {
        return Vec::new();
    }
    if sound.iter().any(|&[l, r]| !l.is_finite() || !r.is_finite()) {
        return Vec::new();
    }

    let rate_f = f64::from(rate);
    let tmpl_len = ((KICK_DURATION / speed) * rate_f).ceil() as usize;
    if tmpl_len < 4 {
        return Vec::new();
    }

    let mut tl = Vec::with_capacity(tmpl_len);
    let mut tr = Vec::with_capacity(tmpl_len);
    let mut prefix_energy = Vec::with_capacity(tmpl_len + 1);
    prefix_energy.push(0.0_f64);
    let mut energy = 0.0_f64;
    for m in 0..tmpl_len {
        let t = speed * (m as f64) / rate_f;
        let [l, r] = kick_sample(t);
        tl.push(l);
        tr.push(r);
        energy += l * l + r * r;
        prefix_energy.push(energy);
    }
    if energy <= 0.0 {
        return Vec::new();
    }

    let offset = tmpl_len - 1;
    let mut corr = stereo_matched_filter(sound, &tl, &tr, energy);
    let auto = template_autocorr(&tl, &tr, energy);
    let auto_center = (tmpl_len - 1) as f64;

    // Block-max index accelerates global maximum lookup during matching pursuit.
    const BLOCK: usize = 2048;
    let num_blocks = corr.len().div_ceil(BLOCK);
    let mut block_max = vec![(0.0_f64, 0usize); num_blocks];
    let update_block = |corr: &[f64], b: usize| -> (f64, usize) {
        let start = b * BLOCK;
        let end = (start + BLOCK).min(corr.len());
        let mut best_v = f64::NEG_INFINITY;
        let mut best_i = start;
        for (i, &v) in corr[start..end].iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = start + i;
            }
        }
        (best_v, best_i)
    };
    for (b, slot) in block_max.iter_mut().enumerate() {
        *slot = update_block(&corr, b);
    }

    let close_frames = (CLOSE_WINDOW_SECONDS / speed) * rate_f;
    let suppress_radius = ((0.005 * rate_f).round() as usize).max(4);
    let max_kicks = (sound.len() / ((rate as usize / 200).max(1))).max(64) * 2;
    let mut found: Vec<(f64, f64)> = Vec::new();

    for _ in 0..max_kicks {
        let mut best_val = f64::NEG_INFINITY;
        let mut best_idx = 0usize;
        for &(v, i) in &block_max {
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        if best_val < BASE_THRESHOLD {
            break;
        }

        let (peak_pos, peak_amp) = refine_peak(&corr, best_idx, offset, sound.len(), &prefix_energy, energy);
        let at = peak_pos - offset as f64;

        let close_gate = found
            .iter()
            .filter(|&&(prev_at, _)| (at - prev_at).abs() < close_frames)
            .map(|&(_, prev_amp)| (CLOSE_REL_THRESHOLD * prev_amp).max(CLOSE_ABS_THRESHOLD))
            .fold(0.0_f64, f64::max);

        if peak_amp < BASE_THRESHOLD.max(close_gate) {
            // Suppress this smeared lobe so matching pursuit moves on to remaining kicks.
            let lo = best_idx.saturating_sub(suppress_radius);
            let hi = (best_idx + suppress_radius + 1).min(corr.len());
            for slot in &mut corr[lo..hi] {
                *slot = slot.min(0.0);
            }
            let b_lo = lo / BLOCK;
            let b_hi = hi.saturating_sub(1) / BLOCK;
            for (i, slot) in block_max[b_lo..=b_hi].iter_mut().enumerate() {
                *slot = update_block(&corr, b_lo + i);
            }
            continue;
        }

        found.push((at, peak_amp));

        // Subtract this kick's correlation footprint. Cut kicks use the truncated waveform so
        // missing samples outside `[0, sound.len())` do not create ghost sidelobes.
        let is_cut = at < 0.0 || at + tmpl_len as f64 > sound.len() as f64;
        let (lo, hi) = if is_cut {
            let vis_ratio = visible_energy_ratio(&prefix_energy, energy, at, sound.len()).max(1e-6);
            let scale = peak_amp / vis_ratio;
            let (first_lag, foot) = cut_kick_corr(at, sound.len(), rate, speed, &tl, &tr, energy);
            let base_i = first_lag + offset as isize;
            let start_i = base_i.max(0) as usize;
            let end_i = (base_i + foot.len() as isize).clamp(0, corr.len() as isize) as usize;
            let foot_off = (start_i as isize - base_i) as usize;
            for (slot, &f) in corr[start_i..end_i].iter_mut().zip(&foot[foot_off..]) {
                *slot -= scale * f;
            }
            (start_i, end_i)
        } else {
            let lo = best_idx.saturating_sub(tmpl_len);
            let hi = (best_idx + tmpl_len + 1).min(corr.len());
            // Every sample in the loop shares the same fractional shift, so precompute the 16 Lanczos weights once.
            let base_shift = auto_center - best_idx as f64 - (peak_pos - best_idx as f64);
            let frac = base_shift - base_shift.floor();
            let weights = lanczos_weights(frac);
            let int_shift = base_shift.floor() as isize;
            let auto_len = auto.len() as isize;
            for (idx, slot) in corr[lo..hi].iter_mut().enumerate() {
                let center = (lo + idx) as isize + int_shift;
                if center >= LANCZOS_A && center + LANCZOS_A < auto_len {
                    let base = (center + 1 - LANCZOS_A) as usize;
                    let mut v = 0.0;
                    for (&w, &a) in weights.iter().zip(&auto[base..base + LANCZOS_TAPS]) {
                        v += w * a;
                    }
                    *slot -= peak_amp * v;
                } else {
                    let auto_x = (lo + idx) as f64 + base_shift;
                    if auto_x >= 0.0 && auto_x <= (auto.len() - 1) as f64 {
                        *slot -= peak_amp * lanczos_interp(&auto, auto_x);
                    }
                }
            }
            (lo, hi)
        };
        // Zero immediate peak center so numerical leftovers cannot re-trigger the exact same kick.
        let z_lo = best_idx.saturating_sub(2);
        let z_hi = (best_idx + 3).min(corr.len());
        for slot in &mut corr[z_lo..z_hi] {
            *slot = slot.min(0.0);
        }
        let upd_lo = lo.min(z_lo);
        let upd_hi = hi.max(z_hi);
        let b_lo = upd_lo / BLOCK;
        let b_hi = upd_hi.saturating_sub(1) / BLOCK;
        for (i, slot) in block_max[b_lo..=b_hi].iter_mut().enumerate() {
            *slot = update_block(&corr, b_lo + i);
        }
    }

    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(at, amp)| Kick { at, db: 20.0 * amp.log10() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks;

    #[test]
    fn unchanged_kicks_exact_to_0_01_ms_and_0_db() {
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
            }
        }
    }

    #[test]
    fn close_kicks_100_ms_apart_and_doubled_kicks() {
        let rate = 48_000;
        let rate_f = f64::from(rate);
        // 100 ms apart.
        let ats = [0.2 * rate_f, 0.3 * rate_f, 0.4 * rate_f];
        let sound = tracks::kicks(rate, rate as usize, &ats);
        let found = kicks(&sound, rate, 1.0);
        assert_eq!(found.len(), 3, "got {found:?}");
        for (got, &want) in found.iter().zip(&ats) {
            let err_ms = (got.at - want).abs() / rate_f * 1000.0;
            assert!(err_ms < 0.01, "100 ms spacing err {err_ms:.4} ms");
        }

        // Doubled kick 25 ms apart.
        let doubled_ats = [0.2 * rate_f, 0.225 * rate_f];
        let doubled = tracks::kicks(rate, rate as usize, &doubled_ats);
        let found_doubled = kicks(&doubled, rate, 1.0);
        assert_eq!(found_doubled.len(), 2, "doubled kick missed: {found_doubled:?}");
    }

    #[test]
    fn speed_scaled_kicks_and_cut_or_damaged_kicks() {
        let rate = 48_000;
        let rate_f = f64::from(rate);

        // Played at +8% speed (track resampled at 1.08x).
        let speed = 1.08;
        let true_out_at = 12_000.4;
        let n = rate as usize;
        let mut played = vec![[0.0_f32; 2]; n];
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

        // Kick cut by the start (-5 ms) and kick cut by the end (15 ms before end).
        let cut_ats = [-0.005 * rate_f, 0.5 * rate_f, (n as f64) - 0.015 * rate_f];
        let cut_sound = tracks::kicks(rate, n, &cut_ats);
        let found_cut = kicks(&cut_sound, rate, 1.0);
        assert_eq!(found_cut.len(), 3, "cut kicks: {found_cut:?}");
        assert!(found_cut[0].db < -0.5, "start-cut kick should drop db: {:?}", found_cut[0]);
        assert!(found_cut[1].db.abs() < 0.05, "whole kick should be ~0 dB: {:?}", found_cut[1]);
        assert!(found_cut[2].db < -0.5, "end-cut kick should drop db: {:?}", found_cut[2]);

        // Damaged kick (half volume) drops by 6 dB.
        let mut quiet = tracks::kicks(rate, rate as usize, &[0.3 * rate_f]);
        for f in &mut quiet {
            f[0] *= 0.5;
            f[1] *= 0.5;
        }
        let found_q = kicks(&quiet, rate, 1.0);
        assert_eq!(found_q.len(), 1);
        assert!((found_q[0].db - (-6.0206)).abs() < 0.05, "got {:.3} dB", found_q[0].db);
    }

    #[test]
    fn silence_gives_no_kicks() {
        let silent = vec![[0.0_f32; 2]; 48_000];
        assert!(kicks(&silent, 48_000, 1.0).is_empty());
    }

    #[test]
    fn smeared_and_swapped_kicks_stay_single_and_drop_db() {
        let rate = 48_000;
        let rate_f = f64::from(rate);
        let base = tracks::kicks(rate, rate as usize, &[0.3 * rate_f]);

        // Simple 1-pole low-pass smear (~230 Hz) simulating transient softening.
        let mut smeared = vec![[0.0_f32; 2]; base.len()];
        let alpha = 0.03_f32;
        let mut st = [0.0_f32; 2];
        for (dst, &src) in smeared.iter_mut().zip(&base) {
            st[0] += alpha * (src[0] - st[0]);
            st[1] += alpha * (src[1] - st[1]);
            *dst = st;
        }
        let found_smear = kicks(&smeared, rate, 1.0);
        assert_eq!(found_smear.len(), 1, "smeared kick must not double: {found_smear:?}");
        assert!(found_smear[0].db < -0.5, "smeared kick db should drop: {:?}", found_smear[0]);

        // Swapped left and right channels drop correlation level.
        let swapped: Vec<Frame> = base.iter().map(|&[l, r]| [r, l]).collect();
        let found_swap = kicks(&swapped, rate, 1.0);
        assert_eq!(found_swap.len(), 1);
        assert!(found_swap[0].db < -1.0, "swapped kick db should drop: {:?}", found_swap[0]);

        // Fractional start-cut kick preserves accurate onset.
        let cut_at = -240.37;
        let cut = tracks::kicks(rate, rate as usize, &[cut_at]);
        let found_cut = kicks(&cut, rate, 1.0);
        assert_eq!(found_cut.len(), 1, "start-cut kick: {found_cut:?}");
        let err_ms = (found_cut[0].at - cut_at).abs() / rate_f * 1000.0;
        assert!(err_ms < 0.05, "start-cut kick onset err {err_ms:.4} ms (got {})", found_cut[0].at);
        eprintln!(
            "kicks adversarial: smeared={:.2} dB swapped={:.2} dB start_cut_err={err_ms:.4} ms ({:.2} dB)",
            found_smear[0].db, found_swap[0].db, found_cut[0].db
        );
    }
}
