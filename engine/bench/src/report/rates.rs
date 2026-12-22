//! Measures aliasing/imaging rejection (`False notes`) and passband flatness (`High notes`)
//! across sample-rate conversions using a Kaiser-windowed FFT.

use super::real::{RealMeasurement, loaded_track, rate_label};
use crate::run::{Blocks, Script, run};
use crate::tracks;
use deck_core::{Deck, Frame, Press, START_MS, Track, frames_in};
use std::f64::consts::TAU;

/// Target from `engine/SPEC.md`: false notes below -90 dB up to 20 kHz.
pub const FALSE_NOTES_LIMIT_DB: f64 = -90.0;
/// Target from `engine/SPEC.md`: loudness of high notes within 0.1 dB.
pub const HIGH_NOTES_LIMIT_DB: f64 = 0.1;

/// Allowed phase difference between left and right on `tracks::note` (~1.1 deg), catching polarity flips,
/// channel swaps, mono mixes and inter-channel delays.
const STEREO_PHASE_TOL_RAD: f64 = 0.02;
const AUDIBLE_MAX_HZ: f64 = 20_000.0;
const BLOCK: usize = 256;
const LEVEL: f64 = 0.9;
/// Analysis window length (~186 ms at 44.1 kHz, ~85 ms at 96 kHz).
const WIN_LEN: usize = 8_192;
/// 2x zero-padded FFT keeps peak scalloping loss below 0.15 dB.
const FFT_LEN: usize = 16_384;
/// Kaiser beta = 14 gives sidelobes below -125 dB, well below the -90 dB false-notes target.
const KAISER_BETA: f64 = 14.0;

/// `(file_rate, card_rate)` pairs covering downsampling and upsampling, including 32 and 22.05 kHz files.
const RATE_PAIRS: [(u32, u32); 8] = [
    (48_000, 44_100),
    (96_000, 44_100),
    (192_000, 44_100),
    (96_000, 48_000),
    (44_100, 48_000),
    (44_100, 96_000),
    (32_000, 44_100),
    (22_050, 44_100),
];

#[derive(Clone, Copy, Default)]
pub(super) struct Complex {
    pub(super) re: f64,
    pub(super) im: f64,
}

impl Complex {
    pub(super) fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub(super) fn mul(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im, im: self.re * other.im + self.im * other.re }
    }

    pub(super) fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
}

pub(super) fn fft_in_place(buf: &mut [Complex], inverse: bool) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    let mut j = 0_usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2;
    while len <= n {
        let half = len >> 1;
        let step = sign * TAU / len as f64;
        let (w_sin, w_cos) = step.sin_cos();
        for start in (0..n).step_by(len) {
            let mut wr = 1.0_f64;
            let mut wi = 0.0_f64;
            for k in 0..half {
                let u = buf[start + k];
                let v = buf[start + k + half];
                let tr = v.re * wr - v.im * wi;
                let ti = v.re * wi + v.im * wr;
                buf[start + k] = Complex::new(u.re + tr, u.im + ti);
                buf[start + k + half] = Complex::new(u.re - tr, u.im - ti);
                let next_wr = wr * w_cos - wi * w_sin;
                wi = wr * w_sin + wi * w_cos;
                wr = next_wr;
            }
        }
        len <<= 1;
    }

    if inverse {
        let scale = 1.0 / n as f64;
        for c in buf.iter_mut() {
            c.re *= scale;
            c.im *= scale;
        }
    }
}

pub(super) fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half = 0.5 * x;
    for k in 1..=40 {
        term *= half / f64::from(k);
        let sq = term * term;
        sum += sq;
        if sq < sum * 1e-18 {
            break;
        }
    }
    sum
}

pub(super) struct Window {
    samples: Vec<f64>,
    sum: f64,
}

impl Window {
    pub(super) fn kaiser(len: usize, beta: f64) -> Self {
        let inv_i0 = 1.0 / bessel_i0(beta);
        let denom = (len.saturating_sub(1)).max(1) as f64;
        let mut samples = Vec::with_capacity(len);
        let mut sum = 0.0;
        for i in 0..len {
            let r = 2.0 * i as f64 / denom - 1.0;
            let w = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) * inv_i0;
            samples.push(w);
            sum += w;
        }
        Self { samples, sum }
    }
}

