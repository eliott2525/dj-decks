//! Click measurement above 3 kHz using a zero-phase Kaiser-windowed FIR high-pass filter
//! with smooth low-frequency boundary extension.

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
const EDGE_FIT_SECONDS: f64 = 0.025;
const EDGE_MAX_HZ: f64 = 260.0;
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

/// Solves a symmetric positive-definite linear system `a * x = b` in place via Cholesky decomposition.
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
struct EdgeExtender {
    fit_len: usize,
    pad_len: usize,
    harmonics: usize,
    /// `fit_len` rows of `2 * harmonics + 1` basis values.
    basis_fit: Vec<f64>,
    /// `pad_len` rows of `2 * harmonics + 1` basis values for `t = -pad_len .. -1`.
    basis_pad: Vec<f64>,
    /// Normal matrix `A^T A + lambda I`.
    ata: Vec<f64>,
}

impl EdgeExtender {
    fn new(fit_len: usize, pad_len: usize, rate: u32) -> Self {
        let rate_f = f64::from(rate);
        // Period is twice the combined fit + pad span so the extrapolated region never wraps around.
        let period_samples = 2.0 * (fit_len + pad_len) as f64;
        let omega0 = TAU / period_samples;
        let max_k_by_freq = (EDGE_MAX_HZ * period_samples / rate_f).ceil() as usize;
        let max_k_by_len = fit_len.saturating_sub(2) / 4;
        let harmonics = max_k_by_freq.min(max_k_by_len).min(16);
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

        Self { fit_len, pad_len, harmonics, basis_fit, basis_pad, ata }
    }

    /// Extrapolates `pad_len` samples before `samples[0]` using `samples[..fit_len]`.
    /// Returns `(pad, max_residual)` so callers can detect a click inside the fit window.
    fn extend_left_with_residual(&self, samples: &[f64]) -> (Vec<f64>, f64) {
        let p = 2 * self.harmonics + 1;
        if self.harmonics == 0 || self.fit_len == 0 {
            // Too short to fit a note: go on in a straight line, so that nothing bends at the edge.
            let (Some(&first), Some(&last)) = (samples.first(), samples.get(self.fit_len.max(1) - 1)) else {
                return (vec![0.0; self.pad_len], 0.0);
            };
            let slope = (last - first) / (self.fit_len.max(2) - 1) as f64;
            return ((0..self.pad_len).map(|i| first - slope * (self.pad_len - i) as f64).collect(), 0.0);
        }
        let mut aty = vec![0.0_f64; p];
        for (i, &val) in samples[..self.fit_len].iter().enumerate() {
            let row = &self.basis_fit[i * p..(i + 1) * p];
            for (acc, &b) in aty.iter_mut().zip(row) {
                *acc += b * val;
            }
        }
        let Some(coeff) = solve_spd(&self.ata, &aty, p) else {
            return (vec![samples[0]; self.pad_len], f64::INFINITY);
        };

        let mut max_res = 0.0_f64;
        for (i, &val) in samples[..self.fit_len].iter().enumerate() {
            let row = &self.basis_fit[i * p..(i + 1) * p];
            let mut pred = 0.0;
            for (&b, &c) in row.iter().zip(&coeff) {
                pred += b * c;
            }
            max_res = max_res.max((val - pred).abs());
        }

        let mut pad = vec![0.0_f64; self.pad_len];
        for (i, out) in pad.iter_mut().enumerate() {
            let row = &self.basis_pad[i * p..(i + 1) * p];
            let mut sum = 0.0;
            for (&b, &c) in row.iter().zip(&coeff) {
                sum += b * c;
            }
            *out = sum;
        }
        (pad, max_res)
    }

