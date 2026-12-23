//! The edge cases of slip: the row "Slip" of `engine/SPEC.md`, and the places where two things happen at once.
//!
//! Most of them run on the reference deck too. It has no decoder, no blocks and no late reports, so those tests first look
//! at what it can show: the same script without the hole, or with the release where it counts.

mod slip_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Recording, Script, run, run_with};
use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, LOOP_LONG_MS, Loaded, Press, SILENCE, State, Track, Wheel, blend_at,
};
use slip_reference::SlipDeck;
use slip_reference::plan::{difference, wanted};
use slip_reference::tools::*;
use std::sync::Arc;

on_both_slip_decks! {
    a_touch_and_its_release_at_one_frame_change_nothing,
    a_loop_that_begins_and_ends_at_one_frame_changes_nothing,
    a_backspin_that_goes_on_after_the_hand_has_left,
    reports_after_the_release_move_nothing,
    a_quick_touch_in_the_glide_of_a_hand_from_before_slip,
    a_quick_pause_after_play_in_the_glide_of_a_hand_from_before_slip,
    exit_and_pause_at_one_frame,
    a_pause_meant_for_before_a_return_finds_its_starting_point,
    pause_and_exit_at_the_frame_where_a_lap_begins,
    slip_switched_at_the_frame_of_an_action,
    a_return_during_the_blend_of_a_return,
    a_return_during_the_blend_of_a_loop,
    slip_switched_fifty_times_in_a_loop,
    slip_right_after_a_load,
    a_return_to_the_last_frames_of_the_track,
    a_ghost_moved_out_of_the_track_and_back,
    a_short_loop_goes_back_to_the_ghost,
    a_new_card_during_a_slip_loop,
    a_new_card_during_a_slip_pause,
    every_button_at_the_frame_of_everything_else,
}

// Two things at the same frame.

fn a_touch_and_its_release_at_one_frame_change_nothing(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 40_000).hand(20_000, 1, 0.0).release(20_000, 1, 0.0);
    let played = play(R, &script);
    slip_is(&played, 20_001, true);
    no_ghost(&played, 1, 40_000);
    place_is(&played, 20_001, line(20_001));
    // The sound under the hand falls in the blend of the return, like after any other touch.
    is_the_file(&played.sound, S, 20_000, &sound, 0);
    is_the_file(&played.sound, 20_000 + SHORT, 40_000, &sound, 19_904 + SHORT);
    let click = measure::click(&played.sound[10_000..30_000], R);
    assert!(click.db < -80.0, "a click of {:.1} dB", click.db);
}

fn a_loop_that_begins_and_ends_at_one_frame_changes_nothing(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track, 40_000).press(20_000, Press::LoopBeats(1.0)).press(20_000, Press::LoopExit);
    let played = play(R, &script);
    slip_is(&played, 20_001, true);
    no_ghost(&played, 1, 40_000);
    is_the_file(&played.sound, S, 40_000, &sound, 0);
}

/// Exit, then Pause: the return comes first, and the pause is a new action. It stops at the ghost.
fn exit_and_pause_at_one_frame(play: Play) {
    let (_, track) = notes(100_000);
    let script = looped(slipping(track, 60_000)).press(50_000, Press::LoopExit).press(50_000, Press::Play);
    let played = play(R, &script);
    state_is(&played, 50_001, State::Paused);
    place_is(&played, 50_001, 49_904.0);
    ghost_is(&played, 55_000, line(55_000));
    // Pause, then Exit: the loop is left without a return, and Play comes back to the ghost.
    let (_, track) = notes(100_000);
    let script = looped(slipping(track, 60_000)).press(50_000, Press::Play).press(50_000, Press::LoopExit);
    let played = play(R, &script.press(55_000, Press::Play));
    // 49904 is 40000 after the start: 4 laps, and 1600.
    place_is(&played, 54_000, 11_504.0);
    ghost_is(&played, 55_000, line(55_000));
    place_is(&played, 58_000, line(58_000));
}

