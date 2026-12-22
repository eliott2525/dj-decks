//! Fast deterministic tests for the Signalsmith Stretch grain machine:
//! - trait invariants, determinism, bad inputs, multiple sample rates
//! - kicks at all 11 tempos, moving tempo, 1-hour position, and silence wake-up
//! - bass (55 Hz), mid (440 Hz), chords, noise, full mix across all 11 tempos
//! - stereo coherence and unity pass-through
//! - the four user reports (looped 440 Hz, reset rise, moving-tempo delay, level drift)

use std::f64::consts::PI;

use deck_core::{Frame, SILENCE, Stretch, blend};
use stretch_signalsmith::make;

const RATE: u32 = 48_000;
const RATE_F: f64 = RATE as f64;
const TEMPOS_PCT: [f64; 11] = [-16.0, -8.0, -4.0, -1.0, -0.1, 0.0, 0.1, 1.0, 4.0, 8.0, 16.0];

fn render<F>(stretch: &mut dyn Stretch, track: &[Frame], start_pos: f64, out_frames: usize, speed_fn: F) -> Vec<Frame>
where
    F: Fn(f64) -> f64,
{
    let hop = stretch.hop();
    let reach = stretch.reach();
    let behind = stretch.behind();
    let lead = stretch.lead();

    stretch.begin();
    let n0 = behind as isize - (lead * hop) as isize;
    let total_grains = lead + out_frames.div_ceil(hop);

    let mut grain_pos = Vec::with_capacity(total_grains);
    let s0 = speed_fn(0.0);
    let mut cur_m = start_pos + (n0 as f64) * s0;
    let mut prev_m_int = cur_m.round() as isize;
    grain_pos.push((prev_m_int, hop));

    for g in 1..total_grains {
        let n_prev = (n0 + ((g - 1) * hop) as isize) as f64;
        let n_mid = n_prev + 0.5 * hop as f64;
        let s = if n_mid < 0.0 { s0 } else { speed_fn(n_mid) };
        cur_m += (hop as f64) * s;
        let m_int = cur_m.round() as isize;
        let moved = (m_int - prev_m_int).clamp(0, (2 * hop) as isize) as usize;
        grain_pos.push((m_int, moved));
        prev_m_int = m_int;
    }

    let mut material = vec![SILENCE; 2 * reach];
    let mut grain_out = vec![SILENCE; hop];
    let mut result = Vec::with_capacity(out_frames);

    for (g, &(center, moved)) in grain_pos.iter().enumerate() {
        for (i, dst) in material.iter_mut().enumerate() {
            let idx = center - reach as isize + i as isize;
            *dst = if idx >= 0 && (idx as usize) < track.len() { track[idx as usize] } else { SILENCE };
        }
        stretch.grain(&material, moved, &mut grain_out);
        if g >= lead {
            let take = (out_frames - result.len()).min(hop);
            result.extend_from_slice(&grain_out[..take]);
        }
    }
    result
}

fn make_kick(len: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; len];
    let mut phase = 0.0_f64;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f64 / RATE_F;
        let freq = 48.0 + 140.0 * (-t / 0.025).exp();
        phase += 2.0 * PI * freq / RATE_F;
        let env = (t / 0.0008).min(1.0) * (-t / 0.12).exp();
        let click = if t < 0.002 { (1.0 - t / 0.002) * (2.0 * PI * 1800.0 * t).sin() * 0.35 } else { 0.0 };
        *s = (0.85 * (phase.sin() * env + click)) as f32;
    }
    out
}

fn make_sine(seconds: f64, freq: f64, amp: f32) -> Vec<Frame> {
    let n = (seconds * RATE_F).round() as usize;
    (0..n)
        .map(|i| {
            let v = (2.0 * PI * freq * i as f64 / RATE_F).sin() as f32 * amp;
            [v, v]
        })
        .collect()
}

