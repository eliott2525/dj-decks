//! Pure-tone pitch and noise (THD+N) measurement by exact 64-bit least squares.

use super::fft::{Complex, fft_in_place};
use deck_core::Frame;
use std::f64::consts::TAU;

const MIN_HZ: f64 = 20.0;
const MAX_HZ: f64 = 20_000.0;
/// Strictly more than half of the signal's energy must belong to the single fitted note.
const CLEAR_NOTE_RATIO: f64 = 0.51;
/// Minimum RMS level (-180 dB) to avoid fitting numerical silence.
const MIN_RMS: f64 = 1e-9;

struct FitResult {
    omega: f64,
    a_l: f64,
    b_l: f64,
    a_r: f64,
    b_r: f64,
    fit_energy: f64,
}

/// Evaluates the exact centered-time least-squares fit energy and its derivative with respect to `omega`.
/// Because `t = i - (n - 1) / 2` is symmetric around 0, the cos/sin cross term is identically 0.
fn eval_fit(sound: &[Frame], omega: f64) -> (f64, f64, f64, f64, f64, f64) {
    let n = sound.len();
    let n_f = n as f64;
    let half = 0.5 * (n_f - 1.0);

    // Closed-form sums of cos^2(omega * t) and sin^2(omega * t) and their derivatives.
    let sin_w = omega.sin();
    let (d, dd) = if sin_w.abs() < 1e-12 {
        (n_f, 0.0)
    } else {
        let nw = n_f * omega;
        let sin_nw = nw.sin();
        let cos_nw = nw.cos();
        let cos_w = omega.cos();
        let d_val = sin_nw / sin_w;
        let dd_val = (n_f * cos_nw * sin_w - sin_nw * cos_w) / (sin_w * sin_w);
        (d_val, dd_val)
    };
    let s_cc = 0.5 * (n_f + d);
    let s_ss = 0.5 * (n_f - d);
    let ds_cc = 0.5 * dd;
    let ds_ss = -0.5 * dd;

    let (d_sin, d_cos) = omega.sin_cos();
    let mut c_l = 0.0_f64;
    let mut s_l = 0.0_f64;
    let mut c_r = 0.0_f64;
    let mut s_r = 0.0_f64;
    let mut dc_l = 0.0_f64;
    let mut ds_l = 0.0_f64;
    let mut dc_r = 0.0_f64;
    let mut ds_r = 0.0_f64;

    const RESYNC: usize = 4096;
    let mut sin_t = 0.0_f64;
    let mut cos_t = 1.0_f64;

    for (i, &[l_raw, r_raw]) in sound.iter().enumerate() {
        let t = i as f64 - half;
        if i.is_multiple_of(RESYNC) {
            let (s, c) = (omega * t).sin_cos();
            sin_t = s;
            cos_t = c;
        }
        let l = f64::from(l_raw);
        let r = f64::from(r_raw);
        let lc = l * cos_t;
        let ls = l * sin_t;
        let rc = r * cos_t;
        let rs = r * sin_t;

        c_l += lc;
        s_l += ls;
        c_r += rc;
        s_r += rs;
        dc_l -= t * ls;
        ds_l += t * lc;
        dc_r -= t * rs;
        ds_r += t * rc;

        let next_s = sin_t * d_cos + cos_t * d_sin;
        let next_c = cos_t * d_cos - sin_t * d_sin;
        sin_t = next_s;
        cos_t = next_c;
    }

    let c_sq = c_l * c_l + c_r * c_r;
    let s_sq = s_l * s_l + s_r * s_r;
    let dc_sq = 2.0 * (c_l * dc_l + c_r * dc_r);
    let ds_sq = 2.0 * (s_l * ds_l + s_r * ds_r);

    let e_fit = c_sq / s_cc + s_sq / s_ss;
    let de_fit = (dc_sq * s_cc - c_sq * ds_cc) / (s_cc * s_cc) + (ds_sq * s_ss - s_sq * ds_ss) / (s_ss * s_ss);

    (e_fit, de_fit, c_l / s_cc, s_l / s_ss, c_r / s_cc, s_r / s_ss)
}

