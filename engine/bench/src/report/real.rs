//! Measures a real [`Deck`] (such as `deck_core::Engine`) on every step-1 target of `engine/SPEC.md`.

use super::jumps::measure_jump_rows;
use super::loops::{
    measure_loop_bass, measure_loop_beat, measure_loop_clicks_and_thump, measure_loop_hold, measure_loop_laps,
    measure_loop_position, measure_loop_smooth,
};
use super::rates::measure_false_and_high_notes;
use super::tempo::{
    measure_key_lock, measure_key_lock_slowest, measure_tempo_1k_moves, measure_tempo_clicks,
    measure_tempo_false_and_high_notes, measure_tempo_loop, measure_tempo_noise_and_speed,
};
use super::wheel::{
    measure_wheel_100_touches, measure_wheel_clicks, measure_wheel_delay, measure_wheel_false_notes,
    measure_wheel_place, measure_wheel_scratch, measure_wheel_slowest,
};
use super::{
    BEAT_LIMIT_MS, CLICK_LIMIT_DB, LEVEL_LIMIT_DB, NOISE_LIMIT_DB, PITCH_LIMIT_CENTS, POSITION_LIMIT_FRAMES, RATE,
    SHAPE_LIMIT_DB, SLOW_LIMIT_SHARE, soft_start,
};
use crate::guard;
use crate::measure;
use crate::run::{Blocks, Script, run, run_with};
use crate::tracks;
use deck_core::{
    Beats, CHUNK, Deck, Frame, LOOP_MS, Loaded, Press, SILENCE, START_MS, STOP_MS, Stamped, State, TEMPO_MAX, Track,
    frames_in, rise,
};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::thread;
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
/// Cross-rate pairs checked alongside same-rate pairs for clicks, beat, position and press to sound.
const CROSS_RATES: [(u32, u32); 2] = [(48_000, 44_100), (44_100, 48_000)];
/// Tolerance for fade frames (`track * rise`), where `f32` vs `f64` rounding differs by at most ~1e-6.
const FADE_TOL: f32 = 1e-5;
/// Tolerance for steady resampled `low_notes` in the 10-minute and cross-rate loop checks (real converter < 8e-6).
pub(super) const RESAMPLE_SOUND_TOL: f64 = 1e-4;
/// Allowed stereo phase error on `tracks::note` (~1.1 deg), catching polarity flips, swaps, mono and channel delays.
const STEREO_PHASE_TOL_RAD: f64 = 0.02;
/// Remaining rate pairs checked in `measure_beat` so every pair used anywhere in the report has both sides judged.
const EXTRA_BEAT_PAIRS: [(u32, u32); 13] = [
    (96_000, 96_000),
    (88_200, 44_100),
    (88_200, 48_000),
    (88_200, 96_000),
    (96_000, 44_100),
    (96_000, 48_000),
    (192_000, 44_100),
    (192_000, 48_000),
    (192_000, 96_000),
    (44_100, 96_000),
    (48_000, 96_000),
    (32_000, 44_100),
    (22_050, 44_100),
];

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

pub(super) fn catch<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(panic_message)
}

pub(super) fn loaded_track(track: Arc<Track>) -> Loaded {
    Loaded { track, beats: Arc::new(Beats::default()) }
}

pub(super) fn rate_label(rate: u32) -> &'static str {
    match rate {
        22_050 => "22k",
        32_000 => "32k",
        44_100 => "44.1k",
        48_000 => "48k",
        88_200 => "88.2k",
        96_000 => "96k",
        192_000 => "192k",
        _ => "other",
    }
}

pub(super) fn pair_label(file_rate: u32, card_rate: u32) -> String {
    if file_rate == card_rate {
        rate_label(card_rate).to_string()
    } else {
        format!("{}->{}", rate_label(file_rate), rate_label(card_rate))
    }
}

pub(super) fn format_db(db: f64) -> String {
    if db.is_infinite() && db.is_sign_negative() {
        "-inf dB".to_string()
    } else if db.is_nan() {
        "NaN".to_string()
    } else {
        format!("{db:.1} dB")
    }
}

/// Runs every step-1 measurement on a deck factory `make(card_rate)`.
///
/// When `skip_time` is false, the 10-minute timing run executes first and alone so a lazy table initialized on first
/// use is caught and no parallel thread competes for the CPU. Independent non-timing measures then run in parallel.
/// Any panic inside one measure is caught and recorded as failed so all remaining measures still run.
pub fn measure_real_deck(skip_time: bool, make: &(dyn Fn(u32) -> Box<dyn Deck> + Sync)) -> Vec<RealMeasurement> {
    let time_rows = if skip_time {
        Vec::new()
    } else {
        let mut rows = match catch(|| measure_slowest_block(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("slow_pct", "Slowest block", "<10%", true, msg.clone()),
                RealMeasurement::failed("silence_ratio", "Silence vs music", "<=music", true, msg.clone()),
                RealMeasurement::failed("ten_min_wrong", "10-min sound", "0 wrong", false, msg),
            ],
        };
        let kl_slow = match catch(|| measure_key_lock_slowest(make)) {
            Ok(m) => m,
            Err(msg) => RealMeasurement::failed("kl_slow_pct", "KL slowest", "<10%", true, msg),
        };
        rows.push(kl_slow);
        let wheel_slow = match catch(|| measure_wheel_slowest(make)) {
            Ok(m) => m,
            Err(msg) => RealMeasurement::failed("wheel_slow_pct", "Wheel slowest", "<10%", true, msg),
        };
        rows.push(wheel_slow);
        rows
    };

    let (
        exact_pos_mem,
        clicks_row,
        beat_rows,
        pitch_rows,
        rate_rows,
        press_row,
        loop_a,
        loop_b,
        loop_c,
        tempo_a,
        tempo_b,
        kl_rows,
        wheel_a,
        wheel_b,
    ) = thread::scope(|scope| {
        let t_epm = scope.spawn(|| {
            let exact = match catch(|| measure_exact(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("exact_wrong", "Exact frames", "0 wrong", false, msg),
            };
            let pos = match catch(|| measure_position(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("pos_frames", "Position", "<1 frame", false, msg),
            };
            let mem = match catch(|| measure_memory(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("memory_mb", "Memory", "<20 MB", false, msg),
            };
            (exact, pos, mem)
        });
        let t_clicks = scope.spawn(|| match catch(|| measure_clicks(make)) {
            Ok(m) => m,
            Err(msg) => RealMeasurement::failed("click_db", "Clicks", "<-80 dB", false, msg),
        });
        let t_beat = scope.spawn(|| match catch(|| measure_beat(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("beat_ms", "Beat timing", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("level_db", "Kick level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("shape_db", "Kick shape", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("cue_attack_db", "Cue attack", "<-60 dB", false, msg),
            ],
        });
        let t_pitch = scope.spawn(|| match catch(|| measure_pitch_speed_noise(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("pitch_cents", "Pitch", "<=1 cent", false, msg.clone()),
                RealMeasurement::failed("speed_pct", "Speed", "<=0.001%", false, msg.clone()),
                RealMeasurement::failed("noise_db", "Noise", "<-90 dB", false, msg),
            ],
        });
        let t_rates = scope.spawn(|| match catch(|| measure_false_and_high_notes(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("false_notes_db", "False notes", "<-90 dB", false, msg.clone()),
                RealMeasurement::failed("high_notes_db", "High notes", "<=0.1 dB", false, msg),
            ],
        });
        let t_press = scope.spawn(|| match catch(|| measure_press_to_sound(make)) {
            Ok(m) => m,
            Err(msg) => RealMeasurement::failed("press_max_ms", "Press to sound", "2.0 +/-0.1ms", false, msg),
        });
        let t_loop_a = scope.spawn(|| {
            let laps = match catch(|| measure_loop_laps(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("loop_laps_wrong", "Loop laps", "0 wrong", false, msg),
            };
            let lpos = match catch(|| measure_loop_position(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("loop_pos_frames", "Loop position", "<1 frame", false, msg),
            };
            let bass = match catch(|| measure_loop_bass(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("loop_bass_db", "Loop bass", "info", false, msg),
            };
            let smooth = match catch(|| measure_loop_smooth(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("loop_smooth", "Loop smooth", "info", false, msg),
            };
            let hold = match catch(|| measure_loop_hold(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("loop_hold_db", "Loop hold", "<=0.01 dB", false, msg),
            };
            (laps, lpos, bass, smooth, hold)
        });
        let t_loop_b = scope.spawn(|| match catch(|| measure_loop_clicks_and_thump(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("loop_click_db", "Loop clicks", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("loop_thump_db", "Loop thump", "info", false, msg),
            ],
        });
        let t_loop_c = scope.spawn(|| match catch(|| measure_loop_beat(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("loop_first_beat_ms", "Loop 1st beat", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("loop_first_level_db", "Loop 1st level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("loop_first_shape_db", "Loop 1st shape", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("loop_beat_ms", "Loop beat", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("loop_level_db", "Loop level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("loop_shape_db", "Loop shape", "<-60 dB", false, msg),
            ],
        });
        let t_tempo_a = scope.spawn(|| {
            let mut rows = match catch(|| measure_tempo_noise_and_speed(make)) {
                Ok(r) => r,
                Err(msg) => vec![
                    RealMeasurement::failed("tempo_noise_db", "Tempo noise", "<-90 dB", false, msg.clone()),
                    RealMeasurement::failed("tempo_speed_pct", "Tempo speed", "<=0.001%", false, msg),
                ],
            };
            match catch(|| measure_tempo_false_and_high_notes(make)) {
                Ok(r) => rows.extend(r),
                Err(msg) => {
                    rows.push(RealMeasurement::failed("tempo_false_db", "Tempo false", "<-90 dB", false, msg.clone()));
                    rows.push(RealMeasurement::failed("tempo_high_db", "Tempo high", "<=0.1 dB", false, msg));
                }
            }
            rows
        });
        let t_tempo_b = scope.spawn(|| {
            let mut rows = Vec::with_capacity(4);
            rows.push(match catch(|| measure_tempo_clicks(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("tempo_click_db", "Tempo clicks", "<-80 dB", false, msg),
            });
            rows.push(match catch(|| measure_tempo_1k_moves(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("tempo_moves_ms", "Tempo 1k moves", "<=0.1 ms", false, msg),
            });
            match catch(|| measure_tempo_loop(make)) {
                Ok(r) => rows.extend(r),
                Err(msg) => {
                    rows.push(RealMeasurement::failed(
                        "tempo_loop_beat_ms",
                        "Tempo loop beat",
                        "<=0.1 ms",
                        false,
                        msg.clone(),
                    ));
                    rows.push(RealMeasurement::failed("tempo_loop_click_db", "Tempo loop clk", "<-80 dB", false, msg));
                }
            }
            rows
        });
        let t_kl = scope.spawn(|| match catch(|| measure_key_lock(make)) {
            Ok(rows) => rows,
            Err(msg) => vec![
                RealMeasurement::failed("kl_first_kick_db", "KL 1st kick", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("kl_beat_ms", "KL beat", "<=1.0 ms", false, msg.clone()),
                RealMeasurement::failed("kl_switch_db", "KL switch clk", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("kl_pitch_cents", "KL switch pitch", "<=1 cent", false, msg.clone()),
                RealMeasurement::failed("kl_loop_clk_db", "KL loop clk", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("kl_loop_beat_ms", "KL loop beat", "<=1.0 ms", false, msg),
            ],
        });
        let t_wheel_a = scope.spawn(|| {
            let mut rows = match catch(|| measure_wheel_delay(make)) {
                Ok(r) => r,
                Err(msg) => vec![
                    RealMeasurement::failed("wheel_pad_ms", "Wheel pad delay", "<=22ms +/-1", false, msg.clone()),
                    RealMeasurement::failed("wheel_jog_ms", "Wheel jog delay", "<=5ms +/-1", false, msg),
                ],
            };
            rows.push(match catch(|| measure_wheel_scratch(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("wheel_scratch_ms", "Wheel scratch", "<1.0 ms", false, msg),
            });
            rows.push(match catch(|| measure_wheel_place(make)) {
                Ok(m) => m,
                Err(msg) => RealMeasurement::failed("wheel_place_wrong", "Wheel place", "0 wrong", false, msg),
            });
            rows
        });
        let t_wheel_b = scope.spawn(|| {
            vec![
                match catch(|| measure_wheel_false_notes(make)) {
                    Ok(m) => m,
                    Err(msg) => RealMeasurement::failed("wheel_false_db", "Wheel false", "<-60 dB", false, msg),
                },
                match catch(|| measure_wheel_clicks(make)) {
                    Ok(m) => m,
                    Err(msg) => RealMeasurement::failed("wheel_click_db", "Wheel clicks", "<-80 dB", false, msg),
                },
                match catch(|| measure_wheel_100_touches(make)) {
                    Ok(m) => m,
                    Err(msg) => RealMeasurement::failed("wheel_touches_ms", "Wheel 100 touch", "<=0.1 ms", false, msg),
                },
            ]
        });

        let epm = t_epm.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            (
                RealMeasurement::failed("exact_wrong", "Exact frames", "0 wrong", false, msg.clone()),
                RealMeasurement::failed("pos_frames", "Position", "<1 frame", false, msg.clone()),
                RealMeasurement::failed("memory_mb", "Memory", "<20 MB", false, msg),
            )
        });
        let clicks = t_clicks
            .join()
            .unwrap_or_else(|e| RealMeasurement::failed("click_db", "Clicks", "<-80 dB", false, panic_message(e)));
        let beat = t_beat.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("beat_ms", "Beat timing", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("level_db", "Kick level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("shape_db", "Kick shape", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("cue_attack_db", "Cue attack", "<-60 dB", false, msg),
            ]
        });
        let pitch = t_pitch.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("pitch_cents", "Pitch", "<=1 cent", false, msg.clone()),
                RealMeasurement::failed("speed_pct", "Speed", "<=0.001%", false, msg.clone()),
                RealMeasurement::failed("noise_db", "Noise", "<-90 dB", false, msg),
            ]
        });
        let rates = t_rates.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("false_notes_db", "False notes", "<-90 dB", false, msg.clone()),
                RealMeasurement::failed("high_notes_db", "High notes", "<=0.1 dB", false, msg),
            ]
        });
        let press = t_press.join().unwrap_or_else(|e| {
            RealMeasurement::failed("press_max_ms", "Press to sound", "2.0 +/-0.1ms", false, panic_message(e))
        });
        let loop_a = t_loop_a.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            (
                RealMeasurement::failed("loop_laps_wrong", "Loop laps", "0 wrong", false, msg.clone()),
                RealMeasurement::failed("loop_pos_frames", "Loop position", "<1 frame", false, msg.clone()),
                RealMeasurement::failed("loop_bass_db", "Loop bass", "info", false, msg.clone()),
                RealMeasurement::failed("loop_smooth", "Loop smooth", "info", false, msg.clone()),
                RealMeasurement::failed("loop_hold_db", "Loop hold", "<=0.01 dB", false, msg),
            )
        });
        let loop_b = t_loop_b.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("loop_click_db", "Loop clicks", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("loop_thump_db", "Loop thump", "info", false, msg),
            ]
        });
        let loop_c = t_loop_c.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("loop_first_beat_ms", "Loop 1st beat", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("loop_first_level_db", "Loop 1st level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("loop_first_shape_db", "Loop 1st shape", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("loop_beat_ms", "Loop beat", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("loop_level_db", "Loop level", "<=0.1 dB", false, msg.clone()),
                RealMeasurement::failed("loop_shape_db", "Loop shape", "<-60 dB", false, msg),
            ]
        });
        let tempo_a = t_tempo_a.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("tempo_noise_db", "Tempo noise", "<-90 dB", false, msg.clone()),
                RealMeasurement::failed("tempo_speed_pct", "Tempo speed", "<=0.001%", false, msg.clone()),
                RealMeasurement::failed("tempo_false_db", "Tempo false", "<-90 dB", false, msg.clone()),
                RealMeasurement::failed("tempo_high_db", "Tempo high", "<=0.1 dB", false, msg),
            ]
        });
        let tempo_b = t_tempo_b.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("tempo_click_db", "Tempo clicks", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("tempo_moves_ms", "Tempo 1k moves", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("tempo_loop_beat_ms", "Tempo loop beat", "<=0.1 ms", false, msg.clone()),
                RealMeasurement::failed("tempo_loop_click_db", "Tempo loop clk", "<-80 dB", false, msg),
            ]
        });
        let kl = t_kl.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("kl_first_kick_db", "KL 1st kick", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("kl_beat_ms", "KL beat", "<=1.0 ms", false, msg.clone()),
                RealMeasurement::failed("kl_switch_db", "KL switch clk", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("kl_pitch_cents", "KL switch pitch", "<=1 cent", false, msg.clone()),
                RealMeasurement::failed("kl_loop_clk_db", "KL loop clk", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("kl_loop_beat_ms", "KL loop beat", "<=1.0 ms", false, msg),
            ]
        });
        let wheel_a = t_wheel_a.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("wheel_pad_ms", "Wheel pad delay", "<=22ms +/-1", false, msg.clone()),
                RealMeasurement::failed("wheel_jog_ms", "Wheel jog delay", "<=5ms +/-1", false, msg.clone()),
                RealMeasurement::failed("wheel_scratch_ms", "Wheel scratch", "<1.0 ms", false, msg.clone()),
                RealMeasurement::failed("wheel_place_wrong", "Wheel place", "0 wrong", false, msg),
            ]
        });
        let wheel_b = t_wheel_b.join().unwrap_or_else(|e| {
            let msg = panic_message(e);
            vec![
                RealMeasurement::failed("wheel_false_db", "Wheel false", "<-60 dB", false, msg.clone()),
                RealMeasurement::failed("wheel_click_db", "Wheel clicks", "<-80 dB", false, msg.clone()),
                RealMeasurement::failed("wheel_touches_ms", "Wheel 100 touch", "<=0.1 ms", false, msg),
            ]
        });
        (epm, clicks, beat, pitch, rates, press, loop_a, loop_b, loop_c, tempo_a, tempo_b, kl, wheel_a, wheel_b)
    });

    let jump_rows = measure_jump_rows(make);

    let (exact_row, pos_row, mem_row) = exact_pos_mem;
    let (loop_laps_row, loop_pos_row, loop_bass_row, loop_smooth_row, loop_hold_row) = loop_a;
    let mut out = Vec::with_capacity(52);
    out.push(exact_row);
    out.push(pos_row);
    out.push(clicks_row);
    out.extend(beat_rows);
    out.extend(pitch_rows);
    out.extend(rate_rows);
    out.push(press_row);
    out.push(loop_laps_row);
    out.extend(loop_b);
    out.push(loop_hold_row);
    out.push(loop_bass_row);
    out.push(loop_smooth_row);
    out.extend(loop_c);
    out.push(loop_pos_row);
    out.extend(tempo_a);
    out.extend(tempo_b);
    out.extend(kl_rows);
    out.extend(wheel_a);
    out.extend(wheel_b);
    out.extend(jump_rows);
    out.extend(time_rows);
    out.push(mem_row);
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

