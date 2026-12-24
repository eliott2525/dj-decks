//! The rules of "Exact rules: the hand on the wheel" in `engine/SPEC.md`, at least one test for each. The number in the
//! name is the number of the rule. Every expected value is worked out by hand, from the rule.
//!
//! Each test runs on two decks: `reference_deck::...` on the slow deck of `tests/hand_reference`, and `real_deck::...` on
//! `deck_core::Engine`. `cargo test -p deck-bench reference_deck` checks the tests themselves. Loops and key lock are only
//! tested on the real deck.
//!
//! The file and the card run at 48,000 Hz. There 2 ms is 96 output frames and 10 ms is 480. On the easy wheel of
//! these tests, `gap` is 816 and `smooth` 480: the hand is heard 1,056 frames later, and the sound rests 1,296 frames after
//! the hand. A track started from its first frame at output frame 0 has its frame `p` at output frame `p + 96`.
//!
//! The curve of `core::soft` is 0.103515625 at a quarter, a half at a half, and 0.896484375 at three quarters. The surface
//! under it, `2.5 x⁴ - 3 x⁵ + x⁶`, is 0.007080078125, 0.078125, 0.257080078125 and at the end a half. So a touch of a track
//! at normal speed takes it 240 frames further before it stands: half of 480. A release makes it lose 240 in the same way.
//!
//! # Where the rules can be read in two ways
//!
//! These tests and the reference deck take the reading that is best for a DJ:
//!
//! - **Rules 55 and 60, a release and the next touch at the same frame.** Both count. "The last one counts" holds for one
//!   touch, or the way of the first would be lost.
//! - **Rule 56, a first report that was lost, less than `gap` after the last touch.** The line goes straight from the last
//!   report of the touch before.
//! - **Rule 57, a wheel with `smooth` 0.** The speed at a corner of the path is the one after it.
//! - **Rule 57, the last `gap` before a release.** It can begin before the touch did. Then the line begins where the path
//!   was at that moment, also on the way of the touch before.
//! - **Rule 57, a new touch while the last one still comes to rest.** What rests goes on, and the new way is added. A second
//!   release less than `gap` after the first one ends that.
//! - **Rule 57, a touch that ends without its own release.** Nobody says when it let go, so nothing changes.
//! - **Rule 59, a new touch during a release.** It takes away the speed that the first part is going to, so the sum ends at
//!   0. The second part is multiplied by the curve of the touch, whether it has begun or not. Once is enough: a third touch
//!   within 10 ms doesn't multiply it again.
//! - **Rule 59, the speed `w`.** It is the speed of the whole averaged path, also with the end of an earlier movement in it.
//!   With `smooth` 0 it is the speed just before the corner.
//! - **Rules 57 and 59, how long the second part takes.** As long as the hand's speed takes to go: `REST_MS` after a hand
//!   that let go while it moved, and while the glide of an earlier one still goes on. Otherwise it is `smooth`: for a release
//!   with only its place known, and for a hand that was still for `gap` when the average still has a movement in it. That last
//!   case needs a `smooth` that is longer than `gap`.
//! - **Rules 59, 65, 69 and 70, the end of a release.** It is over when both parts are. So a move of the tempo, a blend of a
//!   loop and key lock wait for the second part too.
//! - **Rule 69, the place where the hand let go.** It is the place of the hand itself. The track that is heard gets there
//!   later, by `gap` and half of `smooth`.
//! - **Rules 65 to 67, "under the hand".** It ends at the release. From then on the buttons do what they always do, also
//!   while the last movement still sounds: Cue goes back to the cue point, and Pause to the place that was heard. What
//!   sounds then falls as in rule 5, at the speed it had. Only Play on a paused deck has nothing to start: the deck's own
//!   speed goes to the tempo.
//! - **Rule 59, a touch and a release at the same frame.** Their changes of the speed take each other away. Open: whether
//!   `Status::hand` still waits for the 10 ms of the release.
//! - **Rule 59, a touch without a movement on a paused deck.** It lets go of the track at the release itself.
//! - **Rules 59 and 61, a touch during the 2 ms of a start.** The rise that has begun goes on, and the two volumes are
//!   multiplied. The place goes on from the one that sounds, not from the starting point.
//! - **Rule 60, a report of a touch that has ended.** It is ignored like an old release, also when it isn't one.
//! - **Rule 60, a release whose touch was never seen.** The touch counts: its way is heard in the last `gap`, and the deck's
//!   own speed doesn't change.
//! - **Reports whose value isn't a number.** All of it is ignored, also a release. An infinite one is the furthest place.
//! - **Rule 63, a paused deck inside the track.** It goes to the nearest whole frame, as after any pause.
//! - **Rule 10, a start that a hand took over.** The starting point counts as heard 2 ms after that start, wherever the
//!   hand has moved the track since, and also when the deck was paused under the hand.
//! - **Rules 24 and 64, a hand that is off again in the middle of the fall.** The volume follows the place as under the hand,
//!   down to 0 or until the track arrives. Then rule 24 counts again.
//! - **Rule 64, the volume `g`.** It is the part that the fall leaves. The volume of rule 61 is multiplied on top, or a slow
//!   hand would be at full volume after the rise.
//! - **Rules 24 and 64, a touch in a hole or in the fall before it.** The volume goes in 2 ms from the one that it had to the
//!   one of rule 64.
//! - **Rules 13, 19 and 27, a paused deck past the end after the release.** It is at the end, also while the last movement
//!   still sounds: Play and Loop in do nothing, and Cue goes back to the cue point. Under the hand, Play changes what
//!   happens at the release, Cue takes the last frame, and Loop in does nothing.
//! - **Rules 13, 19 and 27, a track without a single frame.** It is always at its end, wherever the hand is. So Play does
//!   nothing, also under the hand: no hand can bring the track back.
//! - **Rules 26 and 68, what waits when the card changes.** All of it counts at the frame of the change.
//! - **Rule 63, the end of the track after a release.** A playing deck is looked at when the path rests and the deck is at
//!   its tempo, because until then the hand can still bring it back.
//! - **Rules 57 and 59, `Status::hand`.** It ends when the path rests and the release is over. The path rests `gap` and
//!   `smooth` after the last movement, which can be long before the release, or `gap` and 20 ms after a hand that let go
//!   while it moved. The second part of the release is over at that moment too. A move of the tempo doesn't make it longer.
//! - **Rule 66, a place outside the track.** It counts as the nearest frame inside, and then quantize looks for a beat.
//!   After the release, a paused deck before the start is at frame 0. If the cue point is there, Cue plays (rule 16).
//!   Past the end it is at the end, and Cue goes back to the cue point (rule 19).
//! - **Rules 10 and 66, a press made before the last jump was heard.** Open: the place before the jump or the one after it.
//!   The random scripts leave this out.
//! - **Rule 22, a new track on a paused deck under the hand.** The old track was heard, so Play and Cue presses that were
//!   made while it was still heard are ignored, as for a track that played.
//! - **Rules 26 and 68, another card.** It drops a sound that falls, also one that was stopped under the hand.
//! - **Rules 59 and 68, a stop while the rise of a start goes on under the hand.** That rise is not a part of `v` and `c`. It
//!   goes on by itself, and the volumes are multiplied.
//! - **Rule 68, "at the speed it had".** The speed of the hand and of the deck together, and it stays the same.

mod hand_reference;

use deck_bench::measure;
use deck_bench::run::{Recording, Script, run, run_with};
use deck_bench::{run::Blocks, tracks};
use deck_core::{
    Beats, CHUNK, Engine, Frame, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, LOOP_LONG_MS, Loop, Press, ROOM, State, Stretch,
    Track, TrackWriter, Wheel, blend_at, hand_volume, soft,
};
use hand_reference::tools::*;

on_both_hand_decks! {
    rule_55_a_thousand_reports_wait_next_to_the_presses,
    rule_55_at_the_same_frame_presses_are_done_first,
    rule_55_of_two_reports_at_the_same_frame_the_last_one_counts,
    rule_55_a_report_stamped_before_the_one_before_it_counts_as_the_same_moment,
    rule_56_the_hand_goes_straight_between_two_reports,
    rule_56_the_hand_is_still_between_reports_that_are_far_apart,
    rule_56_the_ways_of_all_touches_add_up,
    rule_56_a_touch_whose_first_report_is_lost_goes_to_its_total_in_the_last_gap,
    rule_57_the_hand_is_heard_the_same_time_later_at_any_speed,
    rule_57_a_trackpad_with_slow_reports_is_heard_without_a_break,
    rule_57_a_wheel_with_quick_reports_is_heard_sooner,
    rule_57_the_sound_rests_exactly_when_the_time_is_over_and_never_overshoots,
    rule_57_a_sudden_movement_is_averaged,
    rule_57_a_hand_that_lets_go_while_it_moves_rests_in_20_ms,
    rule_57_a_playing_deck_goes_further_after_a_hand_that_lets_go_while_it_moves,
    rule_57_only_the_last_gap_counts_however_long_the_hand_was_still,
    rule_57_a_release_that_repeats_the_last_place_still_has_the_speed_of_the_hand,
    rule_57_a_hand_that_was_still_for_a_gap_before_it_lets_go_stays_exact,
    rule_57_reports_in_the_last_gap_before_the_release_change_nothing,
    rule_57_a_short_tap_that_moves_has_the_speed_of_the_last_gap,
    rule_57_a_release_without_a_report_before_it_counts_with_its_place_only,
    rule_57_a_release_at_the_frame_of_the_last_report_lets_go_while_it_moves,
    rule_57_a_new_touch_does_not_stop_what_is_still_resting,
    rule_57_a_touch_that_ends_without_a_release_stays_exact,
    rule_57_another_wheel_counts_when_no_hand_is_on,
    rule_57_senseless_times_of_a_wheel_are_limited,
    rule_58_the_place_is_one_sum,
    rule_58_after_a_thousand_turns_and_back_the_place_is_exact,
    rule_59_a_touch_stops_the_deck_in_10_ms_from_the_place_of_that_moment,
    rule_59_a_touch_without_a_movement_makes_the_track_late_by_its_own_time,
    rule_59_in_a_short_touch_both_changes_add_up,
    rule_59_a_new_touch_during_the_release_starts_from_the_speed_reached,
    rule_59_a_touch_during_a_tempo_move_starts_from_the_speed_reached,
    rule_59_a_paused_deck_stays_where_the_hand_leaves_it,
    rule_59_a_hand_at_the_speed_of_the_deck_lets_go_without_any_change,
    rule_59_a_hand_that_moves_gives_the_speed_back_in_two_parts,
    rule_59_a_deck_that_was_paused_under_the_hand_has_no_speed_to_give_back,
    rule_59_a_deck_that_was_started_under_the_hand_goes_on_without_any_change,
    rule_59_a_touch_before_the_second_part_takes_it_away,
    rule_59_a_touch_during_the_second_part_multiplies_it,
    rule_59_each_release_has_its_own_two_parts,
    rule_59_a_release_with_only_its_place_known_has_two_parts_too,
    rule_59_a_still_hand_in_the_glide_of_an_earlier_one_counts_with_20_ms,
    rule_59_play_on_a_paused_deck_that_still_glides_counts_as_for_a_still_hand,
    rule_59_a_hand_that_moves_lets_go_without_a_click,
    rule_59_touch_and_release_make_no_click,
    rule_60_a_release_with_an_older_number_is_ignored,
    rule_60_a_report_after_the_release_is_ignored,
    rule_60_a_higher_number_ends_the_touch_before_it,
    rule_60_a_release_whose_touch_was_lost_still_moves_the_track,
    rule_61_the_volume_is_a_function_of_the_speed,
    rule_61_each_turn_of_the_hand_passes_through_silence,
    rule_61_there_is_no_rise_and_no_fall_under_the_hand,
    rule_63_before_the_first_frame_it_is_silent_and_the_real_place_is_kept,
    rule_63_past_the_end_the_deck_does_not_pause_and_the_real_place_is_kept,
    rule_63_a_playing_deck_let_go_before_the_start_waits_for_the_track,
    rule_63_a_playing_deck_let_go_past_the_end_pauses_there,
    rule_63_a_paused_deck_stands_on_a_whole_frame_or_at_the_end,
    rule_64_what_is_not_decoded_is_silent_and_counted,
    rule_64_the_fall_before_it_takes_10_ms_at_any_speed,
    rule_64_a_track_that_arrives_in_the_middle_of_the_fall_rises_from_there,
    rule_64_a_hand_that_lets_go_in_the_middle_of_the_fall_makes_no_click,
    rule_65_play_changes_only_what_happens_at_the_release,
    rule_65_pause_does_not_move_the_position,
    rule_65_tempo_counts_from_the_release,
    rule_65_a_tempo_move_during_the_release_waits_until_it_is_over,
    rule_65_a_tempo_move_waits_for_the_second_part_too,
    rule_65_the_same_tempo_twice_after_a_hand_that_moved,
    rule_65_the_same_tempo_again_starts_a_new_line,
    rule_66_what_was_heard_in_the_2_ms_of_a_start_is_the_starting_point,
    rule_66_cue_sets_the_cue_point_at_the_place_that_was_heard,
    rule_66_cue_with_quantize_takes_the_nearest_beat,
    rule_66_cue_outside_the_track_takes_the_nearest_frame_inside,
    rule_66_after_the_release_cue_does_what_it_always_does,
    rule_66_after_a_release_before_the_start_cue_plays_from_the_first_frame,
    rule_66_after_a_release_past_the_end_cue_goes_back_to_the_cue_point,
    rule_65_after_the_release_play_does_what_it_always_does,
    rule_66_letting_go_of_a_held_cue_leaves_the_track_under_the_hand,
    rule_67_buttons_past_the_end_of_a_paused_track,
    rule_67_buttons_on_a_track_without_a_frame,
    rule_67_loop_in_on_a_paused_deck_that_glides_marks_the_place_and_the_glide_goes_on,
    rule_68_a_new_track_forgets_the_hand_until_the_next_touch,
    rule_68_presses_and_reports_that_wait_keep_their_order_when_the_card_changes,
    rule_68_the_old_sound_falls_at_the_speed_it_had,
    rule_68_the_volume_goes_on_with_the_change_that_it_had,
    rule_68_a_change_that_reaches_0_or_1_ends_there,
    rule_68_a_stop_under_the_hand_makes_no_click,
}

fn seconds(frames: f64) -> f64 {
    frames / f64::from(R)
}

/// The surface under `soft`, from 0 to `x`.
fn surface(x: f64) -> f64 {
    2.5 * x.powi(4) - 3.0 * x.powi(5) + x.powi(6)
}

/// Rule 59: how much later a playing deck is because the part `w` of its speed comes back while the hand's speed goes. The
/// first part comes back in the middle of 480 frames, and this one in the middle of `rest` frames that begin `gap` later.
fn later(w: f64, gap: u64, rest: u64) -> f64 {
    w * ((gap + rest / 2) as f64 - 240.0)
}

fn rule_55_a_thousand_reports_wait_next_to_the_presses(make: Make) {
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &soft_low_notes(R, 48_000, 0)));
    deck.render_to(10);
    for _ in 0..ROOM {
        deck.press(5000, Press::CueUp);
    }
    for i in 0..1000 {
        deck.hand(5000 + i * 10, 1, i as f64 * 1e-4);
    }
    // 0.0999 seconds are 4795.2 frames.
    deck.render_to(14_990 + REST);
    deck.place_is(4795.2);
}

fn rule_55_at_the_same_frame_presses_are_done_first(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &track));
    deck.press(0, Press::Play);
    // The report is handed over first. The deck still pauses at 9904, and only then the hand comes.
    deck.hand(10_000, 1, 0.0);
    deck.press(10_000, Press::Play);
    let sound = deck.render_to(12_000);
    for k in [0, 100, 300, 479] {
        sounds(&sound, 10_000 + k, &track, (9904 + k) as f64, down(k));
    }
    silent(&sound, 10_480, 12_000);
    let status = deck.deck.status();
    assert_eq!((status.state, status.position, status.hand), (State::Paused, 9904.0, true));
}

fn rule_55_of_two_reports_at_the_same_frame_the_last_one_counts(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = || standing(10_000, load(R, &track), 5000).hand(12_000, 1, 0.0);
    let both = play(make, &script().hand(12_480, 1, 0.01).hand(12_480, 1, 0.02));
    let one = play(make, &script().hand(12_480, 1, 0.02));
    place_is(&both, 12_480 + REST, 10_960.0);
    assert!(both.sound == one.sound, "the first of the two reports is still heard");
}

