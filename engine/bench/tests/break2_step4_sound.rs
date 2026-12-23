//! The second attack on scratching: how it sounds. The first three tests fail, and each shows one thing that one hears.
//! The last one passes, and checks something that the other files don't.

use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track, Wheel};
use std::f64::consts::TAU;

const RATE: u32 = 48_000;
/// In CDJ mode, a point of the trackpad is this many seconds of music: 400 points are one turn of 1.8 seconds.
const POINT: f64 = 1.8 / 400.0;

fn at(ms: f64) -> u64 {
    (ms * f64::from(RATE) / 1000.0).round() as u64
}

fn load(sound: &[Frame]) -> Press {
    Press::Load(Loaded { track: Track::from_frames(RATE, sound), beats: Beats::default().into() })
}

fn play(script: &Script) -> Vec<Frame> {
    run(&mut Engine::new(RATE), script, &Blocks::Same(256)).sound
}

/// When a trackpad reports, in ms after the touch: every 8 to 17 ms, unevenly.
fn trackpad(ms: f64) -> impl Iterator<Item = f64> {
    let steps = [8.0, 11.0, 8.0, 17.0, 9.0, 8.0, 13.0, 8.0, 10.0].into_iter().cycle();
    let mut now = 0.0;
    steps
        .map(move |step| {
            now += step;
            now
        })
        .take_while(move |&now| now < ms)
}

/// The pitch of a 440 Hz note in each of its waves between two moments, in cents: the lowest and the highest.
fn pitch(sound: &[Frame], from: f64, to: f64) -> [f64; 2] {
    let mut before = None;
    let mut found = [f64::MAX, f64::MIN];
    for i in at(from) as usize..at(to) as usize {
        let [a, b] = [f64::from(sound[i][0]), f64::from(sound[i + 1][0])];
        if a < 0.0 && b >= 0.0 {
            let now = i as f64 + a / (a - b);
            if let Some(before) = before.replace(now) {
                let cents = 1200.0 * (f64::from(RATE) / (now - before) / 440.0).log2();
                found = [found[0].min(cents), found[1].max(cents)];
            }
        }
    }
    found
}

