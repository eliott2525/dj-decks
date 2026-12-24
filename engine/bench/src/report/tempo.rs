//! Measures step-3 tempo and key lock on a real [`Deck`] (rules 40 to 54 of `engine/SPEC.md`).
//!
//! How good the stretched sound itself is, `measure/stretch.rs` and the lab `stretch_lab` measure.

use super::rates::{Complex, Window, tone_gain_and_phase_error, worst_false_note_up_to_20k};
use super::real::{
    RealMeasurement, format_db, loaded_track, pair_label, rate_label, stereo_residual_db, stereo_tone_integrity_ok,
};
use super::{
    BEAT_LIMIT_MS, CLICK_LIMIT_DB, FALSE_NOTES_LIMIT_DB, HIGH_NOTES_LIMIT_DB, NOISE_LIMIT_DB, PITCH_LIMIT_CENTS, RATE,
    SHAPE_LIMIT_DB, SLOW_LIMIT_SHARE, SPEED_LIMIT_PCT, soft_start,
};
use crate::guard;
use crate::measure;
use crate::run::{Blocks, Script, run};
use crate::tracks;
use deck_core::{
    Beats, CHUNK, Deck, Frame, KEY_LOCK_READY_MS, LOOP_MS, Loaded, Loop, MakeStretch, Press, SILENCE, START_MS,
    STOP_MS, Stamped, Stretch, TEMPO_MAX, TEMPO_MS, Track, frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

/// Beat timing limit with key lock on (`engine/SPEC.md`: "1 ms with it").
pub const KEY_LOCK_BEAT_LIMIT_MS: f64 = 1.0;

const BLOCK: usize = 256;
const LEVEL: f64 = 0.9;
const AUDIBLE_MAX_HZ: f64 = 20_000.0;
const WIN_LEN: usize = 8_192;
const FFT_LEN: usize = 16_384;
const KAISER_BETA: f64 = 14.0;
const STEREO_PHASE_TOL_RAD: f64 = 0.02;

/// A plain grain machine, with which the report tests itself. The real deck is measured with the machine of the app.
pub const KEY_LOCK_STRETCH: MakeStretch = make_simple_stretch;

/// Builds a lightweight Hann overlap-add grain machine with zero timing offset and no allocations in `grain`.
pub fn make_simple_stretch(rate: u32) -> Box<dyn Stretch> {
    Box::new(SimpleStretch::new(rate))
}

struct SimpleStretch {
    hop: usize,
    hann: Box<[f32]>,
    tail: Box<[Frame]>,
}

impl SimpleStretch {
    fn new(rate: u32) -> Self {
        // 6 ms hop (12 ms Hann window): overlap shift is < 1 ms even at +16%, and > 3 kHz sidelobes stay < -100 dB.
        let hop = (frames_in(6.0, rate.max(1)) as usize).max(32);
        let len = 2 * hop;
        let hann: Box<[f32]> = (0..len).map(|i| (0.5 * (1.0 - (TAU * i as f64 / len as f64).cos())) as f32).collect();
        let tail = vec![SILENCE; hop].into_boxed_slice();
        Self { hop, hann, tail }
    }
}

impl Stretch for SimpleStretch {
    fn hop(&self) -> usize {
        self.hop
    }

    fn reach(&self) -> usize {
        self.hop
    }

    fn behind(&self) -> usize {
        self.hop
    }

    fn lead(&self) -> usize {
        1
    }

    fn begin(&mut self) {
        self.tail.fill(SILENCE);
    }

    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        let h = self.hop;
        for i in 0..h {
            let w0 = self.hann[i];
            let w1 = self.hann[h + i];
            let m0 = material[i];
            let m1 = material[h + i];
            out[i] = [self.tail[i][0] + m0[0] * w0, self.tail[i][1] + m0[1] * w0];
            self.tail[i] = [m1[0] * w1, m1[1] * w1];
        }
    }
}

fn loaded_with_beats(track: Arc<Track>, beats: Beats) -> Loaded {
    Loaded { track, beats: Arc::new(beats) }
}

/// Exact analytical track position along a piecewise-linear speed ramp (rule 41).
struct ExactLine {
    file_rate: u32,
    card_rate: u32,
    ramp_len: u64,
    seg_frame: u64,
    seg_pos: f64,
    a: f64,
    b: f64,
    active_ramp: u64,
}

impl ExactLine {
    fn new(origin: u64, start_pos: f64, start_tempo: f64, file_rate: u32, card_rate: u32) -> Self {
        let speed = 1.0 + start_tempo.clamp(-TEMPO_MAX, TEMPO_MAX);
        Self {
            file_rate,
            card_rate,
            ramp_len: frames_in(TEMPO_MS, card_rate).max(1),
            seg_frame: origin,
            seg_pos: start_pos,
            a: speed,
            b: speed,
            active_ramp: 0,
        }
    }

    fn speed_at(&self, frame: u64) -> f64 {
        if frame <= self.seg_frame || self.active_ramp == 0 {
            return self.a;
        }
        let k = frame - self.seg_frame;
        if k >= self.active_ramp { self.b } else { self.a + (self.b - self.a) * (k as f64 / self.active_ramp as f64) }
    }

    fn pos_at(&self, frame: u64) -> f64 {
        let ratio = f64::from(self.file_rate) / f64::from(self.card_rate);
        if frame <= self.seg_frame {
            return self.seg_pos - (self.seg_frame - frame) as f64 * self.a * ratio;
        }
        let dt = frame - self.seg_frame;
        if self.active_ramp == 0 {
            self.seg_pos + dt as f64 * self.a * ratio
        } else if dt <= self.active_ramp {
            let k = dt as f64;
            let r = self.active_ramp as f64;
            self.seg_pos + (self.a * k + (self.b - self.a) * k * k / (2.0 * r)) * ratio
        } else {
            let r = self.active_ramp as f64;
            let end_pos = self.seg_pos + 0.5 * (self.a + self.b) * r * ratio;
            end_pos + (dt - self.active_ramp) as f64 * self.b * ratio
        }
    }

    fn move_to(&mut self, at: u64, tempo: f64) {
        let p = self.pos_at(at);
        let s = self.speed_at(at);
        self.seg_frame = at;
        self.seg_pos = p;
        self.a = s;
        self.b = 1.0 + tempo.clamp(-TEMPO_MAX, TEMPO_MAX);
        self.active_ramp = self.ramp_len;
    }

    /// Continuous output frame at which the current line crosses `target_pos` (for frames >= `self.seg_frame`).
    fn frame_for_pos(&self, target_pos: f64) -> f64 {
        let ratio = f64::from(self.file_rate) / f64::from(self.card_rate);
        let dp = (target_pos - self.seg_pos) / ratio;
        if dp <= 0.0 {
            return self.seg_frame as f64 + dp / self.a;
        }
        if self.active_ramp == 0 {
            return self.seg_frame as f64 + dp / self.a;
        }
        let r = self.active_ramp as f64;
        let ramp_dp = 0.5 * (self.a + self.b) * r;
        if dp >= ramp_dp {
            return (self.seg_frame + self.active_ramp) as f64 + (dp - ramp_dp) / self.b;
        }
        // Solve a*k + ((b - a)/(2r)) * k^2 = dp for k in [0, r].
        let diff = self.b - self.a;
        if diff.abs() < 1e-12 {
            self.seg_frame as f64 + dp / self.a
        } else {
            let disc = (self.a * self.a + 2.0 * diff * dp / r).max(0.0);
            let k = (-self.a + disc.sqrt()) * r / diff;
            self.seg_frame as f64 + k
        }
    }
}

