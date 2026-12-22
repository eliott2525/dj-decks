//! The rules of "Exact rules: loops" in `engine/SPEC.md`, at least one test for each. The number in the name is the number
//! of the rule. Every expected value is worked out by hand, from the rule.
//!
//! Each test runs on two decks: `reference_deck::...` on the slow deck of `tests/reference`, and `real_deck::...` on
//! `deck_core::Engine`.
//!
//! All use 44,100 Hz for the file and the card. A track started from its first frame at output frame 0 has its frame `p`
//! at output frame `p + 88`. Most loops go from 10,000 to 30,000. `B` is the length of a blend. It comes from `LOOP_MS`,
//! and the tests hold for any value from 5 to 50 ms, with any volumes in `blend`.
//!
//! # Where the rules can be read in two ways
//!
//! These tests and the reference deck take the reading that is best for a DJ. The spec now says the first and the third
//! in its own words, and most of the others:
//!
//! - **Rules 33 and 34, the end of a loop whose length has a fraction.** It is the first track frame of the next lap,
//!   `start + O(1)`, and not `start + length`. If not, a loop of 7000.25 frames has one paused place, the frame 7000, that
//!   is before the end and already in the next lap. Play from there would blend over the first kick. And a cue point on
//!   the beat that ends the loop would keep the loop or not, depending on how that beat was rounded.
//! - **Rule 38, a card that changes when the position is past the end of the loop.** It goes back as in rule 33. The old
//!   card is silent already, so nothing is lost, and the first kick stays whole.
//! - **Rules 24 and 37, a paused deck past the real end of a track, with a loop that is cut there.** It goes back as in
//!   rule 33, or Play would do nothing with a loop on.
//! - **Rule 37, laps after a loop was cut.** They count from 0 again, from the lap that plays. The laps before were
//!   longer.
//! - **Rule 29, an Exit heard before Loop out took effect.** What was heard was lap 0, so the track goes back to it.
//! - **Rule 29, a new loop before the way back has begun.** It cancels the way back, and the lap that plays is lap 0. If
//!   not, the deck would go to a place outside the new loop for one blend, and then jump again.
//! - **Rules 29 and 35, an Exit and a stop at the same output frame.** The presses count in their order. So if no blend is
//!   going on, the way back begins first, and the stop multiplies it.
//! - **Rules 16 and 28, Loop out at the end of the track while Cue is still held.** The deck then stands in the loop, but
//!   Play still does nothing before the release.
//! - **Rule 29, a way back that leads past the end of the track.** The deck pauses at the end at once (rule 12). The lap
//!   that played goes on falling, or it would click.
//! - **Rules 10, 13 and 29, Play heard just before such an end.** What was heard since the jump counts on the lap that is
//!   past the end. So the deck pauses on the last frame, and doesn't go back into the old loop.
//! - **Rules 28 and 29, a new loop before the way back has begun, set with what was heard since the jump.** The loop is
//!   where rule 29 puts it, on the lap of the Exit. But the way back is cancelled, so the lap that plays first goes on
//!   from the old start to the new loop. It takes an Exit two laps late and both presses during one blend.
//!   What was heard before still counts on the lap of the Exit.
//! - **Rule 34, inside the loop.** From the start to the frame before the next lap. A deck that is paused before the start
//!   follows the ordinary rule, also when the nearest beat is the end.
//! - **Rule 32, the first frame of a blend.** The position that belongs to it already follows the blend, also in the
//!   status just before it. So after a late Exit the position never shows the start of the loop for one frame.
//! - **Rules 11 and 32, a blend during a start.** For 2 ms the position is the starting point, whatever the laps do.
//!   An Exit heard then goes back to the lap of that point.
//! - **Rules 27 and 28, a track that has just ended while the owner still heard it.** The deck is paused at the end. Loop
//!   in does nothing. Loop out ends the loop at the end of the track, and the deck waits at the start of the loop.
//! - **Rule 28, beats past the end of the track.** They don't exist, as in rule 18: not for the end of the loop, not for
//!   the length of a beat, and not to count two beats.
//! - **Rule 28, the nearest end.** It is the exact end, with its fraction, and not the start as a whole frame plus the
//!   length. The two differ by half a frame at most.
//! - **Rule 28, 10 ms.** They are counted in the time of the file, without rounding.
//! - **Rule 31, a jump that is past, with another one near.** Only the jump to the next lap can make a blend shorter. When
//!   Loop out comes laps late, the blend lasts `B` frames, also when the lap it lands in is nearly over.
//! - **Rules 26 and 38, a card that changes while a way back waits that leads past the end of the track.** The deck stands
//!   on the last frame.
//! - **Rule 34, up to one frame after the end of the track.** A beat exactly one frame after it counts too, as in rule 28.
//! - **Rule 31, a late blend just before the end of the track.** The decoded part ends there too, so the blend ends with
//!   it. If not, the old lap would stop in the middle of the blend, and click in a file that ends loudly.
//! - **Rule 28, one frame after the end of the track.** It is counted from the start as a whole frame plus the length.
//! - **Rules 28 and 33, Loop out on a deck at the very end, when the loop ends one frame later.** The deck goes to the
//!   start of the loop. If not, it would stand at the end with a loop on, and Play would do nothing.
//! - **Rule 37, sound that comes back during the blend of a jump that is in time.** The new lap sounds alone, also before
//!   its first frame. The old lap alone would have to stop hard at the jump.
//! - **Rules 31 and 37, a blend that lost its old lap.** The next one still waits for its last frame, because the laps go
//!   on at the same moments.

mod reference;

use deck_bench::run::{Recording, Script};
use deck_bench::tracks;
use deck_core::{CHUNK, Frame, Press, State};
use reference::tools::*;

on_both_decks! {
    rule_27_loop_in_marks_what_was_heard_and_moves_the_cue_point_there,
    rule_27_loop_in_on_a_paused_deck_marks_the_position,
    rule_27_loop_in_with_quantize_takes_the_beat_of_rule_18,
    rule_27_loop_in_during_a_start_marks_the_starting_point,
    rule_27_a_second_loop_in_replaces_the_first,
    rule_27_loop_in_does_nothing_in_a_loop_or_without_a_track_or_at_the_end,
    rule_28_loop_out_ends_the_loop_where_it_was_heard,
    rule_28_loop_out_does_nothing_without_a_start_or_in_a_loop,
    rule_28_with_quantize_the_end_is_the_nearest_beat_with_its_fraction,
    rule_28_with_quantize_a_loop_is_never_shorter_than_one_beat,
    rule_28_with_quantize_a_loop_lasts_whole_beats_from_any_start,
    rule_28_with_quantize_an_end_between_two_beats_takes_the_smaller_loop,
    rule_28_with_quantize_a_loop_takes_the_most_beats_that_fit_in_the_track,
    rule_28_with_one_beat_the_loop_ends_where_it_was_heard,
    rule_28_a_beat_on_the_very_end_of_the_track_counts,
    rule_28_a_beat_past_the_end_of_the_track_does_not_count,
    rule_28_without_room_for_a_whole_beat_nothing_happens,
    rule_28_a_loop_that_ends_up_to_one_frame_after_the_track_keeps_its_length,
    rule_28_loop_out_at_the_very_end_of_the_track_goes_back_to_the_start,
    rule_28_less_than_10_ms_is_no_loop_and_keeps_the_start,
    rule_28_loop_out_works_on_a_paused_deck_without_a_sound,
    rule_28_loop_out_at_the_end_with_cue_held_does_not_wake_play,
    rule_29_exit_plays_on_past_the_end_without_a_jump,
    rule_29_exit_forgets_the_start,
    rule_29_exit_just_before_the_blend_stops_the_jump,
    rule_29_exit_during_the_blend_turns_it_back,
    rule_29_exit_during_a_late_blend_turns_it_back_or_stays,
    rule_29_exit_during_a_blend_waits_when_an_earlier_lap_was_heard,
    rule_29_a_stop_multiplies_a_way_back,
    rule_29_a_new_loop_waits_for_the_end_of_a_way_back,
    rule_29_the_track_can_end_during_a_way_back,
    rule_29_exit_after_the_blend_goes_back_to_the_lap_that_was_heard,
    rule_29_exit_heard_in_the_new_lap_stays_in_it,
    rule_29_exit_goes_back_by_several_short_laps,
    rule_29_exit_heard_before_the_loop_was_on_goes_back_to_the_straight_track,
    rule_29_a_way_back_past_the_end_of_the_track_lets_the_old_lap_fall,
    rule_29_play_heard_before_a_way_back_past_the_end_pauses_where_it_was_heard,
    rule_29_the_same_when_the_way_back_waited_and_the_loop_ends_after_the_track,
    rule_29_a_way_back_lasts_5_ms_whatever_length_is_set,
    rule_29_what_a_kick_after_the_loop_loses,
    rule_29_a_way_back_begins_before_a_pause_at_the_same_frame,
    rule_29_a_new_loop_cancels_a_way_back_that_has_not_begun,
    rule_28_what_was_heard_before_a_cancelled_way_back_counts_on_the_old_lap,
    rule_29_what_was_heard_since_the_jump_counts_on_the_lap_the_exit_goes_back_to,
    rule_29_what_was_heard_before_a_way_back_that_waits_counts_on_that_lap_too,
    rule_29_an_exit_heard_during_a_start_goes_back_to_the_lap_of_the_starting_point,
    rule_30_every_lap_begins_on_the_start_and_the_fraction_is_carried,
    rule_30_half_a_frame_goes_to_the_higher_one,
    rule_31_the_blend_length_can_be_changed,
    rule_31_the_blend_ends_at_the_jump_and_the_first_kick_is_whole,
    rule_31_a_short_loop_blends_for_half_its_length_rounded_down,
    rule_31_a_late_loop_out_lands_as_late_after_the_start,
    rule_31_a_loop_out_many_laps_late_takes_the_last_lap_that_has_begun,
    rule_31_a_blend_that_begins_late_ends_at_the_jump_but_lasts_5_ms,
    rule_31_a_play_just_before_the_end_blends_for_what_is_left,
    rule_31_a_late_blend_ends_where_the_decoded_part_ends,
    rule_31_a_late_blend_ends_with_the_track,
    rule_31_a_blend_waits_until_the_one_before_it_is_over,
    rule_32_the_position_goes_to_the_start_at_the_jump,
    rule_32_after_a_late_loop_out_the_position_is_in_the_new_lap_at_once,
    rule_32_after_a_late_exit_the_position_never_goes_back_to_the_start,
    rule_33_pause_goes_back_to_the_lap_that_was_heard_and_keeps_the_loop,
    rule_33_a_pause_past_the_end_goes_back_by_whole_laps,
    rule_33_loop_out_on_a_paused_deck_past_the_end_goes_back_too,
    rule_33_a_pause_on_the_first_frame_of_the_next_lap_is_at_the_start,
    rule_33_a_pause_that_goes_back_onto_the_next_lap_is_at_the_start,
    rule_34_cue_goes_to_the_start_and_keeps_the_loop,
    rule_34_a_cue_point_on_the_beat_that_ends_the_loop_turns_it_off,
    rule_34_cue_inside_the_loop_nearest_to_its_end_goes_to_the_start,
    rule_34_a_beat_at_the_end_of_the_track_counts_as_the_end_of_the_loop,
    rule_34_cue_before_the_loop_nearest_to_its_end_turns_it_off,
    rule_34_cue_without_a_beat_that_is_near_takes_the_place_itself,
    rule_34_a_cue_point_one_frame_before_the_end_turns_the_loop_off,
    rule_34_a_cue_point_after_the_end_turns_the_loop_off,
    rule_34_a_cue_point_before_the_start_plays_into_the_loop,
    rule_35_a_start_multiplies_both_laps,
    rule_35_a_stop_multiplies_both_laps,
    rule_35_no_jump_begins_during_a_stop,
    rule_36_a_loop_that_ends_with_the_track_jumps_instead_of_pausing,
    rule_36_before_the_first_frame_a_blend_is_silent,
    rule_37_a_loop_only_needs_its_own_part_decoded,
    rule_37_laps_go_on_while_the_sound_is_away,
    rule_37_a_loop_out_in_a_hole_brings_the_sound_back_once,
    rule_37_sound_that_comes_back_during_a_blend_is_the_new_lap_alone,
    rule_37_a_loop_past_the_real_end_ends_there,
    rule_37_a_loop_up_to_one_frame_past_the_real_end_keeps_its_length,
    rule_37_a_loop_with_less_than_10_ms_left_is_off,
    rule_37_a_paused_deck_past_the_real_end_goes_back_into_the_loop,
    rule_37_a_start_past_the_real_end_is_forgotten,
    rule_37_the_position_is_never_past_the_real_end,
    rule_38_another_card_keeps_the_loop_and_counts_its_laps_from_0,
    rule_38_another_card_drops_a_blend,
    rule_38_another_card_goes_on_from_where_a_way_back_leads,
    rule_39_a_new_track_forgets_the_loop_and_the_start,
    rule_39_presses_meant_for_the_old_track_are_ignored,
    rule_39_switching_quantize_never_moves_a_loop,
}

