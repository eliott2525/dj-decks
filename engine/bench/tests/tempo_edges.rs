//! The difficult moments of tempo and key lock, from the edge cases of `engine/SPEC.md`. Each script is played on the real
//! deck and on the reference deck, and everything is compared: every output frame and the status after it.
//!
//! The sound of a deck with [`Machine::Small`] is compared too, as closely as its grains allow. [`Machine::Smooth`] is for
//! clicks, because it adds none of its own.

mod reference;

use deck_bench::run::{Blocks, Script, run, run_with};
use deck_bench::{measure, tracks};
use deck_core::{Beats, CHUNK, Frame, Press};
use reference::machines::Machine;
use reference::tools::*;

/// Plays each script on the deck without key lock, then with it, and listens for clicks.
#[track_caller]
fn all(scripts: impl IntoIterator<Item = Script>) {
    let scripts: Vec<Script> = scripts.into_iter().collect();
    let judged: f64 = std::thread::scope(|scope| {
        let parts = scripts.chunks(scripts.len().div_ceil(4));
        let threads: Vec<_> = parts.map(|some| scope.spawn(move || some.iter().map(one).sum::<f64>())).collect();
        threads.into_iter().map(|thread| thread.join().expect("a script fails, see above")).sum()
    });
    // A script can hang on the last digit of a fraction, but most of them must have one answer.
    let judged = judged / scripts.len() as f64;
    assert!(judged > 0.9, "only {judged:.2} of the scripts could be judged");
}

/// Returns how much of the script could be judged.
fn one(script: &Script) -> f64 {
    let (sound, judged) = agrees(engine, None, R, script);
    no_click(script, &sound);
    let mut locked = script.clone().press(0, Press::KeyLock(true));
    locked.presses.rotate_right(1);
    agrees(|rate| engine_with(rate, Machine::Small), Some(Machine::Small), R, &locked);
    let sound = run(&mut *engine_with(R, Machine::Smooth), &locked, &Blocks::Same(256)).sound;
    no_click(&locked, &sound);
    judged
}

#[track_caller]
fn no_click(script: &Script, sound: &[Frame]) {
    let click = measure::click(sound, R);
    let presses: Vec<_> = script.presses[2..].iter().map(|press| (press.at, &press.press)).collect();
    assert!(click.db < -80.0, "{click:?}: {presses:?}");
}

fn track() -> Press {
    load(R, &soft_low_notes(R, 24_000, 0))
}

fn playing(frames: u64, tempo: f64) -> Script {
    Script::new(frames).press(0, track()).press(0, Press::Tempo(tempo)).press(0, Press::Play)
}

/// A loop of 6000 track frames that plays at `tempo`, and the output frame of its first jump.
fn looping(tempo: f64) -> (Script, u64) {
    let speed = 1.0 + tempo;
    // Marked at 3520 and closed 6000 track frames later.
    // A little more, so that no lap begins exactly on an output frame.
    let after = (6000.0 / speed) as u64 + 2;
    let script = playing(4000 + 3 * after, tempo).press(3520, Press::LoopIn).press(3520 + after, Press::LoopOut);
    (script, 3520 + 2 * after)
}

#[test]
fn a_move_at_each_frame_of_a_start() {
    let scripts = (0..90).map(|k| {
        let to = if k % 2 == 0 { 0.16 } else { -0.16 };
        playing(8000, -to / 2.0).press(3000, Press::Play).press(3500, Press::Play).press(3500 + k, Press::Tempo(to))
    });
    all(scripts);
}

#[test]
fn a_move_all_along_a_fall() {
    let scripts = (0..=31).map(|k| {
        let script = playing(5000, 0.05).press(3000, Press::Play).press(3000 + 14 * k + k % 2, Press::Tempo(-0.16));
        script.press(3100 + 11 * k, Press::Play)
    });
    all(scripts);
}