/// Estimates the dominant angular frequency using averaged Hann-windowed FFTs across the recording.
fn coarse_omega(sound: &[Frame], rate: u32) -> Option<f64> {
    let n = sound.len();
    let rate_f = f64::from(rate);
    let max_hz = MAX_HZ.min(0.495 * rate_f);
    if max_hz <= MIN_HZ {
        return None;
    }

    // Use up to 65536-sample windows; average up to 8 evenly spaced slices for long recordings.
    let win_len = n.min(65_536);
    let fft_len = win_len.next_power_of_two().max(65_536);
    let slices = if n <= win_len { 1 } else { (n / win_len).clamp(2, 8) };

    let mut hann = Vec::with_capacity(win_len);
    let denom = (win_len.saturating_sub(1)).max(1) as f64;
    for i in 0..win_len {
        hann.push(0.5 * (1.0 - (TAU * i as f64 / denom).cos()));
    }

    let mut power = vec![0.0_f64; fft_len / 2];
    let mut buf_l = vec![Complex::default(); fft_len];
    let mut buf_r = vec![Complex::default(); fft_len];

    for s in 0..slices {
        let start = if slices == 1 { 0 } else { s * (n - win_len) / (slices - 1) };
        let slice = &sound[start..start + win_len];

        // Remove DC only for coarse peak detection so a large DC offset does not mask the note.
        let mut mean_l = 0.0_f64;
        let mut mean_r = 0.0_f64;
        for &[l, r] in slice {
            mean_l += f64::from(l);
            mean_r += f64::from(r);
        }
        mean_l /= win_len as f64;
        mean_r /= win_len as f64;

        for ((bl, br), (&[l, r], &w)) in
            buf_l[..win_len].iter_mut().zip(&mut buf_r[..win_len]).zip(slice.iter().zip(&hann))
        {
            *bl = Complex::new((f64::from(l) - mean_l) * w, 0.0);
            *br = Complex::new((f64::from(r) - mean_r) * w, 0.0);
        }
        buf_l[win_len..].fill(Complex::default());
        buf_r[win_len..].fill(Complex::default());
        fft_in_place(&mut buf_l, false);
        fft_in_place(&mut buf_r, false);

        for (p, (&bl, &br)) in power.iter_mut().zip(buf_l.iter().zip(&buf_r)) {
            *p += bl.norm_sq() + br.norm_sq();
        }
    }

    let min_bin = ((MIN_HZ - 0.5) * fft_len as f64 / rate_f).floor().max(1.0) as usize;
    let max_bin = ((max_hz + 0.5) * fft_len as f64 / rate_f).ceil().min((fft_len / 2 - 2) as f64) as usize;
    if min_bin >= max_bin {
        return None;
    }

    let mut best_bin = min_bin;
    let mut best_p = 0.0_f64;
    for (i, &p) in power[min_bin..=max_bin].iter().enumerate() {
        if p > best_p {
            best_p = p;
            best_bin = min_bin + i;
        }
    }
    if best_p <= 0.0 {
        return None;
    }

    // Parabolic refinement on log-power sharpens the bin estimate to within ~0.05 bins.
    let mut refined_bin = best_bin as f64;
    if best_bin > 1 && best_bin + 1 < power.len() {
        let p_prev = power[best_bin - 1];
        let p_curr = power[best_bin];
        let p_next = power[best_bin + 1];
        if p_prev > 0.0 && p_curr > 0.0 && p_next > 0.0 {
            let y1 = p_prev.ln();
            let y2 = p_curr.ln();
            let y3 = p_next.ln();
            let denom = y1 - 2.0 * y2 + y3;
            if denom < 0.0 {
                let delta = 0.5 * (y1 - y3) / denom;
                refined_bin += delta.clamp(-0.5, 0.5);
            }
        }
    }

    Some(TAU * refined_bin / fft_len as f64)
}

