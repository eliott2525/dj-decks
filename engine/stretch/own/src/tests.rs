use super::*;
use std::time::Instant;

const RATE: usize = 48_000;
const TEMPOS: [f64; 12] = [-16., -8., -4., -1., -0.1, 0., 0.1, 1., 4., 8., 16., f64::NAN];
const BEAT: usize = 22_277;

fn sample(i: usize, sound: &str, hz: f64, noise: f64) -> Frame {
    let t = i as f64 / RATE as f64;
    let u = (i % BEAT) as f64 / RATE as f64;
    let kick = if i.is_multiple_of(BEAT) {
        1.0
    } else {
        0.55 * (-21. * u).exp() * (TAU * (52. * u - 3. * (-60. * u).exp())).sin()
    };
    let chord = |p: f64| (TAU * 220. * t + p).sin() + (TAU * 277.18 * t - p).sin() + (TAU * 329.63 * t).sin();
    let f = TAU * 176. * t + 0.75 * (TAU * 5. * t).sin();
    let voice = 0.5 * f.sin() + 0.25 * (3. * f).sin() + 0.2 * (6. * f).sin();
    let bass = (TAU * 53.1 * t).sin();
    let l = match sound {
        "note" => (TAU * hz * t).sin(),
        "noise" => noise,
        "kick" => kick,
        "bass" => bass,
        "chord" => chord(0.) / 3.,
        "voice" => voice,
        "mix" => kick + 0.12 * bass + 0.04 * chord(0.) + 0.08 * voice + 0.012 * noise,
        _ => unreachable!(),
    };
    let r = if sound == "mix" { l + 0.04 * (chord(1.) - chord(0.)) } else { l };
    [l as f32, r as f32]
}

fn music(sound: &str, hz: f64, seconds: usize) -> Vec<Frame> {
    let mut seed = 127u32;
    (0..seconds * RATE)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            sample(i, sound, hz, (seed as i32 as f64) / 2147483648.)
        })
        .collect()
}

struct Played {
    audio: Vec<Frame>,
    beats: Vec<usize>,
    times: Vec<u128>,
}

fn play(track: &[Frame], percent: f64) -> Played {
    let mut g = Grains::new(RATE as u32);
    let h = g.hop();
    let reach = g.reach();
    let mut audio = Vec::new();
    let mut beats = Vec::new();
    let mut times = Vec::new();
    let mut position = reach as f64;
    let mut prev = reach;
    let mut beat = BEAT;
    let mut out = vec![SILENCE; h];
    while position.round() as usize + reach <= track.len() {
        let center = position.round() as usize;
        let moved = center - prev;
        let before = Instant::now();
        g.grain(&track[center - reach..center + reach], moved, &mut out);
        times.push(before.elapsed().as_nanos());
        if moved > 0 {
            if beat < center {
                beats.push(audio.len() + ((beat - prev) as f64 * h as f64 / moved as f64).round() as usize);
                beat += BEAT;
            }
            audio.extend(&out);
        }
        let change = if percent.is_nan() { 16. * (position * TAU / 32000.).sin() } else { percent };
        prev = center;
        position += h as f64 * (1.0 + change / 100.);
    }
    Played { audio, beats, times }
}

fn db(x: f64) -> f64 {
    10.0 * x.log10()
}
fn rms_change(track: &[Frame], audio: &[Frame]) -> f64 {
    let level = |x: &[Frame]| x.iter().flatten().map(|&s| (s as f64).powi(2)).sum::<f64>() / x.len() as f64;
    db(level(audio) / level(track))
}

fn residual(audio: &[Frame], hz: f64) -> f64 {
    // Fit the note at the input frequency. Any pitch error also counts as noise.
    let mut cc = 0.;
    let mut ss = 0.;
    let mut cs = 0.;
    let mut xc = 0.;
    let mut xs = 0.;
    let mut xx = 0.;
    for (i, sample) in audio.iter().enumerate() {
        let x = sample[0] as f64;
        let (s, c) = (TAU * hz * i as f64 / RATE as f64).sin_cos();
        cc += c * c;
        ss += s * s;
        cs += c * s;
        xc += x * c;
        xs += x * s;
        xx += x * x;
    }
    let det = cc * ss - cs * cs;
    let a = (xc * ss - xs * cs) / det;
    let b = (xs * cc - xc * cs) / det;
    let error = audio
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (s, c) = (TAU * hz * i as f64 / RATE as f64).sin_cos();
            (x[0] as f64 - a * c - b * s).powi(2)
        })
        .sum::<f64>();
    db(error / xx)
}

