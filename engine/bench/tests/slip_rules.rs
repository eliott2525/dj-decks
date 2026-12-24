//! Rules 87 to 94 of `engine/SPEC.md`: slip. Each value was worked out by hand. Every test runs on the reference deck of
//! `slip_reference/` and on the real one.
//!
//! Unless a test says something else, a deck plays from track frame 0 at normal speed, so without slip it is at track
//! frame `n - 96` just before output frame `n`.
//!
//! # Where the rules can be read in two ways
//!
//! Taken here, and in the reference deck:
//!
//! - **A beat jump in a loop from before, rules 79 and 89.** The ghost goes round that loop, so it moves with the loop.
//! - **The rest of a loop that is turned on inside another action, rules 77 and 89.** The place in the loop begins at the
//!   ghost, so it takes the rest of the ghost too.
//! - **The place where the hand let go, rule 69.** It is the place that the hand has reached, and not the one of the track in
//!   that frame, which follows the hand a little later (rule 57).

mod slip_reference;

use deck_bench::run::Script;
use deck_core::{Beats, Press, State, Wheel, hand_volume, rise, soft};
use slip_reference::tools::*;
use slip_reference::{Mistake, SlipDeck};

on_both_slip_decks! {
    slip_alone_changes_nothing,
    slip_stays_on_until_it_is_switched_off,
    a_new_track_switches_slip_off,
    slip_meant_for_the_old_track_is_ignored,
    a_loop_from_before_slip_is_no_action,
    a_hand_from_before_slip_is_no_action,
    a_pause_from_before_slip_is_no_action,
    nothing_counts_while_cue_is_held,
    nothing_counts_under_a_hand_that_is_no_action,
    exit_returns_to_the_ghost_in_one_blend,
    exit_in_the_first_lap_changes_nothing,
    a_release_returns_to_the_ghost,
    play_returns_to_the_ghost_with_a_start,
    the_ghost_follows_the_tempo_and_the_bend_under_a_hand,
    the_ghost_follows_the_tempo_during_a_pause,
    the_ghost_takes_the_nudges_of_a_pause_and_of_a_hand,
    actions_inside_the_first_one_keep_the_same_ghost,
    the_ghost_goes_round_a_loop_from_before,
    exit_under_a_hand_lets_the_ghost_out_of_an_old_loop,
    a_new_size_of_an_old_loop_counts_for_the_ghost,
    a_new_size_of_a_slip_loop_leaves_the_ghost_alone,
    a_beat_jump_moves_the_ghost_along,
    a_beat_jump_moves_a_slip_loop_and_the_ghost,
    exit_under_a_hand_does_not_return,
    exit_during_a_pause_does_not_return,
    play_under_a_hand_does_not_return,
    a_hand_in_a_slip_loop_returns_into_the_loop,
    play_returns_into_a_slip_loop,
    a_loop_stays_on_wherever_the_hand_lets_go,
    the_old_sound_goes_on_along_its_hand,
    a_new_touch_during_the_blend_takes_the_new_sound,
    a_deck_that_is_paused_at_the_release_stays_there,
    the_ghost_goes_past_the_end_in_secret,
    play_long_after_a_pause_ends_at_the_end,
    a_slip_loop_goes_on_when_the_ghost_is_past_the_end,
    cue_forgets_the_ghost_in_a_loop,
    cue_forgets_the_ghost_in_a_pause,
    cue_under_a_hand_forgets_the_ghost_and_moves_nothing,
    slip_off_leaves_the_loop_on,
    slip_off_under_a_hand_gives_a_normal_release,
    slip_off_during_a_pause_leaves_the_pause,
    a_new_track_forgets_the_ghost,
    a_press_just_after_exit_counts_from_the_ghost,
    a_loop_that_is_made_under_a_slip_hand_is_a_slip_loop,
    without_a_track_only_the_switch_moves,
    a_return_just_before_the_next_lap_goes_straight_to_it,
    the_ghost_jumps_by_its_own_beats,
    a_pause_just_after_play_stops_at_its_starting_point,
    a_pause_just_after_a_release_counts_from_the_hand,
    after_double_the_hand_returns_to_the_part_that_was_playing,
    after_double_play_returns_to_the_part_that_was_playing,
    a_slip_loop_can_start_between_two_beats,
    a_slip_loop_between_two_beats_follows_live_drums,
    loop_out_near_the_end_takes_fewer_beats,
    loop_out_without_room_for_one_beat_does_nothing,
    a_slip_loop_goes_round_a_part_of_a_frame_after_the_track,
    cue_near_the_end_of_a_slip_loop_goes_to_its_start,
    a_pause_keeps_the_nudge_in_the_sound_that_falls,
    exit_at_the_frame_of_play_starts_at_the_ghost,
    the_speed_comes_back_in_two_parts,
    the_ghost_takes_both_parts_of_a_release_along,
    a_touch_takes_both_parts_of_a_release_away,
    a_quick_still_hand_lets_go_as_slowly_as_the_one_before,
    a_move_of_the_tempo_waits_for_both_parts,
    a_hand_that_still_moves_returns_at_full_speed,
}

// Rule 87.

fn slip_alone_changes_nothing(play: Play) {
    let (_, track) = notes(60_000);
    let plain = play(R, &playing(track.clone(), 40_000));
    let slip = play(R, &playing(track, 40_000).press(5_000, Press::Slip(true)));
    assert!(plain.sound == slip.sound);
    slip_is(&slip, 5_000, false);
    slip_is(&slip, 5_001, true);
    slip_is(&slip, 40_000, true);
    no_ghost(&slip, 1, 40_000);
}

fn slip_stays_on_until_it_is_switched_off(play: Play) {
    let (sound, track) = notes(100_000);
    let mut script = slipping(track, 70_000);
    for touch in 1..=3 {
        script = still_hand(script, touch, 10_000 * touch, 10_000 * touch + 5_000);
    }
    script = still_hand(script.press(50_000, Press::Slip(false)), 4, 55_000, 60_000);
    let played = play(R, &script);
    for touch in 1..=3 {
        ghost_is(&played, 10_000 * touch + 2_500, line(10_000 * touch + 2_500));
        slip_is(&played, 10_000 * touch + 6_000, true);
        is_the_file(&played.sound, 10_000 * touch + 5_240, 10_000 * touch + 9_000, &sound, 10_000 * touch + 5_144);
    }
    slip_is(&played, 50_001, false);
    no_ghost(&played, 50_001, 70_000);
    // Rule 59: late by the time that the hand was there.
    place_is(&played, 69_000, line(69_000) - 5_000.0);
}

fn a_new_track_switches_slip_off(play: Play) {
    let (_, track) = notes(60_000);
    let script = slipping(track.clone(), 40_000).press(20_000, track).press(25_000, Press::Play);
    let played = play(R, &still_hand(script, 1, 30_000, 35_000));
    slip_is(&played, 20_000, true);
    slip_is(&played, 20_001, false);
    no_ghost(&played, 20_001, 40_000);
}

/// Rules 22 and 94.
fn slip_meant_for_the_old_track_is_ignored(play: Play) {
    let (_, track) = notes(60_000);
    let script = playing(track.clone(), 30_000)
        .press(20_000, track)
        .press_heard(20_500, 19_990, Press::Slip(true))
        .press_heard(21_000, 20_490, Press::Slip(true));
    let played = play(R, &script);
    slip_is(&played, 20_600, false);
    slip_is(&played, 21_001, true);
}

fn a_loop_from_before_slip_is_no_action(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(playing(track, 60_000)).press(25_000, Press::Slip(true)).press(40_000, Press::LoopExit);
    let played = play(R, &script);
    slip_is(&played, 25_001, true);
    no_ghost(&played, 1, 60_000);
    // 39904 is 30000 after the start: 3 laps of 9600, and 1200.
    place_is(&played, 40_000, 11_104.0);
    place_is(&played, 50_000, 21_104.0);
}

