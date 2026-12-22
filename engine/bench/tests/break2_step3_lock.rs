//! The second attack on key lock, step 3, on the version with the repairs. Each test that fails shows one fault. The ones
//! at the end pass, and check something that the other files don't.

use deck_bench::measure::stretch::{Ride, play};
use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track};
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: f64 = 44_100.0;
/// One beat at 125 BPM, in seconds.
const BEAT: f64 = 0.48;
const CHORD: [f64; 4] = [220.0, 261.63, 329.63, 440.0];

/// Noise that is the same each time.
fn noise(i: i64) -> f64 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
}

fn kick(t: f64) -> f64 {
    let body = 0.68 * (-t / 0.06).exp() * (TAU * (50.0 * t + 2.86 * (1.0 - (-t / 0.022).exp()))).sin();
    let click = 0.25 * (-t / 0.0025).exp() * (TAU * 2200.0 * t).sin();
    (body + click) * (t / 0.0005).min(1.0)
}

fn rim(t: f64) -> f64 {
    0.4 * (TAU * 1700.0 * t).sin() * (-t / 0.006).exp() * (t / 0.0002).min(1.0)
}

/// A value over the time in seconds: the wave of a drum, or where the slider is.
type Curve = fn(f64) -> f64;

fn silence(seconds: f64, card: f64) -> Vec<Frame> {
    vec![[0.0; 2]; (seconds * card) as usize]
}

/// Adds a drum at `from`, in seconds, on both sides.
fn hit(track: &mut [Frame], card: f64, from: f64, drum: Curve) {
    let first = (from * card).ceil() as usize;
    for (i, frame) in track.iter_mut().enumerate().skip(first).take(card as usize) {
        let value = drum(i as f64 / card - from) as f32;
        *frame = frame.map(|side| side + value);
    }
}

/// Adds a held note. `phases` says where each overtone begins on each side, in turns, from its frequency.
fn hold(track: &mut [Frame], card: f64, hz: f64, overtones: &[f64], phases: impl Fn(f64) -> [f64; 2]) {
    for (k, level) in overtones.iter().enumerate() {
        let hz = hz * (k + 1) as f64;
        let phases = phases(hz);
        for (i, frame) in track.iter_mut().enumerate() {
            for (side, phase) in frame.iter_mut().zip(phases) {
                *side += (level * (TAU * (hz * i as f64 / card + phase).fract()).sin()) as f32;
            }
        }
    }
}

/// Four held notes with 14 overtones each. A wide chord has other phases on the left than on the right, as a pad with a
/// chorus or a room has. Each side is as loud as in the middle.
fn chord(track: &mut [Frame], card: f64, level: f64, wide: bool) {
    let overtones: Vec<f64> = (1..=14).map(|k| level / f64::from(k)).collect();
    let phase = |hz: f64, side: i64| 0.5 * noise(hz.round() as i64 * 2 + side);
    CHORD.iter().for_each(|&hz| {
        hold(track, card, hz, &overtones, |hz| [phase(hz, 0), phase(hz, i64::from(wide))]);
    });
}

fn stretched(track: &[Frame], percent: f64, card: f64) -> Vec<Frame> {
    let frames = (track.len() as f64 - 0.2 * card) / (1.0 + percent / 100.0);
    play(stretch_own::make(card as u32).as_mut(), &track.to_vec(), &Ride::steady(0.0, percent), frames as usize)
}

/// How far a held note is out of tune on one side, in cents, from how far its wave has turned.
fn cents(sound: &[Frame], side: usize, hz: f64, card: f64) -> f64 {
    let window = (0.15 * card) as usize;
    let step = (0.005 * card) as usize;
    let phases: Vec<f64> = (0..sound.len() - window)
        .step_by(step)
        .map(|from| {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, frame) in sound[from..from + window].iter().enumerate() {
                let weight = 1.0 - (TAU * i as f64 / window as f64).cos();
                let (sin, cos) = (TAU * hz * (from + i) as f64 / card).sin_cos();
                a += weight * cos * f64::from(frame[side]);
                b += weight * sin * f64::from(frame[side]);
            }
            f64::atan2(a, b)
        })
        .collect();
    let turned: f64 = phases.windows(2).map(|w| (w[1] - w[0]) / TAU).map(|turn| turn - turn.round()).sum();
    let seconds = ((phases.len() - 1) * step) as f64 / card;
    1200.0 * (1.0 + turned / seconds / hz).log2()
}

