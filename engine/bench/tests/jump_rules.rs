//! Beat jumps, automatic loops and new loop sizes: rules 71 to 82 and 94 of `engine/SPEC.md`, with values worked out by
//! hand. Each test runs on the reference deck of `jump_reference` and on the real one.
//!
//! The card and the file run at 48 kHz. Play at output frame 0 makes track frame `p` sound at output frame `p + 96`.
//!
//! # Where the rules can be read in two ways
//!
//! - Rule 72, a jump that goes straight to the next lap: its blend is as long as any other blend of a jump. If that is over
//!   before the lap comes to the start of the loop, the position is the one of the lap before until then, as in rule 32. A new
//!   size or an Exit in between ends that (rule 76).
//! - Rules 29 and 72, a jump and a way back that wait for the same blend: one blend goes straight to where both lead.
//! - Rules 28 and 77, a new loop that cancels a way back: the rest is the one of the lap that plays, and not of the lap that
//!   the way back would have led to.
//! - Rules 40 and 83, a move of the tempo and one of a nudge key at one output frame: they are one move too.
//! - Rule 76, an Exit after a new size and one more lap, made by somebody who still heard the time before the new size: it
//!   goes back to no lap at all, and the one that sounds plays on.
//! - Rule 80, a jump during the 2 ms of a start counts its distance from the starting point.
//! - Rules 32 and 78, a jump at the frame where a late lap or a way back begins: the deck's place is the new one, as in the
//!   status of that frame.
//! - Rule 28 names no thousandth of a frame for its 10 ms, as rule 76 does. So a Loop out has none here.

mod jump_reference;

use deck_bench::run::{Blocks, Recording, Script, run};
use deck_core::{Press, SILENCE, State, blend_at};
use jump_reference::tools::*;
use jump_reference::{Mistake, Reference};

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
    a_late_press_that_heard_the_start_before_a_jump,
    a_late_press_that_heard_the_start_before_a_new_size,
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
    a_jump_just_before_the_next_lap_goes_straight_to_it,
    exit_never_goes_back_from_the_lap_that_a_jump_went_to,
    exit_never_goes_back_from_the_lap_that_a_new_size_went_to,
    a_new_size_between_a_blend_and_its_lap_shows_the_newest_lap,
    exit_between_a_blend_and_its_lap_shows_the_newest_lap,
    a_jump_at_the_frame_of_a_start_is_the_starting_point,
    a_jump_at_the_frame_of_a_stop_counts_in_its_order,
    the_way_back_into_a_shorter_loop_counts_from_the_press,
    exit_after_a_new_size_and_one_more_lap,
    the_rest_after_a_way_back_is_the_one_of_that_lap,
    a_small_loop_without_a_beat_or_a_point_starts_here,
    the_smallest_size_is_of_the_beat_of_the_start,
    halving_7_ms_before_the_new_end,
    a_loop_off_the_beat_is_halved_and_doubled_in_beats,
    a_jump_takes_a_loop_off_the_beat_along,
    loop_out_near_the_end_takes_fewer_beats,
    loop_out_without_room_for_a_beat_keeps_the_mark,
    a_loop_to_the_last_beat_keeps_its_length,
    a_press_after_a_late_exit_means_the_lap_that_was_heard,
    a_new_loop_cancels_a_way_back_that_waits,
    another_card_goes_on_where_a_way_back_leads,
    a_way_back_past_the_end_pauses_before_the_next_press,
    a_paused_deck_on_the_last_frame_of_a_lap_goes_to_the_start,
    a_cue_near_the_end_of_a_loop_that_jumped,
    the_length_of_the_blend_can_be_set,
    a_late_loop_blends_no_longer_than_the_track,
    a_size_may_end_one_frame_after_the_track,
    a_loop_may_jump_to_one_frame_after_the_track,
    double_can_go_above_64_beats,
    a_jump_can_make_a_loop_shorter_than_halving_can,
    a_way_back_that_takes_a_jump_along_begins_once,
    a_thousandth_of_a_frame_is_left_for_rounding,
    a_jump_at_the_frame_of_a_late_loop_counts_from_the_new_lap,
    a_jump_back_and_an_exit_at_one_frame_turn_the_blend_back,
    exit_goes_back_to_the_first_lap_of_a_new_size,
}