fn pitch_error(audio: &[Frame], hz: f64) -> f64 {
    let crossings: Vec<_> = audio
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0][0] <= 0. && pair[1][0] > 0.)
        .map(|(i, pair)| i as f64 + (pair[0][0] / (pair[0][0] - pair[1][0])) as f64)
        .collect();
    let last = crossings.len() - 1;
    let measured = (last * RATE) as f64 / (crossings[last] - crossings[0]);
    1200. * (measured / hz).log2().abs()
}

fn kicks(p: &Played) -> (usize, usize, usize) {
    let mut worst = 0;
    let mut lost = 0;
    let mut peaks = 0;
    for (i, s) in p.audio.iter().enumerate().skip(1) {
        if s[0] - p.audio[i - 1][0] > 0.7 {
            peaks += 1;
        }
    }
    for &b in &p.beats {
        if let Some(nearest) = (b.saturating_sub(1500).max(1)..(b + 1500).min(p.audio.len()))
            .filter(|&i| p.audio[i][0] - p.audio[i - 1][0] > 0.7)
            .map(|i| i.abs_diff(b))
            .min()
        {
            worst = worst.max(nearest);
        } else {
            lost += 1;
        }
    }
    (worst, lost, peaks + lost - p.beats.len())
}

#[test]
#[ignore = "prints measurements on generated music"]
fn measure() {
    let mut times = Vec::new();
    for name in ["kick", "bass", "note", "noise", "chord", "voice", "mix"] {
        let track = music(name, 440., 5);
        let mut level = 0_f64;
        let mut error = -200_f64;
        let mut cents = 0_f64;
        let mut beat = (0, 0, 0);
        for speed in TEMPOS {
            let mut p = play(&track, speed);
            times.append(&mut p.times);
            level = level.max(rms_change(&track, &p.audio).abs());
            if name == "note" || name == "bass" {
                let hz = if name == "bass" { 53.1 } else { 440. };
                error = error.max(residual(&p.audio, hz));
                cents = cents.max(pitch_error(&p.audio, hz));
            }
            if name == "kick" || name == "mix" {
                let k = kicks(&p);
                beat = (beat.0.max(k.0), beat.1 + k.1, beat.2 + k.2);
            }
        }
        print!("{name} max level change {level:.4} dB");
        match name {
            "note" | "bass" => println!(", worst residual {error:.2} dB, max pitch error {cents:.8} cents"),
            "kick" | "mix" => println!(", (frames, missed, extra) {beat:?}"),
            _ => println!(),
        }
    }
    times.sort_unstable();
    println!(
        "Grains in ns (p50, p99, p99.9, max): {:?}",
        [
            times[times.len() / 2],
            times[times.len() * 99 / 100],
            times[times.len() * 999 / 1000],
            times[times.len() - 1]
        ]
    );
}

#[test]
#[ignore = "one hour of kicks with constant and moving tempo"]
fn hour() {
    let mut g = Grains::new(RATE as u32);
    let h = g.hop();
    let r = g.reach();
    let beat = music("kick", 0., 1);
    let track = beat[..BEAT].repeat(2);
    let mut at = r as f64;
    let mut prev = r;
    let mut out = vec![SILENCE; h];
    let mut expected = Vec::new();
    let mut heard = Vec::new();
    let mut worst = 0_f32;
    for n in 0..=3600 * RATE / h {
        let center = at.round() as usize;
        let start = (center - r) % BEAT;
        let moved = center - prev;
        g.grain(&track[start..start + 2 * r], moved, &mut out);
        let b = (prev / BEAT + 1) * BEAT;
        if prev < b && b <= center {
            let ideal = n * h + ((b - prev) as f64 * h as f64 / moved as f64).round() as usize;
            expected.push(ideal);
        }
        for (i, s) in out.iter().enumerate() {
            if s[0] > 0.7 {
                heard.push(n * h + i);
                worst = worst.max((s[0] - 1.).abs());
            }
        }
        let tempo = TEMPOS[(n * h / (RATE * 5)) % TEMPOS.len()];
        let change = if tempo.is_nan() { 16. * (at * TAU / 32000.).sin() } else { tempo };
        at += h as f64 * (1. + change / 100.);
        prev = center;
    }
    assert_eq!(expected.len(), heard.len());
    let error = expected.iter().zip(heard).map(|(&a, b)| a.abs_diff(b)).max().unwrap();
    println!("{} beats, max {error} frames and {worst} peak error", expected.len());
    assert!(error <= 48 && worst < 0.001);
}

