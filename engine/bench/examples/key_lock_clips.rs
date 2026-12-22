//! Renders five musical pieces at +4%, -6%, and +12% through all three key-lock engines,
//! without key lock, and calculated directly at the target tempo (perfect reference).
//! Also writes a single concatenated source reel with sync markers for recording Mixxx,
//! and measures every rendered clip against the perfect reference.
//!
//! Run from `engine/`:
//!   cargo run --release -p deck-bench --example key_lock_clips -- --out OUT_DIR

use deck_bench::measure::stretch::{
    Ride, distance, hits, hollow, louder, louder_highs, loudness, play, without_key_lock,
};
use deck_core::{Frame, SILENCE, Stretch};
use serde_json::json;
use std::env;
use std::f64::consts::{PI, TAU};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const RATE: u32 = 44_100;
const RATE_F: f64 = RATE as f64;
const PERCENTS: [f64; 3] = [4.0, -6.0, 12.0];
const PRE_BARS: f64 = 1.0;
const CLIP_BARS: f64 = 4.0;
const TAIL_BARS: f64 = 1.0;

#[derive(Clone, Copy)]
struct PieceSpec {
    id: &'static str,
    short_title: &'static str,
    title: &'static str,
    note: &'static str,
    bpm: f64,
    has_kicks: bool,
}

const PIECES: [PieceSpec; 5] = [
    PieceSpec {
        id: "house",
        short_title: "House groove",
        title: "House groove (124 BPM)",
        note: "Kick, bass, held chord, hats and claps. Listen to the kick punch, the chord and the hats.",
        bpm: 124.0,
        has_kicks: true,
    },
    PieceSpec {
        id: "break",
        short_title: "Vocal break",
        title: "Vocal break and pad (122 BPM)",
        note: "A voice-like lead over a wide pad, with no kicks. Listen for flutter, roughness or metallic tone.",
        bpm: 122.0,
        has_kicks: false,
    },
    PieceSpec {
        id: "bass-kicks",
        short_title: "Bass + kicks",
        title: "Bass line through kicks (126 BPM)",
        note: "A rolling bass runs straight through every kick. Listen for holes or dips around each kick.",
        bpm: 126.0,
        has_kicks: true,
    },
    PieceSpec {
        id: "roll-drop",
        short_title: "Roll to drop",
        title: "Drum roll into a drop (126 BPM)",
        note: "Two bars of snare roll and rising chord, then a heavy drop. Listen to the fast hits and the first kick.",
        bpm: 126.0,
        has_kicks: true,
    },
    PieceSpec {
        id: "sweep",
        short_title: "Synth sweep",
        title: "Slow synth sweep (120 BPM)",
        note: "A wide synth chord opening and closing slowly. Listen for wobble, roughness or ringing.",
        bpm: 120.0,
        has_kicks: false,
    },
];

// ---------------------------------------------------------------------------------------------------------------------
// Deterministic synthesis building blocks (exact constant pitch & tempo-locked timing for `perfect`)

#[inline]
fn smooth(x: f64) -> f64 {
    0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos()
}