fn measure_sine(sig: &[Frame], freq: f64, orig_amp: f32) -> (f64, f64, f64, f64) {
    let skip = (0.2 * RATE_F) as usize;
    let end = sig.len().saturating_sub((0.1 * RATE_F) as usize);
    let slice = &sig[skip..end];
    let half = slice.len() / 2;

    let dft_phase = |seg: &[Frame]| {
        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for (i, f) in seg.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / seg.len() as f64).cos();
            let ang = 2.0 * PI * freq * i as f64 / RATE_F;
            let x = f[0] as f64 * w;
            re += x * ang.cos();
            im -= x * ang.sin();
        }
        im.atan2(re)
    };
    let p0 = dft_phase(&slice[..half]);
    let p1 = dft_phase(&slice[half..2 * half]);
    let mut dp = (p1 - p0) - 2.0 * PI * freq * half as f64 / RATE_F;
    dp = (dp + PI).rem_euclid(2.0 * PI) - PI;
    let est_freq = freq + dp * RATE_F / (2.0 * PI * half as f64);
    let cents = 1200.0 * (est_freq / freq).log2();

    let (mut sc, mut ss, mut cc, mut s2, mut cs, mut total_e) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, f) in slice.iter().enumerate() {
        let ang = 2.0 * PI * est_freq * i as f64 / RATE_F;
        let (c, s) = (ang.cos(), ang.sin());
        let x = f[0] as f64;
        sc += x * c;
        ss += x * s;
        cc += c * c;
        s2 += s * s;
        cs += c * s;
        total_e += x * x;
    }
    let det = cc * s2 - cs * cs;
    let a = (sc * s2 - ss * cs) / det;
    let b = (cc * ss - cs * sc) / det;
    let mut resid_e = 0.0_f64;
    for (i, f) in slice.iter().enumerate() {
        let ang = 2.0 * PI * est_freq * i as f64 / RATE_F;
        let d = f[0] as f64 - (a * ang.cos() + b * ang.sin());
        resid_e += d * d;
    }
    let thdn_db = 10.0 * ((resid_e + 1e-30) / (total_e + 1e-30)).log10();
    let rms = (total_e / slice.len() as f64).sqrt();
    let orig_rms = orig_amp as f64 / 2.0_f64.sqrt();
    let level_db = 20.0 * ((rms + 1e-12) / orig_rms).log10();

    let cycles = (0.040 * freq).round().max(2.0);
    let win = (cycles * RATE_F / freq).round() as usize;
    let (mut min_r, mut max_r) = (f64::MAX, 0.0_f64);
    for chunk in slice.chunks_exact(win) {
        let e: f64 = chunk.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / win as f64;
        let r = e.sqrt();
        min_r = min_r.min(r);
        max_r = max_r.max(r);
    }
    let wobble_db = 20.0 * ((max_r + 1e-12) / (min_r + 1e-12)).log10();
    (cents, thdn_db, level_db, wobble_db)
}

fn kick_onset50_and_peak(sig: &[Frame], expected: usize, orig_t50: f64, orig_pk: f32) -> (f64, f64) {
    let lo = expected.saturating_sub(960);
    let hi = (expected + 1920).min(sig.len());
    let mut peak = 0.0_f32;
    let mut pk_i = lo;
    for (i, f) in sig.iter().enumerate().take(hi).skip(lo) {
        if f[0].abs() > peak {
            peak = f[0].abs();
            pk_i = i;
        }
    }
    let scan_lo = expected.saturating_sub(720);
    let mut t50 = pk_i;
    for (i, f) in sig.iter().enumerate().take(pk_i + 1).skip(scan_lo) {
        if f[0].abs() >= peak * 0.50 {
            t50 = i;
            break;
        }
    }
    let err_ms = (t50 as f64 - expected as f64 - orig_t50) * 1000.0 / RATE_F;
    let pk_db = 20.0 * ((peak as f64 + 1e-12) / orig_pk as f64).log10();
    (err_ms, pk_db)
}

fn hf_peak_db_above_3khz(sig: &[Frame], start: usize, end: usize) -> f64 {
    let fc = 3000.0_f64;
    let k = (PI * fc / RATE_F).tan();
    let k2 = k * k;
    let coeffs = |q: f64| {
        let norm = 1.0 / (1.0 + k / q + k2);
        (norm, -2.0 * norm, norm, 2.0 * (k2 - 1.0) * norm, (1.0 - k / q + k2) * norm)
    };
    let s1 = coeffs(0.54119610);
    let s2 = coeffs(1.30656296);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let (mut u1, mut u2, mut z1, mut z2) = (0.0, 0.0, 0.0, 0.0);
    let mut peak = 0.0_f64;
    let warm = start.saturating_sub(2400);
    let end = end.min(sig.len());
    for (i, frame) in sig.iter().enumerate().take(end).skip(warm) {
        let x0 = frame[0] as f64;
        let y0 = s1.0 * x0 + s1.1 * x1 + s1.2 * x2 - s1.3 * y1 - s1.4 * y2;
        x2 = x1;
        x1 = x0;
        y2 = y1;
        y1 = y0;
        let z0 = s2.0 * y0 + s2.1 * u1 + s2.2 * u2 - s2.3 * z1 - s2.4 * z2;
        u2 = u1;
        u1 = y0;
        z2 = z1;
        z1 = z0;
        if i >= start {
            peak = peak.max(z0.abs());
        }
    }
    20.0 * (peak + 1e-15).log10()
}