/// Each mistake of `Mistake::RARE` is put into the reference deck, and its test must fail then.
#[test]
fn rare_mistakes_are_found() {
    let missed: Vec<Mistake> = Mistake::RARE
        .into_iter()
        .filter(|mistake| {
            let (test, make): (fn(Make), Make) = match mistake {
                Mistake::WayBackTwice => (a_way_back_that_takes_a_jump_along_begins_once, |rate| {
                    Box::new(Reference::with(rate, Mistake::WayBackTwice))
                }),
                Mistake::NoRoomForRounding => (a_thousandth_of_a_frame_is_left_for_rounding, |rate| {
                    Box::new(Reference::with(rate, Mistake::NoRoomForRounding))
                }),
                Mistake::JumpFromLeftLap => (a_jump_at_the_frame_of_a_late_loop_counts_from_the_new_lap, |rate| {
                    Box::new(Reference::with(rate, Mistake::JumpFromLeftLap))
                }),
                Mistake::ExitWaitsForJump => (a_jump_back_and_an_exit_at_one_frame_turn_the_blend_back, |rate| {
                    Box::new(Reference::with(rate, Mistake::ExitWaitsForJump))
                }),
                Mistake::NoWayBackAfterSize => (exit_goes_back_to_the_first_lap_of_a_new_size, |rate| {
                    Box::new(Reference::with(rate, Mistake::NoWayBackAfterSize))
                }),
                other => panic!("{other:?} has no test here"),
            };
            std::panic::catch_unwind(|| test(make)).is_ok()
        })
        .collect();
    assert!(missed.is_empty(), "these mistakes pass their test: {missed:?}");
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

/// Rule 73. A press that finds the starting point follows the same order: a jump counts from its own `heard` on. Only a jump
/// in the 2 ms of the start moves the starting point for every later press.
fn a_late_press_that_heard_the_start_before_a_jump(make: Make) {
    let sheet = Sheet::new(240_000);
    let cases = [
        // When the jump is made and what was heard then, what was heard at the pause, and where the deck stands.
        (2096, 2096, 0, 0.0),
        (2096, 2096, 95, 0.0),
        (2096, 60, 59, 0.0),
        (2096, 60, 60, 24_000.0),
        (96, 96, 95, 0.0),
        (95, 95, 10, 24_000.0),
        (50, 50, 10, 24_000.0),
        (0, 0, 0, 24_000.0),
    ];
    for (at, jump, heard, place) in cases {
        let script = sheet.playing(4000).press_heard(at, jump, Press::Jump(1.0));
        let recording = play(make, &script.press_heard(3000, heard, Press::Play));
        stands(&recording, 3001, State::Paused, place);
    }
}

/// Rule 76. The way back after halving counts from the press, so the starting point stays at 24,000.
fn a_late_press_that_heard_the_start_before_a_new_size(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = Script::new(20_000).press(0, sheet.load()).press(0, Press::Quantize(true));
    let script = script.press(0, Press::Jump(1.0)).press(0, Press::Play).press(196, Press::LoopBeats(1.0));
    let recording = play(make, &script.press(18_096, Press::LoopHalve).press_heard(18_200, 50, Press::Play));
    stands(&recording, 18_097, State::Playing, 30_001.0);
    stands(&recording, 18_201, State::Paused, 24_000.0);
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
    sheet.plays(&recording.sound, 60_336, 12_240, 96_096 - B - 60_336);
    sheet.next_lap(&recording.sound, 96_096, 48_000, 0);
    stands(&recording, 96_095, State::Playing, 47_999.0);
    stands(&recording, 96_096, State::Playing, 0.0);
    sheet.plays(&recording.sound, 96_096, 0, 3000);
}

fn halving_in_the_first_half_makes_no_sound(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(30_096, Press::LoopHalve));
    sheet.plays(&recording.sound, 96, 0, 48_000 - B);
    sheet.next_lap(&recording.sound, 48_096, 48_000, 0);
    sheet.plays(&recording.sound, 48_096, 0, 3000);
}

fn halving_1_ms_before_the_new_end(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(48_048, Press::LoopHalve));
    stands(&recording, 48_095, State::Playing, 47_999.0);
    stands(&recording, 48_096, State::Playing, 0.0);
    // The next lap is nearer than the shortest blend, so the kick loses a little of its first moment (rule 31).
    sheet.blends(&recording.sound, 48_048, SHORT, 47_952, -48);
    sheet.plays(&recording.sound, 48_048 + SHORT, SHORT - 48, 2000);
}

/// Rule 31: too late for the whole blend, so it is shorter and ends where the lap begins.
fn halving_7_ms_before_the_new_end(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &four_beats(&sheet, 52_000).press(47_760, Press::LoopHalve));
    sheet.plays(&recording.sound, 96, 0, 47_664);
    sheet.blends(&recording.sound, 47_760, 336, 47_664, -336);
    sheet.plays(&recording.sound, 48_096, 0, 3000);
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
    sheet.plays(&recording.sound, 24_096, 0, 48_000 - B);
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

/// Rule 72. A loop of 4 beats starts at 24,000. Near 96,000 it becomes a loop of 1 beat, so the deck goes back by 48,000,
/// and the next lap begins `gap` output frames later.
fn a_jump_just_before_the_next_lap_goes_straight_to_it(make: Make) {
    let sheet = Sheet::new(240_000);
    let lap = 96_096;
    let shorter = |gap: u64| {
        let script = sheet.quantized(100_000).press(24_196, Press::LoopBeats(4.0));
        play(make, &script.press(lap - gap, Press::LoopBeats(1.0)))
    };
    for gap in [2, 100, SHORT - 1, SHORT, 2 * SHORT - 1] {
        let (recording, at) = (shorter(gap), lap - gap);
        stands(&recording, at + 1, State::Playing, (48_001 - gap) as f64);
        // Also when the blend is over before the lap begins.
        stands(&recording, lap - 1, State::Playing, 47_999.0);
        sheet.blends(&recording.sound, at, SHORT, (96_000 - gap) as i64, (24_000 - gap) as i64);
        // No other blend for that lap.
        sheet.plays(&recording.sound, at + SHORT, 24_000 - gap + SHORT, 3000);
        stands(&recording, lap, State::Playing, 24_000.0);
    }
    // With time for two blends, the second one ends at the start of the lap.
    let (recording, at) = (shorter(2 * SHORT), lap - 2 * SHORT);
    sheet.blends(&recording.sound, at, SHORT, (96_000 - 2 * SHORT) as i64, (48_000 - 2 * SHORT) as i64);
    sheet.blends(&recording.sound, at + SHORT, SHORT, (48_000 - SHORT) as i64, (24_000 - SHORT) as i64);
    stands(&recording, lap - 1, State::Playing, 47_999.0);
    stands(&recording, lap, State::Playing, 24_000.0);
    sheet.plays(&recording.sound, lap, 24_000, 3000);
}