#[inline]
fn scatter(n: u64) -> f64 {
    let mut z = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

#[inline]
fn midi_hz(midi: f64) -> f64 {
    440.0 * 2.0_f64.powf((midi - 69.0) / 12.0)
}

/// Evaluates a band-limited resonant low-pass magnitude response for additive partials.
#[inline]
fn resonant_lp(hz: f64, cutoff: f64, q: f64) -> f64 {
    let r = hz / cutoff.max(20.0);
    let r2 = r * r;
    let re = 1.0 - r2;
    let im = r / q.max(0.5);
    1.0 / (re * re + im * im).sqrt()
}

/// Deterministic club kick evaluated at `t` seconds after its onset (1.0x drum time).
fn kick_hit(t: f64, low_hz: f64, high_hz: f64, fall: f64, body_decay: f64, click_hz: f64, drive: f64) -> [f64; 2] {
    if !(0.0..0.28).contains(&t) {
        return [0.0, 0.0];
    }
    let phase = low_hz * t + (high_hz - low_hz) * fall * (1.0 - (-t / fall).exp());
    let env = smooth(t / 0.00045) * (-t / body_decay).exp() * smooth((0.28 - t) / 0.025);
    let mut body = (TAU * phase).sin() * env;
    if drive > 0.0 {
        body = (drive * body).tanh() / drive.tanh();
    }
    let click_env = smooth(t / 0.00025) * (-t / 0.0022).exp();
    let c_l = 0.28 * click_env * (TAU * click_hz * t).sin();
    let c_r = 0.28 * click_env * (TAU * click_hz * 1.07 * t).sin();
    [body + c_l, body + c_r]
}

/// Layered 3-tap stereo handclap evaluated at `t` seconds after its onset.
fn clap_hit(t: f64, seed: u64) -> [f64; 2] {
    if !(0.0..0.22).contains(&t) {
        return [0.0, 0.0];
    }
    let burst = |start: f64, decay: f64| {
        if t < start { 0.0 } else { smooth((t - start) / 0.0005) * (-(t - start) / decay).exp() }
    };
    let env = (0.75 * burst(0.0, 0.0045)).max(0.85 * burst(0.010, 0.005)).max(1.0 * burst(0.021, 0.042))
        * smooth((0.22 - t) / 0.015);
    let mut l = 0.0;
    let mut r = 0.0;
    for i in 0..12u64 {
        let f = 920.0 * 1.24_f64.powi(i as i32) * (1.0 + 0.015 * scatter(seed + i * 17));
        if f > 12_000.0 {
            break;
        }
        let ph = TAU * f * t + 1.9 * i as f64;
        l += ph.sin();
        r += (ph + 0.43 * i as f64).sin();
    }
    [l * env * 0.085, r * env * 0.085]
}

/// Crisp stereo hi-hat (closed or open) evaluated at `t` seconds after onset.
fn hat_hit(t: f64, decay: f64, seed: u64) -> [f64; 2] {
    let len = (decay * 6.0).clamp(0.04, 0.22);
    if t < 0.0 || t >= len {
        return [0.0, 0.0];
    }
    let env = smooth(t / 0.00035) * (-t / decay).exp() * smooth((len - t) / 0.008);
    let mut l = 0.0;
    let mut r = 0.0;
    for i in 0..9u64 {
        let f = 5100.0 * 1.155_f64.powi(i as i32) * (1.0 + 0.012 * scatter(seed + i * 31));
        if f > 17_500.0 {
            break;
        }
        let ph = TAU * f * t + 0.71 * i as f64;
        l += ph.sin();
        r += (ph + 0.29 * i as f64).sin();
    }
    [l * env * 0.09, r * env * 0.09]
}

/// Tight club snare/tom hit with tunable body pitch for accelerating rolls.
fn snare_hit(t: f64, pitch_hz: f64, seed: u64) -> [f64; 2] {
    if !(0.0..0.16).contains(&t) {
        return [0.0, 0.0];
    }
    let body_phase = pitch_hz * t + (pitch_hz * 0.55) * 0.012 * (1.0 - (-t / 0.012).exp());
    let body = 0.65 * smooth(t / 0.0004) * (-t / 0.032).exp() * (TAU * body_phase).sin();
    let wire_env = smooth(t / 0.0004) * (-t / 0.045).exp() * smooth((0.16 - t) / 0.015);
    let mut wl = 0.0;
    let mut wr = 0.0;
    for i in 0..10u64 {
        let f = 1400.0 * 1.25_f64.powi(i as i32) * (1.0 + 0.015 * scatter(seed + i * 23));
        if f > 15_000.0 {
            break;
        }
        let ph = TAU * f * t + 1.13 * i as f64;
        wl += ph.sin();
        wr += (ph + 0.37 * i as f64).sin();
    }
    [body + wl * wire_env * 0.085, body + wr * wire_env * 0.085]
}

/// Soft stereo shaker / rim pulse for musical groove without masking held synths.
fn shaker_hit(t: f64, seed: u64) -> [f64; 2] {
    if !(0.0..0.065).contains(&t) {
        return [0.0, 0.0];
    }
    let env = smooth(t / 0.006) * (-t / 0.018).exp() * smooth((0.065 - t) / 0.01);
    let mut l = 0.0;
    let mut r = 0.0;
    for i in 0..8u64 {
        let f = 4200.0 * 1.18_f64.powi(i as i32) * (1.0 + 0.02 * scatter(seed + i * 19));
        if f > 16_500.0 {
            break;
        }
        let ph = TAU * f * t + 0.53 * i as f64;
        l += ph.sin();
        r += (ph + 0.51 * i as f64).sin();
    }
    [l * env * 0.055, r * env * 0.055]
}

/// Lightweight deterministic stereo room (4 early taps + 4 damped combs + 2 allpass per channel).
struct StereoRoom {
    comb_buf: [[Vec<f64>; 4]; 2],
    comb_pos: [[usize; 4]; 2],
    comb_lp: [[f64; 4]; 2],
    ap_buf: [[Vec<f64>; 2]; 2],
    ap_pos: [[usize; 2]; 2],
    er_buf: [Vec<f64>; 2],
    er_pos: usize,
    feedback: f64,
    damp: f64,
}

impl StereoRoom {
    fn new(feedback: f64, damp: f64) -> Self {
        let comb_lens = [[1117, 1327, 1559, 1789], [1151, 1361, 1597, 1823]];
        let ap_lens = [[241, 557], [263, 577]];
        Self {
            comb_buf: comb_lens.map(|c| c.map(|n| vec![0.0; n])),
            comb_pos: [[0; 4]; 2],
            comb_lp: [[0.0; 4]; 2],
            ap_buf: ap_lens.map(|c| c.map(|n| vec![0.0; n])),
            ap_pos: [[0; 2]; 2],
            er_buf: [vec![0.0; 2048], vec![0.0; 2048]],
            er_pos: 0,
            feedback,
            damp,
        }
    }

    fn process(&mut self, input: [f64; 2]) -> [f64; 2] {
        // Early reflections with mild cross-feed for natural room width.
        self.er_buf[0][self.er_pos] = input[0];
        self.er_buf[1][self.er_pos] = input[1];
        let er_mask = self.er_buf[0].len() - 1;
        let tap = |ch: usize, d: usize| self.er_buf[ch][(self.er_pos + self.er_buf[ch].len() - d) & er_mask];
        let er_l = 0.24 * tap(0, 311) + 0.17 * tap(1, 521) + 0.12 * tap(0, 827) + 0.08 * tap(1, 1217);
        let er_r = 0.24 * tap(1, 337) + 0.17 * tap(0, 547) + 0.12 * tap(1, 859) + 0.08 * tap(0, 1259);
        self.er_pos = (self.er_pos + 1) & er_mask;

        let mix = [0.65 * input[0] + 0.35 * input[1], 0.65 * input[1] + 0.35 * input[0]];
        let mut out = [0.0, 0.0];
        for ch in 0..2 {
            let mut sum = 0.0;
            for k in 0..4 {
                let pos = self.comb_pos[ch][k];
                let y = self.comb_buf[ch][k][pos];
                self.comb_lp[ch][k] = y * (1.0 - self.damp) + self.comb_lp[ch][k] * self.damp;
                self.comb_buf[ch][k][pos] = mix[ch] + self.comb_lp[ch][k] * self.feedback;
                self.comb_pos[ch][k] = (pos + 1) % self.comb_buf[ch][k].len();
                sum += y;
            }
            let mut y = sum * 0.25;
            for k in 0..2 {
                let pos = self.ap_pos[ch][k];
                let buf_out = self.ap_buf[ch][k][pos];
                let v = y + 0.5 * buf_out;
                self.ap_buf[ch][k][pos] = v;
                self.ap_pos[ch][k] = (pos + 1) % self.ap_buf[ch][k].len();
                y = buf_out - 0.5 * v;
            }
            out[ch] = 0.45 * [er_l, er_r][ch] + 0.72 * y;
        }
        out
    }
}

/// Phase-continuous oscillator bank whose pitch never changes with tempo.
struct Osc {
    phase: f64,
}

impl Osc {
    fn new(start: f64) -> Self {
        Self { phase: start }
    }

    fn advance(&mut self, hz: f64, step: f64) -> f64 {
        self.phase = (self.phase + hz * step).fract();
        self.phase
    }
}

/// Additive sawtooth wave filtered by a smooth resonant low-pass.
fn filtered_saw(phase: f64, hz: f64, harmonics: usize, cutoff: f64, q: f64) -> f64 {
    let mut sum = 0.0;
    for k in 1..=harmonics {
        let f = hz * k as f64;
        if f > 0.41 * RATE_F {
            break;
        }
        let g = resonant_lp(f, cutoff, q) / k as f64;
        sum += g * (TAU * phase * k as f64).sin();
    }
    sum * 0.62
}

/// Formant-shaped singing voice harmonic spectrum (smooth vowel interpolation).
fn vowel_voice(phase: f64, hz: f64, f1: f64, f2: f64, f3: f64) -> f64 {
    let mut sum = 0.0;
    for k in 1..=20 {
        let f = hz * k as f64;
        if f > 9500.0 {
            break;
        }
        let peak = |center: f64, bw: f64, gain: f64| gain / (1.0 + ((f - center) / bw).powi(2));
        let formant = peak(f1, 115.0, 1.0) + peak(f2, 160.0, 0.58) + peak(f3, 210.0, 0.24) + 0.03;
        let tilt = 1.0 / (k as f64).powf(0.45);
        sum += formant * tilt * (TAU * phase * k as f64).sin();
    }
    sum * 0.26
}

/// One step of a piece: returns `(dry_lr, wet_send_lr)`.
trait MusicalPiece {
    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]);
    fn room_params(&self) -> (f64, f64, f64); // (feedback, damp, wet_mix)
}

// ---------------------------------------------------------------------------------------------------------------------
// Piece 1: House groove (124 BPM, Am)

struct HouseGroove {
    beat_sec: f64,
    bass_osc: Osc,
    chord_l: [Osc; 4],
    chord_r: [Osc; 4],
}

impl HouseGroove {
    fn new(bpm: f64) -> Self {
        Self {
            beat_sec: 60.0 / bpm,
            bass_osc: Osc::new(0.11),
            chord_l: [Osc::new(0.03), Osc::new(0.19), Osc::new(0.41), Osc::new(0.67)],
            chord_r: [Osc::new(0.21), Osc::new(0.37), Osc::new(0.58), Osc::new(0.83)],
        }
    }
}