#[test]
fn notes_are_steady_at_every_speed() {
    for hz in [20., 40.3, 53.1, 440., 1000., 9989.2, 20000.] {
        let mut worst = -200_f64;
        let track = music("note", hz, 1);
        for speed in TEMPOS {
            let p = play(&track, speed);
            assert!(p.audio.iter().all(|[l, r]| (l - r).abs() < 0.00001));
            let noise = residual(&p.audio, hz);
            worst = worst.max(noise);
            assert!(rms_change(&track, &p.audio).abs() < 0.1);
        }
        println!("worst {hz}Hz {worst} dB");
        assert!(worst < -90., "{hz} Hz, worst residual {worst} dB");
    }
}

#[test]
fn kicks_and_noise_at_every_speed() {
    let kicks_only = music("kick", 0., 2);
    let mix = music("mix", 0., 2);
    let noise = music("noise", 0., 2);
    for speed in TEMPOS {
        for (track, alone) in [(&kicks_only, true), (&mix, false)] {
            let p = play(track, speed);
            let (worst, missed, extra) = kicks(&p);
            assert_eq!((missed, extra), (0, 0), "speed {speed}, alone {alone}");
            assert!(worst <= 48);
            for (i, &b) in p.beats.iter().enumerate() {
                let peak = (b - 48..=b + 48).find(|&i| p.audio[i][0] - p.audio[i - 1][0] > 0.7).unwrap();
                let source = (i + 1) * BEAT;
                if alone {
                    assert_eq!(&p.audio[peak..peak + 480], &track[source..source + 480]);
                } else {
                    // The held part can be at a different phase. Compare
                    // the jump at the click itself on each side.
                    for c in 0..2 {
                        let jump = p.audio[peak][c] - p.audio[peak - 1][c];
                        let wanted = track[source][c] - track[source - 1][c];
                        assert!((jump - wanted).abs() < 0.04, "{speed}%: {jump} vs {wanted}");
                    }
                }
            }
        }
        let p = play(&noise, speed);
        assert!(rms_change(&noise, &p.audio).abs() < 0.1);
    }
}

#[test]
fn normal_speed_and_restart_are_exact() {
    let track = music("mix", 0., 1);
    let mut g = make(RATE as u32);
    let h = g.hop();
    let r = g.reach();
    let mut out = vec![[f32::NAN; 2]; h];
    for _ in 0..2 {
        g.begin();
        for i in 0..16 {
            let start = i * h;
            g.grain(&track[start..start + 2 * r], if i == 0 { usize::MAX } else { h }, &mut out);
            assert_eq!(out, track[start + r - g.behind()..start + r - g.behind() + h]);
        }
        for i in 0..8 {
            g.grain(&track[i..i + 2 * r], 0, &mut out);
        }
    }
}

#[test]
fn stereo_phase_and_boundaries() {
    for rate in [0, 8000, 44100, 48000, 96000, 192000, u32::MAX] {
        let mut g = make(rate);
        let h = g.hop();
        let r = g.reach();
        let mut out = vec![SILENCE; h];
        let mut x = (0..2 * r)
            .map(|i| {
                let s = (TAU * i as f64 / 35.).sin() as f32;
                [s, -s]
            })
            .collect::<Vec<_>>();
        for n in [0, 0, h, 2 * h, h + 1, 0, usize::MAX] {
            g.grain(&x, n, &mut out);
            assert!(out.iter().all(|[l, r]| l.is_finite() && (l + r).abs() < 0.00001));
        }
        x.fill([f32::NAN, f32::INFINITY]);
        g.grain(&x, 2 * h, &mut out);
        assert!(out.iter().flatten().all(|v| v.is_finite()));
        g.grain(&[], 0, &mut out);
        assert!(out.iter().all(|s| *s == SILENCE));
    }
}