/// Rule 76. The blend of a lap is 240 frames, so 300 before that lap it hasn't begun. A jump then goes straight to it. The
/// Exit still heard the lap before.
fn exit_never_goes_back_from_the_lap_that_a_jump_went_to(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet.quantized(30_000).press(196, Press::LoopBeats(1.0)).press(23_796, Press::Jump(4.0));
    let mut deck = make(R);
    deck.set_loop_blend(5.0);
    let script = script.press_heard(24_300, 24_050, Press::LoopExit);
    let recording = run(&mut *deck, &script, &Blocks::Same(1));
    no_loop(&recording, 24_301);
    sheet.plays(&recording.sound, 24_296, 96_200, 5000);
}

/// The new size comes 340 frames before the next lap, so its blend goes straight to that lap and is over 100 frames before it.
/// `press` comes in between, at output frame 96,046.
fn between_a_blend_and_its_lap(make: Make, sheet: &Sheet, press: Press) -> Recording {
    let script = sheet.quantized(100_000).press(24_196, Press::LoopBeats(4.0)).press(95_756, Press::LoopBeats(1.0));
    play(make, &script.press(96_046, press))
}

/// Rule 76.
fn exit_never_goes_back_from_the_lap_that_a_new_size_went_to(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = between_a_blend_and_its_lap(make, &sheet, Press::LoopExit);
    no_loop(&recording, 96_047);
    sheet.plays(&recording.sound, 95_996, 23_900, 3000);
}

/// Rule 76. The blend is over, so the newest lap is what sounds. Until the press, rule 32 shows the lap before.
#[track_caller]
fn shows_the_newest_lap(recording: &Recording) {
    stands(recording, 96_046, State::Playing, 47_950.0);
    stands(recording, 96_047, State::Playing, 23_951.0);
    stands(recording, 96_095, State::Playing, 23_999.0);
    stands(recording, 96_096, State::Playing, 24_000.0);
}

fn a_new_size_between_a_blend_and_its_lap_shows_the_newest_lap(make: Make) {
    let sheet = Sheet::new(240_000);
    for (press, beats) in [(Press::LoopHalve, 0.5), (Press::LoopDouble, 2.0)] {
        let recording = between_a_blend_and_its_lap(make, &sheet, press);
        shows_the_newest_lap(&recording);
        loop_is(&recording, 96_047, 24_000, beats * BEAT as f64, Some(beats));
        // That place is before the end of the new loop, so nothing goes back.
        sheet.plays(&recording.sound, 95_996, 23_900, 3000);
    }
}

fn exit_between_a_blend_and_its_lap_shows_the_newest_lap(make: Make) {
    shows_the_newest_lap(&between_a_blend_and_its_lap(make, &Sheet::new(240_000), Press::LoopExit));
}

/// Rule 72: nothing has sounded yet, so there is nothing to blend. It is the same as the press before Play.
fn a_jump_at_the_frame_of_a_start_is_the_starting_point(make: Make) {
    let sheet = Sheet::new(240_000);
    let paused = four_beats(&sheet, 66_000).press(60_096, Press::Play);
    for press in [Press::Jump(1.0), Press::LoopHalve] {
        let after = paused.clone().press(62_000, Press::Play).press(62_000, press.clone());
        let before = paused.clone().press(62_000, press).press(62_000, Press::Play);
        let (after, before) = (play(make, &after), play(make, &before));
        assert!(after.sound == before.sound, "a jump at the frame of a start has a blend");
    }
    let recording = play(make, &paused.press(62_000, Press::Play).press(62_000, Press::Jump(1.0)));
    stands(&recording, 62_001, State::Playing, 84_000.0);
    sheet.plays(&recording.sound, 62_096, 84_000, 3000);
}

/// Rules 35 and 72: the blend of the jump begins, and the stop multiplies both sounds.
fn a_jump_at_the_frame_of_a_stop_counts_in_its_order(make: Make) {
    let sheet = Sheet::new(240_000);
    let at = 36_096;
    let falls = |script: Script, new: f64| {
        let recording = play(make, &script);
        stands(&recording, at + 1, State::Paused, 132_000.0);
        for k in 0..F {
            let [low, high] = blend_at(k as usize, SHORT as usize).map(|volume| f64::from(volume) * new);
            let low = if new == 0.0 { 1.0 } else { low };
            for side in 0..2 {
                let one = |place: u64| f64::from(sheet.frames[(place + k) as usize][side]);
                let wanted = down(k) * (low * one(36_000) + high * one(132_000));
                let got = f64::from(recording.sound[(at + k) as usize][side]);
                assert!((got - wanted).abs() < 3e-6, "{k} frames after the stop it is {got}, and should be {wanted}");
            }
        }
    };
    falls(sheet.playing(40_000).press(at, Press::Jump(4.0)).press(at, Press::Play), 1.0);
    // The other way round the old sound falls alone, and the jump moves a paused deck.
    falls(sheet.playing(40_000).press(at, Press::Play).press(at, Press::Jump(4.0)), 0.0);
}