/// Play returns at output frame 30000, and its starting point is track frame 30000. A hand or a loop comes and goes inside the
/// 2 ms of that start. A Pause that heard a moment before the end of the start still finds the starting point (rules 10 and
/// 73).
fn a_pause_meant_for_before_a_return_finds_its_starting_point(play: Play) {
    let (_, track) = notes(100_000);
    let common = slipping(track, 32_000).press(20_000, Press::Play).press(30_000, Press::Play);
    let looped = common.clone().press(30_020, Press::LoopBeats(1.0)).press(30_040, Press::LoopExit);
    let touched = still_hand(common.clone(), 1, 30_000, 30_040);
    for (name, script) in [("nothing", common), ("a loop", looped), ("a hand", touched)] {
        let place = before(&play(R, &script.press_heard(30_400, 29_950, Press::Play)), 30_401).position;
        assert!(place == 30_000.0, "with {name} in the start, the deck is paused at {place}");
    }
}

/// A loop from before slip. Its second lap begins at output frame 29200, so the deck is at the start of the loop there. The
/// ghost begins at that place (rule 88), and Exit lets it out from there (rule 89).
fn pause_and_exit_at_the_frame_where_a_lap_begins(play: Play) {
    let (_, track) = notes(100_000);
    let common = looped(playing(track, 40_000)).press(25_000, Press::Slip(true));
    for at in [29_199, 29_200, 29_201] {
        let played = play(R, &common.clone().press(at, Press::Play).press(at, Press::LoopExit));
        let place = if at < 29_200 { 19_503.0 } else { (9_904 + at - 29_200) as f64 };
        place_is(&played, at, place);
        for n in [at + 1, 35_000] {
            ghost_is(&played, n, place + (n - at) as f64);
        }
    }
}

fn slip_switched_at_the_frame_of_an_action(play: Play) {
    let (_, track) = notes(100_000);
    // Presses come before the hand, in both directions.
    let script = playing(track.clone(), 60_000).press(20_000, Press::Slip(true)).press(30_000, Press::Slip(false));
    let played = play(R, &still_hand(script, 1, 20_000, 30_000));
    ghost_is(&played, 25_000, line(25_000));
    no_ghost(&played, 30_001, 60_000);
    place_is(&played, 40_000, line(40_000) - 10_000.0);
    // Two presses count in their order.
    for slip_first in [true, false] {
        let mut order = [Press::Slip(true), Press::LoopBeats(1.0)];
        if !slip_first {
            order.reverse();
        }
        let [one, two] = order;
        let played = play(R, &playing(track.clone(), 30_000).press(20_000, one).press(20_000, two));
        slip_is(&played, 20_001, true);
        assert!(before(&played, 20_001).looping.is_some());
        assert_eq!(before(&played, 20_001).ghost.is_some(), slip_first);
    }
}

// The hand.

/// The hand throws the track backwards at six times the speed and leaves. Its movement goes on for more than 20 ms, but not
/// in the new sound.
fn a_backspin_that_goes_on_after_the_hand_has_left(play: Play) {
    let (sound, track) = notes(200_000);
    let played = play(R, &moved_hand(slipping(track, 120_000), 1, 90_000, 100_000, -6.0));
    assert!(before(&played, 100_000).position < 50_000.0);
    place_is(&played, 100_001, line(100_001));
    is_the_file(&played.sound, 100_000 + SHORT, 120_000, &sound, 99_904 + SHORT);
}

/// The first hand came before slip, so it is no action, and its release goes on for 10 ms. The second one touches and lets go
/// inside that time. The ghost takes the rest of the first release along (rule 88), so the deck is free when that is over,
/// and not later: from then on it takes the nudge, like a deck that was never touched a second time.
fn a_quick_touch_in_the_glide_of_a_hand_from_before_slip(play: Play) {
    let (_, track) = notes(100_000);
    let script = still_hand(playing(track, 50_000), 1, 20_000, 30_000).press(25_000, Press::Slip(true));
    let common = push(script, R, 28_000, 9_600, 0.0, 0.05);
    let plain = play(R, &common);
    let touched = play(R, &together(&common, still_hand(Script::new(0), 2, 30_000 + F - 20, 30_000 + F - 10)));
    for n in [30_000 + F + 1, 30_000 + F + SHORT, 40_000] {
        let free = |played: &Recording| !before(played, n).hand;
        assert!(free(&plain), "without the second touch, the track still follows a hand before output frame {n}");
        assert!(free(&touched), "the track still follows a hand just before output frame {n}");
        place_is(&touched, n, before(&plain, n).position);
    }
}

