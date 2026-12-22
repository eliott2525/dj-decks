//! Unit tests and measurement suite for `BungeeStretch`.
//!
//! Fast deterministic tests run with `cargo test -p stretch-bungee`.
//! The full report across hop adjustments, all 11 tempos, moving tempo, 1-hour drift,
//! denormals, and worst-case grain timing runs with:
//! `cargo test --release -p stretch-bungee -- --ignored --nocapture`

use std::f64::consts::PI;
use std::time::Instant;

use deck_core::{Frame, SILENCE, Stretch};

use crate::{BungeeStretch, make};

const RATE: u32 = 48_000;
const TEMPOS_PCT: [f64; 11] = [-16.0, -8.0, -4.0, -1.0, -0.1, 0.0, 0.1, 1.0, 4.0, 8.0, 16.0];

fn sample_material(track: &[Frame], center: i64, reach: usize, buf: &mut [Frame]) {
    let start = center - reach as i64;
    for (i, slot) in buf.iter_mut().enumerate() {
        let idx = start + i as i64;
        if idx >= 0 && (idx as usize) < track.len() {
            *slot = track[idx as usize];
        } else {
            *slot = SILENCE;
        }
    }
}

/// Runs `stretch` over `track` starting at output frame 0 aligned to track frame `start_track`
/// at constant tempo `ratio`, producing `out_grains * hop` output frames.
fn render_constant(
    stretch: &mut dyn Stretch,
    track: &[Frame],
    start_track: f64,
    ratio: f64,
    out_grains: usize,
) -> Vec<Frame> {
    let hop = stretch.hop();
    let reach = stretch.reach();
    let behind = stretch.behind();
    let lead = stretch.lead();

    let mut mat = vec![SILENCE; 2 * reach];
    let mut grain_out = vec![SILENCE; hop];
    let mut out = Vec::with_capacity(out_grains * hop);

    stretch.begin();
    let mut prev_center: i64 = 0;

    for g in 0..(lead + out_grains) {
        let n_out = behind as i64 + (g as i64 - lead as i64) * hop as i64;
        let ideal = start_track + n_out as f64 * ratio;
        let center = ideal.round() as i64;
        let moved = if g == 0 {
            // Arbitrary first-grain `moved` verifies the implementation ignores it.
            999_999
        } else {
            (center - prev_center).max(0) as usize
        };
        prev_center = center;

        sample_material(track, center, reach, &mut mat);
        stretch.grain(&mat, moved, &mut grain_out);

        if g >= lead {
            out.extend_from_slice(&grain_out);
        }
    }
    out
}

fn make_kick_track(len: usize, rate: u32, kick_positions: &[usize]) -> Vec<Frame> {
    let mut track = vec![SILENCE; len];
    let sr = rate as f64;
    let kick_len = (0.18 * sr) as usize;
    for &pos in kick_positions {
        let mut phase = 0.0;
        for k in 0..kick_len {
            if pos + k >= len {
                break;
            }
            let t = k as f64 / sr;
            let attack = (t / 0.001).min(1.0);
            let env = attack * (-t / 0.045).exp();
            let freq = 48.0 + 132.0 * (-t / 0.012).exp();
            phase += 2.0 * PI * freq / sr;
            let click = if t < 0.0015 { 0.35 * (1.0 - t / 0.0015) * (2.0 * PI * 1800.0 * t).sin() } else { 0.0 };
            let s = (0.8 * env * phase.sin() + click) as f32;
            track[pos + k] = [s, s];
        }
    }
    track
}

fn make_sine_track(len: usize, rate: u32, freq: f64, amp: f32) -> Vec<Frame> {
    let sr = rate as f64;
    (0..len)
        .map(|i| {
            let v = (2.0 * PI * freq * i as f64 / sr).sin() as f32 * amp;
            [v, v]
        })
        .collect()
}

fn make_chord_track(len: usize, rate: u32) -> Vec<Frame> {
    let freqs = [220.0, 277.1826, 329.6276, 415.3047];
    let pans = [0.35f32, 0.45, 0.55, 0.65];
    let sr = rate as f64;
    (0..len)
        .map(|i| {
            let t = i as f64 / sr;
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for (&f, &p) in freqs.iter().zip(pans.iter()) {
                let s = (2.0 * PI * f * t).sin() as f32 * 0.22;
                l += s * (1.0 - p);
                r += s * p;
            }
            [l, r]
        })
        .collect()
}

fn make_noise_track(len: usize, dual_mono: bool) -> Vec<Frame> {
    let mut state = 0x1234_5678_9abc_def0u64;
    let mut next_sample = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let bits = (state >> 40) as i32 - (1 << 23);
        (bits as f32 / (1 << 23) as f32) * 0.5
    };
    (0..len)
        .map(|_| {
            let l = next_sample();
            let r = if dual_mono { l } else { next_sample() };
            [l, r]
        })
        .collect()
}