#[test]
fn attack_outside_note_cannot_leak_into_it() {
    let mut track = music("note", 40., 1);
    let at = RATE / 3;
    track[at] = [8.; 2];
    let reach = make(RATE as u32).reach();
    for speed in [-16., -4., 4., 16.] {
        let p = play(&track, speed);
        let expected = ((at - reach) as f64 / (1. + speed / 100.)).round() as usize;
        let found: Vec<_> = p.audio.iter().enumerate().filter(|(_, s)| s[0].abs() > 1.5).map(|(i, _)| i).collect();
        assert_eq!(found.len(), 1, "{speed}%: {found:?}");
        assert!(found[0].abs_diff(expected) <= 48);
    }
}

#[test]
fn kick_without_a_click() {
    let mut track = music("kick", 0., 3);
    for (i, s) in track.iter_mut().enumerate() {
        let age = i % BEAT;
        let v = s[0] * (age as f32 / 48.).min(1.);
        *s = [v; 2];
    }
    for speed in TEMPOS {
        let p = play(&track, speed);
        for b in p.beats {
            let at = (b - 144..b + 144).find(|&at| p.audio[at..at + 240] == track[..240]);
            assert!(at.is_some_and(|t| t.abs_diff(b) <= 48), "{speed}%, {b}, got {at:?}");
        }
    }
}

#[test]
fn separate_notes_stay_in_tune_together() {
    // At a join the high note can be nearly opposite when the bass matches.
    let track: Vec<_> = (0..RATE)
        .map(|i| {
            let t = TAU * i as f64 / RATE as f64;
            [(73.45 * t).cos() as f32, (603.12 * t).sin() as f32]
        })
        .collect();
    for tempo in [-16., -4., 4., 16., f64::NAN] {
        let p = play(&track, tempo);
        for (side, hz) in [73.45, 603.12].into_iter().enumerate() {
            let signal: Vec<_> = p.audio.iter().map(|s| [s[side]; 2]).collect();
            let error = residual(&signal, hz);
            assert!(error < -65., "{hz} Hz, {tempo}%: {error} dB");
        }
    }
}

#[test]
fn notes_continue_across_attacks() {
    // At a join the notes can cancel even if the click is exactly on time.
    let mut track = music("kick", 0., 2);
    let notes = [485.6, 733.2, 1026.5];
    for (i, frame) in track.iter_mut().enumerate() {
        for hz in notes {
            let phase = TAU * hz * i as f64 / RATE as f64;
            frame[0] += 0.1 * phase.sin() as f32;
            frame[1] += 0.1 * (phase + 0.7).sin() as f32;
        }
    }
    for tempo in [-16., -5., 5., 16., f64::NAN] {
        let p = play(&track, tempo);
        for hz in notes {
            for &beat in &p.beats {
                for center in (beat - 1680..beat + 1680).step_by(240) {
                    let mut sum = [0., 0.];
                    for (i, frame) in p.audio[center - 720..center + 720].iter().enumerate() {
                        let (s, c) = (TAU * hz * i as f64 / RATE as f64).sin_cos();
                        let w = 1. - (TAU * i as f64 / 1440.).cos();
                        sum[0] += w * s * frame[0] as f64;
                        sum[1] += w * c * frame[0] as f64;
                    }
                    let level = db((sum[0].powi(2) + sum[1].powi(2)) / 72_f64.powi(2));
                    assert!(level.abs() < 2., "{tempo}% {hz}Hz, {center} near {beat}: {level} dB");
                }
            }
        }
    }
}

#[test]
fn first_click_uses_the_speed_after_the_cue() {
    let mut track = vec![SILENCE; RATE / 4];
    let reach = make(RATE as u32).reach();
    for distance in [0, 96, 330, 530] {
        track[reach + distance] = [1.; 2];
        for tempo in [-16., -5., 5., 16.] {
            let p = play(&track, tempo);
            let clicks: Vec<_> = p.audio.iter().enumerate().filter(|(_, s)| s[0] > 0.5).map(|(i, _)| i).collect();
            let wanted = (distance as f64 / (1. + tempo / 100.)).round() as usize;
            assert_eq!(clicks.len(), 1, "{tempo}%, {distance}");
            assert!(clicks[0].abs_diff(wanted) <= 6, "{tempo}%, {distance}: {clicks:?}, wanted {wanted}");
        }
        track[reach + distance] = SILENCE;
    }
}