const START: u64 = 10_000;
const END: u64 = 30_000;
const LENGTH: u64 = END - START;

/// Beats of 5000 frames, with one on the start and one on the end of the usual loop.
const BEATS: [f64; 8] = [5000.0, 10_000.0, 15_000.0, 20_000.0, 25_000.0, 30_000.0, 35_000.0, 40_000.0];

/// A deck that plays from the first frame of `track`, with these beats.
fn playing(frames: u64, track: usize, beats: &[f64]) -> Script {
    Script::new(frames).press(0, load_with_beats(R, &places(track), beats)).press(0, Press::Play)
}

/// The deck that plays the usual loop, the output frame of its first jump, and `B`.
fn usual_loop(more: u64) -> (Script, u64, u64) {
    let (script, zero) = loop_playing(START, END, load(R, &places(60_000)), more);
    (script, zero + LENGTH, blend_frames(R, LENGTH as f64))
}

fn position(recording: &Recording, n: u64) -> f64 {
    before(recording, n).position
}

fn rule_27_loop_in_marks_what_was_heard_and_moves_the_cue_point_there(make: Make) {
    let played = play(make, &playing(20_000, 30_000, &[]).press_heard(10_500, 10_088, Press::LoopIn));
    no_loop(&played, 10_500, None);
    cue_is(&played, 10_500, 0);
    no_loop(&played, 10_501, Some(10_000));
    cue_is(&played, 10_501, 10_000);
    stands(&played, 10_501, State::Playing, 10_413.0);
    plays_exactly(&played.sound, S, &places(30_000), 0, 19_000);
}

fn rule_27_loop_in_on_a_paused_deck_marks_the_position(make: Make) {
    let script = longer(paused_at(5000, load(R, &places(20_000))), 2000).press_heard(6000, 5500, Press::LoopIn);
    let played = play(make, &script);
    no_loop(&played, 6001, Some(5000));
    cue_is(&played, 6001, 5000);
    stands(&played, 6001, State::Paused, 5000.0);
    silent(&played.sound, 5088 + F, 8000);
}

fn rule_27_loop_in_with_quantize_takes_the_beat_of_rule_18(make: Make) {
    // Half of the last gap is 3499.7, so the last beat reaches up to 18,499.7.
    let beats = [1000.4, 8000.6, 15_000.0];
    for (place, start) in [(9000, 8001), (4400, 1000), (18_499, 15_000), (18_500, 18_500)] {
        let quantized = playing(20_000, 30_000, &beats).press(0, Press::Quantize(true));
        let played = play(make, &quantized.press(place + S, Press::LoopIn));
        no_loop(&played, place + S + 1, Some(start));
        cue_is(&played, place + S + 1, start);
        stands(&played, place + S + 1, State::Playing, (place + 1) as f64);

        // Paused, the position goes there too.
        let track = load_with_beats(R, &places(30_000), &beats);
        let script = longer(paused_at(place, track), 500)
            .press(place + 1000, Press::Quantize(true))
            .press(place + 1000, Press::LoopIn);
        let played = play(make, &script);
        no_loop(&played, place + 1001, Some(start));
        cue_is(&played, place + 1001, start);
        stands(&played, place + 1001, State::Paused, start as f64);
    }
}

fn rule_27_loop_in_during_a_start_marks_the_starting_point(make: Make) {
    // Heard before the starting point sounded, at 6088.
    let script = longer(paused_at(5000, load(R, &places(20_000))), 2000).press(6000, Press::Play).press_heard(
        6400,
        6050,
        Press::LoopIn,
    );
    no_loop(&play(make, &script), 6401, Some(5000));
}

fn rule_27_a_second_loop_in_replaces_the_first(make: Make) {
    let script = playing(12_000, 30_000, &[])
        .press(4088, Press::LoopIn)
        .press(7088, Press::LoopIn)
        .press(11_088, Press::LoopOut);
    let played = play(make, &script);
    no_loop(&played, 7088, Some(4000));
    no_loop(&played, 7089, Some(7000));
    cue_is(&played, 7089, 7000);
    loop_is(&played, 11_089, 7000, 4000.0);
}

fn rule_27_loop_in_does_nothing_in_a_loop_or_without_a_track_or_at_the_end(make: Make) {
    let (script, jump, _) = usual_loop(30_000);
    let played = play(make, &script.press(jump + 5000, Press::LoopIn));
    loop_is(&played, jump + 5001, START, LENGTH as f64);
    cue_is(&played, jump + 5001, START);

    let played = play(make, &Script::new(500).press(100, Press::LoopIn).press(200, Press::LoopOut));
    assert_eq!(before(&played, 500), deck_core::Status { frame: 500, ..Default::default() });

    let played = play(make, &playing(5000, 3000, &[]).press(4000, Press::LoopIn));
    stands(&played, 4001, State::Paused, 3000.0);
    no_loop(&played, 4001, None);
    cue_is(&played, 4001, 0);
}

fn rule_28_loop_out_ends_the_loop_where_it_was_heard(make: Make) {
    let script = playing(32_000, 60_000, &[]).press_heard(10_400, 10_088, Press::LoopIn).press_heard(
        30_400,
        30_088,
        Press::LoopOut,
    );
    let played = play(make, &script);
    no_loop(&played, 30_400, Some(START));
    loop_is(&played, 30_401, START, LENGTH as f64);
    assert_eq!(before(&played, 30_401).state, State::Playing);
    cue_is(&played, 30_401, START);
}

fn rule_28_loop_out_does_nothing_without_a_start_or_in_a_loop(make: Make) {
    let played = play(make, &playing(20_000, 60_000, &[]).press(5000, Press::LoopOut));
    no_loop(&played, 5001, None);
    plays_exactly(&played.sound, S, &places(60_000), 0, 19_900);

    let (script, jump, frames) = usual_loop(2 * LENGTH + 2000);
    let played = play(make, &script.press(jump + 5000, Press::LoopOut));
    loop_is(&played, jump + 5001, START, LENGTH as f64);
    laps_are(&played.sound, jump - LENGTH, &places(60_000), START, &[LENGTH, 2 * LENGTH], frames);
}

fn rule_28_with_quantize_the_end_is_the_nearest_beat_with_its_fraction(make: Make) {
    // The start is rounded to 8001, and the length still goes from beat to beat: 15,000.25 - 8000.6.
    let script = playing(16_000, 60_000, &[1000.4, 8000.6, 15_000.25, 22_000.0])
        .press(0, Press::Quantize(true))
        .press(8300, Press::LoopIn)
        .press(13_000, Press::LoopOut);
    loop_is(&play(make, &script), 13_001, 8001, 6999.65);
}

fn rule_28_with_quantize_a_loop_is_never_shorter_than_one_beat(make: Make) {
    let beats = [10_000.0, 14_000.0, 19_000.0];
    // Where In and Out are pressed, whether In is quantized, and the loop.
    for (mark, quantized, out, start, length) in [
        // Out right after In, on the same beat.
        (9500, true, 10_500, 10_000, 4000.0),
        // On the last beat, a beat is as long as the last gap. Before the first one, as the first gap.
        (18_500, true, 20_000, 19_000, 5000.0),
        (2000, false, 2500, 2000, 4000.0),
        // A quarter of a beat after 10,000. The end is a quarter of the next gap after 14,000.
        (11_000, false, 11_500, 11_000, 4250.0),
        // Two beats after In, the loop has two beats.
        (9500, true, 18_000, 10_000, 9000.0),
    ] {
        let script = playing(21_000, 60_000, &beats)
            .press(0, Press::Quantize(quantized))
            .press(mark + S, Press::LoopIn)
            .press(mark + S, Press::Quantize(true))
            .press(out + S, Press::LoopOut);
        loop_is(&play(make, &script), out + S + 1, start, length);
    }
}

/// Loop in at track frame `mark` without quantize, then quantize on, then Loop out at `out`.
fn off_the_beat(track: usize, beats: &[f64], mark: u64, out: u64, more: u64) -> Script {
    playing(out + S + more, track, beats)
        .press(mark + S, Press::LoopIn)
        .press(mark + S, Press::Quantize(true))
        .press(out + S, Press::LoopOut)
}

fn rule_28_with_quantize_a_loop_lasts_whole_beats_from_any_start(make: Make) {
    // Gaps of 4000, 5000, 3000 and 6000 frames.
    let beats = [10_000.0, 14_000.0, 19_000.0, 22_000.0, 28_000.0];
    for (mark, out, length) in [
        // Half a beat after 10,000. Its ends are half a gap after 14,000, 19,000 and 22,000.
        (12_000, 12_100, 4500.0),
        (12_000, 18_600, 8500.0),
        (12_000, 24_000, 13_000.0),
        // Before the first beat the gaps are 4000: 6000 is one beat before it, 7000 is three quarters.
        (6000, 13_000, 8000.0),
        (7000, 15_200, 8250.0),
        // From half a beat before the first one to half a beat after the last one: five beats.
        (8000, 31_100, 23_000.0),
        // After the last beat the gaps are 6000.
        (31_000, 44_000, 12_000.0),
        // From the first frame of the track, two and a half beats before the first beat.
        (0, 11_500, 12_000.0),
    ] {
        let played = play(make, &off_the_beat(60_000, &beats, mark, out, 10));
        loop_is(&played, out + S + 1, mark, length);
    }
    // Quantize was on for Loop in too, but no beat was near enough (rule 18): the first one is 1.2 beats away.
    let script = playing(20_000, 60_000, &[6000.0, 11_000.0, 16_000.0])
        .press(0, Press::Quantize(true))
        .press(S, Press::LoopIn)
        .press(11_200 + S, Press::LoopOut);
    loop_is(&play(make, &script), 11_289, 0, 10_000.0);
    // The laps of such a loop begin on the start, and its fraction is carried.
    let track = places(60_000);
    let script = off_the_beat(60_000, &[10_000.0, 14_001.0, 19_002.5], 12_000, 14_500, 14_000);
    let length = 14_001.0 + 2000.0 / 4001.0 * 5001.5 - 12_000.0;
    let behind = [1.0, 2.0, 3.0].map(|lap: f64| (lap * length + 0.5).floor() as u64);
    laps_are(&play(make, &script).sound, 12_088, &track, 12_000, &behind[..2], blend_frames(R, length));
    assert_eq!(behind, [4501, 9002, 13_503]);
}

fn rule_28_with_quantize_an_end_between_two_beats_takes_the_smaller_loop(make: Make) {
    // From 11,000, the ends are at 15,000, 19,000 and so on. Then the same with a start on a beat.
    let beats = [10_000.0, 14_000.0, 18_000.0, 22_000.0];
    for (mark, out, length) in [
        (11_000, 16_999, 4000.0),
        (11_000, 17_000, 4000.0),
        (11_000, 17_001, 8000.0),
        (11_000, 21_000, 8000.0),
        (10_000, 16_000, 4000.0),
        (10_000, 16_001, 8000.0),
    ] {
        loop_is(&play(make, &off_the_beat(60_000, &beats, mark, out, 10)), out + S + 1, mark, length);
    }
    // The middle is less than a thousandth of a frame away from 16,000, on both sides, and then 0.01 before it.
    for (beat, length) in [(18_000.000_8, 4000.0), (17_999.999_2, 4000.0), (17_999.98, 7999.98)] {
        let script = off_the_beat(60_000, &[10_000.0, 14_000.0, beat, 22_000.0], 10_000, 16_000, 10);
        loop_is(&play(make, &script), 16_089, 10_000, length);
    }
}

