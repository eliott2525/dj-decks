//! Measures step-2 loops on a real [`Deck`]: laps and drift, clicks above 3 kHz, thump between 300 and 3,000 Hz,
//! bass level change across the jump, kicks on first and later returns, and reported position around the jump.

use super::rates::{Complex, bessel_i0, fft_in_place};
use super::real::{RESAMPLE_SOUND_TOL, RealMeasurement, cubic4, format_db, loaded_track, pair_label, rate_label};
use super::{BEAT_LIMIT_MS, CLICK_LIMIT_DB, LEVEL_LIMIT_DB, POSITION_LIMIT_FRAMES, RATE, SHAPE_LIMIT_DB, soft_start};
use crate::measure::{self, smooth};
use crate::run::{Blocks, Script, run};
use crate::tracks;
use deck_core::{
    Beats, Deck, Frame, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop, Press, SILENCE, START_MS, STOP_MS, State, Track,
    blend_at, frames_in,
};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// Max allowed level error during any loop blend on a constant track (rules 29 and 31).
pub const LOOP_HOLD_LIMIT_DB: f64 = 0.01;

const BLOCK: usize = 256;
const LAPS: u64 = 100;
/// Same-rate and cross-rate pairs checked for loop clicks, thump and kicks.
const LOOP_PAIRS: [(u32, u32); 5] =
    [(44_100, 44_100), (48_000, 48_000), (96_000, 96_000), (48_000, 44_100), (44_100, 48_000)];
/// Cross-rate pairs checked for 100-lap exactness/drift and loop position.
const CROSS_PAIRS: [(u32, u32); 2] = [(48_000, 44_100), (44_100, 48_000)];
/// Rates checked frame by frame, with a file of the same rate.
const EXACT_RATES: [u32; 2] = [44_100, 48_000];
/// How far a frame inside a blend may be from the sum of rule 31. Two rounded products and their sum stay below it.
const BLEND_SOUND_TOL: f64 = 1e-6;

fn loaded_with_beats(track: Arc<Track>, beats: Beats) -> Loaded {
    Loaded { track, beats: Arc::new(beats) }
}

fn div_ceil_i128(a: i128, b: i128) -> i128 {
    let q = a.div_euclid(b);
    let r = a.rem_euclid(b);
    if r == 0 { q } else { q + 1 }
}

/// Output frame where lap `lap` begins when playback started at `origin` from track frame `start_pos` (rule 30).
fn lap_jump_frame(origin: u64, start_pos: u64, lp: Loop, lap: u64, file_rate: u32, card_rate: u32) -> u64 {
    let target = (lp.start + lp.behind(lap)) as i128 - start_pos as i128;
    let dt = div_ceil_i128(target * i128::from(card_rate), i128::from(file_rate));
    (origin as i128 + dt).max(0) as u64
}

/// Output frames in one blend of `lp` (rule 31).
fn blend_len(lp: Loop, file_rate: u32, card_rate: u32) -> u64 {
    let full = LOOP_MS * f64::from(card_rate) / 1000.0;
    let half_loop = 0.5 * lp.length * f64::from(card_rate) / f64::from(file_rate.max(1));
    full.min(half_loop).floor().max(1.0) as u64
}

fn short_blend_min(card_rate: u32) -> u64 {
    (LOOP_SHORT_MS * f64::from(card_rate) / 1000.0).floor().max(1.0) as u64
}

/// First blend window `(start, end)` for lap 1 given `out_at` and jump frame `j1` (rule 31).
fn first_blend_window(out_at: u64, j1: u64, blen: u64, card_rate: u32) -> (u64, u64) {
    let sched_start = j1.saturating_sub(blen);
    if out_at <= sched_start {
        (sched_start, j1)
    } else if out_at < j1 && j1 - out_at >= short_blend_min(card_rate) {
        (out_at, j1)
    } else {
        (out_at, out_at + blen)
    }
}

/// Evaluates `track` at continuous frame `int_pos + frac` using 4-point Lagrange cubic interpolation.
/// On `low_notes` (<= 193 Hz), this is accurate to < 1e-7 while a real resampler + `f32` stays under 1e-5,
/// so a `1e-4` (-80 dB) tolerance catches even a 0.5-frame loop drift or wrong lap (~1e-2 error).
fn expected_low_note(track: &Track, int_pos: i64, frac: f64) -> [f64; 2] {
    let mut quad = [SILENCE; 4];
    track.read(int_pos - 1, &mut quad);
    [cubic4(quad.map(|f| f64::from(f[0])), frac), cubic4(quad.map(|f| f64::from(f[1])), frac)]
}

struct PlacesLapCase {
    label: &'static str,
    rate: u32,
    frames: Vec<Frame>,
    beats: Beats,
    quantize: bool,
    play_at: u64,
    loop_in_at: u64,
    loop_out_at: u64,
    lp: Loop,
}

/// How many frames of `sound` in the blend `[from, to)` are not the sum of rule 31. `old` and `new` give the frame of
/// `frames` that each lap plays at an output frame.
fn wrong_in_blend(
    sound: &[Frame],
    frames: &[Frame],
    (from, to): (u64, u64),
    old: impl Fn(u64) -> i64,
    new: impl Fn(u64) -> i64,
) -> u64 {
    let at = |place: i64| usize::try_from(place).ok().and_then(|i| frames.get(i)).copied().unwrap_or(SILENCE);
    let len = (to - from) as usize;
    let is_wrong = |out_idx: &u64| {
        let [fall, rise] = blend_at((out_idx - from) as usize, len);
        let (old, new, got) = (at(old(*out_idx)), at(new(*out_idx)), sound[*out_idx as usize]);
        (0..2).any(|ch| {
            let want = f64::from(old[ch]) * f64::from(fall) + f64::from(new[ch]) * f64::from(rise);
            let off = (f64::from(got[ch]) - want).abs();
            off.is_nan() || off > BLEND_SOUND_TOL
        })
    };
    (from..to).filter(is_wrong).count() as u64
}

fn check_places_laps(make: &dyn Fn(u32) -> Box<dyn Deck>, case: &PlacesLapCase) -> (u64, f64, bool) {
    let rate = case.rate;
    let s = frames_in(START_MS, rate);
    let origin = case.play_at + s;
    let blen = blend_len(case.lp, rate, rate);
    let j_last = lap_jump_frame(origin, 0, case.lp, LAPS, rate, rate);
    let j_after = lap_jump_frame(origin, 0, case.lp, LAPS + 1, rate, rate);
    let total = j_after + 64;

    let track = Track::from_frames(rate, &case.frames);
    let mut script = Script::new(total)
        .press(0, Press::Load(loaded_with_beats(track, case.beats.clone())))
        .press(0, Press::Quantize(case.quantize));
    if case.loop_in_at < case.play_at {
        script = script
            .press(case.loop_in_at, Press::LoopIn)
            .press(case.play_at, Press::Play)
            .press(case.loop_out_at, Press::LoopOut);
    } else {
        script = script
            .press(case.play_at, Press::Play)
            .press(case.loop_in_at, Press::LoopIn)
            .press(case.loop_out_at, Press::LoopOut);
    }

    let mut deck = make(rate);
    let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

    let mut wrong = 0_u64;
    // The steady frames of lap 0, then the first blend, then laps 1..=LAPS with the blend at the end of each.
    let j1 = lap_jump_frame(origin, 0, case.lp, 1, rate, rate);
    let (b1_start, b1_end) = first_blend_window(case.loop_out_at, j1, blen, rate);
    for out_idx in origin..b1_start {
        let want = case.frames[(out_idx - origin) as usize];
        let got = rec.sound[out_idx as usize];
        if got[0].to_bits() != want[0].to_bits() || got[1].to_bits() != want[1].to_bits() {
            wrong += 1;
        }
    }
    // The place a lap that begins at `jump` has at `out_idx`, also before it begins.
    let place = |jump: u64, out_idx: u64| case.lp.start as i64 + out_idx as i64 - jump as i64;
    let first_blend = (b1_start, b1_end);
    wrong += wrong_in_blend(&rec.sound, &case.frames, first_blend, |i| (i - origin) as i64, |i| place(j1, i));
    for lap in 1..=LAPS {
        let j = lap_jump_frame(origin, 0, case.lp, lap, rate, rate);
        let next_j = lap_jump_frame(origin, 0, case.lp, lap + 1, rate, rate);
        let steady_start = if lap == 1 { b1_end } else { j };
        let steady_end = next_j.saturating_sub(blen);
        let next_blend = (steady_end, next_j);
        wrong += wrong_in_blend(&rec.sound, &case.frames, next_blend, |i| place(j, i), |i| place(next_j, i));
        for out_idx in steady_start..steady_end {
            let track_idx = (case.lp.start + (out_idx - j)) as usize;
            let want = case.frames[track_idx];
            let got = rec.sound[out_idx as usize];
            if got[0].to_bits() != want[0].to_bits() || got[1].to_bits() != want[1].to_bits() {
                wrong += 1;
            }
        }
    }

    // Measure actual drift after 100 laps directly from where `case.lp.start` appears in the output.
    let search_lo = j_last.saturating_sub(256) as usize;
    let search_hi = (j_last + 256).min(rec.sound.len() as u64) as usize;
    let found_lap100 = (search_lo..search_hi).find(|&i| tracks::place(rec.sound[i]) == Some(case.lp.start));
    let ideal_j100 = origin as f64 + case.lp.start as f64 + LAPS as f64 * case.lp.length;
    let drift = match found_lap100 {
        Some(actual) => (actual as f64 - ideal_j100).abs(),
        None => f64::INFINITY,
    };

    let still_playing =
        rec.blocks.last().is_some_and(|b| b.status.state == State::Playing && b.status.looping.is_some());
    (wrong, drift, still_playing)
}

