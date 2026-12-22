//! Measures step-4 wheel / scratching on a real [`Deck`] (rules 55 to 70 of `engine/SPEC.md`).
//!
//! Every place and delay check decodes the position directly from the audio output (`tracks::note` quadrature phase,
//! `tracks::places`, or `tracks::kicks`), never from `Status::position` alone.

use super::rates::{Complex, Window, tone_gain_and_phase_error, worst_false_note_up_to_20k};
use super::real::{RealMeasurement, format_db, loaded_track, pair_label, rate_label};
use super::{BEAT_LIMIT_MS, CLICK_LIMIT_DB, RATE, SLOW_LIMIT_SHARE, soft_start};
use crate::guard;
use crate::measure;
use crate::run::{Blocks, Script, run};
use crate::tracks;
use deck_core::{
    Beats, CHUNK, Deck, Frame, Hand, Loaded, Press, RELEASE_MS, SILENCE, START_MS, STOP_MS, Stamped, Track, Wheel,
    frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

const BLOCK: usize = 256;
const LEVEL: f64 = 0.9;
const WIN_LEN: usize = 8_192;
const FFT_LEN: usize = 16_384;
const KAISER_BETA: f64 = 14.0;

/// Wheel limits from `engine/SPEC.md` ("How we measure").
pub const WHEEL_PAD_LIMIT_MS: f64 = 20.0;
pub const WHEEL_JOG_LIMIT_MS: f64 = 5.0;
pub const WHEEL_SPREAD_LIMIT_MS: f64 = 1.0;
pub const WHEEL_SCRATCH_LIMIT_MS: f64 = 1.0;
pub const WHEEL_FALSE_LIMIT_DB: f64 = -60.0;

fn loaded_with_beats(track: Arc<Track>, beats: Beats) -> Loaded {
    Loaded { track, beats: Arc::new(beats) }
}

/// Decodes the track position in seconds from a 1 Hz quadrature `tracks::note` frame (`L = A sin`, `R = -A cos`),
/// unwrapped to the nearest whole second of `hint_sec`. Returns `None` when the frame is near silence.
fn decode_note_sec(frame: Frame, hint_sec: f64) -> Option<f64> {
    let l = f64::from(frame[0]);
    let r = f64::from(frame[1]);
    let amp = l.hypot(r);
    if !amp.is_finite() || amp < 0.05 {
        return None;
    }
    // `tracks::note` writes L = A sin(theta), R = -A cos(theta), so atan2(L, -R) == theta in (-pi, pi].
    let frac = l.atan2(-r) / TAU;
    let cycles = (hint_sec - frac).round();
    Some(cycles + frac)
}

/// Appends linear reports from `(t_start, g0)` to `(t_start + dur_frames, g1)` at cadence `step_frames`.
fn add_ramp(
    mut script: Script,
    touch: u64,
    t_start: u64,
    dur_frames: u64,
    step_frames: u64,
    (g0, g1): (f64, f64),
) -> (Script, u64) {
    let step = step_frames.max(1);
    let mut dt = step;
    while dt < dur_frames {
        let frac = dt as f64 / dur_frames as f64;
        script = script.hand(t_start + dt, touch, g0 + (g1 - g0) * frac);
        dt += step;
    }
    script = script.hand(t_start + dur_frames, touch, g1);
    (script, t_start + dur_frames)
}

struct DelaySpec {
    wheel: Wheel,
    report_ms: f64,
    limit_ms: f64,
    key: &'static str,
    spread_key: &'static str,
    name: &'static str,
    target: &'static str,
}

/// Measures movement delay and spread for one [`Wheel`] across six speeds (1x, 2x, 4x, forwards and backwards),
/// decoding track place directly from a 1 Hz quadrature tone.
fn measure_one_wheel_delay(make: &dyn Fn(u32) -> Box<dyn Deck>, spec: DelaySpec) -> RealMeasurement {
    let DelaySpec { wheel, report_ms, limit_ms, key, spread_key, name, target } = spec;
    let card_rate = RATE;
    let r_card = f64::from(card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let step = ms(report_ms).max(1);
    let nominal_delay_s = (wheel.gap + 0.5 * wheel.smooth) / 1000.0;
    let settle_ms = wheel.gap + wheel.smooth + 12.0;

    // 1 Hz quadrature tone: 1 cycle = 1.0 s of music, unambiguous over +/-0.5 s and immune to `hand_volume`.
    let track = Track::from_frames(card_rate, &tracks::note(card_rate, card_rate as usize * 4, 1.0, LEVEL));

    let mut script = Script::new(0).on_wheel(wheel).press(0, Press::Load(loaded_track(track)));
    let touch = 1_u64;
    let mut t = 100_u64;
    script = script.hand(t, touch, 0.0);

    // Move paused track cleanly to `1.5 s` and rest before running constant-speed sweeps around `1.5 s`.
    let center = 1.5_f64;
    (script, t) = add_ramp(script, touch, t, ms(250.0), step, (0.0, center));
    t += ms(settle_ms);
    script = script.hand(t, touch, center);

    let sweeps: [(f64, f64); 6] = [(1.0, 90.0), (-1.0, 90.0), (2.0, 90.0), (-2.0, 90.0), (4.0, 75.0), (-4.0, 75.0)];

    struct SweepInfo {
        speed: f64,
        t_start: u64,
        dur: u64,
        g0: f64,
    }
    let mut infos = Vec::with_capacity(sweeps.len());
    let mut g = center;
    for &(speed, dur_ms) in &sweeps {
        let dur = ms(dur_ms);
        let g0 = g;
        let g1 = g0 + speed * (dur as f64 / r_card);
        infos.push(SweepInfo { speed, t_start: t, dur, g0 });
        (script, t) = add_ramp(script, touch, t, dur, step, (g0, g1));
        g = g1;
        t += ms(settle_ms);
        script = script.hand(t, touch, g);
    }
    script = script.release(t + ms(10.0), touch, g);
    script.frames = t + ms(40.0);

    let mut deck = make(card_rate);
    let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

    let mut min_ms = f64::INFINITY;
    let mut max_ms = f64::NEG_INFINITY;
    let mut missing = false;
    let mut worst_note = String::new();
    let skip_start = ms(wheel.gap + wheel.smooth + 6.0);
    let skip_end = ms(4.0);

    for info in &infos {
        let lo = info.t_start + skip_start;
        let hi = info.t_start + info.dur.saturating_sub(skip_end);
        if lo >= hi || (hi as usize) > rec.sound.len() {
            missing = true;
            worst_note = format!("{:+.0}x short window", info.speed);
            continue;
        }
        let mut sum = 0.0_f64;
        let mut count = 0_u64;
        for f in lo..hi {
            let elapsed_s = (f - info.t_start) as f64 / r_card;
            let hint = info.g0 + info.speed * (elapsed_s - nominal_delay_s);
            if let Some(pos_s) = decode_note_sec(rec.sound[f as usize], hint) {
                let d_ms = (elapsed_s - (pos_s - info.g0) / info.speed) * 1000.0;
                sum += d_ms;
                count += 1;
            }
        }
        if count < (hi - lo) / 2 {
            missing = true;
            worst_note = format!("{:+.0}x silent", info.speed);
            continue;
        }
        let mean_ms = sum / count as f64;
        if mean_ms < min_ms {
            min_ms = mean_ms;
        }
        if mean_ms > max_ms {
            max_ms = mean_ms;
            worst_note = format!("{:+.0}x (spread {:.2}ms)", info.speed, (max_ms - min_ms).max(0.0));
        }
    }

    let spread_ms = if !missing && min_ms.is_finite() && max_ms.is_finite() { max_ms - min_ms } else { f64::INFINITY };
    if !missing && min_ms.is_finite() && max_ms.is_finite() {
        worst_note = format!("spread {spread_ms:.2}ms (1..4x +/-)");
    }
    // Small 0.05 ms allowance only for sub-frame rounding of discrete frame counts at 44.1 kHz.
    let ok = !missing
        && min_ms.is_finite()
        && max_ms.is_finite()
        && min_ms >= 0.0
        && max_ms <= limit_ms + 0.05
        && spread_ms <= WHEEL_SPREAD_LIMIT_MS;

    let display = if missing || !max_ms.is_finite() {
        "none".to_string()
    } else if limit_ms >= 10.0 {
        format!("{min_ms:.1}..{max_ms:.1} ms")
    } else {
        format!("{min_ms:.2}..{max_ms:.2} ms")
    };

    RealMeasurement {
        key,
        name,
        target,
        value: (!missing && max_ms.is_finite()).then_some(max_ms),
        display,
        ok,
        info: false,
        time_dependent: false,
        note: worst_note,
        baseline_values: if !missing && max_ms.is_finite() {
            vec![(key, max_ms), (spread_key, spread_ms)]
        } else {
            Vec::new()
        },
    }
}

/// Measures `Wheel pad delay` (<=20 ms, spread <=1 ms) and `Wheel jog delay` (<=5 ms, spread <=1 ms).
pub(super) fn measure_wheel_delay(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    vec![
        measure_one_wheel_delay(
            make,
            DelaySpec {
                wheel: Wheel::TRACKPAD,
                report_ms: 10.0,
                limit_ms: WHEEL_PAD_LIMIT_MS,
                key: "wheel_pad_ms",
                spread_key: "wheel_pad_spread_ms",
                name: "Wheel pad delay",
                target: "<=20ms +/-1",
            },
        ),
        measure_one_wheel_delay(
            make,
            DelaySpec {
                wheel: Wheel::JOG,
                report_ms: 1.0,
                limit_ms: WHEEL_JOG_LIMIT_MS,
                key: "wheel_jog_ms",
                spread_key: "wheel_jog_spread_ms",
                name: "Wheel jog delay",
                target: "<=5ms +/-1",
            },
        ),
    ]
}

/// Measures `Wheel scratch` (<1.0 ms): place decoded from the sound against the smooth hand path `delay` later
/// (60 ms each way, 4 times a second) on both `Wheel::TRACKPAD` and `Wheel::JOG`.
pub(super) fn measure_wheel_scratch(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let card_rate = RATE;
    let r_card = f64::from(card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let track = Track::from_frames(card_rate, &tracks::note(card_rate, card_rate as usize * 3, 1.0, LEVEL));

    let mut worst_err_ms = 0.0_f64;
    let mut worst_where = String::new();
    let mut failed = false;

    for (lbl, wheel, report_ms) in [("trackpad", Wheel::TRACKPAD, 10.0), ("jog", Wheel::JOG, 1.0)] {
        let step = ms(report_ms).max(1);
        let delay_s = (wheel.gap + 0.5 * wheel.smooth) / 1000.0;
        let center = 1.0_f64;

        let mut script = Script::new(0).on_wheel(wheel).press(0, Press::Load(loaded_track(track.clone())));
        let touch = 1_u64;
        let mut t = 100_u64;
        script = script.hand(t, touch, 0.0);
        (script, t) = add_ramp(script, touch, t, ms(200.0), step, (0.0, center));
        t += ms(wheel.gap + wheel.smooth + 15.0);
        script = script.hand(t, touch, center);

        // 60 ms each way (0 -> +60 ms -> -60 ms -> 0, or +60 ms / -60 ms around center), 4 cycles/s over 2.0 s.
        // `0.030 * (1 - cos(2*pi*4*t))` starts smoothly at velocity 0 and moves 60 ms forward, then 60 ms back, 4x/s.
        let osc_start = t;
        let osc_dur = ms(2_000.0);
        let path_at = |elapsed_s: f64| -> f64 {
            if elapsed_s <= 0.0 { center } else { center + 0.030 * (1.0 - (TAU * 4.0 * elapsed_s).cos()) }
        };

        let mut dt = step;
        while dt <= osc_dur {
            let g = path_at(dt as f64 / r_card);
            script = script.hand(osc_start + dt, touch, g);
            dt += step;
        }
        let end_g = path_at(osc_dur as f64 / r_card);
        t = osc_start + osc_dur;
        script = script.release(t + ms(10.0), touch, end_g);
        script.frames = t + ms(40.0);

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

        // Skip the first 100 ms so the initial delay buffer is filled, then check every audible frame.
        let lo = osc_start + ms(100.0);
        let hi = osc_start + osc_dur.saturating_sub(ms(20.0));
        let mut checked = 0_u64;
        let mut wheel_max = 0.0_f64;
        for f in lo..hi {
            let elapsed_s = (f - osc_start) as f64 / r_card;
            let expected = path_at(elapsed_s - delay_s);
            if let Some(got) = decode_note_sec(rec.sound[f as usize], expected) {
                checked += 1;
                let err_ms = (got - expected).abs() * 1000.0;
                if err_ms > wheel_max {
                    wheel_max = err_ms;
                }
            }
        }
        if checked < (hi - lo) / 2 {
            failed = true;
            worst_where = format!("{lbl} silent");
        } else if wheel_max >= worst_err_ms || worst_where.is_empty() {
            worst_err_ms = wheel_max;
            worst_where = format!("{lbl} 60ms 4Hz");
        }
    }

    let ok = !failed && worst_err_ms.is_finite() && worst_err_ms < WHEEL_SCRATCH_LIMIT_MS;
    RealMeasurement {
        key: "wheel_scratch_ms",
        name: "Wheel scratch",
        target: "<1.0 ms",
        value: (!failed && worst_err_ms.is_finite()).then_some(worst_err_ms),
        display: if failed { "silent".to_string() } else { format!("{worst_err_ms:.3} ms") },
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !failed && worst_err_ms.is_finite() {
            vec![("wheel_scratch_ms", worst_err_ms)]
        } else {
            Vec::new()
        },
    }
}

/// Measures `Wheel place` (0 wrong): exact decoded place in the sound (`tracks::places` and `tracks::kicks`)
/// after a stop (including going past frame 0 and returning, rule 63) and after 1,000 direction turns.
pub(super) fn measure_wheel_place(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let card_rate = RATE;
    let r_card = f64::from(card_rate);
    let s = frames_in(START_MS, card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let step = ms(1.0).max(1);
    let places_track = Track::from_frames(card_rate, &tracks::places(0, card_rate as usize * 3));

    let mut wrong = 0_u64;
    let mut worst_note = String::new();

    // 1. Paused stop + back past frame 0 (-0.2 s) + return to +0.3 s (frame 13,230) -> release -> Play -> exact places.
    {
        let mut script = Script::new(0).on_wheel(Wheel::JOG).press(0, Press::Load(loaded_track(places_track.clone())));
        let mut t = 100_u64;
        script = script.hand(t, 1, 0.0);
        (script, t) = add_ramp(script, 1, t, ms(120.0), step, (0.0, 0.5));
        t += ms(20.0);
        script = script.hand(t, 1, 0.5);
        // Back past frame 0 to -0.2 s; rule 63 requires keeping the true negative place.
        (script, t) = add_ramp(script, 1, t, ms(180.0), step, (0.5, -0.2));
        t += ms(20.0);
        script = script.hand(t, 1, -0.2);
        // Forward to +0.3 s = 13,230 whole frames.
        (script, t) = add_ramp(script, 1, t, ms(120.0), step, (-0.2, 0.3));
        t += ms(30.0);
        script = script.release(t, 1, 0.3);
        let play_at = t + ms(30.0);
        let origin = play_at + s;
        script = script.press(play_at, Press::Play);
        script.frames = origin + 1_200;

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        let expected_start = (0.3 * r_card).round() as u64;
        let mut sub_wrong = 0_u64;
        for k in 0..1_000_u64 {
            if tracks::place(rec.sound[(origin + k) as usize]) != Some(expected_start + k) {
                sub_wrong += 1;
            }
        }
        wrong += sub_wrong;
        if sub_wrong > 0 {
            worst_note = format!("stop/past-0 ({sub_wrong} bad)");
        }
    }

    // 2. 1,000 turns on a paused deck ending at +0.5 s (frame 22,050) -> release -> Play -> exact places.
    {
        let mut script = Script::new(0).on_wheel(Wheel::JOG).press(0, Press::Load(loaded_track(places_track)));
        let mut t = 100_u64;
        script = script.hand(t, 1, 0.0);
        (script, t) = add_ramp(script, 1, t, ms(100.0), step, (0.0, 0.5));
        let half = ms(4.0);
        for _ in 0..500_usize {
            (script, t) = add_ramp(script, 1, t, half, step, (0.5, 0.51));
            (script, t) = add_ramp(script, 1, t, half, step, (0.51, 0.5));
        }
        t += ms(30.0);
        script = script.release(t, 1, 0.5);
        let play_at = t + ms(30.0);
        let origin = play_at + s;
        script = script.press(play_at, Press::Play);
        script.frames = origin + 1_200;

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        let expected_start = (0.5 * r_card).round() as u64;
        let mut sub_wrong = 0_u64;
        for k in 0..1_000_u64 {
            if tracks::place(rec.sound[(origin + k) as usize]) != Some(expected_start + k) {
                sub_wrong += 1;
            }
        }
        wrong += sub_wrong;
        if sub_wrong > 0 && worst_note.is_empty() {
            worst_note = format!("1000 turns ({sub_wrong} bad)");
        }
    }

    // 3. Playing deck: scratch out and back to 0, stop, release -> kicks land at exact `origin + kick + hold`.
    {
        let kick_at = [1.0 * r_card, 1.5 * r_card];
        let k_track = Track::from_frames(card_rate, &tracks::kicks(card_rate, card_rate as usize * 3, &kick_at));
        let play_at = 100_u64;
        let origin = play_at + s;
        let t_touch = origin + ms(200.0);
        let mut script = Script::new(0)
            .on_wheel(Wheel::JOG)
            .press(0, Press::Load(loaded_track(k_track)))
            .press(play_at, Press::Play);
        let mut t = t_touch;
        script = script.hand(t, 1, 0.0);
        (script, t) = add_ramp(script, 1, t, ms(60.0), step, (0.0, 0.08));
        (script, t) = add_ramp(script, 1, t, ms(60.0), step, (0.08, 0.0));
        t += ms(30.0);
        let t_rel = t;
        script = script.release(t_rel, 1, 0.0);
        let hold = t_rel - t_touch;
        let exp1 = (origin + hold) as f64 + kick_at[0];
        let exp2 = (origin + hold) as f64 + kick_at[1];
        script.frames = (exp2 + 0.35 * r_card).ceil() as u64;

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        if found.len() != 2 {
            wrong += 2;
            if worst_note.is_empty() {
                worst_note = format!("playing release ({}/2 kicks)", found.len());
            }
        } else {
            for (k, exp) in found.iter().zip([exp1, exp2]) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / r_card * 1000.0;
                if err_ms > BEAT_LIMIT_MS {
                    wrong += 1;
                    if worst_note.is_empty() {
                        worst_note = format!("playing release off {err_ms:.2}ms");
                    }
                }
            }
        }
    }

    if worst_note.is_empty() {
        worst_note = "stop, past 0, 1000 turns".to_string();
    }

    RealMeasurement {
        key: "wheel_place_wrong",
        name: "Wheel place",
        target: "0 wrong",
        value: Some(wrong as f64),
        display: format!("{wrong}"),
        ok: wrong == 0,
        info: false,
        time_dependent: false,
        note: worst_note,
        baseline_values: vec![("wheel_place_wrong", wrong as f64)],
    }
}

/// Measures `Wheel false` (<-60 dB): aliasing of high notes at 2x, 4x and 8x speed, forwards and backwards (rule 62).
pub(super) fn measure_wheel_false_notes(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let win = Window::kaiser(WIN_LEN, KAISER_BETA);
    let mut fft_buf = vec![Complex::default(); FFT_LEN];

    let card_rate = RATE;
    let r_card = f64::from(card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let step = ms(1.0).max(1);

    let mut worst_db = f64::NEG_INFINITY;
    let mut worst_note = String::new();
    let mut quiet_passband: Option<String> = None;

    for file_rate in [44_100_u32, 48_000] {
        let r_file = f64::from(file_rate);
        let file_nyq = 0.5 * r_file;
        let tag = pair_label(file_rate, card_rate);

        for speed in [2.0_f64, -2.0, 4.0, -4.0, 8.0, -8.0] {
            let abs_v = speed.abs();
            // High notes whose output frequencies exceed card Nyquist (22.05 kHz) and alias below 20 kHz,
            // plus one passband reference at 1 kHz output so a muted deck cannot pass.
            let mut high_file_freqs = Vec::new();
            for out_hz in [r_card - 19_000.0, r_card - 10_000.0, 0.92 * file_nyq * abs_v] {
                let f_file = out_hz / abs_v;
                if f_file > 500.0 && f_file < 0.97 * file_nyq {
                    high_file_freqs.push(f_file);
                }
            }
            let pass_file_hz = 1_000.0 / abs_v;

            // Sweep window: 230 ms at `speed` (`WIN_LEN = 8192` frames = 185.8 ms fits cleanly after 20 ms settle).
            let dur_ms = 230.0;
            let dur = ms(dur_ms);
            let span_s = abs_v * (dur as f64 / r_card);
            let start_s = if speed > 0.0 { 0.3 } else { span_s + 0.5 };
            let end_s = start_s + speed * (dur as f64 / r_card);
            let track_secs = (start_s.max(end_s) + 0.3).ceil();
            let file_frames = (track_secs * r_file) as usize;

            let build_script = |track: Arc<Track>| -> (Script, usize) {
                let mut script = Script::new(0).on_wheel(Wheel::JOG).press(0, Press::Load(loaded_track(track)));
                let mut t = 64_u64;
                script = script.hand(t, 1, 0.0);
                // Move to `start_s` at moderate speed, rest, then sweep at constant `speed`.
                let prep_ms = ((start_s / 6.0) * 1000.0).max(40.0);
                (script, t) = add_ramp(script, 1, t, ms(prep_ms), step, (0.0, start_s));
                t += ms(20.0);
                script = script.hand(t, 1, start_s);
                let sweep_start = t;
                (script, t) = add_ramp(script, 1, t, dur, step, (start_s, end_s));
                script = script.release(t + ms(5.0), 1, end_s);
                script.frames = t + ms(25.0);
                (script, (sweep_start + ms(25.0)) as usize)
            };

            // Passband sanity check: a 1 kHz output note must remain audible (within 1 dB of full level).
            {
                let track = Track::from_frames(file_rate, &tracks::note(file_rate, file_frames, pass_file_hz, LEVEL));
                let (script, from) = build_script(track);
                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
                let slice = &rec.sound[from..from + WIN_LEN];
                let (gain_db, _) = tone_gain_and_phase_error(slice, card_rate, 1_000.0, &win);
                if (!gain_db.is_finite() || gain_db < -1.0) && quiet_passband.is_none() {
                    quiet_passband = Some(format!("{tag} {speed:+.0}x 1kHz {gain_db:+.1}dB"));
                }
            }

            // Alias check for each above-Nyquist tone.
            for file_hz in high_file_freqs {
                let out_hz = file_hz * abs_v;
                let track = Track::from_frames(file_rate, &tracks::note(file_rate, file_frames, file_hz, LEVEL));
                let (script, from) = build_script(track);
                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
                let slice = &rec.sound[from..from + WIN_LEN];
                let (db, spur_hz) = worst_false_note_up_to_20k(slice, card_rate, out_hz, &win, &mut fft_buf);
                if db.is_nan() || (!worst_db.is_nan() && db > worst_db) || worst_note.is_empty() {
                    worst_db = db;
                    worst_note = format!("{tag} {speed:+.0}x @{:.1}k", spur_hz / 1000.0);
                }
            }
        }
    }

    if let Some(err) = quiet_passband {
        worst_db = 0.0;
        worst_note = err;
    }

    let ok = !worst_db.is_nan() && worst_db < WHEEL_FALSE_LIMIT_DB;
    RealMeasurement {
        key: "wheel_false_db",
        name: "Wheel false",
        target: "<-60 dB",
        value: (!worst_db.is_nan()).then_some(worst_db),
        display: format_db(worst_db),
        ok,
        info: false,
        time_dependent: false,
        note: worst_note,
        baseline_values: if !worst_db.is_nan() { vec![("wheel_false_db", worst_db)] } else { Vec::new() },
    }
}

/// Measures `Wheel clicks` (<-80 dB): clicks at touch, release, turns 8 times a second, trembling hand,
/// and touch during a key-locked loop blend.
pub(super) fn measure_wheel_clicks(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_db = f64::NEG_INFINITY;
    let mut worst_where = String::new();

    for (file_rate, card_rate) in [(44_100_u32, 44_100_u32), (48_000, 44_100)] {
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        let mut low = tracks::low_notes(file_rate, file_rate as usize * 6);
        soft_start(&mut low, (file_rate / 10) as usize);
        let track = Track::from_frames(file_rate, &low);

        // 1. Touch & release (while playing still, playing moving, and paused moving), both wheels.
        for (w_lbl, wheel, rep_ms) in [("pad", Wheel::TRACKPAD, 10.0), ("jog", Wheel::JOG, 1.0)] {
            let step = ms(rep_ms).max(1);
            let mut script = Script::new(0)
                .on_wheel(wheel)
                .press(0, Press::Load(loaded_track(track.clone())))
                .press(ms(20.0), Press::Play);
            let mut t = ms(20.0) + s + ms(250.0);
            // Touch still and release.
            script = script.hand(t, 1, 0.0);
            t += ms(120.0);
            script = script.release(t, 1, 0.0);
            t += ms(200.0);
            // Touch, move forward/back, release while moving.
            script = script.hand(t, 2, 0.0);
            (script, t) = add_ramp(script, 2, t, ms(100.0), step, (0.0, 0.12));
            (script, t) = add_ramp(script, 2, t, ms(80.0), step, (0.12, 0.02));
            script = script.release(t, 2, 0.02);
            t += ms(200.0);
            // Pause, touch & move while paused, release.
            script = script.press(t, Press::Play);
            t += f + ms(40.0);
            script = script.hand(t, 3, 0.0);
            (script, t) = add_ramp(script, 3, t, ms(100.0), step, (0.0, 0.15));
            (script, t) = add_ramp(script, 3, t, ms(100.0), step, (0.15, 0.05));
            script = script.release(t, 3, 0.05);
            script.frames = t + ms(80.0);

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db) || worst_where.is_empty() {
                worst_db = c.db;
                worst_where = format!("{tag} {w_lbl} touch @{:.2}s", c.frame as f64 / r_card);
            }
        }

        // 2. Turns 8 times a second (4 full cycles/s, 8 direction reversals/s) on both wheels.
        for (w_lbl, wheel, rep_ms) in [("pad", Wheel::TRACKPAD, 10.0), ("jog", Wheel::JOG, 1.0)] {
            let step = ms(rep_ms).max(1);
            let mut script = Script::new(0)
                .on_wheel(wheel)
                .press(0, Press::Load(loaded_track(track.clone())))
                .press(ms(20.0), Press::Play);
            let mut t = ms(20.0) + s + ms(350.0);
            let osc_start = t;
            let osc_dur = ms(1_500.0);
            script = script.hand(t, 1, 0.0);
            let mut dt = step;
            while dt <= osc_dur {
                // 4 Hz sinusoid: 8 direction turns/s, peak speed ~1.0x (193 Hz * 1.0 << 3 kHz).
                let g = 0.040 * (1.0 - (TAU * 4.0 * (dt as f64 / r_card)).cos());
                script = script.hand(osc_start + dt, 1, g);
                dt += step;
            }
            t = osc_start + osc_dur;
            script = script.release(t + ms(10.0), 1, 0.0);
            script.frames = t + ms(120.0);

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db) || worst_where.is_empty() {
                worst_db = c.db;
                worst_where = format!("{tag} {w_lbl} 8t/s @{:.2}s", c.frame as f64 / r_card);
            }
        }

        // 3. Trembling hand (10 Hz + 17 Hz tremor constantly crossing speed 0) on both wheels.
        for (w_lbl, wheel, rep_ms) in [("pad", Wheel::TRACKPAD, 10.0), ("jog", Wheel::JOG, 1.0)] {
            let step = ms(rep_ms).max(1);
            let mut script = Script::new(0)
                .on_wheel(wheel)
                .press(0, Press::Load(loaded_track(track.clone())))
                .press(ms(20.0), Press::Play);
            let mut t = ms(20.0) + s + ms(350.0);
            let trem_start = t;
            let trem_dur = ms(1_000.0);
            script = script.hand(t, 1, 0.0);
            let mut dt = step;
            let mut last_g = 0.0_f64;
            while dt <= trem_dur {
                let sec = dt as f64 / r_card;
                // Two incommensurate tremor frequencies (10 Hz + 17 Hz), peak speed ~0.41x across standstill.
                last_g = 0.004 * (1.0 - (TAU * 10.0 * sec).cos()) + 0.0015 * (1.0 - (TAU * 17.0 * sec).cos());
                script = script.hand(trem_start + dt, 1, last_g);
                dt += step;
            }
            t = trem_start + trem_dur;
            script = script.release(t + ms(10.0), 1, last_g);
            script.frames = t + ms(120.0);

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db) || worst_where.is_empty() {
                worst_db = c.db;
                worst_where = format!("{tag} {w_lbl} trem @{:.2}s", c.frame as f64 / r_card);
            }
        }

        // 4. Touch during a key-locked track and during a loop blend (rules 69-70).
        {
            let beats = Beats::steady(127.0, 0.5, file_rate, low.len() as u64);
            let play_at = ms(20.0);
            let origin = play_at + s;
            let in_at = origin + ms(500.0);
            let out_at = origin + ms(1_320.0);
            // Touch right inside lap 1's 40 ms loop blend (~1.425 s), pull back, then release.
            let touch_at = origin + ms(1_425.0);
            let step = ms(1.0).max(1);
            let mut script = Script::new(0)
                .on_wheel(Wheel::JOG)
                .press(0, Press::Load(loaded_with_beats(track, beats)))
                .press(0, Press::Quantize(true))
                .press(0, Press::KeyLock(true))
                .press(0, Press::Tempo(0.06))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press(out_at, Press::LoopOut)
                .hand(touch_at, 1, 0.0);
            let mut t = touch_at;
            (script, t) = add_ramp(script, 1, t, ms(80.0), step, (0.0, -0.06));
            (script, t) = add_ramp(script, 1, t, ms(80.0), step, (-0.06, 0.02));
            script = script.release(t + ms(10.0), 1, 0.02);
            script.frames = t + ms(300.0);

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db) || worst_where.is_empty() {
                worst_db = c.db;
                worst_where = format!("{tag} KL+lp @{:.2}s", c.frame as f64 / r_card);
            }
        }
    }

    let ok = !worst_db.is_nan() && worst_db < CLICK_LIMIT_DB;
    RealMeasurement {
        key: "wheel_click_db",
        name: "Wheel clicks",
        target: "<-80 dB",
        value: (!worst_db.is_nan()).then_some(worst_db),
        display: format_db(worst_db),
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !worst_db.is_nan() { vec![("wheel_click_db", worst_db)] } else { Vec::new() },
    }
}