fn a_hand_from_before_slip_is_no_action(play: Play) {
    let (_, track) = notes(100_000);
    let script = playing(track, 60_000).press(25_000, Press::Slip(true));
    let played = play(R, &still_hand(script, 1, 20_000, 30_000));
    slip_is(&played, 25_001, true);
    no_ghost(&played, 1, 60_000);
    place_is(&played, 40_000, line(40_000) - 10_000.0);
}

fn a_pause_from_before_slip_is_no_action(play: Play) {
    let (_, track) = notes(100_000);
    let script =
        playing(track, 60_000).press(20_000, Press::Play).press(25_000, Press::Slip(true)).press(30_000, Press::Play);
    let played = play(R, &script);
    slip_is(&played, 25_001, true);
    no_ghost(&played, 1, 60_000);
    // The start: track frame 19904 sounds at output frame 30096.
    place_is(&played, 40_096, 29_904.0);
}

fn nothing_counts_while_cue_is_held(play: Play) {
    let (_, track) = notes(100_000);
    let script = Script::new(60_000)
        .press(0, track)
        .press(0, Press::Slip(true))
        .press(0, Press::CueDown)
        .press(30_000, Press::LoopBeats(1.0))
        .press(40_000, Press::Play)
        .press(50_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 10_000, 20_000));
    slip_is(&played, 5_000, true);
    state_is(&played, 5_000, State::Previewing);
    // Also once Play has taken over from Cue: the loop was turned on before.
    state_is(&played, 45_000, State::Playing);
    no_ghost(&played, 1, 60_000);
}

fn nothing_counts_under_a_hand_that_is_no_action(play: Play) {
    let (_, track) = notes(100_000);
    // The hand holds a paused deck, so it is no action. Nothing under it is one.
    let script = Script::new(60_000)
        .press(0, track)
        .press(0, Press::Slip(true))
        .press(5_000, Press::Play)
        .press(6_000, Press::LoopBeats(4.0))
        .press(7_000, Press::Play)
        .press(8_000, Press::Play);
    let script = still_hand(script, 1, 1_000, 10_000).press(50_000, Press::LoopExit);
    let played = play(R, &script);
    slip_is(&played, 500, true);
    assert!(before(&played, 9_000).looping.is_some());
    no_ghost(&played, 1, 60_000);
}

// Rules 72 and 90: the return.

fn exit_returns_to_the_ghost_in_one_blend(play: Play) {
    let (sound, track) = notes(100_000);
    let played = play(R, &looped(slipping(track, 70_000)).press(50_000, Press::LoopExit));
    no_ghost(&played, 1, 19_601);
    for n in [19_601, 30_000, 50_000] {
        ghost_is(&played, n, line(n));
    }
    // 49904 is 40000 after the start of the loop: 4 laps of 9600, and 1600.
    place_is(&played, 50_000, 11_504.0);
    place_is(&played, 50_001, 49_905.0);
    no_ghost(&played, 50_001, 70_000);
    is_the_file(&played.sound, 49_000, 50_000, &sound, 10_504);
    for k in 0..SHORT {
        let [old, new] = shares(k);
        let (from, to) = (between(&sound, 11_504.0 + k as f64), between(&sound, 49_904.0 + k as f64));
        close(played.sound[50_000 + k as usize], [0, 1].map(|side| old * from[side] + new * to[side]), 50_000 + k);
    }
    is_the_file(&played.sound, 50_000 + SHORT, 70_000, &sound, 49_904 + SHORT);
}

/// The sound is already on the right place, so there is nothing to blend. The first jump of the loop is at 38800.
fn exit_in_the_first_lap_changes_nothing(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 60_000).press(19_600, Press::LoopBeats(4.0)).press(30_000, Press::LoopExit);
    let played = play(R, &script);
    ghost_is(&played, 25_000, line(25_000));
    no_ghost(&played, 30_001, 60_000);
    is_the_file(&played.sound, S, 60_000, &sound, 0);
}

fn a_release_returns_to_the_ghost(play: Play) {
    let (sound, track) = notes(100_000);
    let played = play(R, &still_hand(slipping(track, 60_000), 1, 20_000, 30_000));
    no_ghost(&played, 1, 20_001);
    for n in [20_001, 25_000, 30_000] {
        ghost_is(&played, n, line(n));
    }
    // Rule 59: half of the 10 ms is lost on the way to a standstill.
    place_is(&played, 30_000, 19_904.0 + 240.0);
    place_is(&played, 30_001, 29_905.0);
    assert!(before(&played, 30_000).hand);
    assert!(!before(&played, 30_001).hand, "the track no longer follows the hand");
    no_ghost(&played, 30_001, 60_000);
    // The hand stood still, so the old sound is silent.
    for k in 0..SHORT {
        let to = between(&sound, 29_904.0 + k as f64);
        close(played.sound[30_000 + k as usize], to.map(|side| shares(k)[1] * side), 30_000 + k);
    }
    // Rule 91: at full speed at once.
    is_the_file(&played.sound, 30_000 + SHORT, 60_000, &sound, 29_904 + SHORT);
}

fn play_returns_to_the_ghost_with_a_start(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 60_000).press(20_000, Press::Play).press(30_000, Press::Play);
    let played = play(R, &script);
    for n in [20_001, 25_000, 30_000] {
        ghost_is(&played, n, line(n));
        state_is(&played, n, State::Paused);
        place_is(&played, n, 19_904.0);
    }
    silent(&played.sound, 20_000 + F, 30_000);
    no_ghost(&played, 30_001, 60_000);
    // The ghost is at 30000 at output frame 30096. Rule 11: that is the position until then.
    place_is(&played, 30_050, 30_000.0);
    for k in 0..S {
        let to = between(&sound, 29_904.0 + k as f64);
        close(played.sound[30_000 + k as usize], to.map(|side| up(k) * side), 30_000 + k);
    }
    is_the_file(&played.sound, 30_000 + S, 60_000, &sound, 30_000);
}

// Rule 88: the ghost.

fn the_ghost_follows_the_tempo_and_the_bend_under_a_hand(play: Play) {
    let (_, track) = notes(150_000);
    let script = slipping(track, 60_000).press(24_000, Press::Tempo(0.16)).press(30_000, Press::Bend(-0.02));
    let played = play(R, &still_hand(script, 1, 20_000, 40_000));
    ghost_is(&played, 24_000, 23_904.0);
    // Rule 41: in the 480 frames of the move it gains 0.16 of half of them.
    ghost_is(&played, 24_240, 23_904.0 + 240.0 + 0.16 * 60.0);
    ghost_is(&played, 24_480, 23_904.0 + 480.0 + 0.16 * 240.0);
    // 5520 frames at 1.16.
    ghost_is(&played, 30_000, 24_422.4 + 6_403.2);
    ghost_is(&played, 30_480, 30_825.6 + 480.0 * 1.16 - 0.02 * 240.0);
    // 9520 frames at 1.14.
    ghost_is(&played, 40_000, 31_377.6 + 10_852.8);
    // And the deck goes on at that speed at once.
    place_is(&played, 40_001, 42_230.4 + 1.14);
    place_is(&played, 50_000, 42_230.4 + 11_400.0);
    let speed = before(&played, 40_001).speed;
    assert!((speed - 1.14).abs() < 1e-9, "the speed is {speed}");
}

fn the_ghost_follows_the_tempo_during_a_pause(play: Play) {
    let (_, track) = notes(150_000);
    let script =
        slipping(track, 60_000).press(20_000, Press::Play).press(24_000, Press::Tempo(0.16)).press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 24_480, 24_422.4);
    // 15520 frames at 1.16.
    ghost_is(&played, 40_000, 24_422.4 + 18_003.2);
    place_is(&played, 50_000, 42_425.6 + 11_600.0);
}