fn rule_55_a_report_stamped_before_the_one_before_it_counts_as_the_same_moment(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = || standing(10_000, load(R, &track), 5000).hand(12_000, 1, 0.0);
    let early = play(make, &script().hand(12_480, 1, 0.01).hand(12_100, 1, 0.02));
    let right = play(make, &script().hand(12_480, 1, 0.01).hand(12_480, 1, 0.02));
    place_is(&early, 12_480 + REST, 10_960.0);
    assert!(early.sound == right.sound, "an early stamp changes the sound");
}

/// Without an average, the path itself is heard, `gap` later.
const BARE: Wheel = Wheel { gap: 17.0, smooth: 0.0 };

fn rule_56_the_hand_goes_straight_between_two_reports(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // A hundredth of a second is 480 frames, and 10 ms are less than `gap`.
    let script = standing(10_000, load(R, &track), 5000)
        .on_wheel(BARE)
        .hand(12_000, 1, 0.0)
        .hand(12_480, 1, 0.01)
        .hand(12_960, 1, -0.01);
    let played = play(make, &script);
    for (k, place) in [(0, 10_000.0), (120, 10_120.0), (240, 10_240.0), (480, 10_480.0), (600, 10_240.0), (960, 9520.0)]
    {
        place_is(&played, 12_000 + GAP + k, place);
    }
    place_is(&played, 15_000, 9520.0);
}

fn rule_56_the_hand_is_still_between_reports_that_are_far_apart(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 5000).on_wheel(BARE).hand(12_000, 1, 0.0).hand(14_000, 1, 0.01);
    let played = play(make, &script);
    // It leaves at 14,000 - 816, which is heard at 14,000.
    for (n, place) in
        [(13_000, 10_000.0), (14_000, 10_000.0), (14_408, 10_240.0), (14_816, 10_480.0), (15_500, 10_480.0)]
    {
        place_is(&played, n, place);
    }
}

fn rule_56_the_ways_of_all_touches_add_up(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 9000)
        .on_wheel(BARE)
        .hand(12_000, 1, 0.0)
        .hand(12_480, 1, 0.01)
        .release(13_300, 1, 0.01)
        .hand(13_320, 2, 0.0)
        .hand(13_800, 2, 0.02)
        .release(14_620, 2, 0.02)
        // The third one begins where the second one ends, at the same frame.
        .hand(14_620, 3, 0.0)
        .hand(15_100, 3, -0.005);
    let played = play(make, &script);
    for (n, place) in [
        (14_000, 10_480.0),
        (14_136, 10_480.0),
        (14_376, 10_960.0),
        (14_616, 11_440.0),
        (15_436, 11_440.0),
        (15_916, 11_200.0),
    ] {
        place_is(&played, n, place);
    }
}

fn rule_56_a_touch_whose_first_report_is_lost_goes_to_its_total_in_the_last_gap(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 5000)
        .on_wheel(BARE)
        .hand(12_000, 1, 0.0)
        .hand(12_480, 1, 0.01)
        .release(13_300, 1, 0.01)
        .hand(14_200, 2, 0.02);
    let played = play(make, &script);
    for (n, place) in [(14_200, 10_480.0), (14_608, 10_960.0), (15_016, 11_440.0), (15_500, 11_440.0)] {
        place_is(&played, n, place);
    }
}

fn rule_57_the_hand_is_heard_the_same_time_later_at_any_speed(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for speed in [0.05, 0.5, 1.0, 3.0, -0.05, -2.0] {
        let script = steady(standing(40_000, load(R, &track), 9000), 1, 42_000, 7680, 384, 0.0, speed);
        let played = play(make, &script);
        for n in [44_000, 46_001, 49_000] {
            let place = 40_000.0 + speed * (n - 42_000 - DELAY) as f64;
            place_is(&played, n, place);
            speed_is(&played, n, speed);
            sounds(&played.sound, n, &track, place, hand_volume(speed));
        }
    }
}

fn rule_57_a_trackpad_with_slow_reports_is_heard_without_a_break(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // 16.7 ms are 801.6 output frames, so the time between two reports is sometimes 801 and sometimes 802.
    let at = |k: u64| 42_000 + (k as f64 * 801.6).round() as u64;
    for speed in [0.05, 1.0, -2.0] {
        let script = (0..=10).fold(standing(40_000, load(R, &track), 11_000), |script, k| {
            script.hand(at(k), 1, speed * seconds((at(k) - 42_000) as f64))
        });
        let played = play(make, &script);
        // From the moment when the whole average is on the way, until the last report.
        for n in 42_000 + REST..at(10) + GAP {
            place_is(&played, n, 40_000.0 + speed * (n as f64 - 42_000.0 - DELAY as f64));
            speed_is(&played, n, speed);
        }
    }
}

#[test]
fn rule_57_the_engine_knows_the_times_of_a_trackpad() {
    // Its slowest reports are 16.7 ms apart, and the hand is heard at most 24 ms later.
    assert!(Wheel::TRACKPAD.gap >= 16.7 && delay(Wheel::TRACKPAD) <= 24.0 * 48.0, "{:?}", Wheel::TRACKPAD);
    // The engine takes these times before it is told what the hand is on.
    let track = soft_low_notes(R, 48_000, 0);
    let script = steady(standing(10_000, load(R, &track), 9000), 1, 12_000, 7680, 480, 0.0, 1.0);
    place_is(&run(&mut *engine(R), &script, &Blocks::Same(1)), 18_000, 16_000.0 - delay(Wheel::TRACKPAD));
}

fn rule_57_a_wheel_with_quick_reports_is_heard_sooner(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for speed in [0.5, -3.0] {
        let script = standing(40_000, load(R, &track), 9000).on_wheel(Wheel::JOG);
        let played = play(make, &steady(script, 1, 42_000, 4800, 48, 0.0, speed));
        // 1.5 ms and half of 6 are 4.5 ms, or 216 frames. It rests after 7.5 ms, or 360.
        place_is(&played, 44_000, 40_000.0 + speed * (2000 - 216) as f64);
        place_is(&played, 46_800 + 360, 40_000.0 + speed * 4800.0);
        speed_is(&played, 46_800 + 360, 0.0);
    }
}

fn rule_57_the_sound_rests_exactly_when_the_time_is_over_and_never_overshoots(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    let script = steady(standing(40_000, load(R, &track), 11_000), 1, 42_000, 4800, 480, 0.0, 1.0);
    let played = play(make, &script);
    let rests = 46_800 + REST;
    // While the average passes the end of the movement, what is missing is 480 times the surface under `soft`.
    place_is(&played, 46_800 + GAP + 240, 44_800.0 - 37.5);
    place_is(&played, 46_800 + GAP + 360, 44_800.0 - 3.398_437_5);
    speed_is(&played, 46_800 + GAP + 360, 0.103_515_625);
    for n in rests..rests + 1000 {
        place_is(&played, n, 44_800.0);
        assert_eq!(before(&played, n).speed, 0.0, "just before output frame {n}");
    }
    silent(&played.sound, rests, rests + 1000);
    let furthest = played.blocks.iter().map(|b| b.status.position).fold(0.0, f64::max);
    assert!(furthest < 44_800.000_1, "the sound went to {furthest}");
}

fn rule_57_a_sudden_movement_is_averaged(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    let script = standing(40_000, load(R, &track), 10_000).hand(42_000, 1, 0.0).hand(46_640, 1, 0.0);
    let played = play(make, &script.hand(47_000, 1, 0.02));
    // The path goes up by 960 frames in the 360 before 47,000. At 47,816, the average is over the 480 frames before
    // 47,000: a quarter at rest, and then 960 frames in three quarters. That is 1280 times 0.257080078125.
    place_is(&played, 47_000, 40_000.0);
    place_is(&played, 47_816, 40_329.062_5);
    // 960 frames in 360 is 2.6666 times the normal speed, for what is left of `soft` after a quarter.
    speed_is(&played, 47_816, 2.390_625);
    place_is(&played, 47_000 + REST, 40_960.0);
}

/// The two devices, with the time between two reports, `gap` and `smooth`, in output frames.
const DEVICES: [(Wheel, u64, u64, u64); 2] = [(EASY, 480, GAP, SMOOTH), (Wheel::JOG, 48, 72, 288)];

/// 20 ms.
const REST_AFTER: u64 = 960;

/// A paused deck at 40,000 whose hand moves at `speed` from 42,000 to 46,800. The last report before that is `every` older.
fn pulled(make: Make, wheel: Wheel, every: u64, speed: f64, end: impl Fn(Script) -> Script) -> Recording {
    let track = soft_low_notes(R, 100_000, 0);
    let script = standing(40_000, load(R, &track), 11_000).on_wheel(wheel);
    play(make, &end(steady(script, 1, 42_000, 4800 - every, every, 0.0, speed)))
}

fn rule_57_a_hand_that_lets_go_while_it_moves_rests_in_20_ms(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        for speed in [-3.0, -1.0, 0.5, 1.0, 2.0] {
            let played = pulled(make, wheel, every, speed, |s| s.release(46_800, 1, speed * seconds(4800.0)));
            let let_go = 40_000.0 + speed * 4800.0;
            let late = smooth as f64 / 2.0;
            let begins = 46_800 + gap;
            place_is(&played, begins, let_go - speed * late);
            speed_is(&played, begins, speed);
            // After `k` frames, it has gone `k` minus 960 times the surface under `soft`.
            place_is(&played, begins + 240, let_go + speed * (240.0 - 6.796_875 - late));
            speed_is(&played, begins + 240, speed * 0.896_484_375);
            place_is(&played, begins + 480, let_go + speed * (480.0 - 75.0 - late));
            speed_is(&played, begins + 480, speed * 0.5);
            place_is(&played, begins + 720, let_go + speed * (720.0 - 246.796_875 - late));
            speed_is(&played, begins + 720, speed * 0.103_515_625);
            hand_is(&played, begins + REST_AFTER - 1, true);
            hand_is(&played, begins + REST_AFTER + 1, false);
            // 240 frames further on a trackpad at normal speed, and 336 on a wheel.
            for n in [begins + REST_AFTER + 1, 50_000] {
                stands(&played, n, State::Paused, let_go + speed * (480.0 - late));
            }
        }
    }
}

fn rule_57_a_playing_deck_goes_further_after_a_hand_that_lets_go_while_it_moves(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, every, gap, smooth) in DEVICES {
        for speed in [-2.0, -1.0, 0.5, 1.5] {
            let script = playing(load(R, &track), 52_000).on_wheel(wheel);
            let script = steady(script, 1, 42_000, 4800 - every, every, 0.0, speed);
            let played = play(make, &script.release(46_800, 1, speed * seconds(4800.0)));
            // The deck itself is late by the 4800 frames that the hand was there.
            let further = speed * (960 - smooth) as f64 / 2.0;
            let late = later(speed.abs().min(1.0), gap, REST_AFTER);
            let place = (50_000 - 96 - 4800) as f64 + speed * 4800.0 + further - late;
            place_is(&played, 50_000, place);
            speed_is(&played, 50_000, 1.0);
            sounds(&played.sound, 50_000, &track, place, 1.0);
        }
    }
}

fn rule_57_only_the_last_gap_counts_however_long_the_hand_was_still(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, _, gap, smooth) in DEVICES {
        // The hand holds the track still, and lets go half of `gap` further: half the normal speed.
        let way = gap as f64 / 2.0;
        let further = 0.5 * (960 - smooth) as f64 / 2.0;
        // Rule 59: on a wheel, the hand is still for a part of the average.
        let still = 0.5 * (1.0 - soft(1.0 - (gap as f64 / smooth as f64).min(1.0)));
        for wait in [1, gap - 1, gap, gap + 1, gap + 2000] {
            let script = playing(load(R, &track), 30_000).on_wheel(wheel).hand(10_000, 1, 0.0).hand(15_000, 1, 0.0);
            let played = play(make, &script.release(15_000 + wait, 1, seconds(way)));
            let late = (5000 + wait) as f64;
            // Half of the hand's speed is left, and half of the second part of the deck's own speed is back.
            speed_is(&played, 15_000 + wait + gap + 480, 1.25 - still / 2.0);
            let further = further - later(still, gap, REST_AFTER);
            place_is(&played, 25_000, (25_000 - 96) as f64 - late + way + further);
            let rests = 15_000 + wait + gap + REST_AFTER;
            hand_is(&played, rests - 1, true);
            hand_is(&played, rests + 1, false);
        }
    }
}

/// A deck that plays, and a hand that moves at `speed` from 10,000 to 14,800 and then says the same place again when it lets
/// go, `wait` frames later. The place at 25,000 is that of a hand that stood, and what comes on top of it.
fn repeats(make: Make, (wheel, every): (Wheel, u64), speed: f64, wait: u64) -> (Recording, f64) {
    let track = soft_low_notes(R, 100_000, 0);
    // Written like the last report, so that it is the same number.
    let gone = speed * 4800.0 / f64::from(R);
    let script = steady(playing(load(R, &track), 30_000).on_wheel(wheel), 1, 10_000, 4800, every, 0.0, speed);
    let played = play(make, &script.release(14_800 + wait, 1, gone));
    let stood = (25_000 - 96 - 4800 - wait) as f64 + speed * 4800.0;
    let further = before(&played, 25_000).position - stood;
    (played, further)
}

fn rule_57_a_release_that_repeats_the_last_place_still_has_the_speed_of_the_hand(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        for speed in [-1.0, 1.5] {
            for wait in [1, gap / 2, gap - 1] {
                let (played, further) = repeats(make, (wheel, every), speed, wait);
                // The line covers the way of `gap - wait` frames in `gap`.
                let last = speed * (gap - wait) as f64 / gap as f64;
                // Rule 59: the average before the release has the line in it, and on a wheel also what was before the line.
                let line = 1.0 - soft(1.0 - (gap as f64 / smooth as f64).min(1.0));
                let still = (last * line + speed * (1.0 - line)).abs().min(1.0);
                let wanted = last * (960 - smooth) as f64 / 2.0 - later(still, gap, REST_AFTER);
                assert!((further - wanted).abs() < 1e-4, "{further} further after {wait} frames, and not {wanted}");
                // Half of the rest: half of that speed, and half of the second part is back.
                speed_is(&played, 14_800 + wait + gap + 480, 1.0 + last / 2.0 - still / 2.0);
                hand_is(&played, 14_800 + wait + gap + REST_AFTER - 1, true);
                hand_is(&played, 14_800 + wait + gap + REST_AFTER + 1, false);
            }
        }
    }
}

fn rule_57_a_hand_that_was_still_for_a_gap_before_it_lets_go_stays_exact(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        for speed in [-1.0, 1.5] {
            for wait in [gap, gap + 1, gap + 500] {
                let (_, further) = repeats(make, (wheel, every), speed, wait);
                // Rule 59: on a wheel, the average can still have the movement in it. Its speed goes over `smooth`.
                let moved = soft(1.0 - (wait as f64 / smooth as f64).min(1.0));
                let wanted = -later((speed * moved).abs().min(1.0), gap, smooth);
                assert!((further - wanted).abs() < 1e-4, "{further} further after {wait} frames, and not {wanted}");
            }
        }
        // The path itself ends as always. Half of `smooth` later, the speed is a half, and 5/64 of `smooth` is missing.
        let gone = seconds(4800.0);
        let played = pulled(make, wheel, every, 1.0, |s| s.hand(46_800, 1, gone).release(46_800 + gap, 1, gone));
        speed_is(&played, 46_800 + gap + smooth / 2, 0.5);
        place_is(&played, 46_800 + gap + smooth / 2, 44_800.0 - smooth as f64 * 0.078_125);
        speed_is(&played, 46_800 + gap + smooth, 0.0);
        stands(&played, 50_000, State::Paused, 44_800.0);
    }
}

