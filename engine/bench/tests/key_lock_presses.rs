//! Loop presses all around a jump, with the key lock of the app (rules 29, 31 and 51). No press may click, at any tempo.

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track};
use std::sync::Arc;

const RATE: u32 = 44_100;
const TEMPOS: [f64; 6] = [-0.16, -0.04, 0.0, 0.04, 0.08, 0.16];
/// The loop, in seconds. Low notes sound at both places, so a lap at a wrong moment clicks.
const START: f64 = 0.33;
const END: f64 = 0.71;

fn ms(t: f64) -> u64 {
    (t * f64::from(RATE) / 1000.0).round() as u64
}

/// Low notes that come in slowly, so only the engine can click.
fn low() -> Vec<Frame> {
    let mut sound = tracks::low_notes(RATE, RATE as usize * 2);
    for (i, frame) in sound.iter_mut().enumerate() {
        *frame = frame.map(|side| 0.8 * side * (i as f32 / 4410.0).min(1.0).powi(3));
    }
    sound
}

/// Plays with `presses(at)`, for each `at` from 80 ms before the jump to 20 ms after it. A press has a moment and the one
/// that was heard then, both in output frames. Gives the loudest click of all.
fn sweep(presses: impl Fn(u64) -> Vec<(u64, u64, Press)> + Sync) {
    let track = Track::from_frames(RATE, &low());
    let (track, presses) = (&track, &presses);
    std::thread::scope(|threads| {
        for tempo in TEMPOS {
            threads.spawn(move || {
                let when = |place: f64| 2.0 + place * 1000.0 / (1.0 + tempo);
                let beats = Arc::new(Beats::new([START, END].map(|place| place * f64::from(RATE))));
                let mut worst = (f64::NEG_INFINITY, String::new());
                for step in 0..=40 {
                    let after = f64::from(step) * 2.5 - 80.0;
                    let at = ms(when(END) + after);
                    let mut script = Script::new(ms(when(END) + 190.0))
                        .press(0, Press::Load(Loaded { track: track.clone(), beats: beats.clone() }))
                        .press(0, Press::KeyLock(true))
                        .press(0, Press::Quantize(true))
                        // At 0% the deck would read the file itself, so the slider moves away and comes back.
                        .press(0, Press::Tempo(if tempo == 0.0 { 0.01 } else { tempo }))
                        .press(0, Press::Play)
                        .press(ms(20.0), Press::Tempo(tempo))
                        .press(ms(when(START)), Press::LoopIn);
                    for (at, heard, press) in presses(at) {
                        script = script.press_heard(at, heard, press);
                    }
                    let mut deck = Engine::with_key_lock(RATE, Some(stretch_own::make));
                    let sound = run(&mut deck, &script, &Blocks::Same(256)).sound;
                    let from = ms(150.0) as usize;
                    let click = measure::click(&sound[from..], RATE);
                    if click.db > worst.0 {
                        let moment = (from + click.frame) as f64 * 1000.0 / f64::from(RATE) - when(END);
                        worst = (click.db, format!("pressed at {after} ms, a click at {moment:.1} ms from the jump"));
                    }
                }
                println!("tempo {tempo}: {:.0} dB, {}", worst.0, worst.1);
                assert!(worst.0 < -80.0, "tempo {tempo}: {:.0} dB, {}", worst.0, worst.1);
            });
        }
    });
}

/// Loop out so early that the machine has the loop in its grains.
fn loop_out_early() -> (u64, u64, Press) {
    (ms(500.0), ms(500.0), Press::LoopOut)
}

#[test]
fn loop_out() {
    sweep(|at| vec![(at, at, Press::LoopOut)]);
}

#[test]
fn exit() {
    sweep(|at| vec![loop_out_early(), (at, at, Press::LoopExit)]);
}

/// What the owner heard at the press is a little older than what the engine makes then.
#[test]
fn exit_heard_a_little_before() {
    sweep(|at| vec![loop_out_early(), (at, at - ms(12.0), Press::LoopExit)]);
}

#[test]
fn exit_soon_after_loop_out() {
    for gap in [3.0, 14.0, 30.0] {
        sweep(|at| vec![(at, at, Press::LoopOut), (at + ms(gap), at + ms(gap), Press::LoopExit)]);
    }
}

#[test]
fn exit_soon_after_loop_out_heard_before_it() {
    for gap in [3.0, 14.0, 30.0] {
        sweep(|at| vec![(at, at, Press::LoopOut), (at + ms(gap), at - ms(1.0), Press::LoopExit)]);
    }
}

/// An Exit, then the same loop again: Loop in is heard at its start, and Loop out near its end.
#[test]
fn loop_out_soon_after_exit() {
    for gap in [3.0, 14.0, 30.0] {
        sweep(|at| {
            let again = at + ms(gap);
            vec![
                loop_out_early(),
                (at, at, Press::LoopExit),
                (at, ms(400.0), Press::LoopIn),
                (again, again, Press::LoopOut),
            ]
        });
    }
}