/// Exact single-tone gain error (signed dB, choosing the channel furthest from 0 dB) and inter-channel phase error
/// (radians, 0 for exact quadrature `L = A sin`, `R = -A cos`) at `hz`.
pub(super) fn tone_gain_and_phase_error(slice: &[Frame], card_rate: u32, hz: f64, win: &Window) -> (f64, f64) {
    let omega = TAU * hz / f64::from(card_rate);
    let (d_sin, d_cos) = omega.sin_cos();
    let mut re = [0.0_f64; 2];
    let mut im = [0.0_f64; 2];
    let mut sin_t = 0.0_f64;
    let mut cos_t = 1.0_f64;

    for (i, (&frame, &w)) in slice.iter().zip(&win.samples).enumerate() {
        if !frame[0].is_finite() || !frame[1].is_finite() {
            return (f64::INFINITY, f64::INFINITY);
        }
        if i.is_multiple_of(2048) {
            (sin_t, cos_t) = (omega * i as f64).sin_cos();
        }
        let wl = f64::from(frame[0]) * w;
        let wr = f64::from(frame[1]) * w;
        re[0] += wl * cos_t;
        im[0] += wl * sin_t;
        re[1] += wr * cos_t;
        im[1] += wr * sin_t;

        let next_s = sin_t * d_cos + cos_t * d_sin;
        let next_c = cos_t * d_cos - sin_t * d_sin;
        sin_t = next_s;
        cos_t = next_c;
    }

    let mut worst_signed = 0.0_f64;
    for ch in 0..2 {
        let peak = 2.0 * re[ch].hypot(im[ch]) / win.sum;
        let db = if peak <= 0.0 { f64::NEG_INFINITY } else { 20.0 * (peak / LEVEL).log10() };
        if db.abs() > worst_signed.abs() {
            worst_signed = db;
        }
    }

    let dot = re[0] * re[1] + im[0] * im[1];
    let cross = re[0] * im[1] - im[0] * re[1];
    let phase_err = if dot == 0.0 && cross == 0.0 { f64::INFINITY } else { dot.atan2(cross).abs() };
    (worst_signed, phase_err)
}

/// Loudest unwanted note anywhere up to 20 kHz, across left and right independently.
/// Returns `(db_relative_to_input, spur_hz)`.
pub(super) fn worst_false_note_up_to_20k(
    slice: &[Frame],
    card_rate: u32,
    input_hz: f64,
    win: &Window,
    buf: &mut [Complex],
) -> (f64, f64) {
    let rate_f = f64::from(card_rate);
    let card_nyq = 0.5 * rate_f;
    let bin_hz_step = rate_f / FFT_LEN as f64;
    let max_bin = ((AUDIBLE_MAX_HZ / bin_hz_step).floor() as usize).min(FFT_LEN / 2 - 1);
    // Exclude only the Kaiser mainlobe around the true note when the true note can exist in the output.
    let guard_hz = (9.0 * rate_f / WIN_LEN as f64).max(90.0);
    let mask_input = input_hz < card_nyq;

    let mut worst_mag = 0.0_f64;
    let mut worst_hz = 0.0_f64;

    for ch in 0..2 {
        for (slot, (&frame, &w)) in buf[..WIN_LEN].iter_mut().zip(slice.iter().zip(&win.samples)) {
            if !frame[ch].is_finite() {
                return (f64::INFINITY, 0.0);
            }
            *slot = Complex::new(f64::from(frame[ch]) * w, 0.0);
        }
        buf[WIN_LEN..].fill(Complex::default());
        fft_in_place(buf, false);

        for (bin, c) in buf[1..=max_bin].iter().enumerate() {
            let freq = (bin + 1) as f64 * bin_hz_step;
            if mask_input && (freq - input_hz).abs() <= guard_hz {
                continue;
            }
            let mag = 2.0 * c.norm_sq().sqrt() / win.sum;
            if mag > worst_mag {
                worst_mag = mag;
                worst_hz = freq;
            }
        }
    }

    let db = if worst_mag <= 0.0 { f64::NEG_INFINITY } else { 20.0 * (worst_mag / LEVEL).log10() };
    (db, worst_hz)
}