#[test]
fn gradual_rise_before_a_click_does_not_move_it() {
    let h = 512;
    let at = 4 * h + 79;
    let mut x: Vec<_> = (0..8 * h)
        .map(|i| {
            let gain = 1. + 0.8 * ((i as f64 - 3. * h as f64) / 300.).clamp(0., 1.);
            [(gain * (TAU * i as f64 / 192.).sin()) as f32; 2]
        })
        .collect();
    x[at] = [3.; 2];
    let start = onset(&[], &x, h / 16, false, 0).unwrap();
    assert!((start..start + h / 16).contains(&at));
}

#[test]
fn bass_keeps_its_phase_after_the_kick() {
    let mut track = music("kick", 0., 2);
    for (i, frame) in track.iter_mut().enumerate() {
        let phase = TAU * 60. * i as f64 / RATE as f64;
        let bass = 0.22 * phase.sin() + 0.09 * (2. * phase).sin();
        let age = (i % BEAT) as f32 / RATE as f32;
        let gain = ((0.12 - age) / 0.06).clamp(0., 1.);
        *frame = [gain * frame[0] + bass as f32; 2];
    }
    for tempo in [-16., -6., 6., 16.] {
        let p = play(&track, tempo);
        for hz in [60., 120.] {
            // Compare 100 ms of quiet bass on each side of the kick.
            // At these two pitches each contains whole periods of both.
            let phase = |at: usize| {
                let (mut a, mut b) = (0., 0.);
                for (i, frame) in p.audio.iter().enumerate().skip(at).take(RATE / 10) {
                    let (s, c) = (TAU * hz * i as f64 / RATE as f64).sin_cos();
                    a += s * frame[0] as f64;
                    b += c * frame[0] as f64;
                }
                b.atan2(a)
            };
            for &beat in &p.beats[..2] {
                let turn = phase(beat + RATE / 5) - phase(beat - RATE / 8);
                assert!(turn.cos() > 0.7, "{tempo}% {hz}Hz, beat {beat}: {} degrees", turn.cos().acos().to_degrees());
            }
        }
    }
}

#[test]
fn a_second_attack_gets_its_own_time() {
    for gap in [15, 20, 26, 45, 70] {
        let mut track = vec![SILENCE; RATE];
        let first = BEAT - gap * RATE / 1000;
        track[first] = [0.7; 2];
        track[BEAT] = [1.; 2];
        for tempo in [-8., 8.] {
            let p = play(&track, tempo);
            let clicks: Vec<_> = p.audio.iter().enumerate().filter(|(_, s)| s[0] > 0.5).map(|(i, _)| i).collect();
            assert_eq!(clicks.len(), 2, "{gap} ms, {tempo}%: {clicks:?}");
            let reach = make(RATE as u32).reach();
            for (at, heard) in [first, BEAT].into_iter().zip(clicks) {
                let wanted = ((at - reach) as f64 / (1. + tempo / 100.)).round() as usize;
                assert!(heard.abs_diff(wanted) <= RATE / 1000, "{gap} ms, {tempo}%: {heard} vs {wanted}");
            }
        }
    }
}

#[test]
fn bass_can_change_on_a_hit_even_in_a_long_roll() {
    for gap_ms in [48, 113, 174] {
        let gap = gap_ms * RATE / 1000;
        let change = RATE.next_multiple_of(gap);
        let mut track = music("noise", 0., 3);
        let mut phase = 0.;
        for (i, s) in track.iter_mut().enumerate() {
            let time = (i % gap) as f64 / RATE as f64;
            phase += TAU * if i < change { 49. } else { 82.4 } / RATE as f64;
            let hiss = 0.3 * f64::from(s[0]) * (-time / 0.008).exp();
            *s = [(phase.sin() + hiss) as f32; 2];
        }
        for tempo in [-8., 4.] {
            let p = play(&track, tempo);
            // Fit a single phase over a second. A note that wanders
            // away and then returns to pitch also leaves a large error.
            let error = residual(&p.audio[RATE * 3 / 2..RATE * 5 / 2], 82.4);
            assert!(error < -12., "{gap_ms} ms, {tempo}%: {error} dB");
        }
    }
}

