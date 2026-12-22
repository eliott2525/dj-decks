//! Measures a real [`Deck`] (such as `deck_core::Engine`) on every step-1 target of `engine/SPEC.md`.

use super::{
    BEAT_LIMIT_MS, CLICK_LIMIT_DB, LEVEL_LIMIT_DB, NOISE_LIMIT_DB, PITCH_LIMIT_CENTS, POSITION_LIMIT_FRAMES, RATE,
    SHAPE_LIMIT_DB, SLOW_LIMIT_SHARE, soft_start,
};
use crate::guard;
use crate::measure;
use crate::run::{Blocks, Script, run};
use crate::tracks;
use deck_core::{
    Beats, CHUNK, Deck, Frame, Loaded, Press, SILENCE, START_MS, STOP_MS, Stamped, State, Track, frames_in, rise,
};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Speed error target from `engine/SPEC.md` ("Speed within 0.001%").
pub const SPEED_LIMIT_PCT: f64 = 0.001;
/// Press-to-sound consistency target from `engine/SPEC.md` ("The same each time to within 1 ms").
pub const PRESS_SPREAD_LIMIT_MS: f64 = 1.0;
/// Allowed offset from `START_MS` (2 ms) for `Engine` alone, without sound card or block delay.
pub const PRESS_TARGET_TOL_MS: f64 = 0.1;
/// Memory limit for one `Engine` without a track (`engine/SPEC.md`).
pub const MEMORY_LIMIT_MB: f64 = 20.0;
/// Time-to-first-sound target when opening a file (`engine/SPEC.md`).
pub const OPEN_READY_LIMIT_SECS: f64 = 0.24;

const BLOCK: usize = 256;
const CARD_RATES: [u32; 3] = [44_100, 48_000, 96_000];
const FILE_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];
/// Tolerance for fade frames (`track * rise`), where `f32` vs `f64` rounding differs by at most ~1e-6.
const FADE_TOL: f32 = 1e-5;

/// One row of the real-deck report.
#[derive(Debug, Clone)]
pub struct RealMeasurement {
    pub key: &'static str,
    pub name: &'static str,
    pub target: &'static str,
    pub value: Option<f64>,
    pub display: String,
    pub ok: bool,
    pub info: bool,
    pub time_dependent: bool,
    pub note: String,
    /// Flat `(key, value)` pairs saved into `baseline.json` when accepted.
    pub baseline_values: Vec<(&'static str, f64)>,
}

impl RealMeasurement {
    fn failed(key: &'static str, name: &'static str, target: &'static str, time_dependent: bool, note: String) -> Self {
        Self {
            key,
            name,
            target,
            value: None,
            display: "FAILED".to_string(),
            ok: false,
            info: false,
            time_dependent,
            note,
            baseline_values: Vec::new(),
        }
    }
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        format!("panicked: {s}")
    } else if let Some(s) = payload.downcast_ref::<String>() {
        format!("panicked: {s}")
    } else {
        "panicked".to_string()
    }
}

fn catch<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(panic_message)
}

fn loaded_track(track: Arc<Track>) -> Loaded {
    Loaded { track, beats: Arc::new(Beats::default()) }
}

fn rate_label(rate: u32) -> &'static str {
    match rate {
        44_100 => "44.1k",
        48_000 => "48k",
        88_200 => "88.2k",
        96_000 => "96k",
        192_000 => "192k",
        _ => "other",
    }
}

fn format_db(db: f64) -> String {
    if db.is_infinite() && db.is_sign_negative() {
        "-inf dB".to_string()
    } else if db.is_nan() {
        "NaN".to_string()
    } else {
        format!("{db:.1} dB")
    }
}

/// Runs every step-1 measurement on a deck factory `make(card_rate)`.
/// Any panic inside one measure is caught and recorded as failed so all remaining measures still run.
pub fn measure_real_deck(skip_time: bool, make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut out = Vec::new();

    out.push(match catch(|| measure_exact(make)) {
        Ok(m) => m,
        Err(msg) => RealMeasurement::failed("exact_wrong", "Exact frames", "0 wrong", false, msg),
    });

    out.push(match catch(|| measure_position(make)) {
        Ok(m) => m,
        Err(msg) => RealMeasurement::failed("pos_frames", "Position", "<1 frame", false, msg),
    });

    out.push(match catch(|| measure_clicks(make)) {
        Ok(m) => m,
        Err(msg) => RealMeasurement::failed("click_db", "Clicks", "<-80 dB", false, msg),
    });

    match catch(|| measure_beat(make)) {
        Ok(rows) => out.extend(rows),
        Err(msg) => {
            out.push(RealMeasurement::failed("beat_ms", "Beat timing", "<=0.1 ms", false, msg.clone()));
            out.push(RealMeasurement::failed("level_db", "Kick level", "<=0.1 dB", false, msg.clone()));
            out.push(RealMeasurement::failed("shape_db", "Kick shape", "<-60 dB", false, msg.clone()));
            out.push(RealMeasurement::failed("cue_attack_db", "Cue attack", "<-60 dB", false, msg));
        }
    }

    match catch(|| measure_pitch_speed_noise(make)) {
        Ok(rows) => out.extend(rows),
        Err(msg) => {
            out.push(RealMeasurement::failed("pitch_cents", "Pitch", "<=1 cent", false, msg.clone()));
            out.push(RealMeasurement::failed("speed_pct", "Speed", "<=0.001%", false, msg.clone()));
            out.push(RealMeasurement::failed("noise_db", "Noise", "<-90 dB", false, msg));
        }
    }

    out.push(match catch(|| measure_press_to_sound(make)) {
        Ok(m) => m,
        Err(msg) => RealMeasurement::failed("press_max_ms", "Press to sound", "2.0 +/-0.1ms", false, msg),
    });

    if !skip_time {
        match catch(|| measure_slowest_block(make)) {
            Ok(rows) => out.extend(rows),
            Err(msg) => {
                out.push(RealMeasurement::failed("slow_pct", "Slowest block", "<10%", true, msg.clone()));
                out.push(RealMeasurement::failed("silence_ratio", "Silence vs music", "<=music", true, msg));
            }
        }
    }

    out.push(match catch(|| measure_memory(make)) {
        Ok(m) => m,
        Err(msg) => RealMeasurement::failed("memory_mb", "Memory", "<20 MB", false, msg),
    });

    out
}

/// Measures opening a file with `deck_decode::open`: time to first playable chunk and time for the whole file.
pub fn measure_open_file(path: &Path) -> Vec<RealMeasurement> {
    let result = catch(|| {
        let start = Instant::now();
        let decoding = match deck_decode::open(path) {
            Ok(d) => d,
            Err(problem) => {
                return vec![
                    RealMeasurement::failed("open_ready_s", "Open to play", "<0.24 s", true, problem.to_string()),
                    RealMeasurement::failed("open_full_s", "Open full file", "info", true, problem.to_string()),
                ];
            }
        };
        let ready_s = start.elapsed().as_secs_f64();
        let (track, outcome) = decoding.wait();
        let full_s = start.elapsed().as_secs_f64();

        let dur_s = track.len().unwrap_or(0) as f64 / f64::from(track.rate());
        let mut detail = format!("{} {:.1}s", rate_label(track.rate()), dur_s);
        if outcome.damaged > 0 {
            detail.push_str(&format!(" dmg:{}", outcome.damaged));
        }
        if outcome.cut {
            detail.push_str(" cut");
        }

        vec![
            RealMeasurement {
                key: "open_ready_s",
                name: "Open to play",
                target: "<0.24 s",
                value: Some(ready_s),
                display: format!("{ready_s:.3} s"),
                ok: ready_s < OPEN_READY_LIMIT_SECS,
                info: false,
                time_dependent: true,
                note: "--file".to_string(),
                baseline_values: Vec::new(),
            },
            RealMeasurement {
                key: "open_full_s",
                name: "Open full file",
                target: "info",
                value: Some(full_s),
                display: format!("{full_s:.3} s"),
                ok: true,
                info: true,
                time_dependent: true,
                note: detail,
                baseline_values: Vec::new(),
            },
        ]
    });

    match result {
        Ok(rows) => rows,
        Err(msg) => vec![
            RealMeasurement::failed("open_ready_s", "Open to play", "<0.24 s", true, msg.clone()),
            RealMeasurement::failed("open_full_s", "Open full file", "info", true, msg),
        ],
    }
}

/// One segment in the exactness/position script where the deck starts, plays steadily, stops, and rests.
struct PlaySpan {
    start_at: u64,
    start_pos: u64,
    stop_at: u64,
    paused_pos: u64,
    /// Whether this span starts via Cue preview (`State::Previewing`) and when `Play` hands it off.
    preview_until: Option<u64>,
}