/// Runs `script` while reusing a single output buffer across blocks without clearing it, so every block sees
/// finite non-zero sound from the block before (and block 0 sees finite non-zero garbage instead of `NaN`).
fn run_reused_buffer(deck: &mut dyn Deck, script: &Script, blocks: &Blocks) -> Vec<Frame> {
    let origin = guard::forbid(|| deck.status()).frame;
    let total = usize::try_from(script.frames).expect("script frames fit in memory");
    let max_block = match blocks {
        Blocks::Same(size) => *size,
        Blocks::Cycle(sizes) => sizes.iter().copied().max().unwrap_or(1),
    }
    .max(1);

    let mut sound = vec![SILENCE; total];
    let mut reuse_buf = vec![[0.75_f32, -0.85_f32]; max_block];
    let mut queue: Vec<Option<Stamped>> = script.presses.iter().map(|s| Some(sole_owner(s))).collect();
    let mut rates = script.rates.clone();
    rates.sort_by_key(|&(at, _)| at);
    let mut next_press = 0_usize;
    let mut next_rate = 0_usize;
    let mut pos = 0_usize;
    let mut cycle_index = 0_usize;
    let mut returned = Vec::new();

    while pos < total {
        let out_frame = origin + pos as u64;
        while next_rate < rates.len() && rates[next_rate].0 <= out_frame {
            deck.set_rate(rates[next_rate].1);
            next_rate += 1;
        }
        let requested = match blocks {
            Blocks::Same(size) => *size,
            Blocks::Cycle(sizes) => {
                let size = sizes[cycle_index];
                cycle_index = (cycle_index + 1) % sizes.len();
                size
            }
        };
        let mut len = requested.min(total - pos);
        if let Some(&(rate_at, _)) = rates.get(next_rate)
            && rate_at > out_frame
            && rate_at < out_frame + len as u64
        {
            len = (rate_at - out_frame) as usize;
        }

        let block_end = out_frame + len as u64;
        let out = &mut reuse_buf[..len];
        let first_back = guard::forbid(|| {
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
            deck.render(out);
            deck.take_back()
        });

        let mut back = first_back;
        while let Some(loaded) = back {
            check_sole_owner(&loaded);
            returned.push(loaded);
            back = guard::forbid(|| deck.take_back());
        }
        sound[pos..pos + len].copy_from_slice(out);
        pos += len;
    }
    sound
}

fn count_bit_diffs(a: &[Frame], b: &[Frame]) -> u64 {
    a.iter().zip(b).filter(|(x, y)| x[0].to_bits() != y[0].to_bits() || x[1].to_bits() != y[1].to_bits()).count() as u64
}