fn rule_57_reports_in_the_last_gap_before_the_release_change_nothing(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, every, gap, smooth) in DEVICES {
        let begin = || {
            let script = playing(load(R, &track), 30_000).on_wheel(wheel);
            steady(script, 1, 10_000, 4800, every, 0.0, 1.0)
        };
        let release = |script: Script| script.release(14_800 + gap, 1, seconds(4800.0 - gap as f64));
        let plain = play(make, &release(begin()));
        // The hand trembles and turns round in the last `gap`, with six reports.
        let step = gap / 8;
        let nervous = (1..=6).fold(begin(), |script, k| {
            script.hand(14_800 + k * step, 1, seconds(4800.0 + [30.0, -50.0][k as usize % 2] * k as f64))
        });
        let nervous = play(make, &release(nervous));
        assert_eq!(measure::first_difference(&plain.sound, &nervous.sound, 1e-6), None);
        // It lets go at -1 times the normal speed.
        let place = (25_000 - 96 - 4800 - gap) as f64 + 4800.0 - gap as f64 - (960 - smooth) as f64 / 2.0;
        // Rule 59: on a wheel, the average before the release also has the way forwards in it, before the line.
        let still = 1.0 - 2.0 * soft(1.0 - (gap as f64 / smooth as f64).min(1.0));
        place_is(&nervous, 25_000, place - later(still.abs(), gap, REST_AFTER));
        speed_is(&nervous, 14_800 + 2 * gap + 480, 0.5 - still.abs() / 2.0);
    }
}

fn rule_57_a_short_tap_that_moves_has_the_speed_of_the_last_gap(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, _, gap, smooth) in DEVICES {
        // On and off within a third of `gap`, and `gap` / 4 further.
        let script = playing(load(R, &track), 30_000).on_wheel(wheel).hand(10_000, 1, 0.0);
        let played = play(make, &script.release(10_000 + gap / 3, 1, seconds(gap as f64 / 4.0)));
        let still = 0.25 * (1.0 - soft(1.0 - (gap as f64 / smooth as f64).min(1.0)));
        let further = gap as f64 / 4.0 + 0.25 * (960 - smooth) as f64 / 2.0 - later(still, gap, REST_AFTER);
        place_is(&played, 25_000, (25_000 - 96 - gap / 3) as f64 + further);
    }
}

fn rule_57_a_release_without_a_report_before_it_counts_with_its_place_only(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, _, gap, smooth) in DEVICES {
        let script = playing(load(R, &track), 30_000).on_wheel(wheel).release(10_000, 1, 0.01);
        // Rule 59: 480 frames in the last `gap`. That speed goes over `smooth`, because there is no line to let go of.
        let still = 480.0 / gap as f64 * (1.0 - soft(1.0 - (gap as f64 / smooth as f64).min(1.0)));
        place_is(&play(make, &script), 25_000, 25_000.0 - 96.0 + 480.0 - later(still, gap, smooth));
    }
}

fn rule_57_a_release_at_the_frame_of_the_last_report_lets_go_while_it_moves(make: Make) {
    for (wheel, every, _, smooth) in DEVICES {
        let gone = seconds(4800.0);
        let played = pulled(make, wheel, every, 1.0, |s| s.hand(46_800, 1, gone).release(46_800, 1, gone));
        stands(&played, 50_000, State::Paused, 44_800.0 + (960 - smooth) as f64 / 2.0);
    }
}

fn rule_57_a_new_touch_does_not_stop_what_is_still_resting(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        let late = smooth as f64 / 2.0;
        // Right after the release, before it is heard, and in the middle.
        for touch in [46_801, 46_800 + gap, 46_800 + gap + 470] {
            let played = pulled(make, wheel, every, 1.0, |s| {
                s.release(46_800, 1, seconds(4800.0)).hand(touch, 2, 0.0).hand(49_000, 2, 0.0).release(49_010, 2, 0.0)
            });
            place_is(&played, 46_800 + gap + 480, 44_800.0 + 405.0 - late);
            speed_is(&played, 46_800 + gap + 480, 0.5);
            place_is(&played, 46_800 + gap + REST_AFTER, 44_800.0 + 480.0 - late);
            hand_is(&played, 48_990, true);
            stands(&played, 50_500, State::Paused, 44_800.0 + 480.0 - late);
        }
        // And the way of the new touch is added to it.
        let played = pulled(make, wheel, every, 1.0, |s| {
            let s = s.release(46_800, 1, seconds(4800.0)).hand(47_000, 2, 0.0).hand(47_050, 2, seconds(-1000.0));
            s.release(48_900, 2, seconds(-1000.0))
        });
        stands(&played, 51_000, State::Paused, 43_800.0 + 480.0 - late);
    }
}

fn rule_57_a_touch_that_ends_without_a_release_stays_exact(make: Make) {
    for (wheel, every, _, _) in DEVICES {
        let played = pulled(make, wheel, every, 1.0, |s| {
            s.hand(46_800, 1, seconds(4800.0)).hand(46_800 + every, 2, 0.0).release(49_000, 2, 0.0)
        });
        stands(&played, 51_000, State::Paused, 44_800.0);
    }
}

fn rule_57_another_wheel_counts_when_no_hand_is_on(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &track));
    deck.hand(1000, 1, 0.0);
    deck.render_to(2000);
    deck.deck.set_wheel(Wheel::JOG);
    // This touch is still heard like one on a trackpad.
    for k in 0..=10 {
        deck.hand(3000 + k * 480, 1, seconds(480.0) * k as f64);
    }
    deck.release(8700, 1, seconds(4800.0));
    deck.render_to(6000);
    deck.place_is((3000 - DELAY) as f64);
    deck.render_to(10_000);
    deck.place_is(4800.0);
    // And the next one like one on a wheel.
    for k in 0..=100 {
        deck.hand(11_000 + k * 48, 2, seconds(48.0) * k as f64);
    }
    deck.render_to(14_000);
    deck.place_is(4800.0 + 3000.0 - 216.0);
}

fn rule_57_senseless_times_of_a_wheel_are_limited(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    let ms = 48.0;
    for (gap, smooth, heard_later) in [
        (0.0, -3.0, 0.5 * ms),
        (1000.0, 1000.0, 75.0 * ms),
        (f64::NAN, f64::NAN, delay(Wheel::TRACKPAD)),
        (f64::INFINITY, 0.0, 50.0 * ms),
    ] {
        let script = standing(10_000, load(R, &track), 21_000).on_wheel(Wheel { gap, smooth });
        let played = play(make, &steady(script, 1, 12_000, 18_000, 24, 0.0, 1.0));
        place_is(&played, 28_000, 10_000.0 + 16_000.0 - heard_later);
    }
}

fn rule_58_the_place_is_one_sum(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // At +10%, the deck is at 9904 × 1.1 when the hand comes, and goes 240 × 1.1 further. The hand moves the track by 0.05
    // seconds, or 2400 frames. After the release the deck loses 240 × 1.1.
    let script = Script::new(26_000).press(0, load(R, &track)).press(0, Press::Tempo(0.1)).press(0, Press::Play);
    let script = steady(script, 1, 10_000, 4800, 480, 0.0, 0.5).release(20_000, 1, 0.05);
    let played = play(make, &script);
    place_is(&played, 10_000, 10_894.4);
    // 2400 frames after the touch, the hand has gone 1344 × 0.5.
    place_is(&played, 12_400, 10_894.4 + 264.0 + 672.0);
    place_is(&played, 19_000, 13_558.4);
    place_is(&played, 24_000, 13_558.4 + 4400.0 - 264.0);
    sounds(&played.sound, 24_000, &track, 17_694.4, 1.0);
}

fn rule_58_after_a_thousand_turns_and_back_the_place_is_exact(make: Make) {
    // One turn is 1.8 seconds. A slow card makes the test short.
    let rate = 8000;
    let track = soft_low_notes(rate, 8000, 0);
    let mut script = Script::new(390_000).press(0, load(rate, &track));
    let mut at = 1000;
    for i in (1..=3000).chain((0..3000).rev()) {
        script = script.hand(at, 1, 0.6 * f64::from(i));
        at += 64;
    }
    // It ends 0.2 seconds after its beginning: 1600 frames.
    script = script.hand(at, 1, 0.2).release(at + 140, 1, 0.2);
    let mut deck = make(rate);
    let played = run_with(&mut *deck, &script, &Blocks::Same(64), &mut |_| {});
    let furthest = played.blocks.iter().map(|b| b.status.position).fold(0.0, f64::max);
    assert_eq!(furthest, 8000.0, "the position on the screen is cut to the track");
    assert_eq!((deck.status().position, deck.status().hand), (1600.0, false));
}

fn rule_59_a_touch_stops_the_deck_in_10_ms_from_the_place_of_that_moment(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let played = play(make, &playing(load(R, &track), 14_000).hand(10_000, 1, 0.0));
    // The distance after `k` frames is `k` minus 480 times the surface under `soft`.
    for (k, further, speed) in [
        (0, 0.0, 1.0),
        (120, 116.601_562_5, 0.896_484_375),
        (240, 202.5, 0.5),
        (360, 236.601_562_5, 0.103_515_625),
        (480, 240.0, 0.0),
        (2000, 240.0, 0.0),
    ] {
        place_is(&played, 10_000 + k, 9904.0 + further);
        speed_is(&played, 10_000 + k, speed);
        sounds(&played.sound, 10_000 + k, &track, 9904.0 + further, hand_volume(speed));
        assert_eq!(before(&played, 10_000 + k).state, State::Playing);
    }
    hand_is(&played, 10_000, false);
    hand_is(&played, 10_001, true);
    silent(&played.sound, 10_480, 14_000);
}

fn rule_59_a_touch_without_a_movement_makes_the_track_late_by_its_own_time(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    for held in [1, 100, 240, 479, 480, 481, 5000] {
        let script = playing(load(R, &track), 20_001).hand(10_000, 1, 0.0).release(10_000 + held, 1, 0.0);
        let played = play(make, &script);
        if held >= 480 {
            // Half way through the release, the deck has gone 480 × 0.078125 by itself.
            place_is(&played, 10_240 + held, 9904.0 + 240.0 + 37.5);
            speed_is(&played, 10_240 + held, 0.5);
        }
        for n in [11_500 + held, 15_000 + held] {
            place_is(&played, n, (n - 96 - held) as f64);
            speed_is(&played, n, 1.0);
            sounds(&played.sound, n, &track, (n - 96 - held) as f64, 1.0);
        }
        // The path never moved, so the track follows the hand until the release is over.
        hand_is(&played, 10_479 + held, true);
        hand_is(&played, 10_482 + held, false);
    }
}

fn rule_59_in_a_short_touch_both_changes_add_up(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let played = play(make, &playing(load(R, &track), 14_000).hand(10_000, 1, 0.0).release(10_120, 1, 0.0));
    // The release begins a quarter of the way into the touch: 1 - soft(x) + soft(x - 1/4).
    for (k, speed) in
        [(120, 0.896_484_375), (240, 0.603_515_625), (360, 0.603_515_625), (480, 0.896_484_375), (600, 1.0)]
    {
        speed_is(&played, 10_000 + k, speed);
    }
    place_is(&played, 10_120, 9904.0 + 116.601_562_5);
    // 202.5 frames of the touch, and 480 × 0.007080078125 of the release.
    place_is(&played, 10_240, 9904.0 + 202.5 + 3.398_437_5);
    place_is(&played, 13_000, 12_904.0 - 120.0);
}

fn rule_59_a_new_touch_during_the_release_starts_from_the_speed_reached(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000).hand(10_000, 1, 0.0).release(12_000, 1, 0.0).hand(12_120, 2, 0.0);
    let played = play(make, &script);
    // The release goes on while the new touch takes away what it gives. A quarter of the way later, that makes the track
    // 120 frames further.
    speed_is(&played, 12_120, 0.103_515_625);
    place_is(&played, 12_120, 10_144.0 + 3.398_437_5);
    speed_is(&played, 12_240, 0.396_484_375);
    speed_is(&played, 12_480, 0.103_515_625);
    place_is(&played, 12_480, 10_144.0 + 116.601_562_5);
    speed_is(&played, 12_600, 0.0);
    place_is(&played, 12_600, 10_264.0);
    place_is(&played, 19_000, 10_264.0);
    hand_is(&played, 19_000, true);
}

fn rule_59_a_touch_during_a_tempo_move_starts_from_the_speed_reached(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script =
        playing(load(R, &track), 16_000).press(9760, Press::Tempo(0.1)).hand(10_000, 1, 0.0).release(12_000, 1, 0.0);
    let played = play(make, &script);
    // Half way to +10%: 1.05, and 0.1 × 240² / 960 frames further than at normal speed.
    speed_is(&played, 10_000, 1.05);
    place_is(&played, 10_000, 9910.0);
    speed_is(&played, 10_240, 0.525);
    place_is(&played, 11_000, 9910.0 + 252.0);
    speed_is(&played, 12_480, 1.1);
    place_is(&played, 14_000, 10_162.0 + 2200.0 - 264.0);
}

fn rule_59_a_paused_deck_stays_where_the_hand_leaves_it(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script =
        steady(standing(10_000, load(R, &track), 9000), 1, 12_000, 2400, 480, 0.0, -1.0).release(15_300, 1, -0.05);
    let played = play(make, &script);
    for n in [16_500, 19_000] {
        stands(&played, n, State::Paused, 7600.0);
        speed_is(&played, n, 0.0);
        hand_is(&played, n, false);
    }
    silent(&played.sound, 15_000 + REST, 19_000);
}

/// A playing deck with this tempo, and a hand that moves at `speed` from 22,000 until it lets go at 26,800.
fn lets_go(track: &[Frame], (wheel, every): (Wheel, u64), tempo: f64, speed: f64) -> Script {
    let script = Script::new(32_000).press(0, load(R, track)).press(0, Press::Tempo(tempo)).press(0, Press::Play);
    let script = steady(script.on_wheel(wheel), 1, 22_000, 4800 - every, every, 0.0, speed);
    script.release(26_800, 1, speed * seconds(4800.0))
}

fn rule_59_a_hand_at_the_speed_of_the_deck_lets_go_without_any_change(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, every, gap, smooth) in DEVICES {
        for tempo in [0.0, 0.1, -0.08] {
            let speed = 1.0 + tempo;
            let played = play(make, &lets_go(&track, (wheel, every), tempo, speed));
            // 21_904 frames before the touch and 240 after it, and then the hand, which is heard later.
            let late = (gap + smooth / 2) as f64;
            for n in (26_000..32_000).step_by(20) {
                let place = speed * (21_904.0 + 240.0 + n as f64 - 22_000.0 - late);
                place_is(&played, n, place);
                speed_is(&played, n, speed);
                sounds(&played.sound, n, &track, place, 1.0);
            }
            hand_is(&played, 26_800 + gap + REST_AFTER - 1, true);
            hand_is(&played, 26_800 + gap + REST_AFTER + 1, false);
        }
    }
}

fn rule_59_a_hand_that_moves_gives_the_speed_back_in_two_parts(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // Half as fast, the hand is a half of the deck's speed. 100 frames before the second part, the first one is back.
    let slow = play(make, &lets_go(&track, (EASY, 480), 0.0, 0.5));
    for (n, speed) in [(26_800, 0.5), (27_040, 0.75), (27_280, 1.0), (27_516, 1.0), (28_096, 1.0), (29_000, 1.0)] {
        speed_is(&slow, n, speed);
    }
    // Three times as fast, all of it comes back while the hand's speed goes: from 3 to 1 in 960 frames.
    let fast = play(make, &lets_go(&track, (EASY, 480), 0.0, 3.0));
    for (n, speed) in [(27_280, 3.0), (27_616, 3.0), (28_096, 2.0), (28_336, 1.207_031_25), (28_576, 1.0)] {
        speed_is(&fast, n, speed);
    }
    // Backwards at that speed, from -1 to 1.
    let back = play(make, &lets_go(&track, (EASY, 480), 0.0, -1.0));
    for (n, speed) in [(27_280, -1.0), (27_616, -1.0), (27_856, -0.792_968_75), (28_096, 0.0), (28_576, 1.0)] {
        speed_is(&back, n, speed);
    }
    for (wheel, every, gap, smooth) in DEVICES {
        for tempo in [0.0, 0.16] {
            for speed in [-4.0, -1.5, -0.7, -0.2, 0.1, 0.5, 0.9, 1.5, 4.0] {
                let played = play(make, &lets_go(&track, (wheel, every), tempo, speed));
                let own = 1.0 + tempo;
                let still = (speed / own).abs().min(1.0);
                let mut last = speed;
                for n in 26_800..29_000 {
                    let since = (n - 26_800) as f64;
                    let (first, second) = (soft(since / 480.0), soft(((since - gap as f64) / 960.0).max(0.0)));
                    speed_is(&played, n, speed * (1.0 - second) + own * ((1.0 - still) * first + still * second));
                    // It goes from one to the other, never back and never past them.
                    let now = before(&played, n).speed;
                    assert!((now - last) * (own - speed) > -1e-9, "{speed} times: from {last} to {now} at {n}");
                    last = now;
                }
                let further = speed * (960 - smooth) as f64 / 2.0;
                let stood = own * (21_904.0 + 30_000.0 - 26_800.0) + speed * 4800.0;
                place_is(&played, 30_000, stood + further - own * later(still, gap, REST_AFTER));
            }
        }
    }
}

