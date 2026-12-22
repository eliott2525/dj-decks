//! Beat jumps, automatic loops and new loop sizes: rules 71 to 82 and 94 of `engine/SPEC.md`, with values worked out by
//! hand. Each test runs on the reference deck of `jump_reference` and on the real one.
//!
//! The card and the file run at 48 kHz. Play at output frame 0 makes track frame `p` sound at output frame `p + 96`.
//!
//! # Where the rules can be read in two ways
//!
//! - Rule 76, a loop that gets smaller while it already blends to its next lap: the blend goes on to the start of the
//!   loop. Which place the deck reports until then is left open here.
//! - Rule 76, Exit after a new size and one more jump of the loop, made by somebody who still heard the time before the new
//!   size: open.
//! - Rule 77, the rest after a way back of rule 29: the lap that was left, or the one that goes on? Open.
//! - Rule 80, a jump during the 2 ms of a start counts its distance from the starting point.
//! - Rule 72, a jump at the very frame of a start or of a stop: the place is sure. Whether there is a blend is open.
//! - Rule 28, a loop with both ends on the list that was lengthened to one beat is a loop of 1 beat.

mod jump_reference;

use deck_bench::run::{Recording, Script};
use deck_core::{Press, SILENCE, State};
use jump_reference::tools::*;

on_both_jump_decks! {
    a_jump_moves_the_place_at_once_and_the_sound_in_5_ms,
    on_live_drums_the_next_kick_keeps_its_time,
    just_after_a_beat_the_distance_counts_from_that_beat,
    the_distance_is_a_whole_number_of_frames,
    a_small_jump_counts_from_the_parts_of_a_beat,
    jumps_that_do_nothing,
    a_jump_can_land_on_the_first_frame,
    there_and_back_a_hundred_times_is_nothing,
    a_paused_deck_moves_without_a_sound,
    a_jump_from_the_end_of_the_track,
    a_jump_while_cue_is_held,
    a_start_takes_its_starting_point_along,
    a_pause_just_after_a_jump_does_not_undo_it,
    loop_in_just_after_a_jump_marks_the_new_side,
    quick_jumps_add_up,
    there_and_back_at_one_frame_changes_nothing,
    halving_goes_back_by_whole_new_lengths,
    halving_in_the_first_half_makes_no_sound,
    halving_1_ms_before_the_new_end,
    halving_1_ms_after_the_new_end,
    halving_twice_at_one_frame,
    doubling_in_an_odd_lap_counts_from_that_lap,
    the_rest_of_the_laps_is_carried,
    exit_never_goes_back_over_a_new_size,
    halving_a_paused_deck,
    a_loop_by_hand_is_halved_in_frames,
    a_loop_on_the_list_is_halved_in_beats,
    sizes_that_are_refused,
    an_automatic_loop_starts_on_the_nearest_beat,
    an_automatic_loop_between_two_beats,
    an_automatic_loop_without_quantize_starts_here,
    a_small_automatic_loop_starts_on_a_part_of_a_beat,
    a_late_automatic_loop_goes_back_by_whole_lengths,
    an_automatic_loop_gets_smaller_to_fit,
    an_automatic_loop_that_cannot_fit_does_nothing,
    an_automatic_loop_forgets_the_mark_and_keeps_the_cue_point,
    another_size_keeps_the_start,
    the_same_size_again_does_nothing,
    without_two_beats_nothing_happens,
    a_jump_takes_the_loop_along,
    a_loop_that_would_not_fit_does_not_jump,
    a_loop_of_beats_keeps_its_number_on_live_drums,
    a_jump_to_a_shorter_loop_stays_in_the_loop,
}

/// Beats of a drummer: no two of them last the same.
const LIVE: [f64; 9] = [0.0, 24_000.0, 47_000.0, 72_000.0, 96_500.0, 120_000.0, 144_000.0, 168_000.0, 192_000.0];