/// Serious. Rules 57 and 59: "the speed never has a corner", but it goes up to twice the normal one. A hand pushes the
/// record along at normal speed and lets go, as one does to let a track in on the beat. The deck's own speed is back after
/// 10 ms, and the path of the hand still goes on for `gap` and 20 ms more. Both add up, so the track jumps up by an octave
/// for about 25 ms on a trackpad and by 9 semitones on a wheel, and the next beat comes 22 or 6 ms too early for what one
/// heard. When both speeds are the same, nothing should happen.
#[test]
fn a_hand_that_goes_along_lets_go_without_a_jump_in_pitch() {
    let mut bad = vec![];
    for (name, wheel) in [("trackpad", Wheel::TRACKPAD), ("wheel", Wheel::JOG)] {
        let note = tracks::note(RATE, at(4000.0) as usize, 440.0, 0.5);
        let mut script = Script::new(at(2500.0)).on_wheel(wheel).press(0, load(&note)).press(0, Press::Play).hand(
            at(1000.0),
            1,
            0.0,
        );
        let times: Vec<f64> =
            if name == "trackpad" { trackpad(700.0).collect() } else { (1..700).map(f64::from).collect() };
        // Still for 200 ms, then at normal speed.
        let gone = |ms: f64| (ms - 200.0).max(0.0) / 1000.0;
        for ms in times {
            script = script.hand(at(1000.0 + ms), 1, gone(ms));
        }
        let [low, high] = pitch(&play(&script.release(at(1700.0), 1, gone(700.0))), 1600.0, 1900.0);
        if low < -50.0 || high > 50.0 {
            bad.push(format!("{name}: {low:.0} to {high:.0} cents"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Serious if the trackpad really gives whole points. Rules 56 and 57: a hand at a steady normal speed, once with exact
/// positions and once with rounded ones. One point is 4.5 ms of music, and a report brings one, two or three of them. So
/// the note warbles by several semitones. A sixteenth of a point would be enough.
#[test]
#[ignore = "open: only a fault if the trackpad gives whole points, and the window will show that"]
fn a_steady_hand_plays_a_steady_note_on_a_trackpad() {
    let mut bad = vec![];
    let note = tracks::note(RATE, at(4000.0) as usize, 440.0, 0.5);
    for part in [0.0, 1.0 / 16.0, 0.25, 1.0] {
        let step = part * POINT;
        let mut script =
            Script::new(at(2200.0)).on_wheel(Wheel::TRACKPAD).press(0, load(&note)).hand(at(100.0), 1, 0.0);
        for ms in trackpad(2000.0) {
            let gone = ms / 1000.0;
            script = script.hand(at(100.0 + ms), 1, if step > 0.0 { (gone / step).round() * step } else { gone });
        }
        let [low, high] = pitch(&play(&script), 300.0, 2000.0);
        if low < -50.0 || high > 50.0 {
            bad.push(format!("steps of {part} points: {low:.0} to {high:.0} cents"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The same cause. Rule 61: "a still hand is silent". A finger that rests just on the edge between two points trembles by
/// a third of a point, which is far below what one hears. Rounded, that is a jump to and fro of a whole point.
#[test]
#[ignore = "open: only a fault if the trackpad gives whole points, and the window will show that"]
fn a_finger_that_rests_on_the_edge_of_a_point_is_silent() {
    let track = tracks::low_notes(RATE, at(4000.0) as usize);
    let level = |rounded: bool| {
        let mut script = Script::new(at(2200.0)).on_wheel(Wheel::TRACKPAD).press(0, load(&track));
        script = script.hand(at(10.0), 1, 0.0);
        for ms in trackpad(2000.0) {
            // Goes to 1 second in 0.3 s and rests there.
            let tremble = 0.17 * (TAU * 7.0 * ms / 1000.0).sin();
            let points = (ms / 300.0).min(1.0) * 222.5 + tremble;
            script = script.hand(at(10.0 + ms), 1, POINT * if rounded { points.round() } else { points });
        }
        let heard = &play(&script)[at(500.0) as usize..at(2000.0) as usize];
        let sum: f64 = heard.iter().map(|frame| f64::from(frame[0]).powi(2)).sum();
        10.0 * (sum / heard.len() as f64).max(1e-24).log10()
    };
    let (exact, rounded) = (level(false), level(true));
    assert!(exact < -50.0 && rounded < -50.0, "exact {exact:.0} dB, whole points {rounded:.0} dB");
}

/// Passes. Rules 59 and 61: the hand holds the track 3 to 20 ms before a kick and lets go. The speed and the volume rise
/// over 10 ms, and the kick is as loud as in the file all the same, also its sharp beginning.
#[test]
fn a_kick_just_after_letting_go_is_whole() {
    let kick = |t: f64| {
        let body = 0.68 * (-t / 0.09).exp() * (TAU * (50.0 * t + 2.86 * (1.0 - (-t / 0.022).exp()))).sin();
        let click = 0.25 * (-t / 0.0025).exp() * (TAU * 2200.0 * t).sin();
        if t < 0.0 { 0.0 } else { 0.9 * (body + click) * (t / 0.0005).min(1.0) }
    };
    let second = f64::from(RATE);
    let track: Vec<Frame> = (0..RATE * 2).map(|i| [kick(f64::from(i) / second - 1.0) as f32; 2]).collect();
    // The loudest value of the whole kick, and of its sharp beginning, which is what changes from one frame to the next.
    let measure = |sound: &[Frame]| {
        let body = sound.iter().map(|frame| f64::from(frame[0]).abs()).fold(0.0, f64::max);
        let sharp = sound.windows(2).map(|w| f64::from(w[1][0] - w[0][0]).abs()).fold(0.0, f64::max);
        [body, sharp]
    };
    let wanted = measure(&track);
    for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
        for before in [3.0, 5.0, 10.0, 20.0] {
            let gone = 1.0 - before / 1000.0;
            let mut script = Script::new(at(1500.0)).on_wheel(wheel).press(0, load(&track)).hand(at(10.0), 1, 0.0);
            for ms in 1..=500 {
                script = script.hand(at(10.0 + f64::from(ms)), 1, gone * f64::from(ms) / 500.0);
            }
            script = script.press(at(600.0), Press::Play).release(at(800.0), 1, gone);
            let heard = measure(&play(&script)[at(800.0) as usize..]);
            for (heard, wanted) in heard.into_iter().zip(wanted) {
                let db = 20.0 * (heard / wanted).log10();
                assert!(db.abs() < 1.0, "{wheel:?}, {before} ms before the kick: {heard:.3} and not {wanted:.3}");
            }
        }
    }
}