fn rule_59_a_deck_that_was_paused_under_the_hand_has_no_speed_to_give_back(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, every, gap, smooth) in DEVICES {
        let played = play(make, &lets_go(&track, (wheel, every), 0.0, 1.0).press(25_000, Press::Play));
        speed_is(&played, 26_800 + gap, 1.0);
        speed_is(&played, 26_800 + gap + 480, 0.5);
        stands(&played, 30_000, State::Paused, 22_144.0 + 4800.0 + (960 - smooth) as f64 / 2.0);
    }
}

fn rule_59_a_deck_that_was_started_under_the_hand_goes_on_without_any_change(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        let played = pulled(make, wheel, every, 1.0, |script| {
            script.press(45_000, Press::Play).release(46_800, 1, seconds(4800.0))
        });
        for n in (46_000..50_000).step_by(20) {
            place_is(&played, n, 40_000.0 + (n - 42_000 - gap - smooth / 2) as f64);
            speed_is(&played, n, 1.0);
        }
    }
}

/// The surface under a curve from `from` to `to`, by Simpson's rule.
fn area(from: f64, to: f64, curve: impl Fn(f64) -> f64) -> f64 {
    let step = (to - from) / 2000.0;
    let weight = |i: u32| if i == 0 || i == 2000 { 1.0 } else { f64::from(2 + 2 * (i % 2)) };
    (0..=2000).map(|i| weight(i) * curve(from + f64::from(i) * step)).sum::<f64>() * step / 3.0
}

fn rule_59_a_touch_before_the_second_part_takes_it_away(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The hand let go at half the speed, so each part is a half. It comes back 240 frames later, and stays.
    let script = lets_go(&track, (EASY, 480), 0.0, 0.5).hand(27_040, 2, 0.0);
    let played = play(make, &script);
    speed_is(&played, 27_040, 0.5 + 0.25);
    // The first part goes on, and the touch takes away what it gives. The path still moves at a half until 27_616.
    speed_is(&played, 27_280, 0.5 + 0.5 - 0.25);
    speed_is(&played, 27_520, 0.5);
    // Nothing of the second part comes, and the path rests at 28_576.
    speed_is(&played, 28_096, 0.25);
    let place = 22_144.0 + 2400.0 + 120.0 + 0.5 * 240.0;
    for n in [28_577, 30_000, 31_900] {
        speed_is(&played, n, 0.0);
        place_is(&played, n, place);
        hand_is(&played, n, true);
    }
    // At the speed of the deck, all of it was still to come.
    let played = play(make, &lets_go(&track, (EASY, 480), 0.0, 1.0).hand(27_040, 2, 0.0));
    speed_is(&played, 27_600, 1.0);
    speed_is(&played, 28_096, 0.5);
    speed_is(&played, 29_000, 0.0);
    place_is(&played, 29_000, 22_144.0 + 4800.0 + 240.0);
}

fn rule_59_a_touch_during_the_second_part_multiplies_it(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The hand comes back in the middle of the second part, which is over at 28_576, or later. Then that is over before the
    // touch.
    for touch in [28_096, 28_336, 28_500] {
        for (speed, still) in [(0.5, 0.5), (1.0, 1.0), (-1.0, 1.0), (3.0, 1.0)] {
            let played = play(make, &lets_go(&track, (EASY, 480), 0.0, speed).hand(touch, 2, 0.0));
            let left = |n: f64| 1.0 - soft(((n - touch as f64) / 480.0).clamp(0.0, 1.0));
            let part = |n: f64| soft(((n - 27_616.0) / 960.0).clamp(0.0, 1.0));
            let own = |n: f64| ((1.0 - still) + still * part(n)) * left(n);
            for n in (27_616..29_100).step_by(20) {
                speed_is(&played, n, speed * (1.0 - part(n as f64)) + own(n as f64));
            }
            // The first part came back in the middle of the 480 frames after 26_800. The rest is the surface under the curve.
            let end = touch as f64 + 480.0;
            let corners = [27_616.0, touch as f64, 28_576.0, end];
            let gone = (1.0 - still) * (27_616.0 - 27_040.0)
                + corners
                    .windows(2)
                    .map(|two| if two[0] < two[1] { area(two[0], two[1], own) } else { 0.0 })
                    .sum::<f64>();
            place_is(&played, 30_000, 22_144.0 + speed * (4800.0 + 240.0) + gone);
            speed_is(&played, 30_000, 0.0);
            hand_is(&played, 30_000, true);
        }
    }
}

fn rule_59_each_release_has_its_own_two_parts(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The hand lets go at the speed of the deck, and then taps the wheel for 340 frames, without a movement. It lets go again
    // 840 frames after the first time, so the first glide is still heard: `gap` later its speed is 1 - soft(840 / 960).
    let script = lets_go(&track, (EASY, 480), 0.0, 1.0).hand(27_300, 2, 0.0).release(27_640, 2, 0.0);
    let played = play(make, &script);
    let still = 1.0 - soft(0.875);
    let path = |n: f64| 1.0 - soft(((n - 27_616.0) / 960.0).max(0.0));
    let own = |n: f64| {
        // Nothing much came of the second part of the first release: it began at 27_616, and at 27_780 the touch is over.
        let old = soft(((n - 27_616.0) / 960.0).max(0.0)) * (1.0 - soft(((n - 27_300.0) / 480.0).clamp(0.0, 1.0)));
        old + (1.0 - still) * soft(((n - 27_640.0) / 480.0).clamp(0.0, 1.0))
    };
    // How long the second part of the second release takes is open here. It begins at 28_456.
    for n in (27_300..28_456).step_by(4) {
        speed_is(&played, n, path(n as f64) + own(n as f64));
    }
    speed_is(&played, 30_000, 1.0);
    hand_is(&played, 30_000, false);
}

fn rule_59_a_release_with_only_its_place_known_has_two_parts_too(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The way of 408 frames is heard in one `gap`, at half the normal speed. That speed comes over 480 frames and goes over
    // 480. The deck loses a half and gets it back in the same frames, so nobody hears anything but the way itself.
    for tap in [false, true] {
        let script = playing(load(R, &track), 14_000);
        let script = if tap { script.hand(10_000, 1, 0.0) } else { script };
        let played = play(make, &script.release(10_000, 1, seconds(408.0)));
        for n in (9900..13_000).step_by(20) {
            speed_is(&played, n, 1.0);
            place_is(&played, n, (n - 96) as f64);
        }
        hand_is(&played, 10_000 + REST - 1, true);
        hand_is(&played, 10_000 + REST + 1, false);
    }
}

fn rule_59_a_still_hand_in_the_glide_of_an_earlier_one_counts_with_20_ms(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The speed of the first hand goes from 26,872 to 27,832. The second one doesn't move and lets go at 27,280. At 27,352
    // the track still has half of the first speed, so half of the deck's own speed comes from then on, over 960 frames.
    let script = lets_go(&track, (Wheel::JOG, 48), 0.0, 1.0).hand(26_900, 2, 0.0).release(27_280, 2, 0.0);
    let played = play(make, &script);
    speed_is(&played, 27_832, 0.5 + 0.5 * 0.5);
    speed_is(&played, 28_072, 0.5 + 0.5 * 0.896_484_375);
    speed_is(&played, 28_312, 1.0);
    hand_is(&played, 28_311, true);
    hand_is(&played, 28_313, false);
}

fn rule_59_play_on_a_paused_deck_that_still_glides_counts_as_for_a_still_hand(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        let played =
            pulled(make, wheel, every, 1.0, |s| s.release(46_800, 1, seconds(4800.0)).press(46_810, Press::Play));
        let begins = 46_800 + gap;
        let part = |n: u64, from: u64, over: f64| soft((n.saturating_sub(from) as f64 / over).min(1.0));
        for n in (46_811..begins + REST_AFTER).step_by(7) {
            speed_is(&played, n, 1.0 - part(n, begins, 960.0) + part(n, 46_810, 480.0));
        }
        hand_is(&played, begins + REST_AFTER - 1, true);
        hand_is(&played, begins + REST_AFTER + 1, false);
        // The end of the hand's way, what it glides further, and the deck without the 240 frames of its release.
        let hand = 44_800.0 + (960 - smooth) as f64 / 2.0;
        place_is(&played, 50_000, hand + 50_000.0 - 46_810.0 - 240.0);
    }
}

fn rule_59_a_hand_that_moves_lets_go_without_a_click(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    let (mut worst, mut backwards) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (wheel, every) in [(Wheel::TRACKPAD, 480), (Wheel::JOG, 48)] {
        for speed in [-2.0, -1.0, -0.5, 0.5, 1.0, 3.0] {
            // Alone, and with a hand that comes back in the first part, between the two, and in the second one.
            for back in [None, Some(200), Some(700), Some(1300), Some(1700)] {
                let script = lets_go(&track, (wheel, every), 0.0, speed);
                let script = match back {
                    Some(after) => script.hand(26_800 + after, 2, 0.0).release(28_900 + after, 2, 0.0),
                    None => script,
                };
                let sound = play(make, &script).sound;
                let click = measure::click(&sound[26_000..], R);
                *(if speed < -1.0 { &mut backwards } else { &mut worst }) =
                    click.db.max(if speed < -1.0 { backwards } else { worst });
                let at = 26_000 + click.frame;
                // One of the rare cases: backwards faster than normal speed, the track turns round in the glide.
                // Its limit is -70 dB. At 3 times backwards it is already -70.2 dB, and at 4 times -66.4 dB on the reference deck.
                let limit = if speed < -1.0 { -70.0 } else { -80.0 };
                assert!(click.db < limit, "{wheel:?}, {speed} times, back {back:?}: {:.1} dB at {at}", click.db);
            }
        }
    }
    println!("a release in full movement: {worst:.1} dB at most");
    println!("backwards at twice the speed: {backwards:.1} dB at most");
}

fn rule_59_touch_and_release_make_no_click(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let mut script = playing(load(R, &track), 40_000);
    for i in 0..10 {
        let at = 5000 + i * 3000;
        script = script.hand(at, i + 1, 0.0).release(at + 100 + i * 200, i + 1, 0.0);
    }
    let click = measure::click(&play(make, &script).sound, R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, click.frame);
}

fn rule_60_a_release_with_an_older_number_is_ignored(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000)
        .hand(10_000, 1, 0.0)
        .release(11_000, 1, 0.0)
        .hand(12_500, 2, 0.0)
        .release(13_000, 1, 0.0)
        .hand(14_000, 2, 0.01);
    let played = play(make, &script);
    // The first touch makes the track 1000 frames late, and the second one holds it 240 further.
    place_is(&played, 14_000, 12_500.0 - 96.0 - 1000.0 + 240.0);
    place_is(&played, 19_000, 11_644.0 + 480.0);
    hand_is(&played, 19_000, true);
}

fn rule_60_a_report_after_the_release_is_ignored(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 6000)
        .hand(12_000, 1, 0.0)
        .hand(12_480, 1, 0.02)
        .release(13_300, 1, 0.02)
        .hand(13_320, 1, 0.01)
        .release(13_400, 1, 0.02)
        .hand(13_600, 1, 0.5);
    let played = play(make, &script);
    stands(&played, 16_500, State::Paused, 10_960.0);
    hand_is(&played, 16_500, false);
}

fn rule_60_a_higher_number_ends_the_touch_before_it(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000)
        .hand(10_000, 1, 0.0)
        .hand(10_480, 1, 0.01)
        .hand(12_000, 2, 0.0)
        // The release of the first one comes late.
        .release(12_100, 1, 0.01)
        .hand(12_480, 2, 0.01)
        .release(14_000, 2, 0.01);
    let played = play(make, &script);
    place_is(&played, 14_000, 9904.0 + 240.0 + 960.0);
    speed_is(&played, 14_000, 0.0);
    place_is(&played, 18_000, 11_104.0 + 4000.0 - 240.0);
}

fn rule_60_a_release_whose_touch_was_lost_still_moves_the_track(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let played = play(make, &playing(load(R, &track), 14_000).release(10_000, 1, 0.01));
    speed_is(&played, 10_000, 1.0);
    // Rule 59: 480 frames in 816. The deck gives up that part of its own speed for 816 frames, and that is 480 too.
    place_is(&played, 10_000 + REST, 9904.0 + REST as f64 + 480.0 - 480.0);
    speed_is(&played, 13_000, 1.0);
}

fn rule_61_the_volume_is_a_function_of_the_speed(make: Make) {
    let track = level(120_000);
    for (speed, volume) in [
        (0.15, 0.103_515_625),
        (0.3, 0.5),
        (0.6, 1.0),
        (1.0, 1.0),
        (4.0, 1.0),
        (8.0, 1.0),
        (10.0, 0.896_484_375),
        (12.0, 0.5),
        (16.0, 0.0),
        (20.0, 0.0),
    ] {
        for speed in [speed, -speed] {
            let script = standing(60_000, load(R, &track), 5000);
            let sound = play(make, &steady(script, 1, 62_000, 2688, 384, 0.0, speed)).sound;
            for n in [63_400, 64_001, 65_200] {
                volume_is(&sound, n, volume);
            }
        }
    }
}

fn rule_61_each_turn_of_the_hand_passes_through_silence(make: Make) {
    let track = level(100_000);
    let mut script = standing(40_000, load(R, &track), 26_000);
    // 60 ms each way, 4 times a second.
    for k in (0..24_000).step_by(384) {
        let turn = std::f64::consts::TAU * 4.0 * seconds(k as f64);
        script = script.hand(42_000 + k, 1, 0.03 * (1.0 - turn.cos()));
    }
    let played = play(make, &script);
    let mut turns = 0;
    for n in 42_001..65_000 {
        let (now, next) = (before(&played, n).speed, before(&played, n + 1).speed);
        volume_is(&played.sound, n, hand_volume(now));
        if now * next < 0.0 {
            turns += 1;
            assert!(played.sound[n as usize][0].abs() < 1e-4, "the turn at output frame {n} isn't silent");
        }
    }
    assert_eq!(turns, 3, "how many times the hand turned round");
}

fn rule_61_there_is_no_rise_and_no_fall_under_the_hand(make: Make) {
    let track = level(100_000);
    let script = |presses: &[(u64, Press)]| {
        let mut script = playing(load(R, &track), 20_000);
        for (at, press) in presses {
            script = script.press(*at, press.clone());
        }
        steady(script, 1, 10_000, 9600, 480, 0.0, 1.0)
    };
    let plain = play(make, &script(&[]));
    for k in [0, 100, 200, 300, 400] {
        // The hand is only heard 816 frames later, so this is the deck that slows down.
        volume_is(&plain.sound, 10_000 + k, hand_volume(1.0 - soft(k as f64 / 480.0)));
    }
    let pressed = play(make, &script(&[(14_000, Press::Play), (15_000, Press::Play), (16_000, Press::CueDown)]));
    assert!(plain.sound == pressed.sound, "a button is heard under the hand");
}

fn rule_63_before_the_first_frame_it_is_silent_and_the_real_place_is_kept(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // From frame 1000, one second back and then 1.01 seconds forward.
    let mut script = steady(standing(1000, load(R, &track), 60_000), 1, 3000, 24_000, 480, 0.0, -2.0);
    script = steady(script, 1, 27_480, 24_000, 480, -0.98, 2.0);
    let played = play(make, &script);
    // Frame 0 is reached after 500 frames of the way, heard 960 later.
    for n in (5000..50_000).step_by(1000) {
        stands(&played, n, State::Paused, 0.0);
    }
    silent(&played.sound, 5000, 50_000);
    place_is(&played, 51_480 + REST, 1960.0);
}