struct ExactPlan {
    rate: u32,
    frames: Vec<Frame>,
    script: Script,
    spans: Vec<PlaySpan>,
}

/// Builds a multi-start script on `tracks::places` covering Play from 0, Play from two different mid-track positions,
/// Cue stop-and-return, Cue preview from the middle, and Play handoff during a Cue hold.
fn build_exact_plan(rate: u32) -> ExactPlan {
    let s = frames_in(START_MS, rate);
    let f = frames_in(STOP_MS, rate);
    let frames = tracks::places(0, rate as usize * 4);
    let track = Track::from_frames(rate, &frames);

    // Span 0: Play from 0, pause so position lands at mid-track m1 = 20_000.
    let t1 = 200;
    let m1 = 20_000;
    let heard1 = t1 + s + m1;
    let stop1 = heard1 + 256;
    let cue_set1 = stop1 + f + 400;

    // Span 1: Play from middle #1 (m1 = 20_000), pause so position lands at m2 = 45_123.
    let t2 = cue_set1 + 300;
    let m2 = 45_123;
    let heard2 = t2 + s + (m2 - m1);
    let stop2 = heard2 + 300;

    // Span 2: Play from middle #2 (m2 = 45_123), stop with CueDown while playing (returns to cue = m1).
    let t3 = stop2 + f + 400;
    let stop3 = t3 + s + 15_000;

    // Span 3: CueDown preview from cue (m1 = 20_000), hand off to Play while held, release CueUp, then pause.
    let t4 = stop3 + f + 400;
    let handoff = t4 + s + 5_000;
    let cue_up4 = handoff + 1_000;
    let stop4 = t4 + s + 12_000;
    let heard4 = stop4 - 200;
    let paused4 = m1 + (heard4 - (t4 + s));

    let total = stop4 + f + 400;
    let script = Script::new(total)
        .press(0, Press::Load(loaded_track(track)))
        .press(t1, Press::Play)
        .press_heard(stop1, heard1, Press::Play)
        .press(cue_set1, Press::CueDown)
        .press(cue_set1 + 10, Press::CueUp)
        .press(t2, Press::Play)
        .press_heard(stop2, heard2, Press::Play)
        .press(t3, Press::Play)
        .press(stop3, Press::CueDown)
        .press(stop3 + 20, Press::CueUp)
        .press(t4, Press::CueDown)
        .press(handoff, Press::Play)
        .press(cue_up4, Press::CueUp)
        .press_heard(stop4, heard4, Press::Play);

    let spans = vec![
        PlaySpan { start_at: t1, start_pos: 0, stop_at: stop1, paused_pos: m1, preview_until: None },
        PlaySpan { start_at: t2, start_pos: m1, stop_at: stop2, paused_pos: m2, preview_until: None },
        PlaySpan { start_at: t3, start_pos: m2, stop_at: stop3, paused_pos: m1, preview_until: None },
        PlaySpan { start_at: t4, start_pos: m1, stop_at: stop4, paused_pos: paused4, preview_until: Some(handoff) },
    ];

    ExactPlan { rate, frames, script, spans }
}

fn frame_at(track: &[Frame], idx: i64) -> Frame {
    if idx < 0 || idx as usize >= track.len() { SILENCE } else { track[idx as usize] }
}

fn near_frame(got: Frame, expected: Frame, tol: f32) -> bool {
    got[0].is_finite()
        && got[1].is_finite()
        && (got[0] - expected[0]).abs() <= tol
        && (got[1] - expected[1]).abs() <= tol
}

/// Measure 1 (which number is read): every steady frame from `at + S` on is bit-for-bit exact, every rise/fall frame
/// follows `core::rise`, every silent frame is exact 0, and block sizes agree bit for bit.
fn measure_exact(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let plan = build_exact_plan(RATE);
    let s = frames_in(START_MS, plan.rate);
    let f = frames_in(STOP_MS, plan.rate);
    let rise_s = rise(s as usize);
    let rise_f = rise(f as usize);

    let mut d_same = make(plan.rate);
    let rec_same = run(d_same.as_mut(), &plan.script, &Blocks::Same(BLOCK));

    let mut d_var = make(plan.rate);
    let rec_var = run(d_var.as_mut(), &plan.script, &Blocks::Cycle(vec![1, 64, 127, 256, 512]));

    let mut wrong_steady = 0_u64;
    let mut wrong_fade = 0_u64;
    let mut wrong_silence = 0_u64;
    let mut block_diffs = 0_u64;

    for (a, b) in rec_same.sound.iter().zip(&rec_var.sound) {
        if a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits() {
            block_diffs += 1;
        }
    }

    let check_recording = |sound: &[Frame], steady: &mut u64, fade: &mut u64, silent: &mut u64| {
        let mut cursor = 0_u64;
        for span in &plan.spans {
            for out_idx in cursor..span.start_at {
                if sound[out_idx as usize] != SILENCE {
                    *silent += 1;
                }
            }
            for k in 0..s {
                let track_idx = span.start_pos as i64 - (s - k) as i64;
                let src = frame_at(&plan.frames, track_idx);
                let g = rise_s[k as usize];
                let expected = [src[0] * g, src[1] * g];
                if !near_frame(sound[(span.start_at + k) as usize], expected, FADE_TOL) {
                    *fade += 1;
                }
            }
            let steady_from = span.start_at + s;
            for out_idx in steady_from..span.stop_at {
                let track_idx = (span.start_pos + (out_idx - steady_from)) as usize;
                let expected = plan.frames[track_idx];
                let got = sound[out_idx as usize];
                if got[0].to_bits() != expected[0].to_bits() || got[1].to_bits() != expected[1].to_bits() {
                    *steady += 1;
                }
            }
            let stop_track_pos = (span.start_pos + (span.stop_at - steady_from)) as i64;
            for k in 0..f {
                let src = frame_at(&plan.frames, stop_track_pos + k as i64);
                let g = 1.0 - rise_f[k as usize];
                let expected = [src[0] * g, src[1] * g];
                if !near_frame(sound[(span.stop_at + k) as usize], expected, FADE_TOL) {
                    *fade += 1;
                }
            }
            cursor = span.stop_at + f;
        }
        for out_idx in cursor..sound.len() as u64 {
            if sound[out_idx as usize] != SILENCE {
                *silent += 1;
            }
        }
    };

    check_recording(&rec_same.sound, &mut wrong_steady, &mut wrong_fade, &mut wrong_silence);

    let total_wrong = wrong_steady + wrong_fade + wrong_silence + block_diffs;
    let note = if total_wrong == 0 {
        "4 starts + fades + blocks".to_string()
    } else if block_diffs > 0 {
        format!("block diff:{block_diffs} wrong:{wrong_steady}")
    } else if wrong_fade > 0 {
        format!("fade:{wrong_fade} steady:{wrong_steady}")
    } else if wrong_silence > 0 {
        format!("sil:{wrong_silence} steady:{wrong_steady}")
    } else {
        format!("{wrong_steady} steady frames wrong")
    };

    RealMeasurement {
        key: "exact_wrong",
        name: "Exact frames",
        target: "0 wrong",
        value: Some(total_wrong as f64),
        display: format!("{total_wrong}"),
        ok: total_wrong == 0,
        info: false,
        time_dependent: false,
        note,
        baseline_values: vec![("exact_wrong", total_wrong as f64)],
    }
}