impl MusicalPiece for HouseGroove {
    fn room_params(&self) -> (f64, f64, f64) {
        (0.68, 0.42, 0.22)
    }

    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]) {
        let beat = track_sec / self.beat_sec;
        let bar_i = beat.div_euclid(4.0) as i64;
        let beat_in_bar = beat.rem_euclid(4.0);
        let beat_frac = beat.rem_euclid(1.0);

        // Kick on every beat, real-time 1.0x hit duration.
        let t_kick = (beat_frac * self.beat_sec) / speed;
        let kick = kick_hit(t_kick, 49.0, 178.0, 0.022, 0.048, 2550.0, 1.35);

        // Smooth sidechain curve pushed by each kick.
        let sc = smooth(beat_frac / 0.02) * (1.0 - smooth(beat_frac / 0.36));
        let duck = 1.0 - 0.65 * sc;

        // Syncopated 16th-note house bass groove across 4 bars (Am -> F -> G -> Em).
        let bar_roots = [33.0, 29.0, 31.0, 28.0]; // A1, F1, G1, E1
        let root = bar_roots[bar_i.rem_euclid(4) as usize];
        let step16 = (beat_in_bar * 4.0).floor() as usize;
        let step_frac = (beat_in_bar * 4.0).fract();
        // Pattern of (semitone offset, note active): funky house groove.
        let pat: [(f64, bool); 16] = [
            (0.0, false),
            (0.0, false),
            (0.0, true),
            (0.0, true),
            (0.0, false),
            (12.0, true),
            (0.0, true),
            (7.0, true),
            (0.0, false),
            (0.0, false),
            (0.0, true),
            (10.0, true),
            (0.0, false),
            (12.0, true),
            (7.0, true),
            (5.0, true),
        ];
        let (semi, active) = pat[step16 % 16];
        let b_hz = midi_hz(root + semi);
        let b_ph = self.bass_osc.advance(b_hz, step);
        let b_env = if active { smooth(step_frac / 0.08) * smooth((1.0 - step_frac) / 0.18) } else { 0.0 };
        let b_cut = 280.0 + 520.0 * (1.0 - step_frac).powf(1.8);
        let bass = (0.55 * (TAU * b_ph).sin() + 0.55 * filtered_saw(b_ph, b_hz, 8, b_cut, 1.4)) * b_env * duck * 0.38;

        // Warm stereo Rhodes/house chord held per 2 bars (Am9 -> Fmaj9).
        let chords: [[f64; 4]; 2] = [
            [57.0, 60.0, 64.0, 71.0], // Am9 (A3 C4 E4 B4)
            [53.0, 57.0, 60.0, 67.0], // Fmaj9 (F3 A3 C4 G4)
        ];
        let ch = chords[(bar_i.div_euclid(2)).rem_euclid(2) as usize];
        let mut ch_l = 0.0;
        let mut ch_r = 0.0;
        let swell = 0.85 + 0.15 * (TAU * track_sec * 0.25).sin();
        for i in 0..4 {
            let hz = midi_hz(ch[i]);
            let det = 1.0 + (i as f64 - 1.5) * 0.0014;
            let pl = self.chord_l[i].advance(hz * det, step);
            let pr = self.chord_r[i].advance(hz / det, step);
            let vl = (TAU * pl).sin() + 0.32 * (TAU * 2.0 * pl).sin() + 0.12 * (TAU * 3.0 * pl).sin();
            let vr = (TAU * pr).sin() + 0.32 * (TAU * 2.0 * pr).sin() + 0.12 * (TAU * 3.0 * pr).sin();
            let pan = 0.25 + 0.50 * (i as f64 / 3.0);
            ch_l += vl * (1.0 - pan);
            ch_r += vr * pan;
        }
        let ch_gain = 0.10 * swell * duck;
        let chord = [ch_l * ch_gain, ch_r * ch_gain];

        // Claps on beats 2 & 4 (beat_in_bar = 1.0 and 3.0).
        let clap_since = (beat_in_bar - 1.0).rem_euclid(2.0);
        let t_clap = (clap_since * self.beat_sec) / speed;
        let clap = clap_hit(t_clap, 100 + bar_i.unsigned_abs());

        // Offbeat open hat + shuffled 16th closed hats.
        let open_since = (beat_frac - 0.5).rem_euclid(1.0);
        let open_hat = hat_hit((open_since * self.beat_sec) / speed, 0.048, 200);
        let closed_since = (beat_frac - 0.28).rem_euclid(0.5);
        let closed_hat = hat_hit((closed_since * self.beat_sec) / speed, 0.014, 300);

        let dry = [
            0.54 * kick[0] + bass + chord[0] + 0.42 * clap[0] + 0.34 * open_hat[0] + 0.16 * closed_hat[0],
            0.54 * kick[1] + bass + chord[1] + 0.42 * clap[1] + 0.34 * open_hat[1] + 0.16 * closed_hat[1],
        ];
        let wet = [
            0.65 * chord[0] + 0.75 * clap[0] + 0.30 * open_hat[0],
            0.65 * chord[1] + 0.75 * clap[1] + 0.30 * open_hat[1],
        ];
        (dry, wet)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Piece 2: Vocal break with pad (122 BPM, Fm)

struct VocalBreak {
    beat_sec: f64,
    lead_osc: Osc,
    lead_hz: f64,
    pad_l: [Osc; 4],
    pad_r: [Osc; 4],
}

impl VocalBreak {
    fn new(bpm: f64) -> Self {
        Self {
            beat_sec: 60.0 / bpm,
            lead_osc: Osc::new(0.07),
            lead_hz: midi_hz(65.0),
            pad_l: [Osc::new(0.05), Osc::new(0.23), Osc::new(0.47), Osc::new(0.71)],
            pad_r: [Osc::new(0.17), Osc::new(0.39), Osc::new(0.61), Osc::new(0.89)],
        }
    }
}

impl MusicalPiece for VocalBreak {
    fn room_params(&self) -> (f64, f64, f64) {
        (0.79, 0.36, 0.32)
    }

    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]) {
        let beat = track_sec / self.beat_sec;
        let bar_i = beat.div_euclid(4.0) as i64;
        let phrase_beat = beat.rem_euclid(16.0);

        // Singing melody across 4 bars (8 two-beat phrases in F minor, with vowel morphs).
        // (midi note, vowel index 0=ah 1=oh 2=ee)
        let notes: [(f64, usize); 8] = [
            (65.0, 0), // F4 ah
            (68.0, 1), // Ab4 oh
            (70.0, 0), // Bb4 ah
            (72.0, 2), // C5 ee
            (70.0, 1), // Bb4 oh
            (68.0, 0), // Ab4 ah
            (67.0, 1), // G4 oh
            (65.0, 0), // F4 ah
        ];
        let seg = ((phrase_beat / 2.0).floor() as usize) % 8;
        let seg_t = (phrase_beat.rem_euclid(2.0)) * self.beat_sec;
        let seg_dur = 2.0 * self.beat_sec;
        let (target_midi, v_idx) = notes[seg];
        let target_hz = midi_hz(target_midi);
        // Smooth portamento glide.
        let glide_alpha = 1.0 - (-step / 0.045).exp();
        self.lead_hz += glide_alpha * (target_hz - self.lead_hz);

        // Natural delayed vibrato (5.4 Hz, +/- 34 cents).
        let vib_depth = 34.0 * smooth((seg_t - 0.12) / 0.25);
        let vib = 2.0_f64.powf((vib_depth * (TAU * 5.4 * seg_t).sin()) / 1200.0);
        let v_ph = self.lead_osc.advance(self.lead_hz * vib, step);

        let vowels = [(700.0, 1220.0, 2600.0), (460.0, 860.0, 2450.0), (340.0, 2150.0, 2900.0)];
        let (f1, f2, f3) = vowels[v_idx];
        let v_env = smooth(seg_t / 0.045) * smooth((seg_dur - seg_t) / 0.09);
        let voice_mono = vowel_voice(v_ph, self.lead_hz, f1, f2, f3) * v_env * 0.44;
        // Soft consonant air at phrase starts.
        let air = shaker_hit(seg_t / speed, 700 + seg as u64);
        let voice = [voice_mono + 0.14 * air[0], voice_mono + 0.14 * air[1]];

        // Wide lush detuned string/synth pad (Fm9 -> Dbmaj7 -> Eb6 -> Cm7).
        let chords: [[f64; 4]; 4] = [
            [53.0, 56.0, 60.0, 67.0], // Fm9
            [49.0, 53.0, 56.0, 60.0], // Dbmaj7
            [51.0, 55.0, 58.0, 63.0], // Eb
            [48.0, 51.0, 55.0, 62.0], // Cm9
        ];
        let ch = chords[bar_i.rem_euclid(4) as usize];
        let pad_cut = 900.0 + 650.0 * (0.5 - 0.5 * (TAU * phrase_beat / 16.0).cos());
        let mut pl_sum = 0.0;
        let mut pr_sum = 0.0;
        for i in 0..4 {
            let hz = midi_hz(ch[i]);
            let det = 1.0 + (i as f64 - 1.5) * 0.0022;
            let pl = self.pad_l[i].advance(hz * det, step);
            let pr = self.pad_r[i].advance(hz / det, step);
            let vl = filtered_saw(pl, hz * det, 7, pad_cut, 0.8);
            let vr = filtered_saw(pr, hz / det, 7, pad_cut, 0.8);
            let pan = 0.18 + 0.64 * (i as f64 / 3.0);
            pl_sum += vl * (1.0 - pan);
            pr_sum += vr * pan;
        }
        let pad = [pl_sum * 0.14, pr_sum * 0.14];

        // Gentle stereo shaker pulse on 8th notes for realistic high-end texture.
        let sh_since = beat.rem_euclid(0.5);
        let sh = shaker_hit((sh_since * self.beat_sec) / speed, 800);

        let dry = [voice[0] + pad[0] + 0.22 * sh[0], voice[1] + pad[1] + 0.22 * sh[1]];
        let wet = [0.85 * voice[0] + 0.70 * pad[0] + 0.25 * sh[0], 0.85 * voice[1] + 0.70 * pad[1] + 0.25 * sh[1]];
        (dry, wet)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Piece 3: Bass line running straight through many kicks (126 BPM, Gm)

struct BassThroughKicks {
    beat_sec: f64,
    bass_l: Osc,
    bass_r: Osc,
    bass_hz: f64,
}

impl BassThroughKicks {
    fn new(bpm: f64) -> Self {
        Self { beat_sec: 60.0 / bpm, bass_l: Osc::new(0.05), bass_r: Osc::new(0.09), bass_hz: midi_hz(31.0) }
    }
}

impl MusicalPiece for BassThroughKicks {
    fn room_params(&self) -> (f64, f64, f64) {
        (0.62, 0.48, 0.16)
    }

    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]) {
        let beat = track_sec / self.beat_sec;
        let bar_i = beat.div_euclid(4.0) as i64;
        let beat_in_bar = beat.rem_euclid(4.0);
        let beat_frac = beat.rem_euclid(1.0);

        // Tight club kick on every beat.
        let kick = kick_hit((beat_frac * self.beat_sec) / speed, 52.0, 195.0, 0.019, 0.038, 2850.0, 1.5);

        // Legato analog bass line running continuously through every kick (NO sidechain ducking!).
        // Changes every 2 beats: G1 -> Bb1 -> C2 -> Bb1 -> F1 -> G1 -> D2 -> C2.
        let seq = [31.0, 34.0, 36.0, 34.0, 29.0, 31.0, 38.0, 36.0];
        let idx = ((bar_i.rem_euclid(4) as usize) * 2 + if beat_in_bar >= 2.0 { 1 } else { 0 }) % 8;
        let target_hz = midi_hz(seq[idx]);
        let glide = 1.0 - (-step / 0.018).exp();
        self.bass_hz += glide * (target_hz - self.bass_hz);

        let pl = self.bass_l.advance(self.bass_hz, step);
        let pr = self.bass_r.advance(self.bass_hz * 1.0018, step);
        let cut = 340.0 + 180.0 * (0.5 + 0.5 * (TAU * beat / 8.0).sin());
        // Sub fundamental stays dead-center mono; warm upper harmonics have subtle stereo width.
        let sub = 0.62 * (TAU * pl).sin();
        let upper_l = filtered_saw(pl, self.bass_hz, 8, cut, 1.5) - 0.55 * (TAU * pl).sin();
        let upper_r = filtered_saw(pr, self.bass_hz, 8, cut, 1.5) - 0.55 * (TAU * pr).sin();
        let bass_l = (sub + 0.65 * upper_l) * 0.42;
        let bass_r = (sub + 0.65 * upper_r) * 0.42;

        // Subtle offbeat ride/hat so it grooves like a club record.
        let off = (beat_frac - 0.5).rem_euclid(1.0);
        let hat = hat_hit((off * self.beat_sec) / speed, 0.032, 410);

        let dry = [0.52 * kick[0] + bass_l + 0.26 * hat[0], 0.52 * kick[1] + bass_r + 0.26 * hat[1]];
        let wet = [0.22 * upper_l + 0.45 * hat[0], 0.22 * upper_r + 0.45 * hat[1]];
        (dry, wet)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Piece 4: Drum roll into a drop (126 BPM, Dm)

struct RollToDrop {
    beat_sec: f64,
    bass_osc: Osc,
    chord_l: [Osc; 4],
    chord_r: [Osc; 4],
}

impl RollToDrop {
    fn new(bpm: f64) -> Self {
        Self {
            beat_sec: 60.0 / bpm,
            bass_osc: Osc::new(0.13),
            chord_l: [Osc::new(0.02), Osc::new(0.21), Osc::new(0.43), Osc::new(0.69)],
            chord_r: [Osc::new(0.15), Osc::new(0.35), Osc::new(0.57), Osc::new(0.81)],
        }
    }
}

impl MusicalPiece for RollToDrop {
    fn room_params(&self) -> (f64, f64, f64) {
        (0.72, 0.38, 0.26)
    }

    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]) {
        let beat = track_sec / self.beat_sec;
        // 4-bar cycle: beats 0..8 = build + accelerating roll, beats 8..16 = heavy drop.
        // Pre-roll (beat < 0) plays quiet rising tension pad + quarter snares so stretcher is warm at beat 0.
        let in_drop = (8.0..16.0).contains(&beat);
        let beat_frac = beat.rem_euclid(1.0);
        let beat_in_bar = beat.rem_euclid(4.0);

        let mut snare = [0.0, 0.0];
        let mut kick = [0.0, 0.0];
        let mut clap = [0.0, 0.0];
        let mut hat = [0.0, 0.0];
        let mut bass = 0.0;

        // Rising chord notes (Dm9: D3 F3 A3 E4).
        let dm9 = [50.0, 53.0, 57.0, 64.0];
        let mut ch_l = 0.0;
        let mut ch_r = 0.0;

        if !in_drop {
            // Build section: accelerating snare roll.
            let b_clamped = beat.clamp(-4.0, 8.0);
            let (div, vel_base, pitch_base) = if b_clamped < 0.0 {
                (1.0, 0.28, 175.0)
            } else if b_clamped < 4.0 {
                (2.0, 0.36 + 0.04 * b_clamped, 185.0 + 12.0 * b_clamped) // 8th notes
            } else if b_clamped < 6.0 {
                (4.0, 0.54 + 0.09 * (b_clamped - 4.0), 235.0 + 25.0 * (b_clamped - 4.0)) // 16th notes
            } else if b_clamped < 7.5 {
                (8.0, 0.72 + 0.16 * (b_clamped - 6.0), 285.0 + 38.0 * (b_clamped - 6.0)) // 32nd notes
            } else {
                (0.0, 0.0, 340.0) // Half-beat breath right before the drop!
            };
            if div > 0.0 {
                let grid = (b_clamped * div).rem_euclid(1.0);
                let hit_idx = (b_clamped * div).floor() as i64;
                let s_t = (grid * self.beat_sec / div) / speed;
                let s = snare_hit(s_t, pitch_base, 500 + hit_idx.unsigned_abs());
                snare = [s[0] * vel_base, s[1] * vel_base];
            }
            // Rising filtered tension chord.
            let prog = ((b_clamped + 4.0) / 11.5).clamp(0.0, 1.0);
            let cut = 320.0 * 2.0_f64.powf(3.0 * prog);
            let gain = if b_clamped >= 7.5 { 0.03 } else { 0.08 + 0.07 * prog };
            for i in 0..4 {
                let hz = midi_hz(dm9[i]);
                let det = 1.0 + (i as f64 - 1.5) * 0.0020;
                let pl = self.chord_l[i].advance(hz * det, step);
                let pr = self.chord_r[i].advance(hz / det, step);
                let pan = 0.22 + 0.56 * (i as f64 / 3.0);
                ch_l += filtered_saw(pl, hz * det, 10, cut, 2.2) * (1.0 - pan) * gain;
                ch_r += filtered_saw(pr, hz / det, 10, cut, 2.2) * pan * gain;
            }
            // Keep bass osc advancing quietly so phase stays smooth.
            let _ = self.bass_osc.advance(midi_hz(38.0), step);
        } else {
            // Drop section (beats 8..16): massive kick + driving octave bass + clap + hats + syncopated stabs!
            kick = kick_hit((beat_frac * self.beat_sec) / speed, 48.0, 190.0, 0.022, 0.052, 2650.0, 1.7);
            let sc = smooth(beat_frac / 0.02) * (1.0 - smooth(beat_frac / 0.34));
            let duck = 1.0 - 0.70 * sc;

            // Driving octave bass: D2 (73.4 Hz) -> A1 (55.0 Hz) -> C2 (65.4 Hz) with octave bounce.
            let drop_beat = beat - 8.0;
            let midi_bass = if drop_beat < 4.0 {
                38.0
            } else if drop_beat < 6.0 {
                33.0
            } else {
                36.0
            };
            let oct = if beat_frac >= 0.5 { 12.0 } else { 0.0 };
            let b_hz = midi_hz(midi_bass + oct);
            let b_ph = self.bass_osc.advance(b_hz, step);
            let sub_env = smooth((beat_frac.rem_euclid(0.5)) / 0.05) * smooth((0.5 - beat_frac.rem_euclid(0.5)) / 0.08);
            bass = (0.50 * (TAU * b_ph).sin() + 0.60 * filtered_saw(b_ph, b_hz, 8, 650.0, 1.4)) * sub_env * duck * 0.40;

            // Syncopated chord stabs on beats 0.0, 1.5, 3.0 of each bar.
            let stab_starts = [0.0, 1.5, 3.0];
            let mut stab_env = 0.0_f64;
            for &s in &stab_starts {
                let dt = beat_in_bar - s;
                if (0.0..0.42).contains(&dt) {
                    stab_env = stab_env.max(smooth(dt / 0.025) * (-dt / 0.16).exp());
                }
            }
            for i in 0..4 {
                let hz = midi_hz(dm9[i]);
                let det = 1.0 + (i as f64 - 1.5) * 0.0020;
                let pl = self.chord_l[i].advance(hz * det, step);
                let pr = self.chord_r[i].advance(hz / det, step);
                let pan = 0.20 + 0.60 * (i as f64 / 3.0);
                ch_l += filtered_saw(pl, hz * det, 9, 1800.0, 1.4) * (1.0 - pan) * stab_env * 0.14;
                ch_r += filtered_saw(pr, hz / det, 9, 1800.0, 1.4) * pan * stab_env * 0.14;
            }

            let clap_since = (beat_in_bar - 1.0).rem_euclid(2.0);
            clap = clap_hit((clap_since * self.beat_sec) / speed, 600);
            let hat_since = (beat_frac - 0.5).rem_euclid(1.0);
            hat = hat_hit((hat_since * self.beat_sec) / speed, 0.050, 610);
        }

        let dry = [
            0.58 * kick[0] + 0.58 * snare[0] + bass + ch_l + 0.45 * clap[0] + 0.36 * hat[0],
            0.58 * kick[1] + 0.58 * snare[1] + bass + ch_r + 0.45 * clap[1] + 0.36 * hat[1],
        ];
        let wet = [
            0.75 * snare[0] + 0.70 * ch_l + 0.75 * clap[0] + 0.25 * hat[0],
            0.75 * snare[1] + 0.70 * ch_r + 0.75 * clap[1] + 0.25 * hat[1],
        ];
        (dry, wet)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Piece 5: Slow synth sweep (120 BPM, Cm)

struct SlowSynthSweep {
    beat_sec: f64,
    sub_osc: Osc,
    voices_l: [Osc; 8],
    voices_r: [Osc; 8],
}

impl SlowSynthSweep {
    fn new(bpm: f64) -> Self {
        Self {
            beat_sec: 60.0 / bpm,
            sub_osc: Osc::new(0.03),
            voices_l: [
                Osc::new(0.01),
                Osc::new(0.13),
                Osc::new(0.27),
                Osc::new(0.41),
                Osc::new(0.53),
                Osc::new(0.67),
                Osc::new(0.79),
                Osc::new(0.91),
            ],
            voices_r: [
                Osc::new(0.08),
                Osc::new(0.19),
                Osc::new(0.33),
                Osc::new(0.47),
                Osc::new(0.61),
                Osc::new(0.73),
                Osc::new(0.85),
                Osc::new(0.97),
            ],
        }
    }
}

impl MusicalPiece for SlowSynthSweep {
    fn room_params(&self) -> (f64, f64, f64) {
        (0.77, 0.34, 0.28)
    }

    fn sample(&mut self, track_sec: f64, speed: f64, step: f64) -> ([f64; 2], [f64; 2]) {
        let beat = track_sec / self.beat_sec;
        let cycle = beat.rem_euclid(16.0);

        // Two lush 2-bar chords: Cm9 (beats 0..8) -> Abmaj7 (beats 8..16).
        let chords: [[f64; 4]; 2] = [
            [48.0, 55.0, 58.0, 62.0], // Cm9 (C3 G3 Bb3 D4)
            [44.0, 51.0, 55.0, 60.0], // Abmaj7 (Ab2 Eb3 G3 C4)
        ];
        let sub_roots = [36.0, 32.0]; // C2 (65.4 Hz), Ab1 (51.9 Hz)
        let ci = if cycle < 8.0 { 0 } else { 1 };
        let sub_hz = midi_hz(sub_roots[ci]);
        let sub_ph = self.sub_osc.advance(sub_hz, step);
        let sub = ((TAU * sub_ph).sin() * 0.85 + (TAU * 2.0 * sub_ph).sin() * 0.15) * 0.24;

        // Slow expressive resonant filter sweep opening from 240 Hz to 3.6 kHz and closing back.
        let sweep_pos = 0.5 - 0.5 * (TAU * cycle / 16.0).cos();
        let cutoff = 240.0 * 2.0_f64.powf(3.9 * sweep_pos);
        let q = 2.6;

        let mut sl = 0.0;
        let mut sr = 0.0;
        let ch = chords[ci];
        for (i, &note) in ch.iter().enumerate() {
            let hz = midi_hz(note);
            for u in 0..2 {
                let vi = i * 2 + u;
                let det = if u == 0 { 1.0 - 0.0024 } else { 1.0 + 0.0027 };
                let pl = self.voices_l[vi].advance(hz * det, step);
                let pr = self.voices_r[vi].advance(hz / det, step);
                let vl = filtered_saw(pl, hz * det, 14, cutoff, q);
                let vr = filtered_saw(pr, hz / det, 14, cutoff, q);
                let pan = 0.15 + 0.70 * ((vi as f64) / 7.0);
                sl += vl * (1.0 - pan);
                sr += vr * pan;
            }
        }
        let synth = [sl * 0.095, sr * 0.095];

        // Gentle offbeat shaker so tempo feel is clear.
        let sh_since = (beat - 0.5).rem_euclid(1.0);
        let sh = shaker_hit((sh_since * self.beat_sec) / speed, 900);

        let dry = [sub + synth[0] + 0.18 * sh[0], sub + synth[1] + 0.18 * sh[1]];
        let wet = [0.80 * synth[0] + 0.30 * sh[0], 0.80 * synth[1] + 0.30 * sh[1]];
        (dry, wet)
    }
}

fn make_piece(spec: PieceSpec) -> Box<dyn MusicalPiece> {
    match spec.id {
        "house" => Box::new(HouseGroove::new(spec.bpm)),
        "break" => Box::new(VocalBreak::new(spec.bpm)),
        "bass-kicks" => Box::new(BassThroughKicks::new(spec.bpm)),
        "roll-drop" => Box::new(RollToDrop::new(spec.bpm)),
        "sweep" => Box::new(SlowSynthSweep::new(spec.bpm)),
        _ => unreachable!(),
    }
}

/// Renders `frames` starting at `start_track_sec` at tempo `percent`, including a `pre_roll_sec`
/// warm-up of the piece and its stereo room before frame 0 so reverb tails are already settled.
fn render_musical(spec: PieceSpec, start_track_sec: f64, pre_roll_sec: f64, percent: f64, frames: usize) -> Vec<Frame> {
    let mut piece = make_piece(spec);
    let (fb, damp, wet_mix) = piece.room_params();
    let mut room = StereoRoom::new(fb, damp);
    let speed = 1.0 + percent / 100.0;
    let step = 1.0 / RATE_F;

    let warm_frames = ((pre_roll_sec / speed) * RATE_F).round() as usize;
    let total = warm_frames + frames;
    let mut out = Vec::with_capacity(frames);

    for i in 0..total {
        let out_t = (i as f64 - warm_frames as f64) * step;
        let track_sec = start_track_sec + out_t * speed;
        let (dry, wet_send) = piece.sample(track_sec, speed, step);
        let wet = room.process(wet_send);
        if i >= warm_frames {
            out.push([(dry[0] + wet_mix * wet[0]) as f32, (dry[1] + wet_mix * wet[1]) as f32]);
        }
    }
    out
}

/// Peak-scales a stereo buffer to -6 dBFS so neither stretchers nor Mixxx ever clip internally.
fn scale_headroom(frames: &mut [Frame], target_peak: f32) -> f32 {
    let peak = frames.iter().flatten().fold(0.0_f32, |m, &x| m.max(x.abs()));
    if peak > 1e-9 {
        let g = target_peak / peak;
        for f in frames.iter_mut() {
            f[0] *= g;
            f[1] *= g;
        }
        g
    } else {
        1.0
    }
}

/// Applies tiny identical edge fades (4 ms in, 10 ms out) so looping in Web Audio never clicks.
fn apply_edge_fades(frames: &mut [Frame]) {
    let fade_in = (0.004 * RATE_F).round() as usize;
    let fade_out = (0.010 * RATE_F).round() as usize;
    let n = frames.len();
    for (i, f) in frames.iter_mut().take(fade_in.min(n)).enumerate() {
        let g = smooth(i as f64 / fade_in as f64) as f32;
        f[0] *= g;
        f[1] *= g;
    }
    for i in 0..fade_out.min(n) {
        let g = smooth(i as f64 / fade_out as f64) as f32;
        let idx = n - 1 - i;
        frames[idx][0] *= g;
        frames[idx][1] *= g;
    }
}

/// Writes 24-bit PCM stereo WAV.
fn write_wav_24(path: &Path, frames: &[Frame], rate: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data_bytes = (frames.len() * 6) as u32;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_bytes).to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&2u16.to_le_bytes())?; // stereo
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&(rate * 6).to_le_bytes())?;
    w.write_all(&6u16.to_le_bytes())?;
    w.write_all(&24u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    let max_i = 8_388_607.0_f64;
    for &[l, r] in frames {
        for s in [l, r] {
            let v = (f64::from(s).clamp(-1.0, 1.0) * max_i).round() as i32;
            let bytes = v.to_le_bytes();
            w.write_all(&bytes[..3])?;
        }
    }
    w.flush()
}