/// Measures `Wheel 100 touch` (<=0.1 ms): beat after 100 touches that didn't move must be late by exactly the total
/// time the hand was on the wheel (rule 59).
pub(super) fn measure_wheel_100_touches(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_ms = 0.0_f64;
    let mut worst_where = String::new();
    let mut missed = false;

    for (file_rate, card_rate) in [(44_100_u32, 44_100_u32), (48_000, 44_100)] {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        // Place kicks well after all 100 touches complete (~2.5 s played + ~2.5 s held = ~5.0 s output).
        let kick_secs = [2.8_f64, 3.3];
        let kick_file: Vec<f64> = kick_secs.iter().map(|&sec| sec * r_file).collect();
        let kick_frames = tracks::kicks(file_rate, file_rate as usize * 4, &kick_file);
        let track = Track::from_frames(file_rate, &kick_frames);

        let play_at = 200_u64;
        let origin = play_at + s;
        let mut script =
            Script::new(0).on_wheel(Wheel::JOG).press(0, Press::Load(loaded_track(track))).press(play_at, Press::Play);

        let mut t = origin + ms(100.0);
        let mut total_hold = 0_u64;
        let gap = ms(RELEASE_MS + 12.0);
        for i in 1..=100_u64 {
            // Every hold >= 15 ms (> TOUCH_MS = 10 ms) and every gap >= 22 ms (> RELEASE_MS = 10 ms),
            // so by rule 59 each touch delays the track by exact `hold` frames.
            let hold = ms(15.0 + (i % 5) as f64 * 5.0);
            script = script.hand(t, i, 0.0).release(t + hold, i, 0.0);
            total_hold += hold;
            t += hold + gap;
        }

        let expected: Vec<f64> = kick_secs.iter().map(|&sec| (origin + total_hold) as f64 + sec * r_card).collect();
        script.frames = (expected[1] + 0.35 * r_card).ceil() as u64;

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        if found.len() != expected.len() {
            missed = true;
            worst_where = format!("{tag} found {}/{}", found.len(), expected.len());
        } else {
            for (k, &exp) in found.iter().zip(&expected) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / r_card * 1000.0;
                if err_ms >= worst_ms || worst_where.is_empty() {
                    worst_ms = err_ms;
                    worst_where = format!("{tag} 100 touches");
                }
            }
        }
    }

    let ok = !missed && worst_ms.is_finite() && worst_ms <= BEAT_LIMIT_MS;
    RealMeasurement {
        key: "wheel_touches_ms",
        name: "Wheel 100 touch",
        target: "<=0.1 ms",
        value: (!missed && worst_ms.is_finite()).then_some(worst_ms),
        display: if missed { "missed".to_string() } else { format!("{worst_ms:.3} ms") },
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !missed && worst_ms.is_finite() {
            vec![("wheel_touches_ms", worst_ms)]
        } else {
            Vec::new()
        },
    }
}