/// The place just after one press at the place `at`, on a deck that plays `sheet` without a loop.
fn place_after(make: Make, sheet: &Sheet, at: u64, press: Press) -> f64 {
    let recording = play(make, &sheet.playing(at + 200).press(at + S, press));
    before(&recording, at + S + 1).position - 1.0
}

fn four_beats(sheet: &Sheet, frames: u64) -> Script {
    sheet.quantized(frames).press(196, Press::LoopBeats(4.0))
}

fn a_jump_moves_the_place_at_once_and_the_sound_in_5_ms(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &sheet.playing(40_000).press(36_096, Press::Jump(4.0)));
    stands(&recording, 36_096, State::Playing, 36_000.0);
    stands(&recording, 36_097, State::Playing, 132_001.0);
    sheet.plays(&recording.sound, 96, 0, 36_000);
    sheet.blends(&recording.sound, 36_096, SHORT, 36_000, 132_000);
    sheet.plays(&recording.sound, 36_336, 132_240, 3000);
}

fn on_live_drums_the_next_kick_keeps_its_time(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    // The next kick is at 47,000, and two beats later at 96,500.
    assert_eq!(place_after(make, &sheet, 30_000, Press::Jump(2.0)), 79_500.0);
    // From 72,000 back to 24,000.
    assert_eq!(place_after(make, &sheet, 60_000, Press::Jump(-2.0)), 12_000.0);
    // On a beat.
    assert_eq!(place_after(make, &sheet, 47_000, Press::Jump(2.0)), 96_500.0);
}

fn just_after_a_beat_the_distance_counts_from_that_beat(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    // From 24,000 to 72,000. A quarter of this beat is 5,750.
    assert_eq!(place_after(make, &sheet, 29_000, Press::Jump(2.0)), 77_000.0);
    assert_eq!(place_after(make, &sheet, 29_749, Press::Jump(2.0)), 77_749.0);
    assert_eq!(place_after(make, &sheet, 29_750, Press::Jump(2.0)), 79_250.0);
}

fn the_distance_is_a_whole_number_of_frames(make: Make) {
    // 139.3 beats a minute: the beats are at 20,671.875, 41,343.75, 62,015.625, 82,687.5 and 103,359.375.
    let sheet = Sheet::with(240_000, &steady(20_671.875, 240_000));
    assert_eq!(place_after(make, &sheet, 20_000, Press::Jump(1.0)), 40_672.0);
    // From 82,688, the later frame, to 103,359.
    assert_eq!(place_after(make, &sheet, 80_000, Press::Jump(1.0)), 100_671.0);
}

fn a_small_jump_counts_from_the_parts_of_a_beat(make: Make) {
    // The halves are at 24,000, 34,000, 44,000 and 55,000.
    let sheet = Sheet::with(240_000, &[0.0, 24_000.0, 44_000.0, 66_000.0, 90_000.0]);
    assert_eq!(place_after(make, &sheet, 40_000, Press::Jump(0.5)), 51_000.0);
    assert_eq!(place_after(make, &sheet, 30_000, Press::Jump(-0.5)), 20_000.0);
    // Three quarters isn't one of the small sizes, so it counts from the beat at 44,000 to 60,500.
    assert_eq!(place_after(make, &sheet, 40_000, Press::Jump(0.75)), 56_500.0);
}

fn jumps_that_do_nothing(make: Make) {
    let sheet = Sheet::new(120_000);
    let mut script = sheet.playing(42_000);
    // Before the start, past the end and just on the end, then numbers that aren't a size.
    for (i, beats) in [-2.0, 4.0, 3.5, 0.0, 65.0, 1.0 / 33.0, f64::NAN, f64::INFINITY].into_iter().enumerate() {
        script = script.press(36_096 + 500 * i as u64 * u64::from(i > 2), Press::Jump(beats));
    }
    let recording = play(make, &script);
    sheet.plays(&recording.sound, 96, 0, 41_000);
    stands(&recording, 41_096, State::Playing, 41_000.0);
}