/// Reads 16/24/32-bit PCM or 32-bit float stereo WAV (for measuring imported Mixxx clips).
fn read_wav(path: &Path) -> io::Result<(u32, Vec<Frame>)> {
    let data = fs::read(path)?;
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a WAV file"));
    }
    let mut pos = 12usize;
    let (mut fmt_tag, mut channels, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
    let mut pcm: &[u8] = &[];
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = (pos + 8 + size).min(data.len());
        let body = &data[pos + 8..end];
        pos += 8 + size + (size & 1);
        if id == b"fmt " && body.len() >= 16 {
            fmt_tag = u16::from_le_bytes(body[0..2].try_into().unwrap());
            channels = u16::from_le_bytes(body[2..4].try_into().unwrap());
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes(body[14..16].try_into().unwrap());
            if fmt_tag == 0xFFFE && body.len() >= 26 {
                fmt_tag = u16::from_le_bytes(body[24..26].try_into().unwrap());
            }
        } else if id == b"data" {
            pcm = body;
        }
    }
    let bps = (bits / 8) as usize;
    let stride = bps * channels as usize;
    let n = pcm.len().checked_div(stride).unwrap_or(0);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = i * stride;
        let read_ch = |c: usize| -> f32 {
            let p = off + c.min(channels as usize - 1) * bps;
            match (fmt_tag, bits) {
                (1, 16) => i16::from_le_bytes([pcm[p], pcm[p + 1]]) as f32 / 32768.0,
                (1, 24) => {
                    let mut v = (pcm[p] as i32) | ((pcm[p + 1] as i32) << 8) | ((pcm[p + 2] as i32) << 16);
                    if v >= 0x800000 {
                        v -= 0x1000000;
                    }
                    v as f32 / 8_388_608.0
                }
                (1, 32) => i32::from_le_bytes(pcm[p..p + 4].try_into().unwrap()) as f32 / 2_147_483_648.0,
                (3, 32) => f32::from_le_bytes(pcm[p..p + 4].try_into().unwrap()),
                _ => 0.0,
            }
        };
        out.push([read_ch(0), read_ch(1)]);
    }
    Ok((rate, out))
}