#[test]
fn invariants_rates_determinism_and_bad_inputs() {
    for rate in [0, 8_000, 22_050, 44_100, 48_000, 88_200, 96_000, 192_000, 1_000_000] {
        let s = make(rate);
        assert!(s.hop() > 0);
        assert!(s.reach() >= s.hop());
        assert!(s.lead() <= 8, "rate {rate} lead={} exceeds 8", s.lead());
        let eff_rate = rate.clamp(8_000, 384_000) as f64;
        let reach_ms = s.reach() as f64 * 1000.0 / eff_rate;
        assert!(reach_ms <= 50.0, "rate {rate} reach={reach_ms:.1} ms exceeds 50 ms");
    }

    // Determinism across `begin()`, including freeze (`moved = 0`) and arbitrary initial `moved`.
    let mut s = make(RATE);
    let hop = s.hop();
    let reach = s.reach();
    let mat = make_sine((2 * reach) as f64 / RATE_F, 220.0, 0.7);
    let mut out_a = vec![SILENCE; hop];
    let mut out_b = vec![SILENCE; hop];

    s.begin();
    s.grain(&mat, 0, &mut out_a);
    s.grain(&mat, 0, &mut out_a);
    s.grain(&mat, hop + 10, &mut out_a);

    // Pollute internal state with bad values and different speeds before resetting.
    let bad = vec![[f32::NAN, f32::NEG_INFINITY]; 2 * reach];
    let mut junk = vec![[99.0, -99.0]; hop];
    s.grain(&bad, usize::MAX, &mut junk);
    for f in &junk {
        assert!(f[0].is_finite() && f[1].is_finite());
    }
    // Short slices must not panic.
    s.grain(&[], hop, &mut junk);
    s.grain(&mat, hop, &mut []);

    s.begin();
    s.grain(&mat, usize::MAX, &mut out_b);
    s.grain(&mat, 0, &mut out_b);
    s.grain(&mat, hop + 10, &mut out_b);
    assert_eq!(out_a, out_b, "result depended on history before begin() or initial moved");
}

#[test]
fn unity_passthrough_matches_material() {
    let mut s = make(RATE);
    let track = make_sine(1.5, 440.0, 0.8);
    let out = render(s.as_mut(), &track, 0.0, RATE as usize, |_| 1.0);

    let (mut sig_e, mut err_e) = (0.0_f64, 0.0_f64);
    for i in (0.1 * RATE_F) as usize..(0.9 * RATE_F) as usize {
        let x = track[i][0] as f64;
        let d = out[i][0] as f64 - x;
        sig_e += x * x;
        err_e += d * d;
    }
    let resid_db = 10.0 * ((err_e + 1e-30) / (sig_e + 1e-30)).log10();
    assert!(resid_db < -110.0, "1.0x pass-through residual {resid_db:.1} dB is too high");
}