fn make_mix_track(len: usize, rate: u32) -> Vec<Frame> {
    let beat = (rate / 2) as usize;
    let kicks: Vec<usize> = (1..(len / beat)).map(|b| b * beat).collect();
    let mut mix = make_kick_track(len, rate, &kicks);
    let bass = make_sine_track(len, rate, 55.0, 0.25);
    let chord = make_chord_track(len, rate);
    let noise = make_noise_track(len, false);
    for i in 0..len {
        let hat_env = if (i % (beat / 2)) < (rate as usize / 50) { 0.08 } else { 0.0 };
        mix[i][0] = (mix[i][0] * 0.55 + bass[i][0] + chord[i][0] * 0.6 + noise[i][0] * hat_env).clamp(-0.98, 0.98);
        mix[i][1] = (mix[i][1] * 0.55 + bass[i][1] + chord[i][1] * 0.6 + noise[i][1] * hat_env).clamp(-0.98, 0.98);
    }
    mix
}

/// Finds a kick's onset (frame index) and peak amplitude using a centered 0.5 ms RMS envelope
/// crossing 20% of its local peak.
fn measure_kick_onset(signal: &[Frame], expected: f64, search_radius: usize) -> Option<(f64, f32)> {
    let center = expected.round() as isize;
    let lo = (center - search_radius as isize).max(0) as usize;
    let hi = (center + search_radius as isize).min(signal.len() as isize) as usize;
    let smooth = 24usize;
    if hi <= lo + smooth + 4 {
        return None;
    }

    let len = hi - lo;
    let mut env = vec![0.0f64; len];
    let mut running = 0.0f64;
    let mut raw_peak = 0.0f32;
    for i in 0..len {
        let s = signal[lo + i][0];
        raw_peak = raw_peak.max(s.abs());
        running += (s as f64) * (s as f64);
        if i >= smooth {
            let old = signal[lo + i - smooth][0] as f64;
            running = (running - old * old).max(0.0);
        }
        let out_i = i.saturating_sub(smooth / 2);
        env[out_i] = (running / smooth as f64).sqrt();
    }

    let mut env_peak = 0.0f64;
    let mut peak_idx = 0usize;
    for (i, &v) in env.iter().enumerate() {
        if v > env_peak {
            env_peak = v;
            peak_idx = i;
        }
    }
    if env_peak < 0.02 || raw_peak < 0.05 {
        return None;
    }

    let thresh = env_peak * 0.20;
    let back_start = peak_idx.saturating_sub(400);
    for i in back_start..=peak_idx {
        if env[i] >= thresh {
            if i > back_start {
                let prev = env[i - 1];
                let frac = if env[i] > prev { (thresh - prev) / (env[i] - prev) } else { 0.0 };
                return Some(((lo + i - 1) as f64 + frac, raw_peak));
            }
            return Some(((lo + i) as f64, raw_peak));
        }
    }
    Some(((lo + peak_idx) as f64, raw_peak))
}

/// Measures pitch error (cents), THD+N (dB), RMS level (dB), and cycle-aligned wobble (dB)
/// on a steady pure tone.
fn measure_pure_tone(signal: &[Frame], rate: u32, target_freq: f64) -> (f64, f64, f64, f64) {
    let n = signal.len();
    let skip = n / 8;
    let slice = &signal[skip..(n - skip)];
    let m = slice.len();
    let sr = rate as f64;

    let dft_mag_sq = |f: f64| -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        for (i, frame) in slice.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / m as f64).cos());
            let ang = 2.0 * PI * f * i as f64 / sr;
            let x = frame[0] as f64 * w;
            re += x * ang.cos();
            im -= x * ang.sin();
        }
        re * re + im * im
    };

    let mut lo = target_freq * 0.97;
    let mut hi = target_freq * 1.03;
    let phi = 0.618_033_988_749_894_9;
    for _ in 0..45 {
        let x1 = hi - phi * (hi - lo);
        let x2 = lo + phi * (hi - lo);
        if dft_mag_sq(x1) > dft_mag_sq(x2) {
            hi = x2;
        } else {
            lo = x1;
        }
    }
    let best_f = 0.5 * (lo + hi);
    let cents = 1200.0 * (best_f / target_freq).log2();

    let mut s_cc = 0.0;
    let mut s_ss = 0.0;
    let mut s_cs = 0.0;
    let mut s_xc = 0.0;
    let mut s_xs = 0.0;
    for (i, frame) in slice.iter().enumerate() {
        let ang = 2.0 * PI * best_f * i as f64 / sr;
        let c = ang.cos();
        let s = ang.sin();
        let x = frame[0] as f64;
        s_cc += c * c;
        s_ss += s * s;
        s_cs += c * s;
        s_xc += x * c;
        s_xs += x * s;
    }
    let det = s_cc * s_ss - s_cs * s_cs;
    let a = (s_xc * s_ss - s_xs * s_cs) / det;
    let b = (s_xs * s_cc - s_xc * s_cs) / det;

    let mut sig_pow = 0.0;
    let mut err_pow = 0.0;
    for (i, frame) in slice.iter().enumerate() {
        let ang = 2.0 * PI * best_f * i as f64 / sr;
        let fit = a * ang.cos() + b * ang.sin();
        let x = frame[0] as f64;
        sig_pow += fit * fit;
        let e = x - fit;
        err_pow += e * e;
    }
    let rms_db = 10.0 * (sig_pow / m as f64).max(1e-30).log10();
    let thdn_db = 10.0 * (err_pow / sig_pow.max(1e-30)).max(1e-30).log10();

    // Whole-cycle RMS blocks avoid phase-beating false wobble on low bass frequencies.
    let cycles = (0.055 * target_freq).round().max(1.0);
    let win = (cycles * sr / target_freq).round() as usize;
    let mut min_blk = f64::INFINITY;
    let mut max_blk = f64::NEG_INFINITY;
    for chunk in slice.chunks_exact(win) {
        let p = chunk.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / win as f64;
        let db = 10.0 * p.max(1e-30).log10();
        min_blk = min_blk.min(db);
        max_blk = max_blk.max(db);
    }
    let wobble_db = max_blk - min_blk;

    (cents, thdn_db, rms_db, wobble_db)
}