/// Rule 85 is about the deck, and rule 88 about the ghost.
fn the_ghost_takes_the_nudges_of_a_pause_and_of_a_hand(play: Play) {
    let (_, track) = notes(150_000);
    let common = playing(track, 80_000).press(0, Press::Slip(true));
    // Twice 20 ms of music, 960 frames, in 100 ms each.
    let common = push(push(common, R, 24_000, 4_800, 0.0, 0.02), R, 54_000, 4_800, 0.02, 0.02);
    let script = common.press(20_000, Press::Play).press(40_000, Press::Play);
    let played = play(R, &still_hand(together(&script, Script::new(0)), 1, 50_000, 70_000));
    ghost_is(&played, 24_000, line(24_000));
    ghost_is(&played, 39_000, line(39_000) + 960.0);
    place_is(&played, 45_000, line(45_000) + 960.0);
    ghost_is(&played, 69_000, line(69_000) + 1_920.0);
    // The hand stood still, and nothing of the nudge moved the deck.
    place_is(&played, 69_000, line(50_000) + 960.0 + 240.0);
    place_is(&played, 75_000, line(75_000) + 1_920.0);
}

fn actions_inside_the_first_one_keep_the_same_ghost(play: Play) {
    let (sound, track) = notes(150_000);
    let script = looped(slipping(track, 120_000))
        .press(40_000, Press::Play)
        .press(50_000, Press::Play)
        .press(80_000, Press::LoopExit);
    let script = moved_hand(script, 1, 25_000, 33_000, -1.0);
    // This one takes a paused deck, and Play comes under it.
    let script = moved_hand(script.press(92_000, Press::Play), 2, 95_000, 100_000, 2.0);
    let script = script.press(98_000, Press::Play);
    let mut script = script;
    script.presses.sort_by_key(|press| press.at);
    let played = play(R, &script);
    for n in (19_601..80_001).step_by(100) {
        ghost_is(&played, n, line(n));
    }
    no_ghost(&played, 80_001, 92_001);
    is_the_file(&played.sound, 80_000 + SHORT, 92_000, &sound, 80_144);
    for n in (92_001..100_001).step_by(50) {
        ghost_is(&played, n, line(n));
    }
    no_ghost(&played, 100_001, 120_000);
    is_the_file(&played.sound, 100_000 + SHORT, 120_000, &sound, 100_144);
}

// Rule 89: the ghost and loops.

fn the_ghost_goes_round_a_loop_from_before(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(playing(track, 70_000)).press(20_000, Press::Slip(true));
    let played = play(R, &moved_hand(script, 1, 25_000, 40_000, 1.5));
    // 24904 is 15000 after the start: one lap, and 5400.
    ghost_is(&played, 25_001, 9_904.0 + 5_401.0);
    // The third lap begins at the straight place 9904 + 19200, at output frame 29200.
    ghost_is(&played, 29_199, 19_503.0);
    ghost_is(&played, 29_200, 9_904.0);
    ghost_is(&played, 40_000, 11_104.0);
    place_is(&played, 40_001, 11_105.0);
    no_ghost(&played, 40_001, 70_000);
    assert!(before(&played, 41_000).looping.is_some());
    // Until the blend before the next jump, which is at output frame 48400.
    is_the_file(&played.sound, 40_000 + SHORT, 48_400 - LAP, &sound, 11_104 + SHORT);
    is_the_file(&played.sound, 48_400, 58_000 - LAP, &sound, 9_904);
}

fn exit_under_a_hand_lets_the_ghost_out_of_an_old_loop(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(playing(track, 70_000)).press(20_000, Press::Slip(true)).press(30_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 25_000, 45_000));
    // 29904 is 20000 after the start: two laps, and 800.
    ghost_is(&played, 30_000, 10_704.0);
    ghost_is(&played, 45_000, 25_704.0);
    is_the_file(&played.sound, 45_000 + SHORT, 70_000, &sound, 25_704 + SHORT);
}

fn a_new_size_of_an_old_loop_counts_for_the_ghost(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(playing(track, 70_000))
        .press(20_000, Press::Slip(true))
        .press(25_000, Press::Play)
        .press(36_000, Press::LoopHalve)
        .press(50_000, Press::Play);
    let played = play(R, &script);
    // 35904 is 26000 after the start: two laps, and 6800. That is past the new end, so it goes back by 4800.
    ghost_is(&played, 36_000, 9_904.0 + 6_800.0);
    ghost_is(&played, 36_001, 9_904.0 + 2_001.0);
    // 14000 later: 16000, which is 3 laps of 4800, and 1600.
    ghost_is(&played, 50_000, 9_904.0 + 1_600.0);
    place_is(&played, 52_000, 9_904.0 + 3_600.0);
}

fn a_new_size_of_a_slip_loop_leaves_the_ghost_alone(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(slipping(track, 70_000))
        .press(27_000, Press::LoopHalve)
        .press(33_000, Press::LoopHalve)
        .press(41_000, Press::LoopDouble)
        .press(50_000, Press::LoopExit);
    let played = play(R, &script);
    assert_eq!(before(&played, 40_000).looping.map(|on| on.length), Some(2_400.0));
    for n in (19_601..50_001).step_by(100) {
        ghost_is(&played, n, line(n));
    }
    place_is(&played, 60_000, line(60_000));
}

fn a_beat_jump_moves_the_ghost_along(play: Play) {
    let (sound, track) = notes(150_000);
    let script = slipping(track, 70_000)
        .press(20_000, Press::Play)
        .press(30_000, Press::Jump(8.0))
        .press(35_000, Press::Jump(-2.0))
        .press(40_000, Press::Play);
    let played = play(R, &script);
    place_is(&played, 32_000, 19_904.0 + 38_400.0);
    ghost_is(&played, 30_001, line(30_001) + 38_400.0);
    ghost_is(&played, 36_000, line(36_000) + 28_800.0);
    is_the_file(&played.sound, 40_000 + S, 70_000, &sound, 40_000 + 28_800);
}

fn a_beat_jump_moves_a_slip_loop_and_the_ghost(play: Play) {
    let (sound, track) = notes(150_000);
    let script = looped(slipping(track, 70_000)).press(30_000, Press::Jump(4.0)).press(50_000, Press::LoopExit);
    let played = play(R, &script);
    assert_eq!(before(&played, 31_000).looping.map(|on| on.start), Some(9_904 + 19_200));
    // 29904 was 20000 after the start: two laps, and 800.
    place_is(&played, 30_000, 9_904.0 + 800.0);
    place_is(&played, 30_001, 9_904.0 + 19_200.0 + 801.0);
    ghost_is(&played, 50_000, line(50_000) + 19_200.0);
    is_the_file(&played.sound, 50_000 + SHORT, 70_000, &sound, 49_904 + 19_200 + SHORT);
}

// Rule 90: when it returns, and when it doesn't.

fn exit_under_a_hand_does_not_return(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track, 70_000)).press(35_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 25_000, 45_000));
    // 24904 is 15000 after the start: one lap, and 5400.
    let stands = 9_904.0 + 5_400.0 + 240.0;
    place_is(&played, 35_000, stands);
    place_is(&played, 44_000, stands);
    assert!(before(&played, 36_000).looping.is_none());
    ghost_is(&played, 44_000, line(44_000));
    is_the_file(&played.sound, 45_000 + SHORT, 70_000, &sound, 44_904 + SHORT);
}

fn exit_during_a_pause_does_not_return(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track, 70_000))
        .press(25_000, Press::Play)
        .press(35_000, Press::LoopExit)
        .press(45_000, Press::Play);
    let played = play(R, &script);
    place_is(&played, 44_000, 9_904.0 + 5_400.0);
    state_is(&played, 44_000, State::Paused);
    silent(&played.sound, 25_000 + F, 45_000);
    ghost_is(&played, 44_000, line(44_000));
    is_the_file(&played.sound, 45_000 + S, 70_000, &sound, 45_000);
}

fn play_under_a_hand_does_not_return(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 70_000).press(20_000, Press::Play).press(30_000, Press::Play);
    let played = play(R, &still_hand(script, 1, 25_000, 40_000));
    place_is(&played, 39_000, 19_904.0);
    state_is(&played, 39_000, State::Playing);
    silent(&played.sound, 20_000 + F, 40_000);
    ghost_is(&played, 39_000, line(39_000));
    is_the_file(&played.sound, 40_000 + SHORT, 70_000, &sound, 39_904 + SHORT);
}