/// The same first hand. Pause and Play come while its release goes on, so the ghost still speeds up. Play is a start all the
/// same: until its starting point is heard, that point is the position, and a Pause finds it (rules 10, 11, 73 and 90).
fn a_quick_pause_after_play_in_the_glide_of_a_hand_from_before_slip(play: Play) {
    let (_, track) = notes(100_000);
    let common = still_hand(playing(track, 40_000), 1, 20_000, 30_000).press(25_000, Press::Slip(true));
    let from = before(&play(R, &common), 30_200 + S).position;
    let returned = common.press(30_100, Press::Play).press(30_200, Press::Play);
    for (at, heard) in [(30_240, 30_240), (30_400, 30_240), (30_400, 30_050)] {
        let played = play(R, &returned.clone().press_heard(at, heard, Press::Play));
        state_is(&played, at + 1, State::Paused);
        place_is(&played, at + 1, (from + 0.5).floor());
    }
    place_is(&play(R, &returned), 30_240, from);
}

fn reports_after_the_release_move_nothing(play: Play) {
    let (sound, track) = notes(100_000);
    let script = moved_hand(slipping(track, 60_000), 1, 20_000, 30_000, 1.5)
        .hand(30_010, 1, 0.5)
        .release(30_020, 1, 0.6)
        .hand(30_400, 1, 0.9)
        .release(35_000, 1, 2.0);
    let played = play(R, &script);
    ghost_is(&played, 30_000, line(30_000));
    no_ghost(&played, 30_001, 60_000);
    is_the_file(&played.sound, 30_000 + SHORT, 60_000, &sound, 29_904 + SHORT);
}

// A return while another blend goes on (rule 72): one more blend, straight to where the deck is by then.

fn a_return_during_the_blend_of_a_return(play: Play) {
    let (sound, track) = notes(100_000);
    let script = still_hand(slipping(track, 60_000), 1, 20_000, 30_000);
    let mut script = script;
    for touch in 2..=4 {
        // Three hands that come and go within the 5 ms of the first blend.
        script = still_hand(script, touch, 30_000 + 50 * (touch - 1), 30_020 + 50 * (touch - 1));
    }
    let played = play(R, &script);
    slip_is(&played, 100, true);
    no_ghost(&played, 30_171, 60_000);
    place_is(&played, 30_200, line(30_200));
    is_the_file(&played.sound, 30_000 + 2 * SHORT, 60_000, &sound, 29_904 + 2 * SHORT);
}

fn a_return_during_the_blend_of_a_loop(play: Play) {
    let (sound, track) = notes(100_000);
    // The jump of the loop is at 29200, and its blend comes before it.
    for back in [29_200 - LAP + 10, 29_200 - LAP / 2, 29_000, 29_199] {
        let played = play(R, &looped(slipping(track.clone(), 60_000)).press(back, Press::LoopExit));
        ghost_is(&played, back, line(back));
        place_is(&played, back + 1, line(back + 1));
        is_the_file(&played.sound, 29_200 + SHORT, 60_000, &sound, 29_104 + SHORT);
    }
}

/// Rules 31 and 72: the length that is set counts for the jumps of a loop, and a return always takes 5 ms.
fn returns_at_each_length_of_the_blend(play: impl Fn(f64, &Script) -> Recording) {
    let (sound, track) = notes(100_000);
    for ms in [5.0, 10.0, LOOP_LONG_MS] {
        let frames = (ms * f64::from(R) / 1000.0) as u64;
        let common = looped(slipping(track.clone(), 60_000));
        // The jumps are at 29200 and 38800. A hand comes back long before the second one.
        let script = still_hand(common.clone(), 1, 30_000, 33_000).press(45_000, Press::LoopExit);
        let played = play(ms, &script);
        is_the_file(&played.sound, 33_000 + SHORT, 38_800 - frames, &sound, 13_704 + SHORT);
        for k in [1, frames / 4, frames / 2, frames - 1] {
            let n = 38_800 - frames + k;
            let [old, new] = blend_at(k as usize, frames as usize).map(f64::from);
            let places = [19_504 - frames + k, 9_904 - frames + k].map(|place| sound[place as usize]);
            let wanted = [0, 1].map(|side| old * f64::from(places[0][side]) + new * f64::from(places[1][side]));
            close(played.sound[n as usize], wanted, n);
        }
        is_the_file(&played.sound, 38_800, 45_000, &sound, 9_904);
        is_the_file(&played.sound, 45_000 + SHORT, 60_000, &sound, 44_904 + SHORT);
        // Exit in the blend: it goes on to the jump, and the return comes after it.
        for back in [29_200 - frames + 10, 29_200 - frames / 2, 29_199] {
            let played = play(ms, &common.clone().press(back, Press::LoopExit));
            place_is(&played, back + 1, line(back + 1));
            is_the_file(&played.sound, 29_200 + SHORT, 60_000, &sound, 29_104 + SHORT);
        }
    }
}