/// Refines `omega` on `slice` inside `[omega_lo, omega_hi]` by finding the maximum of `E_fit(omega)`
/// using a coarse scan followed by safeguarded secant/bisection on `dE_fit/domega = 0`.
fn refine_omega_on_slice(slice: &[Frame], mut omega_lo: f64, mut omega_hi: f64) -> f64 {
    let n = slice.len() as f64;
    let lobe = TAU / n;
    let steps = (((omega_hi - omega_lo) / (0.35 * lobe)).ceil() as usize).clamp(4, 16);

    let mut best_w = 0.5 * (omega_lo + omega_hi);
    let mut best_e = f64::NEG_INFINITY;
    let mut best_step = 0usize;
    let mut samples = Vec::with_capacity(steps + 1);

    for k in 0..=steps {
        let w = omega_lo + (omega_hi - omega_lo) * (k as f64 / steps as f64);
        let (e, de, _, _, _, _) = eval_fit(slice, w);
        samples.push((w, e, de));
        if e > best_e {
            best_e = e;
            best_w = w;
            best_step = k;
        }
    }

    // Narrow to a bracket around the best scan point where the derivative changes sign (+ to -).
    let (mut a, mut fa) =
        if best_step > 0 { (samples[best_step - 1].0, samples[best_step - 1].2) } else { (best_w, 0.0) };
    let (mut b, mut fb) =
        if best_step < steps { (samples[best_step + 1].0, samples[best_step + 1].2) } else { (best_w, 0.0) };

    if fa > 0.0 && fb < 0.0 {
        // Safeguarded secant + bisection on the exact derivative `dE_fit/domega = 0`.
        let mut x = best_w;
        let mut fx = samples[best_step].2;
        if fx > 0.0 {
            a = x;
            fa = fx;
        } else if fx < 0.0 {
            b = x;
            fb = fx;
        } else {
            return x;
        }

        let mut prev_x = if fx > 0.0 { b } else { a };
        let mut prev_fx = if fx > 0.0 { fb } else { fa };
        let tol = 1e-13_f64.max(1e-11 * best_w.abs());

        for _ in 0..24 {
            if (b - a).abs() <= tol {
                break;
            }
            let secant =
                if (fx - prev_fx).abs() > 1e-30 { x - fx * (x - prev_x) / (fx - prev_fx) } else { 0.5 * (a + b) };
            let margin = 0.05 * (b - a);
            let next = if secant > a + margin && secant < b - margin { secant } else { 0.5 * (a + b) };
            let (_, fn_val, _, _, _, _) = eval_fit(slice, next);
            prev_x = x;
            prev_fx = fx;
            x = next;
            fx = fn_val;
            if fx > 0.0 {
                a = x;
            } else if fx < 0.0 {
                b = x;
            } else {
                return x;
            }
        }
        return 0.5 * (a + b);
    }

    // Fallback: golden-section search if the maximum sits on an edge without a sign change.
    omega_lo = a;
    omega_hi = b;
    let phi = 0.5 * (5.0_f64.sqrt() - 1.0);
    let mut x1 = omega_hi - phi * (omega_hi - omega_lo);
    let mut x2 = omega_lo + phi * (omega_hi - omega_lo);
    let mut f1 = eval_fit(slice, x1).0;
    let mut f2 = eval_fit(slice, x2).0;
    for _ in 0..45 {
        if f1 < f2 {
            omega_lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = omega_lo + phi * (omega_hi - omega_lo);
            f2 = eval_fit(slice, x2).0;
        } else {
            omega_hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = omega_hi - phi * (omega_hi - omega_lo);
            f1 = eval_fit(slice, x1).0;
        }
    }
    0.5 * (omega_lo + omega_hi)
}