fn a_jump_can_land_on_the_first_frame(make: Make) {
    assert_eq!(place_after(make, &Sheet::new(120_000), 36_000, Press::Jump(-1.5)), 0.0);
}

fn there_and_back_a_hundred_times_is_nothing(make: Make) {
    let sheet = Sheet::new(240_000);
    let mut script = sheet.playing(80_000);
    for i in 0..100 {
        script = script.press(30_000 + 400 * i, Press::Jump(if i % 2 == 0 { 4.0 } else { -4.0 }));
    }
    let recording = play(make, &script);
    stands(&recording, 72_096, State::Playing, 72_000.0);
    sheet.plays(&recording.sound, 72_096, 72_000, 5000);
}

fn a_paused_deck_moves_without_a_sound(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet
        .playing(42_000)
        .press(36_096, Press::Play)
        .press(38_000, Press::Jump(2.0))
        .press(39_000, Press::Jump(-3.0))
        .press(40_000, Press::Play);
    let recording = play(make, &script);
    stands(&recording, 38_001, State::Paused, 84_000.0);
    stands(&recording, 39_001, State::Paused, 12_000.0);
    assert_eq!(before(&recording, 39_001).cue, 0, "a jump moves the cue point");
    assert!(recording.sound[36_576..40_000].iter().all(|frame| *frame == SILENCE), "a paused deck sounds");
    sheet.plays(&recording.sound, 40_096, 12_000, 1000);
}

fn a_jump_from_the_end_of_the_track(make: Make) {
    let sheet = Sheet::new(48_000);
    let script = sheet.playing(52_000).press(50_000, Press::Jump(1.0)).press(51_000, Press::Jump(-1.0));
    let recording = play(make, &script);
    stands(&recording, 51_000, State::Paused, 48_000.0);
    stands(&recording, 51_001, State::Paused, 24_000.0);
}

fn a_jump_while_cue_is_held(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = Script::new(45_000)
        .press(0, sheet.load())
        .press(0, Press::CueDown)
        .press(36_096, Press::Jump(2.0))
        .press(40_096, Press::CueUp);
    let recording = play(make, &script);
    stands(&recording, 36_097, State::Previewing, 84_001.0);
    sheet.plays(&recording.sound, 36_336, 84_240, 3000);
    stands(&recording, 40_097, State::Paused, 0.0);
}

fn a_start_takes_its_starting_point_along(make: Make) {
    let sheet = Sheet::new(240_000);
    let script =
        sheet.playing(42_000).press(36_096, Press::Play).press(40_000, Press::Play).press(40_040, Press::Jump(2.0));
    let recording = play(make, &script);
    stands(&recording, 40_040, State::Playing, 36_000.0);
    stands(&recording, 40_041, State::Playing, 84_000.0);
    stands(&recording, 40_097, State::Playing, 84_001.0);
    sheet.plays(&recording.sound, 40_280, 84_184, 1000);
}

/// Rule 73. The jump is made at output frame 60,096, by somebody who heard 58,096.
fn jump_heard_earlier(make: Make, press: Press, heard: u64) -> Recording {
    let sheet = Sheet::new(240_000);
    let script = sheet.playing(61_000).press_heard(60_096, 58_096, Press::Jump(1.0));
    play(make, &script.press_heard(60_196, heard, press))
}

fn a_pause_just_after_a_jump_does_not_undo_it(make: Make) {
    let old_side = [(58_000, 57_904.0), (58_095, 57_999.0)];
    let new_side = [(58_096, 82_000.0), (60_095, 83_999.0), (60_096, 84_000.0), (60_150, 84_054.0)];
    for (heard, place) in old_side.into_iter().chain(new_side) {
        let recording = jump_heard_earlier(make, Press::Play, heard);
        stands(&recording, 60_197, State::Paused, place);
    }
}