fn limited_mix() -> Vec<Frame> {
    let mut random = 17_u32;
    (0..RATE * 5)
        .map(|i| {
            let time = i as f64 / RATE as f64;
            let age = (i % BEAT) as f64 / RATE as f64;
            let kick = (TAU * (54. * age - 2.8 * (-74. * age).exp())).sin() * (-14. * age).exp();
            let bass = 0.43 * (TAU * 46.25 * time).sin() + 0.12 * (TAU * 92.5 * time).sin();
            let hiss = 0.06 + 0.25 * (-75. * (age % (BEAT as f64 / (4. * RATE as f64)))).exp();
            [-1., 1.].map(|side| {
                random = random.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = f64::from(random as i32) / 2147483648.;
                let chord = [293.66, 369.99, 440., 554.37]
                    .iter()
                    .enumerate()
                    .map(|(k, hz)| (TAU * time * hz + side * k as f64).sin())
                    .sum::<f64>();
                (1.8 * (kick + bass + 0.12 * chord + hiss * noise)).clamp(-1., 1.) as f32
            })
        })
        .collect()
}

// Compare the kick with the eighteen milliseconds before it. The
// midrange of the kick carries the hit even over a loud bass line.
fn steps(sound: &[Frame], hits: &[usize], lo: f64, hi: f64) -> Vec<f64> {
    let mut mono: Vec<_> = sound.iter().map(|s| f64::from(s[0] + s[1])).collect();
    // Two pairs of Butterworth high and low passes.
    for _ in 0..2 {
        for (low_pass, hz) in [(false, lo), (true, hi)] {
            let (s, c) = (TAU * hz / RATE as f64).sin_cos();
            let a = s / 2_f64.sqrt();
            let sign = if low_pass { 1. } else { -1. };
            let b = (1. - sign * c) / 2.;
            let (mut x1, mut x2, mut y1, mut y2) = (0., 0., 0., 0.);
            for x in &mut mono {
                let y = (b * (*x + 2. * sign * x1 + x2) + 2. * c * y1 - (1. - a) * y2) / (1. + a);
                x2 = x1;
                x1 = *x;
                y2 = y1;
                y1 = y;
                *x = y;
            }
        }
    }
    let mean = |part: &[f64]| part.iter().map(|v| v * v).sum::<f64>() / part.len() as f64;
    hits.iter()
        .map(|&at| {
            let before = mean(&mono[at - RATE / 50..at - RATE / 500]);
            let hit = mean(&mono[at..at + RATE * 3 / 100]);
            db(hit / before)
        })
        .collect()
}

#[test]
#[ignore = "known weakness: a kick in a hard limited mix rises too little from 120 to 300 Hz"]
fn the_kick_still_rises_over_a_limited_mix() {
    let mix = limited_mix();
    let tempo = 8.;
    let played = play(&mix, tempo);
    let speed = 1. + tempo / 100.;
    let reach = make(RATE as u32).reach();
    let natural: Vec<_> = (0..played.audio.len()).map(|i| mix[reach + (i as f64 * speed).round() as usize]).collect();
    let beats = &played.beats[..played.beats.len() - 1];
    for (lo, hi) in [(60., 120.), (120., 300.)] {
        let original = steps(&natural, beats, lo, hi);
        let now = steps(&played.audio, beats, lo, hi);
        let mut change: Vec<_> = now.iter().zip(original).map(|(a, b)| a - b).collect();
        change.sort_by(f64::total_cmp);
        assert!(change[0] > -3. && change[change.len() / 2] > -1., "{lo} Hz: {change:?}");
    }
}