#[test]
fn a_move_all_along_a_blend() {
    // From end to end, before the blend, in it and after it.
    let scripts = (0..41).map(|k| {
        let tempo = if k % 2 == 0 { 0.16 } else { -0.16 };
        let (script, jump) = looping(tempo);
        script.press(jump - 560 + 17 * k, Press::Tempo(-tempo))
    });
    all(scripts);
}

#[test]
fn key_lock_all_along_a_blend_and_during_a_loop() {
    let scripts = (0..36).map(|k| {
        let (script, jump) = looping([0.08, -0.16, 0.0][k as usize % 3]);
        let at = jump - 1400 + 50 * k;
        script
            .press(at, Press::KeyLock(true))
            .press(at + 500, Press::KeyLock(false))
            .press(at + 900, Press::KeyLock(true))
    });
    all(scripts);
}

#[test]
fn the_whole_slider_at_the_jump_of_a_loop_with_other_presses() {
    let mut scripts = Vec::new();
    for tempo in [0.16, -0.16] {
        for near in [-442, -441, -110, 0, 1] {
            let (script, jump) = looping(tempo);
            let at = jump.saturating_add_signed(near);
            let script = script.press(at, Press::Tempo(-tempo));
            // Pause and Play, Cue, and Exit at the same moment and a little later.
            scripts.push(script.clone().press(at, Press::Play).press(at + 60, Press::Play));
            scripts.push(script.clone().press(at + 30, Press::Play).press(at + 500, Press::Play));
            scripts.push(script.clone().press(at + 10, Press::CueDown).press(at + 700, Press::Play));
            scripts.push(script.clone().press(at, Press::LoopExit));
            scripts.push(script.press_heard(at + 400, at - 300, Press::LoopExit));
        }
    }
    all(scripts);
}

#[test]
fn an_exit_exactly_at_the_jump() {
    let mut scripts = Vec::new();
    for tempo in [0.16, -0.16, 0.03] {
        let (script, jump) = looping(tempo);
        for near in 0..5 {
            // Heard just before the jump and just after it.
            scripts.push(script.clone().press(jump - 2 + near, Press::LoopExit));
            scripts.push(script.clone().press_heard(jump + 600, jump - 2 + near, Press::LoopExit));
            scripts.push(script.clone().press(jump - 443 + near, Press::LoopExit));
        }
    }
    all(scripts);
}

#[test]
fn the_whole_slider_at_the_end_of_the_track() {
    let mut scripts = Vec::new();
    for tempo in [0.16, -0.16] {
        // The end of 24,000 frames, without the move.
        let end = 88 + (24_000.0 / (1.0 + tempo)) as u64;
        for before in [0, 1, 2, 40, 440, 441, 500, 2000] {
            let script = playing(end + 3000, tempo).press(end - before, Press::Tempo(-tempo));
            scripts.push(script.clone());
            scripts.push(script.press_heard(end + 900, end - before - 5, Press::Play));
        }
    }
    all(scripts);
}

#[test]
fn presses_heard_before_the_last_move() {
    let mut scripts = Vec::new();
    for heard in [4900, 5003, 5100, 5420, 5460, 5800, 6000] {
        for tempo in [0.16, -0.16] {
            let script = playing(16_000, 0.02).press(5000, Press::Tempo(tempo)).press(5400, Press::Tempo(-tempo));
            scripts.push(script.clone().press_heard(6000, heard, Press::Play).press(6500, Press::Play));
            scripts.push(script.clone().press_heard(6000, heard, Press::CueDown).press(6500, Press::Play));
            scripts.push(script.clone().press(3000, Press::LoopIn).press_heard(6000, heard, Press::LoopOut));
            scripts.push(script.press_heard(6000, heard, Press::LoopIn).press_heard(
                8100,
                heard + 1500,
                Press::LoopOut,
            ));
        }
    }
    for script in &mut scripts {
        script.presses.sort_by_key(|press| press.at);
    }
    all(scripts);
}

#[test]
fn moves_all_the_time() {
    let mut scripts = Vec::new();
    for gap in [1, 17, 120, 441, 700] {
        let (mut script, _) = looping(0.0);
        for i in 0..(12_000 / gap).min(200) {
            script = script.press(9600 + gap * i, Press::Tempo((i * 1009 % 321) as f64 / 1000.0 - 0.16));
        }
        scripts.push(script);
    }
    all(scripts);
}