/// Picks the highest-energy slice of length `len` among the start, middle and end of `sound`,
/// so a drop-out in the middle cannot blind an intermediate refinement stage.
fn loudest_slice(sound: &[Frame], len: usize) -> &[Frame] {
    if len >= sound.len() {
        return sound;
    }
    let starts = [0, (sound.len() - len) / 2, sound.len() - len];
    let mut best_start = starts[1];
    let mut best_e = -1.0_f64;
    for s in starts {
        // Sample every 16th frame to estimate energy cheaply.
        let e: f64 = sound[s..s + len]
            .iter()
            .step_by(16)
            .map(|&[l, r]| f64::from(l) * f64::from(l) + f64::from(r) * f64::from(r))
            .sum();
        if e > best_e {
            best_e = e;
            best_start = s;
        }
    }
    &sound[best_start..best_start + len]
}

fn fit_note(sound: &[Frame], rate: u32) -> Option<FitResult> {
    if sound.len() < 64 || rate == 0 {
        return None;
    }

    let mut sig_energy = 0.0_f64;
    for &[l, r] in sound {
        if !l.is_finite() || !r.is_finite() {
            return None;
        }
        let lf = f64::from(l);
        let rf = f64::from(r);
        sig_energy += lf * lf + rf * rf;
    }
    let rms = (sig_energy / (2.0 * sound.len() as f64)).sqrt();
    if rms < MIN_RMS {
        return None;
    }

    let rate_f = f64::from(rate);
    // Widen search bounds slightly past [20 Hz, 20 kHz] so boundary notes sit strictly inside the bracket.
    let min_omega = TAU * (MIN_HZ - 1.0) / rate_f;
    let max_omega = TAU * (MAX_HZ + 1.0).min(0.498 * rate_f) / rate_f;
    let mut omega = coarse_omega(sound, rate)?;

    // Progressive length quadrupling keeps each stage inside the mainlobe of the next length,
    // even for 60-second recordings where the mainlobe is only 0.017 Hz wide.
    let n = sound.len();
    let mut cur_len = n.min(65_536);
    let mut half_span = 2.0 * TAU / cur_len as f64;

    loop {
        let slice = loudest_slice(sound, cur_len);
        let lo = (omega - half_span).max(min_omega);
        let hi = (omega + half_span).min(max_omega);
        omega = refine_omega_on_slice(slice, lo, hi);

        if cur_len == n {
            break;
        }
        let prev_len = cur_len;
        cur_len = (cur_len * 4).min(n);
        half_span = 0.75 * TAU / prev_len as f64;
    }

    let hz = omega * rate_f / TAU;
    if !(19.9..=20_000.1).contains(&hz) || hz >= 0.499 * rate_f {
        return None;
    }

    let (fit_energy, _, a_l, b_l, a_r, b_r) = eval_fit(sound, omega);
    if !fit_energy.is_finite() || fit_energy / sig_energy < CLEAR_NOTE_RATIO {
        return None;
    }

    Some(FitResult { omega, a_l, b_l, a_r, b_r, fit_energy })
}

/// The frequency of one pure note, in Hz, for a note between 20 Hz and 20 kHz that lasts at least half a second.
/// Exact to one part in a million over 5 seconds. `None` when there is no clear note.
pub fn pitch(sound: &[Frame], rate: u32) -> Option<f64> {
    let fit = fit_note(sound, rate)?;
    Some(fit.omega * f64::from(rate) / TAU)
}