    /// Extrapolates `pad_len` samples before `samples[0]`. If the default window contains a click,
    /// refits on the clean side of the discontinuity so a click near the edge never causes a false peak at frame 0.
    fn extend_left(&self, samples: &[f64], rate: u32) -> Vec<f64> {
        let (pad, max_res) = self.extend_left_with_residual(samples);
        if max_res <= EDGE_DIRTY_THRESHOLD || self.fit_len < 16 {
            return pad;
        }
        // Locate the sharpest discontinuity in `samples[..fit_len]` via 3rd finite difference.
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
        // If enough clean samples precede the jump, extrapolate strictly from the clean prefix.
        // Only adopt the refit when that side is genuinely smooth (< 260 Hz), not a high-frequency tone.
        if jump_at >= 24 {
            let prefix_len = jump_at - 2;
            let local = EdgeExtender::new(prefix_len, self.pad_len, rate);
            let (local_pad, local_res) = local.extend_left_with_residual(samples);
            if local_res < EDGE_DIRTY_THRESHOLD && local_res < 0.25 * max_res {
                return local_pad;
            }
        } else if jump_at + 3 < samples.len() {
            // Jump is right next to frame 0: fit the clean segment right after it and extrapolate backwards.
            let post_start = jump_at + 2;
            let post_len = self.fit_len.min(samples.len() - post_start);
            if post_len >= 16 {
                let local = EdgeExtender::new(post_len, self.pad_len + post_start, rate);
                let (local_pad, local_res) = local.extend_left_with_residual(&samples[post_start..]);
                if local_res < EDGE_DIRTY_THRESHOLD && local_res < 0.25 * max_res {
                    return local_pad[..self.pad_len].to_vec();
                }
            }
        }
        pad
    }

    /// Extrapolates `pad_len` samples after the last element of `samples`.
    fn extend_right(&self, samples: &[f64], rate: u32) -> Vec<f64> {
        let take = (self.fit_len + 64).min(samples.len());
        let start = samples.len() - take;
        let reversed: Vec<f64> = samples[start..].iter().rev().copied().collect();
        let mut pad = self.extend_left(&reversed, rate);
        pad.reverse();
        pad
    }
}

/// Runs overlap-save FFT convolution of `signal` (with `left_pad` and `right_pad` of length `half`)
/// against `hp_freq` (FFT of the zero-padded `2 * half + 1` kernel), returning the peak `(abs, frame)`.
fn filter_peak(signal: &[f64], left_pad: &[f64], right_pad: &[f64], hp_freq: &[Complex], half: usize) -> (f64, usize) {
    let n = signal.len();
    let fft_len = hp_freq.len();
    let kernel_len = 2 * half + 1;
    let step = fft_len - (kernel_len - 1);
    let mut buf = vec![Complex::default(); fft_len];

    let sample_at = |idx: isize| -> f64 {
        if idx < 0 {
            let p = (idx + half as isize).max(0) as usize;
            left_pad[p]
        } else if (idx as usize) < n {
            signal[idx as usize]
        } else {
            let p = (idx as usize - n).min(half - 1);
            right_pad[p]
        }
    };

    let mut best_amp = 0.0_f64;
    let mut best_frame = 0usize;

    let mut out_pos = 0usize;
    while out_pos < n {
        let count = (n - out_pos).min(step);
        // Output sample `out_pos + j` needs inputs `(out_pos + j - half)..=(out_pos + j + half)`.
        // Place input `out_pos - half + k` at `buf[k]`; valid linear convolution starts at index `2 * half`.
        let in_start = out_pos as isize - half as isize;
        let fill_len = count + 2 * half;
        for (k, slot) in buf[..fill_len].iter_mut().enumerate() {
            *slot = Complex::new(sample_at(in_start + k as isize), 0.0);
        }
        for slot in &mut buf[fill_len..] {
            *slot = Complex::default();
        }

        fft_in_place(&mut buf, false);
        for (b, &h) in buf.iter_mut().zip(hp_freq) {
            *b = b.mul(h);
        }
        fft_in_place(&mut buf, true);

        for (j, c) in buf[2 * half..2 * half + count].iter().enumerate() {
            let amp = c.re.abs();
            if amp > best_amp {
                best_amp = amp;
                best_frame = out_pos + j;
            }
        }
        out_pos += count;
    }

    (best_amp, best_frame)
}