#[test]
fn key_lock_50_times_in_a_second() {
    let mut scripts = Vec::new();
    for tempo in [0.0, 0.08, -0.16] {
        let (mut script, _) = looping(tempo);
        for i in 0..25 {
            script = script.press(9600 + 441 * i, Press::KeyLock(i % 2 == 0));
        }
        scripts.push(script);
    }
    all(scripts);
}

#[test]
fn key_lock_switched_during_a_kick_never_makes_it_louder() {
    // Both sounds of a blend are the same kick, at most a few milliseconds apart.
    let kicks = tracks::kicks(R, 30_000, &[2000.0, 9000.0, 16_000.0]);
    let loudest = kicks.iter().flatten().fold(0.0_f32, |most, side| most.max(side.abs()));
    for at in (8700..9900).step_by(97) {
        let script = Script::new(16_000)
            .press(0, load(R, &kicks))
            .press(0, Press::Tempo(0.04))
            .press(0, Press::Play)
            .press(at, Press::KeyLock(true))
            .press(at + 3500, Press::KeyLock(false));
        for machine in [Machine::Small, Machine::Smooth] {
            let sound = run(&mut *engine_with(R, machine), &script, &Blocks::Same(127)).sound;
            let most = sound.iter().flatten().fold(0.0_f32, |most, side| most.max(side.abs()));
            assert!(most <= loudest * 1.02, "{machine:?} at {at}: {most} and not {loudest}");
        }
    }
}

/// The output frame where the sound comes back after a hole, for each size of the blocks. The loop goes from 6011 to
/// 17,611, and only 16,384 frames are there. The slider moves just after the blend began.
fn back_after_a_hole(tempo: f64) -> [Option<usize>; 4] {
    let track = soft_low_notes(R, 32_768, 0);
    [1, 64, 127, 512].map(|size| {
        let (mut feed, shared) = Feed::new(R, track.clone(), &[(0, CHUNK), (24_338, 32_768)], true);
        let beats = Beats::new([210.3, 6010.54, 11_810.777, 17_611.01]);
        let script = Script::new(20_000)
            .press(0, load_track(shared, beats))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(4060, Press::LoopIn)
            .press(15_995, Press::LoopOut)
            .press(17_260, Press::Tempo(tempo));
        let sound = run_with(&mut *engine(R), &script, &Blocks::Same(size), &mut |n| feed.before(n)).sound;
        (17_000..20_000).find(|n| sound[*n] != [0.0; 2])
    })
}

/// Rule 24: when the sound comes back can't depend on the blocks while nothing new is decoded. Here the jump comes before
/// the end of the blend.
#[test]
fn after_a_hole_in_a_loop_the_sound_comes_back_at_the_same_moment_with_all_blocks() {
    let back = back_after_a_hole(0.16);
    assert!(back[0].is_some() && back.iter().all(|n| *n == back[0]), "with blocks of 1, 64, 127 and 512: {back:?}");
}

/// The same with a slower track, so the jump comes after the end of the blend.
#[test]
fn after_a_hole_in_a_loop_a_slower_track_comes_back_at_the_same_moment_with_all_blocks() {
    let back = back_after_a_hole(-0.16);
    assert!(back[0].is_some() && back.iter().all(|n| *n == back[0]), "with blocks of 1, 64, 127 and 512: {back:?}");
}