fn rms_db(signal: &[Frame]) -> f64 {
    let p: f64 = signal.iter().map(|f| 0.5 * ((f[0] as f64).powi(2) + (f[1] as f64).powi(2))).sum::<f64>()
        / signal.len().max(1) as f64;
    10.0 * p.max(1e-30).log10()
}

#[test]
fn behind_reach_lead_and_passthrough_exact() {
    let mut s = make(RATE);
    let hop = s.hop();
    let reach = s.reach();
    let behind = s.behind();
    let lead = s.lead();

    assert_eq!(hop, 512);
    assert_eq!(reach, 2048);
    assert_eq!(behind, 2 * hop);
    assert_eq!(lead, 3);

    // At moved == hop, COLA-normalized output matches input to float32 FFT precision.
    let track = make_sine_track(RATE as usize * 3, RATE, 440.0, 0.8);
    let start = RATE as usize;
    let out = render_constant(s.as_mut(), &track, start as f64, 1.0, 120);

    let mut err_pow = 0.0;
    let mut sig_pow = 0.0;
    for (i, &frame) in out.iter().enumerate() {
        let ref_f = track[start + i];
        sig_pow += (ref_f[0] as f64).powi(2);
        err_pow += ((frame[0] - ref_f[0]) as f64).powi(2);
        assert_eq!(frame[0], frame[1], "stereo mismatch at frame {i}");
    }
    let residual_db = 10.0 * (err_pow / sig_pow).max(1e-30).log10();
    assert!(residual_db < -115.0, "passthrough residual too high: {residual_db:.2} dB");
}

#[test]
fn noise_level_stays_within_0_1db_and_kick_has_no_pre_ringing() {
    let mut s = make(RATE);
    let noise = make_noise_track(RATE as usize * 4, false);
    let ref_noise_db = rms_db(&noise);
    let out_grains = ((RATE as f64 * 2.0) / s.hop() as f64) as usize;
    for &pct in &[-16.0, -4.0, 0.0, 4.0, 16.0] {
        let out = render_constant(s.as_mut(), &noise, RATE as f64, 1.0 + pct / 100.0, out_grains);
        // Skip first 0.25 s while the smooth level follower settles.
        let steady = &out[(RATE as usize / 4)..];
        let diff = (rms_db(steady) - ref_noise_db).abs();
        assert!(diff < 0.1, "noise level diff {diff:.3} dB at {pct}%");
    }

    // Isolated kick must have virtually no pre-ringing 5..40 ms before its onset.
    let beat = (RATE / 2) as usize;
    let kicks = vec![2 * beat, 3 * beat, 4 * beat];
    let track = make_kick_track(RATE as usize * 4, RATE, &kicks);
    for &pct in &[-16.0, -4.0, 4.0, 16.0] {
        let ratio = 1.0 + pct / 100.0;
        let out = render_constant(s.as_mut(), &track, beat as f64, ratio, out_grains);
        let exp = (kicks[1] - beat) as f64 / ratio;
        let pre_lo = (exp - RATE as f64 * 0.040).round() as usize;
        let pre_hi = (exp - RATE as f64 * 0.005).round() as usize;
        let pre_peak = out[pre_lo..pre_hi].iter().map(|f| f[0].abs()).fold(0.0f32, f32::max);
        let pre_db = 20.0 * pre_peak.max(1e-7).log10();
        assert!(pre_db < -80.0, "pre-ringing {pre_db:.1} dB at {pct}%");
    }
}