#[test]
fn returns_at_each_length_of_the_blend_on_the_reference() {
    returns_at_each_length_of_the_blend(|ms, script| {
        let mut deck = SlipDeck::new(R, None);
        deck.loop_blend = ms;
        deck.play(script)
    });
}

#[test]
fn returns_at_each_length_of_the_blend_on_the_real_deck() {
    returns_at_each_length_of_the_blend(|ms, script| {
        let mut deck = Engine::new(R);
        deck.set_loop_blend(ms);
        run(&mut deck, script, &Blocks::Same(1))
    });
}

fn slip_switched_fifty_times_in_a_loop(play: Play) {
    let (_, track) = notes(100_000);
    let plain = looped(playing(track, 80_000));
    let mut script = plain.clone();
    for i in 0..51 {
        script = script.press(25_000 + 900 * i, Press::Slip(i % 2 == 0));
    }
    let played = play(R, &script);
    slip_is(&played, 80_000, true);
    no_ghost(&played, 1, 80_000);
    assert!(played.sound == play(R, &plain).sound);
}

fn slip_right_after_a_load(play: Play) {
    let (sound, track) = notes(100_000);
    let script = playing(track.clone(), 60_000)
        .press(20_000, track)
        .press(20_000, Press::Slip(true))
        .press(20_000, Press::Play)
        .press(20_300, Press::Play)
        .press(40_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 30_000, 30_000.0 - 20_096.0);
    is_the_file(&played.sound, 40_000 + S, 60_000, &sound, 20_000);
}

// The ends of the track.

fn a_return_to_the_last_frames_of_the_track(play: Play) {
    let (_, track) = notes(40_000);
    // At output frame 40095 the ghost is on the last frame of the track, and at 40096 it is at the end.
    for (back, plays) in [(40_094, true), (40_095, true), (40_096, false), (40_097, false)] {
        let played = play(R, &still_hand(slipping(track.clone(), 45_000), 1, 20_000, back));
        ghost_is(&played, back, line(back).min(40_000.0));
        // The state is looked at one frame later, when a deck on the last frame has come to the end too.
        let playing = back + 1 < 40_096;
        assert_eq!(before(&played, back + 1).state == State::Playing, playing && plays, "back at {back}");
        state_is(&played, 40_098, State::Paused);
        place_is(&played, 40_098, 40_000.0);
        no_ghost(&played, back + 1, 45_000);
        silent(&played.sound, back + F + SHORT, 45_000);
    }
}

/// Rules 63, 80, 89 and 92: past the end, the real place of the ghost counts, not the one that `Status` shows. Before the
/// first frame there is no such place: a jump takes the ghost at most to frame 0.
fn a_ghost_moved_out_of_the_track_and_back(play: Play) {
    let (sound, track) = notes(100_000);
    let script = slipping(track.clone(), 160_000)
        .press(50_000, Press::Play)
        .press(120_000, Press::Jump(-10.0))
        .press(130_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 120_000, 100_000.0);
    ghost_is(&played, 120_001, line(120_001) - 48_000.0);
    is_the_file(&played.sound, 130_000 + S, 148_000, &sound, 82_000);
    // The hand leaves the paused deck far ahead of the ghost, so the ghost can't jump as far back as the deck.
    let mut script = slipping(track, 60_000).press(5_000, Press::Play);
    for k in 0..=25 {
        script = script.hand(6_000 + 384 * k, 1, 0.04 * k as f64);
    }
    let script = script.release(18_000, 1, 1.0).press(25_000, Press::Jump(-6.0)).press(26_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 25_000, line(25_000));
    ghost_is(&played, 25_001, 1.0);
    is_the_file(&played.sound, 26_000 + S, 60_000, &sound, 1_000 + S);
}