/// Rules 32 and 37: the real length becomes known during a jump, and the loop gets shorter. With a slower track the blend is
/// over before the new lap reaches the start of the loop, and until then the position stays on the old lap.
#[test]
fn a_loop_that_gets_shorter_during_a_jump_never_shows_a_place_before_its_start() {
    let track = soft_low_notes(48_000, 16_385, 0);
    for size in [1, 64, 512] {
        let (mut feed, shared) = Feed::new(48_000, track.clone(), &[(0, CHUNK), (17_457, 32_768)], true);
        let beats = Beats::new([210.3, 6010.537, 11_810.774, 17_611.011]);
        let script = Script::new(19_000)
            .press(0, load_track(shared, beats))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(6669, Press::LoopIn)
            .press(15_754, Press::LoopOut)
            .press(17_228, Press::Tempo(-0.107));
        let recording = run_with(&mut *engine(48_000), &script, &Blocks::Same(size), &mut |n| feed.before(n));
        let mut in_loop = recording.blocks.iter().map(|block| block.status).filter(|status| status.frame > 15_754);
        let early = in_loop.find(|status| status.looping.is_none() || status.position < 6011.0);
        assert!(early.is_none(), "with blocks of {size}: {early:?}");
    }
}

/// Rules 28 and 29: a new loop cancels a way back that still waits. The places that were heard before it stay on the old lap.
#[test]
fn a_new_loop_that_cancels_a_way_back_keeps_the_places_that_were_heard() {
    let script = Script::new(1000)
        .press(0, load(8000, &places(4000)))
        .press(0, Press::Tempo(0.16))
        .press(0, Press::LoopIn)
        .press(0, Press::CueDown)
        .press(174, Press::Play)
        .press_heard(348, 86, Press::LoopOut)
        .press_heard(569, 218, Press::LoopExit)
        .press_heard(569, 411, Press::LoopIn)
        .press_heard(569, 560, Press::LoopOut)
        .press_heard(584, 348, Press::Play);
    for size in [1, 64, 512] {
        let status = run(&mut *engine(8000), &script, &Blocks::Same(size)).blocks.last().map(|block| block.status);
        // The start stands still for 16 frames, and then the track goes 1.16 frames for each frame of the card.
        assert_eq!(status.map(|s| s.position), Some((332.0_f64 * 1.16).round()), "with blocks of {size}");
    }
}

/// "Blocks of 1, 64, 127, 256 and 512 give the same sound" (`engine/SPEC.md`), to the last digit.
#[test]
fn blocks_change_nothing_at_any_rate_or_tempo() {
    for (file, card) in [(44_100, 44_100), (44_100, 48_000), (96_000, 48_000), (96_000, 44_100)] {
        let track = soft_low_notes(file, 60_000, 0);
        for tempo in [0.16, -0.16] {
            let script =
                Script::new(20_000).press(0, load(file, &track)).press(0, Press::Play).press(5000, Press::Tempo(tempo));
            let one = run(&mut *engine(card), &script, &Blocks::Same(512)).sound;
            for size in [1, 64, 127, 256, 2206] {
                let other = run(&mut *engine(card), &script, &Blocks::Same(size)).sound;
                let first = measure::first_difference(&one, &other, 0.0);
                assert_eq!(first, None, "a file of {file} on a card of {card} at {tempo}, with blocks of {size}");
            }
        }
    }
}

#[test]
fn every_pair_of_the_usual_rates() {
    const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];
    std::thread::scope(|scope| {
        for card in RATES {
            scope.spawn(move || {
                for file in RATES {
                    let ms = |ms: u64| ms * u64::from(card) / 1000;
                    let script = Script::new(ms(420))
                        .press(0, load(file, &soft_low_notes(file, file as usize, 0)))
                        .press(0, Press::Tempo(0.0313))
                        .press(0, Press::Play)
                        .press(ms(60), Press::LoopIn)
                        .press(ms(90), Press::Tempo(-0.16))
                        .press_heard(ms(200), ms(180), Press::LoopOut)
                        .press(ms(230), Press::Tempo(0.16))
                        .press_heard(ms(330), ms(310), Press::Play)
                        .press(ms(350), Press::Play);
                    assert_eq!(agrees(engine, None, card, &script).1, 1.0, "{file} on {card}");
                    let mut locked = script.press(0, Press::KeyLock(true));
                    locked.presses.rotate_right(1);
                    agrees(|rate| engine_with(rate, Machine::Small), Some(Machine::Small), card, &locked);
                }
            });
        }
    });
}