fn loop_in_just_after_a_jump_marks_the_new_side(make: Make) {
    let status = before(&jump_heard_earlier(make, Press::LoopIn, 59_000), 60_197);
    assert_eq!((status.mark, status.cue), (Some(82_904), 82_904));
    // An automatic loop starts there too.
    loop_is(&jump_heard_earlier(make, Press::LoopBeats(1.0), 59_000), 60_197, 82_904, 24_000.0, Some(1.0));
}

fn quick_jumps_add_up(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet.playing(40_000).press(36_096, Press::Jump(1.0));
    let twice = play(make, &script.clone().press(36_196, Press::Jump(1.0)));
    stands(&twice, 36_197, State::Playing, 84_101.0);
    sheet.blends(&twice.sound, 36_096, SHORT, 36_000, 60_000);
    sheet.blends(&twice.sound, 36_336, SHORT, 60_240, 84_240);
    sheet.plays(&twice.sound, 36_576, 84_480, 3000);

    let and_back = play(make, &script.clone().press(36_196, Press::Jump(-1.0)));
    stands(&and_back, 36_197, State::Playing, 36_101.0);
    sheet.blends(&and_back.sound, 36_336, SHORT, 60_240, 36_240);
    sheet.plays(&and_back.sound, 36_576, 36_480, 3000);

    // Ten presses make one more blend, straight to the last place.
    let mut ten = script;
    for i in 1..10 {
        ten = ten.press(36_096 + 20 * i, Press::Jump(if i < 5 { 1.0 } else { -0.5 }));
    }
    let ten = play(make, &ten);
    stands(&ten, 36_277, State::Playing, 96_181.0);
    sheet.blends(&ten.sound, 36_336, SHORT, 60_240, 96_240);
    sheet.plays(&ten.sound, 36_576, 96_480, 3000);
}

fn there_and_back_at_one_frame_changes_nothing(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet.playing(40_000).press(36_096, Press::Jump(2.0)).press(36_096, Press::Jump(-2.0));
    let recording = play(make, &script);
    sheet.plays(&recording.sound, 96, 0, 39_000);
}

fn halving_goes_back_by_whole_new_lengths(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 100_000).press(60_096, Press::LoopHalve));
    loop_is(&recording, 60_096, 0, 96_000.0, Some(4.0));
    loop_is(&recording, 60_097, 0, 48_000.0, Some(2.0));
    stands(&recording, 60_097, State::Playing, 12_001.0);
    sheet.blends(&recording.sound, 60_096, SHORT, 60_000, 12_000);
    sheet.plays(&recording.sound, 60_336, 12_240, 33_840);
    sheet.blends(&recording.sound, 94_176, B, 46_080, -1920);
    stands(&recording, 96_095, State::Playing, 47_999.0);
    stands(&recording, 96_096, State::Playing, 0.0);
    sheet.plays(&recording.sound, 96_096, 0, 3000);
}

fn halving_in_the_first_half_makes_no_sound(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(30_096, Press::LoopHalve));
    sheet.plays(&recording.sound, 96, 0, 46_080);
    sheet.blends(&recording.sound, 46_176, B, 46_080, -1920);
    sheet.plays(&recording.sound, 48_096, 0, 3000);
}

fn halving_1_ms_before_the_new_end(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(48_048, Press::LoopHalve));
    stands(&recording, 48_095, State::Playing, 47_999.0);
    stands(&recording, 48_096, State::Playing, 0.0);
    // The next lap is too near for a short blend, so this one lasts its 40 ms (rule 31).
    sheet.blends(&recording.sound, 48_048, B, 47_952, -48);
    sheet.plays(&recording.sound, 49_968, 1872, 2000);
}

fn halving_1_ms_after_the_new_end(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(48_144, Press::LoopHalve));
    stands(&recording, 48_145, State::Playing, 49.0);
    sheet.blends(&recording.sound, 48_144, SHORT, 48_048, 48);
    sheet.plays(&recording.sound, 48_384, 288, 3000);
}