fn a_hand_in_a_slip_loop_returns_into_the_loop(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track, 70_000)).press(45_000, Press::LoopExit);
    let played = play(R, &moved_hand(script, 1, 25_000, 40_000, -1.0));
    ghost_is(&played, 40_000, 39_904.0);
    // 30000 after the start: 3 laps, and 1200.
    place_is(&played, 40_001, 11_105.0);
    ghost_is(&played, 40_001, 39_905.0);
    is_the_file(&played.sound, 40_000 + SHORT, 45_000, &sound, 11_104 + SHORT);
    ghost_is(&played, 45_000, 44_904.0);
    is_the_file(&played.sound, 45_000 + SHORT, 70_000, &sound, 44_904 + SHORT);
}

fn play_returns_into_a_slip_loop(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track, 60_000)).press(25_000, Press::Play).press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 40_000, 39_904.0);
    ghost_is(&played, 41_000, 40_904.0);
    is_the_file(&played.sound, 40_000 + S, 48_400 - LAP, &sound, 11_104 + S);
    // Rules 30 and 89: the next lap begins where it would have begun without the pause.
    is_the_file(&played.sound, 48_400, 58_000 - LAP, &sound, 9_904);
}

// Rule 91: after a hand.

fn a_loop_stays_on_wherever_the_hand_lets_go(play: Play) {
    let (_, track) = notes(150_000);
    for speed in [4.0, -4.0] {
        let script = looped(slipping(track.clone(), 60_000));
        let played = play(R, &moved_hand(script, 1, 35_000, 45_000, speed));
        let place = before(&played, 45_000).position;
        assert!(!(9_904.0..19_504.0).contains(&place), "the hand is still in the loop, at {place}");
        assert!(before(&played, 45_001).looping.is_some());
        // 44904 is 35000 after the start: 3 laps, and 6200.
        place_is(&played, 45_001, 9_904.0 + 6_201.0);
    }
}

/// The hand moves backwards at normal speed when it lets go. The last `gap` before the release is a straight line, and it
/// is heard `gap` later, so the old sound keeps that speed for longer than the blend lasts.
fn the_old_sound_goes_on_along_its_hand(play: Play) {
    let (sound, track) = notes(100_000);
    let played = play(R, &moved_hand(slipping(track, 60_000), 1, 20_000, 30_000, -1.0));
    let left = before(&played, 30_000).position;
    assert!(left < 15_000.0, "the hand has not moved the track: {left}");
    let loud = hand_volume(-1.0);
    for k in 0..SHORT {
        let [old, new] = shares(k);
        let (from, to) = (between(&sound, left - k as f64), between(&sound, 29_904.0 + k as f64));
        close(
            played.sound[30_000 + k as usize],
            [0, 1].map(|side| old * loud * from[side] + new * to[side]),
            30_000 + k,
        );
    }
    is_the_file(&played.sound, 30_000 + SHORT, 60_000, &sound, 29_904 + SHORT);
}

/// The hand comes back 2 ms after it left. Its new touch slows the new sound down, and the old one goes on as it was.
fn a_new_touch_during_the_blend_takes_the_new_sound(play: Play) {
    let (sound, track) = notes(100_000);
    let script = moved_hand(slipping(track, 60_000), 1, 20_000, 30_000, -1.0);
    let played = play(R, &still_hand(script, 2, 30_096, 40_000));
    let left = before(&played, 30_000).position;
    // The new ghost begins at the deck's place.
    ghost_is(&played, 30_097, 30_001.0);
    for k in 96..SHORT {
        let place = before(&played, 30_000 + k).position;
        // Rule 59, for the first half of the 10 ms: less than normal speed, and never backwards.
        assert!(place >= 30_000.0 && place <= line(30_000 + k), "{place} at {k}");
        let speed = before(&played, 30_000 + k).speed;
        let [old, new] = shares(k);
        let (from, to) = (between(&sound, left - k as f64), between(&sound, place));
        let volume = new * hand_volume(speed);
        close(played.sound[30_000 + k as usize], [0, 1].map(|side| old * from[side] + volume * to[side]), 30_000 + k);
    }
    ghost_is(&played, 40_000, 39_904.0);
    is_the_file(&played.sound, 40_000 + SHORT, 60_000, &sound, 39_904 + SHORT);
}

fn a_deck_that_is_paused_at_the_release_stays_there(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 70_000).press(25_000, Press::Play).press(50_000, Press::Play);
    // It moves for 0.1 s at half speed, and then it stands.
    let mut script = script;
    for k in 0..=13 {
        script = script.hand(20_000 + 384 * k, 1, 0.05 * (k as f64 / 12.5).min(1.0));
    }
    let played = play(R, &script.release(35_000, 1, 0.05));
    let stands = 19_904.0 + 240.0 + 0.05 * 48_000.0;
    for n in [34_000, 36_000, 50_000] {
        place_is(&played, n, stands);
        ghost_is(&played, n, line(n));
    }
    silent(&played.sound, 30_000, 50_000);
    is_the_file(&played.sound, 50_000 + S, 70_000, &sound, 50_000);
}

// Rule 92: the end.

fn the_ghost_goes_past_the_end_in_secret(play: Play) {
    let (_, track) = notes(40_000);
    let played = play(R, &moved_hand(slipping(track, 70_000), 1, 20_000, 60_000, 0.2));
    ghost_is(&played, 39_000, 38_904.0);
    // `Status::ghost` stops at the length of the track.
    ghost_is(&played, 50_000, 40_000.0);
    state_is(&played, 60_000, State::Playing);
    state_is(&played, 60_001, State::Paused);
    place_is(&played, 60_001, 40_000.0);
    no_ghost(&played, 60_001, 70_000);
    // The old sound still falls, in a blend or in a stop.
    assert!(played.sound[60_050] != [0.0, 0.0], "the old sound is cut");
    silent(&played.sound, 60_000 + F, 70_000);
}

fn play_long_after_a_pause_ends_at_the_end(play: Play) {
    let (_, track) = notes(40_000);
    let script = slipping(track, 70_000).press(20_000, Press::Play).press(60_000, Press::Play);
    let played = play(R, &script);
    place_is(&played, 60_000, 19_904.0);
    state_is(&played, 60_001, State::Paused);
    place_is(&played, 60_001, 40_000.0);
    no_ghost(&played, 60_001, 70_000);
    silent(&played.sound, 20_000 + F, 70_000);
}

fn a_slip_loop_goes_on_when_the_ghost_is_past_the_end(play: Play) {
    let (sound, track) = notes(40_000);
    let script = looped(slipping(track, 90_000)).press(80_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 60_000, 70_000));
    // 69904 is 60000 after the start: 6 laps, and 2400. The real place of the ghost counts, not the end.
    place_is(&played, 70_001, 9_904.0 + 2_401.0);
    is_the_file(&played.sound, 70_000 + SHORT, 75_280, &sound, 9_904 + 2_400 + SHORT);
    state_is(&played, 80_001, State::Paused);
    place_is(&played, 80_001, 40_000.0);
    silent(&played.sound, 80_000 + F, 90_000);
}

// Rule 93: what ends slip without a return.

fn cue_forgets_the_ghost_in_a_loop(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(slipping(track, 60_000)).press(30_000, Press::CueDown).press(30_500, Press::CueUp);
    let played = play(R, &script.press(40_000, Press::Play).press(45_000, Press::LoopExit));
    ghost_is(&played, 30_000, line(30_000));
    no_ghost(&played, 30_001, 60_000);
    slip_is(&played, 60_000, true);
    // Rule 34: Loop in had put the cue point on the start, so the loop stays on. It is an ordinary loop now.
    state_is(&played, 35_000, State::Paused);
    place_is(&played, 35_000, 9_904.0);
    assert!(before(&played, 44_000).looping.is_some());
    place_is(&played, 50_096, 19_904.0);
}