fn a_short_loop_goes_back_to_the_ghost(play: Play) {
    let (sound, track) = notes(100_000);
    // An eighth of a beat: 600 frames, 12.5 ms. Half of it is longer than the blend of the return.
    let script = slipping(track, 60_000).press(20_096, Press::LoopBeats(0.125)).press(40_000, Press::LoopExit);
    let played = play(R, &script);
    ghost_is(&played, 40_000, line(40_000));
    is_the_file(&played.sound, 40_000 + 2 * 300, 60_000, &sound, 39_904 + 600);
}

// Another sound card (rules 26, 38 and 93).

/// The deck begins again from its place, and so does the ghost. If the ghost didn't wait for the 2 ms of that start, the
/// two would no longer be whole laps apart.
fn a_new_card_during_a_slip_loop(play: Play) {
    let (_, track) = notes(150_000);
    let script = looped(slipping(track, 70_000)).rate(40_000, 44_100).press(60_000, Press::LoopExit);
    let played = play(R, &script);
    ghost_is(&played, 40_000, 39_904.0);
    let ratio = 48_000.0 / 44_100.0;
    for n in [40_200, 50_000, 60_000] {
        let status = before(&played, n);
        let ghost = status.ghost.expect("a ghost");
        // 2 ms are 88 frames here. The place of the ghost can be rounded to a whole frame at the change.
        let wanted = 39_904.0 + (n - 40_088) as f64 * ratio;
        assert!((ghost - wanted).abs() < 2.0, "before {n} the ghost is at {ghost}, and should be near {wanted}");
        let laps = (ghost - status.position) / 9_600.0;
        assert!((laps - laps.round()).abs() < 1e-4, "before {n} the deck is {laps} laps behind the ghost");
    }
    let [ghost, back] = [before(&played, 60_000).ghost.unwrap_or(0.0), before(&played, 60_001).position];
    assert!((back - ghost - ratio).abs() < PLACE, "the ghost was at {ghost}, and the deck is at {back}");
}

fn a_new_card_during_a_slip_pause(play: Play) {
    let (_, track) = notes(150_000);
    let script = slipping(track, 70_000).press(20_000, Press::Play).rate(40_000, 96_000).press(60_000, Press::Play);
    let played = play(R, &script);
    ghost_is(&played, 40_000, 39_904.0);
    state_is(&played, 50_000, State::Paused);
    place_is(&played, 50_000, 19_904.0);
    // Between no wait and the 192 frames of a start.
    let ghost = before(&played, 60_000).ghost.expect("a ghost");
    assert!((49_807.0..49_906.0).contains(&ghost), "the ghost is at {ghost}");
    let back = before(&played, 65_000).position;
    assert!((back - ghost - 2_500.0).abs() < PLACE, "the ghost was at {ghost}, and the deck is at {back}");
}

/// Under a hand, the ghost must not be lost when the card changes. The release still comes back to it.
///
/// Only on the real deck: the reference can't change the card under a hand, so no deck has confirmed these values yet.
#[test]
fn a_new_card_under_a_slip_hand() {
    let (_, track) = notes(150_000);
    let script = still_hand(slipping(track, 70_000), 1, 20_000, 60_000).rate(40_000, 44_100);
    let played = engine(R, &script);
    ghost_is(&played, 40_000, 39_904.0);
    let ghost = before(&played, 60_000).ghost.expect("a ghost");
    let wanted = 39_904.0 + 20_000.0 * 48_000.0 / 44_100.0;
    assert!((wanted - 98.0..wanted + 2.0).contains(&ghost), "the ghost is at {ghost}, and should be near {wanted}");
    let back = before(&played, 60_001).position;
    assert!((back - ghost).abs() < 2.0, "the ghost was at {ghost}, and the deck is at {back}");
}