fn halving_twice_at_one_frame(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = four_beats(&sheet, 64_000).press(60_096, Press::LoopHalve).press(60_096, Press::LoopHalve);
    let recording = play(make, &script);
    loop_is(&recording, 60_097, 0, 24_000.0, Some(1.0));
    sheet.blends(&recording.sound, 60_096, SHORT, 60_000, 12_000);
    sheet.plays(&recording.sound, 60_336, 12_240, 3000);
}

fn doubling_in_an_odd_lap_counts_from_that_lap(make: Make) {
    let sheet = Sheet::new(240_000);
    // Lap 1 begins at 24,096.
    let script = sheet.quantized(76_000).press(196, Press::LoopBeats(1.0)).press(34_096, Press::LoopDouble);
    let recording = play(make, &script);
    loop_is(&recording, 34_097, 0, 48_000.0, Some(2.0));
    sheet.plays(&recording.sound, 24_096, 0, 46_080);
    stands(&recording, 72_095, State::Playing, 47_999.0);
    stands(&recording, 72_096, State::Playing, 0.0);
    sheet.plays(&recording.sound, 72_096, 0, 3000);
}

fn the_rest_of_the_laps_is_carried(make: Make) {
    let sheet = Sheet::with(240_000, &steady(20_671.2, 240_000));
    // Lap 1 begins 20,671 frames after lap 0, and 0.2 are left. Two beats are 41,342.4, and with the rest 41,342.6.
    let script = sheet.quantized(66_000).press(196, Press::LoopBeats(1.0)).press(25_767, Press::LoopDouble);
    let recording = play(make, &script);
    stands(&recording, 20_767, State::Playing, 0.0);
    stands(&recording, 62_109, State::Playing, 41_342.0);
    stands(&recording, 62_110, State::Playing, 0.0);
}

fn exit_never_goes_back_over_a_new_size(make: Make) {
    let sheet = Sheet::new(240_000);
    // Halved at 60,000. The Exit still heard the second half of the long loop.
    let script = four_beats(&sheet, 100_000).press(60_096, Press::LoopHalve);
    let recording = play(make, &script.press_heard(60_596, 59_596, Press::LoopExit));
    sheet.plays(&recording.sound, 60_336, 12_240, 39_000);
    // Doubled in lap 1. The Exit still heard lap 0.
    let script = sheet.quantized(80_000).press(196, Press::LoopBeats(1.0)).press(34_096, Press::LoopDouble);
    let recording = play(make, &script.press_heard(34_196, 24_000, Press::LoopExit));
    no_loop(&recording, 34_197);
    sheet.plays(&recording.sound, 24_096, 0, 55_000);
}

fn halving_a_paused_deck(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = four_beats(&sheet, 66_000)
        .press(60_096, Press::Play)
        .press(62_000, Press::LoopHalve)
        .press(63_000, Press::LoopHalve)
        .press(64_000, Press::LoopDouble);
    let recording = play(make, &script);
    stands(&recording, 62_000, State::Paused, 60_000.0);
    stands(&recording, 62_001, State::Paused, 12_000.0);
    stands(&recording, 63_001, State::Paused, 12_000.0);
    loop_is(&recording, 63_001, 0, 24_000.0, Some(1.0));
    loop_is(&recording, 64_001, 0, 48_000.0, Some(2.0));
    assert!(recording.sound[60_576..].iter().all(|frame| *frame == SILENCE), "a paused deck sounds");
}

fn a_loop_by_hand_is_halved_in_frames(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet
        .playing(67_000)
        .press(10_096, Press::LoopIn)
        .press(40_097, Press::LoopOut)
        // 25,000 frames into lap 1, which began at 40,097.
        .press(65_097, Press::LoopHalve)
        .press(66_000, Press::LoopBeats(1.0));
    let recording = play(make, &script);
    loop_is(&recording, 40_098, 10_000, 30_001.0, None);
    loop_is(&recording, 65_098, 10_000, 15_000.5, None);
    // Lap 1 of the new loop begins 15,001 frames after its start.
    stands(&recording, 65_098, State::Playing, 20_000.0);
    loop_is(&recording, 66_001, 10_000, 24_000.0, Some(1.0));
}

