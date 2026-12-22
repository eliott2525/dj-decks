//! Sounds we calculate ourselves. They are always the same, and never louder than full volume.
//!
//! In every one of them the left and right sides differ, so a deck that swaps or mixes them is caught.

use deck_core::{Frame, MAX_FRAMES};
use std::f64::consts::{PI, TAU};

/// Duration of one synthetic kick drum, in seconds.
pub(crate) const KICK_DURATION: f64 = 0.200;

/// Bits per channel stored inside `[f32; 2]` for [`places`]: 2 exponent bits + 23 mantissa bits.
const HALF_BITS: u32 = 25;
const HALF_MASK: u32 = (1 << HALF_BITS) - 1;
const TAG_BITS: u32 = 19;
const TAG_MASK: u64 = (1 << TAG_BITS) - 1;
const PLACE_LIMIT: u64 = 1 << (2 * HALF_BITS - TAG_BITS);
/// Four exponents (123..=126) keep every magnitude in `[0.0625, 1.0)`, normal and never silent.
const BASE_EXP: u32 = 123;
const FEISTEL_KEYS: [u64; 4] =
    [0x9e37_79b9_7f4a_7c15, 0xbf58_476d_1ce4_e5b9, 0x94d0_49bb_1331_11eb, 0xd6e8_feb8_6659_fd93];

fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn feistel_round(v: u32, key: u64) -> u32 {
    (mix64(u64::from(v).wrapping_add(key)) as u32) & HALF_MASK
}

fn place_tag(idx: u64) -> u64 {
    mix64(idx.wrapping_add(0x517c_c1b7_2722_0a95)) & TAG_MASK
}

fn encode_channel(bits: u32, negative: bool) -> f32 {
    let exp = BASE_EXP + (bits >> 23);
    let mant = bits & 0x007f_ffff;
    let sign = u32::from(negative) << 31;
    f32::from_bits(sign | (exp << 23) | mant)
}

fn decode_channel(value: f32, expected_negative: bool) -> Option<u32> {
    let raw = value.to_bits();
    let is_neg = (raw >> 31) != 0;
    if is_neg != expected_negative {
        return None;
    }
    let exp = (raw >> 23) & 0xff;
    if !(BASE_EXP..BASE_EXP + 4).contains(&exp) {
        return None;
    }
    let exp_bits = exp - BASE_EXP;
    let mant = raw & 0x007f_ffff;
    Some((exp_bits << 23) | mant)
}

fn encode_place(idx: u64) -> Frame {
    let tag = place_tag(idx);
    let packed = (idx << TAG_BITS) | tag;
    let mut a = (packed as u32) & HALF_MASK;
    let mut b = ((packed >> HALF_BITS) as u32) & HALF_MASK;
    // Four Feistel rounds avalanche every input bit into both channels so any blend or scaling breaks the tag.
    a ^= feistel_round(b, FEISTEL_KEYS[0]);
    b ^= feistel_round(a, FEISTEL_KEYS[1]);
    a ^= feistel_round(b, FEISTEL_KEYS[2]);
    b ^= feistel_round(a, FEISTEL_KEYS[3]);
    // Left is always positive and right is always negative, so swaps and mono mixes fail immediately.
    [encode_channel(a, false), encode_channel(b, true)]
}

/// A track where each frame encodes its own place, so [`place`] can say which frame of the track was read.
/// Works for tracks of up to [`deck_core::MAX_FRAMES`] frames. The first frame of the list is number `first`.
pub fn places(first: u64, frames: usize) -> Vec<Frame> {
    debug_assert!(first.saturating_add(frames as u64) <= PLACE_LIMIT);
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let idx = first.wrapping_add(i as u64) & (PLACE_LIMIT - 1);
        out.push(encode_place(idx));
    }
    out
}