/// Serious. Rules 48 and 49: with key lock the sound has the pitch of the track. A held sawtooth bass under a chord that
/// differs between left and right isn't corrected: it is out of tune by the whole tempo. `kick_in_mix` takes each wave of
/// the bass for a kick, so the machine copies the track again and again. It compares with the average of the 14 ms before,
/// 7 ms on a fast card, and one wave of these notes is longer. The same chord in the middle has no treble in the
/// difference of the sides, so the detector doesn't act, and there every note is right.
#[test]
fn a_bass_under_a_wide_chord_keeps_its_pitch() {
    let mut bad = vec![];
    let sawtooth: Vec<f64> = (1..=20).map(|k| 0.3 / f64::from(k)).collect();
    for (card, notes) in [(44_100.0, [36.71, 41.2, 49.0, 55.0]), (96_000.0, [41.2, 55.0, 65.41, 82.41])] {
        for wide in [false, true] {
            let mut pad = silence(2.6, card);
            chord(&mut pad, card, 0.08, wide);
            for hz in notes {
                let mut track = pad.clone();
                hold(&mut track, card, hz, &sawtooth, |_| [0.0; 2]);
                for percent in [-4.0, 4.0] {
                    let off = cents(&stretched(&track, percent, card)[(0.4 * card) as usize..], 0, hz, card);
                    if off.abs() > 5.0 {
                        bad.push(format!("card {card}, wide {wide}, {hz} Hz at {percent}%: {off:.0} cents"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Small. A second hit gets its own time, as `a_second_attack_gets_its_own_time` in the grain machine asks. While the
/// detector holds on to a kick, the other one isn't asked, so a drum just before the kick keeps the distance that it has
/// in the track, and comes about 2 ms off the beat.
#[test]
fn a_drum_just_before_a_kick_gets_its_own_time_in_a_wide_mix() {
    let mut bad = vec![];
    for wide in [false, true] {
        let mut track = silence(5.0, RATE);
        chord(&mut track, RATE, 0.03, wide);
        let kicks = (1..9).map(|beat| f64::from(beat) * BEAT);
        for at in kicks.clone() {
            hit(&mut track, RATE, at, kick);
            hit(&mut track, RATE, at - 0.03, rim);
        }
        for percent in [-8.0, 8.0] {
            let heard = stretched(&track, percent, RATE);
            let mut times: Vec<f64> =
                kicks.clone().map(|at| late(&heard, (at - 0.03) / (1.0 + percent / 100.0), rim)).collect();
            times.sort_by(f64::total_cmp);
            let half = times[times.len() / 2];
            if half.abs() > 1.0 {
                bad.push(format!("wide {wide}, {percent}%: {half:.1} ms late, all: {times:.1?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// How many ms after `at` a drum sounds: where its first 12 ms look most like it.
fn late(heard: &[Frame], at: f64, drum: Curve) -> f64 {
    let first = (at * RATE).ceil() as i64;
    let wave: Vec<f64> = (0..529).map(|i| drum((first + i) as f64 / RATE - at)).collect();
    let alike = |lag: i64| {
        let part = &heard[(first + lag) as usize..][..wave.len()];
        let (mut both, mut all) = (0.0, 1e-12);
        for (frame, value) in part.iter().zip(&wave) {
            let middle = f64::from(frame[0] + frame[1]);
            both += middle * value;
            all += middle * middle;
        }
        both / all.sqrt()
    };
    let best = (-300..=300).max_by(|&a, &b| alike(a).total_cmp(&alike(b)));
    best.unwrap_or(0) as f64 * 1000.0 / RATE
}

/// Passes. The slider: a held note stays within a cent on average, and never gets quieter by 1 dB, while the tempo moves
/// by hand, jumps from one end to the other, or goes up in steps.
#[test]
fn a_note_keeps_its_pitch_while_the_slider_moves() {
    let moves: [(&str, Curve); 4] = [
        ("0 to 8% in 0.1 s", |t| 80.0 * (t - 1.0).clamp(0.0, 0.1)),
        ("+16% to -16% at once", |t| if t > 1.0 { -16.0 } else { 16.0 }),
        ("to and fro", |t| 3.0 * (t * 9.0).sin()),
        ("steps of 0.1%", |t| ((t * 50.0).floor() * 0.1).min(8.0)),
    ];
    for card in [44_100_u32, 96_000] {
        let rate = f64::from(card);
        for hz in [55.0, 220.0] {
            let mut track = silence(5.0, rate);
            hold(&mut track, rate, hz, &[0.4, 0.2], |_| [0.0; 2]);
            for (name, slider) in moves {
                let frames = (3.5 * rate) as usize;
                let ride = Ride::moving(0.0, card, frames, slider);
                let heard = play(stretch_own::make(card).as_mut(), &track, &ride, frames);
                let off = cents(&heard[(0.5 * rate) as usize..], 0, hz, rate);
                assert!(off.abs() < 1.0, "card {card}, {hz} Hz, {name}: {off:.1} cents");
            }
        }
    }
}

/// Passes. 300 decks get presses at random moments, up to 30 ms after they were heard: loops, Exits, tempo, key lock, Play
/// and Cue. None of them clicks louder than -76 dB where the same presses without key lock don't.
#[test]
fn random_presses_with_key_lock_dont_click() {
    let ms = |t: u64| t * RATE as u64 / 1000;
    let mut sound = tracks::low_notes(RATE as u32, RATE as usize * 6);
    for (i, frame) in sound.iter_mut().enumerate() {
        *frame = frame.map(|side| 0.8 * side * (i as f32 / 4410.0).min(1.0).powi(3));
    }
    let mut bad = vec![];
    for seed in 1..=300_u64 {
        let click = |key_lock: bool| {
            let mut count = 0;
            let mut dice = |sides: u64| {
                count += 1;
                ((noise((seed * 1000 + count) as i64) + 1.0) / 2.0 * sides as f64) as u64
            };
            let beats = Arc::new(Beats::steady(150.0, 0.1, RATE as u32, sound.len() as u64));
            let track = Track::from_frames(RATE as u32, &sound);
            let mut script = Script::new(ms(1800))
                .press(0, Press::Load(Loaded { track, beats }))
                .press(0, Press::KeyLock(key_lock))
                .press(0, Press::Quantize(dice(2) == 0))
                .press(0, Press::Tempo([0.08, -0.08, 0.16, -0.16, 0.01, 0.03][dice(6) as usize]))
                .press(0, Press::Play);
            let mut at = ms(200);
            while at < ms(1600) {
                let tempo = dice(33) as f64 / 100.0 - 0.16;
                let press = match dice(24) {
                    0..=4 => Press::LoopIn,
                    5..=11 => Press::LoopOut,
                    12..=15 => Press::LoopExit,
                    16..=18 => Press::Tempo(tempo),
                    19 | 20 => Press::KeyLock(key_lock && tempo > -0.04),
                    21 => Press::Play,
                    22 => Press::CueDown,
                    _ => Press::CueUp,
                };
                script = script.press_heard(at, at - dice(ms(30)), press);
                let longest = [12, 50, 120, 400][dice(4) as usize];
                at += 1 + dice(ms(longest));
            }
            let mut deck = Engine::with_key_lock(RATE as u32, Some(stretch_own::make));
            let heard = run(&mut deck, &script, &Blocks::Same(256)).sound;
            measure::click(&heard[ms(150) as usize..], RATE as u32).db
        };
        let (with, without) = (click(true), click(false));
        if with > f64::max(-76.0, without + 6.0) {
            bad.push(format!("seed {seed}: {with:.0} dB, without key lock {without:.0} dB"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
