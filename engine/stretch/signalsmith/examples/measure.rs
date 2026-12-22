//! Measures the chosen `make(48_000)` Signalsmith Stretch configuration across all 11 tempos,
//! moving tempo, full mix, chords, noise, stereo coherence, denormal fade-to-silence, and grain timing.

use std::f64::consts::PI;
use std::time::Instant;

use deck_core::{Frame, SILENCE, Stretch};
use stretch_signalsmith::make;

const RATE: u32 = 48_000;
const RATE_F: f64 = RATE as f64;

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

fn make_noise(seconds: f64) -> Vec<Frame> {
    let n = (seconds * RATE_F).round() as usize;
    let mut st = 0x1234_5678_9abc_def0_u64;
    let mut nx = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        ((st >> 40) as f32 / ((1u32 << 24) as f32) * 2.0 - 1.0) * 0.4
    };
    (0..n).map(|_| [nx(), nx()]).collect()
}

fn measure_sine(sig: &[Frame], freq: f64, orig_amp: f32) -> (f64, f64, f64, f64) {
    let skip = (0.3 * RATE_F) as usize;
    let end = sig.len().saturating_sub((0.2 * RATE_F) as usize);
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
    let thdn = 10.0 * ((resid_e + 1e-30) / (total_e + 1e-30)).log10();
    let rms = (total_e / slice.len() as f64).sqrt();
    let level_db = 20.0 * ((rms + 1e-12) / (orig_amp as f64 / 2.0_f64.sqrt())).log10();

    let cycles = (0.040 * freq).round().max(2.0);
    let win = (cycles * RATE_F / freq).round() as usize;
    let (mut min_r, mut max_r) = (f64::MAX, 0.0_f64);
    for chunk in slice.chunks_exact(win) {
        let e: f64 = chunk.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / win as f64;
        let r = e.sqrt();
        min_r = min_r.min(r);
        max_r = max_r.max(r);
    }
    let wob = 20.0 * ((max_r + 1e-12) / (min_r + 1e-12)).log10();
    (cents, thdn, level_db, wob)
}