/// Rule 76. The jump takes the place along from its own `heard` on, by 20,000. The way back by one lap doesn't.
fn the_way_back_into_a_shorter_loop_counts_from_the_press(make: Make) {
    let sheet = Sheet::with(240_000, &[0.0, 20_000.0, 44_000.0, 70_000.0]);
    let script = sheet.quantized(44_000).press(20_196, Press::LoopBeats(1.0));
    let script = script.press_heard(42_096, 39_000, Press::Jump(-1.0));
    let recording = play(make, &script.press_heard(42_196, 39_496, Press::Play));
    stands(&recording, 42_097, State::Playing, 2001.0);
    stands(&recording, 42_197, State::Paused, 19_400.0);
}

/// Rule 76: an Exit never goes back to a lap from before a new size.
fn exit_after_a_new_size_and_one_more_lap(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet.quantized(90_000).press(196, Press::LoopBeats(2.0)).press(40_096, Press::LoopHalve);
    let recording = play(make, &script.press_heard(48_196, 39_000, Press::LoopExit));
    no_loop(&recording, 48_197);
    sheet.plays(&recording.sound, 48_096, 0, 40_000);
}

/// Rule 77. Lap 2 has 0.4 of a frame left, and lap 3 has 0.4 too much.
fn the_rest_after_a_way_back_is_the_one_of_that_lap(make: Make) {
    let sheet = Sheet::with(240_000, &steady(20_671.2, 240_000));
    // Lap 3 begins at output frame 62,110, and the Exit still heard lap 2. That one plays 41,342 behind.
    let script = sheet.quantized(90_000).press(196, Press::LoopBeats(1.0)).press_heard(62_200, 62_000, Press::LoopExit);
    let script = script.press(67_000, Press::LoopBeats(1.0));
    let recording = play(make, &script);
    loop_is(&recording, 67_001, 20_671, 20_671.2, Some(1.0));
    // So the next lap comes after 20,671.6, which is 20,672.
    stands(&recording, 82_780, State::Playing, 41_342.0);
    stands(&recording, 82_781, State::Playing, 20_671.0);
    // A pause doesn't know the rest (rule 33).
    stands(&play(make, &script.press(82_780, Press::Play)), 82_781, State::Paused, 20_671.0);
}

/// Rule 75: then the start is the place itself.
fn a_small_loop_without_a_beat_or_a_point_starts_here(make: Make) {
    // The first beat is more than half a beat away.
    let sheet = Sheet::with(240_000, &[30_000.0, 54_000.0, 78_000.0]);
    let recording = play(make, &sheet.quantized(11_000).press(10_096, Press::LoopBeats(0.25)));
    loop_is(&recording, 10_097, 10_000, 6000.0, Some(0.25));
    // The nearest point is at -500.
    let sheet = Sheet::with(240_000, &[5500.0, 29_500.0, 53_500.0]);
    let recording = play(make, &sheet.quantized(2000).press(1096, Press::LoopBeats(0.25)));
    loop_is(&recording, 1097, 1000, 6000.0, Some(0.25));
}

/// Rule 76. The first beat is 48,000 long, and 1/32 of it is 1,500. For the second one it is 375.
fn the_smallest_size_is_of_the_beat_of_the_start(make: Make) {
    let sheet = Sheet::with(240_000, &[0.0, 48_000.0, 60_000.0, 72_000.0]);
    for (start, length) in [(40_000, 2000.0), (47_000, 2000.0), (50_000, 1000.0)] {
        let script = sheet
            .playing(56_000)
            .press(start + S, Press::LoopIn)
            .press(start + S + 2000, Press::LoopOut)
            .press(start + S + 2100, Press::LoopHalve);
        loop_is(&play(make, &script), start + S + 2101, start, length, None);
    }
}

/// Rule 28. The start is beat 1.5 of [`LIVE`], and the end is pressed at 80,000. Beat 2.5 is at 59,500 and beat 3.5 at
/// 84,250, so the loop has two beats. It ends off the beat, as it starts.
fn off_the_beat(sheet: &Sheet, frames: u64) -> Script {
    sheet
        .playing(frames)
        .press(35_596, Press::LoopIn)
        .press(36_000, Press::Quantize(true))
        .press(80_096, Press::LoopOut)
}

