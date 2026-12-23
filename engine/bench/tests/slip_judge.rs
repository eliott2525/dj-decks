//! Slip against a second deck. The second one gets the same Load, Play, tempo, bend and nudges, and nothing else. While
//! the first deck has a ghost, the second one is there. After the return, both play the same numbers: bit for bit when the
//! track is only ever read at whole frames.
//!
//! The judge has no opinion about the rules. It only knows how a deck plays that nobody touches.

mod slip_reference;

use deck_bench::run::Script;
use deck_bench::tracks;
use deck_core::{Beats, Press, Track, Wheel};
use slip_reference::tools::*;

on_both_slip_decks! {
    a_loop_a_scratch_and_a_pause_at_normal_speed,
    all_of_them_inside_each_other_at_normal_speed,
    a_loop_with_the_tempo_moving,
    a_scratch_with_the_tempo_moving,
    a_pause_with_the_tempo_moving,
    all_of_them_inside_each_other_with_everything_moving,
    a_file_with_another_rate,
    a_return_while_the_tempo_moves,
    an_action_that_begins_while_the_tempo_moves,
    an_action_that_begins_during_a_start,
    a_return_while_a_nudge_goes_on,
    a_move_during_the_start_of_play,
    twenty_scratches_in_a_row,
    a_ghost_in_a_loop_from_before,
    a_ghost_in_a_loop_with_a_fraction,
}

/// Places at normal speed: each number says which track frame it is.
fn places(frames: usize) -> Press {
    let sound = tracks::places(0, frames);
    load_with(R, &sound, even(frames as u64, BEAT))
}

fn moving(track: Press, rate: u32, frames: u64) -> Script {
    let mut script = Script::new(frames).press(0, track).press(0, Press::Tempo(0.03)).press(0, Press::Play);
    let ms = |ms: u64| ms * u64::from(rate) / 1000;
    for (i, to) in [0.16, -0.16, -0.02, 0.05, 0.0, 0.08].into_iter().enumerate() {
        script = script.press(ms(350 + 170 * i as u64), Press::Tempo(to));
    }
    script = script.press(ms(500), Press::Bend(0.04)).press(ms(900), Press::Bend(0.0));
    script.presses.sort_by_key(|press| press.at);
    script
}

fn a_loop_a_scratch_and_a_pause_at_normal_speed(play: Play) {
    let common = playing(places(200_000), 110_000).press(0, Press::Slip(true));
    let looped = looped(Script::new(0)).press(70_001, Press::LoopExit);
    judge(play, R, &common, looped, 70_001 + SHORT, true);
    let scratched = scratch(Script::new(0), R, 1, 20_003, 70_001, 0.05, 3.0);
    judge(play, R, &common, scratched, 70_001 + SHORT, true);
    let paused = Script::new(0).press(20_003, Press::Play).press(70_001, Press::Play);
    judge(play, R, &common, paused, 70_001 + S, true);
}

/// A loop, in it a scratch, a pause with a hand on it, a smaller loop, and the way out of all of them.
fn nested(ms: impl Fn(u64) -> u64, rate: u32) -> Script {
    let script = Script::new(0)
        .press(ms(300), Press::LoopBeats(4.0))
        .press(ms(650), Press::LoopHalve)
        .press(ms(700), Press::Play)
        .press(ms(850), Press::LoopHalve)
        .press(ms(1_000), Press::Play)
        .press(ms(1_250), Press::LoopExit);
    let script = scratch(script, rate, 1, ms(400), ms(600), 0.04, 5.0);
    let script = scratch(script, rate, 2, ms(750), ms(1_050), 0.1, 2.0);
    scratch(script, rate, 3, ms(1_100), ms(1_400), 0.02, 6.0)
}

fn all_of_them_inside_each_other_at_normal_speed(play: Play) {
    let common = playing(places(200_000), 100_000).press(0, Press::Slip(true));
    let [slipped, _] = judge(play, R, &common, nested(|ms| ms * 48, R), 1_400 * 48 + SHORT, true);
    // One ghost, from the first action to the end of the last one.
    for n in (300 * 48 + 1..=1_400 * 48).step_by(100) {
        assert!(before(&slipped, n).ghost.is_some(), "no ghost just before output frame {n}");
    }
}