/// Checks `status.frame`, `status.state` and `status.position` at every block against the bench's own frame count
/// and the sound decoded from `rec.sound`, including during every 2 ms start rise (rule 11).
fn measure_position(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let plan = build_exact_plan(RATE);
    let s = frames_in(START_MS, plan.rate);
    let mut deck = make(plan.rate);
    // Block sizes all below `S` (88 frames at 44.1 kHz) ensure every start's 2 ms rise has a block boundary inside it.
    let rec = run(deck.as_mut(), &plan.script, &Blocks::Cycle(vec![29, 43, 61, 83]));

    let mut made = 0_u64;
    let mut clock_err = 0_u64;
    let mut max_err = 0.0_f64;
    let mut bad_state = false;
    let mut rise_checked = 0_usize;
    let mut steady_checked = 0_usize;

    for block in &rec.blocks {
        made += block.frames as u64;
        clock_err = clock_err.max(made.abs_diff(block.status.frame));
        if !block.status.position.is_finite() {
            max_err = f64::INFINITY;
            continue;
        }
        let now = made;
        if now >= plan.script.frames {
            continue;
        }

        // Right after rendering `[..now)`, every press with `at < now` has taken effect, while `at >= now` has not yet
        // been handed over to the deck by `run::run`.
        let active = plan.spans.iter().find(|sp| now > sp.start_at && now <= sp.stop_at);
        if let Some(span) = active {
            let expected_state = match span.preview_until {
                Some(until) if now <= until => State::Previewing,
                _ => State::Playing,
            };
            if block.status.state != expected_state {
                bad_state = true;
                max_err = f64::INFINITY;
                continue;
            }
            if now < span.start_at + s {
                // Rule 11: during the 2 ms of a start, the reported position is the starting point.
                rise_checked += 1;
                max_err = max_err.max((block.status.position - span.start_pos as f64).abs());
            } else if now < span.stop_at {
                steady_checked += 1;
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => {
                        max_err = max_err.max((block.status.position - heard as f64).abs());
                    }
                    None => {
                        max_err = f64::INFINITY;
                    }
                }
            } else {
                // `now == span.stop_at`: the stop press hasn't been delivered yet, so `rec.sound[now]` will be faded;
                // derive the expected next track frame from the immediately preceding steady frame `now - 1`.
                steady_checked += 1;
                match tracks::place(rec.sound[(now - 1) as usize]) {
                    Some(prev) => {
                        max_err = max_err.max((block.status.position - (prev + 1) as f64).abs());
                    }
                    None => {
                        max_err = f64::INFINITY;
                    }
                }
            }
        } else {
            let paused_pos = plan.spans.iter().rev().find(|sp| now > sp.stop_at).map_or(0_u64, |sp| sp.paused_pos);
            if block.status.state != State::Paused {
                bad_state = true;
                max_err = f64::INFINITY;
                continue;
            }
            max_err = max_err.max((block.status.position - paused_pos as f64).abs());
        }
    }

    if clock_err > 0 {
        max_err = max_err.max(clock_err as f64);
    }
    if rise_checked == 0 || steady_checked == 0 {
        max_err = f64::INFINITY;
    }

    let ok = clock_err == 0 && !bad_state && max_err.is_finite() && max_err < POSITION_LIMIT_FRAMES;
    let display = if max_err.is_finite() { format!("{max_err:.2} fr") } else { "FAILED".to_string() };
    let note = if clock_err > 0 {
        format!("clock off by {clock_err} fr")
    } else if bad_state {
        "wrong deck state".to_string()
    } else {
        format!("{steady_checked} play + {rise_checked} rise blks")
    };

    RealMeasurement {
        key: "pos_frames",
        name: "Position",
        target: "<1 frame",
        value: max_err.is_finite().then_some(max_err),
        display,
        ok,
        info: false,
        time_dependent: false,
        note,
        baseline_values: if max_err.is_finite() { vec![("pos_frames", max_err)] } else { Vec::new() },
    }
}

/// 2. Clicks: Play, Pause, Cue, holds, taps, stop-in-start, start-in-fall, 20 Cue/s, at 44.1, 48 and 96 kHz.
fn measure_clicks(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_db = f64::NEG_INFINITY;
    let mut worst_where = String::new();

    for rate in CARD_RATES {
        let r = u64::from(rate);
        let ms = |t: f64| frames_in(t, rate);
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);

        // Soft 100 ms start removes the file edge at frame 0 (rule 8); everything after 100 ms is full-volume low_notes.
        let mut low_a = tracks::low_notes(rate, rate as usize * 4);
        soft_start(&mut low_a, (rate / 10) as usize);
        let track_a = Track::from_frames(rate, &low_a);

        // Second track starts at a different phase by taking a slice from 0.25 s onward with its own soft start.
        let mut low_b = tracks::low_notes(rate, rate as usize * 3);
        low_b.rotate_left(rate as usize / 4);
        soft_start(&mut low_b, (rate / 10) as usize);
        let track_b = Track::from_frames(rate, &low_b);

        let scenarios: [(&str, Script); 5] = [
            ("play/pause", click_script_play_pause(rate, &track_a, s, f, ms)),
            ("cue hold/tap", click_script_cue_hold_tap(rate, &track_a, s, f, ms)),
            ("stop in start", click_script_stop_in_start(rate, &track_a, s, f, ms)),
            ("start in fall", click_script_start_in_fall(rate, &track_a, &track_b, s, f, ms)),
            ("20 cue/s", click_script_20_cue(rate, &track_a, s, f, ms)),
        ];

        for (label, script) in scenarios {
            let mut deck = make(rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, rate);
            let is_worse = c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db);
            if is_worse || worst_where.is_empty() {
                worst_db = c.db;
                let at_s = c.frame as f64 / r as f64;
                worst_where = format!("{} {label} @ {at_s:.2}s", rate_label(rate));
            }
        }
    }

    let ok = !worst_db.is_nan() && worst_db < CLICK_LIMIT_DB;
    RealMeasurement {
        key: "click_db",
        name: "Clicks",
        target: "<-80 dB",
        value: (!worst_db.is_nan()).then_some(worst_db),
        display: format_db(worst_db),
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !worst_db.is_nan() { vec![("click_db", worst_db)] } else { Vec::new() },
    }
}

fn click_script_play_pause(rate: u32, track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track.clone())));
    let mut t = ms(20.0);
    script = script.press(t, Press::Play);
    // Pause and resume at 6 non-harmonic places well past the 100 ms soft start.
    let play_runs_ms = [273.0, 268.0, 376.0, 472.0, 422.0, 536.0];
    let pause_gaps_ms = [37.0, 53.0, 29.0, 61.0, 43.0, 60.0];
    for (&play_ms, &gap_ms) in play_runs_ms.iter().zip(&pause_gaps_ms) {
        let stop_at = t + s + ms(play_ms);
        let heard = stop_at.saturating_sub(ms(5.0));
        script = script.press_heard(stop_at, heard, Press::Play);
        t = stop_at + f + ms(gap_ms);
        script = script.press(t, Press::Play);
    }
    let end = t + s + ms(120.0);
    let _ = rate;
    script.frames = end;
    script
}

fn click_script_cue_hold_tap(rate: u32, track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
    let _ = rate;
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track.clone())));
    // Move into full-volume audio (0.371 s), pause, set cue there.
    let t0 = ms(20.0);
    let pause1 = t0 + s + ms(371.0);
    let cue_set1 = pause1 + f + ms(25.0);
    script = script
        .press(t0, Press::Play)
        .press_heard(pause1, pause1 - ms(4.0), Press::Play)
        .press(cue_set1, Press::CueDown)
        .press(cue_set1 + ms(5.0), Press::CueUp);

    let mut t = cue_set1 + ms(30.0);
    for (hold_ms, gap_ms) in [(5.0, 25.0), (12.0, 30.0), (40.0, 25.0), (120.0, 30.0)] {
        script = script.press(t, Press::CueDown).press(t + ms(hold_ms), Press::CueUp);
        t += ms(hold_ms) + f + ms(gap_ms);
    }
    // Cue hold -> Play handoff -> CueUp -> CueDown stop while playing.
    script = script
        .press(t, Press::CueDown)
        .press(t + ms(40.0), Press::Play)
        .press(t + ms(60.0), Press::CueUp)
        .press(t + ms(150.0), Press::CueDown)
        .press(t + ms(160.0), Press::CueUp);
    t += ms(150.0) + f + ms(30.0);

    // Move to a second cue point at +442 ms and repeat taps/holds there.
    let pause2 = t + s + ms(442.0);
    let cue_set2 = pause2 + f + ms(25.0);
    script = script
        .press(t, Press::Play)
        .press_heard(pause2, pause2 - ms(4.0), Press::Play)
        .press(cue_set2, Press::CueDown)
        .press(cue_set2 + ms(5.0), Press::CueUp);
    t = cue_set2 + ms(30.0);
    for (hold_ms, gap_ms) in [(7.0, 25.0), (55.0, 25.0)] {
        script = script.press(t, Press::CueDown).press(t + ms(hold_ms), Press::CueUp);
        t += ms(hold_ms) + f + ms(gap_ms);
    }
    script.frames = t + ms(60.0);
    script
}