/// Rules 74 and 76.
fn a_loop_off_the_beat_is_halved_and_doubled_in_beats(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    let script = off_the_beat(&sheet, 84_000)
        .press(81_096, Press::LoopHalve)
        .press(82_000, Press::LoopDouble)
        .press(83_000, Press::LoopDouble);
    let recording = play(make, &script);
    loop_is(&recording, 80_097, 35_500, 48_750.0, Some(2.0));
    loop_is(&recording, 81_097, 35_500, 24_000.0, Some(1.0));
    // One lap of 24,000 back.
    stands(&recording, 81_097, State::Playing, 57_001.0);
    sheet.blends(&recording.sound, 81_096, SHORT, 81_000, 57_000);
    loop_is(&recording, 82_001, 35_500, 48_750.0, Some(2.0));
    // Beat 5.5 is at 132,000.
    loop_is(&recording, 83_001, 35_500, 96_500.0, Some(4.0));
}

/// Rules 74 and 79.
fn a_jump_takes_a_loop_off_the_beat_along(make: Make) {
    let sheet = Sheet::with(240_000, &LIVE);
    let recording = play(make, &off_the_beat(&sheet, 86_000).press(81_096, Press::Jump(-1.0)));
    // From beat 0.5 at 12,000 to beat 2.5 at 59,500. The start moves by 23,500.
    loop_is(&recording, 81_097, 12_000, 47_500.0, Some(2.0));
    stands(&recording, 81_097, State::Playing, 57_501.0);
    stands(&recording, 83_095, State::Playing, 59_499.0);
    stands(&recording, 83_096, State::Playing, 12_000.0);
    sheet.next_lap(&recording.sound, 83_096, 59_500, 12_000);
    sheet.plays(&recording.sound, 83_096, 12_000, 2000);
}

/// Rule 28. The ends are at 54,000, 78,000 and 102,000. The last one is the nearest, and it is after the end of the track.
fn loop_out_near_the_end_takes_fewer_beats(make: Make) {
    let sheet = Sheet::new(100_000);
    let script = sheet
        .playing(102_000)
        .press(30_096, Press::LoopIn)
        .press(31_000, Press::Quantize(true))
        .press(99_596, Press::LoopOut)
        .press(101_000, Press::LoopDouble)
        .press(101_500, Press::LoopHalve);
    let recording = play(make, &script);
    loop_is(&recording, 99_597, 30_000, 48_000.0, Some(2.0));
    stands(&recording, 99_597, State::Playing, 51_501.0);
    // Four beats don't fit.
    loop_is(&recording, 101_001, 30_000, 48_000.0, Some(2.0));
    loop_is(&recording, 101_501, 30_000, 24_000.0, Some(1.0));
}

/// Rule 28: if not even one beat fits, nothing happens, and the start stays marked.
fn loop_out_without_room_for_a_beat_keeps_the_mark(make: Make) {
    let sheet = Sheet::new(100_000);
    let script = sheet
        .playing(99_800)
        .press(80_096, Press::LoopIn)
        .press(81_000, Press::Quantize(true))
        .press(99_096, Press::LoopOut)
        .press(99_196, Press::Quantize(false))
        .press(99_296, Press::LoopOut)
        .press(99_396, Press::LoopHalve);
    let recording = play(make, &script);
    no_loop(&recording, 99_097);
    assert_eq!(before(&recording, 99_097).mark, Some(80_000));
    // Without quantize the end is the place itself, and the loop has no number of beats.
    loop_is(&recording, 99_297, 80_000, 19_200.0, None);
    loop_is(&recording, 99_397, 80_000, 9600.0, None);
}

/// Rule 28: only the start was rounded, so the end may be up to one frame after the track.
fn a_loop_to_the_last_beat_keeps_its_length(make: Make) {
    let sheet = Sheet::with(48_000, &[0.0, 23_999.6, 48_000.0]);
    let script = sheet
        .quantized(72_000)
        .press(24_096, Press::LoopIn)
        .press(47_096, Press::LoopOut)
        .press(50_000, Press::LoopHalve);
    let recording = play(make, &script);
    loop_is(&recording, 47_097, 24_000, 24_000.4, Some(1.0));
    stands(&recording, 48_096, State::Playing, 24_000.0);
    loop_is(&recording, 50_001, 24_000, 12_000.2, Some(0.5));
}

/// Rule 29. A loop of one beat, and an Exit that comes after the jump of somebody who heard the end of the loop. For every
/// later press the beat after the loop is what was heard.
fn a_press_after_a_late_exit_means_the_lap_that_was_heard(make: Make) {
    let sheet = Sheet::new(240_000);
    let exit = sheet.quantized(60_000).press(196, Press::LoopBeats(1.0)).press_heard(24_500, 24_000, Press::LoopExit);
    let recording = play(make, &exit.clone().press_heard(24_600, 24_110, Press::LoopBeats(1.0)));
    sheet.blends(&recording.sound, 24_500, SHORT, 404, 24_404);
    loop_is(&recording, 24_601, 24_000, 24_000.0, Some(1.0));
    sheet.plays(&recording.sound, 24_500 + SHORT, 24_404 + SHORT, 20_000);
    // A pause too, and the jump after the Exit counts for both.
    let script = exit.press_heard(24_600, 24_600, Press::Jump(1.0)).press_heard(24_700, 24_110, Press::Play);
    stands(&play(make, &script), 24_701, State::Paused, 24_014.0);
}