/// Checks 100 laps across rates on `low_notes` (steady waveform within `RESAMPLE_SOUND_TOL` outside blends plus
/// resampler filter guard) and verifies lap-100 drift < 1 track frame on `tracks::kicks`.
fn check_cross_rate_laps(
    make: &dyn Fn(u32) -> Box<dyn Deck>,
    file_rate: u32,
    card_rate: u32,
    bpm: f64,
    first_beat_sec: f64,
) -> (u64, f64, bool) {
    let s = frames_in(START_MS, card_rate);
    let ratio = f64::from(file_rate) / f64::from(card_rate);
    // Filter radius is ~68 source frames (~1.5 ms); keep 2.5 ms clear of blends and start rise.
    let guard = frames_in(2.5, card_rate);

    let track_frames = file_rate as usize * 3;
    let mut low = tracks::low_notes(file_rate, track_frames);
    soft_start(&mut low, (file_rate / 10) as usize);
    let beats = Beats::steady(bpm, first_beat_sec, file_rate, track_frames as u64);
    let b1 = beats.places()[1];
    let b2 = beats.places()[2];
    let lp = Loop { start: (b1 + 0.5).floor() as u64, length: b2 - b1 };
    let blen = blend_len(lp, file_rate, card_rate);

    let play_at = 100_u64;
    let origin = play_at + s;
    let loop_in_at = origin + (b1 / ratio).round() as u64;
    let j1 = lap_jump_frame(origin, 0, lp, 1, file_rate, card_rate);
    let loop_out_at = j1 - frames_in(LOOP_MS + 40.0, card_rate);
    let j_after = lap_jump_frame(origin, 0, lp, LAPS + 1, file_rate, card_rate);
    let total = j_after + 64;

    let track = Track::from_frames(file_rate, &low);
    let script = Script::new(total)
        .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
        .press(0, Press::Quantize(true))
        .press(play_at, Press::Play)
        .press(loop_in_at, Press::LoopIn)
        .press(loop_out_at, Press::LoopOut);

    let mut deck = make(card_rate);
    let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

    let mut wrong = 0_u64;
    for lap in 1..=LAPS {
        let j = lap_jump_frame(origin, 0, lp, lap, file_rate, card_rate);
        let next_j = lap_jump_frame(origin, 0, lp, lap + 1, file_rate, card_rate);
        let from = j + guard;
        let to = next_j.saturating_sub(blen + guard);
        let off = lp.behind(lap) as i64;
        for out_idx in from..to {
            let dt = (out_idx - origin) as i128;
            let num = dt * i128::from(file_rate);
            let den = i128::from(card_rate);
            let int_pos = num.div_euclid(den) as i64 - off;
            let frac = num.rem_euclid(den) as f64 / den as f64;
            let want = expected_low_note(&track, int_pos, frac);
            let got = rec.sound[out_idx as usize];
            let ok = got[0].is_finite()
                && got[1].is_finite()
                && (f64::from(got[0]) - want[0]).abs() <= RESAMPLE_SOUND_TOL
                && (f64::from(got[1]) - want[1]).abs() <= RESAMPLE_SOUND_TOL;
            if !ok {
                wrong += 1;
            }
        }
    }
    let still_playing =
        rec.blocks.last().is_some_and(|b| b.status.state == State::Playing && b.status.looping.is_some());

    // Measure drift after 100 laps directly from a kick sitting cleanly inside the loop (100 ms past `lp.start`).
    let kick_offset_file = 0.100 * f64::from(file_rate);
    let kick_pos_file = lp.start as f64 + kick_offset_file;
    let kick_frames = tracks::kicks(file_rate, track_frames, &[kick_pos_file]);
    let kick_track = Track::from_frames(file_rate, &kick_frames);
    let kick_script = Script::new(total)
        .press(0, Press::Load(loaded_with_beats(kick_track, beats)))
        .press(0, Press::Quantize(true))
        .press(play_at, Press::Play)
        .press(loop_in_at, Press::LoopIn)
        .press(loop_out_at, Press::LoopOut);
    let mut kdeck = make(card_rate);
    let krec = run(kdeck.as_mut(), &kick_script, &Blocks::Same(BLOCK));

    let ideal_kick_out = origin as f64 + (lp.start as f64 + LAPS as f64 * lp.length + kick_offset_file) / ratio;
    let win_lo = (ideal_kick_out - 0.05 * f64::from(card_rate)).max(0.0) as usize;
    let win_hi = ((ideal_kick_out + 0.25 * f64::from(card_rate)) as usize).min(krec.sound.len());
    let found = measure::kicks(&krec.sound[win_lo..win_hi], card_rate, 1.0);
    let drift = if found.len() == 1 {
        let actual_out = win_lo as f64 + found[0].at;
        ((actual_out - ideal_kick_out) * ratio).abs()
    } else {
        f64::INFINITY
    };

    (wrong, drift, still_playing)
}

/// Checks short 20 ms, frame-0 and end-of-track loops at a cross-rate pair (`48k -> 44.1k`).
fn check_cross_rate_edge_loops(make: &dyn Fn(u32) -> Box<dyn Deck>) -> (u64, &'static str) {
    let file_rate = 48_000_u32;
    let card_rate = 44_100_u32;
    let s = frames_in(START_MS, card_rate);
    let ratio = f64::from(file_rate) / f64::from(card_rate);
    let guard = frames_in(2.5, card_rate);

    let mut wrong_20ms = 0_u64;
    {
        let mut low = tracks::low_notes(file_rate, file_rate as usize * 2);
        soft_start(&mut low, (file_rate / 10) as usize);
        let track = Track::from_frames(file_rate, &low);
        // 20 ms at 48 kHz = 960 file frames; start = 9_600 (0.2 s exact in both rates).
        let lp = Loop { start: 9_600, length: 960.0 };
        let blen = blend_len(lp, file_rate, card_rate);
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + frames_in(200.0, card_rate);
        let out_at = origin + frames_in(220.0, card_rate);
        let laps = 40_u64;
        let total = lap_jump_frame(origin, 0, lp, laps + 1, file_rate, card_rate) + 64;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track.clone())))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);
        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        for lap in 2..=laps {
            let j = lap_jump_frame(origin, 0, lp, lap, file_rate, card_rate);
            let next_j = lap_jump_frame(origin, 0, lp, lap + 1, file_rate, card_rate);
            let off = lp.behind(lap) as i64;
            for out_idx in (j + guard)..next_j.saturating_sub(blen + guard) {
                let dt = (out_idx - origin) as i128;
                let num = dt * i128::from(file_rate);
                let den = i128::from(card_rate);
                let int_pos = num.div_euclid(den) as i64 - off;
                let frac = num.rem_euclid(den) as f64 / den as f64;
                let want = expected_low_note(&track, int_pos, frac);
                let got = rec.sound[out_idx as usize];
                if !got[0].is_finite()
                    || !got[1].is_finite()
                    || (f64::from(got[0]) - want[0]).abs() > RESAMPLE_SOUND_TOL
                    || (f64::from(got[1]) - want[1]).abs() > RESAMPLE_SOUND_TOL
                {
                    wrong_20ms += 1;
                }
            }
        }
    }

    let mut wrong_zero = 0_u64;
    {
        let mut low = tracks::low_notes(file_rate, file_rate as usize);
        soft_start(&mut low, (file_rate / 10) as usize);
        let track = Track::from_frames(file_rate, &low);
        // Loop from frame 0 to 12_000 (250 ms at 48 kHz), 10 laps.
        let lp = Loop { start: 0, length: 12_000.0 };
        let blen = blend_len(lp, file_rate, card_rate);
        let play_at = 100_u64;
        let origin = play_at + s;
        let out_at = origin + (12_000.0 / ratio).round() as u64;
        let laps = 10_u64;
        let total = lap_jump_frame(origin, 0, lp, laps + 1, file_rate, card_rate) + 64;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track.clone())))
            .press(50, Press::LoopIn)
            .press(play_at, Press::Play)
            .press(out_at, Press::LoopOut);
        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        for lap in 2..=laps {
            let j = lap_jump_frame(origin, 0, lp, lap, file_rate, card_rate);
            let next_j = lap_jump_frame(origin, 0, lp, lap + 1, file_rate, card_rate);
            let off = lp.behind(lap) as i64;
            for out_idx in (j + guard)..next_j.saturating_sub(blen + guard) {
                let dt = (out_idx - origin) as i128;
                let num = dt * i128::from(file_rate);
                let den = i128::from(card_rate);
                let int_pos = num.div_euclid(den) as i64 - off;
                let frac = num.rem_euclid(den) as f64 / den as f64;
                let want = expected_low_note(&track, int_pos, frac);
                let got = rec.sound[out_idx as usize];
                if !got[0].is_finite()
                    || !got[1].is_finite()
                    || (f64::from(got[0]) - want[0]).abs() > RESAMPLE_SOUND_TOL
                    || (f64::from(got[1]) - want[1]).abs() > RESAMPLE_SOUND_TOL
                {
                    wrong_zero += 1;
                }
            }
        }
    }

    let mut wrong_end = 0_u64;
    {
        // Track ends at 24_000 frames (0.5 s at 48 kHz); loop [12_000, 24_000] ends on the last frame.
        let mut low = tracks::low_notes(file_rate, 24_000);
        soft_start(&mut low, 2_400);
        let track = Track::from_frames(file_rate, &low);
        let beats = Beats::new([0.0, 12_000.0, 24_000.0]);
        let lp = Loop { start: 12_000, length: 12_000.0 };
        let blen = blend_len(lp, file_rate, card_rate);
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + (12_000.0 / ratio).round() as u64;
        let out_at = origin + (20_000.0 / ratio).round() as u64;
        let laps = 10_u64;
        let total = lap_jump_frame(origin, 0, lp, laps + 1, file_rate, card_rate) + 64;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(track.clone(), beats)))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);
        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        if rec.blocks.last().is_none_or(|b| b.status.state != State::Playing || b.status.looping.is_none()) {
            wrong_end += 1;
        }
        for lap in 1..=laps {
            let j = lap_jump_frame(origin, 0, lp, lap, file_rate, card_rate);
            let next_j = lap_jump_frame(origin, 0, lp, lap + 1, file_rate, card_rate);
            let off = lp.behind(lap) as i64;
            for out_idx in (j + guard)..next_j.saturating_sub(blen + guard) {
                let dt = (out_idx - origin) as i128;
                let num = dt * i128::from(file_rate);
                let den = i128::from(card_rate);
                let int_pos = num.div_euclid(den) as i64 - off;
                let frac = num.rem_euclid(den) as f64 / den as f64;
                let want = expected_low_note(&track, int_pos, frac);
                let got = rec.sound[out_idx as usize];
                if !got[0].is_finite()
                    || !got[1].is_finite()
                    || (f64::from(got[0]) - want[0]).abs() > RESAMPLE_SOUND_TOL
                    || (f64::from(got[1]) - want[1]).abs() > RESAMPLE_SOUND_TOL
                {
                    wrong_end += 1;
                }
            }
        }
    }

    if wrong_20ms > 0 {
        (wrong_20ms, "48->44.1 20ms")
    } else if wrong_zero > 0 {
        (wrong_zero, "48->44.1 from 0")
    } else {
        (wrong_end, "48->44.1 end")
    }
}