/// The place encoded in a frame that comes from [`places`], bit for bit. `None` for anything else: silence, a blend of
/// two places, a frame made quieter, left and right swapped. A wrong answer must be rarer than one in ten thousand.
pub fn place(frame: Frame) -> Option<u64> {
    let mut a = decode_channel(frame[0], false)?;
    let mut b = decode_channel(frame[1], true)?;
    b ^= feistel_round(a, FEISTEL_KEYS[3]);
    a ^= feistel_round(b, FEISTEL_KEYS[2]);
    b ^= feistel_round(a, FEISTEL_KEYS[1]);
    a ^= feistel_round(b, FEISTEL_KEYS[0]);
    let packed = u64::from(a) | (u64::from(b) << HALF_BITS);
    let idx = packed >> TAG_BITS;
    let tag = packed & TAG_MASK;
    if idx <= MAX_FRAMES && tag == place_tag(idx) { Some(idx) } else { None }
}

/// Several steady low notes at once, all below 200 Hz, with nothing that starts or stops. Peaks near full volume.
/// Above 3 kHz there is less than -120 dB, so anything louder that comes out up there was made by the deck.
pub fn low_notes(rate: u32, frames: usize) -> Vec<Frame> {
    // Coprime frequencies below 200 Hz with different sets on left and right so channels never match.
    const LEFT_HZ: [f64; 4] = [53.0, 89.0, 137.0, 181.0];
    const LEFT_PHI: [f64; 4] = [0.3, 1.7, 2.9, 4.1];
    const RIGHT_HZ: [f64; 4] = [61.0, 103.0, 149.0, 193.0];
    const RIGHT_PHI: [f64; 4] = [0.8, 2.2, 3.6, 5.1];
    const GAIN: f64 = 0.24;
    const RESYNC: usize = 2048;

    let rate = f64::from(rate.max(1));
    let mut out = Vec::with_capacity(frames);
    if frames == 0 {
        return out;
    }

    let step_l = LEFT_HZ.map(|hz| (TAU * hz / rate).sin_cos());
    let step_r = RIGHT_HZ.map(|hz| (TAU * hz / rate).sin_cos());

    let mut osc_l = [(0.0_f64, 1.0_f64); 4];
    let mut osc_r = [(0.0_f64, 1.0_f64); 4];

    for i in 0..frames {
        if i.is_multiple_of(RESYNC) {
            let t = i as f64 / rate;
            for ((slot, &hz), &phi) in osc_l.iter_mut().zip(&LEFT_HZ).zip(&LEFT_PHI) {
                *slot = (TAU * hz * t + phi).sin_cos();
            }
            for ((slot, &hz), &phi) in osc_r.iter_mut().zip(&RIGHT_HZ).zip(&RIGHT_PHI) {
                *slot = (TAU * hz * t + phi).sin_cos();
            }
        }
        let l = GAIN * (osc_l[0].0 + osc_l[1].0 + osc_l[2].0 + osc_l[3].0);
        let r = GAIN * (osc_r[0].0 + osc_r[1].0 + osc_r[2].0 + osc_r[3].0);
        out.push([l as f32, r as f32]);

        for (osc, &(ds, dc)) in osc_l.iter_mut().zip(&step_l) {
            let (s, c) = *osc;
            *osc = (s * dc + c * ds, c * dc - s * ds);
        }
        for (osc, &(ds, dc)) in osc_r.iter_mut().zip(&step_r) {
            let (s, c) = *osc;
            *osc = (s * dc + c * ds, c * dc - s * ds);
        }
    }
    out
}