// Low notes with random overtones, under a chord that differs between
// left and right. The bass sounds the same on both sides.
fn held_bass(rate: usize, seed: u32) -> (Vec<Frame>, f64) {
    let seconds = 2.;
    let mut random = seed.wrapping_mul(7919).wrapping_add(1);
    let mut dice = move || {
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(random >> 8) / f64::from(1 << 24)
    };
    let mut out = vec![SILENCE; (seconds * rate as f64) as usize];
    let mut add = |hz: f64, waves: &[(f64, [f64; 2])]| {
        for (i, frame) in out.iter_mut().enumerate() {
            let t = i as f64 / rate as f64;
            for (k, (level, turned)) in waves.iter().enumerate() {
                for (s, turned) in frame.iter_mut().zip(turned) {
                    *s += (level * (TAU * ((k + 1) as f64 * hz * t + turned)).sin()) as f32;
                }
            }
        }
    };
    for hz in [220., 261.63, 329.63] {
        let waves: Vec<_> = (1..=12).map(|k| (0.05 / f64::from(k), [dice(), dice()])).collect();
        add(hz, &waves);
    }
    let hz = 30. * (110_f64 / 30.).powf(dice());
    let fall = 0.5 + 1.5 * dice();
    // Every second bass has all its overtones in step, as a sawtooth
    // has. Then each wave rises at once, as a kick does.
    let in_step = seed % 2 == 1;
    let waves: Vec<_> = (1..=20)
        .map(|k| {
            let level = 0.4 / f64::from(k).powf(fall);
            if in_step || k == 1 { (level, [0.; 2]) } else { (level * dice(), [dice(); 2]) }
        })
        .collect();
    add(hz, &waves);
    (out, hz)
}

// How far a held bass is out of tune at this tempo: its pitch in Hz, and the error in cents.
fn bass_error(rate: usize, seed: u32, percent: f64) -> (f64, f64) {
    let (track, hz) = held_bass(rate, seed);
    let mut g = make(rate as u32);
    let (h, reach) = (g.hop(), g.reach());
    let mut out = vec![SILENCE; h];
    let mut audio: Vec<Frame> = vec![];
    let (mut place, mut prev) = (reach as f64, reach);
    while place.round() as usize + reach <= track.len() {
        let center = place.round() as usize;
        g.grain(&track[center - reach..center + reach], center - prev, &mut out);
        audio.extend(&out);
        prev = center;
        place += h as f64 * (1. + percent / 100.);
    }
    // How far the note has turned in each step of 50 ms.
    let (size, step) = (rate * 3 / 10, rate / 20);
    let turns: Vec<f64> = (rate * 2 / 5..audio.len() - size)
        .step_by(step)
        .map(|from| {
            let (mut a, mut b) = (0., 0.);
            for (i, frame) in audio[from..from + size].iter().enumerate() {
                let w = 1. - (TAU * i as f64 / size as f64).cos();
                let (s, c) = (TAU * hz * (from + i) as f64 / rate as f64).sin_cos();
                a += w * c * f64::from(frame[0]);
                b += w * s * f64::from(frame[0]);
            }
            a.atan2(b) / TAU
        })
        .collect();
    let turned: f64 = turns.windows(2).map(|w| w[1] - w[0]).map(|t| t - t.round()).sum();
    let seconds = ((turns.len() - 1) * step) as f64 / rate as f64;
    (hz, 1200. * (1. + turned / seconds / hz).log2())
}

fn basses_keep_their_pitch(rates: [usize; 2], lowest: f64, seeds: std::ops::Range<u32>) {
    let mut bad = vec![];
    for rate in rates {
        for seed in seeds.clone() {
            for percent in [-6., 4.] {
                let (hz, cents) = bass_error(rate, seed, percent);
                if hz >= lowest && cents.abs() > 5. {
                    bad.push(format!("card {rate}, bass {seed} of {hz:.1} Hz, {percent}%: {cents:.1} cents"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// A machine that takes the waves of a bass for drums copies them all,
// and then the bass is out of tune by the whole tempo.
#[test]
fn a_bass_of_any_shape_keeps_its_pitch_under_a_wide_chord() {
    basses_keep_their_pitch([44_100, 48_000], 30., 0..12);
}

// The search for attacks looked back only 16 ms on these cards, and
// took each wave of the basses at 37 and 53 Hz for a drum.
#[test]
fn a_bass_keeps_its_pitch_on_a_fast_card() {
    basses_keep_their_pitch([96_000, 192_000], 37., 43..55);
}

#[test]
#[ignore = "known weakness: the window of 43 ms can't separate the overtones of a bass below 37 Hz, up to 15 cents"]
fn the_lowest_basses_keep_their_pitch_on_a_fast_card() {
    basses_keep_their_pitch([96_000, 192_000], 30., 0..60);
}