#[test]
fn begin_forgets_everything_bit_for_bit() {
    let track = make_sine_track(RATE as usize * 2, RATE, 330.0, 0.7);
    let loud = make_noise_track(RATE as usize * 2, false);

    let mut fresh = make(RATE);
    let out_fresh = render_constant(fresh.as_mut(), &track, RATE as f64 * 0.5, 1.08, 40);

    let mut reused = make(RATE);
    let _ = render_constant(reused.as_mut(), &loud, RATE as f64 * 0.5, 0.88, 60);
    let out_reused = render_constant(reused.as_mut(), &track, RATE as f64 * 0.5, 1.08, 40);

    assert_eq!(out_fresh, out_reused, "begin() leaked prior state");
}

#[test]
fn impulses_land_exact_across_all_tempos() {
    let mut s = make(RATE);
    let beat = (RATE / 2) as usize;
    let positions: Vec<usize> = (2..10).map(|b| b * beat).collect();
    let mut track = vec![SILENCE; RATE as usize * 6];
    for &p in &positions {
        track[p] = [0.9, 0.9];
    }

    for &pct in &TEMPOS_PCT {
        let ratio = 1.0 + pct / 100.0;
        let out_grains = ((RATE as f64 * 4.0) / s.hop() as f64) as usize;
        let out = render_constant(s.as_mut(), &track, beat as f64, ratio, out_grains);

        for &p in &positions {
            let exp = (p - beat) as f64 / ratio;
            if exp < 1000.0 || exp > (out.len() - 1000) as f64 {
                continue;
            }
            let c = exp.round() as isize;
            let lo = (c - 300).max(0) as usize;
            let hi = (c + 300).min(out.len() as isize) as usize;
            let mut best_i = lo;
            let mut best_v = 0.0f32;
            for (i, f) in out.iter().enumerate().take(hi).skip(lo) {
                if f[0].abs() > best_v {
                    best_v = f[0].abs();
                    best_i = i;
                }
            }
            let err_ms = (best_i as f64 - exp).abs() * 1000.0 / RATE as f64;
            assert!(err_ms < 0.1, "impulse lag {err_ms:.3} ms >= 0.1 ms at {pct}%");
        }
    }
}

#[test]
fn kicks_present_no_doubles_and_timed_across_tempos() {
    let mut s = make(RATE);
    let beat = (RATE / 2) as usize;
    let kick_positions: Vec<usize> = (2..10).map(|b| b * beat).collect();
    let track = make_kick_track(RATE as usize * 6, RATE, &kick_positions);
    let ref_kick = measure_kick_onset(&track, kick_positions[0] as f64, 500).expect("ref kick");
    let onset_offset = ref_kick.0 - kick_positions[0] as f64;

    for &pct in &TEMPOS_PCT {
        let ratio = 1.0 + pct / 100.0;
        let out_grains = ((RATE as f64 * 4.0) / s.hop() as f64) as usize;
        let out = render_constant(s.as_mut(), &track, beat as f64, ratio, out_grains);

        let limit_ms = if pct <= 4.0 { 1.0 } else { 1.6 };
        for &kp in &kick_positions {
            let exp = (kp - beat) as f64 / ratio;
            if exp < 2000.0 || exp > (out.len() - 6000) as f64 {
                continue;
            }
            let (meas, peak) = measure_kick_onset(&out, exp + onset_offset, 500).expect("missing kick");
            let err_ms = ((meas - onset_offset) - exp).abs() * 1000.0 / RATE as f64;
            assert!(err_ms < limit_ms, "kick onset error {err_ms:.3} ms >= {limit_ms} ms at {pct}%");
            let peak_db = 20.0 * (peak / ref_kick.1).log10();
            assert!(peak_db.abs() < 1.0, "kick peak error {peak_db:+.2} dB at {pct}%");

            // Quiet region midway between kicks must stay silent (no double kick).
            let mid = (exp + (beat as f64 / ratio) * 0.65) as usize;
            if mid + 2000 < out.len() {
                let ghost = out[mid..mid + 2000].iter().map(|f| f[0].abs()).fold(0.0f32, f32::max);
                assert!(ghost < 0.02, "unexpected ghost kick {ghost} at {pct}%");
            }
        }
    }
}