/// Looks for a click in the sound of a [`crate::tracks::low_notes`] track, where nothing above 3 kHz is in the music.
/// Takes the louder of left and right. The start and the end of `sound` are not jumps: what comes before and after is
/// taken as unknown, and not as silence, so cutting a piece out of a recording doesn't make a click.
/// What is measured doesn't depend on `rate`, from 44.1 to 96 kHz.
pub fn click(sound: &[Frame], rate: u32) -> Click {
    if sound.len() <= 1 || rate <= 6000 {
        return Click { db: f64::NEG_INFINITY, frame: 0 };
    }
    for (i, &[l, r]) in sound.iter().enumerate() {
        if !l.is_finite() || !r.is_finite() {
            return Click { db: f64::INFINITY, frame: i };
        }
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

    let fit_len = ((EDGE_FIT_SECONDS * f64::from(rate)).round() as usize).clamp(1, sound.len());
    let extender = EdgeExtender::new(fit_len, half, rate);

    let pad_l_start = extender.extend_left(&left, rate);
    let pad_l_end = extender.extend_right(&left, rate);
    let (amp_l, frame_l) = filter_peak(&left, &pad_l_start, &pad_l_end, &hp_freq, half);

    let pad_r_start = extender.extend_left(&right, rate);
    let pad_r_end = extender.extend_right(&right, rate);
    let (amp_r, frame_r) = filter_peak(&right, &pad_r_start, &pad_r_end, &hp_freq, half);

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

            // Cutting an arbitrary middle slice must not create an edge click.
            let slice = &full[1234..full.len() - 2345];
            let c_slice = click(slice, rate);
            assert!(c_slice.db < -110.0, "rate {rate} slice floor too high: {:.2} dB", c_slice.db);

            // Short 10 ms slice must also have no false edge click.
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
    fn smooth_10ms_blend_stays_quiet_while_2ms_linear_clicks() {
        let rate = 48_000;
        let n = rate as usize / 2;
        let a = tracks::low_notes(rate, n);
        let b = tracks::low_notes(rate, n + 4000);
        let jump = n / 2;

        // 2 ms linear crossfade leaves an audible click well above -80 dB.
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

        // 10 ms C^2 smootherstep blend adds virtually nothing above 3 kHz.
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
        eprintln!("blend clicks @ 48kHz: 2ms-linear={:.1} dB 10ms-smooth={:.1} dB", c_lin2.db, c_smooth10.db);
    }

    #[test]
    fn detects_cut_step_wrong_frame_and_hole_everywhere() {
        let rate = 48_000;
        let n = rate as usize / 2;
        let base = tracks::low_notes(rate, n);
        let tol = (rate as usize) / 1000; // 1 ms in frames.

        // Cut in the middle of low_notes.
        let mut cut = base.clone();
        let jump_at = n / 2;
        let tail = tracks::low_notes(rate, n + 1234);
        cut[jump_at..].copy_from_slice(&tail[jump_at + 1234..n + 1234]);
        let c = click(&cut, rate);
        assert!(c.db > -20.0, "cut too quiet: {:.2} dB", c.db);
        assert!(c.frame.abs_diff(jump_at) <= tol, "cut frame {} vs {}", c.frame, jump_at);

        // Step of 1e-3 (-60 dB) at middle, near start (including frame 1 and 200), and near end.
        for pos in [1, 2, 10, 100, 200, 600, n / 2, n - 600, n - 200, n - 100, n - 10, n - 2, n - 1] {
            let mut stepped = base.clone();
            for f in &mut stepped[pos..] {
                f[0] += 0.001;
            }
            let c = click(&stepped, rate);
            assert!((-72.0..=-58.0).contains(&c.db), "step at {pos} wrong level: {:.2} dB (frame {})", c.db, c.frame);
            assert!(c.frame.abs_diff(pos) <= tol, "step at {pos} wrong frame: {}", c.frame);
        }

        // Large cut near start and end (inside edge fit window) must localize to the real cut, not frame 0/end.
        for pos in [20, 100, 200, 600, n - 600, n - 200, n - 100, n - 20] {
            let mut edge_cut = base.clone();
            edge_cut[pos..].copy_from_slice(&tail[pos + 1234..n + 1234]);
            let c = click(&edge_cut, rate);
            assert!(c.db > -25.0, "edge cut at {pos} too quiet: {:.2} dB", c.db);
            assert!(c.frame.abs_diff(pos) <= tol, "edge cut at {pos} wrong frame: {} (db {:.2})", c.frame, c.db);
        }

        // Single wrong frame of 1e-3 (-60 dB) including frame 0 and last frame.
        for pos in [0, 1, 5, 50, n / 2, n - 50, n - 5, n - 2, n - 1] {
            let mut spiked = base.clone();
            spiked[pos][1] += 0.001;
            let c = click(&spiked, rate);
            assert!((-64.0..=-58.0).contains(&c.db), "spike at {pos} wrong level: {:.2} dB (frame {})", c.db, c.frame);
            assert!(c.frame.abs_diff(pos) <= tol, "spike at {pos} wrong frame: {}", c.frame);
        }

        // Single-frame hole near start, middle, and end.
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
}