fn rule_28_with_quantize_a_loop_takes_the_most_beats_that_fit_in_the_track(make: Make) {
    let beats = [2000.0, 6000.0, 10_000.0, 14_000.0];
    for (track, mark, out, length) in [
        // The ends are at 15,000, 19,000 and 23,000. The nearest is the last, and the track has 21,000 frames.
        (21_000, 11_000, 20_990, Some(8000.0)),
        // 19,000 is the nearest. It fits up to one frame after the end of the track.
        (19_500, 11_000, 19_400, Some(8000.0)),
        (18_999, 11_000, 18_900, Some(8000.0)),
        (18_998, 11_000, 18_900, Some(4000.0)),
        // The same for the first beat. After it, not even one fits.
        (14_999, 11_000, 14_900, Some(4000.0)),
        (14_998, 11_000, 14_900, None),
    ] {
        let played = play(make, &off_the_beat(track, &beats, mark, out, 10));
        match length {
            Some(length) => loop_is(&played, out + S + 1, mark, length),
            None => no_loop(&played, out + S + 1, Some(mark)),
        }
    }
    // The part after the last beat is shorter than a beat, so the loop ends on the last beat. Loop out comes 3000 frames
    // after that, so the deck goes to 3000 frames after the start.
    let script = playing(28_000, 17_900, &beats)
        .press(0, Press::Quantize(true))
        .press(6088, Press::LoopIn)
        .press(17_088, Press::LoopOut);
    let played = play(make, &script);
    loop_is(&played, 17_089, 6000, 8000.0);
    let frames = blend_frames(R, 8000.0);
    blends(&played.sound, 17_088, frames, &places(17_900), 17_000, 9000);
    plays_exactly(&played.sound, 17_088 + frames, &places(17_900), 9000 + frames, 5000 - 2 * frames);
    blends(&played.sound, 22_088 - frames, frames, &places(17_900), 14_000 - frames, 6000 - frames as i64);
}

fn rule_28_with_one_beat_the_loop_ends_where_it_was_heard(make: Make) {
    // Two beats are needed for a length, and the one past the end of the track doesn't count.
    for beats in [&[][..], &[10_000.0], &[10_000.0, 30_001.0]] {
        let script = off_the_beat(30_000, beats, 9000, 16_100, 10);
        loop_is(&play(make, &script), 16_189, 9000, 7100.0);
    }
}

fn rule_28_a_beat_on_the_very_end_of_the_track_counts(make: Make) {
    let script = playing(20_000, 20_000, &[5000.0, 10_000.0, 20_000.0])
        .press(0, Press::Quantize(true))
        .press(10_088, Press::LoopIn)
        .press(19_088, Press::LoopOut);
    loop_is(&play(make, &script), 19_089, 10_000, 10_000.0);
}

fn rule_28_a_beat_past_the_end_of_the_track_does_not_count(make: Make) {
    // The last gap is 5000, so two beats end at 20,000. If the beat at 22,000 counted, only one beat would fit.
    let script = playing(20_000, 20_000, &[10_000.0, 15_000.0, 22_000.0])
        .press(0, Press::Quantize(true))
        .press(10_088, Press::LoopIn)
        .press(19_088, Press::LoopOut);
    loop_is(&play(make, &script), 19_089, 10_000, 10_000.0);
}

fn rule_28_without_room_for_a_whole_beat_nothing_happens(make: Make) {
    // The length of the track, the last beat, where In is pressed, whether In is quantized, the start, and the loop.
    for (track, beat, mark, quantized, start, length) in [
        (20_000, 15_000.0, 15_000, false, 15_000, Some(5000.0)),
        // One frame after the end of the track, and one frame more.
        (20_000, 15_000.0, 15_001, false, 15_001, Some(5000.0)),
        (20_000, 15_000.0, 15_002, false, 15_002, None),
        (20_000, 15_000.0, 16_000, false, 16_000, None),
        // The start is rounded up to 15,001, so the loop would end at 20,001.75.
        (20_001, 15_000.75, 15_100, true, 15_001, Some(5000.75)),
        (20_000, 15_000.75, 15_100, true, 15_001, None),
    ] {
        let script = playing(19_000, track, &[5000.0, 10_000.0, beat])
            .press(0, Press::Quantize(quantized))
            .press(mark + S, Press::LoopIn)
            .press(mark + S, Press::Quantize(true))
            .press(mark + S + 500, Press::LoopOut)
            .press(18_000, Press::Quantize(false))
            .press(18_088, Press::LoopOut);
        let played = play(make, &script);
        let out = mark + S + 501;
        if let Some(length) = length {
            loop_is(&played, out, start, length);
            continue;
        }
        no_loop(&played, out, Some(start));
        plays_exactly(&played.sound, S, &places(track), 0, 18_000);
        // The start is still there for the next Loop out.
        loop_is(&played, 18_089, start, 18_000.0 - if quantized { beat } else { start as f64 });
    }
}

fn rule_28_a_loop_that_ends_up_to_one_frame_after_the_track_keeps_its_length(make: Make) {
    let track = places(20_000);
    // From the beat at 10,000.6 to the one on the very end. The start is rounded up, so the loop ends at 20,000.4.
    let script = playing(45_000, 20_000, &[5000.0, 10_000.6, 20_000.0])
        .press(0, Press::Quantize(true))
        .press(10_188, Press::LoopIn)
        .press(17_000, Press::LoopOut);
    let played = play(make, &script);
    loop_is(&played, 17_001, 10_001, 9999.4);
    laps_are(&played.sound, 10_089, &track, 10_001, &[9999, 19_999, 29_998], blend_frames(R, 9999.4));

    // One whole frame after the end: the last frame of each lap is silent, and the deck doesn't pause there.
    let script = playing(38_000, 20_000, &[5000.0, 10_000.0, 15_000.0])
        .press(15_089, Press::LoopIn)
        .press(15_089, Press::Quantize(true))
        .press(15_589, Press::LoopOut);
    let played = play(make, &script);
    laps_are(&played.sound, 15_089, &track, 15_001, &[5000, 10_000, 15_000], blend_frames(R, 5000.0));
    for (n, place) in [(20_087, 19_999.0), (20_088, 20_000.0), (20_089, 15_001.0)] {
        stands(&played, n, State::Playing, place);
    }
}

fn rule_28_loop_out_at_the_very_end_of_the_track_goes_back_to_the_start(make: Make) {
    // The track has ended at output frame 20,088. The loop ends with it, or one frame later.
    for start in [15_000, 15_001] {
        let script = playing(26_000, 20_000, &[5000.0, 10_000.0, 15_000.0])
            .press(start + S, Press::LoopIn)
            .press(start + S, Press::Quantize(true))
            .press(20_200, Press::LoopOut)
            .press(20_300, Press::Play);
        let played = play(make, &script);
        stands(&played, 20_200, State::Paused, 20_000.0);
        stands(&played, 20_201, State::Paused, start as f64);
        loop_is(&played, 20_201, start, 5000.0);
        silent(&played.sound, 20_088, 20_300);
        laps_are(&played.sound, 20_388, &places(20_000), start, &[5000], blend_frames(R, 5000.0));
    }
}

fn rule_28_less_than_10_ms_is_no_loop_and_keeps_the_start(make: Make) {
    for (length, on) in [(0, false), (1, false), (440, false), (441, true)] {
        let out = 5088 + length;
        let script = playing(12_000, 30_000, &[]).press(5088, Press::LoopIn).press(out, Press::LoopOut);
        let played = play(make, &script.press(9088, Press::LoopOut));
        if on {
            loop_is(&played, out + 1, 5000, length as f64);
        } else {
            no_loop(&played, out + 1, Some(5000));
            // The start is still there for the next Loop out.
            loop_is(&played, 9089, 5000, 4000.0);
        }
    }
}

fn rule_28_loop_out_works_on_a_paused_deck_without_a_sound(make: Make) {
    let played = play(make, &loop_set(START, END, load(R, &places(60_000))));
    loop_is(&played, END + S + 1, START, LENGTH as f64);
    stands(&played, END + S + 1, State::Paused, START as f64);
    // The pause of the same moment falls as usual, and nothing else sounds.
    for k in 0..F {
        let n = END + S + k;
        close(played.sound[n as usize], times(places(60_000)[(END + k) as usize], down(k, F)), 1e-6, n);
    }
    silent(&played.sound, END + S + F, END + 1000);
}

fn rule_28_loop_out_at_the_end_with_cue_held_does_not_wake_play(make: Make) {
    // A held Cue plays from 0, and the track ends at output frame 5088. Loop in took the cue point to 1000.
    let script = Script::new(7000)
        .press(0, load(R, &places(5000)))
        .press(0, Press::CueDown)
        .press(1088, Press::LoopIn)
        .press(5200, Press::LoopOut)
        .press(5300, Press::Play)
        .press(5400, Press::CueUp);
    let played = play(make, &script);
    for n in [5201, 5301, 5401] {
        loop_is(&played, n, 1000, 4000.0);
        stands(&played, n, State::Paused, 1000.0);
    }
    silent(&played.sound, 5088, 7000);
}

fn rule_29_exit_plays_on_past_the_end_without_a_jump(make: Make) {
    let (script, jump, _) = usual_loop(LENGTH + 40_000);
    let played = play(make, &script.press(jump + 5000, Press::LoopExit));
    loop_is(&played, jump + 5000, START, LENGTH as f64);
    no_loop(&played, jump + 5001, None);
    plays_exactly(&played.sound, jump, &places(60_000), START, 38_000);
    stands(&played, jump + 38_000, State::Playing, 48_000.0);
}

fn rule_29_exit_forgets_the_start(make: Make) {
    let (script, jump, _) = usual_loop(LENGTH + 30_000);
    let played = play(make, &script.press(jump + 5000, Press::LoopExit).press(jump + 25_000, Press::LoopOut));
    no_loop(&played, jump + 25_001, None);
    plays_exactly(&played.sound, jump, &places(60_000), START, 29_000);

    let script = playing(20_000, 60_000, &[]).press(5088, Press::LoopIn).press(6000, Press::LoopExit);
    let played = play(make, &script.press(15_088, Press::LoopOut));
    no_loop(&played, 6000, Some(5000));
    no_loop(&played, 6001, None);
    no_loop(&played, 15_089, None);
    // The cue point stays where Loop in put it.
    cue_is(&played, 15_089, 5000);
}

fn rule_29_exit_just_before_the_blend_stops_the_jump(make: Make) {
    let (script, jump, frames) = usual_loop(LENGTH + 10_000);
    let played = play(make, &script.press(jump - frames, Press::LoopExit));
    plays_exactly(&played.sound, jump - LENGTH, &places(60_000), START, LENGTH + 9000);
}

/// The track frames of both laps when the blend of the usual loop begins.
fn both_laps(frames: u64) -> (i64, i64) {
    ((END - frames) as i64, START as i64 - frames as i64)
}

fn rule_29_exit_during_the_blend_turns_it_back(make: Make) {
    let track = places(60_000);
    let (script, jump, frames) = usual_loop(LENGTH + 10_000);
    let begin = jump - frames;
    // The first frame of the blend, its middle, and the last places where 5 ms are left, or less.
    for left in [frames - 1, frames / 2, short() + 1, short(), short() - 1, 1] {
        let at = jump - left;
        for wait in [0, 300] {
            let played = play(make, &script.clone().press_heard(at, at - wait, Press::LoopExit));
            let sound = &played.sound;
            plays_exactly(sound, jump - LENGTH, &track, START, LENGTH - frames);
            let until = turns_back(sound, (begin, frames), at, &track, both_laps(frames), |_| 1.0);
            // With 5 ms left, the first frame after the loop is whole.
            assert_eq!(until, if left >= short() { jump } else { at + short() });
            plays_exactly(sound, until, &track, END + until - jump, 6000);
            for n in begin..jump + 2000 {
                stands(&played, n, State::Playing, (END + n - jump) as f64);
            }
        }
    }
}

fn rule_29_exit_during_a_late_blend_turns_it_back_or_stays(make: Make) {
    // Out takes effect 60 ms after the end, and the blend begins there, from 32,646 to 12,646.
    let track = places(60_000);
    let frames = blend_frames(R, LENGTH as f64);
    let late = playing(45_000, 60_000, &[]).press(10_088, Press::LoopIn).press_heard(32_734, 30_088, Press::LoopOut);
    for after in [1, frames / 2, frames - 1] {
        let at = 32_734 + after;
        // Heard before the jump, in lap 0.
        let sound = play(make, &late.clone().press_heard(at, 32_733, Press::LoopExit)).sound;
        let until = turns_back(&sound, (32_734, frames), at, &track, (32_646, 12_646), |_| 1.0);
        plays_exactly(&sound, until, &track, until - S, 6000);
        // Heard in lap 1, so the blend goes on.
        let sound = play(make, &late.clone().press(at, Press::LoopExit)).sound;
        blends(&sound, 32_734, frames, &track, 32_646, 12_646);
        plays_exactly(&sound, 32_734 + frames, &track, 12_646 + frames, 6000);
    }
}