/// Crisp 3 ms 2.5 kHz sync ping for exact frame alignment of Mixxx recordings.
fn append_sync_ping(buf: &mut Vec<Frame>) -> usize {
    let at = buf.len();
    let len = (0.012 * RATE_F).round() as usize;
    for i in 0..len {
        let t = i as f64 / RATE_F;
        let v = (0.65 * smooth(t / 0.0003) * (-t / 0.002).exp() * (TAU * 2500.0 * t).sin()) as f32;
        buf.push([v, v]);
    }
    at
}

/// Pure 440 Hz tone for verifying Mixxx's key lock kept the pitch constant.
fn append_ref_tone(buf: &mut Vec<Frame>, seconds: f64) -> (usize, usize) {
    let at = buf.len();
    let len = (seconds * RATE_F).round() as usize;
    let edge = (0.02 * RATE_F).round() as usize;
    for i in 0..len {
        let env = smooth(i as f64 / edge as f64) * smooth((len - 1 - i) as f64 / edge as f64);
        let v = (0.35 * env * (TAU * 440.0 * i as f64 / RATE_F).sin()) as f32;
        buf.push([v, v]);
    }
    (at, len)
}

fn kick_positions(spec: PieceSpec, percent: f64, clip_frames: usize) -> Vec<f64> {
    if !spec.has_kicks {
        return Vec::new();
    }
    let beat_out = (60.0 / spec.bpm) / (1.0 + percent / 100.0) * RATE_F;
    let first_beat = if spec.id == "roll-drop" { 8 } else { 0 };
    (first_beat..16).map(|b| b as f64 * beat_out).filter(|&p| p < clip_frames as f64).collect()
}