/// Measures `Wheel slowest` (<10% of deadline): slowest 256-frame block with a hand at 8x speed and 1,000 reports/s.
pub(super) fn measure_wheel_slowest(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let card_rate = RATE;
    let r_card = f64::from(card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let deadline_ns = BLOCK as f64 * 1_000_000_000.0 / r_card;

    let mut worst_reported_ns = 0_u64;
    let mut any_first_late = false;
    let mut worst_label = String::new();

    for file_rate in [44_100_u32, 96_000] {
        let piece = tracks::low_notes(file_rate, CHUNK * 2);
        let track = Track::repeating(file_rate, &piece, 16);

        // 1,000 reports/s (every 1 ms = 44 frames): +8x for 250 ms, then -8x for 250 ms.
        let step = (r_card / 1_000.0).round() as u64;
        let mut hands = Vec::with_capacity(600);
        let mut t = 64_u64;
        let mut g = 0.0_f64;
        hands.push(Hand { touch: 1, at: t, gone: g, on: true });
        for _ in 0..250_u64 {
            t += step;
            g += 8.0 * (step as f64 / r_card);
            hands.push(Hand { touch: 1, at: t, gone: g, on: true });
        }
        for _ in 0..250_u64 {
            t += step;
            g -= 8.0 * (step as f64 / r_card);
            hands.push(Hand { touch: 1, at: t, gone: g, on: true });
        }
        hands.push(Hand { touch: 1, at: t + step, gone: g, on: false });

        let total_blocks = ((t + ms(40.0)).div_ceil(BLOCK as u64)) as usize;
        let mut best_nanos = vec![u64::MAX; total_blocks];
        let mut first_worst_ns = 0_u64;
        let passes = 5_usize;

        for pass in 0..passes {
            let mut deck = make(card_rate);
            deck.set_wheel(Wheel::JOG);
            let mut load = Some(Stamped { press: Press::Load(loaded_track(track.clone())), at: 0, heard: 0 });
            let mut h_idx = 0_usize;
            let mut buf = [SILENCE; BLOCK];
            for (b_idx, slot) in best_nanos.iter_mut().enumerate() {
                let block_end = (b_idx as u64 + 1) * BLOCK as u64;
                let (first_back, mut nanos) = guard::forbid(|| {
                    let start = Instant::now();
                    if let Some(p) = load.take()
                        && let Err(back) = deck.press(p)
                    {
                        load = Some(back);
                    }
                    while h_idx < hands.len() && hands[h_idx].at < block_end {
                        match deck.hand(hands[h_idx]) {
                            Ok(()) => h_idx += 1,
                            Err(_) => break,
                        }
                    }
                    deck.render(&mut buf);
                    let fb = deck.take_back();
                    let ns = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                    (fb, ns)
                });
                let mut back = first_back;
                while let Some(_loaded) = back {
                    let (nb, tb_ns) = guard::forbid(|| {
                        let st = Instant::now();
                        let nb = deck.take_back();
                        (nb, st.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64)
                    });
                    nanos = nanos.saturating_add(tb_ns);
                    back = nb;
                }
                if pass == 0 && nanos > first_worst_ns {
                    first_worst_ns = nanos;
                }
                *slot = (*slot).min(nanos);
            }
        }

        let worst_ns = best_nanos.iter().copied().max().unwrap_or(0);
        let first_late = first_worst_ns as f64 >= deadline_ns;
        let reported_ns = if first_late { first_worst_ns } else { worst_ns };
        if first_late {
            any_first_late = true;
        }
        if reported_ns >= worst_reported_ns || worst_label.is_empty() {
            worst_reported_ns = reported_ns;
            worst_label = if first_late {
                format!("late 1st run: {} 8x", rate_label(file_rate))
            } else {
                format!("{} 8x 1k/s", pair_label(file_rate, card_rate))
            };
        }
    }

    let worst_us = worst_reported_ns as f64 / 1000.0;
    let worst_share = worst_reported_ns as f64 / deadline_ns;
    let worst_pct = worst_share * 100.0;
    let display = if worst_us >= 1000.0 {
        format!("{:.1}ms {worst_pct:.0}%", worst_us / 1000.0)
    } else {
        format!("{worst_us:.1}us {worst_pct:.1}%")
    };

    RealMeasurement {
        key: "wheel_slow_pct",
        name: "Wheel slowest",
        target: "<10%",
        value: Some(worst_pct),
        display,
        ok: !any_first_late && worst_share < SLOW_LIMIT_SHARE,
        info: false,
        time_dependent: true,
        note: worst_label,
        baseline_values: vec![("wheel_slow_us", worst_us), ("wheel_slow_pct", worst_pct)],
    }
}