/// Every button at the same frame as a touch, a release, an Exit and a Play, before and after it. The state, the place and
/// the ghost must be those of the reference, and nothing may click.
fn every_button_at_the_frame_of_everything_else(play: Play) {
    let (_, track) = notes(150_000);
    let buttons = [
        Press::Play,
        Press::CueDown,
        Press::CueUp,
        Press::LoopIn,
        Press::LoopOut,
        Press::LoopExit,
        Press::LoopBeats(2.0),
        Press::LoopBeats(0.5),
        Press::LoopHalve,
        Press::LoopDouble,
        Press::Jump(2.0),
        Press::Jump(-1.0),
        Press::Tempo(0.16),
        Press::Bend(-0.1),
        Press::Slip(false),
        Press::Slip(true),
        Press::Quantize(true),
        track.clone(),
    ];
    let faults: Vec<String> = std::thread::scope(|scope| {
        let track = &track;
        let threads = buttons.map(|button| scope.spawn(move || faults_of(play, track, &button)));
        threads.into_iter().flat_map(|one| one.join().expect("the scripts play to the end")).collect()
    });
    let shown = faults.iter().take(5).map(String::as_str).collect::<Vec<_>>().join("\n");
    assert!(faults.is_empty(), "{} faults, the first ones are:\n{shown}", faults.len());
}

fn faults_of(play: Play, track: &Press, button: &Press) -> Vec<String> {
    let mut faults = Vec::new();
    // The frames of a touch, a release, a Pause, a Play in the pause, and an Exit.
    for at in [22_000, 26_000, 30_000, 34_000, 38_000] {
        for first in [true, false] {
            let press = |script: Script, now: bool| if now { script.press(at, button.clone()) } else { script };
            let mut script = slipping(track.clone(), 42_000).press(15_000, Press::LoopBeats(1.0));
            script = press(script, first);
            script = script.press(30_000, Press::Play).press(34_000, Press::Play).press(38_000, Press::LoopExit);
            script = press(script, !first);
            script.presses.sort_by_key(|press| press.at);
            let script = scratch(script, R, 1, 22_000, 26_000, 0.02, 4.0);
            let right = wanted(R, &script, None);
            if right.deck.unsure.is_some() {
                continue;
            }
            let played = play(R, &script);
            let mut what = difference(&right, &played);
            let from = at as usize - 2_000;
            let click = measure::click(&played.sound[from..at as usize + 4_000], R);
            if click.db > -70.0 {
                let clicks = format!("a click of {:.1} dB at {}", click.db, from + click.frame);
                what = what.or(Some(clicks));
            }
            if let Some(what) = what {
                faults.push(format!("{button:?} at {at}, first: {first}: {what}"));
            }
        }
    }
    faults
}

/// The part to which the deck returns is not decoded (rule 81): silence that counts as missing, while the position goes on.
/// When the track arrives, each frame sounds where it would have without the hole.
fn returns_into_a_hole(back: u64, actions: Script) {
    let sound: Vec<Frame> = soft_low_notes(R, 9 * CHUNK);
    let (writer, track) = Track::new(R, None);
    let mut writer = Some(writer);
    assert!(writer.as_mut().is_some_and(|writer| writer.push(&sound[..3 * CHUNK]).is_ok()));
    let loaded = Loaded { track, beats: Arc::new(Beats::default()) };
    let places = |played: &Recording| {
        ghost_is(played, back, line(back));
        state_is(played, back + 200, State::Playing);
        for n in [back + 200, 75_000, 90_000, 110_000] {
            place_is(played, n, line(n));
        }
        is_the_file(&played.sound, 80_000 + S + 1, 110_000, &sound, 80_001);
    };
    // The reference, with the whole track there. Only the silence and the count of `missing` are not confirmed by it.
    let whole = slipping(load(R, &sound), 110_000);
    places(&reference(R, &together(&whole, actions.clone())));
    let script = together(&slipping(Press::Load(loaded), 110_000), actions);
    // The first 49152 frames are there. The rest comes at output frame 80000.
    let mut rest = |frame: u64| {
        if frame >= 80_000
            && let Some(mut writer) = writer.take()
        {
            assert!(writer.push(&sound[3 * CHUNK..]).is_ok());
        }
    };
    let played = run_with(&mut Engine::new(R), &script, &Blocks::Same(1), &mut rest);
    places(&played);
    // The old sound falls in its blend, or in its stop.
    silent(&played.sound, back + F, 80_000);
    let missing = before(&played, 80_000).missing;
    assert!((80_000 - back - F..=80_000 - back).contains(&missing), "{missing} frames are counted as missing");
    assert!(before(&played, 110_000).missing <= missing + 1);
}