/// Measure 1 (which number is read): every steady frame from `at + S` on is bit-for-bit exact, every rise/fall frame
/// follows `core::rise`, every silent frame is exact 0, and block sizes plus reused output buffers agree bit for bit.
pub(super) fn measure_exact(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let plan = build_exact_plan(RATE);
    let s = frames_in(START_MS, plan.rate);
    let f = frames_in(STOP_MS, plan.rate);
    let rise_s = rise(s as usize);
    let rise_f = rise(f as usize);

    let mut d_same = make(plan.rate);
    let rec_same = run(d_same.as_mut(), &plan.script, &Blocks::Same(BLOCK));

    let mut d_var = make(plan.rate);
    let rec_var = run(d_var.as_mut(), &plan.script, &Blocks::Cycle(vec![1, 64, 127, 128, 256, 512]));

    let mut d_128 = make(plan.rate);
    let rec_128 = run(d_128.as_mut(), &plan.script, &Blocks::Same(128));

    let mut wrong_steady = 0_u64;
    let mut wrong_fade = 0_u64;
    let mut wrong_silence = 0_u64;
    let diff_128 = count_bit_diffs(&rec_same.sound, &rec_128.sound);
    let block_diffs = count_bit_diffs(&rec_same.sound, &rec_var.sound) + diff_128;

    // Check reused output buffers (containing finite non-zero sound from the previous block) across block sizes.
    let mut reuse_diffs = 0_u64;
    let mut reuse_128_diffs = 0_u64;
    for blocks in [
        Blocks::Same(1),
        Blocks::Same(64),
        Blocks::Same(127),
        Blocks::Same(128),
        Blocks::Same(256),
        Blocks::Same(512),
        Blocks::Cycle(vec![1, 64, 127, 128, 256, 512]),
    ] {
        let mut d = make(plan.rate);
        let reused = run_reused_buffer(d.as_mut(), &plan.script, &blocks);
        let diffs = count_bit_diffs(&rec_same.sound, &reused);
        if blocks == Blocks::Same(128) {
            reuse_128_diffs += diffs;
        }
        reuse_diffs += diffs;
    }

    // Also verify reused output buffers on a resampled path (48 kHz file on 44.1 kHz card).
    let low48 = Track::from_frames(48_000, &tracks::low_notes(48_000, 24_000));
    let cross_script = Script::new(14_000)
        .press(0, Press::Load(loaded_track(low48)))
        .press(128, Press::Play)
        .press(8_000, Press::Play);
    let mut d_cross_nan = make(44_100);
    let cross_nan = run(d_cross_nan.as_mut(), &cross_script, &Blocks::Same(256)).sound;
    for blocks in [Blocks::Same(64), Blocks::Same(127), Blocks::Same(128), Blocks::Same(256)] {
        let mut d = make(44_100);
        let cross_reused = run_reused_buffer(d.as_mut(), &cross_script, &blocks);
        let diffs = count_bit_diffs(&cross_nan, &cross_reused);
        if blocks == Blocks::Same(128) {
            reuse_128_diffs += diffs;
        }
        reuse_diffs += diffs;
    }

    // Rule 24: check exact sound before, during, and after a deliberate decoding hole in 128-frame blocks.
    let mut decode_hole_wrong = 0_u64;
    {
        let hole_frames = tracks::places(0, 3 * CHUNK);
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&hole_frames[..CHUNK]).expect("initial chunk fits");
        let mut pending = Some(writer);
        let refill_at = 20_480_u64;
        let total = 40_000_u64;
        let hole_script = Script::new(total).press(0, Press::Load(loaded_track(track))).press(0, Press::Play);
        let mut d_hole = make(RATE);
        let rec_hole = run_with(d_hole.as_mut(), &hole_script, &Blocks::Same(128), &mut |out_frame| {
            if out_frame >= refill_at
                && let Some(mut w) = pending.take()
            {
                w.push(&hole_frames[CHUNK..]).expect("remaining chunks fit");
                w.finish();
            }
        });
        let hole_end = CHUNK as u64 + s;
        let fall_start = hole_end - f;
        for out_idx in 0..total {
            let got = rec_hole.sound[out_idx as usize];
            if out_idx < s {
                let want = [
                    frame_at(&hole_frames, out_idx as i64 - s as i64)[0] * rise_s[out_idx as usize],
                    frame_at(&hole_frames, out_idx as i64 - s as i64)[1] * rise_s[out_idx as usize],
                ];
                if !near_frame(got, want, FADE_TOL) {
                    decode_hole_wrong += 1;
                }
            } else if out_idx < fall_start {
                let want = hole_frames[(out_idx - s) as usize];
                if got[0].to_bits() != want[0].to_bits() || got[1].to_bits() != want[1].to_bits() {
                    decode_hole_wrong += 1;
                }
            } else if out_idx < hole_end {
                let g = 1.0 - rise_f[(out_idx - fall_start) as usize];
                let src = hole_frames[(out_idx - s) as usize];
                if !near_frame(got, [src[0] * g, src[1] * g], FADE_TOL) {
                    decode_hole_wrong += 1;
                }
            } else if out_idx < refill_at {
                if got != SILENCE {
                    decode_hole_wrong += 1;
                }
            } else if out_idx < refill_at + s {
                let g = rise_s[(out_idx - refill_at) as usize];
                let src = hole_frames[(out_idx - s) as usize];
                if !near_frame(got, [src[0] * g, src[1] * g], FADE_TOL) {
                    decode_hole_wrong += 1;
                }
            } else {
                let want = hole_frames[(out_idx - s) as usize];
                if got[0].to_bits() != want[0].to_bits() || got[1].to_bits() != want[1].to_bits() {
                    decode_hole_wrong += 1;
                }
            }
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

    let total_wrong = wrong_steady + wrong_fade + wrong_silence + block_diffs + reuse_diffs + decode_hole_wrong;
    let note = if total_wrong == 0 {
        "4 starts+fades+128+hole".to_string()
    } else if decode_hole_wrong > 0 {
        format!("after decode hole:{decode_hole_wrong}")
    } else if diff_128 > 0 || reuse_128_diffs > 0 {
        format!("128-frame block diff:{}", diff_128 + reuse_128_diffs)
    } else if reuse_diffs > 0 {
        format!("reused buf diff:{reuse_diffs}")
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
/// and the sound actually heard, both at same rate (`places`) and across 48->44.1 and 44.1->48 (`kicks`).
pub(super) fn measure_position(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_err = 0.0_f64;
    let mut worst_clock = 0_u64;
    let mut bad_state = false;
    let mut worst_note: String;

    // Same-rate check on `tracks::places` (exact frame decoding at every playing block boundary).
    {
        let plan = build_exact_plan(RATE);
        let s = frames_in(START_MS, plan.rate);
        let mut deck = make(plan.rate);
        // Block sizes all below `S` (88 frames at 44.1 kHz) ensure every start's 2 ms rise has a block boundary inside it.
        let rec = run(deck.as_mut(), &plan.script, &Blocks::Cycle(vec![29, 43, 61, 83]));

        let mut made = 0_u64;
        let mut clock_err = 0_u64;
        let mut max_err = 0.0_f64;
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
                    rise_checked += 1;
                    max_err = max_err.max((block.status.position - span.start_pos as f64).abs());
                } else if now < span.stop_at {
                    steady_checked += 1;
                    match tracks::place(rec.sound[now as usize]) {
                        Some(heard) => max_err = max_err.max((block.status.position - heard as f64).abs()),
                        None => max_err = f64::INFINITY,
                    }
                } else {
                    steady_checked += 1;
                    match tracks::place(rec.sound[(now - 1) as usize]) {
                        Some(prev) => max_err = max_err.max((block.status.position - (prev + 1) as f64).abs()),
                        None => max_err = f64::INFINITY,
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
        if rise_checked == 0 || steady_checked == 0 {
            max_err = f64::INFINITY;
        }
        worst_clock = worst_clock.max(clock_err);
        worst_err = worst_err.max(max_err);
        worst_note = format!("44.1k ({steady_checked}+{rise_checked} blks)");
    }

    // Cross-rate check (48->44.1 and 44.1->48): infer the heard track frame directly from measured kick onsets.
    for (file_rate, card_rate) in CROSS_RATES {
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms_card = |t: f64| frames_in(t, card_rate);
        let ratio = f64::from(file_rate) / f64::from(card_rate);

        // 1.35 s and 2.35 s are exact whole frames in both 44.1 kHz and 48 kHz.
        let kick_secs = [0.5_f64, 1.0, 1.5, 2.0, 2.5];
        let kick_file: Vec<f64> = kick_secs.iter().map(|&t| t * f64::from(file_rate)).collect();
        let kick_frames = tracks::kicks(file_rate, (u64::from(file_rate) * 3) as usize, &kick_file);
        let track = Track::from_frames(file_rate, &kick_frames);

        let t1 = 400_u64;
        let pause1_file = (1.35 * f64::from(file_rate)).round() as u64;
        let heard1 = t1 + s + ms_card(1350.0);
        let stop1 = heard1 + 256;

        let t2 = stop1 + f + ms_card(80.0);
        let pause2_file = (2.35 * f64::from(file_rate)).round() as u64;
        let heard2 = t2 + s + ms_card(1000.0);
        let stop2 = heard2 + 256;
        let cue_set = stop2 + f + ms_card(40.0);

        let t3 = cue_set + ms_card(40.0);
        let stop3 = t3 + s + ms_card(450.0);
        let total = stop3 + f + ms_card(50.0);

        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track)))
            .press(t1, Press::Play)
            .press_heard(stop1, heard1, Press::Play)
            .press(t2, Press::Play)
            .press_heard(stop2, heard2, Press::Play)
            .press(cue_set, Press::CueDown)
            .press(cue_set + 10, Press::CueUp)
            .press(t3, Press::CueDown)
            .press(stop3, Press::CueUp);

        let spans = [
            PlaySpan { start_at: t1, start_pos: 0, stop_at: stop1, paused_pos: pause1_file, preview_until: None },
            PlaySpan {
                start_at: t2,
                start_pos: pause1_file,
                stop_at: stop2,
                paused_pos: pause2_file,
                preview_until: None,
            },
            PlaySpan {
                start_at: t3,
                start_pos: pause2_file,
                stop_at: stop3,
                paused_pos: pause2_file,
                preview_until: Some(stop3),
            },
        ];
        // Map each kick index to the span that plays it.
        let kick_span = [0_usize, 0, 1, 1, 2];

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Cycle(vec![29, 43, 61, 83]));
        let found = measure::kicks(&rec.sound, card_rate, 1.0);

        let mut pair_err = 0.0_f64;
        let mut clock_err = 0_u64;
        if found.len() != kick_file.len() {
            pair_err = f64::INFINITY;
        }

        let mut made = 0_u64;
        for block in &rec.blocks {
            made += block.frames as u64;
            clock_err = clock_err.max(made.abs_diff(block.status.frame));
            if !block.status.position.is_finite() {
                pair_err = f64::INFINITY;
                continue;
            }
            let now = made;
            if now >= total {
                continue;
            }
            if let Some((span_idx, span)) =
                spans.iter().enumerate().find(|(_, sp)| now > sp.start_at && now <= sp.stop_at)
            {
                let expected_state =
                    if span.preview_until.is_some_and(|u| now <= u) { State::Previewing } else { State::Playing };
                if block.status.state != expected_state {
                    bad_state = true;
                    pair_err = f64::INFINITY;
                    continue;
                }
                if now < span.start_at + s {
                    pair_err = pair_err.max((block.status.position - span.start_pos as f64).abs());
                } else if found.len() == kick_file.len() {
                    // Anchor `heard_pos` to the nearest actually-heard kick in this same span.
                    let anchor =
                        found.iter().zip(&kick_file).zip(&kick_span).filter(|((_, _), sp)| **sp == span_idx).min_by(
                            |((ka, _), _), ((kb, _), _)| {
                                (ka.at - now as f64).abs().total_cmp(&(kb.at - now as f64).abs())
                            },
                        );
                    if let Some(((k, &file_at), _)) = anchor {
                        let heard_pos = file_at + (now as f64 - k.at) * ratio;
                        pair_err = pair_err.max((block.status.position - heard_pos).abs());
                    }
                }
            } else {
                let paused_pos = spans.iter().rev().find(|sp| now > sp.stop_at).map_or(0_u64, |sp| sp.paused_pos);
                if block.status.state != State::Paused {
                    bad_state = true;
                    pair_err = f64::INFINITY;
                    continue;
                }
                pair_err = pair_err.max((block.status.position - paused_pos as f64).abs());
            }
        }

        worst_clock = worst_clock.max(clock_err);
        if pair_err > worst_err {
            worst_err = pair_err;
            worst_note = pair_label(file_rate, card_rate);
        }
    }

    // Rule 26: card changes (same-rate and 44.1k->48k->96k->44.1k) must continue from the nearest whole track frame.
    {
        // Same-rate card change on `tracks::places`: exact place in both sound and `status.position`.
        let frames = tracks::places(0, 30_000);
        let track = Track::from_frames(RATE, &frames);
        let s44 = frames_in(START_MS, RATE);
        let play_at = 200_u64;
        let sw = play_at + s44 + 10_000;
        let total = 20_000_u64;
        let script =
            Script::new(total).press(0, Press::Load(loaded_track(track))).press(play_at, Press::Play).rate(sw, RATE);
        let mut deck = make(RATE);
        let rec = run(deck.as_mut(), &script, &Blocks::Cycle(vec![29, 43, 61, 83]));
        let mut cc_err = 0.0_f64;
        let mut clock_err = 0_u64;
        let mut made = 0_u64;
        for block in &rec.blocks {
            made += block.frames as u64;
            clock_err = clock_err.max(made.abs_diff(block.status.frame));
            let now = made;
            if now <= play_at || now >= total {
                continue;
            }
            if block.status.state != State::Playing {
                bad_state = true;
                cc_err = f64::INFINITY;
                continue;
            }
            if !block.status.position.is_finite() {
                cc_err = f64::INFINITY;
                continue;
            }
            if now < play_at + s44 {
                cc_err = cc_err.max(block.status.position.abs());
            } else if now <= sw {
                let expected = now - (play_at + s44);
                cc_err = cc_err.max((block.status.position - expected as f64).abs());
            } else if now < sw + s44 {
                cc_err = cc_err.max((block.status.position - 10_000.0).abs());
            } else {
                let expected = 10_000 + (now - (sw + s44));
                cc_err = cc_err.max((block.status.position - expected as f64).abs());
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => {
                        cc_err = cc_err.max((heard as f64 - expected as f64).abs());
                        cc_err = cc_err.max((block.status.position - heard as f64).abs());
                    }
                    None => cc_err = f64::INFINITY,
                }
            }
        }
        worst_clock = worst_clock.max(clock_err);
        if cc_err > worst_err {
            worst_err = cc_err;
            worst_note = "card change 44.1k->44.1k".to_string();
        }
    }
    {
        // Cross-rate card changes (44.1k -> 48k -> 96k -> 44.1k) on kicks, including a fractional-frame round.
        let kick_secs = [0.5_f64, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5];
        let kick_file: Vec<f64> = kick_secs.iter().map(|&t| t * f64::from(RATE)).collect();
        let kick_frames = tracks::kicks(RATE, (u64::from(RATE) * 5) as usize, &kick_file);
        let track = Track::from_frames(RATE, &kick_frames);

        let s44 = frames_in(START_MS, 44_100);
        let s48 = frames_in(START_MS, 48_000);
        let s96 = frames_in(START_MS, 96_000);
        let play_at = 200_u64;
        let pos1 = 33_075_u64; // 0.75 s exact at 44.1 kHz
        let sw1 = play_at + s44 + pos1;
        // 48_001 frames at 48 kHz = 44_100.91875 frames at 44.1 kHz -> nearest whole track frame is +44_101.
        let sw2 = sw1 + s48 + 48_001;
        let pos2 = (pos1 as f64 + 48_001.0 * 44_100.0 / 48_000.0).round() as u64;
        let sw3 = sw2 + s96 + 96_000;
        let pos3 = pos2 + 44_100;
        let total = sw3 + s44 + 44_100;

        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track)))
            .press(play_at, Press::Play)
            .rate(sw1, 48_000)
            .rate(sw2, 96_000)
            .rate(sw3, 44_100);
        let mut deck = make(44_100);
        let rec = run(deck.as_mut(), &script, &Blocks::Cycle(vec![29, 43, 61, 83]));

        struct CardSegment<'a> {
            start: u64,
            end: u64,
            rate: u32,
            rise: u64,
            start_pos: u64,
            kicks: &'a [f64],
            label: &'static str,
        }
        let segments = [
            CardSegment {
                start: play_at,
                end: sw1,
                rate: 44_100,
                rise: s44,
                start_pos: 0,
                kicks: &kick_file[0..1],
                label: "card change 44.1k",
            },
            CardSegment {
                start: sw1,
                end: sw2,
                rate: 48_000,
                rise: s48,
                start_pos: pos1,
                kicks: &kick_file[1..3],
                label: "card change 44.1k->48k",
            },
            CardSegment {
                start: sw2,
                end: sw3,
                rate: 96_000,
                rise: s96,
                start_pos: pos2,
                kicks: &kick_file[3..5],
                label: "card change 48k->96k",
            },
            CardSegment {
                start: sw3,
                end: total,
                rate: 44_100,
                rise: s44,
                start_pos: pos3,
                kicks: &kick_file[5..7],
                label: "card change 96k->44.1k",
            },
        ];

        for seg in &segments {
            let (seg_start, seg_end, seg_rate, seg_s, seg_pos, seg_kicks, seg_label) =
                (seg.start, seg.end, seg.rate, seg.rise, seg.start_pos, seg.kicks, seg.label);
            let ratio = f64::from(RATE) / f64::from(seg_rate);
            let slice = &rec.sound[seg_start as usize..seg_end as usize];
            let found = measure::kicks(slice, seg_rate, 1.0);
            let mut seg_err = 0.0_f64;
            if found.len() != seg_kicks.len() {
                seg_err = f64::INFINITY;
            } else {
                for (k, &kf) in found.iter().zip(seg_kicks) {
                    let heard_start = kf - (k.at - seg_s as f64) * ratio;
                    seg_err = seg_err.max((heard_start - seg_pos as f64).abs());
                }
            }
            let mut clock_err = 0_u64;
            let mut made = 0_u64;
            for block in &rec.blocks {
                made += block.frames as u64;
                clock_err = clock_err.max(made.abs_diff(block.status.frame));
                let now = made;
                if now <= seg_start || now > seg_end || now >= total {
                    continue;
                }
                if block.status.state != State::Playing {
                    bad_state = true;
                    seg_err = f64::INFINITY;
                    continue;
                }
                if !block.status.position.is_finite() {
                    seg_err = f64::INFINITY;
                    continue;
                }
                let expected = if now < seg_start + seg_s {
                    seg_pos as f64
                } else {
                    seg_pos as f64 + (now - (seg_start + seg_s)) as f64 * ratio
                };
                seg_err = seg_err.max((block.status.position - expected).abs());
                if now >= seg_start + seg_s && found.len() == seg_kicks.len() {
                    let rel_now = (now - seg_start) as f64;
                    if let Some((k, &kf)) = found
                        .iter()
                        .zip(seg_kicks)
                        .min_by(|(ka, _), (kb, _)| (ka.at - rel_now).abs().total_cmp(&(kb.at - rel_now).abs()))
                    {
                        let heard_pos = kf + (rel_now - k.at) * ratio;
                        seg_err = seg_err.max((block.status.position - heard_pos).abs());
                    }
                }
            }
            worst_clock = worst_clock.max(clock_err);
            if seg_err > worst_err {
                worst_err = seg_err;
                worst_note = seg_label.to_string();
            }
        }
    }

    // Rule 24: streaming track with a deliberate decoding hole (same-rate and cross-rate).
    {
        let frames = tracks::places(0, 3 * CHUNK);
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&frames[..CHUNK]).expect("initial chunk fits");
        let mut pending = Some(writer);
        let s = frames_in(START_MS, RATE);
        let refill_at = 20_480_u64;
        let total = 40_000_u64;
        let expected_missing = refill_at - (CHUNK as u64 + s);
        let script = Script::new(total).press(0, Press::Load(loaded_track(track))).press(0, Press::Play);
        let mut deck = make(RATE);
        let rec = run_with(deck.as_mut(), &script, &Blocks::Same(128), &mut |out_frame| {
            if out_frame >= refill_at
                && let Some(mut w) = pending.take()
            {
                w.push(&frames[CHUNK..]).expect("remaining chunks fit");
                w.finish();
            }
        });
        let mut hole_err = 0.0_f64;
        let mut clock_err = 0_u64;
        let mut saw_missing = false;
        let mut made = 0_u64;
        for block in &rec.blocks {
            made += block.frames as u64;
            clock_err = clock_err.max(made.abs_diff(block.status.frame));
            let now = made;
            if now >= total {
                continue;
            }
            if block.status.state != State::Playing {
                bad_state = true;
                hole_err = f64::INFINITY;
                continue;
            }
            if !block.status.position.is_finite() {
                hole_err = f64::INFINITY;
                continue;
            }
            let expected = if now < s { 0.0 } else { (now - s) as f64 };
            hole_err = hole_err.max((block.status.position - expected).abs());
            if now >= refill_at + s {
                if block.status.missing == expected_missing {
                    saw_missing = true;
                } else {
                    hole_err = f64::INFINITY;
                }
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => {
                        hole_err = hole_err.max((heard as f64 - expected).abs());
                        hole_err = hole_err.max((block.status.position - heard as f64).abs());
                    }
                    None => hole_err = f64::INFINITY,
                }
            }
        }
        if !saw_missing {
            hole_err = f64::INFINITY;
        }
        worst_clock = worst_clock.max(clock_err);
        if hole_err > worst_err {
            worst_err = hole_err;
            worst_note = "after decode hole 44.1k".to_string();
        }
    }
    {
        // Cross-rate (48k -> 44.1k) streaming track with a kick before and after a decoding hole.
        let file_rate = 48_000_u32;
        let card_rate = RATE;
        let ratio = f64::from(file_rate) / f64::from(card_rate);
        let kick_file = [0.2 * f64::from(file_rate), 0.7 * f64::from(file_rate)];
        let frames = tracks::kicks(file_rate, 3 * CHUNK, &kick_file);
        let (mut writer, track) = Track::new(file_rate, None);
        writer.push(&frames[..CHUNK]).expect("initial chunk fits");
        let mut pending = Some(writer);
        let s = frames_in(START_MS, card_rate);
        let refill_at = 20_480_u64;
        let total = 40_000_u64;
        let script = Script::new(total).press(0, Press::Load(loaded_track(track))).press(0, Press::Play);
        let mut deck = make(card_rate);
        let rec = run_with(deck.as_mut(), &script, &Blocks::Same(128), &mut |out_frame| {
            if out_frame >= refill_at
                && let Some(mut w) = pending.take()
            {
                w.push(&frames[CHUNK..]).expect("remaining chunks fit");
                w.finish();
            }
        });
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        let mut hole_err = 0.0_f64;
        let mut clock_err = 0_u64;
        let mut saw_missing = false;
        if found.len() != kick_file.len() {
            hole_err = f64::INFINITY;
        } else {
            for (k, &kf) in found.iter().zip(&kick_file) {
                let expected_at = s as f64 + kf / ratio;
                hole_err = hole_err.max(((k.at - expected_at) * ratio).abs());
            }
        }
        let mut made = 0_u64;
        for block in &rec.blocks {
            made += block.frames as u64;
            clock_err = clock_err.max(made.abs_diff(block.status.frame));
            let now = made;
            if now >= total {
                continue;
            }
            if block.status.state != State::Playing {
                bad_state = true;
                hole_err = f64::INFINITY;
                continue;
            }
            if !block.status.position.is_finite() {
                hole_err = f64::INFINITY;
                continue;
            }
            let expected = if now < s { 0.0 } else { (now - s) as f64 * ratio };
            hole_err = hole_err.max((block.status.position - expected).abs());
            if now >= refill_at + s {
                if block.status.missing > 0 {
                    saw_missing = true;
                }
                if found.len() == kick_file.len() {
                    let heard_pos = kick_file[1] + (now as f64 - found[1].at) * ratio;
                    hole_err = hole_err.max((block.status.position - heard_pos).abs());
                }
            }
        }
        if !saw_missing {
            hole_err = f64::INFINITY;
        }
        worst_clock = worst_clock.max(clock_err);
        if hole_err > worst_err {
            worst_err = hole_err;
            worst_note = "after decode hole 48->44.1".to_string();
        }
    }

    if worst_clock > 0 {
        worst_err = worst_err.max(worst_clock as f64);
    }

    let ok = worst_clock == 0 && !bad_state && worst_err.is_finite() && worst_err < POSITION_LIMIT_FRAMES;
    let display = if worst_err.is_finite() { format!("{worst_err:.2} fr") } else { "FAILED".to_string() };
    let note = if worst_clock > 0 {
        format!("clock off by {worst_clock} fr")
    } else if bad_state {
        format!("wrong state ({worst_note})")
    } else {
        worst_note
    };

    RealMeasurement {
        key: "pos_frames",
        name: "Position",
        target: "<1 frame",
        value: worst_err.is_finite().then_some(worst_err),
        display,
        ok,
        info: false,
        time_dependent: false,
        note,
        baseline_values: if worst_err.is_finite() { vec![("pos_frames", worst_err)] } else { Vec::new() },
    }
}