/// Laps of 1000 frames from 10,000 on. In the middle of the blend from lap 1 to lap 2, an Exit that was heard in lap 0.
/// Returns the output frames where lap 0 begins and where the Exit takes effect, and the length of a blend.
fn exit_two_laps_late(more: u64) -> (Script, u64, u64, u64) {
    let frames = blend_frames(R, 1000.0);
    let (script, zero) = loop_playing(10_000, 11_000, load(R, &places(60_000)), more);
    let at = zero + 2000 - frames / 2;
    (script.press_heard(at, zero + 900, Press::LoopExit), zero, at, frames)
}

fn rule_29_exit_during_a_blend_waits_when_an_earlier_lap_was_heard(make: Make) {
    let track = places(60_000);
    let (script, zero, _, frames) = exit_two_laps_late(12_000);
    let sound = play(make, &script).sound;
    // The blend to lap 2 is finished first. Lap 0 would be at 12,000 then.
    blends(&sound, zero + 2000 - frames, frames, &track, 11_000 - frames, 10_000 - frames as i64);
    blends(&sound, zero + 2000, short(), &track, 10_000, 12_000);
    plays_exactly(&sound, zero + 2000 + short(), &track, 12_000 + short(), 6000);
}

fn rule_29_a_stop_multiplies_a_way_back(make: Make) {
    let track = places(60_000);
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    // At the same frame as the Exit, later, and when the way back runs past the jump.
    for (left, after) in [(frames / 2, 0), (frames / 2, 100), (short(), 50), (1, 100)] {
        let (at, stop) = (jump - left, jump - left + after);
        let script = script.clone().press(at, Press::LoopExit).press(stop, Press::Play);
        let played = play(make, &script);
        let volume = |n: u64| if n < stop { 1.0 } else { down(n - stop, F) };
        let begin = jump - frames;
        let until = turns_back(&played.sound, (begin, frames), at, &track, both_laps(frames), volume);
        for n in until..(stop + F).max(until) {
            close(played.sound[n as usize], times(track[(END + n - jump) as usize], volume(n)), 1e-6, n);
        }
        silent(&played.sound, until.max(stop + F), jump + 4000);
        stands(&played, stop + 1, State::Paused, (END + stop - jump) as f64);
    }
}

fn rule_29_a_new_loop_waits_for_the_end_of_a_way_back(make: Make) {
    // During the way back, a new loop is set from 21,000 to 28,000. The lap that comes back is past that already.
    let track = places(60_000);
    let (script, jump, frames) = usual_loop(LENGTH + 12_000);
    for left in [frames / 2, 100] {
        let at = jump - left;
        let script = script
            .clone()
            .press(at, Press::LoopExit)
            .press_heard(at + 10, jump - 9000, Press::LoopIn)
            .press_heard(at + 20, jump - 2000, Press::LoopOut);
        let played = play(make, &script);
        loop_is(&played, at + 21, 21_000, 7000.0);
        let until = turns_back(&played.sound, (jump - frames, frames), at, &track, both_laps(frames), |_| 1.0);
        let place = END + until - jump;
        blends(&played.sound, until, frames, &track, place, place as i64 - 7000);
        plays_exactly(&played.sound, until + frames, &track, place - 7000 + frames, 35_000 - place - 2 * frames);
    }
}

fn rule_29_the_track_can_end_during_a_way_back(make: Make) {
    // The loop ends with the track, at output frame 5088.
    let track = places(5000);
    let frames = blend_frames(R, 4000.0);
    for left in [frames / 2, short(), short() - 1, 1] {
        let at = 5088 - left;
        let script = playing(9000, 5000, &[1000.0, 5000.0])
            .press(0, Press::Quantize(true))
            .press(1088, Press::LoopIn)
            .press(3000, Press::LoopOut)
            .press(at, Press::LoopExit);
        let played = play(make, &script);
        stands(&played, 5087, State::Playing, 4999.0);
        stands(&played, 5088, State::Paused, 5000.0);
        // The lap that played falls to its end, also after that.
        let laps = (5000 - frames as i64, 1000 - frames as i64);
        let until = turns_back(&played.sound, (5088 - frames, frames), at, &track, laps, |_| 1.0);
        silent(&played.sound, until, 9000);
    }
}

fn rule_29_exit_after_the_blend_goes_back_to_the_lap_that_was_heard(make: Make) {
    let (script, jump, _) = usual_loop(LENGTH + 10_000);
    let played = play(make, &script.press_heard(jump + 700, jump - 1, Press::LoopExit));
    let (sound, track) = (&played.sound, places(60_000));
    plays_exactly(sound, jump, &track, START, 700);
    blends(sound, jump + 700, short(), &track, START + 700, END as i64 + 700);
    plays_exactly(sound, jump + 700 + short(), &track, END + 700 + short(), 6000);
}

fn rule_29_exit_heard_in_the_new_lap_stays_in_it(make: Make) {
    let (script, jump, _) = usual_loop(LENGTH + 10_000);
    let played = play(make, &script.press_heard(jump + 700, jump, Press::LoopExit));
    plays_exactly(&played.sound, jump, &places(60_000), START, 9000);
}

fn rule_29_exit_goes_back_by_several_short_laps(make: Make) {
    // Laps of 1000 frames. At the press, lap 5 is at its frame 300. What was heard, 2500 frames before, was lap 2.
    let track = places(60_000);
    let (script, zero) = loop_playing(10_000, 11_000, load(R, &track), 20_000);
    let at = zero + 5300;
    let played = play(make, &script.press_heard(at, at - 2500, Press::LoopExit));
    plays_exactly(&played.sound, zero + 5000, &track, 10_000, 300);
    blends(&played.sound, at, short(), &track, 10_300, 13_300);
    plays_exactly(&played.sound, at + short(), &track, 13_300 + short(), 8000);
}

fn rule_29_exit_heard_before_the_loop_was_on_goes_back_to_the_straight_track(make: Make) {
    // Out takes effect 3000 frames after the beat it was pressed on, and Exit was pressed in between.
    let track = places(60_000);
    let script = playing(50_000, 60_000, &[])
        .press(10_088, Press::LoopIn)
        .press_heard(33_088, 30_088, Press::LoopOut)
        .press_heard(38_088, 32_000, Press::LoopExit);
    let played = play(make, &script);
    blends(&played.sound, 38_088, short(), &track, 18_000, 38_000);
    plays_exactly(&played.sound, 38_088 + short(), &track, 38_000 + short(), 9000);
}

/// A loop from 1000 to 5000 whose first jump is at 5088. At 5200, lap 1 is at 1112, and the owner still hears lap 0.
fn late_exit(track: usize) -> Script {
    playing(9000, track, &[1000.0, 5000.0])
        .press(0, Press::Quantize(true))
        .press(1088, Press::LoopIn)
        .press(4000, Press::LoopOut)
        .press_heard(5200, 4900, Press::LoopExit)
}

fn rule_29_a_way_back_past_the_end_of_the_track_lets_the_old_lap_fall(make: Make) {
    // Lap 0 would be at 5112, and the track ends at 5000. So the deck pauses there, and what played falls to nothing.
    let script = late_exit(5000);
    let played = play(make, &script);
    stands(&played, 5201, State::Paused, 5000.0);
    no_loop(&played, 5201, None);
    plays_exactly(&played.sound, 5088, &places(5000), 1000, 112);
    blends(&played.sound, 5200, short(), &places(5000), 1112, 5112);
    silent(&played.sound, 5200 + short(), 9000);
}

fn rule_29_play_heard_before_a_way_back_past_the_end_pauses_where_it_was_heard(make: Make) {
    // Rule 13: the track has ended at 5200, and the owner pressed before they could hear that. They meant to pause. What
    // they heard at 5150 counts on lap 0, at 5062. That is past the last frame, so the deck pauses there (rule 10).
    for (heard, place) in [(5150, 4999.0), (5040, 4952.0)] {
        let script = late_exit(5000);
        let played = play(make, &script.press_heard(5300, heard, Press::Play));
        stands(&played, 5300, State::Paused, 5000.0);
        stands(&played, 5301, State::Paused, place);
    }
}

fn rule_29_the_same_when_the_way_back_waited_and_the_loop_ends_after_the_track(make: Make) {
    // The loop goes from 7600 to 9000.25, and the track has 9000 frames. The first jump is at 9088. The Exit was heard on
    // lap 0 and comes in the blend before the second jump, so the way back begins when that blend is over. Lap 0 is past
    // the end by then. What was heard after the first jump counts on lap 0, so Play pauses on the last frame.
    let script = playing(12_000, 9000, &[4799.75, 6200.0, 7600.25, 9000.5])
        .press(0, Press::Quantize(true))
        .press(7680, Press::LoopIn)
        .press(8145, Press::LoopOut)
        .press_heard(10_049, 8510, Press::LoopExit);
    for (heard, place) in [(8600, 8512.0), (9087, 8999.0), (9150, 8999.0), (9900, 8999.0)] {
        for at in [10_487, 10_490, 10_700] {
            let played = play(make, &script.clone().press_heard(at, heard, Press::Play));
            stands(&played, at + 1, State::Paused, place);
        }
    }
}

/// The usual loop with an Exit that takes effect 700 frames after the jump and goes back to lap 0, so that the straight
/// track goes on: track frame `END + k` belongs to output frame `jump + k`.
fn exit_after_the_jump(more: u64) -> (Script, u64) {
    let (script, jump, _) = usual_loop(LENGTH + more);
    (script.press_heard(jump + 700, jump - 100, Press::LoopExit), jump)
}

fn rule_29_what_was_heard_since_the_jump_counts_on_the_lap_the_exit_goes_back_to(make: Make) {
    // Loop in heard before the jump, on it, after it, and after the Exit took effect.
    for heard in [-50, 0, 1, 300, 699, 700, 900] {
        let (script, jump) = exit_after_the_jump(20_000);
        let heard_at = jump.strict_add_signed(heard);
        let place = END.strict_add_signed(heard);
        let at = jump + 1000;
        let played = play(make, &script.clone().press_heard(at, heard_at, Press::LoopIn));
        no_loop(&played, at + 1, Some(place));
        cue_is(&played, at + 1, place);
        // Pause.
        let played = play(make, &script.clone().press_heard(at, heard_at, Press::Play));
        stands(&played, at + 1, State::Paused, place as f64);
        // Loop out: the new loop goes from there to a place in the straight track.
        let script =
            script.press_heard(at, heard_at, Press::LoopIn).press_heard(jump + 6000, jump + 5000, Press::LoopOut);
        loop_is(&play(make, &script), jump + 6001, place, (END + 5000 - place) as f64);
    }
    // Loop out alone was heard since the jump: Loop in was heard before it.
    let (script, jump) = exit_after_the_jump(10_000);
    let script = script.press_heard(jump + 1000, jump - 2000, Press::LoopIn).press_heard(
        jump + 1000,
        jump + 400,
        Press::LoopOut,
    );
    loop_is(&play(make, &script), jump + 1001, END - 2000, 2400.0);
    // With quantize on, the beat is the one that ended the old loop.
    let (script, zero) = loop_playing(START, END, load_with_beats(R, &places(60_000), &BEATS), LENGTH + 20_000);
    let jump = zero + LENGTH;
    let script = script
        .press(zero, Press::Quantize(true))
        .press_heard(jump + 700, jump - 100, Press::LoopExit)
        .press_heard(jump + 800, jump + 200, Press::LoopIn)
        .press_heard(jump + 10_900, jump + 10_300, Press::LoopOut);
    let played = play(make, &script);
    no_loop(&played, jump + 801, Some(END));
    loop_is(&played, jump + 10_901, END, 10_000.0);
    // Cue on the paused deck takes that place too.
    let (script, jump) = exit_after_the_jump(20_000);
    let script = script.press_heard(jump + 1000, jump + 300, Press::Play).press(jump + 2000, Press::CueDown);
    let played = play(make, &script);
    stands(&played, jump + 2001, State::Paused, (END + 300) as f64);
    cue_is(&played, jump + 2001, END + 300);
}

fn rule_29_what_was_heard_before_a_way_back_that_waits_counts_on_that_lap_too(make: Make) {
    // The Exit waits for the end of the blend to lap 2, and then goes back to lap 0. So what was heard at 100 frames into
    // lap 1 is 11,100 already, also before the way back has begun.
    let (script, zero, at, _) = exit_two_laps_late(3000);
    let paused = play(make, &script.clone().press_heard(at + 1, zero + 1100, Press::Play));
    stands(&paused, at + 2, State::Paused, 11_100.0);
    let marked = play(make, &script.press_heard(at + 1, zero + 1100, Press::LoopIn));
    no_loop(&marked, at + 2, Some(11_100));
}