/// Evaluates the continuous-time stereo kick drum at `t` seconds after its start.
/// Returns `[0.0, 0.0]` outside `[0.0, KICK_DURATION)`.
pub(crate) fn kick_sample(t: f64) -> [f64; 2] {
    if !(0.0..KICK_DURATION).contains(&t) {
        return [0.0, 0.0];
    }
    // Smooth 0.5 ms attack and 20 ms release avoid aliasing when sampled between frames.
    const ATTACK: f64 = 0.0005;
    const RELEASE_START: f64 = KICK_DURATION - 0.020;

    let env_attack = if t < ATTACK { 0.5 * (1.0 - (PI * t / ATTACK).cos()) } else { 1.0 };
    let env_release = if t > RELEASE_START {
        0.5 * (1.0 + (PI * (t - RELEASE_START) / (KICK_DURATION - RELEASE_START)).cos())
    } else {
        1.0
    };
    let window = env_attack * env_release;

    // Pitch-swept body plus a short bandlimited beater transient; left and right differ slightly.
    let phase_l = TAU * (50.0 * t + (180.0 - 50.0) * 0.022 * (1.0 - (-t / 0.022).exp()));
    let body_l = 0.68 * (-t / 0.036).exp() * phase_l.sin();
    let punch_l = 0.25 * (-t / 0.0025).exp() * (TAU * 2200.0 * t).sin();

    let phase_r = TAU * (55.0 * t + (165.0 - 55.0) * 0.025 * (1.0 - (-t / 0.025).exp()));
    let body_r = 0.68 * (-t / 0.038).exp() * phase_r.sin();
    let punch_r = 0.25 * (-t / 0.0022).exp() * (TAU * 2750.0 * t).sin();

    [window * (body_l + punch_l), window * (body_r + punch_r)]
}

/// One kick drum at each of `at`, in frames, with silence in between. A kick can start between two frames.
/// Each one starts sharply and lasts about 200 ms. The same kick every time, apart from the part of a frame.
pub fn kicks(rate: u32, frames: usize, at: &[f64]) -> Vec<Frame> {
    let mut acc = vec![[0.0_f64; 2]; frames];
    if frames == 0 || rate == 0 {
        return vec![[0.0, 0.0]; frames];
    }
    let rate_f = f64::from(rate);
    let len_frames = KICK_DURATION * rate_f;

    for &onset in at {
        if !onset.is_finite() {
            continue;
        }
        let start = onset.ceil().max(0.0);
        let end = (onset + len_frames).ceil().min(frames as f64);
        if start >= end {
            continue;
        }
        let i_start = start as usize;
        let i_end = end as usize;
        for (i, slot) in acc[i_start..i_end].iter_mut().enumerate() {
            let n = i_start + i;
            let t = (n as f64 - onset) / rate_f;
            let s = kick_sample(t);
            slot[0] += s[0];
            slot[1] += s[1];
        }
    }

    acc.into_iter().map(|[l, r]| [l.clamp(-1.0, 1.0) as f32, r.clamp(-1.0, 1.0) as f32]).collect()
}