fn measure_against_perfect(
    spec: PieceSpec,
    percent: f64,
    sound: &[Frame],
    perfect: &[Frame],
    source: &[Frame],
) -> serde_json::Value {
    let n = sound.len().min(perfect.len());
    let s = &sound[..n];
    let p = &perfect[..n];
    let dist_db = distance(s, p, RATE);
    let level_db = louder(s, p);
    let highs_db = louder_highs(s, p, RATE);
    let mono_db = hollow(s, source, RATE);
    let lufs = loudness(s, RATE);
    let kicks = kick_positions(spec, percent, n);
    let (kick_late_ms, kick_rise_ms, kick_before_db, kick_missing) = if kicks.is_empty() {
        (None, None, None, 0usize)
    } else {
        let hs = hits(s, p, RATE, &kicks, false);
        let missing = hs.iter().filter(|h| h.missing()).count();
        let max_abs = |f: fn(&deck_bench::measure::stretch::Hit) -> f64| {
            hs.iter().filter(|h| !h.missing()).map(f).fold(0.0_f64, |a, b| if b.abs() > a.abs() { b } else { a })
        };
        let worst_before = hs.iter().filter(|h| !h.missing()).map(|h| h.early[0]).fold(-140.0_f64, |a, b| a.max(b));
        (Some(max_abs(|h| h.late)), Some(max_abs(|h| h.rise)), Some(worst_before), missing)
    };
    json!({
        "distance_db": (dist_db * 100.0).round() / 100.0,
        "level_vs_perfect_db": (level_db * 100.0).round() / 100.0,
        "highs_vs_perfect_db": (highs_db * 100.0).round() / 100.0,
        "mono_sum_db": (mono_db * 100.0).round() / 100.0,
        "raw_lufs": (lufs * 100.0).round() / 100.0,
        "kick_late_ms": kick_late_ms.map(|v| (v * 100.0).round() / 100.0),
        "kick_rise_ms": kick_rise_ms.map(|v| (v * 100.0).round() / 100.0),
        "kick_before_1_5ms_db": kick_before_db.map(|v| (v * 100.0).round() / 100.0),
        "kick_missing": kick_missing,
    })
}