/// The loops checked frame by frame on a card of `rate`: 127 BPM (a length with a fraction), 20 ms, one from frame 0 and
/// one that ends on the end of the track.
fn places_lap_cases(rate: u32) -> [PlacesLapCase; 4] {
    let s = frames_in(START_MS, rate);
    let origin = 100 + s;
    let long = tracks::places(0, rate as usize * 3);
    let beats = Beats::steady(127.0, 0.503, rate, long.len() as u64);
    let (b1, b2) = (beats.places()[1], beats.places()[2]);
    let lp_127 = Loop { start: (b1 + 0.5).floor() as u64, length: b2 - b1 };
    let (len_20ms, len_50ms) = (u64::from(rate / 50), u64::from(rate / 20));
    let usual = PlacesLapCase {
        label: "127bpm",
        rate,
        frames: long,
        beats,
        quantize: true,
        play_at: 100,
        loop_in_at: origin + b1.round() as u64,
        loop_out_at: origin + lp_127.start + lp_127.behind(1) - frames_in(LOOP_MS + 40.0, rate),
        lp: lp_127,
    };
    [
        PlacesLapCase {
            label: "20ms",
            frames: usual.frames.clone(),
            beats: Beats::default(),
            quantize: false,
            loop_in_at: origin + 10_003,
            loop_out_at: origin + 10_003 + len_20ms,
            lp: Loop { start: 10_003, length: len_20ms as f64 },
            ..usual
        },
        PlacesLapCase {
            label: "from 0",
            frames: usual.frames.clone(),
            beats: Beats::default(),
            quantize: false,
            loop_in_at: 40,
            loop_out_at: origin + len_50ms,
            lp: Loop { start: 0, length: len_50ms as f64 },
            ..usual
        },
        PlacesLapCase {
            label: "to end",
            frames: tracks::places(0, 16_000),
            beats: Beats::new([0.0, 8_000.0, 16_000.0]),
            loop_in_at: origin + 8_000,
            loop_out_at: origin + 13_000,
            lp: Loop { start: 8_000, length: 8_000.0 },
            ..usual
        },
        usual,
    ]
}

/// Measure 1 (Loop laps): 100 laps of each of [`places_lap_cases`] on `tracks::places` with file and card at 44.1 and at
/// 48 kHz, every frame of the blends included, plus cross-rate 100-lap exactness and drift on `48->44.1` and `44.1->48`.
pub(super) fn measure_loop_laps(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut total_wrong = 0_u64;
    let mut worst_drift = 0.0_f64;
    let mut worst_where = String::new();
    let mut stopped_early = false;

    let cases = EXACT_RATES.map(places_lap_cases);
    for case in cases.iter().flatten() {
        let (wrong, drift, playing) = check_places_laps(make, case);
        total_wrong += wrong;
        if !playing {
            stopped_early = true;
            if worst_where.is_empty() {
                worst_where = format!("{} at {} stopped", case.label, case.rate);
            }
        }
        if wrong > 0 && worst_where.is_empty() {
            worst_where = format!("{} at {} wrong:{wrong}", case.label, case.rate);
        }
        if drift > worst_drift {
            worst_drift = drift;
            if drift >= 1.0 && worst_where.is_empty() {
                worst_where = format!("{} at {} drift:{drift:.2}fr", case.label, case.rate);
            }
        }
    }

    // The same sound with other blocks, over 10 laps at 127 BPM.
    {
        let [.., case] = &cases[0];
        let rate = case.rate;
        let origin = case.play_at + frames_in(START_MS, rate);
        let track = Track::from_frames(rate, &case.frames);
        let script = Script::new(lap_jump_frame(origin, 0, case.lp, 11, rate, rate))
            .press(0, Press::Load(loaded_with_beats(track, case.beats.clone())))
            .press(0, Press::Quantize(true))
            .press(case.play_at, Press::Play)
            .press(case.loop_in_at, Press::LoopIn)
            .press(case.loop_out_at, Press::LoopOut);
        let mut d_a = make(rate);
        let mut d_b = make(rate);
        let rec_a = run(d_a.as_mut(), &script, &Blocks::Same(BLOCK));
        let rec_b = run(d_b.as_mut(), &script, &Blocks::Cycle(vec![64, 127, 128, 256]));
        let diffs = rec_a
            .sound
            .iter()
            .zip(&rec_b.sound)
            .filter(|(a, b)| a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits())
            .count() as u64;
        if diffs > 0 {
            total_wrong += diffs;
            if worst_where.is_empty() {
                worst_where = format!("block diff:{diffs}");
            }
        }
    }

    // Cross-rate 100-lap checks on 48->44.1 and 44.1->48 (127 BPM fractional length).
    for (file_rate, card_rate) in CROSS_PAIRS {
        let (wrong, drift, playing) = check_cross_rate_laps(make, file_rate, card_rate, 127.0, 0.503);
        let tag = pair_label(file_rate, card_rate);
        total_wrong += wrong;
        if !playing {
            stopped_early = true;
            if worst_where.is_empty() {
                worst_where = format!("{tag} stopped");
            }
        }
        if wrong > 0 && worst_where.is_empty() {
            worst_where = format!("{tag} wrong:{wrong}");
        }
        if drift > worst_drift {
            worst_drift = drift;
            if drift >= 1.0 && worst_where.is_empty() {
                worst_where = format!("{tag} drift:{drift:.2}fr");
            }
        }
    }

    let (edge_wrong, edge_label) = check_cross_rate_edge_loops(make);
    if edge_wrong > 0 {
        total_wrong += edge_wrong;
        if worst_where.is_empty() {
            worst_where = format!("{edge_label} wrong:{edge_wrong}");
        }
    }

    let drift_ok = worst_drift.is_finite() && worst_drift < 1.0;
    let ok = total_wrong == 0 && drift_ok && !stopped_early;
    let display = if total_wrong > 0 {
        format!("{total_wrong}")
    } else if !drift_ok {
        if worst_drift.is_finite() { format!("drift {worst_drift:.1}fr") } else { "no loop".to_string() }
    } else {
        "0".to_string()
    };
    let note = if ok { format!("100 laps drift {worst_drift:.2}fr") } else { worst_where };

    RealMeasurement {
        key: "loop_laps_wrong",
        name: "Loop laps",
        target: "0 wrong",
        value: Some(if ok { 0.0 } else { (total_wrong.max(1)) as f64 }),
        display,
        ok,
        info: false,
        time_dependent: false,
        note,
        baseline_values: vec![("loop_laps_wrong", if ok { 0.0 } else { (total_wrong.max(1)) as f64 })],
    }
}

/// Zero-phase Kaiser-windowed FIR bandpass filter for `[300 Hz, 3,000 Hz]` (Loop thump).
/// Transition bands `[193..300 Hz]` and `[3000..3200 Hz]` achieve > 125 dB rejection on `low_notes` (<= 193 Hz).
struct ThumpFilter {
    half: usize,
    fft_len: usize,
    freq: Vec<Complex>,
}

impl ThumpFilter {
    fn new(rate: u32) -> Self {
        let rate_f = f64::from(rate);
        let half = ((0.042 * rate_f).ceil() as usize).max(32);
        let len = 2 * half + 1;
        let f_lo = 246.5 / rate_f;
        let f_hi = (3_100.0 / rate_f).min(0.49);
        let beta = 13.0;
        let inv_i0 = 1.0 / bessel_i0(beta);

        let mut taps = vec![0.0_f64; len];
        for (idx, tap) in taps.iter_mut().enumerate() {
            let k = idx as isize - half as isize;
            let ratio = k as f64 / half as f64;
            let w = bessel_i0(beta * (1.0 - ratio * ratio).max(0.0).sqrt()) * inv_i0;
            let ideal = if k == 0 {
                2.0 * (f_hi - f_lo)
            } else {
                let kf = k as f64;
                ((TAU * f_hi * kf).sin() - (TAU * f_lo * kf).sin()) / (PI * kf)
            };
            *tap = w * ideal;
        }
        // Normalize passband gain at 1,000 Hz to exact 1.0.
        let mut gain_1k = 0.0_f64;
        for (idx, &t) in taps.iter().enumerate() {
            let k = idx as isize - half as isize;
            gain_1k += t * (TAU * 1_000.0 * k as f64 / rate_f).cos();
        }
        if gain_1k.abs() > 1e-12 {
            for t in &mut taps {
                *t /= gain_1k;
            }
        }

        let fft_len = (len * 4).next_power_of_two().max(8_192);
        let mut freq = vec![Complex::default(); fft_len];
        for (dst, &tap) in freq.iter_mut().zip(&taps) {
            *dst = Complex::new(tap, 0.0);
        }
        fft_in_place(&mut freq, false);
        Self { half, fft_len, freq }
    }

    /// Peak level in dBFS inside `[margin_start .. n - margin_end]` on the louder of left and right.
    fn peak_db(&self, sound: &[Frame], margin_start: usize, margin_end: usize) -> (f64, usize) {
        let n = sound.len();
        let out_start = margin_start.max(self.half);
        let out_end = n.saturating_sub(margin_end.max(self.half));
        if out_start >= out_end {
            return (f64::NEG_INFINITY, 0);
        }
        for (i, &[l, r]) in sound.iter().enumerate() {
            if !l.is_finite() || !r.is_finite() {
                return (f64::INFINITY, i);
            }
        }

        let kernel_len = 2 * self.half + 1;
        let step = self.fft_len - (kernel_len - 1);
        let mut buf = vec![Complex::default(); self.fft_len];
        let mut best_amp = 0.0_f64;
        let mut best_frame = out_start;

        for ch in 0..2 {
            let mut pos = out_start;
            while pos < out_end {
                let count = (out_end - pos).min(step);
                let in_start = pos - self.half;
                let fill = count + 2 * self.half;
                for (slot, frame) in buf[..fill].iter_mut().zip(&sound[in_start..in_start + fill]) {
                    *slot = Complex::new(f64::from(frame[ch]), 0.0);
                }
                buf[fill..].fill(Complex::default());
                fft_in_place(&mut buf, false);
                for (b, &h) in buf.iter_mut().zip(&self.freq) {
                    *b = b.mul(h);
                }
                fft_in_place(&mut buf, true);
                for (j, c) in buf[2 * self.half..2 * self.half + count].iter().enumerate() {
                    let amp = c.re.abs();
                    if amp > best_amp {
                        best_amp = amp;
                        best_frame = pos + j;
                    }
                }
                pos += count;
            }
        }

        let db = if best_amp > 0.0 { 20.0 * best_amp.log10() } else { f64::NEG_INFINITY };
        (db, best_frame)
    }
}