fn a_loop_with_the_tempo_moving(play: Play) {
    let (_, track) = notes(200_000);
    let common = moving(track, R, 96_000).press(0, Press::Slip(true));
    let actions = Script::new(0).press(10_000, Press::LoopBeats(2.0)).press(75_000, Press::LoopExit);
    judge(play, R, &common, actions, 75_000 + SHORT, false);
}

fn a_scratch_with_the_tempo_moving(play: Play) {
    let (_, track) = notes(200_000);
    for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
        let common = moving(track.clone(), R, 96_000).press(0, Press::Slip(true)).on_wheel(wheel);
        let actions = scratch(Script::new(0).on_wheel(wheel), R, 1, 10_000, 75_000, 0.08, 2.5);
        judge(play, R, &common, actions, 75_000 + SHORT, false);
    }
}

fn a_pause_with_the_tempo_moving(play: Play) {
    let (_, track) = notes(200_000);
    let common = moving(track, R, 96_000).press(0, Press::Slip(true));
    let actions = Script::new(0).press(10_000, Press::Play).press(75_000, Press::Play);
    judge(play, R, &common, actions, 75_000 + S, false);
}

fn all_of_them_inside_each_other_with_everything_moving(play: Play) {
    let (_, track) = notes(200_000);
    let common = moving(track, R, 100_000).press(0, Press::Slip(true));
    let common = push(common, R, 33_000, 9_600, 0.0, 0.03);
    let common = push(common, R, 60_000, 4_800, 0.03, -0.02);
    judge(play, R, &common, nested(|ms| ms * 48, R), 1_400 * 48 + SHORT, false);
}

fn a_file_with_another_rate(play: Play) {
    for (file, card) in [(44_100, 48_000), (48_000, 44_100), (96_000, 48_000)] {
        let sound = soft_low_notes(file, file as usize * 4);
        let track = load_with(file, &sound, even(u64::from(file) * 4, u64::from(file) / 10));
        let common = moving(track, card, u64::from(card) * 2).press(0, Press::Slip(true));
        let ms = |ms: u64| ms * u64::from(card) / 1000;
        judge(play, card, &common, nested(ms, card), ms(1_410), false);
    }
}

/// The deck has the speed of the ghost at once, and the rest of the move too.
fn a_return_while_the_tempo_moves(play: Play) {
    let (_, track) = notes(200_000);
    let common = playing(track, 60_000).press(0, Press::Slip(true)).press(40_000, Press::Tempo(0.16));
    for back in [39_990, 40_000, 40_100, 40_470] {
        let hand = still_hand(Script::new(0), 1, 20_000, back);
        judge(play, R, &common, hand, back + SHORT, false);
        let looped = looped(Script::new(0)).press(back, Press::LoopExit);
        judge(play, R, &common, looped, back + SHORT, false);
    }
    // Play, once the move is on its way. `a_move_during_the_start_of_play` has the rest.
    let paused = Script::new(0).press(20_000, Press::Play).press(40_100, Press::Play);
    judge(play, R, &common, paused, 40_100 + S, false);
}

fn an_action_that_begins_while_the_tempo_moves(play: Play) {
    let (_, track) = notes(200_000);
    let common = playing(track, 60_000).press(0, Press::Slip(true)).press(20_000, Press::Tempo(-0.16));
    for begins in [20_000, 20_200, 20_479] {
        judge(play, R, &common, still_hand(Script::new(0), 1, begins, 40_000), 40_000 + SHORT, false);
        let paused = Script::new(0).press(begins, Press::Play).press(40_000, Press::Play);
        judge(play, R, &common, paused, 40_000 + S, false);
        let looped = Script::new(0).press(begins, Press::LoopBeats(2.0)).press(40_000, Press::LoopExit);
        judge(play, R, &common, looped, 40_000 + SHORT, false);
    }
}