fn pct_slug(percent: f64) -> String {
    if percent >= 0.0 { format!("p{}", percent.round() as i32) } else { format!("m{}", (-percent).round() as i32) }
}

fn main() -> io::Result<()> {
    let mut out_dir = PathBuf::from("../target/key-lock-clips");
    let mut sources_only = false;
    let mut mixxx_dir: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out_dir = PathBuf::from(args.next().expect("--out needs a path")),
            "--sources-only" => sources_only = true,
            "--mixxx-dir" => mixxx_dir = Some(PathBuf::from(args.next().expect("--mixxx-dir needs a path"))),
            other => {
                eprintln!(
                    "unknown option {other}. Usage: key_lock_clips [--out DIR] [--sources-only] [--mixxx-dir DIR]"
                );
                std::process::exit(2);
            }
        }
    }

    fs::create_dir_all(&out_dir)?;
    let sources_dir = out_dir.join("sources");
    fs::create_dir_all(&sources_dir)?;

    // Build source tracks (0% tempo) and the single concatenated Mixxx reel with sync pings + 440 Hz check.
    let mut reel: Vec<Frame> = vec![SILENCE; (0.6 * RATE_F) as usize];
    let cal_ping = append_sync_ping(&mut reel);
    reel.extend(vec![SILENCE; (0.25 * RATE_F) as usize]);
    let (tone_start, tone_len) = append_ref_tone(&mut reel, 1.4);
    reel.extend(vec![SILENCE; (0.5 * RATE_F) as usize]);

    let mut piece_sources: Vec<(PieceSpec, Vec<Frame>, usize, f32)> = Vec::new();
    let mut reel_entries = Vec::new();

    for spec in PIECES {
        let bar_sec = 4.0 * 60.0 / spec.bpm;
        let pre_sec = PRE_BARS * bar_sec;
        let total_sec = (PRE_BARS + CLIP_BARS + TAIL_BARS) * bar_sec;
        let total_frames = (total_sec * RATE_F).round() as usize;
        let pre_frames = (pre_sec * RATE_F).round() as usize;

        // Render source starting at -pre_sec (so downbeat of bar 1 sits at `pre_frames`), with 1.2s extra room warm-up.
        let mut src = render_musical(spec, -pre_sec, 1.2, 0.0, total_frames);
        let gain = scale_headroom(&mut src, 0.50);
        write_wav_24(&sources_dir.join(format!("{}.wav", spec.id)), &src, RATE)?;

        // Append crisp ping + short silence + full source track to the Mixxx reel.
        let ping_at = append_sync_ping(&mut reel);
        reel.extend(vec![SILENCE; (0.35 * RATE_F) as usize]);
        let src_start = reel.len();
        reel.extend_from_slice(&src);
        reel.extend(vec![SILENCE; (0.55 * RATE_F) as usize]);

        reel_entries.push(json!({
            "id": spec.id,
            "bpm": spec.bpm,
            "ping_frame": ping_at,
            "source_start_frame": src_start,
            "clip_start_frame": src_start + pre_frames,
            "pre_frames": pre_frames,
            "clip_bars": CLIP_BARS,
            "bar_sec": bar_sec,
        }));
        piece_sources.push((spec, src, pre_frames, gain));
    }

    let end_ping = append_sync_ping(&mut reel);
    reel.extend(vec![SILENCE; (0.8 * RATE_F) as usize]);
    write_wav_24(&out_dir.join("mixxx_reel.wav"), &reel, RATE)?;

    let reel_meta = json!({
        "sample_rate": RATE,
        "total_frames": reel.len(),
        "duration_sec": reel.len() as f64 / RATE_F,
        "cal_ping_frame": cal_ping,
        "end_ping_frame": end_ping,
        "tone_440_start_frame": tone_start,
        "tone_440_len_frames": tone_len,
        "percents": PERCENTS,
        "pieces": reel_entries,
    });
    fs::write(out_dir.join("mixxx_reel.json"), serde_json::to_string_pretty(&reel_meta).unwrap() + "\n")?;
    println!(
        "Wrote Mixxx reel ({:.2} s, {} frames) and 5 source tracks to {}",
        reel.len() as f64 / RATE_F,
        reel.len(),
        out_dir.display()
    );

    if sources_only {
        return Ok(());
    }

    // Render all 5 pieces x 3 tempos x (own, bungee, signalsmith, no-key-lock, perfect) and measure against perfect.
    let wav_dir = out_dir.join("wav");
    fs::create_dir_all(&wav_dir)?;
    let mut meta_sets = Vec::new();
    let mut all_measures = Vec::new();

    for (spec, src, pre_frames, src_gain) in &piece_sources {
        let bar_sec = 4.0 * 60.0 / spec.bpm;
        for &percent in &PERCENTS {
            let speed = 1.0 + percent / 100.0;
            let clip_sec = (CLIP_BARS * bar_sec) / speed;
            let clip_frames = (clip_sec * RATE_F).round() as usize;
            let ride = Ride::steady(*pre_frames as f64, percent);
            let slug = pct_slug(percent);

            // Render perfect directly at target tempo with identical scale factor as source.
            let mut perfect = render_musical(*spec, 0.0, PRE_BARS * bar_sec + 1.2, percent, clip_frames);
            for f in &mut perfect {
                f[0] *= *src_gain;
                f[1] *= *src_gain;
            }

            type MakeStretch = fn(u32) -> Box<dyn Stretch>;
            let machines: [(&str, &str, MakeStretch); 3] = [
                ("own", "Own engine", stretch_own::make),
                ("bungee", "Bungee", stretch_bungee::make),
                ("signalsmith", "Signalsmith", stretch_signalsmith::make),
            ];

            let mut versions: Vec<(&str, &str, Vec<Frame>)> = Vec::new();
            for (vid, vname, make_fn) in machines {
                let mut m = make_fn(RATE);
                let out = play(m.as_mut(), src, &ride, clip_frames);
                versions.push((vid, vname, out));
            }
            versions.push(("no-key-lock", "No key lock", without_key_lock(src, &ride, clip_frames)));
            versions.push(("perfect", "Calculated directly (check)", perfect.clone()));

            // Also include and measure pre-recorded aligned Mixxx clip if provided.
            if let Some(mdir) = &mixxx_dir {
                let mpath = mdir.join(format!("{}-{}-mixxx.wav", spec.id, slug));
                if mpath.exists() {
                    let (mrate, mut msound) = read_wav(&mpath)?;
                    assert_eq!(mrate, RATE, "Mixxx clip rate mismatch for {}", mpath.display());
                    msound.resize(clip_frames, SILENCE);
                    versions.push(("mixxx", "Mixxx 2.4", msound));
                }
            }

            let mut clips_meta = Vec::new();
            let mut set_measures = serde_json::Map::new();
            let src_slice = &src[*pre_frames..(*pre_frames + clip_frames).min(src.len())];

            for (vid, vname, mut audio) in versions {
                let m = measure_against_perfect(*spec, percent, &audio, &perfect, src_slice);
                set_measures.insert(vid.to_string(), m);
                apply_edge_fades(&mut audio);
                let fname = format!("{}-{}-{}.wav", spec.id, slug, vid);
                write_wav_24(&wav_dir.join(&fname), &audio, RATE)?;
                clips_meta.push(json!({
                    "id": vid,
                    "name": vname,
                    "wav": fname,
                }));
            }

            all_measures.push(json!({
                "piece": spec.id,
                "percent": percent,
                "slug": slug,
                "duration_sec": (clip_sec * 1000.0).round() / 1000.0,
                "versions": set_measures,
            }));

            let pct_label =
                if percent >= 0.0 { format!("+{}%", percent as i32) } else { format!("{}%", percent as i32) };
            meta_sets.push(json!({
                "id": format!("{}-{}", spec.id, slug),
                "pieceId": spec.id,
                "pieceShortTitle": spec.short_title,
                "pieceTitle": spec.title,
                "percent": percent,
                "percentSlug": slug,
                "percentLabel": pct_label,
                "title": format!("{} at {}", spec.title, pct_label),
                "note": spec.note,
                "bpm": (spec.bpm * speed * 100.0).round() / 100.0,
                "baseBpm": spec.bpm,
                "bars": CLIP_BARS as u32,
                "beats": (CLIP_BARS * 4.0) as u32,
                "durationSec": (clip_sec * 1000.0).round() / 1000.0,
                "clips": clips_meta,
            }));
            println!("  Rendered {}-{} ({:.2} s)", spec.id, slug, clip_sec);
        }
    }

    fs::write(out_dir.join("meta.json"), serde_json::to_string_pretty(&json!({ "sets": meta_sets })).unwrap() + "\n")?;
    fs::write(
        out_dir.join("measurements.json"),
        serde_json::to_string_pretty(&json!({ "rate": RATE, "sets": all_measures })).unwrap() + "\n",
    )?;
    println!("Done: {} piece-tempo sets written to {}", meta_sets.len(), out_dir.display());
    Ok(())
}