/// A loop of a quarter of a beat from 0 to 6,000. Lap 1 begins at output frame 6,096, and lap 2 at 12,096. The Exit comes in
/// the blend between the two, and still heard lap 0. So it waits for the end of the blend.
fn exit_two_laps_late(sheet: &Sheet, frames: u64) -> Script {
    sheet.quantized(frames).press(196, Press::LoopBeats(0.25)).press_heard(12_000, 6000, Press::LoopExit)
}

/// Rule 28. The place that was heard is on lap 0, and the lap that plays is lap 2.
fn a_new_loop_cancels_a_way_back_that_waits(make: Make) {
    let sheet = Sheet::new(240_000);
    // The way back itself first.
    let recording = play(make, &exit_two_laps_late(&sheet, 16_000));
    sheet.next_lap(&recording.sound, 12_096, 6000, 0);
    sheet.blends(&recording.sound, 12_096, SHORT, 0, 12_000);
    sheet.plays(&recording.sound, 12_096 + SHORT, 12_000 + SHORT, 3000);
    // 6,100 was heard, and the nearest half of a beat is at 12,000. On lap 1 it would be 0.
    let script = exit_two_laps_late(&sheet, 38_000).press_heard(12_050, 6196, Press::LoopBeats(0.5));
    let recording = play(make, &script);
    loop_is(&recording, 12_051, 12_000, 12_000.0, Some(0.5));
    stands(&recording, 12_051, State::Playing, 5955.0);
    sheet.next_lap(&recording.sound, 12_096, 6000, 0);
    sheet.plays(&recording.sound, 12_096, 0, 24_000 - B);
    stands(&recording, 36_096, State::Playing, 12_000.0);
}

/// Rule 38.
fn another_card_goes_on_where_a_way_back_leads(make: Make) {
    let sheet = Sheet::new(240_000);
    let recording = play(make, &exit_two_laps_late(&sheet, 14_000).rate(12_050, 96_000));
    // Lap 0 is at 11,954 there. A start lasts 192 output frames now.
    stands(&recording, 12_051, State::Playing, 11_954.0);
    place_is(&recording, 12_050 + 192 + 100, 12_004.0);
}

/// Rule 29: the Exit goes back to a place after the end of the track, so the jump at the same frame finds a paused deck.
fn a_way_back_past_the_end_pauses_before_the_next_press(make: Make) {
    let sheet = Sheet::new(26_000);
    let script = sheet.quantized(28_000).press(196, Press::LoopBeats(1.0));
    let script = script.press_heard(26_200, 24_000, Press::LoopExit);
    let recording = play(make, &script);
    stands(&recording, 26_201, State::Paused, 26_000.0);
    // The lap that played falls as in a blend.
    sheet.blends(&recording.sound, 26_200, SHORT, 2104, 26_104);
    let recording = play(make, &script.press(26_200, Press::Jump(-1.0)));
    stands(&recording, 26_201, State::Paused, 2000.0);
}

/// Rule 33. Two beats of 7,000.4 are 14,001 frames, and one is 7,000. So one lap of the new size before 14,000 is still the
/// first frame of the next lap.
fn a_paused_deck_on_the_last_frame_of_a_lap_goes_to_the_start(make: Make) {
    let sheet = Sheet::with(100_000, &steady(7000.4, 100_000));
    let script = sheet.quantized(17_000).press(196, Press::LoopBeats(2.0)).press(14_096, Press::Play);
    let recording = play(make, &script.press(16_000, Press::LoopHalve));
    stands(&recording, 16_000, State::Paused, 14_000.0);
    stands(&recording, 16_001, State::Paused, 0.0);
    loop_is(&recording, 16_001, 0, 7000.4, Some(1.0));
}

/// Rule 34: the beat that ends the loop is its start, also where a jump has taken it.
fn a_cue_near_the_end_of_a_loop_that_jumped(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = four_beats(&sheet, 99_000)
        .press(60_096, Press::Jump(1.0))
        .press(95_096, Press::Play)
        .press(98_000, Press::CueDown);
    let recording = play(make, &script);
    stands(&recording, 98_000, State::Paused, 119_000.0);
    stands(&recording, 98_001, State::Paused, 24_000.0);
    assert_eq!(before(&recording, 98_001).cue, 24_000);
    loop_is(&recording, 98_001, 24_000, 96_000.0, Some(4.0));
}

/// Rule 31, with everything else that blends: only the jump of a loop has the length that is set.
fn the_length_of_the_blend_can_be_set(make: Make) {
    let sheet = Sheet::new(240_000);
    for ms in [5_u32, 20, 40] {
        let play = |script: &Script| {
            let mut deck = make(R);
            deck.set_loop_blend(f64::from(ms));
            run(&mut *deck, script, &Blocks::Same(64))
        };
        let frames = u64::from(ms) * 48;
        let halved = play(&four_beats(&sheet, 100_000).press(60_096, Press::LoopHalve));
        sheet.blends(&halved.sound, 60_096, SHORT, 60_000, 12_000);
        sheet.blends(&halved.sound, 96_096 - frames, frames, 48_000 - frames as i64, -(frames as i64));
        sheet.plays(&halved.sound, 96_096, 0, 3000);
        // 1,000 frames before the new end, which is too late for the longest one.
        let near = play(&four_beats(&sheet, 52_000).press(47_096, Press::LoopHalve));
        let frames = frames.min(1000);
        sheet.blends(&near.sound, 48_096 - frames, frames, 48_000 - frames as i64, -(frames as i64));
        sheet.plays(&near.sound, 48_096, 0, 3000);
        let exit = sheet.quantized(60_000).press(196, Press::LoopBeats(1.0));
        let exit = play(&exit.press_heard(24_500, 24_000, Press::LoopExit));
        sheet.blends(&exit.sound, 24_500, SHORT, 404, 24_404);
        sheet.plays(&exit.sound, 24_500 + SHORT, 24_404 + SHORT, 20_000);
    }
}