/// Everything in the sound that isn't the pure note itself, against the level of the note, in dB. The note is fitted
/// on the sound itself: its exact frequency, level and phase. False notes, hiss, wobbles and drop-outs all count.
/// The worst side counts, against the level of the note over both sides, so a clean side can't hide a noisy one.
/// A side that is too quiet or silent isn't noise: compare the levels to see that. `None` when there is no clear note.
pub fn noise(sound: &[Frame], rate: u32) -> Option<f64> {
    let fit = fit_note(sound, rate)?;

    // Direct residual pass avoids catastrophic cancellation when the noise floor is below -140 dB.
    let n = sound.len();
    let half = 0.5 * (n as f64 - 1.0);
    let (d_sin, d_cos) = fit.omega.sin_cos();
    let mut sin_t = 0.0_f64;
    let mut cos_t = 1.0_f64;
    let mut err_l = 0.0_f64;
    let mut err_r = 0.0_f64;

    const RESYNC: usize = 4096;
    for (i, &[l_raw, r_raw]) in sound.iter().enumerate() {
        if i.is_multiple_of(RESYNC) {
            let t = i as f64 - half;
            let (s, c) = (fit.omega * t).sin_cos();
            sin_t = s;
            cos_t = c;
        }
        let el = f64::from(l_raw) - (fit.a_l * cos_t + fit.b_l * sin_t);
        let er = f64::from(r_raw) - (fit.a_r * cos_t + fit.b_r * sin_t);
        err_l += el * el;
        err_r += er * er;

        let next_s = sin_t * d_cos + cos_t * d_sin;
        let next_c = cos_t * d_cos - sin_t * d_sin;
        sin_t = next_s;
        cos_t = next_c;
    }

    // Twice the worst side: the same as the sum of both when they are equally noisy.
    let err_energy = 2.0 * err_l.max(err_r);
    if err_energy <= 0.0 { Some(f64::NEG_INFINITY) } else { Some(10.0 * (err_energy / fit.fit_energy).log10()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks;

    #[test]
    fn pitch_exact_to_one_part_in_a_million_over_5_seconds() {
        let cases = [
            (44_100, 20.0),
            (44_100, 440.0),
            (44_100, 20_000.0),
            (48_000, 20.0),
            (48_000, 440.123456),
            (48_000, 20_000.0),
            (96_000, 20.0),
            (96_000, 1234.56789),
            (96_000, 20_000.0),
        ];
        let mut worst_ppm = 0.0_f64;
        for (rate, hz) in cases {
            let sound = tracks::note(rate, rate as usize * 5, hz, 0.9);
            let got = pitch(&sound, rate).expect("clear note");
            let rel_err = (got - hz).abs() / hz;
            worst_ppm = worst_ppm.max(rel_err * 1e6);
            assert!(rel_err < 1e-7, "rate {rate} hz {hz}: got {got:.8} (rel err {rel_err:.2e})");
        }
        eprintln!("pitch worst 5s error across [20..20000 Hz, 44.1..96 kHz]: {worst_ppm:.4} ppm");
    }

    #[test]
    fn middle_dropout_dc_offset_and_mismatched_channels() {
        let rate = 48_000;
        let n = rate as usize * 6;
        let mut s = tracks::note(rate, n, 440.0, 0.8);
        // Silence the entire middle 2 seconds (33% dropout).
        for f in &mut s[rate as usize * 2..rate as usize * 4] {
            *f = [0.0, 0.0];
        }
        let hz = pitch(&s, rate).expect("pitch with middle dropout");
        assert!((hz - 440.0).abs() < 0.01, "got {hz}");
        let n_db = noise(&s, rate).expect("noise with middle dropout");
        assert!(n_db > -6.0, "33% dropout should be loud noise: {n_db:.2} dB");

        // DC offset of 0.01 must count as noise.
        let mut dc = tracks::note(rate, rate as usize, 440.0, 0.8);
        for f in &mut dc {
            f[0] += 0.01;
            f[1] += 0.01;
        }
        let dc_db = noise(&dc, rate).expect("dc noise");
        assert!(dc_db > -38.0 && dc_db < -32.0, "DC offset noise = {dc_db:.2} dB");

        // Different frequencies on L and R must return None.
        let a = tracks::note(rate, rate as usize, 440.0, 0.8);
        let b = tracks::note(rate, rate as usize, 660.0, 0.8);
        let split: Vec<Frame> = a.iter().zip(&b).map(|(x, y)| [x[0], y[1]]).collect();
        assert_eq!(pitch(&split, rate), None);
        assert_eq!(noise(&split, rate), None);
    }

    #[test]
    fn pitch_works_on_half_second_notes() {
        for hz in [20.0, 440.0, 15_000.0] {
            let sound = tracks::note(48_000, 24_000, hz, 0.8);
            let got = pitch(&sound, 48_000).expect("half-second note");
            let rel_err = (got - hz).abs() / hz;
            assert!(rel_err < 1e-5, "half-second {hz} Hz: got {got}");
        }
    }

    #[test]
    fn pure_note_noise_floor_and_known_faults() {
        let rate = 48_000;
        let n = rate as usize * 2;
        let pure = tracks::note(rate, n, 440.0, 0.9);
        let floor = noise(&pure, rate).expect("pure note");
        assert!(floor < -130.0, "pure note floor too high: {floor:.2} dB");

        // False note at -60 dB below fundamental.
        let mut with_false = pure.clone();
        let spur = tracks::note(rate, n, 1320.0, 0.9 * 1e-3);
        for (a, b) in with_false.iter_mut().zip(&spur) {
            a[0] += b[0];
            a[1] += b[1];
        }
        let got_false = noise(&with_false, rate).expect("with false note");
        assert!((got_false - (-60.0)).abs() < 0.2, "false note at -60 dB measured {got_false:.2} dB");

        // Drop-out of 10 ms inside 2 seconds (-23 dB expected).
        let mut dropout = pure.clone();
        for f in &mut dropout[48_000..48_480] {
            *f = [0.0, 0.0];
        }
        let got_drop = noise(&dropout, rate).expect("with dropout");
        assert!(got_drop > -25.0 && got_drop < -20.0, "10 ms dropout measured {got_drop:.2} dB");

        // Slow pitch wobble (+/- 0.2 Hz at 0.5 Hz modulation over 4 seconds) must show up as noise.
        let n_wobble = rate as usize * 4;
        let mut wobbled = Vec::with_capacity(n_wobble);
        let mut phase = 0.0_f64;
        for i in 0..n_wobble {
            let t = i as f64 / f64::from(rate);
            let inst_hz = 440.0 + 0.2 * (TAU * 0.5 * t).sin();
            phase += TAU * inst_hz / f64::from(rate);
            let (s, c) = phase.sin_cos();
            wobbled.push([(0.9 * s) as f32, (-0.9 * c) as f32]);
        }
        let got_wobble = noise(&wobbled, rate).expect("wobbled note");
        assert!(got_wobble > -20.0, "slow pitch wobble hidden: {got_wobble:.2} dB");
    }

    #[test]
    fn a_clean_side_does_not_hide_a_noisy_one() {
        let rate = 48_000;
        let pure = tracks::note(rate, rate as usize, 440.0, 0.8);
        let spur = tracks::note(rate, rate as usize, 1320.0, 0.8 * 1e-3);
        for side in 0..2 {
            let mut one = pure.clone();
            for (a, b) in one.iter_mut().zip(&spur) {
                a[side] += b[side];
            }
            let got = noise(&one, rate).expect("a clear note");
            assert!((got - (-60.0)).abs() < 0.2, "side {side}: {got:.2} dB");
        }
    }

    #[test]
    fn no_clear_note_returns_none() {
        let rate = 48_000;
        let n = rate as usize;
        // Silence.
        assert_eq!(pitch(&vec![[0.0; 2]; n], rate), None);
        assert_eq!(noise(&vec![[0.0; 2]; n], rate), None);
        // Low notes chord (4 notes per channel).
        let chord = tracks::low_notes(rate, n);
        assert_eq!(pitch(&chord, rate), None);
        assert_eq!(noise(&chord, rate), None);
        // Two equal notes.
        let a = tracks::note(rate, n, 440.0, 0.4);
        let b = tracks::note(rate, n, 660.0, 0.4);
        let two: Vec<Frame> = a.iter().zip(&b).map(|(x, y)| [x[0] + y[0], x[1] + y[1]]).collect();
        assert_eq!(pitch(&two, rate), None);
        assert_eq!(noise(&two, rate), None);
        // Out of range (5 Hz).
        let sub = tracks::note(rate, n, 5.0, 0.8);
        assert_eq!(pitch(&sub, rate), None);
    }
}