#[test]
fn kicks_land_on_time_all_tempos_moving_and_after_one_hour() {
    let mut s = make(RATE);
    let kick = make_kick((0.25 * RATE_F) as usize);
    let orig_pk = kick.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let orig_t50 = kick.iter().position(|x| x.abs() >= orig_pk * 0.50).expect("50% onset") as f64;

    let mut track = vec![SILENCE; (3.0 * RATE_F) as usize];
    let mut positions = Vec::new();
    for k in 0..4 {
        let pos = ((0.5 + 0.5 * k as f64) * RATE_F) as usize;
        positions.push(pos);
        for (i, &v) in kick.iter().enumerate() {
            track[pos + i] = [v, v];
        }
    }

    for pct in TEMPOS_PCT {
        let spd = 1.0 + pct / 100.0;
        let out_len = (2.6 / spd * RATE_F) as usize;
        let out = render(s.as_mut(), &track, 0.0, out_len, |_| spd);
        for &kp in &positions[1..3] {
            let exp = (kp as f64 / spd).round() as usize;
            let (err_ms, pk_db) = kick_onset50_and_peak(&out, exp, orig_t50, orig_pk);
            assert!(err_ms.abs() < 1.0, "kick @ {pct:+.1}% landed {err_ms:+.3} ms off");
            assert!(pk_db > -1.5, "kick @ {pct:+.1}% lost too much peak ({pk_db:+.2} dB)");
        }
    }

    // Moving tempo: continuous -16% -> +16% -> -16% sweep over 6 seconds.
    let mut move_track = vec![SILENCE; (7.0 * RATE_F) as usize];
    let mut move_pos = Vec::new();
    for k in 0..12 {
        let pos = ((0.5 + 0.5 * k as f64) * RATE_F) as usize;
        move_pos.push(pos);
        for (i, &v) in kick.iter().enumerate() {
            move_track[pos + i] = [v, v];
        }
    }
    let speed_fn = |n: f64| 1.0 + 0.16 * (2.0 * PI * n / (6.0 * RATE_F)).sin();
    let out_len = (6.0 * RATE_F) as usize;
    let out = render(s.as_mut(), &move_track, 0.0, out_len, speed_fn);
    let mut m_of_n = Vec::with_capacity(out_len);
    let mut acc = 0.0_f64;
    for n in 0..out_len {
        m_of_n.push(acc);
        acc += speed_fn(n as f64 + 0.5);
    }
    for &kp in &move_pos {
        if (kp as f64) < acc - 5000.0 {
            let exp_n = m_of_n.partition_point(|&m| m < kp as f64);
            let (err_ms, pk_db) = kick_onset50_and_peak(&out, exp_n, orig_t50, orig_pk);
            assert!(err_ms.abs() < 1.0, "moving-tempo kick@{kp} landed {err_ms:+.3} ms off");
            assert!(pk_db > -2.0, "moving-tempo kick@{kp} peak dropped ({pk_db:+.2} dB)");
        }
    }

    // 1-hour exact position check: start_pos at 1 hour (172,800,000 frames) at +8% and -8%.
    let hop = s.hop();
    let reach = s.reach();
    let behind = s.behind();
    let lead = s.lead();
    for spd in [0.92_f64, 1.08_f64] {
        let one_hour_out: usize = 3600 * RATE as usize;
        let kick_out = one_hour_out + 24_000;
        let kick_mat = (kick_out as f64 * spd).round() as isize;
        let first_grain = (one_hour_out / hop).saturating_sub(lead + 4);
        let n0 = behind as isize - (lead * hop) as isize;
        s.begin();
        let mut mat = vec![SILENCE; 2 * reach];
        let mut gout = vec![SILENCE; hop];
        let mut cap = Vec::new();
        let cap_start = kick_out - 2400;
        let cap_end = kick_out + 2400;
        let mut prev_m = (((n0 + (first_grain * hop) as isize) as f64) * spd).round() as isize;
        for step in 0..200usize {
            let g = first_grain + step;
            let n_g = n0 + (g * hop) as isize;
            let m_g = (n_g as f64 * spd).round() as isize;
            let moved = if step == 0 { hop } else { (m_g - prev_m).clamp(0, (2 * hop) as isize) as usize };
            prev_m = m_g;
            for (i, d) in mat.iter_mut().enumerate() {
                let idx = m_g - reach as isize + i as isize;
                let off = idx - kick_mat;
                let v = if off >= 0 && (off as usize) < kick.len() { kick[off as usize] } else { 0.0 };
                *d = [v, v];
            }
            s.grain(&mat, moved, &mut gout);
            if step >= lead {
                let out_start = (g - lead) * hop;
                for (j, &f) in gout.iter().enumerate() {
                    let o = out_start + j;
                    if o >= cap_start && o < cap_end {
                        cap.push(f);
                    }
                }
            }
        }
        let (err_ms, _) = kick_onset50_and_peak(&cap, 2400, orig_t50, orig_pk);
        assert!(err_ms.abs() < 1.0, "1-hour kick @ {spd}x landed {err_ms:+.3} ms off");
    }
}