/// Measure 2 (clicks): Play, Pause, Cue, holds, taps, stop-in-start, start-in-fall, 20 Cue/s,
/// at 44.1, 48 and 96 kHz plus 48->44.1 and 44.1->48 kHz.
pub(super) fn measure_clicks(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_db = f64::NEG_INFINITY;
    let mut worst_where = String::new();

    let pairs = [(44_100, 44_100), (48_000, 48_000), (96_000, 96_000), CROSS_RATES[0], CROSS_RATES[1]];

    for (file_rate, card_rate) in pairs {
        let r_card = u64::from(card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);

        // Soft 100 ms start removes the file edge at frame 0 (rule 8); everything after 100 ms is full-volume low_notes.
        let mut low_a = tracks::low_notes(file_rate, file_rate as usize * 4);
        soft_start(&mut low_a, (file_rate / 10) as usize);
        let track_a = Track::from_frames(file_rate, &low_a);

        let mut low_b = tracks::low_notes(file_rate, file_rate as usize * 3);
        low_b.rotate_left(file_rate as usize / 4);
        soft_start(&mut low_b, (file_rate / 10) as usize);
        let track_b = Track::from_frames(file_rate, &low_b);

        let scenarios: [(&str, Script); 5] = [
            ("play/pause", click_script_play_pause(&track_a, s, f, ms)),
            ("cue hold/tap", click_script_cue_hold_tap(&track_a, s, f, ms)),
            ("stop in start", click_script_stop_in_start(&track_a, s, f, ms)),
            ("start in fall", click_script_start_in_fall(&track_a, &track_b, s, f, ms)),
            ("20 cue/s", click_script_20_cue(&track_a, s, f, ms)),
        ];

        let tag = pair_label(file_rate, card_rate);
        for (label, script) in scenarios {
            let block_sizes: &[usize] =
                if matches!(label, "play/pause" | "cue hold/tap") { &[BLOCK, 128] } else { &[BLOCK] };
            for &blk in block_sizes {
                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(blk));
                let c = measure::click(&rec.sound, card_rate);
                let is_worse = c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db);
                if is_worse || worst_where.is_empty() {
                    worst_db = c.db;
                    let at_s = c.frame as f64 / r_card as f64;
                    worst_where = if blk == BLOCK {
                        format!("{tag} {label} @{at_s:.2}s")
                    } else {
                        format!("{tag} {label} {blk} @{at_s:.2}s")
                    };
                }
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

fn click_script_play_pause(track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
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
    script.frames = t + s + ms(120.0);
    script
}

fn click_script_cue_hold_tap(track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
    let mut script = Script::new(0).press(0, Press::Load(loaded_track(track.clone())));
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
    script = script
        .press(t, Press::CueDown)
        .press(t + ms(40.0), Press::Play)
        .press(t + ms(60.0), Press::CueUp)
        .press(t + ms(150.0), Press::CueDown)
        .press(t + ms(160.0), Press::CueUp);
    t += ms(150.0) + f + ms(30.0);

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

fn click_script_stop_in_start(track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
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
    track_a: &Arc<Track>,
    track_b: &Arc<Track>,
    s: u64,
    f: u64,
    ms: impl Fn(f64) -> u64,
) -> Script {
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
    script = script.press(t, Press::Play);
    for gap_ms in [0.5, 2.0, 5.0, 8.0] {
        let stop = t + s + ms(35.0);
        script = script.press_heard(stop, stop - ms(2.0), Press::Play);
        t = stop + ms(gap_ms);
        script = script.press(t, Press::Play);
    }
    let cue_stop = t + s + ms(40.0);
    script = script.press(cue_stop, Press::CueDown).press(cue_stop + ms(2.0), Press::CueUp);
    t = cue_stop + ms(4.0);
    for gap_ms in [1.0, 3.5, 7.0] {
        let up = t + ms(30.0);
        script = script.press(t, Press::CueDown).press(up, Press::CueUp);
        t = up + ms(gap_ms);
    }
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

fn click_script_20_cue(track: &Arc<Track>, s: u64, f: u64, ms: impl Fn(f64) -> u64) -> Script {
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
    for _ in 0..20 {
        script = script.press(t, Press::CueDown).press(t + ms(45.0), Press::CueUp);
        t += ms(50.0);
    }
    t += f + ms(30.0);
    for _ in 0..20 {
        script = script.press(t, Press::CueDown).press(t + ms(1.0), Press::CueUp);
        t += ms(50.0);
    }
    script.frames = t + f + ms(60.0);
    script
}

/// Residual energy dB of `got` against `expected`, computed independently per channel (worst side).
pub(super) fn stereo_residual_db(got: &[Frame], expected: &[Frame]) -> f64 {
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

/// Measure 3 (beat): kicks after multiple starts and a kick on the cue point, at 44.1, 48, 48->44.1 and 44.1->48 kHz.
pub(super) fn measure_beat(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut worst_beat_ms = 0.0_f64;
    let mut worst_level_db = 0.0_f64;
    let mut worst_shape_db = f64::NEG_INFINITY;
    let mut worst_attack_db = f64::NEG_INFINITY;
    let mut missed = false;
    let mut beat_note = String::new();
    let mut level_note = String::new();
    let mut shape_note = String::new();
    let mut attack_note = String::new();

    let pairs = [(44_100_u32, 44_100_u32), (48_000, 48_000), CROSS_RATES[0], CROSS_RATES[1]];

    for (file_rate, card_rate) in pairs {
        let r_file = u64::from(file_rate);
        let r_file_f = f64::from(file_rate);
        let r_card_f = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        // Part A: 6 kicks across 3 starts (Play from 0, Play from 1.35 s, Cue preview from 2.35 s).
        let kick_at_file: Vec<f64> = (1..=6).map(|i| i as f64 * 0.5 * r_file_f).collect();
        let kick_frames = tracks::kicks(file_rate, (r_file * 4) as usize, &kick_at_file);
        let kick_track = Track::from_frames(file_rate, &kick_frames);

        let t1 = 1_000_u64;
        let heard1 = t1 + s + ms(1350.0);
        let stop1 = heard1 + 256;

        let t2 = stop1 + f + ms(100.0);
        let heard2 = t2 + s + ms(1000.0);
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

        let mut deck_a = make(card_rate);
        let rec_a = run(deck_a.as_mut(), &script_a, &Blocks::Same(BLOCK));
        let expected_a = [
            (t1 + s) as f64 + 0.5 * r_card_f,
            (t1 + s) as f64 + 1.0 * r_card_f,
            (t2 + s) as f64 + 0.15 * r_card_f,
            (t2 + s) as f64 + 0.65 * r_card_f,
            (t3 + s) as f64 + 0.15 * r_card_f,
            (t3 + s) as f64 + 0.65 * r_card_f,
        ];

        let found_a = measure::kicks(&rec_a.sound, card_rate, 1.0);
        if found_a.len() != expected_a.len() {
            missed = true;
            beat_note = format!("{tag} found {}/{} kicks", found_a.len(), expected_a.len());
        } else {
            for (k, &exp) in found_a.iter().zip(&expected_a) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / r_card_f * 1000.0;
                if err_ms >= worst_beat_ms || beat_note.is_empty() {
                    worst_beat_ms = err_ms;
                    beat_note = format!("{tag} after start");
                }
                if k.db.abs() >= worst_level_db || level_note.is_empty() {
                    worst_level_db = k.db.abs();
                    level_note = format!("{tag} both sides");
                }
                if k.rest >= worst_shape_db || shape_note.is_empty() {
                    worst_shape_db = k.rest;
                    shape_note = format!("{tag} after start");
                }
            }
        }

        // Part B: Kick sitting directly on the cue point (1.0 s into the file), started 3 times.
        let cue_pos_file = r_file;
        let cue_kicks =
            tracks::kicks(file_rate, (r_file * 3) as usize, &[cue_pos_file as f64, (cue_pos_file + r_file / 2) as f64]);
        let cue_track = Track::from_frames(file_rate, &cue_kicks);

        let b0 = 200_u64;
        let b_heard = b0 + s + u64::from(card_rate);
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

        let mut deck_b = make(card_rate);
        let rec_b = run(deck_b.as_mut(), &script_b, &Blocks::Same(BLOCK));

        let kick_len = ms(200.0) as usize;
        let attack_len = ms(5.0) as usize;
        let ref_kick: Vec<Frame> = if file_rate == card_rate {
            cue_kicks[cue_pos_file as usize..cue_pos_file as usize + kick_len].to_vec()
        } else {
            tracks::kicks(card_rate, kick_len, &[0.0])
        };

        for (idx, &start_at) in [c1, c2, c3].iter().enumerate() {
            let from = (start_at + s) as usize;
            let got_kick = &rec_b.sound[from..from + kick_len];
            let full_db = stereo_residual_db(got_kick, &ref_kick);
            let atk_db = stereo_residual_db(&got_kick[..attack_len], &ref_kick[..attack_len]);
            let db = full_db.max(atk_db);
            if db >= worst_attack_db || attack_note.is_empty() {
                worst_attack_db = db;
                attack_note = if db.is_infinite() && db.is_sign_negative() {
                    "exact match".to_string()
                } else {
                    format!("{tag} cue #{}", idx + 1)
                };
            }

            let slice_from = start_at.saturating_sub(ms(20.0)) as usize;
            let slice_to = (start_at + s + ms(300.0)) as usize;
            let found_c = measure::kicks(&rec_b.sound[slice_from..slice_to], card_rate, 1.0);
            let exp_local = (start_at + s - slice_from as u64) as f64;
            if found_c.len() != 1 {
                missed = true;
                beat_note = format!("{tag} cue #{} missed", idx + 1);
            } else {
                let k = found_c[0];
                let err_ms = ((k.at - exp_local).abs() + k.apart / 2.0) / r_card_f * 1000.0;
                if err_ms >= worst_beat_ms {
                    worst_beat_ms = err_ms;
                    beat_note = format!("{tag} on cue");
                }
                if k.db.abs() >= worst_level_db {
                    worst_level_db = k.db.abs();
                    level_note = format!("{tag} on cue");
                }
                if k.rest >= worst_shape_db {
                    worst_shape_db = k.rest;
                    shape_note = format!("{tag} on cue");
                }
            }
        }
    }

    // Check every remaining rate pair used anywhere in the report so inter-channel skew or inversion cannot hide.
    for (file_rate, card_rate) in EXTRA_BEAT_PAIRS {
        let r_file_f = f64::from(file_rate);
        let r_card_f = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let tag = pair_label(file_rate, card_rate);

        let kick_at_file = [0.3 * r_file_f, 0.8 * r_file_f];
        let kick_frames = tracks::kicks(file_rate, (1.2 * r_file_f).ceil() as usize, &kick_at_file);
        let track = Track::from_frames(file_rate, &kick_frames);

        let t1 = 100_u64;
        let total = t1 + s + (1.1 * r_card_f).ceil() as u64;
        let script = Script::new(total).press(0, Press::Load(loaded_track(track))).press(t1, Press::Play);
        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

        let expected = [(t1 + s) as f64 + 0.3 * r_card_f, (t1 + s) as f64 + 0.8 * r_card_f];
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        if found.len() != expected.len() {
            missed = true;
            beat_note = format!("{tag} found {}/{}", found.len(), expected.len());
        } else {
            for (k, &exp) in found.iter().zip(&expected) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / r_card_f * 1000.0;
                if err_ms >= worst_beat_ms {
                    worst_beat_ms = err_ms;
                    beat_note = format!("{tag} kicks");
                }
                if k.db.abs() >= worst_level_db {
                    worst_level_db = k.db.abs();
                    level_note = format!("{tag} both sides");
                }
                if k.rest >= worst_shape_db {
                    worst_shape_db = k.rest;
                    shape_note = format!("{tag} kicks");
                }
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
            note: level_note,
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
            note: shape_note,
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

/// Checks stereo level balance and exact 90-degree quadrature of `tracks::note` (`L = A sin`, `R = -A cos`),
/// catching channel drops, mono mixes, polarity flips, swaps and inter-channel delays.
pub(super) fn stereo_tone_integrity_ok(slice: &[Frame], card_rate: u32, hz: f64, expected_peak: f64) -> bool {
    if slice.len() < 16 {
        return false;
    }
    let omega = std::f64::consts::TAU * hz / f64::from(card_rate);
    let (d_sin, d_cos) = omega.sin_cos();
    let mut sin_t = 0.0_f64;
    let mut cos_t = 1.0_f64;
    let mut re = [0.0_f64; 2];
    let mut im = [0.0_f64; 2];
    let mut sum_ll = 0.0_f64;
    let mut sum_rr = 0.0_f64;

    for (i, &[l, r]) in slice.iter().enumerate() {
        if !l.is_finite() || !r.is_finite() {
            return false;
        }
        if i.is_multiple_of(2048) {
            (sin_t, cos_t) = (omega * i as f64).sin_cos();
        }
        let lf = f64::from(l);
        let rf = f64::from(r);
        sum_ll += lf * lf;
        sum_rr += rf * rf;
        re[0] += lf * cos_t;
        im[0] += lf * sin_t;
        re[1] += rf * cos_t;
        im[1] += rf * sin_t;

        let next_s = sin_t * d_cos + cos_t * d_sin;
        let next_c = cos_t * d_cos - sin_t * d_sin;
        sin_t = next_s;
        cos_t = next_c;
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
    let dot = re[0] * re[1] + im[0] * im[1];
    let cross = re[0] * im[1] - im[0] * re[1];
    if dot == 0.0 && cross == 0.0 {
        return false;
    }
    dot.atan2(cross).abs() <= STEREO_PHASE_TOL_RAD
}

/// Measure 4 (pitch, speed and noise): all 15 `(file_rate, card_rate)` pairs with 440 Hz and 4993 Hz pure notes,
/// plus live `set_rate` changes (`44.1k -> 48k -> 96k`) while playing.
pub(super) fn measure_pitch_speed_noise(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    const LEVEL: f64 = 0.9;
    // 4993 Hz is prime, so no integer-millisecond inter-channel delay lands on an exact whole number of cycles.
    let tones: [(f64, f64, &str); 2] = [(440.0, 1.0, "440Hz"), (4_993.0, 0.6, "4993Hz")];

    let mut worst_pitch_cents = 0.0_f64;
    let mut worst_speed_pct = 0.0_f64;
    let mut worst_noise_db = f64::NEG_INFINITY;
    let mut pitch_missing = false;
    let mut noise_missing = false;
    let mut pitch_where = String::new();
    let mut speed_where = String::new();
    let mut noise_where = String::new();

    let mut judge_slice = |slice: &[Frame], card_rate: u32, hz: f64, pair: &str| {
        if !stereo_tone_integrity_ok(slice, card_rate, hz, LEVEL) {
            noise_missing = false;
            worst_noise_db = worst_noise_db.max(0.0);
            noise_where = format!("{pair} L/R bad");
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
                        pitch_where = pair.to_string();
                    }
                    if spd >= worst_speed_pct || speed_where.is_empty() {
                        worst_speed_pct = spd;
                        speed_where = pair.to_string();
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
                    if db.is_nan() || (!worst_noise_db.is_nan() && db >= worst_noise_db) || noise_where.is_empty() {
                        worst_noise_db = db;
                        noise_where = pair.to_string();
                    }
                }
                None => {
                    noise_missing = true;
                    noise_where = format!("no tone {pair}");
                }
            }
        }
    };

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
                judge_slice(slice, card_rate, hz, &pair);
            }
        }
    }

    // Rule 26: switching the card rate while playing must keep exact pitch, speed, noise and stereo phase.
    {
        let note_44k = Track::from_frames(44_100, &tracks::note(44_100, 44_100 * 3, 440.0, LEVEL));
        let switch_48 = 100 + frames_in(START_MS, 44_100) + frames_in(200.0, 44_100);
        let settle_48 = frames_in(START_MS, 48_000) + frames_in(60.0, 48_000);
        let len_48 = frames_in(600.0, 48_000);
        let switch_96 = switch_48 + settle_48 + len_48 + frames_in(10.0, 48_000);
        let settle_96 = frames_in(START_MS, 96_000) + frames_in(60.0, 96_000);
        let len_96 = frames_in(600.0, 96_000);
        let total = switch_96 + settle_96 + len_96 + frames_in(10.0, 96_000);

        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(note_44k)))
            .press(100, Press::Play)
            .rate(switch_48, 48_000)
            .rate(switch_96, 96_000);
        let mut deck = make(44_100);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

        let s48 = &rec.sound[(switch_48 + settle_48) as usize..(switch_48 + settle_48 + len_48) as usize];
        judge_slice(s48, 48_000, 440.0, "set_rate 48k");
        let s96 = &rec.sound[(switch_96 + settle_96) as usize..(switch_96 + settle_96 + len_96) as usize];
        judge_slice(s96, 96_000, 440.0, "set_rate 96k");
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

/// Measure 5 (press to sound): from `at` to the first frame at full strength, over many presses, block sizes,
/// same-rate pairs (44.1, 48, 96 kHz) and cross-rate pairs (48->44.1, 44.1->48 kHz).
pub(super) fn measure_press_to_sound(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let patterns = [
        Blocks::Same(1),
        Blocks::Same(64),
        Blocks::Same(127),
        Blocks::Same(128),
        Blocks::Same(256),
        Blocks::Same(512),
        Blocks::Cycle(vec![1, 64, 127, 128, 256, 512, 37]),
    ];

    let mut min_ms = f64::INFINITY;
    let mut max_ms = f64::NEG_INFINITY;
    let mut worst_dev_ms = -1.0_f64;
    let mut worst_pair = String::new();
    let mut missed = false;
    let mut wrong_frame = false;
    let mut block_diff = false;
    let mut checked = 0_usize;

    let mut record = |delay_ms: f64, tag: &str| {
        min_ms = min_ms.min(delay_ms);
        max_ms = max_ms.max(delay_ms);
        let dev = (delay_ms - START_MS).abs();
        if dev > worst_dev_ms {
            worst_dev_ms = dev;
            worst_pair = tag.to_string();
        }
    };

    // Same-rate pairs: `tracks::places` identifies the exact first full-strength frame bit for bit.
    for rate in CARD_RATES {
        let r = u64::from(rate);
        let r_f = f64::from(rate);
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);
        let tag = rate_label(rate);

        let frames = tracks::places(0, (r * 2) as usize);
        let track = Track::from_frames(rate, &frames);

        let t1 = 103_u64;
        let m1 = 10_000_u64;
        let heard1 = t1 + s + m1;
        let stop1 = heard1 + 200;

        let t2 = ((stop1 + f + 500) / 512 + 1) * 512 + 511;
        let m2 = m1 + 6_000;
        let heard2 = t2 + s + 6_000;
        let stop2 = heard2 + 200;
        let cue_set = stop2 + f + 300;

        let t3 = ((cue_set + 300) / 512 + 1) * 512;
        let up3 = t3 + s + 2_000;

        let t4 = ((up3 + f + 300) / 256 + 1) * 256 + 127;
        let up4 = t4 + s + 2_000;

        let t5 = ((up4 + f + 300) / 64 + 1) * 64 + 63;
        let cue_stop5 = t5 + s + 2_000;

        let t6 = ((cue_stop5 + f + 300) / 256 + 1) * 256 + 255;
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

            let search_cap = (r / 20) as usize;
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
                        record(off as f64 / r_f * 1000.0, tag);
                    }
                    None => missed = true,
                }
            }
        }
    }

    // Cross-rate pairs (48->44.1 and 44.1->48): place a kick right at each start position and measure its onset.
    for (file_rate, card_rate) in CROSS_RATES {
        let r_card_f = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        // Kicks at 0.0 s, 0.5 s and 1.0 s (exact whole frames at both 44.1 and 48 kHz), with 300 ms silence between.
        let k_file = [0.0_f64, 0.5 * f64::from(file_rate), 1.0 * f64::from(file_rate)];
        let kick_frames = tracks::kicks(file_rate, (u64::from(file_rate) * 2) as usize, &k_file);
        let track = Track::from_frames(file_rate, &kick_frames);

        let t1 = 103_u64;
        let heard1 = t1 + s + ms(500.0);
        let stop1 = heard1 + 200;

        let t2 = ((stop1 + f + ms(250.0)) / 512 + 1) * 512 + 511;
        let heard2 = t2 + s + ms(500.0);
        let stop2 = heard2 + 200;
        let cue_set = stop2 + f + ms(250.0);

        let t3 = ((cue_set + 300) / 512 + 1) * 512;
        let up3 = t3 + s + ms(260.0);

        let t4 = ((up3 + f + ms(60.0)) / 256 + 1) * 256 + 127;
        let up4 = t4 + s + ms(260.0);

        let t5 = ((up4 + f + ms(60.0)) / 64 + 1) * 64 + 63;
        let cue_stop5 = t5 + s + ms(260.0);

        let t6 = ((cue_stop5 + f + ms(60.0)) / 256 + 1) * 256 + 255;
        let total = t6 + s + ms(280.0);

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

        let starts = [t1, t2, t3, t4, t5, t6];
        let mut ref_sound: Option<Vec<Frame>> = None;

        for blocks in &patterns {
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, blocks);
            let same_as_ref = match &ref_sound {
                Some(expected) if rec.sound == *expected => true,
                Some(_) => {
                    block_diff = true;
                    false
                }
                None => {
                    ref_sound = Some(rec.sound.clone());
                    false
                }
            };
            if same_as_ref {
                checked += starts.len();
                continue;
            }
            let win_len = ms(250.0) as usize;
            for &at in &starts {
                checked += 1;
                let from = at as usize;
                let to = (from + win_len).min(rec.sound.len());
                let found = measure::kicks(&rec.sound[from..to], card_rate, 1.0);
                if let Some(k) = found.first() {
                    let lo = (k.at - k.apart / 2.0) / r_card_f * 1000.0;
                    let hi = (k.at + k.apart / 2.0) / r_card_f * 1000.0;
                    record(lo, &tag);
                    record(hi, &tag);
                } else {
                    missed = true;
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
        format!("{worst_pair} (+card,1blk,1ms)")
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

struct SteadyExpectation {
    /// Output frame where the steady play/preview started (`play_or_cue_at + S`).
    origin_out: u64,
    /// Track frame at `origin_out` (0 for play from start, or `cue` for a Cue preview).
    start_pos: u64,
}

#[derive(Clone, Copy)]
struct StopFall {
    /// Output frame where the stopping press takes effect (`at`).
    stop_at: u64,
    /// Output frame where `start_pos` began sounding (`play_or_cue_at + S`).
    origin_out: u64,
    /// Track frame at `origin_out`.
    start_pos: u64,
    /// Whether the stopping voice is `track_96k` (otherwise `track_44k`).
    is_96k: bool,
    /// Stop checking at this output frame (either before the next start or `stop_at + F + 256`).
    check_until: u64,
}

struct TimedScript {
    blocks: usize,
    presses: Vec<LabeledPress>,
    sections: Vec<Section>,
    /// For steady `Music44` / `Music96` blocks, the output frame where `start_pos` began.
    origins: Vec<Option<SteadyExpectation>>,
    /// Every isolated stop fall across the 10-minute script (sorted by `stop_at`).
    falls: Vec<StopFall>,
    rise_f: Box<[f32]>,
    track_44k: Arc<Track>,
    track_96k: Arc<Track>,
    piece_len: u64,
}

fn build_ten_minute_script() -> TimedScript {
    let rate = RATE;
    let r = u64::from(rate);
    let s = frames_in(START_MS, rate);
    let f = frames_in(STOP_MS, rate);
    let ms = |t: f64| frames_in(t, rate);

    let piece_len = (CHUNK * 2) as u64;
    let low44_piece = tracks::low_notes(44_100, piece_len as usize);
    let low96_piece = tracks::low_notes(96_000, piece_len as usize);
    let sil_piece = vec![SILENCE; CHUNK];

    let track_44k = Track::repeating(44_100, &low44_piece, 900);
    let track_96k = Track::repeating(96_000, &low96_piece, 1900);
    let silence_44k = Track::repeating(44_100, &sil_piece, 900);
    let silence_96k = Track::repeating(96_000, &sil_piece, 1900);

    // 10 minutes at 44.1 kHz rounded up to full 256-frame blocks (103_360 blocks = 26_460_160 frames).
    let total_blocks = (10 * 60 * r).div_ceil(BLOCK as u64) as usize;
    let mut sections = vec![Section::Hard; total_blocks];
    let mut origins: Vec<Option<SteadyExpectation>> = (0..total_blocks).map(|_| None).collect();
    let mut presses: Vec<LabeledPress> = Vec::new();
    let mut falls: Vec<StopFall> = Vec::new();

    let mut push = |at: u64, heard: u64, press: Press, label: &'static str| {
        presses.push(LabeledPress { stamped: Stamped { press, at, heard }, label });
    };
    let mut mark_blocks = |b0: usize, b1: usize, kind: Section, exp: Option<SteadyExpectation>| {
        let end = b1.min(total_blocks);
        for b in b0..end {
            sections[b] = kind;
            origins[b] = exp.as_ref().map(|e| SteadyExpectation { origin_out: e.origin_out, start_pos: e.start_pos });
        }
    };
    let sec_blocks = |from_s: u64, to_s: u64| {
        (((from_s + 1) * r / BLOCK as u64) as usize, (to_s.saturating_sub(1) * r / BLOCK as u64) as usize)
    };

    // 0:00 - 1:30: steady 44.1 kHz music.
    push(0, 0, Press::Load(loaded_track(track_44k.clone())), "load 44.1k");
    push(100, 100, Press::Play, "play 44.1k");
    let (b0, b1) = sec_blocks(0, 90);
    mark_blocks(b0, b1, Section::Music44, Some(SteadyExpectation { origin_out: 100 + s, start_pos: 0 }));

    // 1:30 - 2:30: paused silence after a 44.1 kHz fade-out (load #1).
    let p_pause1 = 90 * r;
    push(p_pause1, p_pause1 - 256, Press::Play, "pause 44.1k");
    falls.push(StopFall {
        stop_at: p_pause1,
        origin_out: 100 + s,
        start_pos: 0,
        is_96k: false,
        check_until: p_pause1 + f + 256,
    });
    let (b0, b1) = sec_blocks(90, 150);
    mark_blocks(b0, b1, Section::PausedSilence, None);

    // 2:30 - 3:15: playing a 44.1 kHz silent track (load #2).
    let t_s44 = 150 * r;
    push(t_s44, t_s44, Press::Load(loaded_track(silence_44k)), "load 44.1k sil");
    push(t_s44 + 64, t_s44 + 64, Press::Play, "play 44.1k sil");
    let (b0, b1) = sec_blocks(150, 195);
    mark_blocks(b0, b1, Section::Silence44, None);

    // 3:15 - 4:00: reloaded 44.1 kHz Cue preview (checked for exact sound) + hard burst (20 Cue/s, 8 starts, loads).
    let mut t = 195 * r;
    push(t, t, Press::Load(loaded_track(track_44k.clone())), "load 44.1k");
    push(t + 64, t + 64, Press::Play, "play 44.1k");
    let cue_pos_44 = ms(500.0);
    let pause_mid_heard = t + 64 + s + cue_pos_44;
    let pause_mid = pause_mid_heard + 200;
    push(pause_mid, pause_mid_heard, Press::Play, "pause 44.1k");
    falls.push(StopFall {
        stop_at: pause_mid,
        origin_out: t + 64 + s,
        start_pos: 0,
        is_96k: false,
        check_until: pause_mid + f + 256,
    });
    let cue_set = pause_mid + f + ms(20.0);
    push(cue_set, cue_set, Press::CueDown, "set cue 44.1k");
    push(cue_set + 10, cue_set + 10, Press::CueUp, "set cue 44.1k");
    // Hold Cue for 2 seconds after reloading so preview sound is checked frame-by-frame.
    let prev44_down = cue_set + ms(30.0);
    let prev44_up = prev44_down + s + 2 * r;
    push(prev44_down, prev44_down, Press::CueDown, "preview 44.1k");
    push(prev44_up, prev44_up, Press::CueUp, "preview 44.1k");
    falls.push(StopFall {
        stop_at: prev44_up,
        origin_out: prev44_down + s,
        start_pos: cue_pos_44,
        is_96k: false,
        check_until: prev44_up + f + 256,
    });
    mark_blocks(
        (prev44_down + s + ms(40.0)).div_ceil(BLOCK as u64) as usize,
        (prev44_up.saturating_sub(ms(10.0)) / BLOCK as u64) as usize,
        Section::Music44,
        Some(SteadyExpectation { origin_out: prev44_down + s, start_pos: cue_pos_44 }),
    );
    t = prev44_up + f + ms(30.0);
    for idx in 0..20 {
        let up = t + ms(42.0);
        push(t, t, Press::CueDown, "20 cue/s 44.1k");
        push(up, up, Press::CueUp, "20 cue/s 44.1k");
        let until = if idx == 19 { up + f + 256 } else { t + ms(50.0) };
        falls.push(StopFall {
            stop_at: up,
            origin_out: t + s,
            start_pos: cue_pos_44,
            is_96k: false,
            check_until: until,
        });
        t += ms(50.0);
    }
    let burst44 = (t / BLOCK as u64 + 4) * BLOCK as u64;
    for i in 0..8_u64 {
        let a = burst44 + i * 28;
        push(a, a, Press::CueDown, "8 starts 44.1k");
        push(a + 14, a + 14, Press::CueUp, "8 starts 44.1k");
    }
    t = burst44 + BLOCK as u64 + f + ms(30.0);
    let mut last_44_play = 0_u64;
    for _ in 0..4 {
        push(t, t, Press::Load(loaded_track(track_44k.clone())), "reload 44.1k");
        push(t + 16, t + 16, Press::Play, "play after load");
        last_44_play = t + 16;
        t += ms(120.0);
    }
    let pause_load7 = t;
    push(pause_load7, pause_load7 - 64, Press::Play, "pause load #7");
    falls.push(StopFall {
        stop_at: pause_load7,
        origin_out: last_44_play + s,
        start_pos: 0,
        is_96k: false,
        check_until: pause_load7 + f + 256,
    });

    // 44.1 kHz loop stress + verified steady loop (still inside 3:15 - 4:00, before load #8 at 4:00).
    {
        let paused_44 = (pause_load7 - 64) - (last_44_play + s);
        let lp_play = pause_load7 + f + ms(30.0);
        let lp_origin = lp_play + s;
        let lp_in_off = ms(200.0);
        let lp_len = 22_050_u64; // 0.5 s exact
        let lp_start = paused_44 + lp_in_off;
        let lp_in = lp_origin + lp_in_off;
        let lp_out = lp_in + lp_len;
        let blen = (LOOP_MS * f64::from(rate) / 1000.0).floor() as u64;
        push(lp_play, lp_play, Press::Play, "play loop 44.1k");
        push(lp_in, lp_in, Press::LoopIn, "loop in 44.1k");
        push(lp_out, lp_out, Press::LoopOut, "loop out 44.1k");
        for lap in 2..=5_u64 {
            let j = lp_in + lap * lp_len;
            let next_j = j + lp_len;
            let b0 = (j + ms(2.0)).div_ceil(BLOCK as u64) as usize;
            let b1 = (next_j.saturating_sub(blen + ms(2.0)) / BLOCK as u64) as usize;
            mark_blocks(b0, b1, Section::Music44, Some(SteadyExpectation { origin_out: j, start_pos: lp_start }));
        }
        let lp_exit = lp_in + 6 * lp_len + ms(10.0);
        push(lp_exit, lp_exit, Press::LoopExit, "loop exit 44.1k");

        // 20 presses of Loop out and Exit in 1 second (44.1 kHz).
        let mut lt = lp_exit + ms(80.0);
        for _ in 0..20 {
            push(lt, lt, Press::LoopIn, "20 loop/s 44.1k");
            push(lt + ms(25.0), lt + ms(25.0), Press::LoopOut, "20 loop/s 44.1k");
            push(lt + ms(40.0), lt + ms(40.0), Press::LoopExit, "20 loop/s 44.1k");
            lt += ms(50.0);
        }

        // 10 ms loop running for 1 second (100 laps at 44.1 kHz).
        lt += ms(80.0);
        push(lt, lt, Press::LoopIn, "10ms loop 44.1k");
        push(lt + 441, lt + 441, Press::LoopOut, "10ms loop 44.1k");
        lt += r;
        push(lt, lt, Press::LoopExit, "10ms loop 44.1k");

        // 8 stops in one 256-frame block during a blend (44.1 kHz): cue sits 3 ms before loop end, so every CueDown
        // immediately begins a blend and CueUp 14 frames later stops the blending voice (rules 31 & 35).
        lt += ms(80.0);
        let b_in = lt;
        let b_out = b_in + ms(200.0);
        let b_pause = b_out + ms(197.0);
        let b_cue = b_pause + f + ms(20.0);
        push(b_in, b_in, Press::LoopIn, "blend burst 44.1k");
        push(b_out, b_out, Press::LoopOut, "blend burst 44.1k");
        push(b_pause, b_pause, Press::Play, "blend burst 44.1k");
        push(b_cue, b_cue, Press::CueDown, "blend burst 44.1k");
        push(b_cue + 10, b_cue + 10, Press::CueUp, "blend burst 44.1k");
        let burst_blend44 = ((b_cue + ms(30.0)) / BLOCK as u64 + 4) * BLOCK as u64;
        for i in 0..8_u64 {
            let a = burst_blend44 + i * 28;
            push(a, a, Press::CueDown, "8 blend stops 44k");
            push(a + 14, a + 14, Press::CueUp, "8 blend stops 44k");
        }
        let b_end = burst_blend44 + BLOCK as u64 + f + ms(20.0);
        push(b_end, b_end, Press::LoopExit, "blend burst 44.1k");
    }

    // 4:00 - 6:00: steady 96 kHz file on 44.1 kHz card (load #8).
    let t_96 = 240 * r;
    let origin_96 = t_96 + 64 + s;
    push(t_96, t_96, Press::Load(loaded_track(track_96k.clone())), "load 96k");
    push(t_96 + 64, t_96 + 64, Press::Play, "play 96k");
    let (b0, b1) = sec_blocks(240, 359);
    mark_blocks(b0, b1, Section::Music96, Some(SteadyExpectation { origin_out: origin_96, start_pos: 0 }));

    // 6:00 - 6:45: 96 kHz Cue preview (checked within 0.0001) + hard burst (20 Cue/s, 8 starts, loads).
    // 119 s is an exact integer number of frames at both 44.1 kHz and 96 kHz (`119 * 96_000`), avoiding rounding ties.
    let cue_pos_96 = 119 * 96_000_u64;
    let pause96_heard = origin_96 + 119 * r;
    let pause96_at = pause96_heard + 256;
    push(pause96_at, pause96_heard, Press::Play, "pause 96k");
    falls.push(StopFall {
        stop_at: pause96_at,
        origin_out: origin_96,
        start_pos: 0,
        is_96k: true,
        check_until: pause96_at + f + 256,
    });
    let cue_set96 = pause96_at + f + ms(20.0);
    push(cue_set96, cue_set96, Press::CueDown, "set cue 96k");
    push(cue_set96 + 10, cue_set96 + 10, Press::CueUp, "set cue 96k");
    let prev96_down = cue_set96 + ms(30.0);
    let prev96_up = prev96_down + s + 2 * r;
    push(prev96_down, prev96_down, Press::CueDown, "preview 96k");
    push(prev96_up, prev96_up, Press::CueUp, "preview 96k");
    falls.push(StopFall {
        stop_at: prev96_up,
        origin_out: prev96_down + s,
        start_pos: cue_pos_96,
        is_96k: true,
        check_until: prev96_up + f + 256,
    });
    mark_blocks(
        (prev96_down + s + ms(40.0)).div_ceil(BLOCK as u64) as usize,
        (prev96_up.saturating_sub(ms(10.0)) / BLOCK as u64) as usize,
        Section::Music96,
        Some(SteadyExpectation { origin_out: prev96_down + s, start_pos: cue_pos_96 }),
    );
    t = prev96_up + f + ms(30.0);
    for idx in 0..20 {
        let up = t + ms(42.0);
        push(t, t, Press::CueDown, "20 cue/s 96k");
        push(up, up, Press::CueUp, "20 cue/s 96k");
        let until = if idx == 19 { up + f + 256 } else { t + ms(50.0) };
        falls.push(StopFall {
            stop_at: up,
            origin_out: t + s,
            start_pos: cue_pos_96,
            is_96k: true,
            check_until: until,
        });
        t += ms(50.0);
    }
    let burst96 = (t / BLOCK as u64 + 4) * BLOCK as u64;
    for i in 0..8_u64 {
        let a = burst96 + i * 28;
        push(a, a, Press::CueDown, "8 starts 96k");
        push(a + 14, a + 14, Press::CueUp, "8 starts 96k");
    }
    t = burst96 + BLOCK as u64 + f + ms(30.0);

    // 96 kHz loop stress + verified steady loop (before the 4 hot reloads so load #12 at 6:45 stays intact).
    {
        let lp_play = t;
        let lp_origin = lp_play + s;
        // 0.2 s and 0.5 s are exact whole frames at both 44.1 kHz (8_820, 22_050) and 96 kHz (19_200, 48_000).
        let lp_in_off_card = 8_820_u64;
        let lp_in_off_file = 19_200_u64;
        let lp_len_card = 22_050_u64;
        let lp_start = cue_pos_96 + lp_in_off_file;
        let lp_in = lp_origin + lp_in_off_card;
        let lp_out = lp_in + lp_len_card;
        let blen = (LOOP_MS * f64::from(rate) / 1000.0).floor() as u64;
        push(lp_play, lp_play, Press::Play, "play loop 96k");
        push(lp_in, lp_in, Press::LoopIn, "loop in 96k");
        push(lp_out, lp_out, Press::LoopOut, "loop out 96k");
        for lap in 2..=5_u64 {
            let j = lp_in + lap * lp_len_card;
            let next_j = j + lp_len_card;
            let b0 = (j + ms(4.0)).div_ceil(BLOCK as u64) as usize;
            let b1 = (next_j.saturating_sub(blen + ms(4.0)) / BLOCK as u64) as usize;
            mark_blocks(b0, b1, Section::Music96, Some(SteadyExpectation { origin_out: j, start_pos: lp_start }));
        }
        let lp_exit = lp_in + 6 * lp_len_card + ms(10.0);
        push(lp_exit, lp_exit, Press::LoopExit, "loop exit 96k");

        // 20 presses of Loop out and Exit in 1 second (96 kHz).
        let mut lt = lp_exit + ms(80.0);
        for _ in 0..20 {
            push(lt, lt, Press::LoopIn, "20 loop/s 96k");
            push(lt + ms(25.0), lt + ms(25.0), Press::LoopOut, "20 loop/s 96k");
            push(lt + ms(40.0), lt + ms(40.0), Press::LoopExit, "20 loop/s 96k");
            lt += ms(50.0);
        }

        // 10 ms loop running for 1 second (441 card frames = 960 file frames exact at 96 kHz).
        lt += ms(80.0);
        push(lt, lt, Press::LoopIn, "10ms loop 96k");
        push(lt + 441, lt + 441, Press::LoopOut, "10ms loop 96k");
        lt += r;
        push(lt, lt, Press::LoopExit, "10ms loop 96k");

        // 8 stops in one 256-frame block during a blend at +16% on 96 kHz -> 44.1 kHz (step-3 worst case).
        lt += ms(80.0);
        push(lt, lt, Press::Tempo(TEMPO_MAX), "+16% 96k blend");
        lt += ms(30.0);
        let b_in = lt;
        let b_out = b_in + ms(200.0);
        let b_pause = b_out + ms(197.0);
        let b_cue = b_pause + f + ms(20.0);
        push(b_in, b_in, Press::LoopIn, "blend burst 96k");
        push(b_out, b_out, Press::LoopOut, "blend burst 96k");
        push(b_pause, b_pause, Press::Play, "blend burst 96k");
        push(b_cue, b_cue, Press::CueDown, "blend burst 96k");
        push(b_cue + 10, b_cue + 10, Press::CueUp, "blend burst 96k");
        let burst_blend96 = ((b_cue + ms(30.0)) / BLOCK as u64 + 4) * BLOCK as u64;
        for i in 0..8_u64 {
            let a = burst_blend96 + i * 28;
            push(a, a, Press::CueDown, "8 blend stops 96k+16");
            push(a + 14, a + 14, Press::CueUp, "8 blend stops 96k+16");
        }
        t = burst_blend96 + BLOCK as u64 + f + ms(30.0);
        push(t - ms(15.0), t - ms(15.0), Press::LoopExit, "blend burst 96k");
        push(t - ms(10.0), t - ms(10.0), Press::Tempo(0.0), "tempo 0%");
    }

    let mut last_96_play = 0_u64;
    for i in 0..4 {
        let next = if i % 2 == 0 { track_44k.clone() } else { track_96k.clone() };
        let lbl = if i % 2 == 0 { "load 44.1k hot" } else { "load 96k hot" };
        push(t, t, Press::Load(loaded_track(next)), lbl);
        push(t + 16, t + 16, Press::Play, lbl);
        last_96_play = t + 16;
        t += ms(120.0);
    }

    // 6:45 - 7:30: paused silence after 96 kHz playback (load #12, past 8 loads).
    let mut p_pause96 = 405 * r;
    let stop_pos_96 = ((u128::from(p_pause96 - (last_96_play + s)) * 96_000 / u128::from(r)) as u64) % piece_len;
    if stop_pos_96 < 1_500 || stop_pos_96 + 1_500 >= piece_len {
        p_pause96 += 1_500;
    }
    push(p_pause96, p_pause96 - 256, Press::Play, "pause 96k");
    falls.push(StopFall {
        stop_at: p_pause96,
        origin_out: last_96_play + s,
        start_pos: 0,
        is_96k: true,
        check_until: p_pause96 + f + 256,
    });
    let (b0, b1) = sec_blocks(405, 450);
    mark_blocks(b0, b1, Section::PausedSilence, None);

    // 7:30 - 8:15: playing a 96 kHz silent track (load #13).
    let t_s96 = 450 * r;
    push(t_s96, t_s96, Press::Load(loaded_track(silence_96k)), "load 96k sil");
    push(t_s96 + 64, t_s96 + 64, Press::Play, "play 96k sil");
    let (b0, b1) = sec_blocks(450, 495);
    mark_blocks(b0, b1, Section::Silence96, None);

    // 8:15 - 9:59: steady 44.1 kHz music (load #14), ending with a checked 10 ms stop fall at 9:59.
    let t_end_music = 495 * r;
    push(t_end_music, t_end_music, Press::Load(loaded_track(track_44k.clone())), "load 44.1k");
    push(t_end_music + 64, t_end_music + 64, Press::Play, "play 44.1k");
    let (b0, b1) = sec_blocks(495, 599);
    mark_blocks(b0, b1, Section::Music44, Some(SteadyExpectation { origin_out: t_end_music + 64 + s, start_pos: 0 }));
    let p_pause_end = 599 * r;
    push(p_pause_end, p_pause_end - 256, Press::Play, "pause end 44.1k");
    falls.push(StopFall {
        stop_at: p_pause_end,
        origin_out: t_end_music + 64 + s,
        start_pos: 0,
        is_96k: false,
        check_until: p_pause_end + f + 256,
    });

    falls.sort_by_key(|sf| sf.stop_at);
    TimedScript {
        blocks: total_blocks,
        presses,
        sections,
        origins,
        falls,
        rise_f: rise(f as usize),
        track_44k,
        track_96k,
        piece_len,
    }
}

/// 4-point Lagrange cubic interpolation at `u in [0, 1)` on `y[-1..=2]`, exact to < 1e-7 on `low_notes` at 96 kHz.
pub(super) fn cubic4(y: [f64; 4], u: f64) -> f64 {
    let w0 = -u * (u - 1.0) * (u - 2.0) / 6.0;
    let w1 = (u + 1.0) * (u - 1.0) * (u - 2.0) / 2.0;
    let w2 = -(u + 1.0) * u * (u - 2.0) / 2.0;
    let w3 = (u + 1.0) * u * (u - 1.0) / 6.0;
    w0 * y[0] + w1 * y[1] + w2 * y[2] + w3 * y[3]
}

/// Checks one steady block of the 10-minute script against the source file, returning `(wrong_frames, first_bad_out)`.
fn check_steady_block(
    buf: &[Frame; BLOCK],
    out_frame: u64,
    section: Section,
    origin: Option<&SteadyExpectation>,
    script: &TimedScript,
    expected_44k: &mut [Frame; BLOCK],
) -> (u64, Option<u64>) {
    match section {
        Section::Hard => (0, None),
        Section::PausedSilence | Section::Silence44 | Section::Silence96 => {
            let mut wrong = 0_u64;
            let mut first = None;
            for (i, &frame) in buf.iter().enumerate() {
                if frame != SILENCE {
                    wrong += 1;
                    first.get_or_insert(out_frame + i as u64);
                }
            }
            (wrong, first)
        }
        Section::Music44 => {
            let Some(exp) = origin else {
                return (0, None);
            };
            let track_start = (exp.start_pos + out_frame.saturating_sub(exp.origin_out)) as i64;
            script.track_44k.read(track_start, expected_44k);
            let mut wrong = 0_u64;
            let mut first = None;
            for (i, (&got, &want)) in buf.iter().zip(expected_44k.iter()).enumerate() {
                if got[0].to_bits() != want[0].to_bits() || got[1].to_bits() != want[1].to_bits() {
                    wrong += 1;
                    first.get_or_insert(out_frame + i as u64);
                }
            }
            (wrong, first)
        }
        Section::Music96 => {
            let Some(exp) = origin else {
                return (0, None);
            };
            // On `low_notes` (<= 193 Hz at 96 kHz), 4-point cubic interpolation is exact to < 1e-7 away from a
            // repeating-chunk seam, so a 0.0001 tolerance catches quiet ticks, muted channels and drift.
            let mut wrong = 0_u64;
            let mut first = None;
            let mut quad = [SILENCE; 4];
            for (i, &got) in buf.iter().enumerate() {
                let dt = u128::from((out_frame + i as u64).saturating_sub(exp.origin_out));
                let num = dt * 96_000;
                let den = u128::from(RATE);
                let int_pos = exp.start_pos + (num / den) as u64;
                let frac = (num % den) as f64 / den as f64;
                let in_piece = int_pos % script.piece_len;
                if in_piece < 256 || in_piece + 256 >= script.piece_len {
                    continue;
                }
                script.track_96k.read(int_pos as i64 - 1, &mut quad);
                let want_l = cubic4(quad.map(|f| f64::from(f[0])), frac);
                let want_r = cubic4(quad.map(|f| f64::from(f[1])), frac);
                let ok = got[0].is_finite()
                    && got[1].is_finite()
                    && (f64::from(got[0]) - want_l).abs() <= RESAMPLE_SOUND_TOL
                    && (f64::from(got[1]) - want_r).abs() <= RESAMPLE_SOUND_TOL;
                if !ok {
                    wrong += 1;
                    first.get_or_insert(out_frame + i as u64);
                }
            }
            (wrong, first)
        }
    }
}

/// Checks any stop falls overlapping `[out_frame, out_frame + BLOCK)`, advancing `fall_cursor`.
fn check_stop_falls(
    buf: &[Frame; BLOCK],
    out_frame: u64,
    script: &TimedScript,
    fall_cursor: &mut usize,
) -> (u64, Option<u64>) {
    let block_end = out_frame + BLOCK as u64;
    while *fall_cursor < script.falls.len() && script.falls[*fall_cursor].check_until <= out_frame {
        *fall_cursor += 1;
    }
    let fall_len = script.rise_f.len() as u64;
    let mut wrong = 0_u64;
    let mut first = None;
    let mut one = [SILENCE; 1];
    let mut quad = [SILENCE; 4];

    for fall in &script.falls[*fall_cursor..] {
        if fall.stop_at >= block_end {
            break;
        }
        let from = fall.stop_at.max(out_frame);
        let to = fall.check_until.min(block_end);
        for out in from..to {
            let got = buf[(out - out_frame) as usize];
            let k = out - fall.stop_at;
            if k >= fall_len {
                if got != SILENCE {
                    wrong += 1;
                    first.get_or_insert(out);
                }
                continue;
            }
            let gain = 1.0 - script.rise_f[k as usize];
            if !fall.is_96k {
                let track_idx = (fall.start_pos + out.saturating_sub(fall.origin_out)) as i64;
                script.track_44k.read(track_idx, &mut one);
                let want = [one[0][0] * gain, one[0][1] * gain];
                if !near_frame(got, want, FADE_TOL) {
                    wrong += 1;
                    first.get_or_insert(out);
                }
            } else {
                let dt = u128::from(out.saturating_sub(fall.origin_out));
                let num = dt * 96_000;
                let den = u128::from(RATE);
                let int_pos = fall.start_pos + (num / den) as u64;
                let frac = (num % den) as f64 / den as f64;
                let in_piece = int_pos % script.piece_len;
                if in_piece < 256 || in_piece + 256 >= script.piece_len {
                    continue;
                }
                script.track_96k.read(int_pos as i64 - 1, &mut quad);
                let gain_f64 = f64::from(gain);
                let want_l = cubic4(quad.map(|f| f64::from(f[0])), frac) * gain_f64;
                let want_r = cubic4(quad.map(|f| f64::from(f[1])), frac) * gain_f64;
                let ok = got[0].is_finite()
                    && got[1].is_finite()
                    && (f64::from(got[0]) - want_l).abs() <= RESAMPLE_SOUND_TOL
                    && (f64::from(got[1]) - want_r).abs() <= RESAMPLE_SOUND_TOL;
                if !ok {
                    wrong += 1;
                    first.get_or_insert(out);
                }
            }
        }
    }
    (wrong, first)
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

/// Pure comparison of silence vs music block times (in nanoseconds), split out so unit tests can check it without
/// depending on machine speed. Returns `(ok, worst_label, silence_med_us, music_med_us)`.
pub(crate) fn evaluate_silence_vs_music(
    mut m44: Vec<u64>,
    mut m96: Vec<u64>,
    mut p_sil: Vec<u64>,
    mut s44: Vec<u64>,
    mut s96: Vec<u64>,
) -> (bool, &'static str, f64, f64) {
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
    let mut worst_sil = ("paused", 0.0_f64, 0.0_f64, f64::NEG_INFINITY);
    for (name, sil_med, sil_p95, mus_med, mus_p95) in pairs {
        let pair_ok = sil_med <= mus_med * 1.25 + 1.0 && sil_p95 <= mus_p95 * 1.5 + 2.0;
        if !pair_ok {
            silence_ok = false;
        }
        let excess = sil_med - mus_med;
        if excess > worst_sil.3 {
            worst_sil = (name, sil_med, mus_med, excess);
        }
    }
    (silence_ok, worst_sil.0, worst_sil.1, worst_sil.2)
}

fn block_location(script: &TimedScript, block_idx: usize) -> String {
    let blk_from = block_idx as u64 * BLOCK as u64;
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
    press_in_block.or_else(recent_press).unwrap_or_else(|| script.sections[block_idx].label().to_string())
}

/// Measure 6 (slowest block, silence vs music, and 10-minute sound check):
/// 10 minutes of music in 256-frame blocks, with quiet and hard parts.
/// Reuses a single 256-frame buffer, checks steady sound outside the timer on pass 0, and catches any block that is
/// late even once on the very first run (`first_worst_ns >= deadline_ns`).
pub(super) fn measure_slowest_block(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    measure_slowest_block_passes(make, 3)
}

pub(super) fn measure_slowest_block_passes(
    make: &dyn Fn(u32) -> Box<dyn Deck>,
    max_passes: usize,
) -> Vec<RealMeasurement> {
    let script = build_ten_minute_script();
    let deadline_ns = BLOCK as f64 * 1_000_000_000.0 / f64::from(RATE);

    let mut best_nanos = vec![u64::MAX; script.blocks];
    let mut first_worst_ns = 0_u64;
    let mut first_worst_block = 0_usize;
    let mut clock_err = 0_u64;
    let mut long_wrong = 0_u64;
    let mut first_wrong_label: Option<String> = None;
    let mut runs_done = 0_usize;
    let bench_start = Instant::now();

    for pass in 0..max_passes {
        if pass == 2 && bench_start.elapsed().as_secs_f64() > 6.0 {
            break;
        }
        let mut deck = make(RATE);
        let mut queue: Vec<Option<Stamped>> = script.presses.iter().map(|p| Some(sole_owner(&p.stamped))).collect();
        let mut next_press = 0_usize;
        let mut fall_cursor = 0_usize;
        let mut buf = [SILENCE; BLOCK];
        let mut expected_44k = [SILENCE; BLOCK];
        let mut returned: Vec<Loaded> = Vec::with_capacity(32);

        for (b_idx, best_slot) in best_nanos.iter_mut().enumerate() {
            let out_frame = b_idx as u64 * BLOCK as u64;
            let block_end = out_frame + BLOCK as u64;
            // Alternate NaN and the sound left by the previous block so reused buffers are exercised throughout.
            if b_idx % 2 == 0 {
                buf.fill([f32::NAN; 2]);
            }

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

            if pass == 0 {
                if nanos > first_worst_ns {
                    first_worst_ns = nanos;
                    first_worst_block = b_idx;
                }
                // Sound verification runs after `nanos` is recorded so it never disturbs block timing.
                let (w, first_bad) = check_steady_block(
                    &buf,
                    out_frame,
                    script.sections[b_idx],
                    script.origins[b_idx].as_ref(),
                    &script,
                    &mut expected_44k,
                );
                long_wrong += w;
                if first_wrong_label.is_none()
                    && let Some(frame) = first_bad
                {
                    first_wrong_label = Some(format!("first @ {:.1}s", frame as f64 / f64::from(RATE)));
                }
                let (wf, first_fall_bad) = check_stop_falls(&buf, out_frame, &script, &mut fall_cursor);
                long_wrong += wf;
                if first_wrong_label.is_none()
                    && let Some(frame) = first_fall_bad
                {
                    first_wrong_label = Some(format!("stop fall @ {:.1}s", frame as f64 / f64::from(RATE)));
                }
            }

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

    let first_late = first_worst_ns as f64 >= deadline_ns;
    let (reported_ns, reported_block) =
        if first_late { (first_worst_ns, first_worst_block) } else { (worst_ns, worst_block) };

    let worst_us = reported_ns as f64 / 1000.0;
    let worst_share = reported_ns as f64 / deadline_ns;
    let worst_pct = worst_share * 100.0;
    let where_label = block_location(&script, reported_block);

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
    let (silence_ok, sil_name, sil_med, mus_med) = evaluate_silence_vs_music(m44, m96, p_sil, s44, s96);

    let slow_ok = clock_err == 0 && !first_late && worst_share < SLOW_LIMIT_SHARE;
    let slow_note = if clock_err > 0 {
        format!("clock off by {clock_err} fr")
    } else if first_late {
        format!("late 1st run: {where_label}")
    } else {
        format!("{where_label} ({runs_done}x)")
    };

    let long_note = first_wrong_label.unwrap_or_else(|| "steady + all stop falls".to_string());

    let slow_display = if worst_us >= 1000.0 {
        format!("{:.1}ms {worst_pct:.0}%", worst_us / 1000.0)
    } else {
        format!("{worst_us:.1}us {worst_pct:.1}%")
    };

    vec![
        RealMeasurement {
            key: "slow_pct",
            name: "Slowest block",
            target: "<10%",
            value: Some(worst_pct),
            display: slow_display,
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
            value: Some(sil_med),
            display: format!("{sil_med:.1} vs {mus_med:.1}us"),
            ok: silence_ok,
            info: false,
            time_dependent: true,
            note: sil_name.to_string(),
            baseline_values: Vec::new(),
        },
        RealMeasurement {
            key: "ten_min_wrong",
            name: "10-min sound",
            target: "0 wrong",
            value: Some(long_wrong as f64),
            display: format!("{long_wrong}"),
            ok: long_wrong == 0,
            info: false,
            time_dependent: false,
            note: long_note,
            baseline_values: vec![("ten_min_wrong", long_wrong as f64)],
        },
    ]
}

/// Measure 7 (memory): peak bytes reserved by one deck across standard rates and `set_rate`, without any track.
pub(super) fn measure_memory(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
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

    // Also measure peak deck memory when a loop is active across a blend and a rate switch (rule 38).
    let loop_track = Track::from_frames(44_100, &[SILENCE; 4_096]);
    let loop_loaded = loaded_track(loop_track);
    let (deck, bytes) = guard::peak(|| {
        let mut d = make(44_100);
        let _ = d.press(Stamped { press: Press::Load(loop_loaded), at: 0, heard: 0 });
        let _ = d.press(Stamped { press: Press::Play, at: 0, heard: 0 });
        let _ = d.press(Stamped { press: Press::LoopIn, at: 200, heard: 200 });
        let _ = d.press(Stamped { press: Press::LoopOut, at: 2_000, heard: 2_000 });
        let mut buf = [SILENCE; BLOCK];
        for _ in 0..16 {
            d.render(&mut buf);
        }
        d.set_rate(96_000);
        for _ in 0..8 {
            d.render(&mut buf);
        }
        d
    });
    if bytes > max_bytes {
        max_bytes = bytes;
        worst_rate = "loop + set_rate";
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