fn rule_63_past_the_end_the_deck_does_not_pause_and_the_real_place_is_kept(make: Make) {
    let track = soft_low_notes(R, 20_000, 0);
    let mut script = steady(playing(load(R, &track), 60_000), 1, 10_000, 14_400, 480, 0.0, 1.0);
    script = steady(script, 1, 24_400, 14_400, 480, 0.3, -1.0).release(45_000, 1, 0.0);
    let played = play(make, &script);
    // Held at 10,144, the end is reached after 9856 frames of the way, at 20,816, and again on the way back at 29,904.
    for n in (21_000..29_800).step_by(100) {
        stands(&played, n, State::Playing, 20_000.0);
    }
    silent(&played.sound, 21_000, 29_800);
    place_is(&played, 44_000, 10_144.0);
    // And the deck plays on from there.
    place_is(&played, 50_000, 10_144.0 + 5000.0 - 240.0);
}

fn rule_63_a_playing_deck_let_go_before_the_start_waits_for_the_track(make: Make) {
    let track = level(48_000);
    // Held at 1144, and 0.05 seconds back: 1256 before the start.
    let script = steady(playing(load(R, &track), 16_000), 1, 1000, 2400, 480, 0.0, -1.0).release(8000, 1, -0.05);
    let played = play(make, &script);
    // 240 frames are lost in the release, so frame 0 sounds 1496 frames after it.
    for n in [8000, 8500, 9000, 9496] {
        stands(&played, n, State::Playing, 0.0);
    }
    silent(&played.sound, 6000, 9400);
    volume_is(&played.sound, 9600, 1.0);
    place_is(&played, 9596, 100.0);
    place_is(&played, 15_000, 15_000.0 - 9496.0);
}

fn rule_63_a_playing_deck_let_go_past_the_end_pauses_there(make: Make) {
    let track = soft_low_notes(R, 20_000, 0);
    let script = steady(playing(load(R, &track), 60_000), 1, 10_000, 14_400, 480, 0.0, 1.0)
        .release(30_000, 1, 0.3)
        .press(35_000, Press::CueDown);
    let played = play(make, &script);
    stands(&played, 30_000, State::Playing, 20_000.0);
    stands(&played, 30_002 + REST, State::Paused, 20_000.0);
    // Rule 19: Cue at the end goes back to the cue point.
    stands(&played, 36_000, State::Paused, 0.0);
}

fn rule_63_a_paused_deck_stands_on_a_whole_frame_or_at_the_end(make: Make) {
    let track = soft_low_notes(R, 20_000, 0);
    for (moved, stays) in
        [(100.4, 10_100.0), (100.6, 10_101.0), (-0.4, 10_000.0), (15_000.0, 20_000.0), (-15_000.0, 0.0)]
    {
        let script = standing(10_000, load(R, &track), 9000)
            .hand(12_000, 1, 0.0)
            .hand(13_000, 1, seconds(moved))
            .release(16_000, 1, seconds(moved));
        let played = play(make, &script);
        place_is(&played, 15_900, (10_000.0 + moved).clamp(0.0, 20_000.0));
        stands(&played, 16_002 + REST, State::Paused, stays);
    }
    // Past the end it is like a track that has ended: Play does nothing, and Cue goes back to the cue point.
    let past = |press| {
        let script = standing(10_000, load(R, &track), 9000).hand(12_000, 1, 0.0).hand(13_000, 1, seconds(15_000.0));
        play(make, &script.release(15_000, 1, seconds(15_000.0)).press(17_000, press))
    };
    stands(&past(Press::Play), 18_000, State::Paused, 20_000.0);
    let cue = past(Press::CueDown);
    stands(&cue, 17_001, State::Paused, 0.0);
    assert_eq!(before(&cue, 17_001).cue, 0);
}

fn rule_64_what_is_not_decoded_is_silent_and_counted(make: Make) {
    let frames = level(60_000);
    let (mut writer, track) = Track::new(R, Some(60_000));
    // One piece of 16,384 frames is ready, and no more for the whole test.
    assert!(writer.push(&frames[..CHUNK]).is_ok());
    let mut script =
        steady(standing(10_000, load_track(track, Beats::default()), 30_000), 1, 12_000, 9600, 480, 0.0, 1.0);
    script = steady(script, 1, 24_000, 9600, 480, 0.2, -1.0);
    let played = play(make, &script);
    // The place at output frame `n` is `n - 3056`: the edge is at 19,440. The filter may need up to 600 frames more.
    volume_is(&played.sound, 19_440 - 480 - 600, 1.0);
    // It falls along `soft` over 480 frames, or up to 4% more at this speed, however much sooner that is over.
    let falls_like = |sooner: usize, falls: f64| {
        (0..500).all(|k| {
            let volume = f64::from(played.sound[19_440 - sooner - k][0]) / 0.5;
            (volume - soft(k as f64 / falls)).abs() < 2e-3
        })
    };
    assert!(
        (0..=600).any(|sooner| (480..=500).any(|falls| falls_like(sooner, falls.into()))),
        "the volume doesn't fall along the curve before the hole"
    );
    silent(&played.sound, 19_440, 24_000);
    assert_eq!(before(&played, 18_000).missing, 0);
    let missing = before(&played, 24_000).missing;
    assert!((24_000 - 19_440..=24_000 - 19_440 + 600).contains(&missing), "{missing} frames are missing");
    // The hand is back at 10,000 at 33,600.
    volume_is(&played.sound, 32_000, 1.0);
    place_is(&played, 33_600 + REST, 10_000.0);
    // The track itself starts with a click.
    let click = measure::click(&played.sound[11_500..], R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, 11_500 + click.frame);
    drop(writer);
}

/// A deck that stands at 1000 and is moved from output frame 3000 on, at a steady speed, into a track of which only 16,384
/// frames are decoded. Its place at output frame `n` is `1000 + speed × (n - 3000 - 1056)`.
fn into_a_hole(frames: &[Frame], speed: f64) -> (TrackWriter, ByHandScript) {
    let (mut writer, track) = Track::new(R, Some(frames.len() as u64));
    assert!(writer.push(&frames[..CHUNK]).is_ok());
    let lasts = (15_384.0 / speed) as u64 + 3000;
    let script = standing(1000, load_track(track, Beats::default()), lasts + 3000);
    let place = move |n: f64| 1000.0 + speed * (n - 3000.0 - DELAY as f64);
    let when = move |place: f64| 3000.0 + DELAY as f64 + (place - 1000.0) / speed;
    (
        writer,
        ByHandScript {
            script: steady(script, 1, 3000, lasts, 240, 0.0, speed),
            place: Box::new(place),
            when: Box::new(when),
        },
    )
}

struct ByHandScript {
    script: Script,
    /// Where the track is at an output frame, and the other way around.
    place: Box<dyn Fn(f64) -> f64>,
    when: Box<dyn Fn(f64) -> f64>,
}

fn rule_64_the_fall_before_it_takes_10_ms_at_any_speed(make: Make) {
    for speed in [0.5, 1.0, 2.0, 4.0, 8.0] {
        let (writer, moved) = into_a_hole(&level(60_000), speed);
        let sound = play(make, &moved.script).sound;
        // 480 track frames, or 480 output frames when the hand is faster than normal speed.
        let falls = 480.0 * f64::max(speed, 1.0);
        // The rules leave open how many frames the filter needs. A faster one needs more.
        let most = 600.0 * f64::max(speed / 2.0, 1.0);
        let hole = (moved.when)(CHUNK as f64).ceil() as u64;
        let from = (moved.when)(CHUNK as f64 - falls - most) as u64 - 100;
        // Near normal speed it may take up to 4% longer.
        let longer = if speed == 1.0 { 20 } else { 0 };
        let falls_like = |reach: u64, falls: f64| {
            (from..hole).all(|n| {
                let left = CHUNK as f64 - reach as f64 - (moved.place)(n as f64);
                let got = f64::from(sound[n as usize][0]) / 0.5;
                (got - hand_volume(speed) * soft(left / falls)).abs() < 2e-3
            })
        };
        let any = (0..=most as u64).any(|reach| (0..=longer).any(|more| falls_like(reach, falls + f64::from(more))));
        assert!(any, "at {speed} times the speed, it doesn't fall along the curve");
        silent(&sound, hole, hole + 1000);
        drop(writer);
    }
}

fn rule_64_a_track_that_arrives_in_the_middle_of_the_fall_rises_from_there(make: Make) {
    for speed in [1.0, 3.0, 8.0] {
        for left in [0.9, 0.6, 0.4, 0.2, 0.05] {
            for notes in [false, true] {
                // The notes would be above 1 kHz at 8 times the speed.
                if notes && speed > 3.0 {
                    continue;
                }
                let frames = if notes { soft_low_notes(R, 60_000, 0) } else { level(60_000) };
                let (mut writer, moved) = into_a_hole(&frames, speed);
                let arrives = (moved.when)(CHUNK as f64 - left * 480.0 * speed) as u64;
                let mut deck = ByHand::new(make);
                moved.script.presses.iter().for_each(|press| deck.press(press.at, press.press.clone()));
                moved.script.hands.iter().for_each(|hand| deck.hand(hand.at, hand.touch, hand.gone));
                let mut sound = deck.render_to(arrives);
                assert!(writer.push(&frames[CHUNK..]).is_ok());
                drop(writer);
                sound.extend(deck.render_to(arrives + 1000));
                if notes {
                    let click = measure::click(&sound[arrives as usize - 1000..], R);
                    assert!(click.db < -80.0, "{speed} times, {left} of the fall left: {:.1} dB", click.db);
                    continue;
                }
                let volume = |n: u64| f64::from(sound[n as usize][0]) / 0.5;
                // The first frame of the rise would have had this volume without the track, by the three frames before it.
                let [last, second, third] = [1, 2, 3].map(|back| volume(arrives - back));
                let first = 3.0 * last - 3.0 * second + third;
                for k in 0..900 {
                    let had = goes_on(last, first, k);
                    let wanted = had + (1.0 - had) * up(k);
                    let near = if k < S { 5e-4 } else { 1e-4 };
                    let got = volume(arrives + k);
                    assert!((got - wanted).abs() < near, "{speed} times, {left} left: {got} after {k}, not {wanted}");
                }
            }
        }
    }
}

fn rule_64_a_hand_that_lets_go_in_the_middle_of_the_fall_makes_no_click(make: Make) {
    let frames = soft_low_notes(R, 60_000, 0);
    // The hand holds a playing deck a little before the hole, and lets go at 30,000. The rest comes at 32,500.
    for before_it in (100..1000).step_by(100) {
        let (mut writer, track) = Track::new(R, Some(60_000));
        assert!(writer.push(&frames[..CHUNK]).is_ok());
        let place = (CHUNK - before_it) as f64;
        let mut deck = ByHand::new(make);
        deck.press(0, load_track(track, Beats::default()));
        deck.press(0, Press::Play);
        deck.hand(10_000, 1, 0.0);
        deck.hand(20_000, 1, seconds(place - 10_144.0));
        deck.release(30_000, 1, seconds(place - 10_144.0));
        let mut sound = deck.render_to(32_500);
        // It is at normal speed again after 480 frames, and 240 frames late.
        silent(&sound, 30_000 + 240 + before_it as u64, 32_500);
        assert!(writer.push(&frames[CHUNK..]).is_ok());
        drop(writer);
        sound.extend(deck.render_to(34_000));
        for n in 32_600..34_000 {
            sounds(&sound, n, &frames, place + (n - 30_000) as f64 - 240.0, 1.0);
        }
        let click = measure::click(&sound[29_500..], R);
        assert!(click.db < -80.0, "{before_it} before it: {:.1} dB at {}", click.db, 29_500 + click.frame);
    }
    // The hand lets go while it moves, on a paused deck. The volume follows the speed and the place down to 0.
    for before_it in (100..1500).step_by(100) {
        let (writer, moved) = into_a_hole(&frames, 1.0);
        let release = (moved.when)((CHUNK - before_it) as f64) as u64 - GAP;
        let mut script = moved.script;
        script.hands.retain(|hand| hand.at < release);
        let sound = play(make, &script.release(release, 1, seconds((release - 3000) as f64))).sound;
        let click = measure::click(&sound[release as usize..], R);
        assert!(
            click.db < -80.0,
            "paused, {before_it} before it: {:.1} dB at {}",
            click.db,
            release as usize + click.frame
        );
        drop(writer);
    }
}

fn rule_65_play_changes_only_what_happens_at_the_release(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 10_000)
        .hand(12_000, 1, 0.0)
        .press(13_000, Press::Play)
        .release(15_000, 1, 0.0);
    let played = play(make, &script);
    stands(&played, 13_000, State::Paused, 10_000.0);
    for n in [13_001, 14_000, 15_000] {
        stands(&played, n, State::Playing, 10_000.0);
        speed_is(&played, n, 0.0);
    }
    silent(&played.sound, 11_000, 15_000);
    speed_is(&played, 15_240, 0.5);
    place_is(&played, 18_000, 10_000.0 + 3000.0 - 240.0);
}

fn rule_65_pause_does_not_move_the_position(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000)
        .hand(10_000, 1, 0.0)
        // Made while the owner still heard frame 9004.
        .press_heard(12_000, 9100, Press::Play)
        .release(15_000, 1, 0.0);
    let played = play(make, &script);
    stands(&played, 12_000, State::Playing, 10_144.0);
    stands(&played, 12_001, State::Paused, 10_144.0);
    stands(&played, 19_000, State::Paused, 10_144.0);
    silent(&played.sound, 10_480, 20_000);
}

fn rule_65_tempo_counts_from_the_release(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000)
        .hand(10_000, 1, 0.0)
        .press(12_000, Press::Tempo(-0.1))
        .press(12_000, Press::KeyLock(true))
        .release(13_000, 1, 0.0);
    let played = play(make, &script);
    let status = before(&played, 12_900);
    assert_eq!((status.tempo, status.key_lock, status.speed), (-0.1, true, 0.0));
    place_is(&played, 13_000, 10_144.0);
    speed_is(&played, 13_240, 0.45);
    speed_is(&played, 13_480, 0.9);
    place_is(&played, 18_000, 10_144.0 + 0.9 * (5000.0 - 240.0));
}

fn rule_65_a_tempo_move_during_the_release_waits_until_it_is_over(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000)
        .hand(10_000, 1, 0.0)
        .release(12_000, 1, 0.0)
        .press(12_100, Press::Tempo(0.1))
        .press(12_200, Press::Tempo(-0.05));
    let played = play(make, &script);
    // The release goes to the tempo that it began with. Then the last move counts, in a straight line.
    speed_is(&played, 12_240, 0.5);
    assert_eq!(before(&played, 12_240).tempo, -0.05);
    speed_is(&played, 12_480, 1.0);
    place_is(&played, 12_480, 10_144.0 + 240.0);
    speed_is(&played, 12_720, 0.975);
    speed_is(&played, 12_960, 0.95);
    place_is(&played, 12_960, 10_384.0 + 468.0);
    place_is(&played, 18_960, 10_852.0 + 5700.0);
}

fn rule_65_a_tempo_move_waits_for_the_second_part_too(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The first part is over at 27_280, the second one begins at 27_616, and is over at 28_576.
    for at in [26_900, 27_400, 28_000] {
        let played = play(make, &lets_go(&track, (EASY, 480), 0.0, 1.0).press(at, Press::Tempo(0.1)));
        for n in [27_300, 27_900, 28_300, 28_575] {
            speed_is(&played, n, 1.0);
        }
        assert_eq!(before(&played, 28_300).tempo, 0.1);
        speed_is(&played, 28_816, 1.05);
        speed_is(&played, 29_056, 1.1);
        let begins = 22_144.0 + 28_576.0 - 22_000.0 - DELAY as f64;
        place_is(&played, 31_056, begins + 504.0 + 2200.0);
    }
}