fn click_script_stop_in_start(rate: u32, track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
    let _ = rate;
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track.clone())));
    let t0 = ms(20.0);
    let pause1 = t0 + s + ms(419.0);
    let cue_set = pause1 + f + ms(25.0);
    script = script
        .press(t0, Press::Play)
        .press_heard(pause1, pause1 - ms(4.0), Press::Play)
        .press(cue_set, Press::CueDown)
        .press(cue_set + ms(5.0), Press::CueUp);

    let mut t = cue_set + ms(30.0);
    // Stop during the 2 ms rise at several offsets via Play->Play, Play->CueDown, CueDown->CueUp, and same-frame.
    for offset_ms in [0.0, 0.2, 0.5, 1.0, 1.5, 1.9] {
        let stop = t + ms(offset_ms);
        script = script.press(t, Press::Play).press(stop, Press::Play);
        t = stop + f + ms(25.0);
    }
    for offset_ms in [0.3, 1.1, 1.8] {
        let stop = t + ms(offset_ms);
        script = script.press(t, Press::CueDown).press(stop, Press::CueUp);
        t = stop + f + ms(25.0);
    }
    for offset_ms in [0.6, 1.4] {
        let stop = t + ms(offset_ms);
        script = script.press(t, Press::Play).press(stop, Press::CueDown).press(stop + ms(5.0), Press::CueUp);
        t = stop + f + ms(25.0);
    }
    script.frames = t + ms(60.0);
    script
}

fn click_script_start_in_fall(
    rate: u32,
    track_a: &Arc<Track>,
    track_b: &Arc<Track>,
    s: u64,
    f: u64,
    ms: impl Fn(f64) -> u64,
) -> Script {
    let _ = rate;
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track_a.clone())));
    let t0 = ms(20.0);
    let pause1 = t0 + s + ms(617.0);
    let cue_set = pause1 + f + ms(25.0);
    script = script
        .press(t0, Press::Play)
        .press_heard(pause1, pause1 - ms(4.0), Press::Play)
        .press(cue_set, Press::CueDown)
        .press(cue_set + ms(5.0), Press::CueUp);

    let mut t = cue_set + ms(30.0);
    // Start a new Play during the 10 ms fall of a Pause at 0.5, 2, 5 and 8 ms into the fall.
    script = script.press(t, Press::Play);
    for gap_ms in [0.5, 2.0, 5.0, 8.0] {
        let stop = t + s + ms(35.0);
        script = script.press_heard(stop, stop - ms(2.0), Press::Play);
        t = stop + ms(gap_ms);
        script = script.press(t, Press::Play);
    }
    // Start a CueDown during the fall of a CueUp.
    let cue_stop = t + s + ms(40.0);
    script = script.press(cue_stop, Press::CueDown).press(cue_stop + ms(2.0), Press::CueUp);
    t = cue_stop + ms(4.0);
    for gap_ms in [1.0, 3.5, 7.0] {
        let up = t + ms(30.0);
        script = script.press(t, Press::CueDown).press(up, Press::CueUp);
        t = up + ms(gap_ms);
    }
    // Load another track while playing, then start it during the old track's 10 ms fall.
    let play_before_load = t + f + ms(20.0);
    let load_at = play_before_load + s + ms(45.0);
    let start_b = load_at + ms(3.0);
    script = script
        .press(play_before_load, Press::Play)
        .press(load_at, Press::Load(loaded_track(track_b.clone())))
        .press(start_b, Press::Play);
    script.frames = start_b + s + ms(160.0);
    script
}

fn click_script_20_cue(rate: u32, track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
    let _ = rate;
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track.clone())));
    let t0 = ms(20.0);
    let pause1 = t0 + s + ms(523.0);
    let cue_set = pause1 + f + ms(25.0);
    script = script
        .press(t0, Press::Play)
        .press_heard(pause1, pause1 - ms(4.0), Press::Play)
        .press(cue_set, Press::CueDown)
        .press(cue_set + ms(5.0), Press::CueUp);

    let mut t = cue_set + ms(30.0);
    // 20 Cue presses in 1 second: 45 ms hold / 5 ms gap so every new start overlaps the previous 10 ms fall.
    for _ in 0..20 {
        script = script.press(t, Press::CueDown).press(t + ms(45.0), Press::CueUp);
        t += ms(50.0);
    }
    t += f + ms(30.0);
    // 20 short 1 ms Cue taps in 1 second: every release happens inside the 2 ms rise.
    for _ in 0..20 {
        script = script.press(t, Press::CueDown).press(t + ms(1.0), Press::CueUp);
        t += ms(50.0);
    }
    script.frames = t + f + ms(60.0);
    script
}

/// Residual energy dB of `got` against `expected`, computed independently per channel (worst side).
fn stereo_residual_db(got: &[Frame], expected: &[Frame]) -> f64 {
    let mut worst = f64::NEG_INFINITY;
    for ch in 0..2 {
        let mut sig_e = 0.0_f64;
        let mut err_e = 0.0_f64;
        for (g, e) in got.iter().zip(expected) {
            if !g[ch].is_finite() {
                return f64::INFINITY;
            }
            let gf = f64::from(g[ch]);
            let ef = f64::from(e[ch]);
            let diff = gf - ef;
            sig_e += ef * ef;
            err_e += diff * diff;
        }
        let db = if err_e <= 0.0 {
            f64::NEG_INFINITY
        } else if sig_e <= 0.0 {
            f64::INFINITY
        } else {
            10.0 * (err_e / sig_e).log10()
        };
        worst = worst.max(db);
    }
    worst
}