/// Measures `Loop clicks` (> 3 kHz, target < -80 dB, also with key lock) and `Loop thump` (300..3,000 Hz, info, against no jump)
/// on the same rendered `low_notes` recordings across all 5 rate pairs and all press timings of point 2.
pub(super) fn measure_loop_clicks_and_thump(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut worst_click_db = f64::NEG_INFINITY;
    let mut worst_click_where = String::new();
    let mut worst_thump_db = f64::NEG_INFINITY;
    let mut worst_thump_base = f64::NEG_INFINITY;
    let mut worst_thump_where = String::new();
    let mut missed_loop = false;

    for (file_rate, card_rate) in LOOP_PAIRS {
        let r_card = f64::from(card_rate);
        let ratio = f64::from(file_rate) / r_card;
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);
        let filter = ThumpFilter::new(card_rate);

        let track_len = file_rate as usize * 6;
        let mut low = tracks::low_notes(file_rate, track_len);
        soft_start(&mut low, (file_rate / 10) as usize);
        let track = Track::from_frames(file_rate, &low);
        // 127 BPM (~472.44 ms/beat): 200 ms late is < half a beat (236.2 ms), and every beat hits a different phase.
        let beats = Beats::steady(127.0, 0.25, file_rate, track_len as u64);
        let beat_out = |idx: usize, origin: u64| origin + (beats.places()[idx] / ratio).round() as u64;

        // Baseline: same `low_notes` played straight with no jump.
        let base_script = Script::new(ms(1_200.0))
            .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
            .press(ms(20.0), Press::Play);
        let mut base_deck = make(card_rate);
        let base_rec = run(base_deck.as_mut(), &base_script, &Blocks::Same(BLOCK));
        let (base_thump, _) = filter.peak_db(&base_rec.sound, ms(160.0) as usize, ms(60.0) as usize);

        let mut scenarios: Vec<(&'static str, Script, usize, bool)> = Vec::new();
        let wait = ms(8.0);

        // 1. Out early (before J - B), shortened blend (between J - B and J - LOOP_SHORT_MS),
        //    near jump (< LOOP_SHORT_MS), and on time (0 wait & 8 ms wait).
        for (lbl, b_start, b_end, delta_ms, press_wait, blk) in [
            ("early", 1_usize, 2_usize, -(LOOP_MS + 60.0), wait, BLOCK),
            ("short -15ms", 2, 3, -(LOOP_SHORT_MS + 10.0), 0, BLOCK),
            ("near -2ms", 2, 3, -2.0, 0, BLOCK),
            ("on time 0w", 3, 4, 0.0, 0, BLOCK),
            ("on time", 4, 5, 0.0, wait, BLOCK),
            ("on time 128", 4, 5, 0.0, wait, 128),
        ] {
            let play_at = ms(20.0);
            let origin = play_at + s;
            let in_heard = beat_out(b_start, origin);
            let end_out = beat_out(b_end, origin);
            let out_heard = (end_out as i64 + (delta_ms * r_card / 1000.0).round() as i64).max(0) as u64;
            let out_at = out_heard + press_wait;
            let total = end_out + ms(1_100.0);
            let script = Script::new(total)
                .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press_heard(in_heard + press_wait, in_heard, Press::LoopIn)
                .press_heard(out_at, out_heard, Press::LoopOut);
            scenarios.push((lbl, script, blk, true));
        }

        // 2. Out late: 1, 20, 60, 120 and 200 ms late, each at a distinct place in the track.
        for (idx, &late_ms) in [1.0_f64, 20.0, 60.0, 120.0, 200.0].iter().enumerate() {
            let lbl = match idx {
                0 => "+1ms late",
                1 => "+20ms late",
                2 => "+60ms late",
                3 => "+120ms late",
                _ => "+200ms late",
            };
            let b_start = 1 + idx;
            let b_end = b_start + 1;
            let play_at = ms(20.0);
            let origin = play_at + s;
            let in_heard = beat_out(b_start, origin);
            let end_out = beat_out(b_end, origin);
            let out_heard = end_out + ms(late_ms);
            let out_at = out_heard + wait;
            let total = out_at + ms(1_050.0);
            let script = Script::new(total)
                .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press_heard(in_heard + wait, in_heard, Press::LoopIn)
                .press_heard(out_at, out_heard, Press::LoopOut);
            scenarios.push((lbl, script, BLOCK, true));
        }

        // 3. Exit around the jump (within 30 ms: -15, -10, -5, -1, 0, +1, +5, +15 ms, with 8 ms press wait).
        // Pack into one continuous script that enters a loop, exits near a jump, then loops again later in the track.
        {
            let play_at = ms(20.0);
            let origin = play_at + s;
            let mut script = Script::new(0)
                .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                .press(0, Press::Quantize(false))
                .press(play_at, Press::Play);
            let mut cursor = origin + ms(220.0);
            let loop_len = ms(180.0);
            for &exit_delta_ms in &[-15.0_f64, -10.0, -5.0, -1.0, 0.0, 1.0, 5.0, 15.0] {
                let in_heard = cursor;
                let out_heard = in_heard + loop_len;
                // Jump 2 happens at `out_heard + loop_len` (when Out is on time or early); press Out at `out_heard`
                // so lap 1 begins at `out_heard`, then lap 2 jumps at `j2 = out_heard + loop_len`!
                let j2 = out_heard + loop_len;
                let exit_heard = (j2 as i64 + (exit_delta_ms * r_card / 1000.0).round() as i64) as u64;
                let exit_at = exit_heard + wait;
                script = script
                    .press_heard(in_heard, in_heard, Press::LoopIn)
                    .press_heard(out_heard, out_heard, Press::LoopOut)
                    .press_heard(exit_at, exit_heard, Press::LoopExit);
                cursor = exit_at + ms(LOOP_MS + 80.0);
            }
            script.frames = cursor + ms(120.0);
            scenarios.push(("exit +/-15ms", script.clone(), BLOCK, true));
            scenarios.push(("exit 128", script, 128, true));
        }

        // 4. Pause and Cue during a blend (scheduled blend, shortened blend, and resume).
        {
            let play_at = ms(20.0);
            let origin = play_at + s;
            let b1 = beat_out(1, origin);
            let b2 = beat_out(2, origin);
            let pause_in_blend = b2 - ms(LOOP_MS * 0.5);
            let resume1 = pause_in_blend + f + ms(40.0);
            // After pausing halfway through the blend, Play resumes inside the shortened-blend window.
            let cue_in_blend = resume1 + s + ms(5.0);
            let resume2 = cue_in_blend + f + ms(40.0);
            let total = resume2 + s + ms(550.0);
            let script = Script::new(total)
                .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press(b1, Press::LoopIn)
                .press(b2 - ms(LOOP_MS + 60.0), Press::LoopOut)
                .press_heard(pause_in_blend, pause_in_blend - ms(3.0), Press::Play)
                .press(resume1, Press::Play)
                .press(cue_in_blend, Press::CueDown)
                .press(cue_in_blend + ms(5.0), Press::CueUp)
                .press(resume2, Press::Play);
            scenarios.push(("pause/cue blend", script, BLOCK, false));
        }

        // 5. Short 20 ms loop (quantize off).
        {
            let play_at = ms(20.0);
            let origin = play_at + s;
            let in_at = origin + ms(250.0);
            let out_at = in_at + ms(20.0);
            let total = out_at + ms(260.0);
            let script = Script::new(total)
                .press(0, Press::Load(loaded_track(track.clone())))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press(out_at, Press::LoopOut);
            scenarios.push(("20ms loop", script, BLOCK, false));
        }

        // 6. Loop out long after Loop in, with key lock. The first two come shortly before the jump: the grain machine has
        //    read past the end of the loop by then, so another sound takes over there (rule 51). The last one jumps at once.
        {
            let play_at = ms(20.0);
            let origin = play_at + s;
            let beats = Beats::steady(127.0, 0.5, file_rate, track_len as u64);
            for (lbl, quantize, tempo, out_ms) in [
                ("KL late +6%", true, 0.06, 1_320.0),
                ("KL late -6%", true, -0.06, 1_496.0),
                ("KL late no Q", false, 0.06, 1_320.0),
            ] {
                let script = Script::new(origin + ms(1_800.0))
                    .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                    .press(0, Press::Quantize(quantize))
                    .press(0, Press::KeyLock(true))
                    .press(0, Press::Tempo(tempo))
                    .press(play_at, Press::Play)
                    .press(origin + ms(500.0), Press::LoopIn)
                    .press(origin + ms(out_ms), Press::LoopOut);
                scenarios.push((lbl, script, BLOCK, false));
            }
        }

        let start_margin = ms(170.0) as usize;
        let end_margin = ms(60.0) as usize;

        for (label, script, blk, measure_thump) in scenarios {
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(blk));
            if !rec.blocks.iter().any(|b| b.status.looping.is_some()) {
                missed_loop = true;
            }
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_click_db.is_nan() && c.db > worst_click_db) || worst_click_where.is_empty() {
                worst_click_db = c.db;
                let at_s = c.frame as f64 / r_card;
                worst_click_where = format!("{tag} {label} @{at_s:.2}s");
            }
            if measure_thump {
                let (t_db, _) = filter.peak_db(&rec.sound, start_margin, end_margin);
                if t_db.is_nan() || (!worst_thump_db.is_nan() && t_db > worst_thump_db) || worst_thump_where.is_empty()
                {
                    worst_thump_db = t_db;
                    worst_thump_base = base_thump;
                    worst_thump_where = format!("{tag} {label} (base {base_thump:.0})");
                }
            }
        }
    }

    let click_ok = !missed_loop && !worst_click_db.is_nan() && worst_click_db < CLICK_LIMIT_DB;
    let click_display = if missed_loop { "no loop".to_string() } else { format_db(worst_click_db) };
    let click_note = if missed_loop { "deck did not loop".to_string() } else { worst_click_where };

    let thump_display = if missed_loop { "no loop".to_string() } else { format_db(worst_thump_db) };
    let thump_note = if missed_loop {
        "deck did not loop".to_string()
    } else if worst_thump_base.is_finite() {
        worst_thump_where
    } else {
        format!("{worst_thump_where} (base -inf)")
    };

    vec![
        RealMeasurement {
            key: "loop_click_db",
            name: "Loop clicks",
            target: "<-80 dB",
            value: (!missed_loop && !worst_click_db.is_nan()).then_some(worst_click_db),
            display: click_display,
            ok: click_ok,
            info: false,
            time_dependent: false,
            note: click_note,
            baseline_values: if !missed_loop && !worst_click_db.is_nan() {
                vec![("loop_click_db", worst_click_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "loop_thump_db",
            name: "Loop thump",
            target: "info",
            value: (!missed_loop && !worst_thump_db.is_nan()).then_some(worst_thump_db),
            display: thump_display,
            ok: !missed_loop && !worst_thump_db.is_nan(),
            info: true,
            time_dependent: false,
            note: thump_note,
            baseline_values: Vec::new(),
        },
    ]
}

/// Measure 4 (Loop bass): how far a 55.125 Hz bass note dips or rises around the jump, in dB,
/// for the best and worst relative phase between the two ends (half-period sliding RMS, exact on a sine).
pub(super) fn measure_loop_bass(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let rate = RATE;
    let s = frames_in(START_MS, rate);
    // 55.125 Hz at 44.1 kHz has an exact 800-frame period; half a period (400 frames = 9.07 ms) has constant RMS.
    const BASS_HZ: f64 = 55.125;
    const LEVEL: f64 = 0.9;
    const PERIOD: usize = 800;
    const WIN: usize = PERIOD / 2;

    let frames = tracks::note(rate, rate as usize * 3, BASS_HZ, LEVEL);
    let track = Track::from_frames(rate, &frames);
    let steady_rms = LEVEL / std::f64::consts::SQRT_2;

    let mut best_abs = f64::INFINITY;
    let mut best_signed = 0.0_f64;
    let mut best_deg = 0_u32;
    let mut worst_abs = -1.0_f64;
    let mut worst_signed = 0.0_f64;
    let mut worst_deg = 0_u32;
    let mut saw_loop = false;

    for step in 0..8_usize {
        let phase_deg = (step * 45) as u32;
        let loop_len = 22_400_u64 + (step * (PERIOD / 8)) as u64;
        let start = 10_000_u64;
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + start;
        let out_at = in_at + loop_len;
        // Lap 2 jumps at `j2 = out_at + loop_len` with a clean scheduled blend `[j2 - B, j2)`.
        let j2 = out_at + loop_len;
        let total = j2 + 4_000;

        let script = Script::new(total)
            .press(0, Press::Load(loaded_track(track.clone())))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);
        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        if rec.blocks.iter().any(|b| b.status.looping.is_some()) {
            saw_loop = true;
        }

        let lp = Loop { start, length: loop_len as f64 };
        let blen = blend_len(lp, rate, rate);
        let scan_lo = j2.saturating_sub(blen + PERIOD as u64) as usize;
        let scan_hi = ((j2 + PERIOD as u64) as usize).min(rec.sound.len());
        let mut phase_dev = 0.0_f64;
        for ch in 0..2 {
            let mut sum_sq = 0.0_f64;
            for i in scan_lo..scan_hi {
                let v = f64::from(rec.sound[i][ch]);
                sum_sq += v * v;
                if i >= scan_lo + WIN {
                    let old = f64::from(rec.sound[i - WIN][ch]);
                    sum_sq -= old * old;
                }
                if i + 1 >= scan_lo + WIN {
                    let rms = (sum_sq.max(0.0) / WIN as f64).sqrt();
                    let db = if rms <= 1e-12 { -120.0 } else { 20.0 * (rms / steady_rms).log10() };
                    if db.abs() > phase_dev.abs() {
                        phase_dev = db;
                    }
                }
            }
        }

        if phase_dev.abs() < best_abs {
            best_abs = phase_dev.abs();
            best_signed = phase_dev;
            best_deg = phase_deg;
        }
        if phase_dev.abs() > worst_abs {
            worst_abs = phase_dev.abs();
            worst_signed = phase_dev;
            worst_deg = phase_deg;
        }
    }

    let ok = saw_loop && best_signed.is_finite() && worst_signed.is_finite();
    let display = if !saw_loop { "no loop".to_string() } else { format!("{best_signed:+.1}/{worst_signed:+.1} dB") };
    let note = if !saw_loop { "deck did not loop".to_string() } else { format!("55Hz {best_deg}deg / {worst_deg}deg") };

    RealMeasurement {
        key: "loop_bass_db",
        name: "Loop bass",
        target: "info",
        value: ok.then_some(worst_signed),
        display,
        ok,
        info: true,
        time_dependent: false,
        note,
        baseline_values: Vec::new(),
    }
}

#[derive(Default)]
struct KickStats {
    worst_beat_ms: f64,
    worst_level_db: f64,
    worst_shape_db: f64,
    missed: bool,
    beat_note: String,
    level_note: String,
    shape_note: String,
}

impl KickStats {
    fn new() -> Self {
        Self { worst_shape_db: f64::NEG_INFINITY, ..Self::default() }
    }

    fn record(&mut self, k: measure::Kick, expected_at: f64, card_rate: u32, label: &str) {
        let err_ms = ((k.at - expected_at).abs() + k.apart / 2.0) / f64::from(card_rate) * 1000.0;
        if err_ms >= self.worst_beat_ms || self.beat_note.is_empty() {
            self.worst_beat_ms = err_ms;
            self.beat_note = label.to_string();
        }
        if k.db.abs() >= self.worst_level_db || self.level_note.is_empty() {
            self.worst_level_db = k.db.abs();
            self.level_note = label.to_string();
        }
        if k.rest >= self.worst_shape_db || self.shape_note.is_empty() {
            self.worst_shape_db = k.rest;
            self.shape_note = label.to_string();
        }
    }

    fn mark_missed(&mut self, label: String) {
        self.missed = true;
        if self.beat_note.is_empty() || !self.beat_note.contains("missed") {
            self.beat_note = label.clone();
            self.level_note = label.clone();
            self.shape_note = label;
        }
    }
}

/// Measure 5 (Loop beat): kicks in a loop, keeping first return and later returns apart,
/// across Out early, on time, and 1, 20, 60, 120 and 200 ms late, plus fractional 127 BPM and cross-rate pairs.
pub(super) fn measure_loop_beat(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut first = KickStats::new();
    let mut later = KickStats::new();

    for (file_rate, card_rate) in LOOP_PAIRS {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);
        let wait = ms(8.0);

        // Track A: 120 BPM (0.5 s beat), kick on start (0.5 s) and mid (1.0 s), SILENCE at loop end (1.5 s).
        // Any blend that runs past `J` eats the attack of the return kicks; also checks rule 31's shortened blend.
        {
            let kick_at = [0.5 * r_file, 1.0 * r_file];
            let frames = tracks::kicks(file_rate, file_rate as usize * 3, &kick_at);
            let beats = Beats::steady(120.0, 0.5, file_rate, frames.len() as u64);
            let track = Track::from_frames(file_rate, &frames);

            for (albl, lead_ms) in [("early attack", LOOP_MS + 80.0), ("short attack", LOOP_SHORT_MS + 10.0)] {
                let play_at = 200_u64;
                let origin = play_at + s;
                let in_at = origin + ms(500.0);
                let out_at = origin + ms(1_500.0 - lead_ms);
                let total = origin + ms(4_900.0);
                let script = Script::new(total)
                    .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                    .press(0, Press::Quantize(true))
                    .press(play_at, Press::Play)
                    .press(in_at, Press::LoopIn)
                    .press(out_at, Press::LoopOut);

                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
                let found = measure::kicks(&rec.sound, card_rate, 1.0);
                // 9 kicks: 0.5, 1.0 (lap 0), 1.5, 2.0 (1st return), 2.5, 3.0, 3.5, 4.0, 4.5 (later returns).
                let expected: Vec<f64> = (1..=9).map(|i| origin as f64 + i as f64 * 0.5 * r_card).collect();
                if found.len() != expected.len() {
                    first.mark_missed(format!("{tag} {albl} {}/{}", found.len(), expected.len()));
                    later.mark_missed(format!("{tag} {albl} {}/{}", found.len(), expected.len()));
                } else {
                    let lbl = format!("{tag} {albl}");
                    for i in 2..4 {
                        first.record(found[i], expected[i], card_rate, &lbl);
                    }
                    for i in 4..expected.len() {
                        later.record(found[i], expected[i], card_rate, &lbl);
                    }
                }
            }
        }

        // Track B: 120 BPM, kicks on every beat (0.5..=3.0 s), loop [0.5 s, 1.5 s], all presses of point 2.
        {
            let kick_at: Vec<f64> = (1..=6).map(|i| i as f64 * 0.5 * r_file).collect();
            let frames = tracks::kicks(file_rate, file_rate as usize * 4, &kick_at);
            let beats = Beats::steady(120.0, 0.5, file_rate, frames.len() as u64);
            let track = Track::from_frames(file_rate, &frames);

            let presses: [(&str, f64, u64); 8] = [
                ("early", -(LOOP_MS + 80.0), wait),
                ("short", -(LOOP_SHORT_MS + 10.0), 0),
                ("on time", 0.0, wait),
                ("+1ms", 1.0, wait),
                ("+20ms", 20.0, wait),
                ("+60ms", 60.0, wait),
                ("+120ms", 120.0, wait),
                ("+200ms", 200.0, wait),
            ];

            for (plbl, delta_ms, pwait) in presses {
                let play_at = 200_u64;
                let origin = play_at + s;
                let in_heard = origin + ms(500.0);
                let end_out = origin + ms(1_500.0);
                let out_heard = (end_out as i64 + (delta_ms * r_card / 1000.0).round() as i64) as u64;
                let total = origin + ms(4_400.0);
                let script = Script::new(total)
                    .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                    .press(0, Press::Quantize(true))
                    .press(play_at, Press::Play)
                    .press_heard(in_heard + pwait, in_heard, Press::LoopIn)
                    .press_heard(out_heard + pwait, out_heard, Press::LoopOut);

                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
                let found = measure::kicks(&rec.sound, card_rate, 1.0);
                // 8 kicks: 0.5, 1.0 (lap 0), 1.5, 2.0 (1st return / post-late beat), 2.5, 3.0, 3.5, 4.0 (later).
                let expected: Vec<f64> = (1..=8).map(|i| origin as f64 + i as f64 * 0.5 * r_card).collect();
                let lbl = format!("{tag} {plbl}");
                if found.len() != expected.len() {
                    first.mark_missed(format!("{lbl} missed {}/{}", found.len(), expected.len()));
                    later.mark_missed(format!("{lbl} missed {}/{}", found.len(), expected.len()));
                } else {
                    for i in 2..4 {
                        first.record(found[i], expected[i], card_rate, &lbl);
                    }
                    for i in 4..expected.len() {
                        later.record(found[i], expected[i], card_rate, &lbl);
                    }
                }
            }
        }
    }

    // Fractional 127 BPM loop beats at 44.1k and 48->44.1 (Out early and +200 ms late, 4 laps).
    for (file_rate, card_rate) in [(44_100_u32, 44_100_u32), (48_000, 44_100)] {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let ratio = r_file / r_card;
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);
        let beat_sec = 60.0 / 127.0;
        let first_sec = 0.4;

        let kick_at: Vec<f64> = (0..6).map(|i| (first_sec + i as f64 * beat_sec) * r_file).collect();
        let frames = tracks::kicks(file_rate, file_rate as usize * 4, &kick_at);
        let beats = Beats::steady(127.0, first_sec, file_rate, frames.len() as u64);
        let track = Track::from_frames(file_rate, &frames);
        let b0 = beats.places()[0];
        let b2 = beats.places()[2];

        for (plbl, delta_ms) in [("127 early", -(LOOP_MS + 60.0)), ("127 +200ms", 200.0)] {
            let play_at = 200_u64;
            let origin = play_at + s;
            let in_heard = origin + (b0 / ratio).round() as u64;
            let end_out = origin + (b2 / ratio).round() as u64;
            let out_heard = (end_out as i64 + (delta_ms * r_card / 1000.0).round() as i64) as u64;
            let wait = ms(8.0);
            let total = origin + ((first_sec + 7.0 * beat_sec + 0.35) * r_card).ceil() as u64;
            let script = Script::new(total)
                .press(0, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press_heard(in_heard + wait, in_heard, Press::LoopIn)
                .press_heard(out_heard + wait, out_heard, Press::LoopOut);

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let found = measure::kicks(&rec.sound, card_rate, 1.0);
            let expected: Vec<f64> =
                (0..8).map(|i| origin as f64 + (first_sec + i as f64 * beat_sec) * r_card).collect();
            let lbl = format!("{tag} {plbl}");
            if found.len() != expected.len() {
                first.mark_missed(format!("{lbl} missed {}/{}", found.len(), expected.len()));
                later.mark_missed(format!("{lbl} missed {}/{}", found.len(), expected.len()));
            } else {
                for i in 2..4 {
                    first.record(found[i], expected[i], card_rate, &lbl);
                }
                for i in 4..expected.len() {
                    later.record(found[i], expected[i], card_rate, &lbl);
                }
            }
        }
    }

    let make_rows = |stats: KickStats,
                     beat_key: &'static str,
                     beat_name: &'static str,
                     level_key: &'static str,
                     level_name: &'static str,
                     shape_key: &'static str,
                     shape_name: &'static str| {
        let beat_ok = !stats.missed && stats.worst_beat_ms.is_finite() && stats.worst_beat_ms <= BEAT_LIMIT_MS;
        let level_ok = !stats.missed && stats.worst_level_db.is_finite() && stats.worst_level_db <= LEVEL_LIMIT_DB;
        let shape_ok = !stats.missed && !stats.worst_shape_db.is_nan() && stats.worst_shape_db < SHAPE_LIMIT_DB;
        [
            RealMeasurement {
                key: beat_key,
                name: beat_name,
                target: "<=0.1 ms",
                value: (!stats.missed && stats.worst_beat_ms.is_finite()).then_some(stats.worst_beat_ms),
                display: if stats.missed { "missed".to_string() } else { format!("{:.3} ms", stats.worst_beat_ms) },
                ok: beat_ok,
                info: false,
                time_dependent: false,
                note: stats.beat_note,
                baseline_values: if !stats.missed && stats.worst_beat_ms.is_finite() {
                    vec![(beat_key, stats.worst_beat_ms)]
                } else {
                    Vec::new()
                },
            },
            RealMeasurement {
                key: level_key,
                name: level_name,
                target: "<=0.1 dB",
                value: (!stats.missed && stats.worst_level_db.is_finite()).then_some(stats.worst_level_db),
                display: if stats.missed {
                    "missed".to_string()
                } else if stats.worst_level_db.is_infinite() {
                    "inf dB".to_string()
                } else {
                    format!("{:.3} dB", stats.worst_level_db)
                },
                ok: level_ok,
                info: false,
                time_dependent: false,
                note: stats.level_note,
                baseline_values: if !stats.missed && stats.worst_level_db.is_finite() {
                    vec![(level_key, stats.worst_level_db)]
                } else {
                    Vec::new()
                },
            },
            RealMeasurement {
                key: shape_key,
                name: shape_name,
                target: "<-60 dB",
                value: (!stats.missed && !stats.worst_shape_db.is_nan()).then_some(stats.worst_shape_db),
                display: if stats.missed { "missed".to_string() } else { format_db(stats.worst_shape_db) },
                ok: shape_ok,
                info: false,
                time_dependent: false,
                note: stats.shape_note,
                baseline_values: if !stats.missed && !stats.worst_shape_db.is_nan() {
                    vec![(shape_key, stats.worst_shape_db)]
                } else {
                    Vec::new()
                },
            },
        ]
    };

    let mut rows = Vec::with_capacity(6);
    rows.extend(make_rows(
        first,
        "loop_first_beat_ms",
        "Loop 1st beat",
        "loop_first_level_db",
        "Loop 1st level",
        "loop_first_shape_db",
        "Loop 1st shape",
    ));
    rows.extend(make_rows(
        later,
        "loop_beat_ms",
        "Loop beat",
        "loop_level_db",
        "Loop level",
        "loop_shape_db",
        "Loop shape",
    ));
    rows
}