#[test]
fn a_hand_returns_into_a_part_that_is_not_decoded() {
    returns_into_a_hole(60_000, still_hand(Script::new(0), 1, 20_000, 60_000));
}

#[test]
fn exit_returns_into_a_part_that_is_not_decoded() {
    returns_into_a_hole(60_000, looped(Script::new(0)).press(60_000, Press::LoopExit));
}

/// Rule 24 lets a start wait for the decoder. Rule 81 says that a return doesn't: it would be out of time for good.
#[test]
fn play_returns_into_a_part_that_is_not_decoded() {
    returns_into_a_hole(60_000, Script::new(0).press(20_000, Press::Play).press(60_000, Press::Play));
}

/// The reference only confirms that the script does what it should: it has no blocks and no key lock.
#[test]
fn the_size_of_the_blocks_changes_nothing() {
    let (_, track) = notes(150_000);
    let small = Press::LoopBeats(0.125);
    let common = slipping(track, 90_000).on_wheel(Wheel::JOG).press(25_000, Press::Tempo(0.07));
    let script = push(common, R, 30_000, 9_600, 0.0, 0.03)
        .press(20_000, small.clone())
        .press(40_000, Press::LoopExit)
        .press(50_000, Press::Play)
        .press(60_000, Press::Play)
        .press(62_000, small)
        .press(80_000, Press::LoopExit);
    let mut script = scratch(script, R, 1, 22_000, 35_000, 0.03, 4.0);
    script = scratch(script, R, 2, 65_000, 75_000, 0.03, 4.0);
    script.presses.sort_by_key(|press| press.at);
    let does_what_it_should = |played: &Recording| {
        slip_is(played, 1_000, true);
        ghost_is(played, 24_000, line(24_000));
        for n in [30_000, 55_000, 70_000] {
            assert!(before(played, n).ghost.is_some(), "no ghost just before output frame {n}");
        }
        no_ghost(played, 80_001, 90_000);
    };
    does_what_it_should(&reference(R, &script));
    for locks in [false, true] {
        let mut script = script.clone();
        script.presses.insert(1, script.presses[0].clone());
        script.presses[1].press = Press::KeyLock(locks);
        let play = |block: usize| if locks { locked(R, &script, block) } else { by(R, &script, block) };
        let one = play(1);
        does_what_it_should(&one);
        for block in [64, 127, 256, 512] {
            let other = play(block);
            let differs = measure::first_difference(&one.sound, &other.sound, 0.0);
            assert!(differs.is_none(), "blocks of {block}, key lock {locks}: output frame {differs:?} differs");
        }
    }
}

fn by(rate: u32, script: &Script, block: usize) -> Recording {
    run(&mut Engine::new(rate), script, &Blocks::Same(block))
}

fn in_big_blocks(rate: u32, script: &Script) -> Recording {
    by(rate, script, 512)
}

/// The row "Slip, hour": less than one number after an hour of loops, scratches, pauses, tempo moves and nudges. The card
/// and the file are slow, so that the time is over soon.
///
/// The normal run plays 10 minutes, and allows a sixth of a number. `DECK_MINUTES=60` plays the whole hour. The reference
/// is slow, and confirms the script with its first minute.
#[test]
fn an_hour_of_slip() {
    let minutes = std::env::var("DECK_MINUTES").ok().and_then(|minutes| minutes.parse().ok()).unwrap_or(10);
    slip_for(reference, 1, 1.0 / 60.0);
    slip_for(in_big_blocks, minutes, minutes as f64 / 60.0);
}