#[test]
fn bass_and_mid_pitch_level_and_stability_all_tempos() {
    let mut s = make(RATE);
    let bass55 = make_sine(2.0, 55.0, 0.8);
    let tone440 = make_sine(2.0, 440.0, 0.8);

    for pct in TEMPOS_PCT {
        let spd = 1.0 + pct / 100.0;
        let out55 = render(s.as_mut(), &bass55, 0.0, (1.4 * RATE_F) as usize, |_| spd);
        let (c55, thd55, db55, wob55) = measure_sine(&out55, 55.0, 0.8);
        assert!(c55.abs() < 1.0, "55 Hz @ {pct:+.1}% pitch error {c55:+.3} cents");
        assert!(db55.abs() < 0.1, "55 Hz @ {pct:+.1}% level error {db55:+.3} dB");
        assert!(wob55 < 0.15, "55 Hz @ {pct:+.1}% wobble {wob55:.3} dB");
        assert!(thd55 < -45.0, "55 Hz @ {pct:+.1}% THD+N {thd55:.1} dB");

        let out440 = render(s.as_mut(), &tone440, 0.0, (1.4 * RATE_F) as usize, |_| spd);
        let (c440, thd440, db440, wob440) = measure_sine(&out440, 440.0, 0.8);
        assert!(c440.abs() < 1.0, "440 Hz @ {pct:+.1}% pitch error {c440:+.3} cents");
        assert!(db440.abs() < 0.1, "440 Hz @ {pct:+.1}% level error {db440:+.3} dB");
        assert!(wob440 < 0.15, "440 Hz @ {pct:+.1}% wobble {wob440:.3} dB");
        assert!(thd440 < -50.0, "440 Hz @ {pct:+.1}% THD+N {thd440:.1} dB");
    }
}

#[test]
fn stereo_coherence_and_mono_sum() {
    let mut s = make(RATE);
    let mono: Vec<Frame> = (0..(2 * RATE as usize))
        .map(|i| {
            let t = i as f64 / RATE_F;
            let v = (0.4 * (2.0 * PI * 110.0 * t).sin() + 0.3 * (2.0 * PI * 440.0 * t).sin()) as f32;
            [v, v]
        })
        .collect();
    let out = render(s.as_mut(), &mono, 0.0, RATE as usize, |_| 1.08);
    let max_lr_diff = out.iter().map(|f| (f[0] - f[1]).abs()).fold(0.0_f32, f32::max);
    assert!(max_lr_diff < 1e-3, "dual-mono L/R diverged by {max_lr_diff:.3e}");

    let stereo: Vec<Frame> = (0..(2 * RATE as usize))
        .map(|i| {
            let t = i as f64 / RATE_F;
            let l = (0.4 * (2.0 * PI * 110.0 * t).sin() + 0.3 * (2.0 * PI * 330.0 * t).sin()) as f32;
            let r = (0.4 * (2.0 * PI * 110.0 * t + 0.2).sin() + 0.3 * (2.0 * PI * 330.0 * t + 0.4).sin()) as f32;
            [l, r]
        })
        .collect();
    let mono_rms =
        |sl: &[Frame]| (sl.iter().map(|f| (0.5 * (f[0] + f[1]) as f64).powi(2)).sum::<f64>() / sl.len() as f64).sqrt();
    let orig_m = mono_rms(&stereo[10_000..40_000]);
    let out_st = render(s.as_mut(), &stereo, 0.0, RATE as usize, |_| 1.08);
    let out_m = mono_rms(&out_st[10_000..40_000]);
    let diff_db = 20.0 * (out_m / orig_m).log10();
    assert!(diff_db.abs() < 0.1, "stereo mono-sum shifted by {diff_db:+.3} dB");
}