#[test]
fn pure_tones_chords_and_stereo_across_all_tempos() {
    let mut s = make(RATE);
    let sine440 = make_sine_track(RATE as usize * 3, RATE, 440.0, 0.7);
    let bass55 = make_sine_track(RATE as usize * 3, RATE, 55.0, 0.7);
    let chord = make_chord_track(RATE as usize * 3, RATE);
    let ref_440_db = rms_db(&sine440);
    let ref_55_db = rms_db(&bass55);
    let ref_chord_db = rms_db(&chord);
    let out_grains = ((RATE as f64 * 1.2) / s.hop() as f64) as usize;

    for &pct in &TEMPOS_PCT {
        let ratio = 1.0 + pct / 100.0;

        let out440 = render_constant(s.as_mut(), &sine440, RATE as f64, ratio, out_grains);
        let (c440, thdn440, l440, w440) = measure_pure_tone(&out440, RATE, 440.0);
        assert!(c440.abs() < 1.0, "440 Hz pitch {c440:.3}c at {pct}%");
        assert!((l440 - ref_440_db).abs() < 0.1, "440 Hz level at {pct}%");
        assert!(w440 < 0.05, "440 Hz wobble {w440:.3} dB at {pct}%");
        assert!(thdn440 < -44.0, "440 Hz THD+N {thdn440:.1} dB at {pct}%");
        for f in &out440 {
            assert_eq!(f[0], f[1], "dual-mono diverged at {pct}%");
        }

        let out55 = render_constant(s.as_mut(), &bass55, RATE as f64, ratio, out_grains);
        let (c55, thdn55, l55, w55) = measure_pure_tone(&out55, RATE, 55.0);
        assert!(c55.abs() < 1.0, "55 Hz pitch {c55:.3}c at {pct}%");
        assert!((l55 - ref_55_db).abs() < 0.1, "55 Hz level at {pct}%");
        assert!(w55 < 0.1, "55 Hz wobble {w55:.3} dB at {pct}%");
        assert!(thdn55 < -49.0, "55 Hz THD+N {thdn55:.1} dB at {pct}%");

        let out_ch = render_constant(s.as_mut(), &chord, RATE as f64, ratio, out_grains);
        assert!(
            (rms_db(&out_ch) - ref_chord_db).abs() < 0.1,
            "chord level error {:.3} dB at {pct}%",
            rms_db(&out_ch) - ref_chord_db
        );
    }
}

#[test]
fn moving_tempo_keeps_pitch_and_impulses() {
    let mut s = make(RATE);
    let hop = s.hop();
    let reach = s.reach();
    let behind = s.behind();
    let lead = s.lead();

    // Instantaneous speed = 1 + 0.16 * sin(2*pi*0.5*t), sweeping continuously -16% to +16%.
    let omega = 2.0 * PI * 0.5 / RATE as f64;
    let amp_pos = 0.16 / omega;
    let start = RATE as f64;
    let pos_at = |n: f64| -> f64 { start + n + amp_pos * (1.0 - (omega * n).cos()) };

    let out_grains = ((RATE as f64 * 2.0) / hop as f64) as usize;
    let mut mat = vec![SILENCE; 2 * reach];
    let mut gout = vec![SILENCE; hop];
    let mut out = Vec::with_capacity(out_grains * hop);

    s.begin();
    let mut prev_c = 0i64;
    for g in 0..(lead + out_grains) {
        let n = behind as i64 + (g as i64 - lead as i64) * hop as i64;
        let c = pos_at(n as f64).round() as i64;
        let moved = if g == 0 { 0 } else { (c - prev_c).max(0) as usize };
        prev_c = c;
        for (i, slot) in mat.iter_mut().enumerate() {
            let idx = c - reach as i64 + i as i64;
            let v = (2.0 * PI * 440.0 * idx as f64 / RATE as f64).sin() as f32 * 0.7;
            *slot = [v, v];
        }
        s.grain(&mat, moved, &mut gout);
        if g >= lead {
            out.extend_from_slice(&gout);
        }
    }

    let (cents, thdn, _, wobble) = measure_pure_tone(&out, RATE, 440.0);
    assert!(cents.abs() < 1.0, "moving-tempo pitch {cents:.3}c");
    assert!(thdn < -45.0, "moving-tempo THD+N {thdn:.1} dB");
    assert!(wobble < 0.05, "moving-tempo wobble {wobble:.3} dB");
}

#[test]
fn multiple_rates_and_adversarial_inputs_never_panic() {
    for &rate in &[1u32, 8_000, 44_100, 48_000, 88_200, 96_000, 192_000, 2_000_000] {
        let mut s = make(rate);
        let hop = s.hop();
        let reach = s.reach();
        assert_eq!(s.behind(), 2 * hop);
        assert_eq!(reach, 4 * hop);

        let mut out = vec![SILENCE; hop];
        let bad = vec![[f32::NAN, f32::INFINITY]; 2 * reach];
        let huge = vec![[1e35, -1e35]; 2 * reach];
        let tiny = vec![[1e-42, -1e-42]; 2 * reach];

        s.begin();
        s.grain(&bad, usize::MAX, &mut out);
        s.grain(&huge, 0, &mut out);
        s.grain(&tiny, 2 * hop, &mut out);
        s.grain(&[], hop, &mut out);
        let mut tiny_out = vec![SILENCE; 1];
        s.grain(&tiny, hop, &mut tiny_out);

        for f in &out {
            assert!(f[0].is_finite() && f[1].is_finite());
        }
    }
}