fn a_loop_on_the_list_is_halved_in_beats(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    let script = sheet
        .quantized(52_000)
        .press(196, Press::LoopIn)
        .press(46_096, Press::LoopOut)
        .press(46_100, Press::LoopHalve)
        .press(50_000, Press::LoopDouble);
    let recording = play(make, &script);
    loop_is(&recording, 46_097, 0, 47_000.0, Some(2.0));
    loop_is(&recording, 46_101, 0, 24_000.0, Some(1.0));
    loop_is(&recording, 50_001, 0, 47_000.0, Some(2.0));
}

fn sizes_that_are_refused(make: Make) {
    // Without a loop.
    let sheet = Sheet::new(100_000);
    let script = sheet.playing(5000).press(2000, Press::LoopHalve).press(3000, Press::LoopDouble);
    let recording = play(make, &script);
    no_loop(&recording, 4000);
    sheet.plays(&recording.sound, 96, 0, 4900);
    // 1/32 of a beat is the smallest, and the end must stay in the track.
    let script = sheet.quantized(8000).press(196, Press::LoopBeats(1.0 / 32.0)).press(4000, Press::LoopHalve);
    loop_is(&play(make, &script), 4001, 0, 750.0, Some(1.0 / 32.0));
    let script = four_beats(&sheet, 8000).press(4000, Press::LoopDouble);
    loop_is(&play(make, &script), 4001, 0, 96_000.0, Some(4.0));
    // At 240 beats a minute, 1/32 of a beat is 7.8 ms, which is less than 10.
    let sheet = Sheet::with(100_000, &steady(12_000.0, 100_000));
    let script = sheet.quantized(8000).press(196, Press::LoopBeats(1.0 / 16.0)).press(4000, Press::LoopHalve);
    loop_is(&play(make, &script), 4001, 0, 750.0, Some(1.0 / 16.0));
    no_loop(&play(make, &sheet.quantized(8000).press(196, Press::LoopBeats(1.0 / 32.0))), 4001);
}

fn an_automatic_loop_starts_on_the_nearest_beat(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &sheet.quantized(124_000).press(20_096, Press::LoopBeats(4.0)));
    loop_is(&recording, 20_097, 24_000, 96_000.0, Some(4.0));
    // The track plays into it, without a sound of the press.
    sheet.plays(&recording.sound, 96, 0, 118_080);
    stands(&recording, 120_095, State::Playing, 119_999.0);
    stands(&recording, 120_096, State::Playing, 24_000.0);
    sheet.plays(&recording.sound, 120_096, 24_000, 3000);
}

fn an_automatic_loop_between_two_beats(make: Make) {
    let sheet = Sheet::new(240_000);
    for (place, start) in [(12_000, 0), (12_001, 24_000), (23_999, 24_000), (24_001, 24_000)] {
        let recording = play(make, &sheet.quantized(25_000).press(place + S, Press::LoopBeats(3.0)));
        loop_is(&recording, place + S + 1, start, 72_000.0, Some(3.0));
    }
}

fn an_automatic_loop_without_quantize_starts_here(make: Make) {
    // 35,500 is beat 1.5, and beat 3.5 is at 84,250.
    let sheet = Sheet::with(240_000, &LIVE);
    let recording = play(make, &sheet.playing(36_000).press(35_596, Press::LoopBeats(2.0)));
    loop_is(&recording, 35_597, 35_500, 48_750.0, Some(2.0));
}