/// Rule 42 lets a move of the tempo wait for the end of a start. The ghost waits as long, and no longer.
fn an_action_that_begins_during_a_start(play: Play) {
    let (_, track) = notes(200_000);
    let common = playing(track, 40_000).press(0, Press::Slip(true)).press(40, Press::Tempo(0.1));
    for begins in [1, 60, 95] {
        // During the start, `Status` gives the starting point, and not where a deck is on its line.
        let slipped = play(R, &together(&common, still_hand(Script::new(0), 1, begins, 20_000)));
        let plain = play(R, &common);
        for n in [1_000, 10_000, 20_000] {
            ghost_is(&slipped, n, before(&plain, n).position);
        }
        place_is(&slipped, 30_000, before(&plain, 30_000).position);
    }
}

fn a_return_while_a_nudge_goes_on(play: Play) {
    let (_, track) = notes(200_000);
    let common = playing(track, 70_000).press(0, Press::Slip(true));
    let common = push(common, R, 38_000, 4_800, 0.0, 0.03);
    for back in [38_500, 40_000, 42_900] {
        let hand = scratch(Script::new(0), R, 1, 20_000, back, 0.05, 3.0);
        judge(play, R, &common, hand, back + SHORT, false);
        let paused = Script::new(0).press(20_000, Press::Play).press(back, Press::Play);
        judge(play, R, &common, paused, back + S, false);
    }
}

/// Rules 42 and 85 let a move wait for the end of a start, and lose a nudge in it. After a pause in slip that would put the
/// deck out of time for good, so here the start takes the line of the ghost, with everything that moves it.
fn a_move_during_the_start_of_play(play: Play) {
    let (_, track) = notes(200_000);
    for tempo_at in [40_001, 40_050, 40_095] {
        let common = playing(track.clone(), 60_000).press(0, Press::Slip(true)).press(tempo_at, Press::Tempo(0.16));
        let paused = Script::new(0).press(20_000, Press::Play).press(40_000, Press::Play);
        judge(play, R, &common, paused, 40_000 + S, false);
    }
}

fn twenty_scratches_in_a_row(play: Play) {
    let common = playing(places(200_000), 110_000).press(0, Press::Slip(true));
    let mut actions = Script::new(0);
    for touch in 0..20 {
        // Each hand comes 1 to 20 ms after the one before it has left.
        let from = 10_000 + 4_300 * touch;
        actions = moved_hand(actions, touch + 1, from, from + 4_300 - 48 * (touch + 1), 2.0 - touch as f64 * 0.2);
    }
    judge(play, R, &common, actions, 96_000 - 960 + SHORT, true);
}

/// Here the second deck has the loop too. After the return, the laps begin at the same frames as if nobody had been there.
fn a_ghost_in_a_loop_from_before(play: Play) {
    let common = looped(playing(places(200_000), 120_000)).press(22_000, Press::Slip(true));
    // 48400 is a jump of the loop, and the blend before it has not begun.
    let hand = scratch(Script::new(0), R, 1, 25_000, 46_000, 0.05, 3.0);
    judge(play, R, &common, hand, 46_000 + SHORT, true);
    let paused = Script::new(0).press(25_000, Press::Play).press(46_000, Press::Play);
    judge(play, R, &common, paused, 46_000 + S, true);
}

/// Rules 30 and 77: the fraction of the length is carried on by the ghost. Three laps of 3150.4 are 9451 frames, and not
/// 9450, which is what three laps give that begin to count again.
fn a_ghost_in_a_loop_with_a_fraction(play: Play) {
    let sound = tracks::places(0, 200_000);
    let beats = Beats::new((0..60).map(|beat| f64::from(beat) * 3_150.4));
    let track = Press::Load(deck_core::Loaded { track: Track::from_frames(R, &sound), beats: beats.into() });
    let common = playing(track, 150_000)
        .press(0, Press::Quantize(true))
        .press(10_000, Press::LoopBeats(1.0))
        .press(22_000, Press::Slip(true));
    // The loop begins at 9451.2. The jumps are 3150 or 3151 frames apart. Each return comes 600 frames
    // after one, so far from the next blend.
    for lap in 5..12 {
        let back = (9_451.2 + 3_150.4 * f64::from(lap)) as u64 + 96 + 600;
        let hand = still_hand(Script::new(0), 1, 23_000, back);
        judge(play, R, &common, hand, back + SHORT, true);
    }
}
