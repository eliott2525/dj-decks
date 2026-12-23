//! An attack on step 5: loop sizes, beat jump and nudge (rules 71 to 86 of `engine/SPEC.md`). Each test here failed on the
//! engine that it was written for. The sounds are the low notes of the rows "Clicks" and "Nudge, clicks": what appears above
//! 3 kHz was made by the deck.

mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Frame, Press, START_MS, Stamped, Track, Wheel, frames_in};
use jump_reference::tools::*;

/// Low notes with a beat every half second, played with key lock on or off.
fn notes(rate: u32, lock: bool, tempo: f64, frames: u64) -> Script {
    let len = rate as usize * 5;
    Script::new(frames)
        .press(0, load(rate, &soft_low_notes(rate, len, 0), &steady(f64::from(rate) * 0.5, len)))
        .press(0, Press::KeyLock(lock))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
}

/// Seconds as output frames.
fn at(rate: u32, seconds: f64) -> u64 {
    (seconds * f64::from(rate)).round() as u64
}

/// Turns the edge there and back from 0.5 to 1.5 s: `wide` seconds of music each way, `often` times a second.
fn turning(mut script: Script, rate: u32, wide: f64, often: f64) -> Script {
    for k in 0..1000 {
        let t = f64::from(k) / 1000.0;
        let gone = wide * (1.0 - (std::f64::consts::TAU * often * t).cos()) / 2.0;
        script = script.nudge(at(rate, 0.5 + t), gone);
    }
    script.on_wheel(Wheel::JOG)
}

/// The loudest click of a script, in dB, and its time in milliseconds after `from`.
fn loudest(rate: u32, script: &Script, from: u64) -> (f64, f64) {
    let click = measure::click(&run(&mut *with_key_lock(rate), script, &Blocks::Same(256)).sound, rate);
    (click.db, (click.frame as f64 - from as f64) * 1000.0 / f64::from(rate))
}