/// Measure 6 (Loop position): compares `Status` (`frame`, `state`, `mark`, `looping`, `position`)
/// against what is actually heard in a loop and around every kind of jump (rule 32).
pub(super) fn measure_loop_position(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_err = 0.0_f64;
    let mut worst_clock = 0_u64;
    let mut bad_meta: Option<String> = None;
    let mut worst_note = String::new();

    let mut record_err = |err: f64, label: &str| {
        if err > worst_err || worst_note.is_empty() {
            worst_err = err;
            worst_note = label.to_string();
        }
    };

    // Same-rate checks on `tracks::places` using prime block sizes (much smaller than the 441-frame blend).
    let rate = RATE;
    let s = frames_in(START_MS, rate);
    let f = frames_in(STOP_MS, rate);
    let ms = |t: f64| frames_in(t, rate);
    let places_frames = tracks::places(0, rate as usize * 3);
    let places_track = Track::from_frames(rate, &places_frames);
    let beats_120 = Beats::steady(120.0, 0.5, rate, places_frames.len() as u64);
    let small_blocks = Blocks::Cycle(vec![17, 29, 37, 53]);

    // A: Scheduled blend (Out early, 3 laps) + exact J-1 / J boundary check + Exit after jump.
    {
        let play_at = 100_u64;
        let origin = play_at + s;
        let lp = Loop { start: 22_050, length: 22_050.0 };
        let blen = blend_len(lp, rate, rate);
        let in_at = origin + 22_050;
        let j1 = origin + 44_100;
        let j2 = origin + 66_150;
        let j3 = origin + 88_200;
        let out_at = j1 - ms(LOOP_MS + 60.0);
        let total = j3 + 4_000;

        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(places_track.clone(), beats_120.clone())))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);

        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &small_blocks);
        let mut made = 0_u64;
        let mut blend_checked = 0_usize;
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now <= play_at || now >= total {
                continue;
            }
            if !b.status.position.is_finite() {
                record_err(f64::INFINITY, "early NaN");
                continue;
            }
            if now > in_at && now < out_at && b.status.mark != Some(lp.start) && bad_meta.is_none() {
                bad_meta = Some("mark missing".to_string());
            }
            if now > out_at && (b.status.looping != Some(lp) || b.status.mark.is_some()) && bad_meta.is_none() {
                bad_meta = Some("looping status wrong".to_string());
            }
            if now < origin {
                record_err(b.status.position.abs(), "early rise");
                continue;
            }
            // By rule 32, during [J-B, J) position stays on old lap; at J it jumps to start.
            let lap = if now < j1 {
                0
            } else if now < j2 {
                1
            } else if now < j3 {
                2
            } else {
                3
            };
            let in_blend = [j1, j2, j3].iter().any(|&j| now >= j - blen && now < j);
            let expected = (now - origin - lap * 22_050) as f64;
            record_err((b.status.position - expected).abs(), if in_blend { "blend old lap" } else { "early steady" });
            if in_blend {
                blend_checked += 1;
            } else {
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => record_err((b.status.position - heard as f64).abs(), "early vs sound"),
                    None => record_err(f64::INFINITY, "early bad sound"),
                }
            }
        }
        if blend_checked == 0 {
            record_err(f64::INFINITY, "no blend blocks");
        }

        // Exact single-frame check across J1-1 and J1 to verify jump happens on frame J1 itself (rule 32).
        let mut d_exact = make(rate);
        let exact_blocks = Blocks::Cycle(vec![(j1 - 1) as usize, 1, 1, 2]);
        let rec_exact = run(
            d_exact.as_mut(),
            &Script {
                presses: vec![
                    deck_core::Stamped {
                        press: Press::Load(loaded_with_beats(places_track.clone(), beats_120.clone())),
                        at: 0,
                        heard: 0,
                    },
                    deck_core::Stamped { press: Press::Quantize(true), at: 0, heard: 0 },
                    deck_core::Stamped { press: Press::Play, at: play_at, heard: play_at },
                    deck_core::Stamped { press: Press::LoopIn, at: in_at, heard: in_at },
                    deck_core::Stamped { press: Press::LoopOut, at: out_at, heard: out_at },
                ],
                frames: j1 + 3,
                ..Script::default()
            },
            &exact_blocks,
        );
        // Block 0 ends at frame J1 - 1 (last frame of blend -> position = end - 1 = 44_099).
        // Block 1 ends at frame J1 (first frame of lap 1 -> position = start = 22_050).
        let pos_before = rec_exact.blocks[0].status.position;
        let pos_at = rec_exact.blocks[1].status.position;
        record_err((pos_before - 44_099.0).abs(), "frame J-1");
        record_err((pos_at - 22_050.0).abs(), "frame J");
        if tracks::place(rec_exact.sound[j1 as usize]) != Some(22_050) {
            record_err(f64::INFINITY, "sound at J");
        }
    }

    // B: Rule 31 shortened blend (-15 ms, >= LOOP_SHORT_MS -> ends at J1) and near jump (-2 ms, < LOOP_SHORT_MS -> full B).
    for (lbl, lead_ms, shortened) in [("out -15ms short", LOOP_SHORT_MS + 10.0, true), ("out -2ms full", 2.0, false)] {
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + 22_050;
        let j1 = origin + 44_100;
        let out_at = j1 - ms(lead_ms);
        let blen = blend_len(Loop { start: 22_050, length: 22_050.0 }, rate, rate);
        let blend_end = if shortened { j1 } else { out_at + blen };
        let total = blend_end + 1_000;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(places_track.clone(), beats_120.clone())))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press_heard(out_at, out_at, Press::LoopOut);
        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &small_blocks);
        let mut made = 0_u64;
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now < out_at || now >= total {
                continue;
            }
            let expected = if now < j1 { (now - origin) as f64 } else { (now - origin - 22_050) as f64 };
            record_err((b.status.position - expected).abs(), lbl);
            if now >= blend_end {
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => record_err((b.status.position - heard as f64).abs(), lbl),
                    None => record_err(f64::INFINITY, lbl),
                }
            }
        }
    }

    // C: Late Out (+60 ms): position switches immediately at `out_at` (during blend, new lap >= start).
    {
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + 22_050;
        let j1 = origin + 44_100;
        let out_heard = j1 + ms(60.0);
        let out_at = out_heard + ms(8.0);
        let blen = blend_len(Loop { start: 22_050, length: 22_050.0 }, rate, rate);
        let total = out_at + blen + 2_000;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(places_track.clone(), beats_120.clone())))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press_heard(out_at, out_heard, Press::LoopOut);
        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &small_blocks);
        let mut made = 0_u64;
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now <= out_at || now >= total {
                continue;
            }
            let expected = (now - origin - 22_050) as f64;
            record_err((b.status.position - expected).abs(), "+60ms late pos");
            if now >= out_at + blen {
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => record_err((b.status.position - heard as f64).abs(), "+60ms vs sound"),
                    None => record_err(f64::INFINITY, "+60ms bad sound"),
                }
            }
        }
    }

    // D: Exit with heard < J1 and at > J1 (rule 29 recovery blend) + Pause after jump (rule 33) + Cue (rule 34).
    {
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + 22_050;
        let j1 = origin + 44_100;
        let out_at = j1 - ms(LOOP_MS + 60.0);
        let exit_heard = j1 - ms(5.0);
        let exit_at = j1 + ms(3.0);
        let blen = blend_len(Loop { start: 22_050, length: 22_050.0 }, rate, rate);
        let total = exit_at + blen + 2_000;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(places_track.clone(), beats_120.clone())))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut)
            .press_heard(exit_at, exit_heard, Press::LoopExit);
        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &small_blocks);
        let mut made = 0_u64;
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now <= exit_at || now >= total {
                continue;
            }
            if (b.status.looping.is_some() || b.status.mark.is_some()) && bad_meta.is_none() {
                bad_meta = Some("exit did not clear loop".to_string());
            }
            // After recovery blend starts at `exit_at`, position is back on lap 0 (`now - origin`).
            let expected = (now - origin) as f64;
            record_err((b.status.position - expected).abs(), "exit recovery pos");
            if now >= exit_at + blen {
                match tracks::place(rec.sound[now as usize]) {
                    Some(heard) => record_err((b.status.position - heard as f64).abs(), "exit vs sound"),
                    None => record_err(f64::INFINITY, "exit bad sound"),
                }
            }
        }
    }
    {
        // Pause just after jump with heard before jump -> position lands on heard frame before end; loop stays on.
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + 22_050;
        let j1 = origin + 44_100;
        let out_at = j1 - ms(LOOP_MS + 60.0);
        let pause_heard = j1 - 100;
        let pause_at = j1 + 200;
        let resume_at = pause_at + f + 500;
        let cue_at = resume_at + s + 1_000;
        let total = cue_at + f + 500;
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(places_track, beats_120)))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut)
            .press_heard(pause_at, pause_heard, Press::Play)
            .press(resume_at, Press::Play)
            .press(cue_at, Press::CueDown)
            .press(cue_at + 10, Press::CueUp);
        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &small_blocks);
        let mut made = 0_u64;
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now > pause_at && now < resume_at {
                if b.status.state != State::Paused || b.status.looping.is_none() {
                    bad_meta.get_or_insert_with(|| "pause dropped loop".to_string());
                }
                record_err((b.status.position - 44_000.0).abs(), "pause after jump");
            } else if now > cue_at && now < total {
                if b.status.state != State::Paused || b.status.looping.is_none() {
                    bad_meta.get_or_insert_with(|| "cue dropped loop".to_string());
                }
                record_err((b.status.position - 22_050.0).abs(), "cue in loop");
            }
        }
    }

    // Cross-rate position in a loop (48->44.1 and 44.1->48), anchored to measured kicks.
    for (file_rate, card_rate) in CROSS_PAIRS {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let ratio = r_file / r_card;
        let sc = frames_in(START_MS, card_rate);
        let msc = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        let kick_file: Vec<f64> = (1..=4).map(|i| i as f64 * 0.5 * r_file).collect();
        let kick_frames = tracks::kicks(file_rate, file_rate as usize * 3, &kick_file);
        let beats = Beats::steady(120.0, 0.5, file_rate, kick_frames.len() as u64);
        let track = Track::from_frames(file_rate, &kick_frames);

        let play_at = 200_u64;
        let origin = play_at + sc;
        let in_at = origin + msc(500.0);
        let j1 = origin + msc(1_500.0);
        let j2 = origin + msc(2_500.0);
        let out_at = j1 - msc(LOOP_MS + 60.0);
        let total = origin + msc(3_300.0);
        let script = Script::new(total)
            .press(0, Press::Load(loaded_with_beats(track, beats)))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Cycle(vec![29, 43, 61, 83]));
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        // 6 kicks: 0.5, 1.0 (lap 0), 1.5, 2.0 (lap 1), 2.5, 3.0 (lap 2).
        let kick_track_pos = [0.5 * r_file, 1.0 * r_file, 0.5 * r_file, 1.0 * r_file, 0.5 * r_file, 1.0 * r_file];
        let kick_lap = [0_usize, 0, 1, 1, 2, 2];

        let mut made = 0_u64;
        if found.len() != kick_track_pos.len() {
            record_err(f64::INFINITY, &format!("{tag} kicks missed"));
        }
        for b in &rec.blocks {
            made += b.frames as u64;
            worst_clock = worst_clock.max(made.abs_diff(b.status.frame));
            let now = made;
            if now < origin || now >= total || found.len() != kick_track_pos.len() {
                continue;
            }
            let lap = if now < j1 {
                0_usize
            } else if now < j2 {
                1
            } else {
                2
            };
            let anchor =
                found.iter().zip(&kick_track_pos).zip(&kick_lap).filter(|((_, _), l)| **l == lap).min_by(
                    |((ka, _), _), ((kb, _), _)| (ka.at - now as f64).abs().total_cmp(&(kb.at - now as f64).abs()),
                );
            if let Some(((k, &kf), _)) = anchor {
                let heard_pos = kf + (now as f64 - k.at) * ratio;
                record_err((b.status.position - heard_pos).abs(), &tag);
            }
        }
    }

    if worst_clock > 0 {
        worst_err = worst_err.max(worst_clock as f64);
    }

    let ok = worst_clock == 0 && bad_meta.is_none() && worst_err.is_finite() && worst_err < POSITION_LIMIT_FRAMES;
    let display = if worst_err.is_finite() { format!("{worst_err:.2} fr") } else { "FAILED".to_string() };
    let note = if worst_clock > 0 {
        format!("clock off by {worst_clock} fr")
    } else if let Some(msg) = bad_meta {
        msg
    } else {
        worst_note
    };

    RealMeasurement {
        key: "loop_pos_frames",
        name: "Loop position",
        target: "<1 frame",
        value: worst_err.is_finite().then_some(worst_err),
        display,
        ok,
        info: false,
        time_dependent: false,
        note,
        baseline_values: if worst_err.is_finite() { vec![("loop_pos_frames", worst_err)] } else { Vec::new() },
    }
}