/// Rule 76. The limit of 64 is for a size that is given (rule 71).
fn double_can_go_above_64_beats(make: Make) {
    let sheet = Sheet::with(240_000, &steady(1500.0, 240_000));
    let script = sheet.quantized(3000).press(196, Press::LoopBeats(64.0)).press(1000, Press::LoopDouble);
    let recording = play(make, &script.press(2000, Press::LoopDouble));
    loop_is(&recording, 1001, 0, 192_000.0, Some(128.0));
    loop_is(&recording, 2001, 0, 192_000.0, Some(128.0));
}

/// Rule 79. The beat after the first one is shorter: 1/32 of it is 7.8 ms.
fn a_jump_can_make_a_loop_shorter_than_halving_can(make: Make) {
    let sheet = Sheet::with(240_000, &[0.0, 16_000.0, 28_000.0, 40_000.0]);
    let script = sheet.quantized(9000).press(106, Press::LoopBeats(1.0 / 32.0)).press(5096, Press::Jump(1.0));
    let recording = play(make, &script.press(7000, Press::LoopHalve));
    loop_is(&recording, 5096, 0, 500.0, Some(1.0 / 32.0));
    loop_is(&recording, 5097, 16_000, 375.0, Some(1.0 / 32.0));
    loop_is(&recording, 7001, 16_000, 375.0, Some(1.0 / 32.0));
    let place = before(&recording, 8000).position;
    assert!((16_000.0..16_375.0).contains(&place), "the deck is at {place}, outside of the loop");
}

/// Rule 31. Pressed 100 frames after the end of the loop, and `left` frames before the end of the track.
fn a_late_loop_blends_no_longer_than_the_track(make: Make) {
    for (left, frames) in [(600, B), (300, 300), (SHORT, SHORT), (SHORT - 1, B)] {
        let sheet = Sheet::new(48_100 + left as usize);
        let script = sheet.quantized(60_000).press_heard(48_196, 24_196, Press::LoopBeats(1.0));
        let recording = play(make, &script);
        loop_is(&recording, 48_197, 24_000, 24_000.0, Some(1.0));
        sheet.blends(&recording.sound, 48_196, frames, 48_100, 24_100);
        sheet.plays(&recording.sound, 48_196 + frames, 24_100 + frames, 10_000);
    }
}

/// Two beats from the last one at 24,001 end at 48,002.
const NEAR_THE_END: [f64; 3] = [0.0, 12_000.5, 24_001.0];

/// Rules 75 and 76. In the first track the end is one frame after it, and in the second one two frames.
fn a_size_may_end_one_frame_after_the_track(make: Make) {
    for (frames, length, beats) in [(48_001, 24_001.0, 2.0), (48_000, 12_000.5, 1.0)] {
        let sheet = Sheet::with(frames, &NEAR_THE_END);
        let given = play(make, &sheet.quantized(52_000).press(24_096, Press::LoopBeats(2.0)));
        loop_is(&given, 24_097, 24_001, length, Some(beats));
        let script = sheet.quantized(52_000).press(24_096, Press::LoopBeats(1.0)).press(25_000, Press::LoopDouble);
        loop_is(&play(make, &script), 25_001, 24_001, length, Some(beats));
        if beats == 2.0 {
            // The deck doesn't stop at the end. There is one frame of silence in the old lap.
            sheet.next_lap(&given.sound, 48_098, 48_002, 24_001);
            stands(&given, 48_098, State::Playing, 24_001.0);
            sheet.plays(&given.sound, 48_098, 24_001, 3000);
        }
    }
}

/// Rule 80, on the same two tracks.
fn a_loop_may_jump_to_one_frame_after_the_track(make: Make) {
    for (frames, start, place) in [(48_001, 24_001, 34_002.0), (48_000, 0, 10_001.0)] {
        let sheet = Sheet::with(frames, &NEAR_THE_END);
        let script = sheet.quantized(12_000).press(196, Press::LoopBeats(2.0)).press(10_096, Press::Jump(2.0));
        let recording = play(make, &script);
        loop_is(&recording, 10_097, start, 24_001.0, Some(2.0));
        stands(&recording, 10_097, State::Playing, place);
    }
}