fn push_unique(list: &mut Vec<f64>, hz: f64, file_nyq: f64) {
    if !hz.is_finite() || hz < 50.0 || hz >= 0.995 * file_nyq {
        return;
    }
    if list.iter().all(|&existing| (existing - hz).abs() > 100.0) {
        list.push(hz);
    }
}

/// Builds the passband (`High notes`) and limit-straddling (`False notes`) frequency lists for one rate pair.
fn test_frequencies(file_rate: u32, card_rate: u32) -> (Vec<f64>, Vec<f64>) {
    let file_nyq = 0.5 * f64::from(file_rate);
    let card_nyq = 0.5 * f64::from(card_rate);
    let low_nyq = file_nyq.min(card_nyq);
    let pass_max = AUDIBLE_MAX_HZ.min(0.9 * low_nyq);

    // High notes: pure tones from 1 kHz up to min(20 kHz, 90% of half the lower rate).
    let high_freqs = vec![1_000.0, 0.50 * pass_max, 0.75 * pass_max, 0.90 * pass_max, pass_max];

    // False notes: tones on both sides of the limit (below low_nyq, near file_nyq, and above card_nyq).
    let mut false_freqs = Vec::new();
    push_unique(&mut false_freqs, 0.85 * low_nyq, file_nyq);
    push_unique(&mut false_freqs, pass_max, file_nyq);
    push_unique(&mut false_freqs, 0.90 * low_nyq, file_nyq);
    push_unique(&mut false_freqs, 0.95 * low_nyq, file_nyq);
    push_unique(&mut false_freqs, 0.98 * low_nyq, file_nyq);

    if file_rate > card_rate {
        // Above card Nyquist: right over the card limit, aliases just below 20 kHz, mid-band, low-band, and near file Nyquist.
        push_unique(&mut false_freqs, 1.02 * card_nyq, file_nyq);
        push_unique(&mut false_freqs, 1.05 * card_nyq, file_nyq);
        let alias_19k5 = f64::from(card_rate) - 19_500.0;
        if alias_19k5 > card_nyq {
            push_unique(&mut false_freqs, alias_19k5, file_nyq);
        }
        let alias_600 = f64::from(card_rate) - 600.0;
        if alias_600 > card_nyq {
            push_unique(&mut false_freqs, alias_600, file_nyq);
        }
        for frac in [0.60, 0.80, 0.97] {
            let f = frac * file_nyq;
            if f > card_nyq {
                push_unique(&mut false_freqs, f, file_nyq);
            }
        }
    }

    (high_freqs, false_freqs)
}