fn slip_for(play: Play, minutes: u64, limit: f64) {
    const SLOW: u32 = 8_000;
    let second = u64::from(SLOW);
    let piece = soft_low_notes(SLOW, 64 * CHUNK);
    let track = Track::repeating(SLOW, &piece, 40);
    let beats = even(40 * 64 * CHUNK as u64, second / 2);
    let end = 60 * minutes * second;
    let mut common = Script::new(end + 10 * second)
        .press(0, Press::Load(Loaded { track, beats: Arc::new(beats) }))
        .press(0, Press::Slip(true))
        .press(0, Press::Play);
    let mut slipped = Script::new(0);
    let mut edge = 0.0;
    for minute in 0..minutes {
        let at = |s: f64| minute * 60 * second + (s * second as f64) as u64;
        let tempo = [0.04, -0.03, 0.16, -0.16, 0.013, 0.0][minute as usize % 6];
        common = common.press(at(7.0), Press::Tempo(tempo)).press(at(33.0), Press::Tempo(-tempo / 2.0));
        common = push(common, SLOW, at(20.0), second, edge, 0.05);
        edge += 0.05;
        common = push(common, SLOW, at(45.0), second, edge, -0.02);
        edge -= 0.02;
        // Something is on for most of each minute, and the ghost lives through the moves and the nudges.
        slipped = slipped.press(at(2.0), Press::LoopBeats(4.0)).press(at(24.0), Press::LoopExit);
        slipped = slipped.press(at(10.0), Press::Play).press(at(14.0), Press::Play);
        slipped = slipped.press(at(30.0), Press::Play).press(at(36.0), Press::Play);
        slipped = scratch(slipped, SLOW, 2 * minute + 1, at(5.0), at(9.0), 0.05, 2.0);
        slipped = scratch(slipped, SLOW, 2 * minute + 2, at(40.0), at(55.0), 0.05, 2.0);
    }
    slipped.presses.sort_by_key(|press| press.at);
    let both = together(&common, slipped);
    let [plain, acted] = std::thread::scope(|scope| {
        let decks = [&common, &both].map(|script| scope.spawn(move || play(SLOW, script)));
        decks.map(|deck| deck.join().expect("the deck plays to the end"))
    });
    let mut ghosts = 0;
    for (one, two) in acted.blocks.iter().zip(&plain.blocks) {
        if let Some(ghost) = one.status.ghost {
            ghosts += 1;
            let off = ghost - two.status.position;
            assert!(off.abs() < limit, "at output frame {} the ghost is {off} frames off", one.status.frame);
        }
    }
    assert!(ghosts * 2 > plain.blocks.len(), "there was a ghost in only {ghosts} blocks");
    let [one, two] = [&acted, &plain].map(|played| played.blocks.last().map_or(0.0, |block| block.status.position));
    println!("after {minutes} minutes, the deck is {:.6} frames off", one - two);
    assert!((one - two).abs() < limit, "after {minutes} minutes the deck is at {one}, and the second one at {two}");
    let from = (end + 5 * second) as usize;
    let most = (one - two).abs() as f32 + FILTERED as f32;
    let differs = measure::first_difference(&acted.sound[from..], &plain.sound[from..], most);
    assert!(differs.is_none(), "at the end, the sound differs {differs:?} frames after {from}");
    assert!(plain.sound[from..].iter().any(|frame| *frame != SILENCE), "there is nothing to hear");
}

/// Presses and reports that come too late for their frame count at the next one, also for the ghost.
#[test]
fn a_release_that_comes_late() {
    let (sound, track) = notes(100_000);
    // The reference has no late reports. There, the hand lets go at the frame where the late release counts.
    let there = reference(R, &slipping(track.clone(), 40_000).hand(20_000, 1, 0.0).release(30_000, 1, 0.0));
    ghost_is(&there, 30_000, line(30_000));
    is_the_file(&there.sound, 30_000 + SHORT, 40_000, &sound, 29_904 + SHORT);
    let mut deck = Engine::new(R);
    let script = slipping(track, 1);
    for press in script.presses {
        assert!(deck.press(press).is_ok());
    }
    assert!(deck.hand(deck_core::Hand { touch: 1, at: 20_000, gone: 0.0, on: true }).is_ok());
    let mut out = vec![SILENCE; 30_000];
    deck.render(&mut out);
    let ghost = deck.status().ghost;
    assert!(ghost.is_some_and(|ghost| (ghost - 29_904.0).abs() < PLACE), "{ghost:?}");
    // It was let go at 25000. The deck comes back to where the ghost is now, not to where it was then.
    assert!(deck.hand(deck_core::Hand { touch: 1, at: 25_000, gone: 0.0, on: false }).is_ok());
    deck.render(&mut out[..10_000]);
    is_the_file(&out, SHORT, 10_000, &sound, 29_904 + SHORT);
}