/// Measures `Tempo noise` (<-90 dB) and `Tempo speed` (<=0.001%) on pure notes from -16% to +16%
/// across all usual rate pairs (44.1, 48, 96 kHz).
pub(super) fn measure_tempo_noise_and_speed(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    const HZ: f64 = 440.0;
    let usual = [44_100_u32, 48_000, 96_000];
    let full_tempos = [-0.16, -0.12, -0.08, -0.04, -0.01, 0.0, 0.01, 0.04, 0.08, 0.12, 0.16];
    let pair_tempos = [-0.16, -0.07, 0.07, 0.16];

    let mut worst_noise_db = f64::NEG_INFINITY;
    let mut worst_speed_pct = 0.0_f64;
    let mut noise_missing = false;
    let mut speed_missing = false;
    let mut noise_where = String::new();
    let mut speed_where = String::new();

    // Pre-build one 440 Hz note track per file rate (1.2 s is enough for +16% over 0.6 s + settle).
    let tracks_440: Vec<(u32, Arc<Track>)> = usual
        .iter()
        .map(|&fr| {
            let frames = tracks::note(fr, (f64::from(fr) * 1.4).ceil() as usize, HZ, LEVEL);
            (fr, Track::from_frames(fr, &frames))
        })
        .collect();

    for &(file_rate, ref track) in &tracks_440 {
        for card_rate in usual {
            let tempos: &[f64] =
                if (file_rate == 44_100 && card_rate == 44_100) || (file_rate == 48_000 && card_rate == 44_100) {
                    &full_tempos
                } else {
                    &pair_tempos
                };
            let s = frames_in(START_MS, card_rate);
            let settle = frames_in(50.0, card_rate);
            let steady_len = (f64::from(card_rate) * 0.6).round() as u64;
            let play_at = 64_u64;
            let total = play_at + s + settle + steady_len + frames_in(10.0, card_rate);

            for &tempo in tempos {
                let speed = 1.0 + tempo;
                let expected_hz = HZ * speed;
                let script = Script::new(total)
                    .press(0, Press::Load(loaded_track(track.clone())))
                    .press(0, Press::Tempo(tempo))
                    .press(play_at, Press::Play);
                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

                let from = (play_at + s + settle) as usize;
                let slice = &rec.sound[from..from + steady_len as usize];
                let tag = format!("{} {:+.0}%", pair_label(file_rate, card_rate), tempo * 100.0);

                if !stereo_tone_integrity_ok(slice, card_rate, expected_hz, LEVEL) {
                    worst_noise_db = worst_noise_db.max(0.0);
                    noise_where = format!("{tag} L/R bad");
                }

                let left: Vec<Frame> = slice.iter().map(|&[l, _]| [l, l]).collect();
                let right: Vec<Frame> = slice.iter().map(|&[_, r]| [r, r]).collect();
                for view in [slice, &left, &right] {
                    match measure::pitch(view, card_rate) {
                        Some(got) => {
                            let err_pct = ((got - expected_hz).abs() / expected_hz) * 100.0;
                            if err_pct >= worst_speed_pct || speed_where.is_empty() {
                                worst_speed_pct = err_pct;
                                speed_where = tag.clone();
                            }
                        }
                        None => {
                            speed_missing = true;
                            speed_where = format!("no tone {tag}");
                        }
                    }
                    match measure::noise(view, card_rate) {
                        Some(db) => {
                            if db.is_nan()
                                || (!worst_noise_db.is_nan() && db >= worst_noise_db)
                                || noise_where.is_empty()
                            {
                                worst_noise_db = db;
                                noise_where = tag.clone();
                            }
                        }
                        None => {
                            noise_missing = true;
                            noise_where = format!("no tone {tag}");
                        }
                    }
                }
            }
        }
    }

    let noise_ok = !noise_missing && !worst_noise_db.is_nan() && worst_noise_db < NOISE_LIMIT_DB;
    let speed_ok = !speed_missing && worst_speed_pct.is_finite() && worst_speed_pct <= SPEED_LIMIT_PCT;

    vec![
        RealMeasurement {
            key: "tempo_noise_db",
            name: "Tempo noise",
            target: "<-90 dB",
            value: (!noise_missing && !worst_noise_db.is_nan()).then_some(worst_noise_db),
            display: if noise_missing { "none".to_string() } else { format_db(worst_noise_db) },
            ok: noise_ok,
            info: false,
            time_dependent: false,
            note: noise_where,
            baseline_values: if !noise_missing && !worst_noise_db.is_nan() {
                vec![("tempo_noise_db", worst_noise_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "tempo_speed_pct",
            name: "Tempo speed",
            target: "<=0.001%",
            value: (!speed_missing && worst_speed_pct.is_finite()).then_some(worst_speed_pct),
            display: if speed_missing { "none".to_string() } else { format!("{worst_speed_pct:.5}%") },
            ok: speed_ok,
            info: false,
            time_dependent: false,
            note: speed_where,
            baseline_values: if !speed_missing && worst_speed_pct.is_finite() {
                vec![("tempo_speed_pct", worst_speed_pct)]
            } else {
                Vec::new()
            },
        },
    ]
}

fn push_unique(list: &mut Vec<f64>, hz: f64, file_nyq: f64) {
    if !hz.is_finite() || hz < 50.0 || hz >= 0.99 * file_nyq {
        return;
    }
    if list.iter().all(|&existing| (existing - hz).abs() > 100.0) {
        list.push(hz);
    }
}

/// Measures `Tempo false` (aliasing up to 20 kHz, <-90 dB) and `Tempo high` (passband loudness, <=0.1 dB)
/// at moving speeds, catching filters that fail to follow `speed` (rule 47).
pub(super) fn measure_tempo_false_and_high_notes(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let win = Window::kaiser(WIN_LEN, KAISER_BETA);
    let mut fft_buf = vec![Complex::default(); FFT_LEN];

    // Rate pairs + tempos where `speed * file_rate` crosses card Nyquist (aliasing) or stays below it (imaging).
    let cases: [(u32, u32, f64); 10] = [
        (44_100, 44_100, 0.16),
        (44_100, 44_100, 0.08),
        (44_100, 44_100, -0.16),
        (48_000, 44_100, 0.16),
        (48_000, 44_100, -0.16),
        (44_100, 48_000, 0.16),
        (44_100, 48_000, -0.16),
        (48_000, 48_000, 0.16),
        (96_000, 44_100, 0.16),
        (44_100, 96_000, 0.16),
    ];

    let mut worst_false_db = f64::NEG_INFINITY;
    let mut worst_false_note = String::new();
    let mut worst_high_abs = 0.0_f64;
    let mut worst_high_note = String::new();
    let mut bad_stereo: Option<String> = None;

    for (file_rate, card_rate, tempo) in cases {
        let speed = 1.0 + tempo;
        let file_nyq = 0.5 * f64::from(file_rate);
        let card_nyq = 0.5 * f64::from(card_rate);
        let eff_file_nyq = file_nyq * speed;
        let low_nyq = eff_file_nyq.min(card_nyq);
        let pass_max_out = AUDIBLE_MAX_HZ.min(0.9 * low_nyq);

        // Passband tones specified by their output frequency.
        let high_file_freqs = [1_000.0 / speed, 0.75 * pass_max_out / speed, pass_max_out / speed];

        // Limit-straddling tones: near lower Nyquist AND above card Nyquist when speed pushes them past it.
        let mut false_file_freqs = Vec::new();
        push_unique(&mut false_file_freqs, 0.90 * low_nyq / speed, file_nyq);
        push_unique(&mut false_file_freqs, 0.96 * low_nyq / speed, file_nyq);
        if eff_file_nyq > card_nyq {
            // Aliases landing right below 20 kHz, at 18.8 kHz, and near 1.05x card Nyquist.
            for out_hz in
                [f64::from(card_rate) - 19_500.0, f64::from(card_rate) - 18_800.0, 1.05 * card_nyq, 0.96 * eff_file_nyq]
            {
                if out_hz > card_nyq {
                    push_unique(&mut false_file_freqs, out_hz / speed, file_nyq);
                }
            }
        }

        let mut combined: Vec<(f64, bool, bool)> = Vec::new();
        for f in high_file_freqs {
            combined.push((f, true, false));
        }
        for f in false_file_freqs {
            if let Some(e) = combined.iter_mut().find(|(hz, _, _)| (*hz - f).abs() < 1.0) {
                e.2 = true;
            } else {
                combined.push((f, false, true));
            }
        }

        let s = frames_in(START_MS, card_rate);
        let play_at = 64_u64;
        let settle = frames_in(40.0, card_rate);
        let total_out = play_at + s + settle + WIN_LEN as u64 + frames_in(5.0, card_rate);
        let file_frames =
            ((total_out as f64 / f64::from(card_rate) * speed + 0.08) * f64::from(file_rate)).ceil() as usize;
        let tag = format!("{} {:+.0}%", pair_label(file_rate, card_rate), tempo * 100.0);

        for (file_hz, check_high, check_false) in combined {
            let out_hz = file_hz * speed;
            let track = Track::from_frames(file_rate, &tracks::note(file_rate, file_frames, file_hz, LEVEL));
            let script = Script::new(total_out)
                .press(0, Press::Load(loaded_track(track)))
                .press(0, Press::Tempo(tempo))
                .press(play_at, Press::Play);
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let from = (play_at + s + settle) as usize;
            let slice = &rec.sound[from..from + WIN_LEN];

            if check_high {
                let (signed_db, phase_err) = tone_gain_and_phase_error(slice, card_rate, out_hz, &win);
                if phase_err > STEREO_PHASE_TOL_RAD && bad_stereo.is_none() {
                    bad_stereo = Some(format!("{tag} L/R {:.0}deg", phase_err.to_degrees()));
                }
                let abs_db = signed_db.abs();
                if abs_db.is_nan()
                    || (!worst_high_abs.is_nan() && abs_db >= worst_high_abs)
                    || worst_high_note.is_empty()
                {
                    worst_high_abs = abs_db;
                    worst_high_note = format!("{tag} {:.1}k ({signed_db:+.2})", out_hz / 1000.0);
                }
            }
            if check_false {
                let (db, spur_hz) = worst_false_note_up_to_20k(slice, card_rate, out_hz, &win, &mut fft_buf);
                if db.is_nan() || (!worst_false_db.is_nan() && db > worst_false_db) || worst_false_note.is_empty() {
                    worst_false_db = db;
                    worst_false_note = format!("{tag} {:.1}k@{:.1}k", out_hz / 1000.0, spur_hz / 1000.0);
                }
            }
        }
    }

    let false_ok = !worst_false_db.is_nan() && worst_false_db < FALSE_NOTES_LIMIT_DB;
    let high_ok = bad_stereo.is_none() && worst_high_abs.is_finite() && worst_high_abs <= HIGH_NOTES_LIMIT_DB;
    if let Some(err) = bad_stereo {
        worst_high_note = err;
    }

    vec![
        RealMeasurement {
            key: "tempo_false_db",
            name: "Tempo false",
            target: "<-90 dB",
            value: (!worst_false_db.is_nan()).then_some(worst_false_db),
            display: format_db(worst_false_db),
            ok: false_ok,
            info: false,
            time_dependent: false,
            note: worst_false_note,
            baseline_values: if !worst_false_db.is_nan() {
                vec![("tempo_false_db", worst_false_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "tempo_high_db",
            name: "Tempo high",
            target: "<=0.1 dB",
            value: worst_high_abs.is_finite().then_some(worst_high_abs),
            display: if worst_high_abs.is_finite() { format!("{worst_high_abs:.3} dB") } else { "inf dB".to_string() },
            ok: high_ok,
            info: false,
            time_dependent: false,
            note: worst_high_note,
            baseline_values: if worst_high_abs.is_finite() {
                vec![("tempo_high_db", worst_high_abs)]
            } else {
                Vec::new()
            },
        },
    ]
}

/// Measures `Tempo clicks` (<-80 dB) when the tempo moves: full swings (-16%..+16%), rapid interrupted ramps,
/// crossings back to 0% (catching fraction loss at 0%), moves during a 2 ms start rise, and moves during a stop fall.
pub(super) fn measure_tempo_clicks(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let pairs = [(44_100, 44_100), (48_000, 48_000), (96_000, 96_000), (48_000, 44_100), (44_100, 48_000)];
    let mut worst_db = f64::NEG_INFINITY;
    let mut worst_where = String::new();

    for (file_rate, card_rate) in pairs {
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let f = frames_in(STOP_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        let mut low = tracks::low_notes(file_rate, file_rate as usize * 4);
        soft_start(&mut low, (file_rate / 10) as usize);
        let track = Track::from_frames(file_rate, &low);

        // Scenario 1: Full swings, interrupted 10 ms ramps, and repeated returns to 0% on non-integer positions.
        let mut s1 = Script::new(0).press(0, Press::Load(loaded_track(track.clone()))).press(ms(20.0), Press::Play);
        let mut t = ms(20.0) + s + ms(180.0);
        for &(to, step_ms) in &[
            (0.16, 40.0),
            (-0.16, 40.0),
            (0.0, 40.0),
            (0.05, 3.0),
            (-0.08, 4.0),
            (0.14, 5.0),
            (0.0, 25.0),
            (-0.12, 3.0),
            (0.0, 25.0),
            (0.09, 25.0),
            (0.0, 40.0),
        ] {
            s1 = s1.press(t, Press::Tempo(to));
            t += ms(step_ms);
        }
        s1.frames = t + ms(120.0);

        // Scenario 2: Move during the 2 ms start rise (rule 42) and during a 10 ms stop fall (rule 43).
        let t0 = ms(20.0);
        let pause1 = t0 + s + ms(250.0);
        let play2 = pause1 + f + ms(30.0);
        let pause2 = play2 + s + ms(200.0);
        let s2 = Script::new(pause2 + f + ms(60.0))
            .press(0, Press::Load(loaded_track(track)))
            .press(t0, Press::Play)
            .press(t0 + ms(1.0), Press::Tempo(0.16))
            .press(pause1, Press::Play)
            .press(pause1 + ms(4.0), Press::Tempo(-0.16))
            .press(play2, Press::Play)
            .press(play2 + ms(0.8), Press::Tempo(0.08))
            .press(pause2, Press::Play)
            .press(pause2 + ms(3.0), Press::Tempo(0.0));

        for (lbl, script, blk) in [("swings", s1.clone(), BLOCK), ("swings 128", s1, 128), ("rise/fall", s2, BLOCK)] {
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(blk));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_db.is_nan() && c.db > worst_db) || worst_where.is_empty() {
                worst_db = c.db;
                worst_where = format!("{tag} {lbl} @{:.2}s", c.frame as f64 / r_card);
            }
        }
    }

    let ok = !worst_db.is_nan() && worst_db < CLICK_LIMIT_DB;
    RealMeasurement {
        key: "tempo_click_db",
        name: "Tempo clicks",
        target: "<-80 dB",
        value: (!worst_db.is_nan()).then_some(worst_db),
        display: format_db(worst_db),
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !worst_db.is_nan() { vec![("tempo_click_db", worst_db)] } else { Vec::new() },
    }
}

/// Measures `Tempo 1k moves` (<=0.1 ms): kicks after 1,000 tempo moves (including 200 returns to 0% to catch
/// any deck that loses fractional position at 0%) against the exact integral of rule 41.
pub(super) fn measure_tempo_1k_moves(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let mut worst_ms = 0.0_f64;
    let mut worst_where = String::new();
    let mut missed = false;

    for (file_rate, card_rate) in [(44_100_u32, 44_100_u32), (48_000, 44_100)] {
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);
        let play_at = 200_u64;
        let origin = play_at + s;

        let mut line = ExactLine::new(origin, 0.0, 0.0, file_rate, card_rate);
        let mut moves: Vec<(u64, f64)> = Vec::with_capacity(1_000);
        let mut t = origin + ms(220.0);
        for i in 0..1_000_usize {
            // First 400 moves: 200 bumps (+0.08% -> 0%), each adding ~0.35 track frames before settling at 0%,
            // so even rounding-to-nearest (not only truncation) at 0% drifts by ~1.6 ms.
            // Remaining 600 moves: rapid wide sweeps across -16%..+16% with interrupted ramps.
            let (tempo, step_ms) = if i < 400 {
                if i.is_multiple_of(2) { (0.0008, 12.0) } else { (0.0, 12.0) }
            } else if i % 5 == 4 {
                (0.0, 14.0)
            } else {
                let phase = ((i * 37) % 33) as f64 - 16.0;
                let step = match i % 5 {
                    0 => 3.0,
                    1 => 7.0,
                    2 => 4.0,
                    _ => 12.0,
                };
                ((phase / 100.0).clamp(-TEMPO_MAX, TEMPO_MAX), step)
            };
            line.move_to(t, tempo);
            moves.push((t, tempo));
            t += ms(step_ms);
        }
        // Final move back to 0% so kicks after the 1,000 moves play at normal pitch (1.0x) and exact sum.
        let settle_at = t + ms(30.0);
        let k1_out = settle_at + ms(250.0);
        let k2_out = settle_at + ms(750.0);
        let k1_pos = line.pos_at(k1_out);
        let k2_pos = line.pos_at(k2_out);

        let track_len = (k2_pos + 0.5 * f64::from(file_rate)).ceil() as usize;
        let kick_frames = tracks::kicks(file_rate, track_len, &[k1_pos, k2_pos]);
        let track = Track::from_frames(file_rate, &kick_frames);

        let total = k2_out + ms(320.0);
        let mut script = Script::new(total).press(0, Press::Load(loaded_track(track))).press(play_at, Press::Play);
        for &(at, tempo) in &moves {
            script = script.press(at, Press::Tempo(tempo));
        }

        let mut deck = make(card_rate);
        let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
        let found = measure::kicks(&rec.sound, card_rate, 1.0);
        let expected = [k1_out as f64, k2_out as f64];
        if found.len() != expected.len() {
            missed = true;
            worst_where = format!("{tag} found {}/{}", found.len(), expected.len());
        } else {
            for (k, &exp) in found.iter().zip(&expected) {
                let err_ms = ((k.at - exp).abs() + k.apart / 2.0) / f64::from(card_rate) * 1000.0;
                if err_ms >= worst_ms || worst_where.is_empty() {
                    worst_ms = err_ms;
                    worst_where = format!("{tag} 1000 moves");
                }
            }
        }
        // Also check reported status position at the end against the exact sum.
        if let Some(last) = rec.blocks.last() {
            let pos_err_ms =
                (last.status.position - line.pos_at(last.status.frame)).abs() / f64::from(file_rate) * 1000.0;
            if pos_err_ms > worst_ms {
                worst_ms = pos_err_ms;
                worst_where = format!("{tag} status pos");
            }
        }
    }

    let ok = !missed && worst_ms.is_finite() && worst_ms <= BEAT_LIMIT_MS;
    RealMeasurement {
        key: "tempo_moves_ms",
        name: "Tempo 1k moves",
        target: "<=0.1 ms",
        value: (!missed && worst_ms.is_finite()).then_some(worst_ms),
        display: if missed { "missed".to_string() } else { format!("{worst_ms:.3} ms") },
        ok,
        info: false,
        time_dependent: false,
        note: worst_where,
        baseline_values: if !missed && worst_ms.is_finite() { vec![("tempo_moves_ms", worst_ms)] } else { Vec::new() },
    }
}

/// Measures a loop while the tempo moves: `Tempo loop beat` (<=0.1 ms) and `Tempo loop clk` (<-80 dB).
pub(super) fn measure_tempo_loop(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut worst_beat_ms = 0.0_f64;
    let mut worst_click_db = f64::NEG_INFINITY;
    let mut beat_missed = false;
    let mut beat_where = String::new();
    let mut click_where = String::new();

    for (file_rate, card_rate) in [(44_100_u32, 44_100_u32), (48_000, 44_100), (44_100, 48_000)] {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        // Part A: Clicks on `low_notes` in a loop while the tempo swings across blends (rule 46).
        // 127 BPM (2 beats = 0.945 s) avoids integer-second periodicity in `low_notes` so a hard cut always clicks.
        {
            let mut low = tracks::low_notes(file_rate, file_rate as usize * 4);
            soft_start(&mut low, (file_rate / 10) as usize);
            let beats = Beats::steady(127.0, 0.5, file_rate, low.len() as u64);
            let track = Track::from_frames(file_rate, &low);
            let play_at = 100_u64;
            let origin = play_at + s;
            let in_at = origin + ms(500.0);
            let out_at = origin + ms(1_320.0);
            // Swing tempo before, during and after the scheduled blends (~1.44 s, ~2.38 s, ~3.32 s).
            let script = Script::new(origin + ms(3_700.0))
                .press(0, Press::Load(loaded_with_beats(track, beats)))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press(out_at, Press::LoopOut)
                .press(origin + ms(1_420.0), Press::Tempo(0.16))
                .press(origin + ms(1_850.0), Press::Tempo(-0.16))
                .press(origin + ms(2_400.0), Press::Tempo(0.10))
                .press(origin + ms(2_900.0), Press::Tempo(0.0));
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            if !rec.blocks.iter().any(|b| b.status.looping.is_some()) {
                worst_click_db = f64::INFINITY;
                click_where = format!("{tag} no loop");
            } else {
                let c = measure::click(&rec.sound, card_rate);
                if c.db.is_nan() || (!worst_click_db.is_nan() && c.db > worst_click_db) || click_where.is_empty() {
                    worst_click_db = c.db;
                    click_where = format!("{tag} loop move @{:.2}s", c.frame as f64 / r_card);
                }
            }
        }

        // Part B: Kicks in a 2-beat loop (120 BPM) across stepped tempos (+8%, -10%, +16%, 0%).
        // Each kick plays at a steady speed so `measure::kicks(..., speed)` measures its exact onset.
        {
            let kick_at = [0.5 * r_file, 1.0 * r_file];
            let frames = tracks::kicks(file_rate, file_rate as usize * 3, &kick_at);
            let beats = Beats::steady(120.0, 0.5, file_rate, frames.len() as u64);
            let lp = Loop { start: (0.5 * r_file).round() as u64, length: r_file };
            let track = Track::from_frames(file_rate, &frames);

            let play_at = 200_u64;
            let origin = play_at + s;
            let in_at = origin + ms(500.0);
            // Must precede the first tempo move (at origin + 1350 ms) while still snapping to the 1.5 s beat.
            let out_at = origin + ms(1_300.0);

            // Issue tempo moves cleanly between kicks (280 ms after a kick, when the 200 ms kick is over).
            let mut line = ExactLine::new(origin, 0.0, 0.0, file_rate, card_rate);
            let mut script = Script::new(0)
                .press(0, Press::Load(loaded_with_beats(track, beats)))
                .press(0, Press::Quantize(true))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press(out_at, Press::LoopOut);

            let mut expected: Vec<(f64, f64)> = Vec::new();
            // Lap 0 kicks at 0.5 s and 1.0 s (speed 1.0).
            expected.push((line.frame_for_pos(0.5 * r_file), 1.0));
            expected.push((line.frame_for_pos(1.0 * r_file), 1.0));

            let lap_tempos = [0.08_f64, -0.10, 0.16, 0.0];
            for (idx, &tempo) in lap_tempos.iter().enumerate() {
                let lap = (idx + 1) as u64;
                // Move tempo 150 ms before this lap's jump (well after previous kick ended, settles before jump).
                let jump_straight = lp.start as f64 + lp.behind(lap) as f64;
                let move_at = (line.frame_for_pos(jump_straight) - ms(150.0) as f64).round() as u64;
                line.move_to(move_at, tempo);
                script = script.press(move_at, Press::Tempo(tempo));
                let spd = 1.0 + tempo;
                let k1 = line.frame_for_pos(jump_straight);
                let k2 = line.frame_for_pos(jump_straight + 0.5 * r_file);
                expected.push((k1, spd));
                expected.push((k2, spd));
            }
            let last_kick = expected.last().map_or(origin as f64, |&(k, _)| k);
            script.frames = (last_kick + ms(320.0) as f64).ceil() as u64;

            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

            // Check each kick in its own local slice with its exact playback speed.
            for (k_idx, &(exp_at, spd)) in expected.iter().enumerate().skip(2) {
                let lo = (exp_at - 0.06 * r_card).max(0.0) as usize;
                let hi = ((exp_at + 0.28 * r_card) as usize).min(rec.sound.len());
                let found = measure::kicks(&rec.sound[lo..hi], card_rate, spd);
                if found.len() != 1 {
                    beat_missed = true;
                    beat_where = format!("{tag} kick #{k_idx} missed");
                } else {
                    let got = lo as f64 + found[0].at;
                    let err_ms = ((got - exp_at).abs() + found[0].apart / 2.0) / r_card * 1000.0;
                    if err_ms >= worst_beat_ms || beat_where.is_empty() {
                        worst_beat_ms = err_ms;
                        beat_where = format!("{tag} {:+.0}%", (spd - 1.0) * 100.0);
                    }
                }
            }
        }
    }

    let beat_ok = !beat_missed && worst_beat_ms.is_finite() && worst_beat_ms <= BEAT_LIMIT_MS;
    let click_ok = !worst_click_db.is_nan() && worst_click_db < CLICK_LIMIT_DB;

    vec![
        RealMeasurement {
            key: "tempo_loop_beat_ms",
            name: "Tempo loop beat",
            target: "<=0.1 ms",
            value: (!beat_missed && worst_beat_ms.is_finite()).then_some(worst_beat_ms),
            display: if beat_missed { "missed".to_string() } else { format!("{worst_beat_ms:.3} ms") },
            ok: beat_ok,
            info: false,
            time_dependent: false,
            note: beat_where,
            baseline_values: if !beat_missed && worst_beat_ms.is_finite() {
                vec![("tempo_loop_beat_ms", worst_beat_ms)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "tempo_loop_click_db",
            name: "Tempo loop clk",
            target: "<-80 dB",
            value: (!worst_click_db.is_nan()).then_some(worst_click_db),
            display: format_db(worst_click_db),
            ok: click_ok,
            info: false,
            time_dependent: false,
            note: click_where,
            baseline_values: if !worst_click_db.is_nan() {
                vec![("tempo_loop_click_db", worst_click_db)]
            } else {
                Vec::new()
            },
        },
    ]
}

/// Measures key lock (rules 48 to 54):
/// - `KL 1st kick`: the kick right after Play is the natural track itself (not stretched, <-60 dB attack residual,
///   and bit-for-bit exact at 0%).
/// - `KL beat`: where each later stretched kick lands (<=1.0 ms) at -8%, +4%, +8%, +16% across same/cross rates.
/// - `KL switch clk`: clicks when switching natural->stretched, direct<->stretched, and rapid 50/s toggles (<-80 dB).
/// - `KL loop clk` and `KL loop beat`: loop joins with key lock on (early Out, late Out, Exit) for clicks and kicks.
///
/// Detailed sound-quality rows from `measure/stretch.rs` will join this vector once the step-3 contest finishes.
pub(super) fn measure_key_lock(make: &dyn Fn(u32) -> Box<dyn Deck>) -> Vec<RealMeasurement> {
    let mut worst_first_db = f64::NEG_INFINITY;
    let mut first_where = String::new();
    let mut first_not_exact_zero = false;

    let mut worst_beat_ms = 0.0_f64;
    let mut beat_missed = false;
    let mut beat_where = String::new();

    let mut worst_switch_db = f64::NEG_INFINITY;
    let mut switch_where = String::new();

    let mut worst_loop_clk_db = f64::NEG_INFINITY;
    let mut loop_clk_where = String::new();

    let mut worst_loop_beat_ms = 0.0_f64;
    let mut loop_beat_missed = false;
    let mut loop_beat_where = String::new();

    let mut worst_pitch_cents = 0.0_f64;
    let mut pitch_missed = false;
    let mut pitch_where = String::new();

    let pairs = [(44_100_u32, 44_100_u32), (48_000, 44_100)];

    for (file_rate, card_rate) in pairs {
        let r_file = f64::from(file_rate);
        let r_card = f64::from(card_rate);
        let s = frames_in(START_MS, card_rate);
        let ms = |t: f64| frames_in(t, card_rate);
        let tag = pair_label(file_rate, card_rate);

        // 1. First kick after Play is natural (track itself) + later kicks land within 1 ms across tempos.
        let kick_secs = [0.0_f64, 0.5, 1.0, 1.5, 2.0];
        let kick_file: Vec<f64> = kick_secs.iter().map(|&t| t * r_file).collect();
        let kick_frames = tracks::kicks(file_rate, file_rate as usize * 3, &kick_file);
        let kick_track = Track::from_frames(file_rate, &kick_frames);

        // At 0% with key lock on, same-rate output must stay bit-for-bit identical to the file (rule 49).
        if file_rate == card_rate {
            let play_at = 200_u64;
            let total = play_at + s + ms(1_200.0);
            let script = Script::new(total)
                .press(0, Press::Load(loaded_track(kick_track.clone())))
                .press(0, Press::KeyLock(true))
                .press(play_at, Press::Play);
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let from = (play_at + s) as usize;
            let check_len = ms(1_000.0) as usize;
            for (&g, &w) in rec.sound[from..from + check_len].iter().zip(&kick_frames[..check_len]) {
                if g[0].to_bits() != w[0].to_bits() || g[1].to_bits() != w[1].to_bits() {
                    first_not_exact_zero = true;
                    break;
                }
            }
        }

        let attack_len = ms(5.0) as usize;
        let ref_attack = if file_rate == card_rate {
            kick_frames[..attack_len].to_vec()
        } else {
            tracks::kicks(card_rate, attack_len, &[0.0])
        };

        for &tempo in &[-0.08_f64, 0.04, 0.08, 0.16] {
            let speed = 1.0 + tempo;
            let play_at = 200_u64;
            let origin = play_at + s;
            let last_kick_out = origin as f64 + (2.0 / speed) * r_card;
            let total = (last_kick_out + 0.35 * r_card).ceil() as u64;
            let script = Script::new(total)
                .press(0, Press::Load(loaded_track(kick_track.clone())))
                .press(0, Press::KeyLock(true))
                .press(0, Press::Tempo(tempo))
                .press(play_at, Press::Play);
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            if rec.blocks.last().is_none_or(|b| !b.status.key_lock) {
                worst_first_db = f64::INFINITY;
                first_where = format!("{tag} key_lock off");
            }

            // First kick's 5 ms attack must match the natural unstretched track.
            let got_atk = &rec.sound[origin as usize..origin as usize + attack_len];
            let atk_db = stereo_residual_db(got_atk, &ref_attack);
            if atk_db.is_nan() || (!worst_first_db.is_nan() && atk_db >= worst_first_db) || first_where.is_empty() {
                worst_first_db = atk_db;
                first_where = format!("{tag} {:+.0}%", tempo * 100.0);
            }

            // Later kicks (0.5, 1.0, 1.5, 2.0 s) arrive well past KEY_LOCK_READY_MS (60 ms) at natural pitch (1.0).
            let ready_margin = ms(KEY_LOCK_READY_MS + 40.0);
            for &sec in &kick_secs[1..] {
                let exp_out = origin as f64 + (sec / speed) * r_card;
                if (exp_out as u64) < origin + ready_margin {
                    continue;
                }
                let lo = (exp_out - 0.05 * r_card).max(0.0) as usize;
                let hi = ((exp_out + 0.25 * r_card) as usize).min(rec.sound.len());
                let found = measure::kicks(&rec.sound[lo..hi], card_rate, 1.0);
                if found.is_empty() {
                    beat_missed = true;
                    beat_where = format!("{tag} {:+.0}% missed", tempo * 100.0);
                } else {
                    // Pick closest detected kick in case a short grain window splits/doubles slightly.
                    let best = found
                        .iter()
                        .min_by(|a, b| {
                            ((lo as f64 + a.at) - exp_out).abs().total_cmp(&((lo as f64 + b.at) - exp_out).abs())
                        })
                        .unwrap();
                    let err_ms = ((lo as f64 + best.at - exp_out).abs() + best.apart / 2.0) / r_card * 1000.0;
                    if err_ms >= worst_beat_ms || beat_where.is_empty() {
                        worst_beat_ms = err_ms;
                        beat_where = format!("{tag} {:+.0}%", tempo * 100.0);
                    }
                }
            }
        }

        // 2. Switch clicks: natural->stretched on Play at +8%, 0%->+8%, direct<->stretched, and 50 toggles/s.
        let mut low = tracks::low_notes(file_rate, file_rate as usize * 5);
        soft_start(&mut low, (file_rate / 10) as usize);
        let low_track = Track::from_frames(file_rate, &low);

        // 2a: Play with KL on at +8% (natural -> stretched), then off (stretched -> direct), then on, then off early.
        let s_sw = Script::new(ms(1_800.0))
            .press(0, Press::Load(loaded_track(low_track.clone())))
            .press(0, Press::KeyLock(true))
            .press(0, Press::Tempo(0.08))
            .press(ms(20.0), Press::Play)
            .press(ms(400.0), Press::KeyLock(false))
            .press(ms(600.0), Press::KeyLock(true))
            .press(ms(900.0), Press::KeyLock(false))
            .press(ms(1_050.0), Press::KeyLock(true))
            .press(ms(1_065.0), Press::KeyLock(false))
            .press(ms(1_200.0), Press::Tempo(0.0))
            .press(ms(1_300.0), Press::KeyLock(true))
            .press(ms(1_400.0), Press::Tempo(-0.10));

        // 2b: 50 KeyLock switches in 1 second while playing at +6%.
        let mut s_50 = Script::new(ms(1_500.0))
            .press(0, Press::Load(loaded_track(low_track.clone())))
            .press(0, Press::Tempo(0.06))
            .press(ms(20.0), Press::Play);
        for i in 0..50_u64 {
            let at = ms(200.0) + i * ms(20.0);
            s_50 = s_50.press(at, Press::KeyLock(i.is_multiple_of(2)));
        }

        for (lbl, script) in [("nat/str", s_sw), ("50 kl/s", s_50)] {
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_switch_db.is_nan() && c.db > worst_switch_db) || switch_where.is_empty() {
                worst_switch_db = c.db;
                switch_where = format!("{tag} {lbl} @{:.2}s", c.frame as f64 / r_card);
            }
        }

        // 3. Key-locked loop join: clicks on `low_notes` (127 BPM avoids integer-second periodicity)
        // and kicks on `tracks::kicks` (early Out + late +60 ms Out).
        let beats_low = Beats::steady(127.0, 0.5, file_rate, low.len() as u64);
        let loop_len_low = 120.0 / 127.0;
        for (lbl, tempo, out_delta_ms) in [("early +8%", 0.08_f64, -(LOOP_MS + 60.0)), ("+60ms -8%", -0.08, 60.0)] {
            let speed = 1.0 + tempo;
            let play_at = 100_u64;
            let origin = play_at + s;
            let in_at = origin + (0.5 / speed * r_card).round() as u64;
            let end_low = origin + ((0.5 + loop_len_low) / speed * r_card).round() as u64;
            let out_heard_low = (end_low as i64 + (out_delta_ms * r_card / 1000.0).round() as i64).max(0) as u64;
            let out_at_low = out_heard_low + ms(8.0);
            let exit_heard_low = origin + ((0.5 + 2.0 * loop_len_low - 0.005) / speed * r_card).round() as u64;
            let total_low = origin + ((0.5 + 2.7 * loop_len_low) / speed * r_card).ceil() as u64;

            // Low notes clicks
            let script_clk = Script::new(total_low)
                .press(0, Press::Load(loaded_with_beats(low_track.clone(), beats_low.clone())))
                .press(0, Press::Quantize(true))
                .press(0, Press::KeyLock(true))
                .press(0, Press::Tempo(tempo))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press_heard(out_at_low, out_heard_low, Press::LoopOut)
                .press_heard(exit_heard_low + ms(8.0), exit_heard_low, Press::LoopExit);
            let mut deck = make(card_rate);
            let rec = run(deck.as_mut(), &script_clk, &Blocks::Same(BLOCK));
            let c = measure::click(&rec.sound, card_rate);
            if c.db.is_nan() || (!worst_loop_clk_db.is_nan() && c.db > worst_loop_clk_db) || loop_clk_where.is_empty() {
                worst_loop_clk_db = c.db;
                loop_clk_where = format!("{tag} {lbl} @{:.2}s", c.frame as f64 / r_card);
            }

            // Kicks beat timing in the key-locked loop (laps 1 & 2)
            let end_out = origin + (1.5 / speed * r_card).round() as u64;
            let out_heard = (end_out as i64 + (out_delta_ms * r_card / 1000.0).round() as i64).max(0) as u64;
            let out_at = out_heard + ms(8.0);
            let k_at: Vec<f64> = (1..=6).map(|i| i as f64 * 0.5 * r_file).collect();
            let k_frames = tracks::kicks(file_rate, file_rate as usize * 4, &k_at);
            let k_beats = Beats::steady(120.0, 0.5, file_rate, k_frames.len() as u64);
            let k_track = Track::from_frames(file_rate, &k_frames);
            let k_total = origin + (3.8 / speed * r_card).ceil() as u64;
            let script_k = Script::new(k_total)
                .press(0, Press::Load(loaded_with_beats(k_track, k_beats)))
                .press(0, Press::Quantize(true))
                .press(0, Press::KeyLock(true))
                .press(0, Press::Tempo(tempo))
                .press(play_at, Press::Play)
                .press(in_at, Press::LoopIn)
                .press_heard(out_at, out_heard, Press::LoopOut);
            let mut kdeck = make(card_rate);
            let krec = run(kdeck.as_mut(), &script_k, &Blocks::Same(BLOCK));
            for beat_idx in 3..=7_usize {
                let exp_out = origin as f64 + (beat_idx as f64 * 0.5 / speed) * r_card;
                let lo = (exp_out - 0.05 * r_card).max(0.0) as usize;
                let hi = ((exp_out + 0.25 * r_card) as usize).min(krec.sound.len());
                let found = measure::kicks(&krec.sound[lo..hi], card_rate, 1.0);
                if found.is_empty() {
                    loop_beat_missed = true;
                    loop_beat_where = format!("{tag} {lbl} missed");
                } else {
                    let best = found
                        .iter()
                        .min_by(|a, b| {
                            ((lo as f64 + a.at) - exp_out).abs().total_cmp(&((lo as f64 + b.at) - exp_out).abs())
                        })
                        .unwrap();
                    let err_ms = ((lo as f64 + best.at - exp_out).abs() + best.apart / 2.0) / r_card * 1000.0;
                    if err_ms >= worst_loop_beat_ms || loop_beat_where.is_empty() {
                        worst_loop_beat_ms = err_ms;
                        loop_beat_where = format!("{tag} {lbl}");
                    }
                }
            }
        }

        // 4. Live KeyLock on/off switches while playing at non-zero tempo: check pitch before and after each switch
        // (rules 48-50). Catches a dead or stuck KeyLock button during playback.
        {
            const HZ: f64 = 440.0;
            let note_frames = tracks::note(file_rate, (r_file * 2.4).ceil() as usize, HZ, LEVEL);
            let note_track = Track::from_frames(file_rate, &note_frames);
            let play_at = 64_u64;
            let origin = play_at + s;

            struct SwitchPitchCase {
                lbl: &'static str,
                tempo: f64,
                start_kl: bool,
                sw1_ms: f64,
                sw2_ms: f64,
                windows: [(f64, f64, bool); 3],
            }
            let switch_cases = [
                SwitchPitchCase {
                    lbl: "off->on->off +8%",
                    tempo: 0.08,
                    start_kl: false,
                    sw1_ms: 400.0,
                    sw2_ms: 860.0,
                    windows: [(60.0, 360.0, false), (520.0, 820.0, true), (920.0, 1_220.0, false)],
                },
                SwitchPitchCase {
                    lbl: "on->off->on -8%",
                    tempo: -0.08,
                    start_kl: true,
                    sw1_ms: 460.0,
                    sw2_ms: 860.0,
                    windows: [(120.0, 420.0, true), (520.0, 820.0, false), (980.0, 1_280.0, true)],
                },
            ];

            for SwitchPitchCase { lbl, tempo, start_kl, sw1_ms, sw2_ms, windows } in switch_cases {
                let speed = 1.0 + tempo;
                let script = Script::new(origin + ms(1_340.0))
                    .press(0, Press::Load(loaded_track(note_track.clone())))
                    .press(0, Press::Tempo(tempo))
                    .press(0, Press::KeyLock(start_kl))
                    .press(play_at, Press::Play)
                    .press(origin + ms(sw1_ms), Press::KeyLock(!start_kl))
                    .press(origin + ms(sw2_ms), Press::KeyLock(start_kl));

                let mut deck = make(card_rate);
                let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

                for (w_idx, (from_ms, to_ms, locked)) in windows.into_iter().enumerate() {
                    let expected_hz = if locked { HZ } else { HZ * speed };
                    let lo = (origin + ms(from_ms)) as usize;
                    let hi = (origin + ms(to_ms)) as usize;
                    let slice = &rec.sound[lo..hi];
                    match measure::pitch(slice, card_rate) {
                        Some(got) => {
                            let err_c = measure::cents(got, expected_hz).abs();
                            if err_c >= worst_pitch_cents || pitch_where.is_empty() {
                                worst_pitch_cents = err_c;
                                pitch_where = format!("{tag} {lbl} #{w_idx}");
                            }
                        }
                        None => {
                            pitch_missed = true;
                            pitch_where = format!("{tag} {lbl} #{w_idx} none");
                        }
                    }
                }
            }
        }
    }

    if first_not_exact_zero {
        worst_first_db = 0.0;
        first_where = "0% KL not exact file".to_string();
    }

    let first_ok = !first_not_exact_zero && !worst_first_db.is_nan() && worst_first_db < SHAPE_LIMIT_DB;
    let beat_ok = !beat_missed && worst_beat_ms.is_finite() && worst_beat_ms <= KEY_LOCK_BEAT_LIMIT_MS;
    let switch_ok = !worst_switch_db.is_nan() && worst_switch_db < CLICK_LIMIT_DB;
    let pitch_ok = !pitch_missed && worst_pitch_cents.is_finite() && worst_pitch_cents <= PITCH_LIMIT_CENTS;
    let loop_clk_ok = !worst_loop_clk_db.is_nan() && worst_loop_clk_db < CLICK_LIMIT_DB;
    let loop_beat_ok =
        !loop_beat_missed && worst_loop_beat_ms.is_finite() && worst_loop_beat_ms <= KEY_LOCK_BEAT_LIMIT_MS;

    vec![
        RealMeasurement {
            key: "kl_first_kick_db",
            name: "KL 1st kick",
            target: "<-60 dB",
            value: (!worst_first_db.is_nan()).then_some(worst_first_db),
            display: format_db(worst_first_db),
            ok: first_ok,
            info: false,
            time_dependent: false,
            note: first_where,
            baseline_values: if !worst_first_db.is_nan() {
                vec![("kl_first_kick_db", worst_first_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "kl_beat_ms",
            name: "KL beat",
            target: "<=1.0 ms",
            value: (!beat_missed && worst_beat_ms.is_finite()).then_some(worst_beat_ms),
            display: if beat_missed { "missed".to_string() } else { format!("{worst_beat_ms:.3} ms") },
            ok: beat_ok,
            info: false,
            time_dependent: false,
            note: beat_where,
            baseline_values: if !beat_missed && worst_beat_ms.is_finite() {
                vec![("kl_beat_ms", worst_beat_ms)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "kl_switch_db",
            name: "KL switch clk",
            target: "<-80 dB",
            value: (!worst_switch_db.is_nan()).then_some(worst_switch_db),
            display: format_db(worst_switch_db),
            ok: switch_ok,
            info: false,
            time_dependent: false,
            note: switch_where,
            baseline_values: if !worst_switch_db.is_nan() {
                vec![("kl_switch_db", worst_switch_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "kl_pitch_cents",
            name: "KL switch pitch",
            target: "<=1 cent",
            value: (!pitch_missed && worst_pitch_cents.is_finite()).then_some(worst_pitch_cents),
            display: if pitch_missed { "none".to_string() } else { format!("{worst_pitch_cents:.3} c") },
            ok: pitch_ok,
            info: false,
            time_dependent: false,
            note: pitch_where,
            baseline_values: if !pitch_missed && worst_pitch_cents.is_finite() {
                vec![("kl_pitch_cents", worst_pitch_cents)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "kl_loop_clk_db",
            name: "KL loop clk",
            target: "<-80 dB",
            value: (!worst_loop_clk_db.is_nan()).then_some(worst_loop_clk_db),
            display: format_db(worst_loop_clk_db),
            ok: loop_clk_ok,
            info: false,
            time_dependent: false,
            note: loop_clk_where,
            baseline_values: if !worst_loop_clk_db.is_nan() {
                vec![("kl_loop_clk_db", worst_loop_clk_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "kl_loop_beat_ms",
            name: "KL loop beat",
            target: "<=1.0 ms",
            value: (!loop_beat_missed && worst_loop_beat_ms.is_finite()).then_some(worst_loop_beat_ms),
            display: if loop_beat_missed { "missed".to_string() } else { format!("{worst_loop_beat_ms:.3} ms") },
            ok: loop_beat_ok,
            info: false,
            time_dependent: false,
            note: loop_beat_where,
            baseline_values: if !loop_beat_missed && worst_loop_beat_ms.is_finite() {
                vec![("kl_loop_beat_ms", worst_loop_beat_ms)]
            } else {
                Vec::new()
            },
        },
    ]
}

/// Geometry of the 8-stop worst-case block inside a `LOOP_MS` blend at `+16%` (96 -> 44.1 kHz).
pub(super) struct KlSlowestPlan {
    pub(super) play_at: u64,
    pub(super) origin: u64,
    pub(super) in_at: u64,
    pub(super) out_at: u64,
    pub(super) blen: u64,
    pub(super) blend_start: u64,
    pub(super) j2: u64,
    pub(super) burst: u64,
    pub(super) stops: [u64; 8],
}

/// Computes `in_at`, `out_at`, and block-aligned `burst` directly from `LOOP_MS` so all 8 stops fall strictly inside
/// lap 2's `[j2 - blen, j2)` blend and every restarted voice also enters a blend before its stop.
pub(super) fn kl_slowest_plan(card_rate: u32) -> KlSlowestPlan {
    let s = frames_in(START_MS, card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let blen = frames_in(LOOP_MS, card_rate);
    let play_at = 64_u64;
    let origin = play_at + s;
    let loop_out_frames = ms(200.0);

    // Center `burst` inside `[j2 - blen, j2 - BLOCK]` while keeping `j2 - (burst + 4) < blen - s`,
    // so the initial stretched voice is blending at `burst` and all 7 restarts immediately blend too.
    let max_before_j2 = blen.saturating_sub(s).max(BLOCK as u64).min(blen);
    let target_before_j2 = ((BLOCK as u64 + max_before_j2) / 2).max(BLOCK as u64).min(blen);

    let raw_in = origin + ms(120.0);
    let raw_j2 = raw_in + 2 * loop_out_frames;
    let raw_burst = raw_j2 - target_before_j2;
    let shift = (BLOCK as u64 - (raw_burst % BLOCK as u64)) % BLOCK as u64;

    let in_at = raw_in + shift;
    let out_at = in_at + loop_out_frames;
    let j2 = out_at + loop_out_frames;
    let blend_start = j2 - blen;
    let burst = j2 - target_before_j2;

    let mut stops = [0_u64; 8];
    stops[0] = burst + 4;
    for (i, slot) in stops[1..].iter_mut().enumerate() {
        let a = burst + 20 + (i as u64) * 30;
        *slot = a + 15;
    }

    KlSlowestPlan { play_at, origin, in_at, out_at, blen, blend_start, j2, burst, stops }
}

/// Measures `KL slowest` (<10% of deadline): worst-case block with key lock on at +16% from 96 to 44.1 kHz
/// in a `LOOP_MS` loop blend with 8 stops inside one 256-frame block.
pub(super) fn measure_key_lock_slowest(make: &dyn Fn(u32) -> Box<dyn Deck>) -> RealMeasurement {
    let card_rate = RATE;
    let file_rate = 96_000_u32;
    let f = frames_in(STOP_MS, card_rate);
    let ms = |t: f64| frames_in(t, card_rate);
    let deadline_ns = BLOCK as f64 * 1_000_000_000.0 / f64::from(card_rate);

    let piece = tracks::low_notes(file_rate, CHUNK * 2);
    let track = Track::repeating(file_rate, &piece, 16);

    let plan = kl_slowest_plan(card_rate);
    let plan_in_blend = plan.stops.iter().all(|&st| st >= plan.blend_start && st < plan.j2);
    let burst_block = (plan.burst / BLOCK as u64) as usize;
    let total_blocks = ((plan.burst + BLOCK as u64 + f + ms(40.0)).div_ceil(BLOCK as u64)) as usize;

    let mut presses = vec![
        Stamped { press: Press::Load(loaded_track(track)), at: 0, heard: 0 },
        Stamped { press: Press::KeyLock(true), at: 0, heard: 0 },
        Stamped { press: Press::Tempo(TEMPO_MAX), at: 0, heard: 0 },
        Stamped { press: Press::Play, at: plan.play_at, heard: plan.play_at },
        Stamped { press: Press::LoopIn, at: plan.in_at, heard: plan.in_at },
        Stamped { press: Press::LoopOut, at: plan.out_at, heard: plan.out_at },
        // First stop hits the actively stretched blending voice inside `[blend_start, j2)`.
        Stamped { press: Press::Play, at: plan.stops[0], heard: plan.stops[0] },
    ];
    for &stop_at in &plan.stops[1..] {
        let start_at = stop_at - 15;
        presses.push(Stamped { press: Press::Play, at: start_at, heard: start_at });
        presses.push(Stamped { press: Press::Play, at: stop_at, heard: stop_at });
    }

    let mut best_nanos = vec![u64::MAX; total_blocks];
    let mut first_worst_ns = 0_u64;
    let mut stops_in_blend = false;
    let passes = 5_usize;

    for pass in 0..passes {
        let mut deck = make(card_rate);
        let mut queue: Vec<Option<Stamped>> = presses.iter().cloned().map(Some).collect();
        let mut next = 0_usize;
        let mut buf = [SILENCE; BLOCK];
        for (b_idx, slot) in best_nanos.iter_mut().enumerate() {
            if pass == 0 && b_idx == burst_block {
                // Verify before the 8-stop block that the loop is active and all 8 stops sit inside `[j2 - blen, j2)`.
                if let Some(lp) = deck.status().looping {
                    let speed = 1.0 + TEMPO_MAX;
                    let ratio = f64::from(file_rate) / f64::from(card_rate);
                    let target_straight = lp.start as f64 + lp.behind(2) as f64;
                    let actual_j2 = plan.origin + (target_straight / (speed * ratio)).ceil() as u64;
                    let actual_start = actual_j2.saturating_sub(plan.blen);
                    stops_in_blend = plan_in_blend && plan.stops.iter().all(|&st| st >= actual_start && st < actual_j2);
                }
            }
            let block_end = (b_idx as u64 + 1) * BLOCK as u64;
            let (first_back, mut nanos) = guard::forbid(|| {
                let start = Instant::now();
                while next < queue.len() {
                    if !queue[next].as_ref().is_some_and(|p| p.at < block_end) {
                        break;
                    }
                    if let Some(p) = queue[next].take() {
                        match deck.press(p) {
                            Ok(()) => next += 1,
                            Err(back) => {
                                queue[next] = Some(back);
                                break;
                            }
                        }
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
    let worst_us = reported_ns as f64 / 1000.0;
    let worst_share = reported_ns as f64 / deadline_ns;
    let worst_pct = worst_share * 100.0;
    let display = if worst_us >= 1000.0 {
        format!("{:.1}ms {worst_pct:.0}%", worst_us / 1000.0)
    } else {
        format!("{worst_us:.1}us {worst_pct:.1}%")
    };

    RealMeasurement {
        key: "kl_slow_pct",
        name: "KL slowest",
        target: "<10%",
        value: Some(worst_pct),
        display,
        ok: stops_in_blend && !first_late && worst_share < SLOW_LIMIT_SHARE,
        info: false,
        time_dependent: true,
        note: if !stops_in_blend {
            "8 stops missed loop blend".to_string()
        } else if first_late {
            "late 1st run: 96k+16% KL".to_string()
        } else {
            format!("{}->{} +16% 8 stops", rate_label(file_rate), rate_label(card_rate))
        },
        baseline_values: vec![("kl_slow_us", worst_us), ("kl_slow_pct", worst_pct)],
    }
}