/// One pure note. `level` is its peak, 1.0 for full volume. Right is a quarter of a turn behind left.
pub fn note(rate: u32, frames: usize, hz: f64, level: f64) -> Vec<Frame> {
    if frames == 0 || rate == 0 || !hz.is_finite() || !level.is_finite() {
        return vec![[0.0, 0.0]; frames];
    }
    let level = level.clamp(-1.0, 1.0);
    let rate_f = f64::from(rate);
    let omega = TAU * hz / rate_f;
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let (s, c) = (omega * i as f64).sin_cos();
        // sin(theta - pi/2) = -cos(theta), so right is a quarter of a turn behind left.
        out.push([(level * s) as f32, (level * -c) as f32]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::Track;

    #[test]
    fn places_round_trip_and_reject_corruptions() {
        let starts = [0, 1, 1000, MAX_FRAMES - 100];
        for start in starts {
            let frames = places(start, 100);
            for (i, &frame) in frames.iter().enumerate() {
                assert!(frame[0].abs() <= 1.0 && frame[1].abs() <= 1.0);
                assert_ne!(frame[0], frame[1]);
                assert_eq!(place(frame), Some(start + i as u64));
                // Swapped left and right must fail.
                assert_eq!(place([frame[1], frame[0]]), None);
                // Mono mix must fail.
                let mono = 0.5 * (frame[0] + frame[1]);
                assert_eq!(place([mono, mono]), None);
                // Negated must fail.
                assert_eq!(place([-frame[0], -frame[1]]), None);
            }
        }
        assert_eq!(place([0.0, 0.0]), None);
        assert_eq!(place([f32::NAN, 0.0]), None);
        assert_eq!(place([f32::INFINITY, -0.5]), None);
    }

    #[test]
    fn places_survive_track_round_trip() {
        let frames = places(123_456, 2048);
        let track = Track::from_frames(44_100, &frames);
        let mut read_back = vec![[0.0; 2]; frames.len()];
        assert_eq!(track.read(0, &mut read_back), 0);
        for (i, &frame) in read_back.iter().enumerate() {
            assert_eq!(place(frame), Some(123_456 + i as u64));
        }
    }

    #[test]
    fn places_false_positive_rate_below_one_in_ten_thousand() {
        let a = places(0, 50_000);
        let b = places(50_000, 50_000);
        let mut false_hits = 0usize;
        let mut total = 0usize;

        // Blends of two places at several weights.
        for (&fa, &fb) in a.iter().zip(&b) {
            for w in [0.1_f32, 0.25, 0.5, 0.75, 0.9] {
                let blended = [fa[0] * w + fb[0] * (1.0 - w), fa[1] * w + fb[1] * (1.0 - w)];
                if place(blended).is_some() {
                    false_hits += 1;
                }
                total += 1;
            }
            // Scaled quieter.
            for g in [0.5_f32, 0.9, 0.99, 0.9999] {
                if place([fa[0] * g, fa[1] * g]).is_some() {
                    false_hits += 1;
                }
                total += 1;
            }
        }
        // Must be far rarer than 1 in 10,000.
        let rate = false_hits as f64 / total as f64;
        assert!(rate < 1e-4, "false positive rate too high: {false_hits}/{total} ({rate:.6})");
    }

    #[test]
    fn low_notes_peak_and_stereo_difference() {
        let frames = low_notes(48_000, 48_000);
        let peak_l = frames.iter().map(|f| f[0].abs()).fold(0.0_f32, f32::max);
        let peak_r = frames.iter().map(|f| f[1].abs()).fold(0.0_f32, f32::max);
        assert!(peak_l > 0.85 && peak_l <= 1.0, "peak_l = {peak_l}");
        assert!(peak_r > 0.85 && peak_r <= 1.0, "peak_r = {peak_r}");
        let max_diff = frames.iter().map(|f| (f[0] - f[1]).abs()).fold(0.0_f32, f32::max);
        assert!(max_diff > 0.5, "channels should differ: max_diff = {max_diff}");
    }

    #[test]
    fn kicks_bounds_silence_and_stereo_difference() {
        let rate = 48_000;
        let frames = kicks(rate, rate as usize, &[4_800.25, 28_800.75]);
        let peak_l = frames.iter().map(|f| f[0].abs()).fold(0.0_f32, f32::max);
        let peak_r = frames.iter().map(|f| f[1].abs()).fold(0.0_f32, f32::max);
        assert!(peak_l > 0.7 && peak_l <= 1.0, "peak_l = {peak_l}");
        assert!(peak_r > 0.7 && peak_r <= 1.0, "peak_r = {peak_r}");
        // Silence before first kick and well after it (before second kick).
        assert!(frames[..4_800].iter().all(|&f| f == [0.0, 0.0]));
        assert!(frames[15_000..28_800].iter().all(|&f| f == [0.0, 0.0]));
        let max_diff = frames.iter().map(|f| (f[0] - f[1]).abs()).fold(0.0_f32, f32::max);
        assert!(max_diff > 0.2, "channels should differ: max_diff = {max_diff}");
    }

    #[test]
    fn note_quarter_turn_lag_and_peak() {
        let rate = 48_000;
        let hz = 400.0; // Exact period of 120 frames, quarter period = 30 frames.
        let frames = note(rate, 480, hz, 0.8);
        let peak_l = frames.iter().map(|f| f[0].abs()).fold(0.0_f32, f32::max);
        let peak_r = frames.iter().map(|f| f[1].abs()).fold(0.0_f32, f32::max);
        assert!((peak_l - 0.8).abs() < 1e-6);
        assert!((peak_r - 0.8).abs() < 1e-6);
        // Right at frame i + 30 equals left at frame i.
        for i in 0..360 {
            assert!((frames[i + 30][1] - frames[i][0]).abs() < 1e-6);
        }
    }
}