fn cue_forgets_the_ghost_in_a_pause(play: Play) {
    let (_, track) = notes(100_000);
    let script = slipping(track, 60_000)
        .press(20_000, Press::Play)
        .press(30_000, Press::CueDown)
        .press(30_500, Press::CueUp)
        .press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 30_000, line(30_000));
    no_ghost(&played, 30_001, 60_000);
    assert_eq!(before(&played, 31_000).cue, 19_904);
    place_is(&played, 39_000, 19_904.0);
    place_is(&played, 50_096, 29_904.0);
}

fn cue_under_a_hand_forgets_the_ghost_and_moves_nothing(play: Play) {
    let (_, track) = notes(100_000);
    let script = slipping(track, 60_000).press(25_000, Press::CueDown).press(26_000, Press::LoopBeats(4.0));
    let played = play(R, &still_hand(script, 1, 20_000, 30_000));
    let stands = 19_904.0 + 240.0;
    ghost_is(&played, 25_000, line(25_000));
    no_ghost(&played, 25_001, 60_000);
    assert_eq!(before(&played, 25_001).cue, 20_144);
    place_is(&played, 29_000, stands);
    // The hand is an ordinary one now, so the deck comes back to speed over 10 ms.
    place_is(&played, 30_480, stands + 240.0);
    slip_is(&played, 60_000, true);
}

fn slip_off_leaves_the_loop_on(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(slipping(track.clone(), 60_000)).press(30_000, Press::Slip(false));
    let slip = play(R, &script.press(50_000, Press::LoopExit));
    let plain = play(R, &looped(playing(track, 60_000)).press(50_000, Press::LoopExit));
    ghost_is(&slip, 30_000, line(30_000));
    no_ghost(&slip, 30_001, 60_000);
    assert!(slip.sound == plain.sound, "switching slip off changed the sound");
}

fn slip_off_under_a_hand_gives_a_normal_release(play: Play) {
    let (_, track) = notes(100_000);
    let hand = |script: Script| scratch(script, R, 1, 20_000, 35_000, 0.03, 3.0);
    let slip = play(R, &hand(slipping(track.clone(), 60_000)).press(30_000, Press::Slip(false)));
    let plain = play(R, &hand(playing(track, 60_000)));
    ghost_is(&slip, 30_000, line(30_000));
    no_ghost(&slip, 30_001, 60_000);
    assert!(slip.sound == plain.sound, "switching slip off changed the sound");
}

fn slip_off_during_a_pause_leaves_the_pause(play: Play) {
    let (_, track) = notes(100_000);
    let script = slipping(track, 60_000)
        .press(20_000, Press::Play)
        .press(30_000, Press::Slip(false))
        .press(35_000, Press::Slip(true))
        .press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 30_000, line(30_000));
    // Switched on again, it doesn't count what goes on.
    no_ghost(&played, 30_001, 60_000);
    state_is(&played, 39_000, State::Paused);
    place_is(&played, 50_096, 29_904.0);
}

fn a_new_track_forgets_the_ghost(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track.clone(), 60_000)).press(30_000, track).press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 30_000, line(30_000));
    no_ghost(&played, 30_001, 60_000);
    place_is(&played, 35_000, 0.0);
    assert!(before(&played, 35_000).looping.is_none());
    is_the_file(&played.sound, 40_000 + S, 60_000, &sound, 0);
}

// Rule 73.

/// The sound leaves the speaker 1000 frames after it was made. Exit was heard at 49000, and Pause at 49500, when the loop
/// was still in the speaker.
fn a_press_just_after_exit_counts_from_the_ghost(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(slipping(track, 60_000)).press_heard(50_000, 49_000, Press::LoopExit).press_heard(
        50_500,
        49_500,
        Press::Play,
    );
    let played = play(R, &script);
    place_is(&played, 50_001, line(50_001));
    place_is(&played, 51_000, line(49_500));
    // And this pause is a new action: its ghost begins at the deck's place at `at`.
    ghost_is(&played, 51_000, line(51_000));
}

// Rule 94.

fn a_loop_that_is_made_under_a_slip_hand_is_a_slip_loop(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 60_000).press(25_000, Press::LoopBeats(1.0)).press(45_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 20_000, 30_000));
    // The loop is where the hand stands: from 20144 on, 4800 long.
    let on = before(&played, 26_000).looping.expect("a loop");
    assert_eq!(on.start, 20_144);
    assert!((on.length - 4_800.0).abs() < 1e-6, "the loop is {} long", on.length);
    // 29904 is 9760 after the start: 2 laps, and 160.
    place_is(&played, 30_001, 20_144.0 + 161.0);
    ghost_is(&played, 44_000, line(44_000));
    is_the_file(&played.sound, 45_000 + SHORT, 60_000, &sound, 44_904 + SHORT);
}

fn without_a_track_only_the_switch_moves(play: Play) {
    let (sound, track) = notes(50_000);
    let script = Script::new(30_000)
        .on_wheel(Wheel::JOG)
        .press(100, Press::Slip(true))
        .press(200, Press::LoopBeats(4.0))
        .press(300, Press::LoopHalve)
        .press(400, Press::LoopExit)
        .press(500, Press::Play)
        .hand(600, 1, 0.0)
        .release(700, 1, 0.1)
        .nudge(800, 0.1)
        .press(1_000, track)
        .press(1_000, Press::Slip(true))
        .press(10_000, Press::Play)
        .press(20_000, Press::Play)
        .press(25_000, Press::Play);
    let played = play(R, &script);
    silent(&played.sound, 0, 10_000);
    no_ghost(&played, 1, 20_001);
    ghost_is(&played, 25_000, 14_904.0);
    is_the_file(&played.sound, 25_000 + S, 30_000, &sound, 15_000);
}

// Rules 72, 73, 76, 78 and 89, as they were made clear after the first version of these tests.

/// The next lap begins at 38800, 100 frames after the release. So the new sound is that lap from the release on, and the
/// first note of the loop doesn't wait for another blend.
fn a_return_just_before_the_next_lap_goes_straight_to_it(play: Play) {
    let (sound, track) = notes(100_000);
    let in_slip = looped(slipping(track.clone(), 60_000));
    let from_before = looped(playing(track, 60_000)).press(19_700, Press::Slip(true));
    for script in [in_slip, from_before] {
        let played = play(R, &still_hand(script, 1, 30_000, 38_700));
        // Rule 32: the position is still in the old lap.
        place_is(&played, 38_701, 19_405.0);
        place_is(&played, 38_900, 10_004.0);
        for k in 0..SHORT {
            // The old sound is silent, because the hand stands still.
            let new = sound[9_804 + k as usize].map(|side| f64::from(side) * shares(k)[1]);
            close(played.sound[38_700 + k as usize], new, 38_700 + k);
        }
        // The lap after it begins at 48400.
        is_the_file(&played.sound, 38_700 + SHORT, 48_400 - LAP, &sound, 9_804 + SHORT);
    }
}

/// Up to track frame 24000 a beat is 4000 frames long, and after it 5000.
fn uneven() -> (Vec<deck_core::Frame>, Press) {
    let sound = soft_low_notes(R, 150_000);
    let beats = (0..6).map(|beat| beat * 4_000).chain((0..25).map(|beat| 24_000 + beat * 5_000));
    let track = load_with(R, &sound, Beats::new(beats.map(f64::from)));
    (sound, track)
}

fn the_ghost_jumps_by_its_own_beats(play: Play) {
    let (sound, track) = uneven();
    // The paused deck stands at 10000, and the ghost comes to 31000.
    let script = slipping(track.clone(), 60_000)
        .press(10_096, Press::Play)
        .press(31_096, Press::Jump(1.0))
        .press(40_000, Press::Play);
    let played = play(R, &script);
    place_is(&played, 32_000, 14_000.0);
    ghost_is(&played, 31_097, 36_001.0);
    is_the_file(&played.sound, 40_000 + S, 60_000, &sound, 45_000);
    // The loop goes from 10000 to 14000. At 31096 five laps and 1000 frames have gone.
    let script = slipping(track, 60_000)
        .press(10_096, Press::LoopBeats(1.0))
        .press(31_096, Press::Jump(1.0))
        .press(52_000, Press::LoopExit);
    let played = play(R, &script);
    assert_eq!(before(&played, 31_097).looping.map(|on| on.start), Some(14_000));
    place_is(&played, 31_097, 15_001.0);
    ghost_is(&played, 31_097, 36_001.0);
    // No blend of the loop is going on at 52000: the next lap begins at 54096.
    is_the_file(&played.sound, 52_000 + SHORT, 60_000, &sound, 51_904 + 5_000 + SHORT);
}