/// Roughness score from `measure::smooth` on the worst lap of a real loop at 44.1 kHz
/// (8 laps of `low_notes` at 127 BPM plus out-of-phase 55.125 Hz bass, both channels). For information.
pub(super) fn measure_loop_smooth(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let rate = RATE;
    let s = frames_in(START_MS, rate);
    let ms = |t: f64| frames_in(t, rate);
    // Keep > 40 ms clear on both sides of the blend so `measure::smooth`'s 46 ms windows see the full join.
    let pre = ms(LOOP_MS + 60.0) as usize;
    let post = ms(80.0) as usize;

    let mut worst_score = f64::NEG_INFINITY;
    let mut worst_where = String::new();
    let mut saw_loop = false;

    let eval_join = |track: &[Frame],
                     joined: &[Frame],
                     jump_out: usize,
                     old_at_jump: usize,
                     new_at_jump: usize,
                     worst_score: &mut f64,
                     worst_where: &mut String,
                     label: &str| {
        if jump_out < pre || jump_out + post > joined.len() || old_at_jump < pre || new_at_jump < pre {
            return;
        }
        if old_at_jump + post > track.len() || new_at_jump + post > track.len() {
            return;
        }
        for ch in 0..2 {
            let old: Vec<f32> = track[old_at_jump - pre..old_at_jump + post].iter().map(|f| f[ch]).collect();
            let new: Vec<f32> = track[new_at_jump - pre..new_at_jump + post].iter().map(|f| f[ch]).collect();
            let mix: Vec<f32> = joined[jump_out - pre..jump_out + post].iter().map(|f| f[ch]).collect();
            let change = smooth::Reference::new(&old, &new).compare(&mix);
            let sc = change.score();
            if sc.is_nan() || sc > *worst_score || worst_where.is_empty() {
                *worst_score = sc;
                *worst_where = format!("{label} (+{:.1}dB L{:.1})", change.added, change.level);
            }
        }
    };

    // 1. 8 laps of `low_notes` at 127 BPM (fractional length, non-harmonic phases).
    {
        let mut low = tracks::low_notes(rate, rate as usize * 3);
        soft_start(&mut low, (rate / 10) as usize);
        let beats = Beats::steady(127.0, 0.503, rate, low.len() as u64);
        let b1 = beats.places()[1];
        let b2 = beats.places()[2];
        let lp = Loop { start: (b1 + 0.5).floor() as u64, length: b2 - b1 };
        let track = Track::from_frames(rate, &low);

        let play_at = 100_u64;
        let origin = play_at + s;
        let j1 = lap_jump_frame(origin, 0, lp, 1, rate, rate);
        let j_end = lap_jump_frame(origin, 0, lp, 9, rate, rate);
        let script = Script::new(j_end + post as u64)
            .press(0, Press::Load(loaded_with_beats(track, beats)))
            .press(0, Press::Quantize(true))
            .press(play_at, Press::Play)
            .press(origin + b1.round() as u64, Press::LoopIn)
            .press(j1 - ms(LOOP_MS + 40.0), Press::LoopOut);

        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        if rec.blocks.iter().any(|b| b.status.looping.is_some()) {
            saw_loop = true;
        }
        for lap in 1..=8_u64 {
            let j = lap_jump_frame(origin, 0, lp, lap, rate, rate) as usize;
            let lap_len = (lp.behind(lap) - lp.behind(lap - 1)) as usize;
            let start = lp.start as usize;
            eval_join(
                &low,
                &rec.sound,
                j,
                start + lap_len,
                start,
                &mut worst_score,
                &mut worst_where,
                &format!("low lap {lap}"),
            );
        }
    }

    // 2. Out-of-phase 55.125 Hz bass (the lab's benchmark: ~4.8 for 40 ms, ~6.7 for 10 ms, ~14.8 for hard cut).
    {
        let bass = tracks::note(rate, rate as usize * 3, 55.125, 0.9);
        let track = Track::from_frames(rate, &bass);
        let start = 10_000_u64;
        let loop_len = 22_000_u64; // 27.5 periods of 55.125 Hz -> exact 180 deg opposite phase
        let play_at = 100_u64;
        let origin = play_at + s;
        let in_at = origin + start;
        let out_at = in_at + loop_len;
        let j2 = out_at + loop_len;
        let script = Script::new(j2 + post as u64 + 256)
            .press(0, Press::Load(loaded_track(track)))
            .press(play_at, Press::Play)
            .press(in_at, Press::LoopIn)
            .press(out_at, Press::LoopOut);

        let mut deck = make(rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        if rec.blocks.iter().any(|b| b.status.looping.is_some()) {
            saw_loop = true;
        }
        eval_join(
            &bass,
            &rec.sound,
            j2 as usize,
            (start + loop_len) as usize,
            start as usize,
            &mut worst_score,
            &mut worst_where,
            "55Hz 180d",
        );
    }

    let ok = saw_loop && worst_score.is_finite();
    let display = if !saw_loop {
        "no loop".to_string()
    } else if worst_score.is_finite() {
        format!("{worst_score:.2}")
    } else {
        "NaN".to_string()
    };
    let note = if !saw_loop { "deck did not loop".to_string() } else { worst_where };

    RealMeasurement {
        key: "loop_smooth",
        name: "Loop smooth",
        target: "info",
        value: ok.then_some(worst_score),
        display,
        ok,
        info: true,
        time_dependent: false,
        note,
        baseline_values: Vec::new(),
    }
}

/// Measures `Loop hold` (<=0.01 dB): on a constant track, another constant on each side, every blend's gains must sum to 1
/// (rules 29 and 31), holding the constant level across normal jumps, late Loop out (shortened and past J),
/// Exit during a blend, Exit just after the jump, a waiting way back, and two Exits, at 44.1/48/96 kHz and
/// blend lengths of 5, 10 and 40 ms.
pub(super) fn measure_loop_hold(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    // Two sides with another sign and size, so that a deck that mixes them is found.
    const LEVELS: Frame = [0.5, -0.3];
    let mut worst_db = 0.0_f64;
    let mut worst_where = String::new();

    for card_rate in [44_100_u32, 48_000, 96_000] {
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let track_len = (card_rate as usize * 6) / 5; // 1.2 s: well clear of frame 0 and EOF in all cases.
        let track = Track::from_frames(card_rate, &vec![LEVELS; track_len]);
        // 300 BPM = 200 ms per beat (beats at 0.2, 0.4, 0.6, 0.8 s), so 40 ms blends stay at full length.
        let beats = Beats::steady(300.0, 0.2, card_rate, track_len as u64);
        // Reuse one deck per card rate so filter tables are only built once per rate.
        let mut deck = make(card_rate);

        for blend_ms in [5.0_f64, 10.0, 40.0] {
            deck.set_loop_blend(blend_ms);

            let case_specs: [(&str, f64, bool, bool); 9] = [
                ("jump", 950.0, true, false),
                ("late 8ms", 750.0, true, false),
                ("late 3ms", 750.0, true, false),
                ("late +60ms", 750.0, true, false),
                ("exit mid", 550.0, true, true),
                ("exit <5ms", 550.0, true, true),
                ("exit after", 550.0, true, true),
                ("exit wait", 750.0, true, true),
                ("two exits", 950.0, true, true),
            ];

            for (idx, (label, total_ms, expect_loop, expect_exit)) in case_specs.into_iter().enumerate() {
                let base_frame = deck.status().frame;
                // Wait past any 10 ms stop fall from the previous case's load before starting playback.
                let play_at = base_frame + f + ms(2.0);
                let origin = play_at + s;
                let mid_1 = origin + ms(400.0 - blend_ms * 0.5);
                let mid_2 = origin + ms(600.0 - blend_ms * 0.5);
                let mid_second_loop = origin + ms(800.0 - blend_ms * 0.5);

                let start = Script::new((origin - base_frame) + ms(total_ms))
                    .press(base_frame, Press::Load(loaded_with_beats(track.clone(), beats.clone())))
                    .press(base_frame, Press::Quantize(true))
                    .press(play_at, Press::Play)
                    .press(origin + ms(200.0), Press::LoopIn);

                let script = match idx {
                    // 1. Normal loop jumps (3 laps).
                    0 => start.press(origin + ms(320.0), Press::LoopOut),
                    // 2a. Late Loop out inside [J - B, J) with >= LOOP_SHORT_MS left (8 ms before J).
                    1 => start.press_heard(origin + ms(392.0), origin + ms(380.0), Press::LoopOut),
                    // 2b. Late Loop out with < LOOP_SHORT_MS left (3 ms before J).
                    2 => start.press_heard(origin + ms(397.0), origin + ms(387.0), Press::LoopOut),
                    // 2c. Late Loop out 60 ms past J.
                    3 => start.press_heard(origin + ms(470.0), origin + ms(460.0), Press::LoopOut),
                    // 3a. Exit in the middle of the blend leaving the heard lap (rule 29 double-blend).
                    4 => start.press(origin + ms(320.0), Press::LoopOut).press_heard(
                        mid_1,
                        mid_1 - ms(10.0),
                        Press::LoopExit,
                    ),
                    // 3b. Exit in the last 2 ms of the blend (< LOOP_SHORT_MS left).
                    5 => start.press(origin + ms(320.0), Press::LoopOut).press_heard(
                        origin + ms(398.0),
                        origin + ms(388.0),
                        Press::LoopExit,
                    ),
                    // 4a. Exit 2 ms after the jump (immediate way back to lap 0).
                    6 => start.press(origin + ms(320.0), Press::LoopOut).press_heard(
                        origin + ms(402.0),
                        origin + ms(392.0),
                        Press::LoopExit,
                    ),
                    // 4b. Exit during lap 2's blend while lap 0 was heard (way back waits until lap 2's blend ends).
                    7 => start.press(origin + ms(320.0), Press::LoopOut).press_heard(
                        mid_2,
                        origin + ms(390.0),
                        Press::LoopExit,
                    ),
                    // 5. Two Exits: back-to-back during an Exit way-back blend, then again on a second loop.
                    _ => start
                        .press(origin + ms(320.0), Press::LoopOut)
                        .press_heard(origin + ms(402.0), origin + ms(392.0), Press::LoopExit)
                        .press_heard(origin + ms(404.0), origin + ms(394.0), Press::LoopExit)
                        .press(origin + ms(600.0), Press::LoopIn)
                        .press(origin + ms(720.0), Press::LoopOut)
                        .press_heard(mid_second_loop, mid_second_loop - ms(10.0), Press::LoopExit)
                        .press_heard(mid_second_loop + ms(2.0), mid_second_loop - ms(8.0), Press::LoopExit),
                };

                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

                let looped = rec.blocks.iter().any(|b| b.status.looping.is_some());
                let exited = rec.blocks.last().is_some_and(|b| b.status.looping.is_none());
                let tag = format!("{} {}ms {label}", rate_label(card_rate), blend_ms as u32);
                if (expect_loop && !looped) || (expect_exit && !exited) {
                    worst_db = f64::INFINITY;
                    worst_where =
                        if expect_loop && !looped { format!("{tag} no loop") } else { format!("{tag} no exit") };
                    continue;
                }

                let mut case_worst = 0.0_f64;
                for &frame in &rec.sound[(origin - base_frame) as usize..] {
                    for (sample, level) in frame.into_iter().zip(LEVELS) {
                        let share = f64::from(sample) / f64::from(level);
                        let err_db = if !share.is_finite() || share <= 0.0 {
                            f64::INFINITY
                        } else {
                            (20.0 * share.log10()).abs()
                        };
                        if err_db.is_nan() || (!case_worst.is_nan() && err_db > case_worst) {
                            case_worst = err_db;
                        }
                    }
                }
                if case_worst.is_nan() || (!worst_db.is_nan() && case_worst > worst_db) || worst_where.is_empty() {
                    worst_db = case_worst;
                    worst_where = tag;
                }
            }
        }
    }

    let ok = worst_db.is_finite() && worst_db <= LOOP_HOLD_LIMIT_DB;
    let display = if worst_db.is_nan() {
        "NaN".to_string()
    } else if !worst_db.is_finite() {
        "inf dB".to_string()
    } else {
        format!("{worst_db:.4} dB")
    };

    RealMeasurement {
        key: "loop_hold_db",
        name: "Loop hold",
        target: "<=0.01 dB",
        value: worst_db.is_finite().then_some(worst_db),
        display,
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if worst_db.is_finite() { vec![("loop_hold_db", worst_db)] } else { Vec::new() },
    }
}