fn a_small_automatic_loop_starts_on_a_part_of_a_beat(make: Make) {
    let sheet = Sheet::new(240_000);
    for (place, beats, start) in [
        (30_500, 0.25, 30_000),
        (33_000, 0.25, 30_000),
        (33_001, 0.25, 36_000),
        (30_000, 0.5, 24_000),
        (30_500, 0.75, 24_000),
        (30_500, 1.0 / 32.0, 30_750),
    ] {
        let recording = play(make, &sheet.quantized(34_000).press(place + S, Press::LoopBeats(beats)));
        loop_is(&recording, place + S + 1, start, beats * 24_000.0, Some(beats));
    }
}

fn a_late_automatic_loop_goes_back_by_whole_lengths(make: Make) {
    let sheet = Sheet::new(240_000);
    // Heard at 30,500, and the track is at 40,000 by now: one lap of 6,000 later.
    let script = sheet.quantized(43_000).press_heard(40_096, 30_596, Press::LoopBeats(0.25));
    let recording = play(make, &script);
    loop_is(&recording, 40_097, 30_000, 6000.0, Some(0.25));
    stands(&recording, 40_097, State::Playing, 34_001.0);
    sheet.blends(&recording.sound, 40_096, B, 40_000, 34_000);
    stands(&recording, 42_096, State::Playing, 30_000.0);
}

fn an_automatic_loop_gets_smaller_to_fit(make: Make) {
    let sheet = Sheet::new(100_000);
    // From 48,000, neither 16 beats nor 8 nor 4 fit.
    let recording = play(make, &sheet.quantized(50_000).press(48_196, Press::LoopBeats(16.0)));
    loop_is(&recording, 48_197, 48_000, 48_000.0, Some(2.0));
    // 3 beats become 1.5.
    let recording = play(make, &sheet.quantized(50_000).press(48_196, Press::LoopBeats(3.0)));
    loop_is(&recording, 48_197, 48_000, 36_000.0, Some(1.5));
    // The end of the loop may be the end of the track.
    let recording = play(make, &Sheet::new(96_000).quantized(50_000).press(48_196, Press::LoopBeats(2.0)));
    loop_is(&recording, 48_197, 48_000, 48_000.0, Some(2.0));
}

fn an_automatic_loop_that_cannot_fit_does_nothing(make: Make) {
    let sheet = Sheet::new(96_300);
    let recording = play(make, &sheet.quantized(97_000).press(96_196, Press::LoopBeats(4.0)));
    no_loop(&recording, 96_197);
    stands(&recording, 96_397, State::Paused, 96_300.0);
    // Paused at the end, nothing either.
    let recording = play(make, &Sheet::new(24_000).quantized(26_000).press(25_000, Press::LoopBeats(1.0)));
    no_loop(&recording, 25_001);
    stands(&recording, 25_001, State::Paused, 24_000.0);
}

fn an_automatic_loop_forgets_the_mark_and_keeps_the_cue_point(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet
        .quantized(60_000)
        .press(24_096, Press::LoopIn)
        .press(50_096, Press::LoopBeats(4.0))
        .press(51_000, Press::LoopExit)
        .press(52_000, Press::LoopOut);
    let recording = play(make, &script);
    let status = before(&recording, 50_097);
    assert_eq!((status.cue, status.mark), (24_000, None));
    loop_is(&recording, 50_097, 48_000, 96_000.0, Some(4.0));
    no_loop(&recording, 52_001);
}

fn another_size_keeps_the_start(make: Make) {
    let sheet = Sheet::new(400_000);
    let script = four_beats(&sheet, 66_000).press(30_096, Press::LoopBeats(8.0)).press(60_096, Press::LoopBeats(1.0));
    let recording = play(make, &script);
    loop_is(&recording, 30_097, 0, 192_000.0, Some(8.0));
    sheet.plays(&recording.sound, 96, 0, 60_000);
    loop_is(&recording, 60_097, 0, 24_000.0, Some(1.0));
    stands(&recording, 60_097, State::Playing, 12_001.0);
    sheet.blends(&recording.sound, 60_096, SHORT, 60_000, 12_000);
}