/// Rules 72 and 94, and the row "Clicks": a beat jump, and an automatic loop at the same output frame. With key lock, at any
/// tempo but 0%, there must be no click. One frame later there is none, and that is checked first.
#[test]
fn a_jump_and_a_loop_at_one_frame_make_no_click_with_key_lock() {
    let mut found = Vec::new();
    for rate in [44_100, 48_000, 96_000] {
        for tempo in [0.02, 0.06, -0.06, 0.16] {
            for apart in [1, 0] {
                let jump = at(rate, 1.1);
                let script = notes(rate, true, tempo, at(rate, 1.4))
                    .press(jump, Press::Jump(1.0))
                    .press(jump + apart, Press::LoopBeats(4.0));
                let (db, late) = loudest(rate, &script, jump);
                let what = format!("{rate} Hz, tempo {tempo}, {apart} frames apart: {db:.1} dB, {late:.1} ms later");
                assert!(apart == 0 || db < -80.0, "the control clicks too: {what}");
                if db >= -80.0 {
                    found.push(what);
                }
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

/// The same with two presses that are 2 ms apart, and both reach the deck too late: then they count at one frame, the first
/// one of the next block.
#[test]
fn a_late_jump_and_a_late_loop_make_no_click_with_key_lock() {
    let script = notes(R, true, 0.06, 0);
    let mut deck = with_key_lock(R);
    for press in script.presses {
        assert!(deck.press(press).is_ok());
    }
    let mut sound: Vec<Frame> = vec![[0.0; 2]; 256 * 260];
    for (i, block) in sound.as_chunks_mut::<256>().0.iter_mut().enumerate() {
        let now = i as u64 * 256;
        if i == 200 {
            for (early, press) in [(110, Press::Jump(1.0)), (14, Press::LoopBeats(4.0))] {
                assert!(deck.press(Stamped { press, at: now - early, heard: now - early }).is_ok());
            }
        }
        deck.render(block);
    }
    let click = measure::click(&sound, R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}, and the presses count at 51200", click.db, click.frame);
}

/// Rule 82 and the row "Nudge, clicks": with key lock on a card of 96 kHz, a hard turn of the edge while a new grain machine
/// gets ready. The same turn without a press stays below the limit of -65 dB for the start, or nearly at the -70 dB for the
/// rest, and that is checked first.
#[test]
fn a_hard_nudge_while_key_lock_gets_ready_makes_no_click() {
    let (rate, end) = (96_000, 1.7);
    let turn = |script| turning(script, rate, 0.04, 5.0);
    let (db, _) = loudest(rate, &turn(notes(rate, true, 0.0, at(rate, end))), 0);
    assert!(db < -65.0, "the turn alone clicks at {db:.1} dB");
    let mut found = Vec::new();
    for (name, before, press) in [
        ("a jump", None, Press::Jump(1.0)),
        ("key lock on", Some(Press::KeyLock(false)), Press::KeyLock(true)),
        ("halve", Some(Press::LoopBeats(1.0)), Press::LoopHalve),
        ("a start", Some(Press::Play), Press::Play),
    ] {
        for i in 0..20 {
            let pressed = at(rate, 1.0 + 0.0131 * f64::from(i));
            let mut script = turn(notes(rate, true, 0.0, at(rate, end)));
            if let Some(before) = &before {
                script = script.press(at(rate, 0.6), before.clone());
            }
            let (db, late) = loudest(rate, &script.press(pressed, press.clone()), pressed);
            // The mildest limit of the row, so that nobody can argue about which one counts.
            if db >= -65.0 {
                found.push(format!("{name} at output frame {pressed}: {db:.1} dB, {late:.1} ms later"));
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

/// Rule 85 and the row "Nudge, clicks": a start while the edge turns stays below -60 dB with the turns that
/// `nudge_clicks.rs` calls usual (0.03 s twice a second), and below -45 dB with the hardest ones (0.04 s, 5 times a second).
#[test]
fn a_start_during_a_nudge_stays_below_its_limit() {
    let mut found = Vec::new();
    for (wide, often, limit) in [(0.03, 2.0, -60.0), (0.04, 5.0, -45.0)] {
        let mut worst = (-200.0, 0.0, 0);
        for i in 0..40 {
            let start = at(R, 0.8 + 0.0131 * f64::from(i));
            let script = turning(notes(R, false, 0.0, at(R, 1.5)), R, wide, often);
            let (db, late) = loudest(R, &script.press(at(R, 0.7), Press::Play).press(start, Press::Play), start);
            if db > worst.0 {
                worst = (db, late, start);
            }
        }
        let (db, late, start) = worst;
        if db >= limit {
            found
                .push(format!("{wide} s, {often} times a second: {db:.1} dB, {late:.1} ms after the start at {start}"));
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

/// The row "Beat" with key lock, 1 ms, and rule 82: a loop of 1/8 that ends 1/8 before a kick, and Exit. The natural sound is on
/// its line where the loop ends, which is no beat here, and the kick comes before the stretched sound takes over. Without key
/// lock the kick is in time, and that is checked too.
#[test]
fn the_kick_after_an_exit_from_a_small_loop_is_in_time_with_key_lock() {
    let gap = 0.484 * f64::from(R);
    let beats: Vec<f64> = (0..20).map(|i| 2_400.0 + gap * f64::from(i)).collect();
    let track = Track::from_frames(R, &tracks::kicks(R, 470_000, &beats));
    let mut found = Vec::new();
    for lock in [false, true] {
        for tempo in [0.03, 0.06, -0.06, 0.16] {
            let when = |place: f64| frames_in(START_MS, R) as f64 + place / (1.0 + tempo);
            // The loop goes from 1/4 to 1/8 before beat 8. Exit comes in the middle of its fourth lap.
            let on = when(beats[8] - 0.24 * gap) as u64;
            let laps = 3.0 * gap / 8.0;
            let exit = when(beats[8] - 0.19 * gap + laps) as u64;
            let script = Script::new(exit + 60_000)
                .press(0, load_track(track.clone(), Beats::new(beats.iter().copied())))
                .press(0, Press::KeyLock(lock))
                .press(0, Press::Tempo(tempo))
                .press(0, Press::Quantize(true))
                .press(0, Press::Play)
                .press(on, Press::LoopBeats(0.125))
                .press(exit, Press::LoopExit);
            let sound = run(&mut *with_key_lock(R), &script, &Blocks::Same(256)).sound;
            // The first number above a tenth of full volume, after where the kick should begin. The next kick is the measure.
            let attack = |beat: f64| {
                let wanted = when(beat + laps);
                let from = wanted as usize - 960;
                let first = sound[from..].iter().position(|frame| frame[0].abs() > 0.1);
                first.map_or(f64::INFINITY, |first| (from + first) as f64 - wanted)
            };
            let late = (attack(beats[8]) - attack(beats[9])) / 48.0;
            if late.abs() >= if lock { 1.0 } else { 0.1 } {
                found.push(format!("key lock {lock}, tempo {tempo}: the kick is {late:.2} ms late"));
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