#[test]
fn four_user_reports_checked() {
    let mut s = make(RATE);

    // Report 1: Looped 440 Hz note joined with deck_core::blend (10 ms) does not crackle above steady floor.
    let loop_len = 24_048usize; // non-integer number of 440 Hz cycles
    let b_len = (0.010 * RATE_F) as usize;
    let b = blend(b_len);
    let start = 24_000isize;
    let tone = |idx: isize| (2.0 * PI * 440.0 * idx as f64 / RATE_F).sin() as f32 * 0.8;
    let mut looped = vec![SILENCE; 3 * RATE as usize];
    let mut lap_start = 0usize;
    for (i, dst) in looped.iter_mut().enumerate() {
        if i - lap_start >= loop_len {
            lap_start += loop_len;
        }
        let pos = i - lap_start;
        let v = if pos + b_len >= loop_len {
            let k = pos + b_len - loop_len;
            let [fall, rise] = b[k];
            tone(start + pos as isize) * fall + tone(start - (b_len - k) as isize) * rise
        } else {
            tone(start + pos as isize)
        };
        *dst = [v, v];
    }
    for spd in [0.92, 1.0, 1.08] {
        let out = render(s.as_mut(), &looped, 0.0, (2.0 * RATE_F) as usize, |_| spd);
        let seam = (loop_len as f64 / spd).round() as usize;
        let seam_hf = hf_peak_db_above_3khz(&out, seam.saturating_sub(2400), seam + 2400);
        let steady_hf = hf_peak_db_above_3khz(&out, 8_000, 16_000);
        assert!(
            seam_hf < steady_hf + 3.0,
            "loop seam @ {spd}x crackled: seam={seam_hf:.1} dB vs steady={steady_hf:.1} dB"
        );
    }

    // Report 2: First played sound after begin() + lead() has no bent rise (already at full amplitude).
    let tone_full = make_sine(2.0, 440.0, 0.8);
    let out_start = render(s.as_mut(), &tone_full, 24_000.0, 24_000, |_| 1.08);
    let ref_rms = 0.8 / 2.0_f64.sqrt();
    // Exact integer cycle count of 440 Hz (~25 ms = 11 cycles = 1200 frames).
    let cycle_win = 1200usize;
    let first_rms =
        (out_start[..cycle_win].iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / cycle_win as f64).sqrt();
    let first_db = 20.0 * (first_rms / ref_rms).log10();
    assert!(first_db.abs() < 0.1, "first 25 ms after reset was {first_db:+.3} dB (bent rise)");

    // Report 4: Level does not grow over time (10 s at -16% and +16%).
    for spd in [0.84, 1.16] {
        let hop = s.hop();
        let reach = s.reach();
        let lead = s.lead();
        s.begin();
        let mut mat = vec![SILENCE; 2 * reach];
        let mut gout = vec![SILENCE; hop];
        let mut cur_m = 0.0_f64;
        let mut prev_int = 0isize;
        let total_grains = lead + (10 * RATE as usize) / hop;
        let (mut e_early, mut n_early, mut e_late, mut n_late) = (0.0, 0usize, 0.0, 0usize);
        for g in 0..total_grains {
            let moved = if g == 0 {
                hop
            } else {
                cur_m += hop as f64 * spd;
                let mi = cur_m.round() as isize;
                let mv = (mi - prev_int) as usize;
                prev_int = mi;
                mv
            };
            for (i, dst) in mat.iter_mut().enumerate() {
                let idx = prev_int - reach as isize + i as isize;
                let v = (2.0 * PI * 440.0 * idx as f64 / RATE_F).sin() as f32 * 0.5;
                *dst = [v, v];
            }
            s.grain(&mat, moved, &mut gout);
            if g >= lead {
                let sec = ((g - lead) * hop) as f64 / RATE_F;
                if (1.0..2.0).contains(&sec) {
                    for f in &gout {
                        e_early += (f[0] as f64).powi(2);
                        n_early += 1;
                    }
                } else if (8.0..9.0).contains(&sec) {
                    for f in &gout {
                        e_late += (f[0] as f64).powi(2);
                        n_late += 1;
                    }
                }
            }
        }
        let drift_db = 20.0 * ((e_late / n_late as f64).sqrt() / (e_early / n_early as f64).sqrt()).log10();
        assert!(drift_db.abs() < 0.02, "level drifted by {drift_db:+.4} dB over 10s @ {spd}x");
    }

    // Silence -> kick wake-up after > 2*block frames of silence stays on time.
    let kick = make_kick((0.25 * RATE_F) as usize);
    let orig_pk = kick.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let orig_t50 = kick.iter().position(|x| x.abs() >= orig_pk * 0.50).expect("50% onset") as f64;
    let mut wake_track = vec![SILENCE; (3.0 * RATE_F) as usize];
    for (i, dst) in wake_track[4800..9600].iter_mut().enumerate() {
        let v = (2.0 * PI * 440.0 * i as f64 / RATE_F).sin() as f32 * 0.5;
        *dst = [v, v];
    }
    let kp = (2.0 * RATE_F) as usize;
    for (i, &v) in kick.iter().enumerate() {
        wake_track[kp + i] = [v, v];
    }
    let out = render(s.as_mut(), &wake_track, 0.0, (2.4 * RATE_F) as usize, |_| 1.08);
    let exp = (kp as f64 / 1.08).round() as usize;
    let (err_ms, pk_db) = kick_onset50_and_peak(&out, exp, orig_t50, orig_pk);
    assert!(err_ms.abs() < 1.0, "post-silence kick landed {err_ms:+.3} ms off");
    assert!(pk_db > -1.5, "post-silence kick lost peak ({pk_db:+.2} dB)");
}