/// Full comparative measurement report across `log2_hop_adjust` in `{-1, 0, +1}`,
/// `lead` in `{3, 4}`, all 11 tempos, moving tempo, 1-hour drift, fade-to-silence denormals,
/// and worst-case grain timing.
#[test]
#[ignore]
fn full_measurement_report() {
    println!("=== BUNGEE MEASUREMENT REPORT (48 kHz stereo) ===\n");

    let beat = (RATE / 2) as usize;
    let kick_positions: Vec<usize> = (2..14).map(|b| b * beat).collect();
    let kick_track = make_kick_track(RATE as usize * 8, RATE, &kick_positions);
    let ref_kick = measure_kick_onset(&kick_track, kick_positions[0] as f64, 500).unwrap();
    let kick_onset_off = ref_kick.0 - kick_positions[0] as f64;

    let mut imp_track = vec![SILENCE; RATE as usize * 8];
    for &kp in &kick_positions {
        imp_track[kp] = [0.9, 0.9];
    }

    let sine440 = make_sine_track(RATE as usize * 4, RATE, 440.0, 0.7);
    let bass55 = make_sine_track(RATE as usize * 4, RATE, 55.0, 0.7);
    let chord = make_chord_track(RATE as usize * 4, RATE);
    let noise_stereo = make_noise_track(RATE as usize * 4, false);
    let noise_mono = make_noise_track(RATE as usize * 4, true);
    let mix = make_mix_track(RATE as usize * 8, RATE);

    let ref_440_db = rms_db(&sine440);
    let ref_55_db = rms_db(&bass55);
    let ref_chord_db = rms_db(&chord);
    let ref_noise_db = rms_db(&noise_stereo);

    for &adjust in &[-1, 0, 1] {
        let mut s = BungeeStretch::with_config(RATE, adjust, 3);
        let hop = s.hop();
        let reach = s.reach();
        let behind = s.behind();
        println!(
            "--- log2_hop_adjust = {adjust:+} | hop={hop} ({:.2} ms) | reach={reach} ({:.2} ms) | behind={behind} ({:.2} ms) | lead={} ---",
            hop as f64 * 1000.0 / RATE as f64,
            reach as f64 * 1000.0 / RATE as f64,
            behind as f64 * 1000.0 / RATE as f64,
            s.lead(),
        );

        let mut worst_imp_ms = 0.0f64;
        let mut worst_kick_ms = 0.0f64;
        let mut worst_kick_peak_db = 0.0f64;
        let mut worst_440_cents = 0.0f64;
        let mut worst_440_thdn = -200.0f64;
        let mut worst_440_lvl = 0.0f64;
        let mut worst_440_wobble = 0.0f64;
        let mut worst_55_cents = 0.0f64;
        let mut worst_55_thdn = -200.0f64;
        let mut worst_55_wobble = 0.0f64;
        let mut worst_noise_lvl = 0.0f64;
        let mut worst_chord_lvl = 0.0f64;
        let mut worst_lr_diff = 0.0f32;
        let mut worst_mono_sum_db = 0.0f64;

        for &pct in &TEMPOS_PCT {
            let ratio = 1.0 + pct / 100.0;
            let out_grains_k = ((RATE as f64 * 4.5) / hop as f64) as usize;
            let k_out = render_constant(&mut s, &kick_track, beat as f64, ratio, out_grains_k);
            let i_out = render_constant(&mut s, &imp_track, beat as f64, ratio, out_grains_k);

            let mut max_k_ms = 0.0f64;
            let mut max_i_ms = 0.0f64;
            let mut min_k_peak_db = 0.0f64;
            for &kp in &kick_positions {
                let exp = (kp - beat) as f64 / ratio;
                if exp < 1000.0 || exp > (k_out.len() - 1000) as f64 {
                    continue;
                }
                if let Some((meas, peak)) = measure_kick_onset(&k_out, exp + kick_onset_off, 500) {
                    let err_ms = ((meas - kick_onset_off) - exp).abs() * 1000.0 / RATE as f64;
                    max_k_ms = max_k_ms.max(err_ms);
                    let pk_db = 20.0 * (peak / ref_kick.1).max(1e-6).log10() as f64;
                    if pk_db.abs() > min_k_peak_db.abs() {
                        min_k_peak_db = pk_db;
                    }
                } else {
                    max_k_ms = 999.0;
                }

                let c = exp.round() as isize;
                let lo = (c - 300).max(0) as usize;
                let hi = (c + 300).min(i_out.len() as isize) as usize;
                let mut best_i = lo;
                let mut best_v = 0.0f32;
                for (i, f) in i_out.iter().enumerate().take(hi).skip(lo) {
                    if f[0].abs() > best_v {
                        best_v = f[0].abs();
                        best_i = i;
                    }
                }
                let imp_err = (best_i as f64 - exp).abs() * 1000.0 / RATE as f64;
                max_i_ms = max_i_ms.max(imp_err);
            }
            worst_imp_ms = worst_imp_ms.max(max_i_ms);
            worst_kick_ms = worst_kick_ms.max(max_k_ms);
            if min_k_peak_db.abs() > worst_kick_peak_db.abs() {
                worst_kick_peak_db = min_k_peak_db;
            }

            let out_grains = ((RATE as f64 * 1.5) / hop as f64) as usize;
            let s440_out = render_constant(&mut s, &sine440, RATE as f64, ratio, out_grains);
            let (c440, thdn440, l440, w440) = measure_pure_tone(&s440_out, RATE, 440.0);
            worst_440_cents = worst_440_cents.max(c440.abs());
            worst_440_thdn = worst_440_thdn.max(thdn440);
            worst_440_lvl = worst_440_lvl.max((l440 - ref_440_db).abs());
            worst_440_wobble = worst_440_wobble.max(w440);

            let s55_out = render_constant(&mut s, &bass55, RATE as f64, ratio, out_grains);
            let (c55, thdn55, l55, w55) = measure_pure_tone(&s55_out, RATE, 55.0);
            worst_55_cents = worst_55_cents.max(c55.abs());
            worst_55_thdn = worst_55_thdn.max(thdn55);
            worst_55_wobble = worst_55_wobble.max(w55);

            let ch_out = render_constant(&mut s, &chord, RATE as f64, ratio, out_grains);
            worst_chord_lvl = worst_chord_lvl.max((rms_db(&ch_out) - ref_chord_db).abs());

            let ns_out = render_constant(&mut s, &noise_stereo, RATE as f64, ratio, out_grains);
            worst_noise_lvl = worst_noise_lvl.max((rms_db(&ns_out) - ref_noise_db).abs());
            let mono_p = ns_out.iter().map(|f| (0.5 * (f[0] + f[1]) as f64).powi(2)).sum::<f64>() / ns_out.len() as f64;
            let ref_mono_p = noise_stereo.iter().map(|f| (0.5 * (f[0] + f[1]) as f64).powi(2)).sum::<f64>()
                / noise_stereo.len() as f64;
            worst_mono_sum_db = worst_mono_sum_db.max((10.0 * (mono_p / ref_mono_p).log10()).abs());

            let nm_out = render_constant(&mut s, &noise_mono, RATE as f64, ratio, out_grains);
            for f in &nm_out {
                worst_lr_diff = worst_lr_diff.max((f[0] - f[1]).abs());
            }

            println!(
                "  {pct:+5.1}% | imp {max_i_ms:5.3}ms kick {max_k_ms:5.3}ms ({min_k_peak_db:+5.2}dB) | 440Hz {c440:+6.3}c {thdn440:6.1}dB {:+5.3}dB wob {w440:4.2}dB | 55Hz {c55:+6.3}c {thdn55:6.1}dB {:+5.3}dB wob {w55:4.2}dB | noise {:+5.3}dB",
                l440 - ref_440_db,
                l55 - ref_55_db,
                rms_db(&ns_out) - ref_noise_db,
            );
        }

        let mix_out = render_constant(&mut s, &mix, beat as f64, 1.0, ((RATE as f64 * 2.0) / hop as f64) as usize);
        let mut ep = 0.0;
        let mut sp = 0.0;
        for (i, f) in mix_out.iter().enumerate() {
            let r = mix[beat + i];
            sp += (r[0] as f64).powi(2) + (r[1] as f64).powi(2);
            ep += ((f[0] - r[0]) as f64).powi(2) + ((f[1] - r[1]) as f64).powi(2);
        }
        let pass_db = 10.0 * (ep / sp).max(1e-30).log10();

        let mut mat = vec![SILENCE; 2 * reach];
        let mut gout = vec![SILENCE; hop];
        s.begin();
        let moved4 = (hop as f64 * 1.04).round() as usize;
        let mut times_us = Vec::with_capacity(2000);
        for g in 0..2000 {
            let center = (beat + g * moved4) % (mix.len() - 2 * reach) + reach;
            sample_material(&mix, center as i64, reach, &mut mat);
            let t0 = Instant::now();
            s.grain(&mat, moved4, &mut gout);
            times_us.push(t0.elapsed().as_nanos() as f64 / 1000.0);
        }
        times_us.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p50 = times_us[times_us.len() / 2];
        let p99 = times_us[(times_us.len() * 99) / 100];
        let max_t = *times_us.last().unwrap();

        let mut fade_mat = vec![SILENCE; 2 * reach];
        let mut fade_times = Vec::with_capacity(500);
        s.begin();
        for g in 0..500 {
            let scale = 10.0f32.powf(-(g as f32) * 0.1);
            for (i, slot) in fade_mat.iter_mut().enumerate() {
                let v = ((i as f32) * 0.13).sin() * scale;
                *slot = [v, v];
            }
            let t0 = Instant::now();
            s.grain(&fade_mat, moved4, &mut gout);
            fade_times.push(t0.elapsed().as_nanos() as f64 / 1000.0);
        }
        fade_times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let fade_p50 = fade_times[fade_times.len() / 2];
        let fade_max = *fade_times.last().unwrap();
        let pct_of_256 = max_t / 5333.333 * 100.0;

        println!(
            "  SUMMARY adjust={adjust:+}: imp_max={worst_imp_ms:.3}ms kick_max={worst_kick_ms:.3}ms (pk {worst_kick_peak_db:+.2}dB) | 440Hz={worst_440_cents:.3}c {worst_440_thdn:.1}dB lvl={worst_440_lvl:.3}dB wob={worst_440_wobble:.2}dB | 55Hz={worst_55_cents:.3}c {worst_55_thdn:.1}dB wob={worst_55_wobble:.2}dB | chord={worst_chord_lvl:.3}dB | noise={worst_noise_lvl:.3}dB | mono={worst_mono_sum_db:.3}dB | L-R={worst_lr_diff:.1e} | pass={pass_db:.1}dB"
        );
        println!(
            "  TIMING  adjust={adjust:+}: music p50={p50:.1}us p99={p99:.1}us max={max_t:.1}us ({pct_of_256:.2}% of 5.33ms) | fade p50={fade_p50:.1}us max={fade_max:.1}us\n"
        );
    }

    // 1-hour drift and pitch check for chosen default (`adjust = 0`, `lead = 3`).
    println!("--- 1-hour drift & pitch check (adjust=0, +0.1% and +4.0%) ---");
    for &pct in &[0.1, 4.0] {
        let mut s = make(RATE);
        let hop = s.hop();
        let reach = s.reach();
        let behind = s.behind();
        let lead = s.lead();
        let ratio = 1.0 + pct / 100.0;
        let total_grains = (3600usize * RATE as usize) / hop;
        let tail_grains = ((RATE as f64 * 2.0) / hop as f64) as usize;
        let start = RATE as f64;
        let sine_period = make_sine_track(1200, RATE, 440.0, 0.7);
        let one_kick = make_kick_track(RATE as usize, RATE, &[0]);

        let mut mat = vec![SILENCE; 2 * reach];
        let mut gout = vec![SILENCE; hop];
        let mut tail_sine = Vec::with_capacity(tail_grains * hop);
        let mut tail_kick = Vec::with_capacity(tail_grains * hop);

        s.begin();
        let mut prev_c = 0i64;
        for g in 0..(lead + total_grains) {
            let n = behind as i64 + (g as i64 - lead as i64) * hop as i64;
            let c = (start + n as f64 * ratio).round() as i64;
            let moved = if g == 0 { 0 } else { (c - prev_c).max(0) as usize };
            prev_c = c;
            let mut p = (c - reach as i64).rem_euclid(1200) as usize;
            for slot in &mut mat {
                *slot = sine_period[p];
                p += 1;
                if p == 1200 {
                    p = 0;
                }
            }
            s.grain(&mat, moved, &mut gout);
            if g >= lead + total_grains - tail_grains {
                tail_sine.extend_from_slice(&gout);
            }
        }
        let (cents_1h, thdn_1h, lvl_1h, _) = measure_pure_tone(&tail_sine, RATE, 440.0);

        let kick_out_origin = total_grains * hop;
        let kick_pos_1h = (start + (kick_out_origin + RATE as usize) as f64 * ratio).round() as i64;
        for g in (lead + total_grains)..(lead + total_grains + tail_grains) {
            let n = behind as i64 + (g as i64 - lead as i64) * hop as i64;
            let c = (start + n as f64 * ratio).round() as i64;
            let moved = (c - prev_c).max(0) as usize;
            prev_c = c;
            for (i, slot) in mat.iter_mut().enumerate() {
                let idx = c - reach as i64 + i as i64 - kick_pos_1h;
                *slot = if idx >= 0 && (idx as usize) < one_kick.len() { one_kick[idx as usize] } else { SILENCE };
            }
            s.grain(&mat, moved, &mut gout);
            tail_kick.extend_from_slice(&gout);
        }
        let exp_local = (kick_pos_1h as f64 - start) / ratio - kick_out_origin as f64;
        let kick_1h_ms = measure_kick_onset(&tail_kick, exp_local + kick_onset_off, 500)
            .map(|(m, _)| ((m - kick_onset_off) - exp_local).abs() * 1000.0 / RATE as f64)
            .unwrap_or(999.0);
        println!(
            "  {pct:+4.1}% after 1h ({total_grains} grains): kick={kick_1h_ms:.3}ms | 440Hz={cents_1h:+.3}c thdn={thdn_1h:.1}dB lvl={:+.3}dB",
            lvl_1h - ref_440_db
        );
    }
}