/// 3. Beat: kicks after multiple starts, plus a kick sitting exactly on the cue point that must keep its attack.
fn measure_beat(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut worst_beat_ms = 0.0_f64;
    let mut worst_level_db = 0.0_f64;
    let mut worst_shape_db = f64::NEG_INFINITY;
    let mut worst_attack_db = f64::NEG_INFINITY;
    let mut missed = false;
    let mut beat_note = String::new();
    let mut attack_note = String::new();

    for rate in [44_100_u32, 48_000] {
        let r = u64::from(rate);
        let r_f = f64::from(rate);
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);
        let ms = |t: f64| frames_in(t, rate);

        // Part A: 6 kicks across 3 starts (Play from 0, Play from middle, Cue preview from middle).
        let kick_at: Vec<f64> = (1..=6).map(|i| i as f64 * 0.5 * r_f).collect();
        let kick_frames = tracks::kicks(rate, (r * 4) as usize, &kick_at);
        let kick_track = Track::from_frames(rate, &kick_frames);

        let t1 = 1_000_u64;
        let pause1_pos = ms(1350.0);
        let heard1 = t1 + s + pause1_pos;
        let stop1 = heard1 + 256;

        let t2 = stop1 + f + ms(100.0);
        let pause2_pos = ms(2350.0);
        let heard2 = t2 + s + (pause2_pos - pause1_pos);
        let stop2 = heard2 + 256;
        let cue_set = stop2 + f + ms(50.0);

        let t3 = cue_set + ms(50.0);
        let end_a = t3 + s + ms(1000.0);

        let script_a = Script::new(end_a)
            .press(0, Press::Load(loaded_track(kick_track)))
            .press(t1, Press::Play)
            .press_heard(stop1, heard1, Press::Play)
            .press(t2, Press::Play)
            .press_heard(stop2, heard2, Press::Play)
            .press(cue_set, Press::CueDown)
            .press(cue_set + 10, Press::CueUp)
            .press(t3, Press::CueDown);

        let mut deck_a = make(rate);
        let rec_a = run(deck_a.as_mut(), &script_a, &Blocks::Same(BLOCK));
        let expected_a = [
            (t1 + s) as f64 + kick_at[0],
            (t1 + s) as f64 + kick_at[1],
            (t2 + s) as f64 + (kick_at[2] - pause1_pos as f64),
            (t2 + s) as f64 + (kick_at[3] - pause1_pos as f64),
            (t3 + s) as f64 + (kick_at[4] - pause2_pos as f64),
            (t3 + s) as f64 + (kick_at[5] - pause2_pos as f64),
        ];

        let found_a = measure::kicks(&rec_a.sound, rate, 1.0);
        if found_a.len() != expected_a.len() {
            missed = true;
            beat_note = format!("{} found {}/{} kicks", rate_label(rate), found_a.len(), expected_a.len());
        } else {
            for (k, &exp) in found_a.iter().zip(&expected_a) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / r_f * 1000.0;
                if err_ms >= worst_beat_ms {
                    worst_beat_ms = err_ms;
                    beat_note = format!("{} after start", rate_label(rate));
                }
                worst_level_db = worst_level_db.max(k.db.abs());
                worst_shape_db = worst_shape_db.max(k.rest);
            }
        }

        // Part B: Kick sitting directly on the cue point (track frame = 1.0 s), started 3 times.
        let cue_pos = r;
        let cue_kicks = tracks::kicks(rate, (r * 3) as usize, &[cue_pos as f64, (cue_pos + r / 2) as f64]);
        let cue_track = Track::from_frames(rate, &cue_kicks);

        let b0 = 200_u64;
        let b_heard = b0 + s + cue_pos;
        let b_stop = b_heard + 256;
        let b_set = b_stop + f + ms(300.0);

        let c1 = b_set + ms(50.0);
        let c1_up = c1 + s + ms(350.0);

        let c2 = c1_up + f + ms(100.0);
        let c2_cue = c2 + s + ms(850.0);

        let c3 = c2_cue + f + ms(100.0);
        let c3_up = c3 + s + ms(350.0);
        let end_b = c3_up + f + ms(50.0);

        let script_b = Script::new(end_b)
            .press(0, Press::Load(loaded_track(cue_track)))
            .press(b0, Press::Play)
            .press_heard(b_stop, b_heard, Press::Play)
            .press(b_set, Press::CueDown)
            .press(b_set + 10, Press::CueUp)
            .press(c1, Press::CueDown)
            .press(c1_up, Press::CueUp)
            .press(c2, Press::Play)
            .press(c2_cue, Press::CueDown)
            .press(c2_cue + 10, Press::CueUp)
            .press(c3, Press::CueDown)
            .press(c3_up, Press::CueUp);

        let mut deck_b = make(rate);
        let rec_b = run(deck_b.as_mut(), &script_b, &Blocks::Same(BLOCK));

        let kick_len = ms(200.0) as usize;
        let attack_len = ms(5.0) as usize;
        let file_kick = &cue_kicks[cue_pos as usize..cue_pos as usize + kick_len];

        for (idx, &start_at) in [c1, c2, c3].iter().enumerate() {
            let from = (start_at + s) as usize;
            let got_kick = &rec_b.sound[from..from + kick_len];
            let full_db = stereo_residual_db(got_kick, file_kick);
            let atk_db = stereo_residual_db(&got_kick[..attack_len], &file_kick[..attack_len]);
            let db = full_db.max(atk_db);
            if db >= worst_attack_db || attack_note.is_empty() {
                worst_attack_db = db;
                attack_note = if db.is_infinite() && db.is_sign_negative() {
                    "exact match".to_string()
                } else {
                    format!("{} cue start #{}", rate_label(rate), idx + 1)
                };
            }

            // Also verify onset, level and residual on the kick right at the cue point.
            let slice_from = start_at.saturating_sub(ms(20.0)) as usize;
            let slice_to = (start_at + s + ms(300.0)) as usize;
            let found_c = measure::kicks(&rec_b.sound[slice_from..slice_to], rate, 1.0);
            let exp_local = (start_at + s - slice_from as u64) as f64;
            if found_c.len() != 1 {
                missed = true;
                beat_note = format!("{} cue start #{} missed", rate_label(rate), idx + 1);
            } else {
                let k = found_c[0];
                let err_ms = ((k.at - exp_local).abs() + k.apart / 2.0) / r_f * 1000.0;
                if err_ms >= worst_beat_ms {
                    worst_beat_ms = err_ms;
                    beat_note = format!("{} on cue", rate_label(rate));
                }
                worst_level_db = worst_level_db.max(k.db.abs());
                worst_shape_db = worst_shape_db.max(k.rest);
            }
        }
    }

    let beat_ok = !missed && worst_beat_ms.is_finite() && worst_beat_ms <= BEAT_LIMIT_MS;
    let level_ok = !missed && worst_level_db.is_finite() && worst_level_db <= LEVEL_LIMIT_DB;
    let shape_ok = !missed && !worst_shape_db.is_nan() && worst_shape_db < SHAPE_LIMIT_DB;
    let attack_ok = !worst_attack_db.is_nan() && worst_attack_db < SHAPE_LIMIT_DB;

    vec![
        RealMeasurement {
            key: "beat_ms",
            name: "Beat timing",
            target: "<=0.1 ms",
            value: (!missed && worst_beat_ms.is_finite()).then_some(worst_beat_ms),
            display: if missed { "missed".to_string() } else { format!("{worst_beat_ms:.3} ms") },
            ok: beat_ok,
            info: false,
            time_dependent: false,
            note: beat_note,
            baseline_values: if !missed && worst_beat_ms.is_finite() {
                vec![("beat_ms", worst_beat_ms)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "level_db",
            name: "Kick level",
            target: "<=0.1 dB",
            value: (!missed && worst_level_db.is_finite()).then_some(worst_level_db),
            display: if missed {
                "missed".to_string()
            } else if worst_level_db.is_infinite() {
                "inf dB".to_string()
            } else {
                format!("{worst_level_db:.3} dB")
            },
            ok: level_ok,
            info: false,
            time_dependent: false,
            note: "both sides".to_string(),
            baseline_values: if !missed && worst_level_db.is_finite() {
                vec![("level_db", worst_level_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "shape_db",
            name: "Kick shape",
            target: "<-60 dB",
            value: (!missed && !worst_shape_db.is_nan()).then_some(worst_shape_db),
            display: if missed { "missed".to_string() } else { format_db(worst_shape_db) },
            ok: shape_ok,
            info: false,
            time_dependent: false,
            note: "after start & cue".to_string(),
            baseline_values: if !missed && !worst_shape_db.is_nan() {
                vec![("shape_db", worst_shape_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "cue_attack_db",
            name: "Cue attack",
            target: "<-60 dB",
            value: (!worst_attack_db.is_nan()).then_some(worst_attack_db),
            display: format_db(worst_attack_db),
            ok: attack_ok,
            info: false,
            time_dependent: false,
            note: attack_note,
            baseline_values: if !worst_attack_db.is_nan() {
                vec![("cue_attack_db", worst_attack_db)]
            } else {
                Vec::new()
            },
        },
    ]
}

/// Checks stereo level balance and 90-degree quadrature of `tracks::note` (`L = A sin`, `R = -A cos`),
/// so channel drops, mono mixes, and L/R swaps cannot slip past pure-tone noise fitting.
fn stereo_tone_integrity_ok(slice: &[Frame], expected_peak: f64) -> bool {
    if slice.len() < 16 {
        return false;
    }
    let mut sum_ll = 0.0_f64;
    let mut sum_rr = 0.0_f64;
    let mut sum_lr = 0.0_f64;
    let mut cross = 0.0_f64;
    for i in 0..slice.len() {
        let [l, r] = slice[i];
        if !l.is_finite() || !r.is_finite() {
            return false;
        }
        let lf = f64::from(l);
        let rf = f64::from(r);
        sum_ll += lf * lf;
        sum_rr += rf * rf;
        sum_lr += lf * rf;
        if i > 0 && i + 1 < slice.len() {
            let dr = f64::from(slice[i + 1][1]) - f64::from(slice[i - 1][1]);
            cross += lf * dr;
        }
    }
    let n = slice.len() as f64;
    let rms_l = (sum_ll / n).sqrt();
    let rms_r = (sum_rr / n).sqrt();
    let expected_rms = expected_peak / std::f64::consts::SQRT_2;
    if rms_l <= 0.0 || rms_r <= 0.0 {
        return false;
    }
    let db_l = (20.0 * (rms_l / expected_rms).log10()).abs();
    let db_r = (20.0 * (rms_r / expected_rms).log10()).abs();
    if db_l > 0.5 || db_r > 0.5 {
        return false;
    }
    let corr = sum_lr / (sum_ll * sum_rr).sqrt();
    corr.abs() < 0.05 && cross > 0.0
}

/// 4. Pitch, speed and noise across all 15 `(file_rate, card_rate)` pairs with 440 Hz and 5 kHz pure notes.
fn measure_pitch_speed_noise(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    const LEVEL: f64 = 0.9;
    let tones: [(f64, f64, &str); 2] = [(440.0, 1.0, "440Hz"), (5_000.0, 0.6, "5kHz")];

    let mut worst_pitch_cents = 0.0_f64;
    let mut worst_speed_pct = 0.0_f64;
    let mut worst_noise_db = f64::NEG_INFINITY;
    let mut pitch_missing = false;
    let mut noise_missing = false;
    let mut pitch_where = String::new();
    let mut speed_where = String::new();
    let mut noise_where = String::new();

    // Generate each file rate once and test it against every card rate.
    for file_rate in FILE_RATES {
        for (hz, steady_secs, hz_tag) in tones {
            let file_secs = steady_secs + 0.15;
            let note_frames = tracks::note(file_rate, (f64::from(file_rate) * file_secs).ceil() as usize, hz, LEVEL);
            let track = Track::from_frames(file_rate, &note_frames);

            for card_rate in CARD_RATES {
                let s = frames_in(START_MS, card_rate);
                let play_at = 100_u64;
                let settle = frames_in(50.0, card_rate);
                let steady_len = (f64::from(card_rate) * steady_secs).round() as u64;
                let total = play_at + s + settle + steady_len + frames_in(10.0, card_rate);

                let script =
                    Script::new(total).press(0, Press::Load(loaded_track(track.clone()))).press(play_at, Press::Play);
                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

                let from = (play_at + s + settle) as usize;
                let slice = &rec.sound[from..from + steady_len as usize];
                let pair = format!("{}->{} {hz_tag}", rate_label(file_rate), rate_label(card_rate));

                if !stereo_tone_integrity_ok(slice, LEVEL) {
                    noise_missing = false;
                    worst_noise_db = worst_noise_db.max(0.0);
                    noise_where = format!("{}->{} L/R bad", rate_label(file_rate), rate_label(card_rate));
                }

                // Evaluate left and right independently so one clean side can never hide a noisy or detuned side.
                let left_only: Vec<Frame> = slice.iter().map(|&[l, _]| [l, l]).collect();
                let right_only: Vec<Frame> = slice.iter().map(|&[_, r]| [r, r]).collect();

                for view in [slice, &left_only, &right_only] {
                    match measure::pitch(view, card_rate) {
                        Some(got_hz) => {
                            let c = measure::cents(got_hz, hz).abs();
                            let spd = ((got_hz - hz).abs() / hz) * 100.0;
                            if c >= worst_pitch_cents || pitch_where.is_empty() {
                                worst_pitch_cents = c;
                                pitch_where = pair.clone();
                            }
                            if spd >= worst_speed_pct || speed_where.is_empty() {
                                worst_speed_pct = spd;
                                speed_where = pair.clone();
                            }
                        }
                        None => {
                            pitch_missing = true;
                            pitch_where = format!("no tone {pair}");
                            speed_where = format!("no tone {pair}");
                        }
                    }

                    match measure::noise(view, card_rate) {
                        Some(db) => {
                            if db.is_nan()
                                || (!worst_noise_db.is_nan() && db >= worst_noise_db)
                                || noise_where.is_empty()
                            {
                                worst_noise_db = db;
                                noise_where = pair.clone();
                            }
                        }
                        None => {
                            noise_missing = true;
                            noise_where = format!("no tone {pair}");
                        }
                    }
                }
            }
        }
    }

    let pitch_ok = !pitch_missing && worst_pitch_cents.is_finite() && worst_pitch_cents <= PITCH_LIMIT_CENTS;
    let speed_ok = !pitch_missing && worst_speed_pct.is_finite() && worst_speed_pct <= SPEED_LIMIT_PCT;
    let noise_ok = !noise_missing && !worst_noise_db.is_nan() && worst_noise_db < NOISE_LIMIT_DB;

    vec![
        RealMeasurement {
            key: "pitch_cents",
            name: "Pitch",
            target: "<=1 cent",
            value: (!pitch_missing && worst_pitch_cents.is_finite()).then_some(worst_pitch_cents),
            display: if pitch_missing { "none".to_string() } else { format!("{worst_pitch_cents:.4} c") },
            ok: pitch_ok,
            info: false,
            time_dependent: false,
            note: pitch_where,
            baseline_values: if !pitch_missing && worst_pitch_cents.is_finite() {
                vec![("pitch_cents", worst_pitch_cents)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "speed_pct",
            name: "Speed",
            target: "<=0.001%",
            value: (!pitch_missing && worst_speed_pct.is_finite()).then_some(worst_speed_pct),
            display: if pitch_missing { "none".to_string() } else { format!("{worst_speed_pct:.5}%") },
            ok: speed_ok,
            info: false,
            time_dependent: false,
            note: speed_where,
            baseline_values: if !pitch_missing && worst_speed_pct.is_finite() {
                vec![("speed_pct", worst_speed_pct)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "noise_db",
            name: "Noise",
            target: "<-90 dB",
            value: (!noise_missing && !worst_noise_db.is_nan()).then_some(worst_noise_db),
            display: if noise_missing { "none".to_string() } else { format_db(worst_noise_db) },
            ok: noise_ok,
            info: false,
            time_dependent: false,
            note: noise_where,
            baseline_values: if !noise_missing && !worst_noise_db.is_nan() {
                vec![("noise_db", worst_noise_db)]
            } else {
                Vec::new()
            },
        },
    ]
}

/// 5. Press to sound: from `at` to the first frame at full strength, over many presses, block sizes and rates.
fn measure_press_to_sound(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let patterns = [
        Blocks::Same(1),
        Blocks::Same(64),
        Blocks::Same(127),
        Blocks::Same(256),
        Blocks::Same(512),
        Blocks::Cycle(vec![1, 64, 127, 256, 512, 37]),
    ];

    let mut min_ms = f64::INFINITY;
    let mut max_ms = f64::NEG_INFINITY;
    let mut missed = false;
    let mut wrong_frame = false;
    let mut block_diff = false;
    let mut checked = 0_usize;

    for rate in CARD_RATES {
        let r = u64::from(rate);
        let r_f = f64::from(rate);
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);

        let frames = tracks::places(0, (r * 2) as usize);
        let track = Track::from_frames(rate, &frames);

        // Place 6 starts at varied offsets relative to 64/127/256/512-frame block boundaries.
        let t1 = 103_u64;
        let m1 = 10_000_u64;
        let heard1 = t1 + s + m1;
        let stop1 = heard1 + 200;

        let t2 = ((stop1 + f + 500) / 512 + 1) * 512 + 511; // last frame of a 512-frame block
        let m2 = m1 + 6_000;
        let heard2 = t2 + s + 6_000;
        let stop2 = heard2 + 200;
        let cue_set = stop2 + f + 300;

        let t3 = ((cue_set + 300) / 512 + 1) * 512; // exact start of a 512-frame block
        let up3 = t3 + s + 2_000;

        let t4 = ((up3 + f + 300) / 256 + 1) * 256 + 127; // middle of a 256-frame block
        let up4 = t4 + s + 2_000;

        let t5 = ((up4 + f + 300) / 64 + 1) * 64 + 63; // end of a 64-frame block
        let cue_stop5 = t5 + s + 2_000;

        let t6 = ((cue_stop5 + f + 300) / 256 + 1) * 256 + 255; // end of a 256-frame block
        let total = t6 + s + 2_000;

        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track)))
            .press(t1, Press::Play)
            .press_heard(stop1, heard1, Press::Play)
            .press(t2, Press::Play)
            .press_heard(stop2, heard2, Press::Play)
            .press(cue_set, Press::CueDown)
            .press(cue_set + 10, Press::CueUp)
            .press(t3, Press::CueDown)
            .press(up3, Press::CueUp)
            .press(t4, Press::CueDown)
            .press(up4, Press::CueUp)
            .press(t5, Press::Play)
            .press(cue_stop5, Press::CueDown)
            .press(cue_stop5 + 10, Press::CueUp)
            .press(t6, Press::Play);

        let starts = [(t1, 0_u64), (t2, m1), (t3, m2), (t4, m2), (t5, m2), (t6, m2)];

        let mut ref_sound: Option<Vec<Frame>> = None;
        for blocks in &patterns {
            let mut deck = make(rate);
            let rec = run(deck.as_mut(), &script, blocks);
            if let Some(expected) = &ref_sound {
                if rec.sound != *expected {
                    block_diff = true;
                }
            } else {
                ref_sound = Some(rec.sound.clone());
            }

            let search_cap = (r / 20) as usize; // 50 ms window after `at`
            for &(at, start_pos) in &starts {
                checked += 1;
                let from = at as usize;
                let to = (from + search_cap).min(rec.sound.len());
                let found = rec.sound[from..to]
                    .iter()
                    .enumerate()
                    .find_map(|(off, &frame)| tracks::place(frame).map(|p| (off, p)));
                match found {
                    Some((off, place)) => {
                        if place != start_pos {
                            wrong_frame = true;
                        }
                        let delay_ms = off as f64 / r_f * 1000.0;
                        min_ms = min_ms.min(delay_ms);
                        max_ms = max_ms.max(delay_ms);
                    }
                    None => missed = true,
                }
            }
        }
    }

    let ok = !missed
        && !wrong_frame
        && !block_diff
        && checked > 0
        && (min_ms - START_MS).abs() <= PRESS_TARGET_TOL_MS
        && (max_ms - START_MS).abs() <= PRESS_TARGET_TOL_MS
        && (max_ms - min_ms) <= PRESS_SPREAD_LIMIT_MS;

    let display = if missed || checked == 0 { "missed".to_string() } else { format!("{min_ms:.2}..{max_ms:.2} ms") };
    let note = if block_diff {
        "differs by block size".to_string()
    } else if wrong_frame {
        "wrong start frame".to_string()
    } else {
        "+ card, 1 blk, 1 ms".to_string()
    };

    RealMeasurement {
        key: "press_max_ms",
        name: "Press to sound",
        target: "2.0 +/-0.1ms",
        value: (!missed && max_ms.is_finite()).then_some(max_ms),
        display,
        ok,
        info: false,
        time_dependent: false,
        note,
        baseline_values: if !missed && min_ms.is_finite() && max_ms.is_finite() {
            vec![("press_min_ms", min_ms), ("press_max_ms", max_ms)]
        } else {
            Vec::new()
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Music44,
    Music96,
    PausedSilence,
    Silence44,
    Silence96,
    Hard,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Section::Music44 => "steady 44.1k",
            Section::Music96 => "steady 96k",
            Section::PausedSilence => "paused silence",
            Section::Silence44 => "44.1k silence",
            Section::Silence96 => "96k silence",
            Section::Hard => "hard burst",
        }
    }
}

struct LabeledPress {
    stamped: Stamped,
    label: &'static str,
}

struct TimedScript {
    blocks: usize,
    presses: Vec<LabeledPress>,
    sections: Vec<Section>,
}

fn build_ten_minute_script() -> TimedScript {
    let rate = RATE;
    let r = u64::from(rate);
    let s = frames_in(START_MS, rate);
    let f = frames_in(STOP_MS, rate);
    let ms = |t: f64| frames_in(t, rate);

    // Repeating chunks keep track memory under 1 MB for the entire 10-minute benchmark.
    let low44_piece = tracks::low_notes(44_100, CHUNK * 2);
    let low96_piece = tracks::low_notes(96_000, CHUNK * 2);
    let sil_piece = vec![SILENCE; CHUNK];

    let track_44k = Track::repeating(44_100, &low44_piece, 900);
    let track_96k = Track::repeating(96_000, &low96_piece, 1900);
    let silence_44k = Track::repeating(44_100, &sil_piece, 900);
    let silence_96k = Track::repeating(96_000, &sil_piece, 1900);

    // 10 minutes at 44.1 kHz rounded up to full 256-frame blocks (103_360 blocks = 26_460_160 frames).
    let total_blocks = (10 * 60 * r).div_ceil(BLOCK as u64) as usize;
    let mut sections = vec![Section::Hard; total_blocks];
    let mut presses: Vec<LabeledPress> = Vec::new();

    let mut push = |at: u64, heard: u64, press: Press, label: &'static str| {
        presses.push(LabeledPress { stamped: Stamped { press, at, heard }, label });
    };
    let mut mark_range = |from_s: u64, to_s: u64, kind: Section| {
        // Leave 1 second of settle margin at each end of steady sections so transitions stay in `Hard`.
        let b0 = ((from_s + 1) * r / BLOCK as u64) as usize;
        let b1 = (to_s.saturating_sub(1) * r / BLOCK as u64).min(total_blocks as u64) as usize;
        if b0 < b1 {
            sections[b0..b1].fill(kind);
        }
    };

    // 0:00 - 1:30: steady 44.1 kHz music.
    push(0, 0, Press::Load(loaded_track(track_44k.clone())), "load 44.1k");
    push(100, 100, Press::Play, "play 44.1k");
    mark_range(0, 90, Section::Music44);

    // 1:30 - 2:30: paused silence after a 44.1 kHz fade-out.
    let p_pause1 = 90 * r;
    push(p_pause1, p_pause1 - 256, Press::Play, "pause 44.1k");
    mark_range(90, 150, Section::PausedSilence);

    // 2:30 - 3:15: playing a 44.1 kHz silent track.
    let t_s44 = 150 * r;
    push(t_s44, t_s44, Press::Load(loaded_track(silence_44k)), "load 44.1k sil");
    push(t_s44 + 64, t_s44 + 64, Press::Play, "play 44.1k sil");
    mark_range(150, 195, Section::Silence44);

    // 3:15 - 4:00: hard 44.1 kHz burst (20 Cue/s, 8 starts in 1 block, several loads).
    let mut t = 195 * r;
    push(t, t, Press::Load(loaded_track(track_44k.clone())), "load 44.1k");
    push(t + 64, t + 64, Press::Play, "play 44.1k");
    let pause_mid = t + 64 + s + ms(500.0);
    push(pause_mid, pause_mid - 200, Press::Play, "pause 44.1k");
    let cue_set = pause_mid + f + ms(20.0);
    push(cue_set, cue_set, Press::CueDown, "set cue 44.1k");
    push(cue_set + 10, cue_set + 10, Press::CueUp, "set cue 44.1k");
    t = cue_set + ms(30.0);
    for _ in 0..20 {
        push(t, t, Press::CueDown, "20 cue/s 44.1k");
        push(t + ms(42.0), t + ms(42.0), Press::CueUp, "20 cue/s 44.1k");
        t += ms(50.0);
    }
    // 8 overlapping starts in a single 256-frame block (rule 6).
    let burst44 = (t / BLOCK as u64 + 4) * BLOCK as u64;
    for i in 0..8_u64 {
        let a = burst44 + i * 28;
        push(a, a, Press::CueDown, "8 starts 44.1k");
        push(a + 14, a + 14, Press::CueUp, "8 starts 44.1k");
    }
    t = burst44 + BLOCK as u64 + f + ms(30.0);
    for _ in 0..4 {
        push(t, t, Press::Load(loaded_track(track_44k.clone())), "reload 44.1k");
        push(t + 16, t + 16, Press::Play, "play after load");
        t += ms(120.0);
    }

    // 4:00 - 6:00: steady 96 kHz file on 44.1 kHz card.
    let t_96 = 240 * r;
    push(t_96, t_96, Press::Load(loaded_track(track_96k.clone())), "load 96k");
    push(t_96 + 64, t_96 + 64, Press::Play, "play 96k");
    mark_range(240, 360, Section::Music96);

    // 6:00 - 6:45: hard 96 kHz burst (20 Cue/s, 8 starts in 1 block, several loads).
    t = 360 * r;
    push(t, t - 200, Press::Play, "pause 96k");
    let cue_set96 = t + f + ms(20.0);
    push(cue_set96, cue_set96, Press::CueDown, "set cue 96k");
    push(cue_set96 + 10, cue_set96 + 10, Press::CueUp, "set cue 96k");
    t = cue_set96 + ms(30.0);
    for _ in 0..20 {
        push(t, t, Press::CueDown, "20 cue/s 96k");
        push(t + ms(42.0), t + ms(42.0), Press::CueUp, "20 cue/s 96k");
        t += ms(50.0);
    }
    let burst96 = (t / BLOCK as u64 + 4) * BLOCK as u64;
    for i in 0..8_u64 {
        let a = burst96 + i * 28;
        push(a, a, Press::CueDown, "8 starts 96k");
        push(a + 14, a + 14, Press::CueUp, "8 starts 96k");
    }
    t = burst96 + BLOCK as u64 + f + ms(30.0);
    for i in 0..4 {
        let next = if i % 2 == 0 { track_44k.clone() } else { track_96k.clone() };
        let lbl = if i % 2 == 0 { "load 44.1k hot" } else { "load 96k hot" };
        push(t, t, Press::Load(loaded_track(next)), lbl);
        push(t + 16, t + 16, Press::Play, lbl);
        t += ms(120.0);
    }

    // 6:45 - 7:30: paused silence after 96 kHz playback.
    let p_pause96 = 405 * r;
    push(p_pause96, p_pause96 - 256, Press::Play, "pause 96k");
    mark_range(405, 450, Section::PausedSilence);

    // 7:30 - 8:15: playing a 96 kHz silent track.
    let t_s96 = 450 * r;
    push(t_s96, t_s96, Press::Load(loaded_track(silence_96k)), "load 96k sil");
    push(t_s96 + 64, t_s96 + 64, Press::Play, "play 96k sil");
    mark_range(450, 495, Section::Silence96);

    // 8:15 - 10:00: steady 44.1 kHz music to complete 10 minutes.
    let t_end_music = 495 * r;
    push(t_end_music, t_end_music, Press::Load(loaded_track(track_44k)), "load 44.1k");
    push(t_end_music + 64, t_end_music + 64, Press::Play, "play 44.1k");
    mark_range(495, 600, Section::Music44);

    TimedScript { blocks: total_blocks, presses, sections }
}

fn sole_owner(stamped: &Stamped) -> Stamped {
    let mut stamped = stamped.clone();
    if let Press::Load(loaded) = &mut stamped.press {
        loaded.track = loaded.track.another();
        loaded.beats = Arc::new((*loaded.beats).clone());
    }
    stamped
}

fn check_sole_owner(loaded: &Loaded) {
    assert_eq!(Arc::strong_count(&loaded.track), 1, "deck kept another reference to a returned track");
    assert_eq!(
        Arc::weak_count(&loaded.track) + Arc::weak_count(&loaded.beats),
        0,
        "deck kept a weak reference to a returned track or its beats"
    );
    assert_eq!(Arc::strong_count(&loaded.beats), 1, "deck kept another reference to returned beats");
}

fn percentile_us(values: &mut [u64], num: usize, den: usize) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    let idx = (values.len().saturating_sub(1) * num) / den;
    values[idx] as f64 / 1000.0
}

/// Measure 6 (slowest block): 10 minutes of music in 256-frame blocks, with quiet and hard parts.
/// Reuses a single 256-frame buffer to match a real audio callback and avoid 212 MB of recording RAM.
fn measure_slowest_block(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let script = build_ten_minute_script();
    let deadline_ns = BLOCK as f64 * 1_000_000_000.0 / f64::from(RATE);

    let mut best_nanos = vec![u64::MAX; script.blocks];
    let mut clock_err = 0_u64;
    let mut runs_done = 0_usize;
    let bench_start = Instant::now();

    // Always run at least 2 passes so single-run OS spikes cancel out; run a 3rd if fast enough to stay well under 30 s.
    for pass in 0..3 {
        if pass == 2 && bench_start.elapsed().as_secs_f64() > 6.0 {
            break;
        }
        let mut deck = make(RATE);
        let mut queue: Vec<Option<Stamped>> = script.presses.iter().map(|p| Some(sole_owner(&p.stamped))).collect();
        let mut next_press = 0_usize;
        let mut buf = [SILENCE; BLOCK];
        let mut returned: Vec<Loaded> = Vec::with_capacity(32);

        for (b_idx, best_slot) in best_nanos.iter_mut().enumerate() {
            let out_frame = b_idx as u64 * BLOCK as u64;
            let block_end = out_frame + BLOCK as u64;
            buf.fill([f32::NAN; 2]);

            let (status, first_back, mut nanos) = guard::forbid(|| {
                let start = Instant::now();
                while next_press < queue.len() {
                    let due = queue[next_press].as_ref().is_some_and(|s| s.at < block_end);
                    if !due {
                        break;
                    }
                    if let Some(stamped) = queue[next_press].take() {
                        match deck.press(stamped) {
                            Ok(()) => next_press += 1,
                            Err(back) => {
                                queue[next_press] = Some(back);
                                break;
                            }
                        }
                    }
                }
                deck.render(&mut buf);
                let status = deck.status();
                let first_back = deck.take_back();
                let nanos = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                (status, first_back, nanos)
            });

            clock_err = clock_err.max(block_end.abs_diff(status.frame));

            let mut back = first_back;
            while let Some(loaded) = back {
                check_sole_owner(&loaded);
                returned.push(loaded);
                let (next_back, tb_nanos) = guard::forbid(|| {
                    let start = Instant::now();
                    let next_back = deck.take_back();
                    let nanos = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                    (next_back, nanos)
                });
                nanos = nanos.saturating_add(tb_nanos);
                back = next_back;
            }
            returned.clear();

            *best_slot = (*best_slot).min(nanos);
        }

        if let Some(Some(lost)) = queue.get(next_press)
            && lost.at < script.blocks as u64 * BLOCK as u64
        {
            panic!("deck still refused press at frame {} at end of 10-minute script", lost.at);
        }
        runs_done += 1;
    }

    let mut worst_block = 0_usize;
    let mut worst_ns = 0_u64;
    for (idx, &ns) in best_nanos.iter().enumerate() {
        if ns > worst_ns {
            worst_ns = ns;
            worst_block = idx;
        }
    }

    let worst_us = worst_ns as f64 / 1000.0;
    let worst_share = worst_ns as f64 / deadline_ns;
    let worst_pct = worst_share * 100.0;

    let blk_from = worst_block as u64 * BLOCK as u64;
    let blk_to = blk_from + BLOCK as u64;
    let fall_window = frames_in(STOP_MS, RATE) + BLOCK as u64;
    let press_in_block =
        script.presses.iter().find(|p| p.stamped.at >= blk_from && p.stamped.at < blk_to).map(|p| p.label.to_string());
    let recent_press = || {
        script
            .presses
            .iter()
            .rev()
            .find(|p| p.stamped.at < blk_from && blk_from - p.stamped.at <= fall_window)
            .map(|p| format!("after {}", p.label))
    };
    let where_label =
        press_in_block.or_else(recent_press).unwrap_or_else(|| script.sections[worst_block].label().to_string());

    // Compare silence against music across paused silence, 44.1 kHz silence and 96 kHz silence.
    let mut m44 = Vec::new();
    let mut m96 = Vec::new();
    let mut p_sil = Vec::new();
    let mut s44 = Vec::new();
    let mut s96 = Vec::new();
    for (&ns, &sec) in best_nanos.iter().zip(&script.sections) {
        match sec {
            Section::Music44 => m44.push(ns),
            Section::Music96 => m96.push(ns),
            Section::PausedSilence => p_sil.push(ns),
            Section::Silence44 => s44.push(ns),
            Section::Silence96 => s96.push(ns),
            Section::Hard => {}
        }
    }

    let m44_med = percentile_us(&mut m44, 1, 2);
    let m44_p95 = percentile_us(&mut m44, 95, 100);
    let m96_med = percentile_us(&mut m96, 1, 2);
    let m96_p95 = percentile_us(&mut m96, 95, 100);

    let pairs = [
        ("paused", percentile_us(&mut p_sil, 1, 2), percentile_us(&mut p_sil, 95, 100), m44_med, m44_p95),
        ("44.1k sil", percentile_us(&mut s44, 1, 2), percentile_us(&mut s44, 95, 100), m44_med, m44_p95),
        ("96k sil", percentile_us(&mut s96, 1, 2), percentile_us(&mut s96, 95, 100), m96_med, m96_p95),
    ];

    let mut silence_ok = true;
    let mut worst_sil = ("paused", 0.0_f64, 0.0_f64, -1.0_f64);
    for (name, sil_med, sil_p95, mus_med, mus_p95) in pairs {
        // Allow 25% + 1 us margin on median and 50% + 2 us on p95 to absorb OS timer granularity on sub-microsecond blocks.
        let pair_ok = sil_med <= mus_med * 1.25 + 1.0 && sil_p95 <= mus_p95 * 1.5 + 2.0;
        if !pair_ok {
            silence_ok = false;
        }
        let excess = sil_med - mus_med;
        if excess > worst_sil.3 {
            worst_sil = (name, sil_med, mus_med, excess);
        }
    }

    let slow_ok = clock_err == 0 && worst_share < SLOW_LIMIT_SHARE;
    let slow_note =
        if clock_err > 0 { format!("clock off by {clock_err} fr") } else { format!("{where_label} ({runs_done}x)") };

    vec![
        RealMeasurement {
            key: "slow_pct",
            name: "Slowest block",
            target: "<10%",
            value: Some(worst_pct),
            display: format!("{worst_us:.1}us {worst_pct:.1}%"),
            ok: slow_ok,
            info: false,
            time_dependent: true,
            note: slow_note,
            baseline_values: vec![("slow_us", worst_us), ("slow_pct", worst_pct)],
        },
        RealMeasurement {
            key: "silence_ratio",
            name: "Silence vs music",
            target: "<=music",
            value: Some(worst_sil.1),
            display: format!("{:.1} vs {:.1}us", worst_sil.1, worst_sil.2),
            ok: silence_ok,
            info: false,
            time_dependent: true,
            note: worst_sil.0.to_string(),
            baseline_values: Vec::new(),
        },
    ]
}

/// 7. Memory: peak bytes reserved by one deck across standard rates and `set_rate`, without any track.
fn measure_memory(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut max_bytes = 0_usize;
    let mut worst_rate = "44.1k";

    for rate in CARD_RATES {
        let (deck, bytes) = guard::peak(|| make(rate));
        if bytes >= max_bytes {
            max_bytes = bytes;
            worst_rate = rate_label(rate);
        }
        drop(deck);
    }

    let (deck, bytes) = guard::peak(|| {
        let mut d = make(44_100);
        d.set_rate(96_000);
        d
    });
    if bytes > max_bytes {
        max_bytes = bytes;
        worst_rate = "set_rate 96k";
    }
    drop(deck);

    let mb = max_bytes as f64 / 1_000_000.0;
    RealMeasurement {
        key: "memory_mb",
        name: "Memory",
        target: "<20 MB",
        value: Some(mb),
        display: format!("{mb:.2} MB"),
        ok: mb < MEMORY_LIMIT_MB,
        info: false,
        time_dependent: false,
        note: format!("without track ({worst_rate})"),
        baseline_values: vec![("memory_mb", mb)],
    }
}