fn rule_65_the_same_tempo_twice_after_a_hand_that_moved(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // The hand goes at the speed of the deck, so all of that comes back in the second part, which is over 1032 frames after
    // the release. Both moves wait until then, and the deck makes one line.
    let script = lets_go(&track, (Wheel::JOG, 48), 0.0, 1.0);
    let played = play(make, &script.press(27_300, Press::Tempo(0.1)).press(27_540, Press::Tempo(0.1)));
    for n in 26_700..=27_832 {
        speed_is(&played, n, 1.0);
    }
    speed_is(&played, 28_072, 1.05);
    speed_is(&played, 28_312, 1.1);
    // A deck that starts in the glide has all of its speed 480 frames later, while the hand still glides. So both moves
    // count at once, and the second line starts from the speed reached.
    let moved = |moves: bool| {
        pulled(make, Wheel::JOG, 48, 1.0, |s| {
            let s = s.release(46_800, 1, seconds(4800.0)).press(46_810, Press::Play);
            if moves { s.press(47_300, Press::Tempo(0.1)).press(47_540, Press::Tempo(0.1)) } else { s }
        })
    };
    let (without, played) = (moved(false), moved(true));
    hand_is(&without, 47_831, true);
    for n in 47_300..48_200_u64 {
        let line = if n < 47_540 { (n - 47_300) as f64 / 4800.0 } else { 0.05 + (n - 47_540).min(480) as f64 / 9600.0 };
        speed_is(&played, n, before(&without, n).speed + line);
    }
}

/// While the track still follows the hand too.
fn rule_65_the_same_tempo_again_starts_a_new_line(make: Make) {
    let track = soft_low_notes(R, 60_000, 0);
    // The hand stands from 8684 on and lets go at 9500, so the release has one part, which is over at 9980. With a `smooth`
    // of 17 ms too, the movement is heard until 10,316.
    for glides in [false, true] {
        let mut script = playing(load(R, &track), 12_000);
        if glides {
            let wheel = Wheel { gap: 17.0, smooth: 17.0 };
            script = script.on_wheel(wheel).hand(8000, 1, 0.0).hand(8684, 1, 0.01).release(9500, 1, 0.01);
        }
        let without = play(make, &script);
        if glides {
            hand_is(&without, 10_200, true);
        }
        let twice = script.press(10_000, Press::Tempo(-0.16)).press(10_100, Press::Tempo(-0.16));
        let played = play(make, &twice);
        // Rule 41: after 100 of its 480 frames, a new line starts from the speed reached.
        let reached = 1.0 - 0.16 * 100.0 / 480.0;
        for k in [1, 50, 240, 479] {
            let line = reached + (0.84 - reached) * k as f64 / 480.0;
            speed_is(&played, 10_100 + k, before(&without, 10_100 + k).speed - 1.0 + line);
        }
    }
}

fn rule_66_what_was_heard_in_the_2_ms_of_a_start_is_the_starting_point(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The deck starts from 5000 at output frame 10,000. The hand comes during the 2 ms or after them, and moves.
    for touch in [10_030, 10_300] {
        let own = |n: u64| {
            let k = n.saturating_sub(touch) as f64;
            4904.0 + (n - 10_000) as f64 - 480.0 * surface(k / 480.0)
        };
        for paused in [false, true] {
            for heard in [10_000, 10_001, 10_050, 10_095, 10_096, 10_110, 10_200] {
                let wanted = if heard < 10_096 { 5000.0 } else { own(heard) };
                let mut script = standing(5000, load(R, &track), 9000).press(10_000, Press::Play);
                script = script.hand(touch, 1, 0.0).hand(touch + 400, 1, -0.02);
                if paused {
                    script = script.press(10_500, Press::Play);
                }
                for press in [Press::CueDown, Press::LoopIn] {
                    let played = play(make, &script.clone().press_heard(12_500, heard, press));
                    let cue = before(&played, 12_501).cue;
                    assert_eq!(cue, wanted.round() as u64, "touched at {touch}, heard at {heard}, paused {paused}");
                }
            }
        }
    }
    // The hand has let go, and the owner pauses.
    let script = standing(5000, load(R, &track), 9000).press(10_000, Press::Play);
    let script = script.hand(10_300, 1, 0.0).release(10_600, 1, 0.01).press_heard(11_000, 10_050, Press::Play);
    stands(&play(make, &script), 11_001, State::Paused, 5000.0);
}

fn rule_66_cue_sets_the_cue_point_at_the_place_that_was_heard(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    for state in [State::Playing, State::Paused] {
        let mut script = playing(load(R, &track), 26_000);
        if state == State::Paused {
            // Under the hand, so the place is the same in both.
            script = script.press(10_100, Press::Play);
        }
        let script = steady(script, 1, 10_000, 4800, 480, 0.0, 0.5)
            .press_heard(14_000, 13_000, Press::CueDown)
            .press(14_500, Press::CueUp)
            .release(20_000, 1, 0.05);
        let played = play(make, &script);
        // At 13,000, the hand has gone 1944 × 0.5 frames. The track goes on under the hand.
        for n in [14_001, 14_600, 25_000] {
            assert_eq!(before(&played, n).cue, 10_144 + 972, "just before output frame {n}");
            assert_eq!(before(&played, n).state, state, "just before output frame {n}");
        }
        place_is(&played, 14_600, 10_144.0 + 0.5 * 3544.0);
        place_is(&played, 19_000, 12_544.0);
    }
}

fn rule_66_cue_with_quantize_takes_the_nearest_beat(make: Make) {
    let track = Track::from_frames(R, &soft_low_notes(R, 48_000, 0));
    let beats = Beats::new([1000.0, 9000.0, 17_000.4, 25_000.0]);
    let script = playing(load_track(track, beats), 22_000)
        .press(0, Press::Quantize(true))
        .hand(10_000, 1, 0.0)
        .hand(12_000, 1, 0.1)
        .press(11_900, Press::CueDown)
        .press(15_000, Press::CueDown);
    let played = play(make, &script);
    assert_eq!(before(&played, 12_000).cue, 9000);
    // At 14,944 the next beat is nearer.
    assert_eq!(before(&played, 15_001).cue, 17_000);
    place_is(&played, 16_000, 14_944.0);
}

/// The hand moves on at normal speed, lets go at 39,600, and is still heard until 41,376.
fn let_go_in_full_movement(script: Script) -> Script {
    steady(script, 1, 30_000, 9600, 480, 0.0, 1.0).release(39_600, 1, 0.2)
}

fn rule_66_after_the_release_cue_does_what_it_always_does(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // Rule 15: a playing deck goes back to its cue point.
    let playing = playing(load(R, &track), 45_000);
    let played = play(make, &let_go_in_full_movement(playing).press(39_840, Press::CueDown));
    stands(&played, 39_841, State::Paused, 0.0);
    assert_eq!(before(&played, 39_841).cue, 0);
    hand_is(&played, 39_841, false);
    silent(&played.sound, 39_840 + F, 45_000);
    let click = measure::click(&played.sound[36_000..], R);
    assert!(click.db < -80.0, "playing: {:.1} dB at output frame {}", click.db, 36_000 + click.frame);
    // Rule 17: on a paused one the cue point comes here. 9600 frames of the way are reported, and 816 not yet heard.
    let paused = standing(20_000, load(R, &track), 24_000);
    let played = play(make, &let_go_in_full_movement(paused).press(39_840, Press::CueDown));
    stands(&played, 39_841, State::Paused, 28_784.0);
    assert_eq!(before(&played, 39_841).cue, 28_784);
    silent(&played.sound, 39_840 + F, 45_000);
    // Rule 5: what sounds falls.
    let click = measure::click(&played.sound[36_000..], R);
    assert!(click.db < -80.0, "paused: {:.1} dB at output frame {}", click.db, 36_000 + click.frame);
}

fn rule_66_after_a_release_before_the_start_cue_plays_from_the_first_frame(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The hand pulls the track 2400 frames before its start and stops. While that still sounds, the deck shows place 0,
    // and that is the cue point.
    let script = Script::new(8000).press(0, load(R, &track)).hand(1000, 1, 0.0).hand(3400, 1, seconds(-2400.0));
    let script = script.release(3410, 1, seconds(-2400.0)).press(4500, Press::CueDown).press(6000, Press::CueUp);
    let played = play(make, &script);
    assert_eq!(before(&played, 4500).position, 0.0);
    assert_eq!(before(&played, 4501).state, State::Previewing);
    place_is(&played, 5500, 1000.0 - 96.0);
    sounds(&played.sound, 5500, &track, 904.0, 1.0);
    stands(&played, 6001, State::Paused, 0.0);
}

fn rule_66_after_a_release_past_the_end_cue_goes_back_to_the_cue_point(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = steady(standing(40_000, load(R, &track), 13_000), 1, 42_000, 9600, 480, 0.0, 1.0);
    let played = play(make, &script.release(51_610, 1, seconds(9600.0)).press(51_700, Press::CueDown));
    // The hand has moved the track to 48,644, and it still moves. The deck shows its end, so rule 19 counts.
    assert_eq!(before(&played, 51_700).position, 48_000.0);
    stands(&played, 51_701, State::Paused, 0.0);
    assert_eq!(before(&played, 51_701).cue, 0);
}

fn rule_65_after_the_release_play_does_what_it_always_does(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    // Rule 10: the place that was heard 100 frames before the press.
    let playing = playing(load(R, &track), 45_000);
    let played = play(make, &let_go_in_full_movement(playing).press_heard(39_600, 39_500, Press::Play));
    // At the frame of the release, the press comes first: it is still under the hand.
    assert_eq!(before(&played, 39_601).state, State::Paused);
    hand_is(&played, 39_601, true);
    let playing = crate::hand_reference::tools::playing(load(R, &track), 45_000);
    let played = play(make, &let_go_in_full_movement(playing).press_heard(39_840, 39_590, Press::Play));
    // 9904 where the hand came, 240 more, and the way of 28,534 frames, all at normal speed.
    stands(&played, 39_841, State::Paused, 9904.0 + 20_000.0 + 8774.0);
    hand_is(&played, 39_841, false);
    // A paused deck begins to play while the last movement still sounds, with no gap in between.
    let paused = standing(20_000, load(R, &track), 24_000);
    let played = play(make, &let_go_in_full_movement(paused).press(39_840, Press::Play));
    place_is(&played, 39_840, 28_784.0);
    // The hand moved until it let go, so the track goes 240 frames further. The deck's own speed is back after 480 frames, or
    // part of it comes later, at the latest when the glide is over, `gap` and 20 ms after the press.
    let at_once = 29_600.0 + 240.0 + 4160.0 - 240.0;
    let place = before(&played, 44_000).position;
    assert!((at_once - 1056.0 - 1e-4..=at_once + 1e-4).contains(&place), "{place}, and {at_once} at most");
    speed_is(&played, 44_000, 1.0);
    let click = measure::click(&played.sound[36_000..], R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, 36_000 + click.frame);
}

fn rule_66_cue_outside_the_track_takes_the_nearest_frame_inside(make: Make) {
    let track = soft_low_notes(R, 20_000, 0);
    for (gone, cue) in [(-1.0, 0), (1.0, 19_999)] {
        let script = standing(10_000, load(R, &track), 9000)
            .press(10_900, Press::CueDown)
            .hand(12_000, 1, 0.0)
            .hand(14_000, 1, gone)
            .press(17_000, Press::CueDown);
        assert_eq!(before(&play(make, &script), 18_000).cue, cue);
    }
}

fn rule_66_letting_go_of_a_held_cue_leaves_the_track_under_the_hand(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = standing(10_000, load(R, &track), 20_000)
        .press(10_900, Press::CueDown)
        .press(10_950, Press::CueUp)
        // The cue point sounds at 12,096. The hand comes at 11,904, and holds the track at 12,144.
        .press(12_000, Press::CueDown)
        .hand(14_000, 1, 0.0)
        .press(16_000, Press::CueUp)
        .hand(18_000, 1, 0.01)
        .release(21_000, 1, 0.01);
    let played = play(make, &script);
    assert_eq!(before(&played, 15_000).state, State::Previewing);
    stands(&played, 16_001, State::Paused, 12_144.0);
    place_is(&played, 20_000, 12_624.0);
    stands(&played, 30_000, State::Paused, 12_624.0);
    assert_eq!(before(&played, 30_000).cue, 10_000);

    // Without a release of Cue, the preview goes on after the hand, and then ends as always.
    let script = standing(10_000, load(R, &track), 20_000)
        .press(10_900, Press::CueDown)
        .press(10_950, Press::CueUp)
        .press(12_000, Press::CueDown)
        .hand(14_000, 1, 0.0)
        .release(16_000, 1, 0.0)
        .press(20_000, Press::CueUp);
    let played = play(make, &script);
    place_is(&played, 20_000, 12_144.0 + 4000.0 - 240.0);
    assert_eq!(before(&played, 20_000).state, State::Previewing);
    stands(&played, 20_001, State::Paused, 10_000.0);
}

fn rule_67_buttons_past_the_end_of_a_paused_track(make: Make) {
    let track = soft_low_notes(R, 12_000, 0);
    let script = || standing(11_000, load(R, &track), 10_000).press(100, Press::CueUp);
    let after = |script: Script, n: u64| {
        let status = before(&play(make, &script), n);
        (status.state, status.position, status.cue, status.mark)
    };
    // Held 1400 frames past the end.
    let held = || script().hand(13_000, 1, 0.0).hand(13_600, 1, 0.05).release(18_000, 1, 0.05);
    let end = (State::Paused, 12_000.0, 0, None);
    assert_eq!(after(held().press(16_000, Press::LoopIn), 16_001), end);
    assert_eq!(after(held().press(16_000, Press::CueDown), 16_001), (State::Paused, 12_000.0, 11_999, None));
    assert_eq!(after(held().press(16_000, Press::CueDown), 20_000), (State::Paused, 12_000.0, 11_999, None));
    assert_eq!(after(held().press(16_000, Press::Play), 16_001), (State::Playing, 12_000.0, 0, None));
    assert_eq!(after(held().press(16_000, Press::Play), 20_000), end);
    // The hand lets go while it moves. The deck passes the end, and still moves at 14,900. At 16,000 it stands.
    let let_go = || script().hand(13_000, 1, 0.0).release(13_600, 1, 0.05);
    hand_is(&play(make, &let_go()), 14_900, true);
    for at in [14_900, 16_000] {
        for press in [Press::LoopIn, Press::Play] {
            for n in [at + 1, 18_000] {
                assert_eq!(after(let_go().press(at, press.clone()), n), end, "{press:?} at {at}");
            }
        }
        for n in [at + 1, 18_000] {
            let cue = after(let_go().press(at, Press::CueDown), n);
            assert_eq!(cue, (State::Paused, 0.0, 0, None), "Cue at {at}");
        }
    }
}

fn rule_67_loop_in_on_a_paused_deck_that_glides_marks_the_place_and_the_glide_goes_on(make: Make) {
    for (wheel, every, gap, smooth) in DEVICES {
        let hands = |script: Script| script.release(46_800, 1, seconds(4800.0));
        let without = pulled(make, wheel, every, 1.0, hands);
        // Pressed in the glide, and made while the owner heard what was played 100 frames before.
        let at = 46_800 + gap + 300;
        let played = pulled(make, wheel, every, 1.0, |s| hands(s).press_heard(at, at - 100, Press::LoopIn));
        let status = before(&played, at + 1);
        let heard = before(&without, at - 100).position.round() as u64;
        assert_eq!((status.state, status.mark, status.cue, status.hand), (State::Paused, Some(heard), heard, true));
        assert!(played.sound == without.sound, "Loop in is heard");
        stands(&played, 50_000, State::Paused, 44_800.0 + (960 - smooth) as f64 / 2.0);
    }
}

fn rule_67_buttons_on_a_track_without_a_frame(make: Make) {
    for gone in [-0.05, 0.0, 0.05] {
        for press in [Press::LoopIn, Press::Play, Press::CueDown] {
            // Before the hand, under it, while it still moves after the release, and after that.
            for at in [900, 3000, 5100, 8000] {
                let script = Script::new(9000).press(0, load(R, &[])).hand(1000, 1, 0.0);
                let played = play(make, &script.release(5000, 1, gone).press(at, press.clone()));
                let status = before(&played, 8900);
                let got = (status.state, status.position, status.cue, status.mark, status.hand);
                assert_eq!(got, (State::Paused, 0.0, 0, None, false), "{press:?} at {at}, moved by {gone}");
                assert_eq!(before(&played, at + 1).state, State::Paused, "{press:?} at {at}, moved by {gone}");
                silent(&played.sound, 0, 9000);
            }
        }
    }
}