/// The sound leaves the speaker 1000 frames after it was made. Play counts from 40000, and its starting point sounds at
/// 40096.
fn a_pause_just_after_play_stops_at_its_starting_point(play: Play) {
    let (_, track) = notes(100_000);
    let script = slipping(track, 50_000).press(20_000, Press::Play).press_heard(40_000, 39_000, Press::Play);
    for (heard, place) in [(39_100, 40_000.0), (39_900, 40_000.0), (40_500, 40_404.0)] {
        let played = play(R, &script.clone().press_heard(heard + 1_000, heard, Press::Play));
        place_is(&played, 42_000, place);
        ghost_is(&played, 42_000, line(42_000));
    }
}

/// The release comes at 40000. What was heard before it was the hand, which stood at 30144.
fn a_pause_just_after_a_release_counts_from_the_hand(play: Play) {
    let (_, track) = notes(100_000);
    let script = still_hand(slipping(track, 50_000), 1, 30_000, 40_000);
    for (heard, place) in [(39_500, 30_144.0), (40_200, 40_104.0)] {
        let played = play(R, &script.clone().press_heard(heard + 1_000, heard, Press::Play));
        place_is(&played, 42_000, place);
        ghost_is(&played, 42_000, line(42_000));
    }
}

/// The loop goes from 9904 to 14704. At 17000 it is in its second lap, at 12104, and gets twice as long. Without the hand,
/// the deck would have played 23000 more frames of it at 40000: two laps of 9600, and it would be 6000 after the start. The
/// ghost minus whole laps would be 1200 after the start.
fn after_double_the_hand_returns_to_the_part_that_was_playing(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 60_000)
        .press(10_000, Press::LoopBeats(1.0))
        .press(17_000, Press::LoopDouble)
        .press(50_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 20_000, 40_000));
    place_is(&played, 17_001, 12_105.0);
    ghost_is(&played, 40_000, line(40_000));
    place_is(&played, 40_001, 15_905.0);
    is_the_file(&played.sound, 40_000 + SHORT, 43_600 - LAP, &sound, 15_904 + SHORT);
    // Exit still goes to the ghost.
    is_the_file(&played.sound, 50_000 + SHORT, 60_000, &sound, 49_904 + SHORT);
}

/// The same loop, and the new size comes during the pause: in the middle of a lap, or 300 frames before its end. The place
/// in the loop makes no sound, so it has no blend there and stays in its lap.
fn after_double_play_returns_to_the_part_that_was_playing(play: Play) {
    let (sound, track) = notes(100_000);
    for double in [17_000, 19_300] {
        let script = slipping(track.clone(), 60_000)
            .press(10_000, Press::LoopBeats(1.0))
            .press(16_500, Press::Play)
            .press(double, Press::LoopDouble)
            .press(40_000, Press::Play);
        let played = play(R, &script);
        ghost_is(&played, 40_000, line(40_000));
        place_is(&played, 41_000, 16_904.0);
        is_the_file(&played.sound, 40_000 + S, 43_600 - LAP, &sound, 16_000);
    }
}

// Rules 28, 34, 36, 72, 74 and 85, as they were made clear in steps 2 to 4.

/// How many beats the loop has, and how long it is, just before output frame `n`.
#[track_caller]
fn loop_is(played: &deck_bench::run::Recording, n: u64, start: u64, length: f64, beats: f64) {
    let status = before(played, n);
    let on = status.looping.unwrap_or_else(|| panic!("no loop just before output frame {n}"));
    assert_eq!(on.start, start, "the start just before output frame {n}");
    assert!((on.length - length).abs() < 1e-6, "just before output frame {n} the loop is {} long", on.length);
    let near = status.loop_beats.is_some_and(|got| (got - beats).abs() < 1e-6);
    assert!(near, "just before output frame {n} the loop has {:?} beats, and should have {beats}", status.loop_beats);
}

/// The start was marked before quantize was on, at 10004. Loop out comes at 20004, and two beats after the start is 19604.
fn a_slip_loop_can_start_between_two_beats(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 60_000)
        .press(10_100, Press::LoopIn)
        .press(15_000, Press::Quantize(true))
        .press(20_100, Press::LoopOut)
        .press(30_000, Press::LoopHalve)
        .press(33_000, Press::LoopHalve)
        .press(45_000, Press::LoopExit);
    let played = play(R, &still_hand(script, 1, 35_000, 40_000));
    loop_is(&played, 20_101, 10_004, 9_600.0, 2.0);
    place_is(&played, 21_000, 11_304.0);
    // At 29904 it is two laps and 700 after the start. The first half is long enough for that.
    loop_is(&played, 30_001, 10_004, 4_800.0, 1.0);
    place_is(&played, 30_001, 10_705.0);
    // 3700 after the start is behind the half beat: one lap, and 1300.
    loop_is(&played, 33_001, 10_004, 2_400.0, 0.5);
    place_is(&played, 33_001, 11_305.0);
    is_the_file(&played.sound, 33_000 + SHORT, 34_100 - LAP, &sound, 11_304 + SHORT);
    // The laps begin at 34100 and every 2400 after it, also under the hand.
    place_is(&played, 40_001, 11_105.0);
    for n in [20_101, 30_001, 33_001, 38_000, 45_000] {
        ghost_is(&played, n, line(n));
    }
    no_ghost(&played, 45_001, 60_000);
    is_the_file(&played.sound, 45_000 + SHORT, 60_000, &sound, 44_904 + SHORT);
}

/// The start is at 22000, in the middle of a beat of 4000. From 24000 on, a beat is 5000 frames long.
fn a_slip_loop_between_two_beats_follows_live_drums(play: Play) {
    let (sound, track) = uneven();
    let script = slipping(track, 60_000)
        .press(22_096, Press::LoopIn)
        .press(22_096, Press::Quantize(true))
        .press(26_696, Press::LoopOut)
        .press(28_000, Press::LoopHalve)
        .press(29_000, Press::LoopDouble)
        .press(29_100, Press::LoopDouble)
        .press(36_000, Press::LoopExit);
    let played = play(R, &script);
    loop_is(&played, 26_697, 22_000, 4_500.0, 1.0);
    loop_is(&played, 28_001, 22_000, 2_000.0, 0.5);
    place_is(&played, 28_001, 23_405.0);
    loop_is(&played, 29_001, 22_000, 4_500.0, 1.0);
    loop_is(&played, 29_101, 22_000, 9_500.0, 2.0);
    // One lap of 4500 and one of 2000 have gone.
    place_is(&played, 35_000, 28_404.0);
    ghost_is(&played, 36_000, line(36_000));
    is_the_file(&played.sound, 36_000 + SHORT, 60_000, &sound, 35_904 + SHORT);
}

/// The start is at 26000 and the track ends at 40000. At 39000, three beats would be nearest, but they end at 40400.
fn loop_out_near_the_end_takes_fewer_beats(play: Play) {
    let (sound, track) = notes(40_000);
    let script = slipping(track, 70_000)
        .press(26_096, Press::LoopIn)
        .press(26_096, Press::Quantize(true))
        .press(39_096, Press::LoopOut);
    let played = play(R, &script.clone().press(60_000, Press::LoopExit));
    loop_is(&played, 39_097, 26_000, 9_600.0, 2.0);
    place_is(&played, 40_000, 30_304.0);
    is_the_file(&played.sound, 45_296, 54_896 - LAP, &sound, 26_000);
    // The ghost is past the end by then.
    ghost_is(&played, 60_000, 40_000.0);
    state_is(&played, 60_000, State::Playing);
    state_is(&played, 60_001, State::Paused);
    place_is(&played, 60_001, 40_000.0);
    // A pause returns into the loop too. At 60000 it is three laps and 5104 after the start.
    let played = play(R, &script.press(50_000, Press::Play).press(60_000, Press::Play));
    place_is(&played, 61_000, 26_000.0 + 6_104.0);
    is_the_file(&played.sound, 60_000 + S, 64_496 - LAP, &sound, 31_200);
}