fn the_same_size_again_does_nothing(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = four_beats(&sheet, 100_000);
    let once = play(make, &script);
    let again = play(make, &script.press(60_096, Press::LoopBeats(4.0)).press(97_096, Press::LoopBeats(4.0)));
    loop_is(&again, 60_097, 0, 96_000.0, Some(4.0));
    assert!(once.sound == again.sound, "the same size again changes the sound");
}

fn without_two_beats_nothing_happens(make: Make) {
    for beats in [vec![], vec![24_000.0], vec![24_000.0, 240_001.0]] {
        let sheet = Sheet::with(240_000, &beats);
        let script = sheet.playing(40_000).press(30_000, Press::Jump(1.0)).press(31_000, Press::LoopBeats(1.0));
        let recording = play(make, &script);
        no_loop(&recording, 31_001);
        sheet.plays(&recording.sound, 96, 0, 39_000);
    }
    // And without a track.
    let recording = play(make, &Script::new(100).press(10, Press::Jump(1.0)).press(20, Press::LoopBeats(1.0)));
    assert_eq!(before(&recording, 50).state, State::Empty);
}

fn a_jump_takes_the_loop_along(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 100_000).press(60_096, Press::Jump(1.0)));
    loop_is(&recording, 60_097, 24_000, 96_000.0, Some(4.0));
    stands(&recording, 60_097, State::Playing, 84_001.0);
    sheet.blends(&recording.sound, 60_096, SHORT, 60_000, 84_000);
    stands(&recording, 96_095, State::Playing, 119_999.0);
    stands(&recording, 96_096, State::Playing, 24_000.0);
    sheet.plays(&recording.sound, 96_096, 24_000, 3000);
}

fn a_loop_that_would_not_fit_does_not_jump(make: Make) {
    let sheet = Sheet::new(240_000);
    // To -24,000, and to 168,000 with an end at 264,000.
    let script = four_beats(&sheet, 65_000).press(60_096, Press::Jump(-1.0)).press(61_096, Press::Jump(7.0));
    let recording = play(make, &script);
    loop_is(&recording, 61_097, 0, 96_000.0, Some(4.0));
    sheet.plays(&recording.sound, 96, 0, 64_000);
}

fn a_loop_of_beats_keeps_its_number_on_live_drums(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    let script = sheet.quantized(40_000).press(196, Press::LoopBeats(2.0));
    let recording = play(make, &script.clone().press(30_096, Press::Jump(1.0)));
    loop_is(&recording, 30_097, 24_000, 48_000.0, Some(2.0));
    stands(&recording, 30_097, State::Playing, 54_001.0);
    let recording = play(make, &script.press(30_096, Press::Jump(2.0)));
    loop_is(&recording, 30_097, 47_000, 49_500.0, Some(2.0));
    // As far as the start, and not as far as the next beat.
    stands(&recording, 30_097, State::Playing, 77_001.0);
}

fn a_jump_to_a_shorter_loop_stays_in_the_loop(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    // From 24,000 to 72,000. One beat before, it is 47,000 long, and 68,904 becomes 44,904.
    let script = sheet.quantized(74_000).press(24_196, Press::LoopBeats(2.0));
    let recording = play(make, &script.clone().press(69_000, Press::Jump(-1.0)));
    loop_is(&recording, 69_001, 0, 47_000.0, Some(2.0));
    stands(&recording, 69_001, State::Playing, 44_905.0);
    let sheet = Sheet::with(240_000, &[0.0, 20_000.0, 44_000.0, 70_000.0]);
    let script = sheet.quantized(64_000).press(20_196, Press::LoopBeats(1.0)).press(42_096, Press::Jump(-1.0));
    let recording = play(make, &script);
    // 22,000 in a loop of 20,000.
    loop_is(&recording, 42_097, 0, 20_000.0, Some(1.0));
    stands(&recording, 42_097, State::Playing, 2001.0);
    sheet.blends(&recording.sound, 42_096, SHORT, 42_000, 2000);
}