fn rule_68_presses_and_reports_that_wait_keep_their_order_when_the_card_changes(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The deck plays at 9904 when the card changes. Where it is 0.2 seconds later: the track, its state, whether the hand
    // is on, the place and the cue point.
    let after = |rate: u32, waits: &dyn Fn(&mut ByHand)| {
        let mut deck = ByHand::new(make);
        deck.press(0, load(R, &track));
        deck.press(0, Press::Play);
        deck.render_to(10_000);
        waits(&mut deck);
        deck.deck.set_rate(rate);
        deck.render_to(10_000 + u64::from(rate) / 5);
        let status = deck.deck.status();
        let place = if status.state == State::Playing { None } else { Some(status.position.round()) };
        (status.track, status.state, status.hand, place, status.cue)
    };
    let new = || load(R, &track);
    for rate in [44_100, R, 96_000] {
        // A new track, and then a touch: the hand moves the new track.
        let moves = |deck: &mut ByHand, at: u64| {
            deck.hand(at, 1, 0.0);
            deck.hand(at + 100, 1, 0.1);
        };
        for touch in [10_100, 10_200] {
            let got = after(rate, &|deck| {
                // At the same frame, the press comes first. The report is handed over before it.
                moves(deck, touch);
                deck.press(10_100, new());
            });
            assert_eq!(got, (2, State::Paused, true, Some(4800.0), 0), "{rate} Hz, touched at {touch}");
        }
        // The other way around, the new track forgets the hand.
        let got = after(rate, &|deck| {
            deck.press(10_250, new());
            moves(deck, 10_100);
        });
        assert_eq!(got, (2, State::Paused, false, Some(0.0), 0), "{rate} Hz");
        // Cue stops a deck that plays, and sets the cue point under a hand.
        let got = after(rate, &|deck| {
            deck.press(10_100, Press::CueDown);
            deck.hand(10_200, 1, 0.0);
        });
        assert_eq!(got, (1, State::Paused, true, Some(0.0), 0), "{rate} Hz");
        let got = after(rate, &|deck| {
            deck.press(10_200, Press::CueDown);
            deck.hand(10_100, 1, 0.0);
        });
        assert_eq!(got, (1, State::Playing, true, None, 9904), "{rate} Hz");
    }
}

fn rule_68_a_new_track_forgets_the_hand_until_the_next_touch(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let mut script = steady(playing(load(R, &track), 40_000), 1, 10_000, 4800, 480, 0.0, 1.0);
    script = script.press(14_900, load(R, &track));
    // The hand goes on, and lets go. Then it touches the new track.
    script = steady(script, 1, 15_000, 4800, 480, 0.1, 1.0).release(20_000, 1, 0.2);
    script = steady(script, 2, 25_000, 4800, 480, 0.0, 1.0);
    let played = play(make, &script);
    for n in [14_901, 18_000, 24_000] {
        stands(&played, n, State::Paused, 0.0);
        speed_is(&played, n, 0.0);
        hand_is(&played, n, false);
    }
    assert_eq!(before(&played, 14_901).track, 2);
    silent(&played.sound, 14_900 + F, 25_000 + GAP);
    place_is(&played, 28_000, 3000.0 - DELAY as f64);
    place_is(&played, 35_000, 4800.0);
    hand_is(&played, 35_000, true);
}

fn rule_68_the_old_sound_falls_at_the_speed_it_had(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for speed in [2.0, -1.0, 0.4] {
        let script = steady(standing(40_000, load(R, &track), 6000), 1, 42_000, 4800, 480, 0.0, speed);
        let sound = play(make, &script.press(45_000, load(R, &level(10)))).sound;
        let place = 40_000.0 + speed * (3000 - DELAY) as f64;
        for k in [0, 100, 240, 400] {
            sounds(&sound, 45_000 + k, &track, place + speed * k as f64, hand_volume(speed) * down(k));
        }
        silent(&sound, 45_480, 47_000);
    }
}

// From here on, only the real deck: what the reference deck doesn't know.

/// The reference deck has no filter: its tracks have only low notes.
#[test]
fn rule_62_notes_that_become_too_high_vanish_and_the_others_stay() {
    let loudest = |sound: &[Frame]| {
        let peak = sound.iter().flatten().fold(0.0_f32, |peak, side| peak.max(side.abs()));
        20.0 * f64::from(peak).log10()
    };
    for (speed, high) in [(2.0, 15_000.0), (4.0, 9000.0), (8.0, 4000.0), (12.0, 3000.0)] {
        for speed in [speed, -speed] {
            let play_note = |hz: f64| {
                let script = standing(100_000, load(R, &tracks::note(R, 200_000, hz, 0.9)), 9000);
                let sound = play(engine, &steady(script, 1, 102_000, 7680, 384, 0.0, speed)).sound;
                sound[104_500..109_000].to_vec()
            };
            let db = loudest(&play_note(high));
            assert!(db < -60.0, "at {speed} times the speed, {high} Hz still sounds at {db:.1} dB");
            // 500 Hz become 1000, 2000, 4000 or 6000 Hz, at the volume of rule 61.
            let sound = play_note(500.0);
            let power = sound.iter().map(|frame| f64::from(frame[0]).powi(2)).sum::<f64>() / sound.len() as f64;
            let change = 10.0 * (2.0 * power).log10() - 20.0 * (0.9 * hand_volume(speed)).log10();
            assert!(change.abs() < 0.1, "at {speed} times the speed, 500 Hz change by {change:.2} dB");
            let hz = measure::pitch(&sound, R).expect("a pure note has a pitch");
            assert!(
                measure::cents(hz, 500.0 * speed.abs()).abs() < 1.0,
                "at {speed} times the speed, 500 Hz become {hz}"
            );
        }
    }
}

/// A stop under a hand: what happens before it, the press, when, and the speed of the track at each output frame.
struct Stop {
    name: String,
    before: fn(Press) -> Script,
    press: fn() -> Press,
    at: u64,
    speed: fn(f64) -> f64,
}

fn touched(track: Press) -> Script {
    playing(track, 40_000).hand(20_000, 1, 0.0)
}

/// On a wheel at 1.5 times the normal speed, from 28,000 to 32,000. `way` says in which direction.
fn wheel_let_go(begin: Script, way: f64) -> Script {
    let speed = 1.5 * way;
    steady(begin.on_wheel(Wheel::JOG), 1, 28_000, 3952, 48, 0.0, speed).release(32_000, 1, speed * seconds(4000.0))
}

/// The same on a trackpad, backwards, on a paused deck.
fn trackpad_let_go(track: Press) -> Script {
    let script = steady(standing(25_000, track, 22_000).on_wheel(EASY), 1, 28_000, 3600, 400, 0.0, -1.0);
    script.release(32_000, 1, seconds(-4000.0))
}

/// On a wheel, from normal speed to the same speed backwards at 32,000.
fn turns_round(track: Press) -> Script {
    let script = standing(25_000, track, 22_000).on_wheel(Wheel::JOG);
    let script = steady(script, 1, 28_000, 4000, 40, 0.0, 1.0);
    steady(script, 1, 32_040, 3960, 40, seconds(3960.0), -1.0)
}

/// On a wheel, from a standstill to normal speed at 32,000.
fn sets_off(track: Press) -> Script {
    let script = standing(25_000, track, 22_000).on_wheel(Wheel::JOG).hand(30_000, 1, 0.0);
    steady(script, 1, 32_000, 4000, 40, 0.0, 1.0)
}

fn stops() -> Vec<Stop> {
    let new_track = || load(R, &level(10));
    let cue = || Press::CueDown;
    let mut all = vec![
        // 6 ms after the touch of a playing deck.
        Stop {
            name: "a new track after a touch".into(),
            before: touched,
            press: new_track,
            at: 20_288,
            speed: |n| 1.0 - soft((n - 20_000.0) / 480.0),
        },
        // 14 ms after a release. The glide takes 960 frames, and begins 72 frames after the release.
        Stop {
            name: "Cue in the glide of a paused deck".into(),
            before: |track| wheel_let_go(standing(25_000, track, 22_000), 1.0),
            press: cue,
            at: 32_672,
            speed: |n| 1.5 * (1.0 - soft((n - 32_072.0) / 960.0)),
        },
        Stop {
            name: "Cue in the glide of a playing deck".into(),
            before: |track| wheel_let_go(playing(track, 48_000), -1.0),
            press: cue,
            at: 32_672,
            // Faster than the deck, so all of its own speed comes back while the hand's speed goes.
            speed: |n| 2.5 * soft((n - 32_072.0) / 960.0) - 1.5,
        },
        // On a trackpad, the glide begins 816 frames after the release.
        Stop {
            name: "Cue in the glide on a trackpad".into(),
            before: trackpad_let_go,
            press: cue,
            at: 32_816 + 500,
            speed: |n| soft((n - 32_816.0) / 960.0) - 1.0,
        },
        // Near the end of the glide, the change is so slow that it never reaches 0.
        Stop {
            name: "Cue at the end of the glide".into(),
            before: trackpad_let_go,
            press: cue,
            at: 32_816 + 800,
            speed: |n| soft((n - 32_816.0) / 960.0) - 1.0,
        },
    ];
    // The hand turns round in 6 ms. The track stands still for a moment at 32,216.
    for at in [32_180, 32_210, 32_216, 32_217, 32_225, 32_250] {
        all.push(Stop {
            name: format!("a new track at {at}, where the hand turns round"),
            before: turns_round,
            press: new_track,
            at,
            speed: |n| 1.0 - 2.0 * soft((n - 32_072.0) / 288.0),
        });
    }
    for at in [32_150, 32_200, 32_220] {
        all.push(Stop {
            name: format!("a new track at {at}, where the hand sets off"),
            before: sets_off,
            press: new_track,
            at,
            speed: |n| soft((n - 32_072.0) / 288.0),
        });
    }
    all
}

fn rule_68_the_volume_goes_on_with_the_change_that_it_had(make: Make) {
    let (mut up_to_1, mut down_to_0, mut free) = (0, 0, 0);
    for stop in stops() {
        let sound = play(make, &(stop.before)(load(R, &level(60_000))).press(stop.at, (stop.press)())).sound;
        let volume = |n: u64| hand_volume((stop.speed)(n as f64));
        let (last, first) = (volume(stop.at - 1), volume(stop.at));
        // What the test takes as the speed must be what the deck does before the stop.
        volume_is(&sound, stop.at - 1, last);
        assert!((first - last).abs() > 1e-5, "{}: the volume doesn't change", stop.name);
        match goes_on(last, first, F) {
            end if (end - 1.0).abs() < 1e-9 => up_to_1 += 1,
            end if end.abs() < 1e-9 => down_to_0 += 1,
            _ => free += 1,
        }
        for k in 0..F {
            let wanted = goes_on(last, first, k) * down(k);
            let got = f64::from(sound[(stop.at + k) as usize][0]) / 0.5;
            assert!((got - wanted).abs() < 2e-4, "{}: {got} after {k} frames, and not {wanted}", stop.name);
        }
        silent(&sound, stop.at + F, stop.at + 2 * F);
    }
    assert!(up_to_1 > 1 && down_to_0 > 1 && free > 0, "{up_to_1} end at 1, {down_to_0} at 0, and {free} before that");
}

fn rule_68_a_change_that_reaches_0_or_1_ends_there(make: Make) {
    // The hand comes at 20,000. At 20,288, the speed of the deck is 1 - soft(0.6) = 0.31744, and at the frame before
    // 0.32105. The volume falls by about 0.01 at each frame, so it is at 0 long before the 480 frames are over.
    let sound = play(make, &touched(load(R, &level(60_000))).press(20_288, load(R, &level(10)))).sound;
    let (last, first) = (hand_volume(1.0 - soft(287.0 / 480.0)), hand_volume(1.0 - soft(0.6)));
    let frames = 2.0 * first / (last - first);
    assert!((60.0..200.0).contains(&frames), "it takes {frames} frames");
    silent_but_for(&sound, 20_288 + frames.ceil() as u64, 21_000, 1e-4);
    // Half way there, 0.8125 of the way is done: 2 × (1/2 - 1/8 + 1/32).
    let half = (frames / 2.0).round() as u64;
    let tolerance = (last - first) / 2.0;
    volume_near(&sound, 20_288 + half, first * (1.0 - 0.8125) * down(half), tolerance);
}

/// Nothing louder than `volume` on a track of [`level`].
#[track_caller]
fn silent_but_for(sound: &[Frame], from: u64, to: u64, volume: f64) {
    for n in from..to {
        volume_near(sound, n, 0.0, volume);
    }
}

#[track_caller]
fn volume_near(sound: &[Frame], n: u64, wanted: f64, tolerance: f64) {
    let got = f64::from(sound[n as usize][0]) / 0.5;
    assert!((got - wanted).abs() < tolerance, "the volume of output frame {n} is {got}, and should be {wanted}");
}

fn rule_68_a_stop_under_the_hand_makes_no_click(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for stop in stops() {
        if stop.name.contains("where the hand") {
            // No hand turns round or sets off in no time. Below are slower ones.
            continue;
        }
        let sound = play(make, &(stop.before)(load(R, &track)).press(stop.at, (stop.press)())).sound;
        let around = &sound[stop.at as usize - 480..stop.at as usize + 1440];
        let click = measure::click(around, R).db;
        assert!(click < -80.0, "{}: {click:.1} dB", stop.name);
    }
    // The hand turns round in 12 ms, which is as quick as a real one gets. On this wheel it is heard 216 frames later.
    let turns = |k: i64| {
        let k = k as f64;
        let after = (k + 288.0).clamp(0.0, 576.0);
        // At normal speed, then ever slower, and then ever faster the other way.
        (k + 4000.0).min(3712.0) + after - after * after / 576.0 - (k - 288.0).max(0.0)
    };
    let script = |track| {
        let script = standing(25_000, track, 22_000).on_wheel(Wheel::JOG);
        (-4000..4000).step_by(48).fold(script, |script, k| script.hand((32_000 + k) as u64, 1, seconds(turns(k))))
    };
    // In the middle of the turn, the volume is at 0 a few frames after the stop, or it just comes from there. That is a rare
    // case with its own limit.
    let mut worst = f64::NEG_INFINITY;
    for at in (31_800..32_700).step_by(20) {
        let sound = play(make, &script(load(R, &track)).press(at, load(R, &level(10)))).sound;
        let click = measure::click(&sound[at as usize - 480..at as usize + 1440], R).db;
        let after = at as i64 - 32_216;
        let limit = if after.abs() < 288 { -75.0 } else { -80.0 };
        assert!(click < limit, "a new track {after} frames after the middle of a turn: {click:.1} dB");
        worst = worst.max(click);
    }
    println!("a new track in the middle of a turn: {worst:.1} dB at most");
}

#[test]
fn rule_68_the_hand_stays_on_when_the_sound_card_changes() {
    let track = soft_low_notes(R, 100_000, 0);
    let mut deck = ByHand::new(engine);
    deck.press(0, load(R, &track));
    deck.press(0, Press::Play);
    deck.hand(10_000, 1, 0.0);
    deck.render_to(12_000);
    deck.place_is(10_144.0);
    // These two wait. They take effect before the card changes.
    deck.hand(12_300, 1, 0.01);
    deck.hand(12_600, 1, 0.02);
    deck.deck.set_rate(44_100);
    assert!(deck.deck.status().hand, "the hand is gone");
    // 27 ms are 1191 frames on this card.
    deck.render_to(12_000 + 1300);
    let place = deck.deck.status().position;
    assert!((place - 11_104.0).abs() <= 0.5, "the hand moved the track to {place}, and not to 11104");
    // The hand goes on: 0.05 seconds in all, still counted from the same touch.
    deck.hand(14_000, 1, 0.05);
    deck.render_to(16_000);
    let place = deck.deck.status().position;
    assert!((place - 12_544.0).abs() <= 0.5, "the hand moved the track to {place}, and not to 12544");
    deck.release(16_000, 1, 0.05);
    deck.render_to(20_410);
    // A tenth of a second later: 4800 frames, and 240 fewer for the release.
    let place = deck.deck.status().position;
    assert!((place - 17_104.0).abs() <= 0.6, "the track is at {place}, and not at 17104");
}

/// Plays from the start, and turns on a loop from 5000 to 15,000 while 15,000 is heard, at output frame 15,096. The first
/// blend is late, and ends at 17,016. Lap 1 ends at output frame 25,096, with a blend from 23,176 on.
fn in_a_loop(track: &[Frame], frames: u64) -> Script {
    playing(load(R, track), frames).press(5096, Press::LoopIn).press(15_096, Press::LoopOut)
}

const LOOP: Option<Loop> = Some(Loop { start: 5000, length: 10_000.0 });