fn rule_29_a_way_back_lasts_5_ms_whatever_length_is_set(make: Make) {
    let track = places(60_000);
    for ms in [6.0, 10.0, 40.0] {
        // One that waits for the blend to lap 2. In laps of 1000 frames, that lasts 500 at most.
        let (script, zero, _, _) = exit_two_laps_late(6000);
        let first = (ms * 44.1_f64).min(500.0) as u64;
        // The new length counts neither for the blend that has begun nor for the way back.
        let lengths = [(0, ms), (zero + 2000 - 10, 40.0)];
        let sound = play_with_blends(make, &script, &lengths).sound;
        blends(&sound, zero + 2000 - first, first, &track, 11_000 - first, 10_000 - first as i64);
        blends(&sound, zero + 2000, short(), &track, 10_000, 12_000);
        plays_exactly(&sound, zero + 2000 + short(), &track, 12_000 + short(), 3000);
        // One that begins after the jump.
        let (script, jump, _) = usual_loop(LENGTH + 5000);
        let script = script.press_heard(jump + 100, jump - 100, Press::LoopExit);
        let sound = play_with_blends(make, &script, &[(0, ms)]).sound;
        plays_exactly(&sound, jump, &track, START, 100);
        blends(&sound, jump + 100, short(), &track, START + 100, END as i64 + 100);
        plays_exactly(&sound, jump + 100 + short(), &track, END + 100 + short(), 3000);
    }
}

fn rule_29_what_a_kick_after_the_loop_loses(make: Make) {
    // The kick on the beat that ends the loop, with an Exit heard before the jump, against the same kick without a loop.
    let track = load(R, &tracks::kicks(R, 60_000, &[END as f64]));
    let (script, zero) = loop_playing(START, END, track.clone(), LENGTH + 20_000);
    let jump = zero + LENGTH;
    let straight = play(make, &Script::new(END + 15_000).press(0, track).press(0, Press::Play)).sound;
    // The track is silent before its kick, and so is the loop.
    let energy = |sound: &[Frame], from: u64| {
        let part = &sound[(from - 2000) as usize..(from + 10_000) as usize];
        part.iter().flatten().map(|side| f64::from(*side).powi(2)).sum::<f64>()
    };
    let whole = energy(&straight, END + S);
    // One frame before the jump, on it, and 3.5 ms after it.
    for (at, most) in [(jump - 1, 1.0), (jump, 1.0), (jump + 154, 2.0)] {
        for ms in [5.0, 10.0, 40.0] {
            let script = script.clone().press_heard(at, jump - 441, Press::LoopExit);
            let sound = play_with_blends(make, &script, &[(0, ms)]).sound;
            let lost = 10.0 * (whole / energy(&sound, jump)).log10();
            println!(
                "Exit {} frames after the jump, {ms} ms set: the kick loses {lost:.2} dB",
                at as i64 - jump as i64
            );
            assert!(lost.abs() < most, "{lost} dB");
        }
    }
}

fn rule_29_a_way_back_begins_before_a_pause_at_the_same_frame(make: Make) {
    let script = late_exit(20_000);
    let played = play(make, &script.press(5200, Press::Play));
    stands(&played, 5201, State::Paused, 5112.0);
    blends_with(&played.sound, 5200, short(), &places(20_000), 1112, 5112, |k| down(k, F));
}

fn rule_29_a_new_loop_cancels_a_way_back_that_has_not_begun(make: Make) {
    // What was heard in lap 1 counts on lap 0, so the new loop goes from 11,100 to 11,600. It is set before the blend to
    // lap 2 is over.
    let track = places(60_000);
    let (script, zero, at, first) = exit_two_laps_late(5000);
    let script =
        script.press_heard(at + 1, zero + 1100, Press::LoopIn).press_heard(at + 2, zero + 1600, Press::LoopOut);
    let played = play(make, &script);
    loop_is(&played, at + 3, 11_100, 500.0);
    let second = blend_frames(R, 500.0);
    blends(&played.sound, zero + 2000 - first, first, &track, 11_000 - first, 10_000 - first as i64);
    // Lap 2 goes on, into the new loop, and reaches its end 1600 frames after its own start.
    plays_exactly(&played.sound, zero + 2000, &track, 10_000, 1600 - second);
    blends(&played.sound, zero + 3600 - second, second, &track, 11_600 - second, 11_100 - second as i64);
    plays_exactly(&played.sound, zero + 3600, &track, 11_100, 500 - second);
}

fn rule_28_what_was_heard_before_a_cancelled_way_back_counts_on_the_old_lap(make: Make) {
    // As above, and then a pause. Lap 0 would be at 11,300 after 1300 frames. What was heard after the new loop was set
    // counts on the lap that plays. That is lap 2 from `zero + 2000` on.
    let (script, zero, at, _) = exit_two_laps_late(5000);
    let script =
        script.press_heard(at + 1, zero + 1100, Press::LoopIn).press_heard(at + 2, zero + 1600, Press::LoopOut);
    for (heard, place) in [(900, 10_900.0), (1000, 11_000.0), (1300, 11_300.0), (1700, 11_200.0), (2300, 10_300.0)] {
        let played = play(make, &script.clone().press_heard(zero + 2400, zero + heard, Press::Play));
        stands(&played, zero + 2401, State::Paused, place);
    }
}

