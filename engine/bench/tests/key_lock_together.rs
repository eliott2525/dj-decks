//! Key lock when several things come close together: presses at one output frame, and moves of the speed while a grain machine
//! gets ready (rules 51, 72, 82 and 85 of `engine/SPEC.md`). The sounds are the low notes of the row "Clicks".

mod jump_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Script, run};
use deck_core::Press;
use jump_reference::tools::*;

/// Seconds as output frames.
fn at(rate: u32, seconds: f64) -> u64 {
    (seconds * f64::from(rate)).round() as u64
}

/// Low notes with a beat every half second, with key lock.
fn notes(rate: u32, tempo: f64, seconds: f64) -> Script {
    let len = rate as usize * 5;
    Script::new(at(rate, seconds))
        .press(0, load(rate, &soft_low_notes(rate, len, 0), &steady(f64::from(rate) * 0.5, len)))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Play)
}

/// The loudest click of a script, in dB.
fn loudest(rate: u32, script: &Script) -> f64 {
    measure::click(&run(&mut *with_key_lock(rate), script, &Blocks::Same(256)).sound, rate).db
}

/// In slip, an Exit takes the deck back to the ghost. An automatic loop at the same output frame must not hide that jump from
/// the machine that plays: it is still in the old loop.
#[test]
fn an_exit_in_slip_and_a_new_loop_at_one_frame_make_no_click() {
    let mut found = Vec::new();
    for rate in [44_100, 48_000, 96_000] {
        for tempo in [0.06, -0.06] {
            for i in 0..6 {
                let exit = at(rate, 1.0 + 0.041 * f64::from(i));
                let script = notes(rate, tempo, 1.5)
                    .press(at(rate, 0.3), Press::Slip(true))
                    .press(at(rate, 0.45), Press::LoopBeats(0.25))
                    .press(exit, Press::LoopExit)
                    .press(exit, Press::LoopBeats(1.0));
                let db = loudest(rate, &script);
                if db >= -80.0 {
                    found.push(format!("{rate} Hz, tempo {tempo}, at output frame {exit}: {db:.1} dB"));
                }
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