/// Rules 29 and 72. Lap 1 begins at output frame 96,096. The Exit comes in the blend of a beat jump, and still heard lap 0, so
/// it waits. One more jump waits for the same blend, and one blend goes to where both lead.
fn a_way_back_that_takes_a_jump_along_begins_once(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = four_beats(&sheet, 101_000)
        .press(97_000, Press::Jump(1.0))
        .press_heard(97_100, 95_000, Press::LoopExit)
        .press(97_150, Press::Jump(1.0))
        .press(97_500, Press::Jump(-1.0));
    let recording = play(make, &script);
    sheet.blends(&recording.sound, 97_000, SHORT, 904, 24_904);
    sheet.blends(&recording.sound, 97_240, SHORT, 25_144, 145_144);
    sheet.plays(&recording.sound, 97_480, 145_384, 20);
    // No blend goes on any more, so the next jump begins at once.
    sheet.blends(&recording.sound, 97_500, SHORT, 145_404, 121_404);
    sheet.plays(&recording.sound, 97_740, 121_644, 3000);
}

/// Rules 75 and 76. 10 ms are 480 frames. 1/32 of the first beat is half a thousandth of a frame less, and of the second one
/// two thousandths.
fn a_thousandth_of_a_frame_is_left_for_rounding(make: Make) {
    for (gap, fits) in [(15_359.984, true), (15_359.936, false)] {
        let sheet = Sheet::with(240_000, &steady(gap, 240_000));
        let recording = play(make, &sheet.quantized(1000).press(196, Press::LoopBeats(1.0 / 32.0)));
        if fits {
            loop_is(&recording, 197, 0, gap / 32.0, Some(1.0 / 32.0));
        } else {
            no_loop(&recording, 197);
        }
        let script = sheet.quantized(1000).press(196, Press::LoopBeats(1.0 / 16.0)).press(296, Press::LoopHalve);
        let size = if fits { 1.0 / 32.0 } else { 1.0 / 16.0 };
        loop_is(&play(make, &script), 297, 0, gap * size, Some(size));
    }
}

/// Rules 3, 31, 32 and 80. The loop comes 12,000 frames after its end, so the deck is back in it before the jump at the same
/// frame counts. The place that it has left would be past the end of the track after three beats.
fn a_jump_at_the_frame_of_a_late_loop_counts_from_the_new_lap(make: Make) {
    let sheet = Sheet::new(120_000);
    let by_hand = sheet.quantized(64_000).press(196, Press::LoopIn).press_heard(60_096, 48_096, Press::LoopOut);
    let automatic = sheet.quantized(64_000).press_heard(60_096, 24_096, Press::LoopBeats(1.0));
    for (script, start, beats, place) in [(by_hand, 72_000, 2.0, 84_000), (automatic, 96_000, 1.0, 108_000)] {
        let recording = play(make, &script.press(60_096, Press::Jump(3.0)));
        loop_is(&recording, 60_097, start, beats * BEAT as f64, Some(beats));
        stands(&recording, 60_097, State::Playing, (place + 1) as f64);
        sheet.blends(&recording.sound, 60_096, SHORT, 60_000, place);
        sheet.plays(&recording.sound, 60_096 + SHORT, place as u64 + SHORT, 3000);
    }
}

/// Rule 29. The loop goes from 6,000 to 12,000, and lap 2 begins at output frame 18,096. In its blend, one frame has a jump
/// back by the length of the loop and an Exit that heard lap 0. With the jump, lap 0 is where lap 1 was: at the sound that the
/// blend leaves. So the way back doesn't wait.
fn a_jump_back_and_an_exit_at_one_frame_turn_the_blend_back(make: Make) {
    let sheet = Sheet::new(240_000);
    let script = sheet.quantized(22_000).press(6196, Press::LoopBeats(0.25)).press(18_000, Press::Jump(-0.25));
    let recording = play(make, &script.press_heard(18_000, 12_000, Press::LoopExit));
    stands(&recording, 18_000, State::Playing, 11_904.0);
    stands(&recording, 18_001, State::Playing, 11_905.0);
    let begun = 18_000 - (18_096 - B);
    for k in 0..SHORT {
        let first = if begun + k < B { f64::from(blend_at((begun + k) as usize, B as usize)[1]) } else { 1.0 };
        let new = first * f64::from(blend_at(k as usize, SHORT as usize)[0]);
        for side in 0..2 {
            let at = |place: u64| f64::from(sheet.frames[(place + k) as usize][side]);
            let (got, wanted) =
                (f64::from(recording.sound[(18_000 + k) as usize][side]), at(5904) * new + at(11_904) * (1.0 - new));
            assert!((got - wanted).abs() < 3e-6, "{k} frames after the Exit it is {got}, and should be {wanted}");
        }
    }
    sheet.plays(&recording.sound, 18_000 + SHORT, 11_904 + SHORT, 3000);
}

/// Rule 76. The new size comes in the blend to lap 1, which is lap 0 of the new count then. The loop has 750 frames, so its
/// next lap begins at output frame 24,846, and its blend has 375 frames. The Exit comes in that blend.
fn exit_goes_back_to_the_first_lap_of_a_new_size(make: Make) {
    let sheet = Sheet::new(240_000);
    // The old lap was heard in both cases: before the new size, and after it.
    for (heard, place) in [(23_650, 0), (23_800, 750)] {
        let script =
            sheet.quantized(29_000).press(196, Press::LoopBeats(1.0)).press(23_700, Press::LoopBeats(1.0 / 32.0));
        let recording = play(make, &script.press_heard(24_600, heard, Press::LoopExit));
        sheet.plays(&recording.sound, 24_846, place, 3000);
    }
}