fn main() {
    let mut s = make(RATE);
    println!(
        "make(48000): hop={} ({:.2} ms), reach={} ({:.2} ms), behind={} ({:.2} ms), lead={}",
        s.hop(),
        s.hop() as f64 * 1000.0 / RATE_F,
        s.reach(),
        s.reach() as f64 * 1000.0 / RATE_F,
        s.behind(),
        s.behind() as f64 * 1000.0 / RATE_F,
        s.lead()
    );

    let kick = make_kick((0.25 * RATE_F) as usize);
    let orig_pk = kick.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let orig_t50 = kick.iter().position(|x| x.abs() >= orig_pk * 0.50).unwrap() as f64;
    let orig_t10 = kick.iter().position(|x| x.abs() >= orig_pk * 0.10).unwrap() as f64;
    let orig_t90 = kick.iter().position(|x| x.abs() >= orig_pk * 0.90).unwrap() as f64;
    let orig_rise = (orig_t90 - orig_t10).max(1.0);

    let mut ktrack = vec![SILENCE; (4.0 * RATE_F) as usize];
    let mut kpos = Vec::new();
    for k in 0..6 {
        let p = ((0.5 + 0.5 * k as f64) * RATE_F) as usize;
        kpos.push(p);
        for (i, &v) in kick.iter().enumerate() {
            ktrack[p + i] = [v, v];
        }
    }
    let bass55 = make_sine(3.0, 55.0, 0.8);
    let tone440 = make_sine(3.0, 440.0, 0.8);
    let noise = make_noise(3.0);
    let orig_ns_db = {
        let sl = &noise[14_400..110_000];
        let e: f64 = sl.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / sl.len() as f64;
        20.0 * e.sqrt().log10()
    };

    println!(
        "\n{:>6} | {:>7} {:>7} {:>6} | {:>6} {:>7} {:>6} {:>6} | {:>6} {:>7} {:>6} | {:>7}",
        "tempo", "k_t50", "k_pkdB", "krise", "55cnt", "55thd", "55dB", "55wob", "440cnt", "440thd", "440dB", "ns_dB"
    );
    for &pct in &[-16.0_f64, -8.0, -4.0, -1.0, -0.1, 0.0, 0.1, 1.0, 4.0, 8.0, 16.0] {
        let spd = 1.0 + pct / 100.0;
        let out_k = render(s.as_mut(), &ktrack, 0.0, (2.8 / spd * RATE_F) as usize, |_| spd);
        let (mut wt50, mut wpk, mut wr) = (0.0_f64, 0.0_f64, 0.0_f64);
        for &kp in &kpos[1..4] {
            let exp = (kp as f64 / spd).round() as usize;
            let lo = exp.saturating_sub(960);
            let hi = (exp + 1920).min(out_k.len());
            let mut pk = 0.0_f32;
            let mut pki = lo;
            for (i, f) in out_k.iter().enumerate().take(hi).skip(lo) {
                if f[0].abs() > pk {
                    pk = f[0].abs();
                    pki = i;
                }
            }
            let scan_lo = exp.saturating_sub(720);
            let (mut t10, mut t50, mut t90) = (pki, pki, pki);
            for (i, f) in out_k.iter().enumerate().take(pki + 1).skip(scan_lo) {
                let a = f[0].abs();
                if t10 == pki && a >= pk * 0.10 {
                    t10 = i;
                }
                if t50 == pki && a >= pk * 0.50 {
                    t50 = i;
                }
                if t90 == pki && a >= pk * 0.90 {
                    t90 = i;
                }
            }
            let e50 = (t50 as f64 - exp as f64 - orig_t50) * 1000.0 / RATE_F;
            let pk_db = 20.0 * ((pk as f64 + 1e-12) / orig_pk as f64).log10();
            let rr = (t90.saturating_sub(t10)) as f64 / orig_rise;
            if e50.abs() > wt50.abs() {
                wt50 = e50;
            }
            if pk_db.abs() > wpk.abs() {
                wpk = pk_db;
            }
            wr = wr.max(rr);
        }
        let out55 = render(s.as_mut(), &bass55, 0.0, (2.2 * RATE_F) as usize, |_| spd);
        let (c55, t55, d55, w55) = measure_sine(&out55, 55.0, 0.8);
        let out440 = render(s.as_mut(), &tone440, 0.0, (2.2 * RATE_F) as usize, |_| spd);
        let (c440, t440, d440, _) = measure_sine(&out440, 440.0, 0.8);
        let out_ns = render(s.as_mut(), &noise, 0.0, (2.2 * RATE_F) as usize, |_| spd);
        let ns_e: f64 =
            out_ns[14_400..96_000].iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / (96_000 - 14_400) as f64;
        let ns_db = 20.0 * ns_e.sqrt().log10() - orig_ns_db;
        println!(
            "{:+5.1}% | {:>+6.3}m {:>+7.2} {:>5.2}x | {:>+6.3} {:>7.1} {:>+6.3} {:>6.3} | {:>+6.3} {:>7.1} {:>+6.3} | {:>+7.3}",
            pct, wt50, wpk, wr, c55, t55, d55, w55, c440, t440, d440, ns_db
        );
    }

    // Denormal fade vs music per-grain speed
    let hop = s.hop();
    let reach = s.reach();
    let mut mat_music = vec![SILENCE; 2 * reach];
    for (i, d) in mat_music.iter_mut().enumerate() {
        let v = (2.0 * PI * 220.0 * i as f64 / RATE_F).sin() as f32 * 0.7;
        *d = [v, v];
    }
    let mut gout = vec![SILENCE; hop];
    let moved = (hop as f64 * 1.08).round() as usize;
    s.begin();
    for _ in 0..30 {
        s.grain(&mat_music, moved, &mut gout);
    }
    let mut music_us = Vec::with_capacity(500);
    for _ in 0..500 {
        let t0 = Instant::now();
        s.grain(&mat_music, moved, &mut gout);
        music_us.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    music_us.sort_by(|a, b| a.total_cmp(b));
    let m_mean = music_us.iter().sum::<f64>() / music_us.len() as f64;
    let m_p99 = music_us[495];
    let m_max = *music_us.last().unwrap();

    let mut mat_fade = vec![SILENCE; 2 * reach];
    let mut fade_us = Vec::with_capacity(500);
    for g in 0..500 {
        let gain = 10.0_f64.powf(-(g as f64) * 44.0 / 500.0) as f32;
        for (i, d) in mat_fade.iter_mut().enumerate() {
            let v = (2.0 * PI * 220.0 * i as f64 / RATE_F).sin() as f32 * gain;
            *d = [v, v];
        }
        let t0 = Instant::now();
        s.grain(&mat_fade, moved, &mut gout);
        fade_us.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    fade_us.sort_by(|a, b| a.total_cmp(b));
    let f_mean = fade_us.iter().sum::<f64>() / fade_us.len() as f64;
    let f_p99 = fade_us[495];
    let f_max = *fade_us.last().unwrap();
    println!("\nPer-grain speed @ 48 kHz stereo (+8%):");
    println!("  Music: mean={m_mean:.1} us, p99={m_p99:.1} us, max={m_max:.1} us (budget < 200 us)");
    println!("  Fade : mean={f_mean:.1} us, p99={f_p99:.1} us, max={f_max:.1} us");
}