fn render_tone_slice(
    make: &(dyn Fn(u32) -> Box<dyn Deck> + Sync),
    file_rate: u32,
    card_rate: u32,
    hz: f64,
) -> Vec<Frame> {
    let s = frames_in(START_MS, card_rate);
    let play_at = 64_u64;
    let settle = frames_in(40.0, card_rate);
    let total_out = play_at + s + settle + WIN_LEN as u64 + frames_in(5.0, card_rate);
    let needed_secs = total_out as f64 / f64::from(card_rate) + 0.05;
    let file_frames = (needed_secs * f64::from(file_rate)).ceil() as usize;
    let track = Track::from_frames(file_rate, &tracks::note(file_rate, file_frames, hz, LEVEL));

    let script = Script::new(total_out).press(0, Press::Load(loaded_track(track))).press(play_at, Press::Play);
    let mut deck = make(card_rate);
    let rec = run(deck.as_mut(), &script, &Blocks::Same(BLOCK));

    let from = (play_at + s + settle) as usize;
    rec.sound[from..from + WIN_LEN].to_vec()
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

/// Measures `False notes` (aliasing/imaging up to 20 kHz) and `High notes` (passband loudness) across all 8 rate pairs.
pub fn measure_false_and_high_notes(make: &(dyn Fn(u32) -> Box<dyn Deck> + Sync)) -> Vec<RealMeasurement> {
    let win = Window::kaiser(WIN_LEN, KAISER_BETA);
    let mut fft_buf = vec![Complex::default(); FFT_LEN];

    let mut worst_false_db = f64::NEG_INFINITY;
    let mut worst_false_note = String::new();
    let mut worst_high_abs = 0.0_f64;
    let mut worst_high_note = String::new();
    let mut bad_stereo_note: Option<String> = None;

    for (file_rate, card_rate) in RATE_PAIRS {
        let (high_freqs, false_freqs) = test_frequencies(file_rate, card_rate);
        let pair = format!("{}->{}", rate_label(file_rate), rate_label(card_rate));

        // Combine both lists so shared frequencies (such as `pass_max`) are only rendered once.
        let mut combined: Vec<(f64, bool, bool)> = Vec::new();
        for hz in high_freqs {
            combined.push((hz, true, false));
        }
        for hz in false_freqs {
            if let Some(entry) = combined.iter_mut().find(|(f, _, _)| (*f - hz).abs() < 1.0) {
                entry.2 = true;
            } else {
                combined.push((hz, false, true));
            }
        }

        for (hz, check_high, check_false) in combined {
            let slice = render_tone_slice(make, file_rate, card_rate, hz);

            if check_high {
                let (signed_db, phase_err) = tone_gain_and_phase_error(&slice, card_rate, hz, &win);
                let abs_db = signed_db.abs();
                if phase_err > STEREO_PHASE_TOL_RAD && bad_stereo_note.is_none() {
                    let deg = phase_err.to_degrees();
                    bad_stereo_note = Some(format!("{pair} L/R {deg:.0}deg"));
                }
                let worse = abs_db.is_nan() || (!worst_high_abs.is_nan() && abs_db >= worst_high_abs);
                if worse || worst_high_note.is_empty() {
                    worst_high_abs = abs_db;
                    let khz = hz / 1000.0;
                    worst_high_note = if signed_db.is_finite() {
                        format!("{pair} {khz:.1}k ({signed_db:+.2})")
                    } else {
                        format!("{pair} {khz:.1}k")
                    };
                }
            }

            if check_false {
                let (db, spur_hz) = worst_false_note_up_to_20k(&slice, card_rate, hz, &win, &mut fft_buf);
                let worse = db.is_nan() || (!worst_false_db.is_nan() && db > worst_false_db);
                if worse || worst_false_note.is_empty() {
                    worst_false_db = db;
                    worst_false_note = format!("{pair} {:.1}k@{:.1}k", hz / 1000.0, spur_hz / 1000.0);
                }
            }
        }
    }

    let false_ok = !worst_false_db.is_nan() && worst_false_db < FALSE_NOTES_LIMIT_DB;
    let high_ok = bad_stereo_note.is_none() && worst_high_abs.is_finite() && worst_high_abs <= HIGH_NOTES_LIMIT_DB;
    if let Some(stereo_err) = bad_stereo_note {
        worst_high_note = stereo_err;
    }

    vec![
        RealMeasurement {
            key: "false_notes_db",
            name: "False notes",
            target: "<-90 dB",
            value: (!worst_false_db.is_nan()).then_some(worst_false_db),
            display: format_db(worst_false_db),
            ok: false_ok,
            info: false,
            time_dependent: false,
            note: worst_false_note,
            baseline_values: if !worst_false_db.is_nan() {
                vec![("false_notes_db", worst_false_db)]
            } else {
                Vec::new()
            },
        },
        RealMeasurement {
            key: "high_notes_db",
            name: "High notes",
            target: "<=0.1 dB",
            value: worst_high_abs.is_finite().then_some(worst_high_abs),
            display: if worst_high_abs.is_finite() { format!("{worst_high_abs:.3} dB") } else { "inf dB".to_string() },
            ok: high_ok,
            info: false,
            time_dependent: false,
            note: worst_high_note,
            baseline_values: if worst_high_abs.is_finite() {
                vec![("high_notes_db", worst_high_abs)]
            } else {
                Vec::new()
            },
        },
    ]
}