/// One beat after 36000 is past the end of the track. The start stays marked, and nothing begins.
fn loop_out_without_room_for_one_beat_does_nothing(play: Play) {
    let (sound, track) = notes(40_000);
    let script = slipping(track, 50_000)
        .press(36_096, Press::LoopIn)
        .press(36_096, Press::Quantize(true))
        .press(39_096, Press::LoopOut);
    let played = play(R, &script);
    slip_is(&played, 39_097, true);
    no_ghost(&played, 1, 50_000);
    let status = before(&played, 39_097);
    assert_eq!((status.looping, status.mark), (None, Some(36_000)));
    is_the_file(&played.sound, S, 40_096, &sound, 0);
    state_is(&played, 40_097, State::Paused);
}

/// The beats lie on three quarters of a frame, and the last one at 38400.75. The start is rounded to 28801, so the loop ends
/// at 38401, one frame after the track. The deck goes round, and doesn't stop at the end (rule 36).
fn a_slip_loop_goes_round_a_part_of_a_frame_after_the_track(play: Play) {
    let sound = soft_low_notes(R, 38_400);
    let track = load_with(R, &sound, Beats::new((0..9).map(|beat| f64::from(beat) * 4_800.0 + 0.75)));
    let script = slipping(track, 60_000)
        .press(1_000, Press::Quantize(true))
        .press(28_996, Press::LoopIn)
        .press(38_096, Press::LoopOut);
    // In the first lap, the pause comes when one frame of silence is left.
    let paused = script.clone().press(38_496, Press::Play);
    let played = play(R, &script);
    loop_is(&played, 38_097, 28_801, 9_600.0, 2.0);
    place_is(&played, 38_496, 38_400.0);
    place_is(&played, 38_497, 28_801.0);
    is_the_file(&played.sound, 38_497, 48_097 - LAP, &sound, 28_801);
    ghost_is(&played, 50_000, 38_400.0);
    state_is(&played, 60_000, State::Playing);
    // Rule 10: never past the last frame.
    let played = play(R, &paused);
    state_is(&played, 38_497, State::Paused);
    place_is(&played, 38_497, 38_399.0);
}

/// The loop goes from 9600 to 19200. The pause is at 18500, so the nearest beat is the one at its end.
fn cue_near_the_end_of_a_slip_loop_goes_to_its_start(play: Play) {
    let (_, track) = notes(100_000);
    let script = slipping(track, 40_000)
        .press(10_000, Press::Quantize(true))
        .press(10_000, Press::LoopBeats(2.0))
        .press(18_596, Press::Play)
        .press(25_000, Press::CueDown);
    let played = play(R, &script);
    place_is(&played, 25_000, 18_500.0);
    ghost_is(&played, 25_000, line(25_000));
    no_ghost(&played, 25_001, 40_000);
    assert_eq!(before(&played, 25_001).cue, 9_600);
    place_is(&played, 25_001, 9_600.0);
    loop_is(&played, 40_000, 9_600, 9_600.0, 2.0);
}

/// The edge pushes at a steady 10%. The sound of the pause goes on at 1.1 times the speed while it falls.
fn a_pause_keeps_the_nudge_in_the_sound_that_falls(play: Play) {
    let (sound, track) = notes(100_000);
    let script = push(slipping(track, 60_000), R, 20_000, 24_000, 0.0, 0.05).press(30_000, Press::Play);
    let played = play(R, &script);
    let from = before(&played, 30_000).position;
    assert!(from > line(30_000) + 500.0, "the edge moved nothing: {from}");
    for k in 0..F {
        let down = 1.0 - f64::from(rise(F as usize)[k as usize]);
        let new = between(&sound, from + 1.1 * k as f64).map(|side| side * down);
        close(played.sound[30_000 + k as usize], new, 30_000 + k);
    }
    // The ghost takes the rest of the push: 2400 frames in all.
    ghost_is(&played, 55_000, line(55_000) + 2_400.0);
}

/// Rule 72: at the frame of a start there is no old sound, so nothing blends.
fn exit_at_the_frame_of_play_starts_at_the_ghost(play: Play) {
    let (sound, track) = notes(100_000);
    let script = looped(slipping(track, 60_000))
        .press(30_000, Press::Play)
        .press(40_000, Press::Play)
        .press(40_000, Press::LoopExit);
    let played = play(R, &script);
    no_ghost(&played, 40_001, 60_000);
    for k in 0..S {
        let wanted = sound[39_904 + k as usize].map(|side| f64::from(side) * up(k));
        close(played.sound[40_000 + k as usize], wanted, 40_000 + k);
    }
    place_is(&played, 40_001, 40_000.0);
    is_the_file(&played.sound, 40_000 + S, 60_000, &sound, 40_000);
}

// A hand that still moves when it lets go, rules 57, 59, 65, 88 and 91.

/// `gap` and `smooth` of the trackpad, in output frames.
const GAP: f64 = Wheel::TRACKPAD.gap * R as f64 / 1000.0;
const SMOOTH: f64 = Wheel::TRACKPAD.smooth * R as f64 / 1000.0;
/// Rule 57: the speed of a hand that let go while it moved ends over 20 ms.
const REST: f64 = 0.020 * R as f64;
/// From the release of the trackpad until both parts are there.
const BOTH: u64 = (GAP + REST) as u64;
/// The first hand of these tests comes and goes here.
const COMES: u64 = 20_000;
const GOES: u64 = 30_000;

/// The place just before output frame `n`, for a hand that moved at `speed` from `COMES` to `GOES`, when both parts are
/// there. `core::soft` has half its size on average.
fn after_both(speed: f64, n: u64) -> f64 {
    let part = speed.abs().min(1.0);
    // Under the curve of a speed that ends over `REST` and not over `SMOOTH`, there is that much more.
    let hand = speed * ((GOES - COMES) as f64 + (REST - SMOOTH) / 2.0);
    let touch = F as f64 / 2.0;
    let first = (1.0 - part) * ((n - GOES) as f64 - F as f64 / 2.0);
    let second = part * ((n - GOES) as f64 - GAP - REST / 2.0);
    line(COMES) + hand + touch + first + second
}

fn the_speed_comes_back_in_two_parts(play: Play) {
    let (_, track) = notes(150_000);
    for speed in [0.0, 0.25, 0.5, 1.0, 1.5, 3.0, -0.25, -1.0, -1.5] {
        let played = play(R, &moved_hand(playing(track.clone(), 40_000), 1, COMES, GOES, speed));
        for n in [GOES + BOTH, 35_000, 40_000] {
            place_is(&played, n, after_both(speed, n));
        }
        // The track follows the hand until its speed is gone, but a still hand has none.
        let free = GOES + if speed == 0.0 { F } else { BOTH };
        assert!(before(&played, free - 1).hand && !before(&played, free).hand, "speed {speed}: the release ends wrong");
        // The speed stays between the one of the hand and the one of the deck.
        for n in GOES..40_000 {
            let now = before(&played, n).speed;
            let inside = now > speed.min(1.0) - 1e-6 && now < speed.max(1.0) + 1e-6;
            assert!(inside, "speed {speed}: just before output frame {n} the track goes at {now}");
        }
    }
}

/// Rule 88. Slip comes on during the release, and the pause comes in the first part, between the two, and in the second.
fn the_ghost_takes_both_parts_of_a_release_along(play: Play) {
    let (_, track) = notes(150_000);
    for speed in [0.5, 1.0, 2.5, -0.5] {
        let common = moved_hand(playing(track.clone(), 40_000), 1, COMES, GOES, speed);
        for at in [GOES + 100, GOES + 600, GOES + (GAP + REST / 2.0) as u64] {
            let played = play(R, &common.clone().press(GOES + 10, Press::Slip(true)).press(at, Press::Play));
            state_is(&played, at + 1, State::Paused);
            for n in [GOES + BOTH, 40_000] {
                ghost_is(&played, n, after_both(speed, n));
            }
        }
    }
}