#[test]
fn rule_67_loop_in_out_and_exit_work_under_the_hand_and_never_move_the_track() {
    let track = soft_low_notes(R, 100_000, 0);
    // Held at 10,144, and then 0.1 seconds further, at 14,944.
    let hands = |script| steady(script, 1, 10_000, 4800, 480, 0.0, 1.0);
    let plain = play(engine, &hands(playing(load(R, &track), 24_000)));
    let script = hands(playing(load(R, &track), 24_000))
        // Heard at 12,400: the hand has gone 1344 frames.
        .press_heard(13_000, 12_400, Press::LoopIn)
        .press(18_000, Press::LoopOut)
        .press(20_000, Press::LoopExit);
    let played = play(engine, &script);
    let status = before(&played, 13_001);
    assert_eq!((status.mark, status.cue, status.looping), (Some(11_488), 11_488, None));
    assert_eq!(before(&played, 18_001).looping, Some(Loop { start: 11_488, length: 3456.0 }));
    let status = before(&played, 20_001);
    assert_eq!((status.mark, status.looping), (None, None));
    for n in 10_001..24_000 {
        assert_eq!(before(&played, n).position, before(&plain, n).position, "just before output frame {n}");
    }
    assert!(played.sound == plain.sound, "a loop button is heard under the hand");
}

#[test]
fn rule_69_a_loop_stays_on_when_the_hand_lets_go_inside_it_and_its_laps_count_again() {
    let track = soft_low_notes(R, 100_000, 0);
    let script = in_a_loop(&track, 40_000).hand(20_000, 1, 0.0).release(22_000, 1, 0.0);
    let played = play(engine, &script);
    // Touched at 9904, held at 10,144. The end is 4856 frames further, and 240 are lost in the release.
    place_is(&played, 20_000, 9904.0);
    place_is(&played, 21_900, 10_144.0);
    assert_eq!(before(&played, 24_000).looping, LOOP);
    place_is(&played, 27_095, 14_999.0);
    place_is(&played, 27_096, 5000.0);
    place_is(&played, 37_095, 14_999.0);
    place_is(&played, 37_096, 5000.0);
    // The first kick of the loop is whole again.
    sounds(&played.sound, 27_096, &track, 5000.0, 1.0);
}

#[test]
fn rule_69_no_laps_under_the_hand() {
    let track = soft_low_notes(R, 100_000, 0);
    // From 10,144 to 19,744, over the end of the loop, and then back to 544, over its start.
    let mut script = steady(in_a_loop(&track, 60_000), 1, 20_000, 9600, 480, 0.0, 1.0);
    script = steady(script, 1, 32_000, 19_200, 480, 0.2, -1.0);
    let played = play(engine, &script);
    for (n, place, speed) in [
        (25_000, 10_144.0 + 3944.0, 1.0),
        (27_000, 16_088.0, 1.0),
        (31_500, 19_744.0, 0.0),
        (40_000, 19_744.0 - 6944.0, -1.0),
        (48_500, 4300.0, -1.0),
        (51_700, 1100.0, -1.0),
        (55_000, 544.0, 0.0),
    ] {
        place_is(&played, n, place);
        sounds(&played.sound, n, &track, place, hand_volume(speed));
        assert_eq!(before(&played, n).looping, LOOP, "just before output frame {n}");
    }
}

#[test]
fn rule_69_let_go_before_its_start_the_track_plays_into_the_loop() {
    let track = soft_low_notes(R, 100_000, 0);
    let script = steady(in_a_loop(&track, 60_000), 1, 20_000, 9600, 480, 0.0, -1.0).release(32_000, 1, -0.2);
    let played = play(engine, &script);
    // Held at 544. The start comes 4456 frames later, and the first jump 10,000 after it, both 240 late.
    place_is(&played, 31_900, 544.0);
    place_is(&played, 36_696, 5000.0);
    sounds(&played.sound, 36_696, &track, 5000.0, 1.0);
    place_is(&played, 46_695, 14_999.0);
    place_is(&played, 46_696, 5000.0);
    assert_eq!(before(&played, 50_000).looping, LOOP);
}

#[test]
fn rule_69_let_go_at_its_end_or_after_it_the_loop_is_off() {
    let track = soft_low_notes(R, 100_000, 0);
    // The end is 4856 frames after the place where the track is held.
    for (moved, stays) in [(4855.0, true), (4856.0, false), (4857.0, false), (9000.0, false)] {
        let script = in_a_loop(&track, 40_000).hand(20_000, 1, 0.0).hand(24_000, 1, seconds(moved)).release(
            28_000,
            1,
            seconds(moved),
        );
        let played = play(engine, &script);
        assert_eq!(before(&played, 27_900).looping, LOOP, "still under the hand, moved by {moved}");
        let status = before(&played, 28_002 + REST);
        assert_eq!((status.looping, status.mark), (LOOP.filter(|_| stays), None), "moved by {moved}");
        if !stays {
            place_is(&played, 35_000, 10_144.0 + moved + 7000.0 - 240.0);
        }
    }
}

#[test]
fn rule_69_a_blend_that_has_begun_goes_on_and_both_laps_follow_the_hand() {
    let track = soft_low_notes(R, 100_000, 0);
    // Half way through the blend: the old lap is at 14,040, and the new one at 4040.
    let script = steady(in_a_loop(&track, 40_000), 1, 24_136, 4800, 480, 0.0, 1.0);
    // The longest blend, so that it still goes on when the hand is heard.
    let long_blend = |rate| {
        let mut deck = engine(rate);
        deck.set_loop_blend(LOOP_LONG_MS);
        deck
    };
    let played = play(long_blend, &script);
    place_is(&played, 24_136, 14_040.0);
    for k in [0_u64, 100, 200, 300, 400, 900, 950] {
        // The deck slows down over 480 frames. The hand is heard 816 frames later, and is at its speed after 480 more.
        let own = k.min(480) as f64;
        let hand = k.saturating_sub(GAP) as f64;
        let further = own - 480.0 * surface(own / 480.0) + 480.0 * surface(hand / 480.0);
        let speed = 1.0 - soft(own / 480.0) + soft(hand / 480.0);
        let [old, new] = blend_at(960 + k as usize, 1920).map(f64::from);
        let (a, b) = (between(&track, 14_040.0 + further), between(&track, 4040.0 + further));
        let wanted = [0, 1].map(|side| (a[side] * old + b[side] * new) * hand_volume(speed));
        close(played.sound[24_136 + k as usize], wanted, 2.6e-4, 24_136 + k);
    }
    // After it, only the new lap is left: 4040 + 240 + 0.1 seconds.
    place_is(&played, 32_000, 9080.0);
    let click = measure::click(&played.sound[23_000..], R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, 23_000 + click.frame);
}

#[test]
fn rule_69_no_blend_begins_before_the_path_rests() {
    let track = soft_low_notes(R, 100_000, 0);
    // Let go at 10,144, while the hand still goes 4000 frames further.
    let script = in_a_loop(&track, 40_000).hand(20_000, 1, 0.0).release(28_000, 1, seconds(4000.0));
    let played = play(engine, &script);
    // The hand still moves when it lets go, so its speed ends over 20 ms and not over `smooth` (rule 57).
    let (rests, further) = (28_000 + GAP + REST_AFTER, 4000.0 / GAP as f64 * (REST_AFTER - SMOOTH) as f64 / 2.0);
    // It is faster than the deck, so all of the deck's own speed comes back in the last 960 frames (rule 59). The end of the
    // loop is reached before that. The deck is then 801 frames past it.
    for n in 28_001..rests {
        let (place, last) = (before(&played, n).position, before(&played, n - 1).position);
        assert!(place >= last - 1e-6, "just before output frame {n}: {place} comes after {last}");
        assert_eq!(before(&played, n).looping, LOOP, "just before output frame {n}");
    }
    place_is(&played, rests - 1, 14_144.0 + 479.0 + further);
    // Then a late blend, as for a Loop out that came late: 801 frames after the start.
    place_is(&played, 33_000, 14_144.0 + 5000.0 - 1296.0 + further - 10_000.0);
    // Only from the blend on: no hand gets to 7 times the normal speed as quickly as this one does before it.
    let begins = rests as usize - 10;
    let click = measure::click(&played.sound[begins..], R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, begins + click.frame);
}

#[test]
fn rule_69_no_blend_begins_before_both_parts_of_the_release_are_over() {
    let track = soft_low_notes(R, 100_000, 0);
    // The hand moves at the speed of the deck and lets go at 24,700. It is at 14,844 then, so the loop stays on. The track
    // gets to the end of the loop at 25,912, while the second part comes back, and the release is over at 26,476.
    let script = steady(in_a_loop(&track, 40_000), 1, 20_000, 4320, 480, 0.0, 1.0);
    let played = play(engine, &script.clone().release(24_700, 1, seconds(4700.0)));
    for n in (24_000..26_476).step_by(8) {
        place_is(&played, n, 10_144.0 + (n - 20_000 - DELAY) as f64);
        speed_is(&played, n, 1.0);
        sounds(&played.sound, n, &track, 10_144.0 + (n - 20_000 - DELAY) as f64, 1.0);
        assert_eq!(before(&played, n).looping, LOOP, "just before output frame {n}");
    }
    place_is(&played, 33_000, 10_144.0 + 13_000.0 - DELAY as f64 - 10_000.0);
    let click = measure::click(&played.sound[24_000..], R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, 24_000 + click.frame);
    // 160 frames later the hand is at 15,004, past the end. The track that is heard is still at 13,948.
    let played = play(engine, &script.release(24_860, 1, seconds(4860.0)));
    place_is(&played, 24_860, 13_948.0);
    assert_eq!(before(&played, 24_862).looping, None);
    place_is(&played, 33_000, 10_144.0 + 13_000.0 - DELAY as f64);
}

/// A grain machine that ignores its input and gives one quiet level, so the sound says who made it.
struct Marker;

const MARK: Frame = [0.125, -0.0625];

impl Stretch for Marker {
    fn hop(&self) -> usize {
        256
    }
    fn reach(&self) -> usize {
        512
    }
    fn behind(&self) -> usize {
        512
    }
    fn lead(&self) -> usize {
        3
    }
    fn begin(&mut self) {}
    fn grain(&mut self, _: &[Frame], _: usize, out: &mut [Frame]) {
        out.fill(MARK);
    }
}

fn with_marker(rate: u32) -> Box<dyn deck_core::Deck> {
    Box::new(Engine::with_key_lock(rate, Some(|_| Box::new(Marker))))
}

#[test]
fn rule_70_key_lock_is_off_under_the_hand_and_comes_back_after_it() {
    let track = level(100_000);
    let script = Script::new(40_000)
        .press(0, load(R, &track))
        .press(0, Press::Tempo(0.1))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Play);
    // The hand moves up to the release, at half the normal speed or as fast as the deck.
    for speed in [0.5, 1.1] {
        let script = steady(script.clone(), 1, 20_000, 9600, 480, 0.0, speed).release(29_600, 1, speed * 0.2);
        direct_until_the_release_is_over(&play(with_marker, &script), speed);
    }
}

fn direct_until_the_release_is_over(played: &Recording, speed: f64) {
    let mark = |n: usize| close(played.sound[n], MARK.map(f64::from), 1e-5, n as u64);
    mark(19_999);
    let (blend, ready) = (480, (KEY_LOCK_READY_MS * 48.0) as u64);
    assert_eq!(KEY_LOCK_BLEND_MS, 10.0);
    // The blend and the slowing down happen together. After it, the sound is read directly.
    for k in [0, 100, 200, 300, 400, 479] {
        let [old, new] = blend_at(k, blend).map(f64::from);
        let volume = hand_volume(1.1 * (1.0 - soft(k as f64 / 480.0)));
        let wanted = [0, 1].map(|side| (f64::from(MARK[side]) * old + f64::from(LEVEL[side]) * new) * volume);
        close(played.sound[20_000 + k], wanted, 1e-4, 20_000 + k as u64);
    }
    for n in (22_000..29_000).step_by(100) {
        volume_is(&played.sound, n, hand_volume(speed));
    }
    // It still moves when it lets go, so it is under the hand until 1776 frames later, and direct at least until then.
    let free = 29_600 + GAP + REST_AFTER;
    hand_is(played, free - 1, true);
    hand_is(played, free + 1, false);
    speed_is(played, free - 1, 1.1);
    for n in [free - 700, free, free + 1] {
        volume_is(&played.sound, n, 1.0);
    }
    for n in free + ready + F + 1..39_999 {
        mark(n as usize);
    }
}

/// Something after which key lock changes the sound. The blend begins at `at` or up to `span` later.
struct Blend {
    name: &'static str,
    at: u64,
    span: u64,
    /// With key lock or without it. Everything else is the same.
    script: fn(Script, bool) -> Script,
}

/// Key lock is on or off from `at` on, or it was never there.
fn lock(script: Script, there: bool, at: u64, on: bool) -> Script {
    if there { script.press(at, Press::KeyLock(on)) } else { script }
}

const BLENDS: [Blend; 5] = [
    Blend {
        name: "a start",
        at: 12_000,
        span: 3600,
        script: |script, there| lock(script, there, 0, true).press(12_000, Press::Play),
    },
    Blend {
        name: "key lock on",
        at: 12_000,
        span: 3600,
        script: |script, there| lock(script.press(2000, Press::Play), there, 12_000, true),
    },
    Blend {
        name: "key lock off",
        at: 12_000,
        span: 560,
        script: |script, there| lock(lock(script, there, 0, true).press(2000, Press::Play), there, 12_000, false),
    },
    Blend {
        name: "a touch",
        at: 12_000,
        span: 560,
        script: |script, there| lock(script, there, 0, true).press(2000, Press::Play).hand(12_000, 1, 0.0),
    },
    Blend {
        name: "a release",
        at: 11_440,
        span: 3600,
        script: |script, there| {
            lock(script, there, 0, true).press(2000, Press::Play).hand(10_000, 1, 0.0).release(10_960, 1, 0.0)
        },
    },
];

/// What comes in the middle of a blend.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Comes {
    /// A hand that stays, and moves.
    Touch,
    /// A hand that is there for 3 ms.
    Tap,
    /// The hand that made the blend begin lets go.
    Release,
    NewTrack,
}

#[test]
fn rule_70_a_touch_a_release_or_a_new_track_in_each_blend_of_key_lock() {
    let track = soft_low_notes(R, 60_000, 0);
    for blend in &BLENDS {
        let mut worst = f64::NEG_INFINITY;
        for at in (blend.at..blend.at + blend.span).step_by(160) {
            for comes in [Comes::Touch, Comes::Tap, Comes::Release, Comes::NewTrack] {
                if comes == Comes::Release && blend.name != "a touch" {
                    continue;
                }
                let sound = |there: bool| {
                    let script = Script::new(at + 5000).press(0, load(R, &track)).press(0, Press::Tempo(0.06));
                    let script = (blend.script)(script, there);
                    let script = match comes {
                        Comes::Touch => script.hand(at, 2, 0.0).hand(at + 700, 2, 0.01).hand(at + 1400, 2, 0.0),
                        Comes::Tap => script.hand(at, 2, 0.0).release(at + 144, 2, 0.0),
                        Comes::Release => script.release(at, 1, 0.0),
                        Comes::NewTrack => script.press(at, load(R, &level(1000))),
                    };
                    run(&mut *engine_that_locks(R), &script, &Blocks::Same(64))
                };
                let (locked, plain) = (sound(true), sound(false));
                let what = format!("{comes:?} {} frames after {}", at - blend.at, blend.name);
                for (one, two) in locked.blocks.iter().zip(&plain.blocks) {
                    assert_eq!(one.status.position, two.status.position, "{what}");
                }
                // 10 ms later the deck reads directly, until it is free again.
                let direct = match comes {
                    Comes::Touch | Comes::NewTrack => at + F..at + 5000,
                    Comes::Tap => at + F..at + 144 + F,
                    // The blend began with the touch, and the release takes 10 ms.
                    Comes::Release => blend.at + F..at + F,
                };
                for n in direct {
                    close(locked.sound[n as usize], plain.sound[n as usize].map(f64::from), 1e-5, n);
                }
                let click = measure::click(&locked.sound[at as usize - 480..], R);
                worst = worst.max(click.db);
                assert!(click.db < -80.0, "{what}: {:.1} dB, {} later", click.db, click.frame as i64 - 480);
            }
        }
        println!("{}: {worst:.1} dB at most", blend.name);
    }
}