fn rule_29_an_exit_heard_during_a_start_goes_back_to_the_lap_of_the_starting_point(make: Make) {
    // The loop goes from 6000 to 17,600, and the card changes at track frame 16,402. Only then the length becomes known. The
    // loop ends at 16,385 now, so the next lap begins at output frame 16,561, before the start is over at 16,578.
    let steps = [(0, CHUNK), (16_490, CHUNK + 1)];
    let script = Script::new(18_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(5000, Press::LoopIn)
        .press(14_900, Press::LoopOut)
        .rate(16_490, R);
    let track = soft_low_notes(R, CHUNK + 1, 0);
    let beats = [200.0, 6000.0, 11_800.0, 17_600.0];
    for heard in [16_560, 16_561, 16_577, 16_578] {
        let script = script.clone().press_heard(17_400, heard, Press::LoopExit);
        let played = play_fed(make, &track, &beats, &steps, true, script);
        // The lap of the starting point is past the end of the track by then. The next one is at 6839.
        let (state, place) = if heard < 16_578 { (State::Paused, 16_385.0) } else { (State::Playing, 6839.0 + 100.0) };
        stands(&played, 17_500, state, place);
    }
}

fn rule_30_every_lap_begins_on_the_start_and_the_fraction_is_carried(make: Make) {
    // The loop lasts 15,000.25 - 8000.6 = 6999.65 frames, so the laps begin after 6999.65, 13,999.3, 20,998.95, 27,998.6
    // and 34,998.25 frames, each to the nearest one.
    let track = places(60_000);
    let script = playing(60_000, 60_000, &[1000.4, 8000.6, 15_000.25, 22_000.0])
        .press(0, Press::Quantize(true))
        .press(8300, Press::LoopIn)
        .press(9000, Press::LoopOut);
    let played = play(make, &script);
    let frames = blend_frames(R, 6999.65);
    laps_are(&played.sound, 8001 + S, &track, 8001, &[7000, 13_999, 20_999, 27_999, 34_998], frames);
}

fn rule_30_half_a_frame_goes_to_the_higher_one(make: Make) {
    // Laps of 7000.5 frames begin after 7000.5, 14,001, 21,001.5 and 28,002 frames.
    let track = places(60_000);
    let script = playing(50_000, 60_000, &[8000.0, 15_000.5, 22_000.0])
        .press(0, Press::Quantize(true))
        .press(8300, Press::LoopIn)
        .press(9000, Press::LoopOut);
    let played = play(make, &script);
    let frames = blend_frames(R, 7000.5);
    laps_are(&played.sound, 8088, &track, 8000, &[7001, 14_001, 21_002, 28_002], frames);
}

fn rule_31_the_blend_length_can_be_changed(make: Make) {
    let track = places(60_000);
    let (script, zero) = loop_playing(START, END, load(R, &track), 4 * LENGTH);
    // 7.5 ms are 330.75 frames. Outside 5 to 40 ms the nearest one counts, and what isn't a number does nothing.
    for (lengths, frames) in [
        (&[5.0][..], 220),
        (&[7.5], 330),
        (&[40.0], 1764),
        (&[4.9], 220),
        (&[-1.0], 220),
        (&[f64::INFINITY], 1764),
        (&[f64::NAN], 441),
        (&[20.0, f64::NAN], 882),
    ] {
        let lengths: Vec<_> = lengths.iter().map(|ms| (0, *ms)).collect();
        let sound = play_with_blends(make, &script, &lengths).sound;
        laps_are(&sound, zero, &track, START, &[LENGTH, 2 * LENGTH], frames);
    }
    // A blend that has begun keeps its length, and the next one has the new length.
    let jump = zero + LENGTH;
    let changes = [(jump - 440, 40.0), (jump + LENGTH - 1764, 5.0)];
    let sound = play_with_blends(make, &script, &changes).sound;
    laps_are(&sound, zero, &track, START, &[LENGTH], 441);
    laps_are(&sound, jump, &track, START, &[LENGTH], 220);
    let sound = play_with_blends(make, &script, &[(jump - 440, 40.0), (jump + LENGTH - 1763, 5.0)]).sound;
    laps_are(&sound, jump, &track, START, &[LENGTH], 1764);
}

fn rule_31_the_blend_ends_at_the_jump_and_the_first_kick_is_whole(make: Make) {
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    let sound = play(make, &script).sound;
    let track = places(60_000);
    plays_exactly(&sound, jump - LENGTH, &track, START, LENGTH - frames);
    blends(&sound, jump - frames, frames, &track, END - frames, START as i64 - frames as i64);
    plays_exactly(&sound, jump, &track, START, 4000);
}

fn rule_31_a_short_loop_blends_for_half_its_length_rounded_down(make: Make) {
    let track = places(20_000);
    for (length, half) in [(441, 220), (601, 300), (602, 301)] {
        let (script, zero) = loop_playing(10_000, 10_000 + length, load(R, &track), 5000);
        let sound = play(make, &script).sound;
        let frames = blend_frames(R, 1e9).min(half);
        laps_are(&sound, zero, &track, 10_000, &[length, 2 * length, 3 * length, 4 * length, 5 * length], frames);
    }
}

fn rule_31_a_late_loop_out_lands_as_late_after_the_start(make: Make) {
    // Pressed on frame 30,000, and it takes effect 2646 frames (60 ms) later.
    let track = places(60_000);
    let script = playing(60_000, 60_000, &[]).press(10_088, Press::LoopIn).press_heard(32_734, 30_088, Press::LoopOut);
    let sound = play(make, &script).sound;
    let frames = blend_frames(R, LENGTH as f64);
    plays_exactly(&sound, S, &track, 0, 32_646);
    blends(&sound, 32_734, frames, &track, 32_646, 12_646);
    plays_exactly(&sound, 32_734 + frames, &track, 12_646 + frames, LENGTH - 2646 - 2 * frames);
    // The next jump is in time, 40,000 frames after the first beat of the loop.
    blends(&sound, 50_088 - frames, frames, &track, END - frames, START as i64 - frames as i64);
    plays_exactly(&sound, 50_088, &track, START, 9000);
}

fn rule_31_a_loop_out_many_laps_late_takes_the_last_lap_that_has_begun(make: Make) {
    // A loop of 6000 frames that is turned on 2 laps and 200 frames after its end.
    let track = places(60_000);
    let script = playing(40_000, 60_000, &[]).press(10_088, Press::LoopIn).press_heard(28_288, 16_088, Press::LoopOut);
    let sound = play(make, &script).sound;
    let frames = blend_frames(R, 6000.0);
    blends(&sound, 28_288, frames, &track, 28_200, 10_200);
    plays_exactly(&sound, 28_288 + frames, &track, 10_200 + frames, 5800 - 2 * frames);
    plays_exactly(&sound, 34_088, &track, START, 3000);
}

fn rule_31_a_blend_that_begins_late_ends_at_the_jump_but_lasts_5_ms(make: Make) {
    // Out is pressed early, `left` frames before the jump.
    let track = places(60_000);
    let frames = blend_frames(R, LENGTH as f64);
    let jump = END + S;
    for left in [1, short() - 1, short(), short() + 1, (short() + frames) / 2, frames - 1, frames, frames + 1] {
        let at = jump - left;
        let script = playing(jump + 8000, 60_000, &[10_000.0, 30_000.0])
            .press(10_088, Press::LoopIn)
            .press(at, Press::Quantize(true))
            .press(at, Press::LoopOut);
        let sound = play(make, &script).sound;
        let lasts = left.max(short()).min(frames);
        let begin = at.max(jump - frames);
        plays_exactly(&sound, S, &track, 0, begin - S);
        blends(&sound, begin, lasts, &track, begin - S, begin as i64 - S as i64 - LENGTH as i64);
        plays_exactly(&sound, begin + lasts, &track, begin + lasts - S - LENGTH, 5000);
    }
}

fn rule_31_a_play_just_before_the_end_blends_for_what_is_left(make: Make) {
    // Paused `left` frames before the end. The jump comes 88 frames later than that, after the start.
    let track = places(60_000);
    for more in [0, 1, 300] {
        let left = short() - S + more;
        let (script, jump, frames) = usual_loop(2 * LENGTH);
        let again = jump + 5000;
        let script = script.press_heard(jump + 300, jump - left, Press::Play).press(again, Press::Play);
        let sound = play(make, &script).sound;
        let lasts = (left + S).min(frames);
        let begin = again + left + S - lasts;
        blends_with(&sound, begin, lasts, &track, END as i64 - lasts as i64, START as i64 - lasts as i64, |k| {
            up(begin + k - again, S)
        });
        plays_exactly(&sound, begin + lasts, &track, START, 5000);
    }
}

/// A loop from 2000 to 12,000. Out takes effect when the lap that plays is `left` frames before the end of the first
/// [`CHUNK`]. Returns that output frame too.
fn out_before_the_chunk_ends(left: u64) -> (Script, u64) {
    let at = CHUNK as u64 + S - left;
    let script = Script::new(at + 5000).press(0, Press::Play).press(2088, Press::LoopIn);
    (script.press_heard(at, 12_088, Press::LoopOut), at)
}

fn rule_31_a_late_blend_ends_where_the_decoded_part_ends(make: Make) {
    let track = places(60_000);
    let frames = blend_frames(R, 10_000.0);
    let over = CHUNK as u64 + S;
    for left in [frames + 1, frames, frames - 1, 1000, F + 1, F, F - 1, short(), short() - 1, 1] {
        let (script, at) = out_before_the_chunk_ends(left);
        let played = play_fed(make, &track, &[], &[(0, CHUNK)], false, script);
        let sound = &played.sound;
        // Rule 24: with less than 10 ms left, the sound was falling already. That fall is finished first.
        let falling = left < F;
        let volume = |n: u64| if falling && n + F >= over { down(n + F - over, F) } else { 1.0 };
        let lasts = if left >= short() { left.min(frames) } else { frames };
        for (i, [old, new]) in (0..left.min(frames)).zip(deck_core::blend(lasts as usize)) {
            let (n, place) = (at + i, at + i - S);
            let old = times(track[place as usize], f64::from(old) * volume(n));
            let new = times(track[place as usize - 10_000], f64::from(new) * volume(n));
            close(sound[n as usize], plus(old, new), 3e-6, n);
        }
        // Then the new lap is alone. After a fall it rises, and no frame is missing.
        let alone = at + left.min(frames);
        for k in 0..S {
            let n = alone + k;
            let share = if falling { up(k, S) } else { 1.0 };
            close(sound[n as usize], times(track[(n - S) as usize - 10_000], share), 1e-6, n);
        }
        plays_exactly(sound, alone + S, &track, alone - 10_000, 2000);
        assert_eq!(before(&played, at + 5000).missing, 0);
    }
}

fn rule_31_a_late_blend_ends_with_the_track(make: Make) {
    let track = places(CHUNK);
    let frames = blend_frames(R, 10_000.0);
    for left in [frames + 1, 1000, short(), short() - 1] {
        let (script, at) = out_before_the_chunk_ends(left);
        let mut whole = Script::new(script.frames).press(0, load(R, &track));
        whole.presses.extend(script.presses);
        let sound = play(make, &whole).sound;
        let lasts = if left >= short() { left.min(frames) } else { frames };
        blends(&sound, at, lasts, &track, at - S, (at - S) as i64 - 10_000);
        plays_exactly(&sound, at + lasts, &track, at + lasts - S - 10_000, 2000);
    }
}

fn rule_31_a_blend_waits_until_the_one_before_it_is_over(make: Make) {
    // Out comes so late that it lands `half` frames before the end of a lap, in the middle of a blend.
    let frames = blend_frames(R, LENGTH as f64);
    let half = frames / 2;
    let at = END + S + LENGTH - half;
    let track = places(60_000);
    let script = playing(at + 10_000, 60_000, &[]).press(10_088, Press::LoopIn).press_heard(at, 30_088, Press::LoopOut);
    let played = play(make, &script);
    let sound = &played.sound;
    blends(sound, at, frames, &track, END + LENGTH - half, (END - half) as i64);
    // The next jump begins as soon as it can, and lasts as long as any other.
    blends(sound, at + frames, frames, &track, END - half + frames, (START - half + frames) as i64);
    plays_exactly(sound, at + 2 * frames, &track, START - half + 2 * frames, 5000);
    // The first lap reads on past the end meanwhile, and the position says so.
    assert_eq!(position(&played, at + frames - 1), (END - half + frames - 1) as f64);
    assert_eq!(position(&played, at + frames + 1), (START - half + frames + 1) as f64);
}

fn rule_32_the_position_goes_to_the_start_at_the_jump(make: Make) {
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    let played = play(make, &script);
    for (n, place) in [
        (jump - frames, END - frames),
        (jump - frames + 1, END - frames + 1),
        (jump - 1, END - 1),
        (jump, START),
        (jump + 1, START + 1),
    ] {
        stands(&played, n, State::Playing, place as f64);
    }
}

fn rule_32_after_a_late_loop_out_the_position_is_in_the_new_lap_at_once(make: Make) {
    let script = playing(34_000, 60_000, &[]).press(10_088, Press::LoopIn).press_heard(32_734, 30_088, Press::LoopOut);
    let played = play(make, &script);
    stands(&played, 32_734, State::Playing, 32_646.0);
    stands(&played, 32_735, State::Playing, 12_647.0);
}

fn rule_32_after_a_late_exit_the_position_never_goes_back_to_the_start(make: Make) {
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    let at = jump - frames / 2;
    let played = play(make, &script.press_heard(at, at - 300, Press::LoopExit));
    for n in jump - frames..jump + 4000 {
        stands(&played, n, State::Playing, (n + END - jump) as f64);
    }
}

fn rule_33_pause_goes_back_to_the_lap_that_was_heard_and_keeps_the_loop(make: Make) {
    let (script, jump, frames) = usual_loop(2 * LENGTH);
    // What was heard was still the end of the lap before.
    let again = jump + 2000;
    let script = script.press_heard(jump + 300, jump - 5000, Press::Play).press(again, Press::Play);
    let played = play(make, &script);
    let (sound, track) = (&played.sound, places(60_000));
    stands(&played, jump + 301, State::Paused, 25_000.0);
    loop_is(&played, jump + 301, START, LENGTH as f64);
    silent(sound, jump + 300 + F, again);
    // It goes on from there, and jumps 5000 frames later.
    plays_exactly(sound, again + S, &track, 25_000, 5000 - frames);
    blends(sound, again + S + 5000 - frames, frames, &track, END - frames, START as i64 - frames as i64);
    plays_exactly(sound, again + S + 5000, &track, START, 9000);
}

fn rule_33_a_pause_past_the_end_goes_back_by_whole_laps(make: Make) {
    // Out was late, and what was heard at the pause was still the track past the end of the loop.
    let script = playing(36_000, 60_000, &[])
        .press(10_088, Press::LoopIn)
        .press_heard(32_734, 30_088, Press::LoopOut)
        .press_heard(35_000, 31_088, Press::Play);
    let played = play(make, &script);
    stands(&played, 35_001, State::Paused, 11_000.0);
    loop_is(&played, 35_001, START, LENGTH as f64);
}

fn rule_33_loop_out_on_a_paused_deck_past_the_end_goes_back_too(make: Make) {
    // The end goes to the beat at 5000, so 5600 is 600 frames into the next lap, and 13,600 into the third.
    for position in [5600, 6999] {
        let track = load_with_beats(R, &places(20_000), &[1000.0, 5000.0, 9000.0]);
        let script = Script::new(position + 2000)
            .press(0, track)
            .press(0, Press::Play)
            .press(1088, Press::LoopIn)
            .press(position + S, Press::Play)
            .press(position + 1000, Press::Quantize(true))
            .press(position + 1000, Press::LoopOut);
        let played = play(make, &script);
        loop_is(&played, position + 1001, 1000, 4000.0);
        stands(&played, position + 1001, State::Paused, (position - 4000) as f64);
        silent(&played.sound, position + S + F, position + 2000);
    }
}

fn rule_33_a_pause_on_the_first_frame_of_the_next_lap_is_at_the_start(make: Make) {
    // The loop lasts 7000.25 frames, so lap 1 begins on the straight place 15,000, a quarter before the end.
    let track = load_with_beats(R, &places(30_000), &[8000.0, 15_000.25, 22_000.0]);
    let script = Script::new(17_000)
        .press(0, track)
        .press(0, Press::Play)
        .press(0, Press::Quantize(true))
        .press(8088, Press::LoopIn)
        .press(15_088, Press::Play)
        .press(16_000, Press::LoopOut);
    let played = play(make, &script);
    stands(&played, 16_000, State::Paused, 15_000.0);
    loop_is(&played, 16_001, 8000, 7000.25);
    stands(&played, 16_001, State::Paused, 8000.0);
}

fn rule_33_a_pause_that_goes_back_onto_the_next_lap_is_at_the_start(make: Make) {
    // One short beat of 1000.37 frames, and then beats twice as long. The laps begin 1000 and 2001 frames after the start.
    // The place 2000 frames after it is in the first of them, and 1000 frames less is the first frame of the next lap.
    let beats = [10_000.0, 11_000.37, 13_001.11, 15_001.85];
    for (place, goes_to) in [(11_999, 10_999), (12_000, 10_000)] {
        let script = playing(13_000, 60_000, &beats)
            .press(0, Press::Quantize(true))
            .press(10_088, Press::LoopIn)
            .press(place + S, Press::Play)
            .press(12_500, Press::LoopOut);
        let played = play(make, &script);
        loop_is(&played, 12_501, 10_000, 1000.37);
        stands(&played, 12_501, State::Paused, goes_to as f64);
    }
    // The same for a pause that was heard before a late Loop out took effect.
    for (place, goes_to) in [(11_999, 10_999), (12_000, 10_000), (12_001, 10_000), (12_002, 10_001)] {
        let script = playing(15_000, 60_000, &beats)
            .press(0, Press::Quantize(true))
            .press(10_088, Press::LoopIn)
            .press_heard(14_000, 11_088, Press::LoopOut)
            .press_heard(14_100, place + S, Press::Play);
        let played = play(make, &script);
        loop_is(&played, 14_101, 10_000, 1000.37);
        stands(&played, 14_101, State::Paused, goes_to as f64);
    }
}

fn rule_34_cue_goes_to_the_start_and_keeps_the_loop(make: Make) {
    let (script, jump, frames) = usual_loop(3 * LENGTH);
    let held = jump + 7000;
    let released = held + S + LENGTH + 5000;
    let script = script
        .press(jump + 5000, Press::CueDown)
        .press(jump + 5100, Press::CueUp)
        .press(held, Press::CueDown)
        .press(released, Press::CueUp);
    let played = play(make, &script);
    stands(&played, jump + 5001, State::Paused, START as f64);
    loop_is(&played, jump + 5001, START, LENGTH as f64);
    // A held Cue plays the loop too, and the release goes back to the cue point.
    laps_are(&played.sound, held + S, &places(60_000), START, &[LENGTH], frames);
    stands(&played, released, State::Previewing, 15_000.0);
    stands(&played, released + 1, State::Paused, START as f64);
    loop_is(&played, released + 1, START, LENGTH as f64);
}

fn rule_34_a_cue_point_one_frame_before_the_end_turns_the_loop_off(make: Make) {
    for (left, stays) in [(1, false), (2, true), (3, true)] {
        // Paused that near to the end. Cue takes the place as the cue point.
        let (script, jump, _) = usual_loop(LENGTH + 3000);
        let script = script.press_heard(jump + 300, jump - left, Press::Play).press(jump + 1000, Press::CueDown);
        let played = play(make, &script);
        loop_is(&played, jump + 1000, START, LENGTH as f64);
        cue_is(&played, jump + 1001, END - left);
        stands(&played, jump + 1001, State::Paused, (END - left) as f64);
        if stays {
            loop_is(&played, jump + 1001, START, LENGTH as f64);
        } else {
            no_loop(&played, jump + 1001, None);
        }
    }
}

fn rule_34_a_cue_point_after_the_end_turns_the_loop_off(make: Make) {
    // The cue point goes to 40,000 between In and Out. Out takes the beat at 30,000.
    let script = playing(50_000, 60_000, &[10_000.0, 30_000.0, 60_000.0])
        .press(10_088, Press::LoopIn)
        .press(40_088, Press::Play)
        .press(41_000, Press::CueDown)
        .press(41_100, Press::CueUp)
        .press(41_200, Press::Quantize(true))
        .press(41_200, Press::LoopOut)
        .press(42_000, Press::Play)
        .press(45_000, Press::CueDown);
    let played = play(make, &script);
    loop_is(&played, 41_201, 10_000, 20_000.0);
    stands(&played, 41_201, State::Paused, 20_000.0);
    cue_is(&played, 41_201, 40_000);
    loop_is(&played, 45_000, 10_000, 20_000.0);
    stands(&played, 45_001, State::Paused, 40_000.0);
    no_loop(&played, 45_001, None);
}

fn rule_34_a_cue_point_before_the_start_plays_into_the_loop(make: Make) {
    // Paused at 11,000, Cue goes to the beat at 9000, before the start of the loop.
    let track = places(60_000);
    let (script, zero) =
        loop_playing(START, END, load_with_beats(R, &track, &[9000.0, 20_000.0, 31_000.0]), 2 * LENGTH);
    let script = script
        .press(zero + 1000, Press::Play)
        .press(zero + 2000, Press::Quantize(true))
        .press(zero + 2000, Press::CueDown)
        .press(zero + 2100, Press::CueUp)
        .press(zero + 3000, Press::Play);
    let played = play(make, &script);
    stands(&played, zero + 2001, State::Paused, 9000.0);
    loop_is(&played, zero + 2001, START, LENGTH as f64);
    let first = zero + 3000 + S;
    plays_exactly(&played.sound, first, &track, 9000, 1000);
    laps_are(&played.sound, first + 1000, &track, START, &[LENGTH], blend_frames(R, LENGTH as f64));
}

/// The start is rounded up to 8001 both times. The next lap begins at 15,001, and the beat is on that frame or one before
/// it: the start, the end, the length, and the frame of the beat.
const ROUNDED: [(f64, f64, f64, f64); 2] =
    [(8000.7, 15_000.95, 7000.25, 15_001.0), (8000.6, 15_000.2, 6999.6, 15_000.0)];

fn rule_34_a_cue_point_on_the_beat_that_ends_the_loop_turns_it_off(make: Make) {
    for (start, end, length, cue) in ROUNDED {
        // The cue point goes to that beat between In and Out. Later, Cue is pressed while the loop plays.
        let script = playing(26_000, 30_000, &[start, end, 22_000.0])
            .press(0, Press::Quantize(true))
            .press(8088, Press::LoopIn)
            .press(14_088, Press::Play)
            .press(14_200, Press::CueDown)
            .press(14_300, Press::CueUp)
            .press(15_000, Press::LoopOut)
            .press(16_000, Press::Play)
            .press(20_000, Press::CueDown);
        let played = play(make, &script);
        cue_is(&played, 14_201, cue as u64);
        loop_is(&played, 20_000, 8001, length);
        stands(&played, 20_001, State::Paused, cue);
        no_loop(&played, 20_001, None);
    }
}

fn rule_34_cue_inside_the_loop_nearest_to_its_end_goes_to_the_start(make: Make) {
    for (start, end, length, _) in ROUNDED {
        // Paused at 14,000, near the end of the loop.
        let script = playing(27_000, 30_000, &[start, end, 22_000.0])
            .press(0, Press::Quantize(true))
            .press(8088, Press::LoopIn)
            .press(14_000, Press::LoopOut)
            .press(14_088, Press::Play)
            .press(16_000, Press::CueDown)
            .press(16_100, Press::CueUp)
            .press(17_000, Press::Play);
        let played = play(make, &script);
        stands(&played, 16_000, State::Paused, 14_000.0);
        stands(&played, 16_001, State::Paused, 8001.0);
        cue_is(&played, 16_001, 8001);
        loop_is(&played, 16_001, 8001, length);
        silent(&played.sound, 16_000, 17_000);
        let next = (length + 0.5).floor() as u64;
        laps_are(&played.sound, 17_088, &places(30_000), 8001, &[next], blend_frames(R, length));
    }
    // A loop that doesn't begin on a beat. The nearest one is after the end, or before the start. That is an ordinary cue
    // point.
    for (paused, cue) in [(14_500, 11_000), (12_400, 10_000)] {
        let (script, zero) = loop_playing(11_000, 14_900, load_with_beats(R, &places(60_000), &BEATS), 20_000);
        let script = script
            .press(zero, Press::Quantize(true))
            .press(zero + paused - 11_000, Press::Play)
            .press(zero + 5000, Press::CueDown);
        let played = play(make, &script);
        stands(&played, zero + 5001, State::Paused, cue as f64);
        cue_is(&played, zero + 5001, cue);
        loop_is(&played, zero + 5001, 11_000, 3900.0);
    }
}

fn rule_34_a_beat_at_the_end_of_the_track_counts_as_the_end_of_the_loop(make: Make) {
    // The track has 20,000 frames. The last beat ends the loop, or is up to one frame after the track.
    for (last, counts) in
        [(19_999.999_5, true), (20_000.0, true), (20_000.6, true), (20_001.1, false), (20_001.0, true)]
    {
        for looped in [true, false] {
            let mut script = playing(20_000, 20_000, &[5000.0, 10_000.0, 15_000.0, last])
                .press(0, Press::Quantize(true))
                .press(15_088, Press::LoopIn)
                .press(18_088, Press::Play)
                .press(19_000, Press::CueDown);
            if looped {
                script = script.press(18_500, Press::LoopOut);
                script.presses.sort_by_key(|press| press.at);
            }
            let played = play(make, &script);
            stands(&played, 19_000, State::Paused, 18_000.0);
            // Without a loop, that beat doesn't count, and the others are too far away (rule 18).
            let cue = if looped && counts { 15_000 } else { 18_000 };
            let status = before(&played, 19_001);
            assert_eq!((status.cue, status.position), (cue, cue as f64), "the last beat is at {last}");
            assert_eq!(status.looping.is_some(), looped);
        }
    }
}

fn rule_34_cue_before_the_loop_nearest_to_its_end_turns_it_off(make: Make) {
    // The loop goes from 18,000 to 20,000. The pause was heard at 17,900, which isn't inside it.
    let script = playing(22_000, 60_000, &BEATS)
        .press(18_088, Press::LoopIn)
        .press(20_088, Press::LoopOut)
        .press_heard(20_100, 17_988, Press::Play)
        .press(21_000, Press::Quantize(true))
        .press(21_000, Press::CueDown);
    let played = play(make, &script);
    stands(&played, 21_000, State::Paused, 17_900.0);
    loop_is(&played, 21_000, 18_000, 2000.0);
    stands(&played, 21_001, State::Paused, 20_000.0);
    no_loop(&played, 21_001, None);
}

fn rule_34_cue_without_a_beat_that_is_near_takes_the_place_itself(make: Make) {
    // Only one beat in the list, so there is none for rule 18, and the place is one frame before the end or further.
    for (left, stays) in [(1, false), (2, true)] {
        let (script, zero) =
            loop_playing(START, END, load_with_beats(R, &places(60_000), &[END as f64]), LENGTH + 3000);
        let jump = zero + LENGTH;
        let script = script
            .press(zero, Press::Quantize(true))
            .press_heard(jump + 300, jump - left, Press::Play)
            .press(jump + 1000, Press::CueDown);
        let played = play(make, &script);
        stands(&played, jump + 1001, State::Paused, (END - left) as f64);
        cue_is(&played, jump + 1001, END - left);
        assert_eq!(before(&played, jump + 1001).looping.is_some(), stays);
    }
}

fn rule_35_a_start_multiplies_both_laps(make: Make) {
    // Paused 10 frames before the end. Even the shortest blend has to begin before the start does, so it begins with it.
    let (script, jump, _) = usual_loop(2 * LENGTH);
    let (again, frames) = (jump + 2000, short());
    let script = script.press_heard(jump + 300, jump - 10, Press::Play).press(again, Press::Play);
    let played = play(make, &script);
    let (old, new) = ((END - 10 - S) as i64, (START - 10 - S) as i64);
    blends_with(&played.sound, again, frames, &places(60_000), old, new, |k| up(k, S));
    plays_exactly(&played.sound, again + frames, &places(60_000), START - 10 - S + frames, 5000);
    // For 2 ms the position is the starting point (rule 11), and the jump comes 10 frames later.
    for (n, place) in [(1, END - 10), (S, END - 10), (S + 9, END - 1), (S + 10, START), (S + 11, START + 1)] {
        stands(&played, again + n, State::Playing, place as f64);
    }
}

fn rule_35_a_stop_multiplies_both_laps(make: Make) {
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    let begin = jump - frames;
    let at = begin + frames / 2;
    let sound = play(make, &script.press(at, Press::Play)).sound;
    let track = places(60_000);
    let volume = |k: u64| if begin + k < at { 1.0 } else { down(begin + k - at, F) };
    blends_with(&sound, begin, frames, &track, (END - frames) as i64, START as i64 - frames as i64, volume);
    for n in jump..(at + F).max(jump) {
        let lap = track[(START + n - jump) as usize];
        close(sound[n as usize], times(lap, down(n - at, F)), 1e-6, n);
    }
    silent(&sound, (at + F).max(jump), jump + 4000);
}

fn rule_35_no_jump_begins_during_a_stop(make: Make) {
    // Pressed on the very frame where the blend would begin: the fall reads on past the end of the loop.
    let (script, jump, frames) = usual_loop(LENGTH + 5000);
    let at = jump - frames;
    let sound = play(make, &script.press(at, Press::Play)).sound;
    let track = places(60_000);
    for k in 0..F {
        close(sound[(at + k) as usize], times(track[(END - frames + k) as usize], down(k, F)), 1e-6, at + k);
    }
    silent(&sound, at + F, jump + 4000);
}

fn rule_36_a_loop_that_ends_with_the_track_jumps_instead_of_pausing(make: Make) {
    let track = places(30_000);
    let script = playing(75_000, 30_000, &[10_000.0, 30_000.0])
        .press(0, Press::Quantize(true))
        .press(10_088, Press::LoopIn)
        .press(15_000, Press::LoopOut);
    let played = play(make, &script);
    let frames = blend_frames(R, LENGTH as f64);
    laps_are(&played.sound, 10_088, &track, START, &[LENGTH, 2 * LENGTH, 3 * LENGTH], frames);
    for (n, place) in [(30_087, 29_999), (30_088, 10_000), (50_088, 10_000), (70_088, 10_000)] {
        stands(&played, n, State::Playing, f64::from(place));
    }
}

fn rule_36_before_the_first_frame_a_blend_is_silent(make: Make) {
    let track = places(60_000);
    let frames = blend_frames(R, 20_000.0);
    let (script, zero) = loop_playing(0, 20_000, load(R, &track), 45_000);
    let sound = play(make, &script).sound;
    // `laps_are` takes what is before frame 0 as silence.
    laps_are(&sound, zero, &track, 0, &[20_000, 40_000], frames);
}

fn rule_37_a_loop_only_needs_its_own_part_decoded(make: Make) {
    // Only 16,384 frames are ever decoded, and 50 ms after the end of the loop they are over.
    let track = places(60_000);
    for end in [15_000, CHUNK as u64] {
        let script = Script::new(80_000)
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(2088, Press::LoopIn)
            .press(3000, Press::LoopOut);
        let played = play_fed(make, &track, &[2000.0, end as f64], &[(0, CHUNK)], false, script);
        let length = end - 2000;
        let behind = [length, 2 * length, 3 * length, 4 * length, 5 * length];
        laps_are(&played.sound, 2088, &track, 2000, &behind, blend_frames(R, length as f64));
        assert_eq!(before(&played, 80_000).missing, 0);
    }
}

fn rule_37_laps_go_on_while_the_sound_is_away(make: Make) {
    // The loop ends at 20,000, and only 16,384 frames are decoded until output frame 50,000.
    let track = places(60_000);
    let script = Script::new(90_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(2088, Press::LoopIn)
        .press(3000, Press::LoopOut);
    let steps = [(0, CHUNK), (50_000, 2 * CHUNK)];
    let played = play_fed(make, &track, &[2000.0, 20_000.0], &steps, false, script);
    let sound = &played.sound;
    let hole = CHUNK as u64 - 2000;
    for lap in [2088, 20_088] {
        silent(sound, lap + hole, lap + 18_000);
        stands(&played, lap + hole + 1000, State::Playing, (CHUNK + 1000) as f64);
        // It comes back at the jump with a rise, in time with the beat.
        for k in 0..S {
            let n = lap + 18_000 + k;
            close(sound[n as usize], times(track[(2000 + k) as usize], up(k, S)), 1e-6, n);
        }
        plays_exactly(sound, lap + 18_000 + S, &track, 2000 + S, 10_000);
    }
    assert_eq!(before(&played, 90_000).missing, 2 * (18_000 - hole));
    // From 50,000 on the whole loop is there.
    laps_are(sound, 56_088, &track, 2000, &[18_000], blend_frames(R, 18_000.0));
}

fn rule_37_a_loop_out_in_a_hole_brings_the_sound_back_once(make: Make) {
    // Only 16,384 frames are ever decoded, and Out comes `late` frames after the last one. The loop is decoded.
    let track = places(60_000);
    let over = CHUNK as u64 + S;
    for late in [0, 1, 600] {
        let at = over + late;
        let script = Script::new(at + 5000).press(0, Press::Play).press(2088, Press::LoopIn);
        let script = script.press_heard(at, 12_088, Press::LoopOut);
        let played = play_fed(make, &track, &[], &[(0, CHUNK)], false, script);
        silent(&played.sound, over, at);
        let place = at - S - 10_000;
        for k in 0..S {
            let n = at + k;
            close(played.sound[n as usize], times(track[(place + k) as usize], up(k, S)), 1e-6, n);
        }
        plays_exactly(&played.sound, at + S, &track, place + S, 3000);
        assert_eq!(before(&played, at + 5000).missing, late);
    }
}

fn rule_37_sound_that_comes_back_during_a_blend_is_the_new_lap_alone(make: Make) {
    // The loop goes from 2000 to 20,000, and its first jump is at 20,088. The missing part comes 300 frames before.
    let track = places(60_000);
    let script = Script::new(30_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(2088, Press::LoopIn)
        .press(3000, Press::LoopOut);
    let steps = [(0, CHUNK), (19_788, 2 * CHUNK)];
    let played = play_fed(make, &track, &[2000.0, 20_000.0], &steps, false, script);
    silent(&played.sound, CHUNK as u64 + S, 19_788);
    for k in 0..S {
        close(played.sound[(19_788 + k) as usize], times(track[(1700 + k) as usize], up(k, S)), 1e-6, 19_788 + k);
    }
    plays_exactly(&played.sound, 19_788 + S, &track, 1700 + S, 10_000);
    // The position is the one of rule 32 all along.
    for (n, place) in [(19_800, 19_712.0), (20_087, 19_999.0), (20_088, 2000.0)] {
        stands(&played, n, State::Playing, place);
    }
}

/// A track that was said to be longer, and turns out to have 25,000 frames when output frame 26,000 is made. The loop
/// goes from the beat at `start` to the one at 40,000.
fn turns_out_shorter(make: Make, start: u64, more: u64) -> Recording {
    shorter_than_the_loop(make, start, 40_000, more)
}

/// The same with another end of the loop.
fn shorter_than_the_loop(make: Make, start: u64, end: u64, more: u64) -> Recording {
    let script = Script::new(26_000 + more)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(start + S, Press::LoopIn)
        .press(start + 600, Press::LoopOut);
    play_fed(make, &places(25_000), &[start as f64, end as f64], &[(0, CHUNK), (26_000, 25_000)], true, script)
}

fn rule_37_a_loop_up_to_one_frame_past_the_real_end_keeps_its_length(make: Make) {
    // One frame after the end, and one more. The deck is in lap 1 when the length becomes known.
    for (end, length) in [(25_001, 15_001), (25_002, 15_000)] {
        let played = shorter_than_the_loop(make, 10_000, end, 35_000);
        loop_is(&played, 26_000, 10_000, (end - 10_000) as f64);
        loop_is(&played, 26_001, 10_000, length as f64);
        // Lap 1 began where the loop ended then, and it is as long as the loop is now.
        let second = end + S + length;
        laps_are(&played.sound, second, &places(25_000), 10_000, &[length], blend_frames(R, length as f64));
    }
}

fn rule_37_a_loop_past_the_real_end_ends_there(make: Make) {
    let played = turns_out_shorter(make, 10_000, 40_000);
    loop_is(&played, 26_000, 10_000, 30_000.0);
    // The straight place was 25,912, which is 912 frames into the next lap now.
    loop_is(&played, 26_001, 10_000, 15_000.0);
    stands(&played, 26_001, State::Playing, 10_913.0);
    laps_are(&played.sound, 25_088 + 15_000, &places(25_000), 10_000, &[15_000], blend_frames(R, 15_000.0));
}

fn rule_37_a_loop_with_less_than_10_ms_left_is_off(make: Make) {
    let played = turns_out_shorter(make, 24_560, 1000);
    loop_is(&played, 26_000, 24_560, 15_440.0);
    no_loop(&played, 26_001, None);
    stands(&played, 26_001, State::Paused, 25_000.0);
    cue_is(&played, 26_001, 24_560);
    // One frame more is enough.
    loop_is(&turns_out_shorter(make, 24_559, 1000), 26_001, 24_559, 441.0);
}

fn rule_37_a_start_past_the_real_end_is_forgotten(make: Make) {
    for (place, mark) in [(24_999, Some(24_999)), (25_000, None), (25_500, None)] {
        let script = Script::new(27_000).press(0, Press::Play).press(place + S, Press::LoopIn);
        let steps = [(0, CHUNK), (26_000, 25_000)];
        let played = play_fed(make, &places(25_000), &[], &steps, true, script);
        no_loop(&played, 26_000, Some(place));
        no_loop(&played, 26_001, mark);
        cue_is(&played, 26_001, mark.unwrap_or(0));
    }
}

fn rule_37_a_paused_deck_past_the_real_end_goes_back_into_the_loop(make: Make) {
    // The loop goes to the beat at 40,000, and the deck pauses at 25,512. Then the track turns out to end at 25,000.
    let script = Script::new(28_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(10_088, Press::LoopIn)
        .press(25_500, Press::LoopOut)
        .press(25_600, Press::Play)
        .press(26_500, Press::Play);
    let steps = [(0, CHUNK), (26_000, 25_000)];
    let played = play_fed(make, &places(25_000), &[10_000.0, 40_000.0], &steps, true, script);
    stands(&played, 26_000, State::Paused, 25_512.0);
    loop_is(&played, 26_001, 10_000, 15_000.0);
    stands(&played, 26_001, State::Paused, 10_000.0);
    stands(&played, 26_500 + S + 100, State::Playing, 10_100.0);
}

fn rule_37_the_position_is_never_past_the_real_end(make: Make) {
    // The jump at 40,000 has begun to blend when the track turns out to end at 39,000, and the old lap is past that.
    let script = Script::new(43_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(10_088, Press::LoopIn)
        .press(30_000, Press::LoopOut);
    let steps = [(0, 2 * CHUNK), (39_900, 39_000)];
    let played = play_fed(make, &places(39_000), &[10_000.0, 40_000.0], &steps, true, script);
    stands(&played, 39_900, State::Playing, 39_812.0);
    for n in 39_901..42_000 {
        let status = before(&played, n);
        assert!(status.position <= 39_000.0, "past the end: {status:?}");
    }
}

fn rule_38_another_card_keeps_the_loop_and_counts_its_laps_from_0(make: Make) {
    let (script, jump, frames) = usual_loop(2 * LENGTH + 5000);
    let change = jump + 5000;
    let played = play(make, &script.rate(change, R));
    let (sound, track) = (&played.sound, places(60_000));
    loop_is(&played, change + 1, START, LENGTH as f64);
    // It goes on from 15,000 with a new start, so the next jump comes 88 frames later than it would have.
    plays_exactly(sound, change + S, &track, 15_000, 15_000 - frames);
    blends(sound, change + S + 15_000 - frames, frames, &track, END - frames, START as i64 - frames as i64);
    plays_exactly(sound, change + S + 15_000, &track, START, 4000);
}

fn rule_38_another_card_drops_a_blend(make: Make) {
    let (script, jump, _) = usual_loop(LENGTH + 8000);
    let frames = short();
    // The end is still 100 frames away, so the position is in the old lap.
    let change = jump - 100;
    let played = play(make, &script.rate(change, R));
    stands(&played, change, State::Playing, (END - 100) as f64);
    // The next jump is 188 frames after the change. Its blend begins at once, and is the shortest one.
    let (old, new) = ((END - 100 - S) as i64, (START - 100 - S) as i64);
    blends_with(&played.sound, change, frames, &places(60_000), old, new, |k| up(k, S));
    plays_exactly(&played.sound, change + frames, &places(60_000), START - 100 - S + frames, 5000);
}

fn rule_38_another_card_goes_on_from_where_a_way_back_leads(make: Make) {
    // The Exit waits for the end of the blend to lap 2, and leads back to lap 0. The card changes before that.
    let track = places(60_000);
    let (script, zero, at, _) = exit_two_laps_late(5000);
    for change in [at + 1, at + 10, zero + 1999] {
        let place = 10_000 + change - zero;
        let played = play(make, &script.clone().rate(change, R));
        stands(&played, change + 1, State::Playing, place as f64);
        plays_exactly(&played.sound, change + S, &track, place, 2000);
        no_loop(&played, change + 1, None);
    }
    let played = play(make, &script.rate(at + 10, 48_000));
    stands(&played, at + 11, State::Playing, (10_000 + at + 10 - zero) as f64);
}

fn rule_39_a_new_track_forgets_the_loop_and_the_start(make: Make) {
    let track = places(50_000);
    let (script, jump, _) = usual_loop(LENGTH + 30_000);
    let new = jump + 5000;
    let script = script.press(new, load(R, &track)).press(new, Press::Play).press(new + 9000, Press::LoopOut);
    let played = play(make, &script);
    no_loop(&played, new + 1, None);
    no_loop(&played, new + 9001, None);
    plays_exactly(&played.sound, new + F, &track, F - S, 24_000);

    let script = playing(20_000, 30_000, &[]).press(5088, Press::LoopIn).press(9000, load(R, &track));
    let played = play(make, &script.press(9000, Press::Play).press(15_000, Press::LoopOut));
    no_loop(&played, 9001, None);
    no_loop(&played, 15_001, None);
}

fn rule_39_presses_meant_for_the_old_track_are_ignored(make: Make) {
    let new = |heard| {
        playing(9000, 20_000, &[]).press(4000, load(R, &places(20_000))).press(4000, Press::Play).press_heard(
            4500,
            heard,
            Press::LoopIn,
        )
    };
    no_loop(&play(make, &new(3999)), 4501, None);
    no_loop(&play(make, &new(4000)), 4501, Some(0));

    // Marked on the new track. An Out or an Exit heard before it came does nothing.
    for press in [Press::LoopOut, Press::LoopExit] {
        let played = play(make, &new(4400).press_heard(8000, 3900, press.clone()));
        no_loop(&played, 8001, Some(312));
        let played = play(make, &new(4400).press_heard(8000, 7088, press.clone()));
        assert_eq!(before(&played, 8001).mark, None, "{press:?}");
    }
}

fn rule_39_switching_quantize_never_moves_a_loop(make: Make) {
    let track = places(60_000);
    let beats = [9000.0, 14_000.0, 19_000.0, 24_000.0, 29_000.0];
    let (script, zero) = loop_playing(START, END, load_with_beats(R, &track, &beats), 2 * LENGTH + 2000);
    let script = script.press(zero + 3000, Press::Quantize(true)).press(zero + 8000, Press::Quantize(false));
    let played = play(make, &script);
    loop_is(&played, zero + 3001, START, LENGTH as f64);
    loop_is(&played, zero + 8001, START, LENGTH as f64);
    laps_are(&played.sound, zero, &track, START, &[LENGTH, 2 * LENGTH], blend_frames(R, LENGTH as f64));
}