/// A second hand comes 300 output frames after the release, or in the middle of the second part, and stands still.
fn a_touch_takes_both_parts_of_a_release_away(play: Play) {
    let (_, track) = notes(150_000);
    let speed = 0.5;
    let hand = speed * ((GOES - COMES) as f64 + (REST - SMOOTH) / 2.0);
    for after in [300, (GAP + REST / 2.0) as u64] {
        let script =
            moved_hand(playing(track.clone(), 40_000), 1, COMES, GOES, speed).press(GOES + 10, Press::Slip(true));
        let played = play(R, &still_hand(script, 2, GOES + after, 38_000));
        // The first part comes, and goes along the same curve `after` frames later.
        let first = (1.0 - speed) * after as f64;
        // The second part, multiplied by the touch. It has no corner, so the sum over the frames is its surface.
        let there = |k: u64| soft((k as f64 - GAP) / REST) * (1.0 - soft((k as f64 - after as f64) / F as f64));
        let second = speed * (0..after + F).map(there).sum::<f64>();
        place_is(&played, 37_000, line(COMES) + hand + F as f64 / 2.0 + first + second);
        assert!(before(&played, 37_000).speed.abs() < 1e-6, "the track moves under a still hand");
        // Rule 88: the ghost has never felt this hand. Rule 91: the deck goes back to it.
        ghost_is(&played, 37_000, after_both(speed, 37_000));
        place_is(&played, 40_000, after_both(speed, 40_000));
    }
}

/// Rule 59: a hand that lets go without having moved, while the glide of an earlier one goes on, counts with 20 ms too.
fn a_quick_still_hand_lets_go_as_slowly_as_the_one_before(play: Play) {
    let (_, track) = notes(150_000);
    let (gap, smooth) = (Wheel::JOG.gap * R as f64 / 1000.0, Wheel::JOG.smooth * R as f64 / 1000.0);
    let speed = 0.5;
    let mut script = playing(track, 40_000).on_wheel(Wheel::JOG);
    for n in (COMES..GOES).step_by(40) {
        script = script.hand(n, 1, speed * (n - COMES) as f64 / f64::from(R));
    }
    script = script.release(GOES, 1, speed * (GOES - COMES) as f64 / f64::from(R));
    // The second hand comes 100 output frames after the release, and stays for 200.
    let played = play(R, &script.hand(GOES + 100, 2, 0.0).release(GOES + 300, 2, 0.0));
    let hand = speed * ((GOES - COMES) as f64 + (REST - smooth) / 2.0);
    let first = (1.0 - speed) * 100.0;
    let there = |k: u64| soft((k as f64 - gap) / REST) * (1.0 - soft((k as f64 - 100.0) / F as f64));
    let second = speed * (0..100 + F).map(there).sum::<f64>();
    // `gap` after its release, the glide of the first hand is 300 of its 960 frames old.
    let part = speed * (1.0 - soft(300.0 / REST));
    let since = 40_000.0 - (GOES + 300) as f64;
    let back = (1.0 - part) * (since - F as f64 / 2.0) + part * (since - gap - REST / 2.0);
    place_is(&played, 40_000, line(COMES) + hand + F as f64 / 2.0 + first + second + back);
}

/// Rule 65: the last move counts, in the straight line of rule 41, and it begins when both parts are there. It is the same
/// for the deck and for a ghost that begins in the second part.
fn a_move_of_the_tempo_waits_for_both_parts(play: Play) {
    let (_, track) = notes(150_000);
    let from = GOES + BOTH;
    for speed in [0.5, 2.0] {
        let script = moved_hand(playing(track.clone(), 40_000), 1, COMES, GOES, speed)
            .press(GOES + 900, Press::Tempo(0.16))
            .press(GOES + 1_000, Press::Tempo(0.08));
        let wanted = after_both(speed, from) + 1.04 * F as f64 + 1.08 * (40_000 - from - F) as f64;
        let played = play(R, &script);
        place_is(&played, from, after_both(speed, from));
        place_is(&played, 40_000, wanted);
        let paused = script.press(GOES + 1_100, Press::Slip(true)).press(GOES + 1_200, Press::Play);
        ghost_is(&play(R, &paused), 40_000, wanted);
    }
}

/// Rule 91: with a ghost, only the old sound keeps the speed of the hand.
fn a_hand_that_still_moves_returns_at_full_speed(play: Play) {
    let (_, track) = notes(150_000);
    for speed in [0.5, 1.0, 2.5, -0.5] {
        let played = play(R, &moved_hand(slipping(track.clone(), 40_000), 1, COMES, GOES, speed));
        for n in [GOES + 1, GOES + 300, GOES + BOTH, 40_000] {
            place_is(&played, n, line(n));
            let status = before(&played, n);
            assert!(!status.hand && (status.speed - 1.0).abs() < 1e-9, "just before output frame {n}: {status:?}");
        }
    }
}

/// The tests above catch the mistakes that they are about.
#[test]
fn the_new_rules_catch_their_mistakes() {
    let two_blends: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::TwoBlends)).play(script);
    let from_ghost: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::LoopFromGhost)).play(script);
    let like_deck: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::GhostJumpsLikeDeck)).play(script);
    let ends_on_beat: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::EndsOnBeat)).play(script);
    let cuts: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::CutsAtTheEnd)).play(script);
    let stops: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::StopsInTheLastFrame)).play(script);
    let no_nudge: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::FallsWithoutNudge)).play(script);
    let blends: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::BlendsAtTheStart)).play(script);
    let one_part: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::ReturnsInOnePart)).play(script);
    let early: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::SecondPartTooEarly)).play(script);
    let forwards: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::OnlyForwards)).play(script);
    let more: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::MoreThanAll)).play(script);
    let under_hand: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::TouchForgetsSecondPart)).play(script);
    let ghost_forgets: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::GhostForgetsSecondPart)).play(script);
    let tempo_early: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::TempoAfterFirstPart)).play(script);
    let slow_return: Play = |rate, script| SlipDeck::new(rate, Some(Mistake::SlipReturnsInTwoParts)).play(script);
    let cases: [(fn(Play), Play); 19] = [
        (a_slip_loop_can_start_between_two_beats, ends_on_beat),
        (a_slip_loop_between_two_beats_follows_live_drums, ends_on_beat),
        (loop_out_near_the_end_takes_fewer_beats, cuts),
        (loop_out_without_room_for_one_beat_does_nothing, cuts),
        (a_slip_loop_goes_round_a_part_of_a_frame_after_the_track, stops),
        (a_pause_keeps_the_nudge_in_the_sound_that_falls, no_nudge),
        (exit_at_the_frame_of_play_starts_at_the_ghost, blends),
        (a_return_just_before_the_next_lap_goes_straight_to_it, two_blends),
        (after_double_the_hand_returns_to_the_part_that_was_playing, from_ghost),
        (after_double_play_returns_to_the_part_that_was_playing, from_ghost),
        (the_ghost_jumps_by_its_own_beats, like_deck),
        (the_speed_comes_back_in_two_parts, one_part),
        (the_speed_comes_back_in_two_parts, early),
        (the_speed_comes_back_in_two_parts, forwards),
        (the_speed_comes_back_in_two_parts, more),
        (a_touch_takes_both_parts_of_a_release_away, under_hand),
        (the_ghost_takes_both_parts_of_a_release_along, ghost_forgets),
        (a_move_of_the_tempo_waits_for_both_parts, tempo_early),
        (a_hand_that_still_moves_returns_at_full_speed, slow_return),
    ];
    for (i, (test, wrong)) in cases.into_iter().enumerate() {
        assert!(std::panic::catch_unwind(|| test(wrong)).is_err(), "nobody notices the mistake of case {i}");
    }
}
