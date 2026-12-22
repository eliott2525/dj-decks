//! The rules of "Exact rules: Play, Pause, Cue and loading" in `engine/SPEC.md`, at least one test for each. The number
//! in the name is the number of the rule. Every expected value is worked out by hand, from the rule.
//!
//! Each test runs on two decks: `reference_deck::...` on the slow deck of `tests/reference`, and `real_deck::...` on
//! `deck_core::Engine`. `cargo test -p deck-bench reference_deck` checks the tests themselves.
//!
//! Most tests use 44,100 Hz for the file and the card. There 2 ms is 88 output frames, 10 ms is 441, and 50 ms is 2,205.
//! A track started from its first frame at output frame 0 has its frame `p` at output frame `p + 88`.
//!
//! # Where the rules can be read in two ways
//!
//! These tests and the reference deck take the reading that is best for a DJ:
//!
//! - **Rule 5, a stop during the fall of rule 24.** Both volumes are multiplied, as for a stop during a rise.
//! - **Rules 12 and 13, a press on the very frame where the track ends.** The end comes first: the last frame has already
//!   sounded, so the deck is paused at the end.
//! - **Rules 13 and 16, Play just after the end while Cue is held.** It does nothing, even if the owner still heard the
//!   track. With Cue held, Play means "go on" and not "pause".
//! - **Rules 16 and 20, a second Cue press after the end, with the first one still held.** It is a new press, so the
//!   release that follows belongs to it and does nothing.
//! - **Rule 22, a release heard before the load.** It is never ignored. Otherwise a preview could go on for ever.
//! - **Rule 22, a track that had just ended when the new one came.** It wasn't playing, so no press is ignored.
//! - **Rule 24, how the sound comes back.** The track doesn't shift by 2 ms: each frame sounds where it would have
//!   without the hole, so the beat stays in time. The position goes on during those 2 ms.
//! - **Rule 24, 50 ms.** They are counted in the time of the file.
//! - **Rule 24, missing frames.** Only counted while the deck plays. An older sound that still falls doesn't matter.
//! - **Rule 24, a cue point exactly on the real length.** It is past the last frame, so it becomes 0.
//! - **Rule 26 with rules 13 and 22.** What was heard before the change counts as heard at the change there too. So Play
//!   after a change never goes back to a track that ended before it, and is never ignored because of a load before it.
//! - **Rule 26, a card with the same rate.** It is another card, so the track starts again with a rise.
//! - **Rule 26, a position between two frames.** It is kept as it is. Only paused positions are whole.
//! - **Rule 26, a track that waits for the decoder.** It waits again, for the 50 ms of a start.

mod reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Script, run, run_with};
use deck_bench::tracks;
use deck_core::{Beats, CHUNK, Frame, Press, SILENCE, Stamped, State, Track};
use reference::tools::*;
use reference::{FADED, FILTERED};

const FADE: f64 = FADED as f64;
const FILTER: f64 = FILTERED as f64;

on_both_decks! {
    rule_01_a_press_waits_the_same_time_wherever_it_falls_in_a_block,
    rule_02_a_late_press_takes_effect_at_the_next_frame_made,
    rule_03_a_press_stamped_before_the_one_before_it_counts_as_the_same_moment,
    rule_03_what_was_heard_is_at_most_a_second_old,
    rule_03_that_second_is_counted_back_from_the_frame_where_a_late_press_takes_effect,
    rule_03_presses_on_the_same_frame_are_all_done_before_any_sound,
    rule_04_a_start_rises_during_the_2_ms_before_the_position_and_is_then_the_file,
    rule_04_a_start_between_different_rates_follows_the_formula,
    rule_04_a_kick_on_the_cue_point_keeps_its_attack,
    rule_05_a_stop_reads_on_for_10_ms_while_it_falls_to_exactly_0,
    rule_05_a_stop_during_the_rise_multiplies_both_volumes,
    rule_05_two_late_presses_that_arrive_together_make_no_sound,
    rule_06_a_start_never_cuts_a_fall,
    rule_06_a_dozen_sounds_can_overlap,
    rule_06_the_sum_is_not_limited,
    rule_07_no_start_or_stop_clicks,
    rule_08_silence_before_the_first_frame_and_nothing_cut_at_the_end,
    rule_09_paused_positions_and_cue_points_are_whole_frames,
    rule_10_pause_goes_back_to_what_was_heard,
    rule_10_a_pause_between_two_frames_takes_the_nearest,
    rule_10_a_pause_heard_before_the_starting_point_goes_back_to_it,
    rule_10_a_pause_is_never_past_the_last_frame,
    rule_11_the_position_is_the_starting_point_during_the_rise,
    rule_12_the_deck_pauses_by_itself_at_the_end,
    rule_13_play_starts_and_pauses,
    rule_13_play_does_nothing_at_the_end_or_without_a_track,
    rule_13_play_just_after_the_end_pauses_where_the_owner_heard_it,
    rule_13_the_end_was_heard_when_the_position_reached_it_also_after_a_hole,
    rule_13_a_start_past_an_end_that_is_not_known_yet_was_never_heard,
    rule_13_the_end_was_heard_when_the_position_reached_it_also_with_a_loop_on,
    rule_14_play_while_cue_is_held_changes_nothing_in_the_sound,
    rule_14_the_order_decides_even_on_the_same_frame,
    rule_15_cue_while_playing_goes_back_to_the_cue_point_and_stays_there,
    rule_16_cue_at_the_cue_point_plays_as_long_as_it_is_held,
    rule_16_a_hold_across_the_end_still_goes_back_on_release,
    rule_17_cue_elsewhere_moves_the_cue_point_without_a_sound,
    rule_18_quantize_takes_the_nearest_beat_within_half_a_beat,
    rule_18_switching_quantize_moves_nothing,
    rule_19_cue_at_the_end_goes_back_to_the_cue_point,
    rule_19_a_track_without_a_frame_stays_silent,
    rule_20_a_second_press_during_a_hold_is_ignored,
    rule_20_a_second_press_after_the_hold_is_a_new_press,
    rule_20_a_release_that_ends_no_hold_is_ignored,
    rule_21_a_new_track_is_there_at_once_while_the_old_one_falls,
    rule_21_a_held_cue_is_forgotten_and_quantize_stays,
    rule_22_presses_meant_for_the_old_track_are_ignored,
    rule_22_only_a_load_that_interrupts_something_counts,
    rule_22_a_release_is_never_ignored,
    rule_23_every_old_track_comes_back_once,
    rule_23_without_a_free_place_a_load_is_refused_unchanged,
    rule_24_the_sound_falls_before_the_decoded_part_ends_and_comes_back_in_time,
    rule_24_the_sound_comes_back_with_50_ms_ahead_and_not_with_less,
    rule_24_a_fall_that_has_begun_is_finished_first,
    rule_24_a_start_waits_for_the_decoder_at_the_starting_point,
    rule_24_the_whole_rest_of_a_track_is_enough_to_start,
    rule_24_pause_while_a_start_waits_goes_back_to_the_starting_point,
    rule_24_a_pause_in_a_hole_stops_the_count_and_keeps_the_position_heard,
    rule_24_a_stop_during_the_fall_multiplies_both_volumes,
    rule_24_a_track_that_turns_out_shorter_ends_where_it_really_ends,
    rule_24_it_also_holds_when_the_rates_differ,
    rule_25_the_position_moves_by_file_rate_over_card_rate,
    rule_25_notes_keep_their_pitch_and_stay_clean_at_every_pair_of_rates,
    rule_25_a_note_too_high_for_the_card_makes_no_false_note,
    rule_25_places_are_exact_two_hours_into_a_track,
    rule_26_a_playing_track_goes_on_with_a_new_start_at_the_new_rate,
    rule_26_the_same_rate_is_also_another_card,
    rule_26_a_held_cue_goes_on_and_its_release_still_works,
    rule_26_falls_are_dropped_and_a_paused_deck_stays_where_it_was,
    rule_26_waiting_presses_take_effect_first_in_order_and_without_sound,
    rule_26_what_was_heard_before_the_change_counts_as_heard_at_the_change,
}

/// The deck stands at `position`, which is also the cue point. The script ends 1000 frames after `position`.
fn cued_at(position: u64, load: Press) -> Script {
    paused_at(position, load).press(position + 900, Press::CueDown).press(position + 950, Press::CueUp)
}

fn rule_01_a_press_waits_the_same_time_wherever_it_falls_in_a_block(make: Make) {
    let track = places(20_000);
    for at in [6000, 6001, 6143, 6144, 6145, 6399] {
        for block in [1, 64, 256, 512] {
            let script = longer(paused_at(5000, load(R, &track)), 2000).press(at, Press::Play);
            let sound = run(&mut *make(R), &script, &Blocks::Same(block)).sound;
            silent(&sound, 5088 + F, at);
            assert!(sound[at as usize] != SILENCE, "nothing at {at} with blocks of {block}");
            plays_exactly(&sound, at + S, &track, 5000, 1000);
        }
    }
}

/// How long the fixed delay is, and when it changes, is the job of `deck-live`. This is the part that the deck does.
fn rule_02_a_late_press_takes_effect_at_the_next_frame_made(make: Make) {
    let track = places(20_000);
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &track));
    silent(&hand.render(1000), 0, 1000);
    hand.press(500, 500, Press::Play);
    let sound = hand.render(2000);
    silent(&sound, 0, S);
    plays_exactly(&sound, S, &track, 0, 2000 - S);
}

fn rule_03_a_press_stamped_before_the_one_before_it_counts_as_the_same_moment(make: Make) {
    let track = places(20_000);
    let script = Script::new(10_000)
        .press(0, load(R, &track))
        .press(0, Press::Play)
        .press(8000, Press::Play)
        .press(7500, Press::Play);
    let played = play(make, &script);
    // Paused at 8000, on track frame 7912, and started again from there on the same frame.
    plays_exactly(&played.sound, S, &track, 0, 8000 - S);
    plays_exactly(&played.sound, 8000 + F, &track, 7912 + F - S, 1000);
    stands(&played, 8001, State::Playing, 7912.0);
}

fn rule_03_what_was_heard_is_at_most_a_second_old(make: Make) {
    let script = Script::new(61_000).press(0, load(R, &places(70_000))).press(0, Press::Play).press_heard(
        60_000,
        1000,
        Press::Play,
    );
    // 60,000 - 44,100 = 15,900, where track frame 15,812 sounded.
    stands(&play(make, &script), 60_001, State::Paused, 15_812.0);
}

fn rule_03_that_second_is_counted_back_from_the_frame_where_a_late_press_takes_effect(make: Make) {
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &places(70_000)));
    hand.press(0, 0, Press::Play);
    hand.render(60_000);
    // Heard 40,000 before its stamp, and 50,000 before the frame where it takes effect. 60,000 - 44,100 = 15,900.
    hand.press(50_000, 10_000, Press::Play);
    hand.render(1);
    hand.stands(State::Paused, 15_812.0);
}

fn rule_03_presses_on_the_same_frame_are_all_done_before_any_sound(make: Make) {
    let track = places(20_000);
    let start = || longer(cued_at(5000, load(R, &track)), 2000);
    for presses in [vec![Press::Play, Press::Play], vec![Press::CueDown, Press::CueUp]] {
        let script = presses.into_iter().fold(start(), |script, press| script.press(6500, press));
        let played = play(make, &script);
        silent(&played.sound, 6000, 8000);
        stands(&played, 6501, State::Paused, 5000.0);
    }
    let script = (0..3).fold(start(), |script, _| script.press(6500, Press::Play));
    let played = play(make, &script);
    plays_exactly(&played.sound, 6500 + S, &track, 5000, 1000);
    stands(&played, 6501, State::Playing, 5000.0);
}

fn rule_04_a_start_rises_during_the_2_ms_before_the_position_and_is_then_the_file(make: Make) {
    let track = places(20_000);
    let script = longer(paused_at(5000, load(R, &track)), 9000).press(6000, Press::Play);
    let sound = play(make, &script).sound;
    silent(&sound, 5088 + F, 6000);
    for k in 0..S {
        close(sound[(6000 + k) as usize], times(track[(5000 - S + k) as usize], up(k, S)), FADE, 6000 + k);
    }
    // To the end of the recording, and bit for bit.
    plays_exactly(&sound, 6000 + S, &track, 5000, 9000 - S);
}

/// The note of [`note`] at any place, also between two frames.
fn note_at(place: f64) -> [f64; 2] {
    let turn = std::f64::consts::TAU * 441.0 * place / f64::from(R);
    [0.9 * turn.sin(), -0.9 * turn.cos()]
}

/// A note at 441 Hz, so 100 track frames long at 44,100 Hz.
fn note(frames: usize) -> Vec<Frame> {
    tracks::note(R, frames, 441.0, 0.9)
}

fn rule_04_a_start_between_different_rates_follows_the_formula(make: Make) {
    // On a card at 48,000 Hz, 2 ms is 96 output frames, and each one is 147/160 of a track frame.
    let script = Script::new(8000)
        .press(0, load(R, &note(20_000)))
        .press(0, Press::Play)
        .press(96 + 3200, Press::Play)
        .press(6000, Press::Play);
    let played = play_at(make, 48_000, &script);
    stands(&played, 6000, State::Paused, 2940.0);
    for k in 0..2000 {
        let place = 2940.0 - (96.0 - k as f64) * 147.0 / 160.0;
        let wanted = note_at(place).map(|side| side * up(k, 96));
        close(played.sound[(6000 + k) as usize], wanted, FILTER, 6000 + k);
    }
}

fn rule_04_a_kick_on_the_cue_point_keeps_its_attack(make: Make) {
    let track = tracks::kicks(R, 20_000, &[5000.0]);
    let script = longer(cued_at(5000, load(R, &track)), 9000).press(7000, Press::CueDown);
    let sound = play(make, &script).sound;
    silent(&sound, 7000, 7000 + S);
    plays_exactly(&sound, 7000 + S, &track, 5000, 7000);
}

fn rule_05_a_stop_reads_on_for_10_ms_while_it_falls_to_exactly_0(make: Make) {
    let track = places(20_000);
    let script =
        Script::new(12_000).press(0, load(R, &track)).press(0, Press::Play).press_heard(9000, 8000, Press::Play);
    let sound = play(make, &script).sound;
    plays_exactly(&sound, S, &track, 0, 9000 - S);
    for k in 0..F {
        close(sound[(9000 + k) as usize], times(track[(9000 - S + k) as usize], down(k, F)), FADE, 9000 + k);
    }
    silent(&sound, 9000 + F, 12_000);
}

fn rule_05_a_stop_during_the_rise_multiplies_both_volumes(make: Make) {
    let track = places(20_000);
    for stop in [1, 30, 87] {
        let script =
            longer(paused_at(5000, load(R, &track)), 2000).press(6000, Press::Play).press(6000 + stop, Press::Play);
        let played = play(make, &script);
        for k in 0..stop + F {
            let fall = if k < stop { 1.0 } else { down(k - stop, F) };
            let wanted = times(track[(5000 - S + k) as usize], up(k, S) * fall);
            close(played.sound[(6000 + k) as usize], wanted, FADE, 6000 + k);
        }
        silent(&played.sound, 6000 + stop + F, 8000);
        stands(&played, 7999, State::Paused, 5000.0);
    }
}

fn rule_05_two_late_presses_that_arrive_together_make_no_sound(make: Make) {
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &tracks::note(R, 20_000, 100.0, 0.9)));
    hand.press(0, 0, Press::Play);
    hand.press(5088, 5088, Press::Play);
    hand.render(8000);
    hand.press(7000, 7000, Press::Play);
    hand.press(7500, 7500, Press::Play);
    silent(&hand.render(1000), 0, 1000);
    hand.stands(State::Paused, 5000.0);
}

fn rule_06_a_start_never_cuts_a_fall(make: Make) {
    let track = places(20_000);
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6100, Press::Play)
        .press(9000, Press::CueDown)
        .press(9050, Press::CueUp)
        .press(9100, Press::CueDown);
    let sound = play(make, &script).sound;
    // At 9000 the track was at 5000 + 9000 - 6188 = 7812.
    plays_exactly(&sound, 6188, &track, 5000, 9000 - 6188);
    for k in 0..F {
        let old = times(track[(7812 + k) as usize], down(k, F));
        let new = if k < 100 { [0.0; 2] } else { times(track[(4912 + k - 100) as usize], up(k - 100, S)) };
        close(sound[(9000 + k) as usize], plus(old, new), 2.0 * FADE, 9000 + k);
    }
    plays_exactly(&sound, 9000 + F, &track, 4912 + F - 100, 1000);
}

fn rule_06_a_dozen_sounds_can_overlap(make: Make) {
    // Held for 20 frames every 30 frames, 14 times: each fall lasts until long after the last start.
    let track = tracks::note(R, 20_000, 100.0, 0.9);
    let starts: Vec<u64> = (0..14).map(|i| 7000 + 30 * i).collect();
    let mut script = longer(cued_at(5000, load(R, &track)), 5000);
    for at in &starts {
        script = script.press(*at, Press::CueDown).press(at + 20, Press::CueUp);
    }
    let sound = run(&mut *make(R), &script, &Blocks::Same(512)).sound;
    silent(&sound, 6000, 7000);
    for n in 7000..8000 {
        let mut wanted = [0.0; 2];
        for at in starts.iter().filter(|at| n >= **at) {
            let k = n - at;
            let fall = if k < 20 { 1.0 } else { down(k - 20, F) };
            wanted = plus(wanted, times(track[(4912 + k) as usize], up(k, S) * fall));
        }
        close(sound[n as usize], wanted, 4.0 * FADE, n);
    }
}

fn rule_06_the_sum_is_not_limited(make: Make) {
    let track = vec![[1.0, -1.0]; 20_000];
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6100, Press::Play)
        .press(9000, Press::CueDown)
        .press(9000, Press::CueDown);
    let sound = play(make, &script).sound;
    for k in 0..F {
        let volume = up(k, S) + down(k, F);
        close(sound[(9000 + k) as usize], [volume, -volume], 2.0 * FADE, 9000 + k);
    }
    assert!(sound[9000 + 88][0] > 1.9);
}

fn rule_07_no_start_or_stop_clicks(make: Make) {
    for rate in [44_100, 48_000, 96_000] {
        let ms = |ms: u64| ms * u64::from(rate) / 1000;
        let script = Script::new(ms(1000))
            .press(0, load(rate, &soft_low_notes(rate, 2 * rate as usize, 0)))
            .press(0, Press::Play)
            // Whole, then a stop in the middle of a rise, then a start in the middle of a fall.
            .press(ms(300), Press::Play)
            .press(ms(400), Press::Play)
            .press(ms(401), Press::Play)
            .press(ms(500), Press::Play)
            .press(ms(600), Press::CueDown)
            .press(ms(603), Press::CueDown);
        let click = measure::click(&play_at(make, rate, &script).sound, rate);
        assert!(click.db < -90.0, "{:.1} dB at output frame {}, at {rate} Hz", click.db, click.frame);
    }
}

fn rule_08_silence_before_the_first_frame_and_nothing_cut_at_the_end(make: Make) {
    let track = places(3000);
    let script = Script::new(5000).press(100, load(R, &track)).press(200, Press::Play);
    let sound = play(make, &script).sound;
    silent(&sound, 0, 200 + S);
    plays_exactly(&sound, 200 + S, &track, 0, 3000);
    silent(&sound, 200 + S + 3000, 5000);
}

fn rule_09_paused_positions_and_cue_points_are_whole_frames(make: Make) {
    let script = Script::new(13_000)
        .press(0, load(48_000, &tracks::note(48_000, 30_000, 100.0, 0.5)))
        .press(0, Press::Play)
        .press(10_088, Press::Play)
        .press(12_000, Press::CueDown)
        .press(12_100, Press::CueUp)
        .press(12_500, Press::CueDown);
    let played = play(make, &script);
    // 10,000 output frames are 10,884.35 track frames.
    stands(&played, 11_000, State::Paused, 10_884.0);
    stands(&played, 12_001, State::Paused, 10_884.0);
    cue_is(&played, 12_001, 10_884);
    // The deck stands at the cue point, so Cue plays.
    stands(&played, 12_501, State::Previewing, 10_884.0);
}

fn rule_10_pause_goes_back_to_what_was_heard(make: Make) {
    let track = places(20_000);
    let script = Script::new(14_000)
        .press(0, load(R, &track))
        .press(0, Press::Play)
        .press_heard(10_000, 9000, Press::Play)
        .press(12_000, Press::Play);
    let played = play(make, &script);
    stands(&played, 10_000, State::Playing, 9912.0);
    stands(&played, 10_001, State::Paused, 8912.0);
    // It starts again from the frame that was heard.
    plays_exactly(&played.sound, 12_000 + S, &track, 8912, 1000);
}

fn rule_10_a_pause_between_two_frames_takes_the_nearest(make: Make) {
    let track = tracks::note(48_000, 30_000, 100.0, 0.5);
    // Track frames 10,884.35, 10,885.44 and 10,886.53.
    for (heard, position) in [(10_088, 10_884.0), (10_089, 10_885.0), (10_090, 10_887.0)] {
        let script = Script::new(11_000).press(0, load(48_000, &track)).press(0, Press::Play).press_heard(
            10_500,
            heard,
            Press::Play,
        );
        stands(&play(make, &script), 10_501, State::Paused, position);
    }
}

fn rule_10_a_pause_heard_before_the_starting_point_goes_back_to_it(make: Make) {
    // Track frame 5000 is heard at 6088.
    for (heard, position) in [(5500, 5000.0), (6000, 5000.0), (6087, 5000.0), (6088, 5000.0), (6089, 5001.0)] {
        let script = longer(paused_at(5000, load(R, &places(20_000))), 1000).press(6000, Press::Play).press_heard(
            6500,
            heard,
            Press::Play,
        );
        stands(&play(make, &script), 6501, State::Paused, position);
    }
}

fn rule_10_a_pause_is_never_past_the_last_frame(make: Make) {
    let script = Script::new(4000)
        .press(0, load(R, &tracks::note(R, 3000, 100.0, 0.5)))
        .press(0, Press::Play)
        .press(3361, Press::Play);
    // At 48,000 Hz, output frame 3361 is track frame 3265 x 147/160 = 2999.72.
    stands(&play_at(make, 48_000, &script), 3362, State::Paused, 2999.0);
}

fn rule_11_the_position_is_the_starting_point_during_the_rise(make: Make) {
    let script = longer(paused_at(5000, load(R, &places(20_000))), 1000).press(6000, Press::Play);
    let played = play(make, &script);
    for n in 6001..=6088 {
        stands(&played, n, State::Playing, 5000.0);
    }
    stands(&played, 6089, State::Playing, 5001.0);
    stands(&played, 6500, State::Playing, 5412.0);
}

fn rule_12_the_deck_pauses_by_itself_at_the_end(make: Make) {
    let script = Script::new(5000).press(0, load(R, &places(3000))).press(0, Press::Play);
    let played = play(make, &script);
    stands(&played, 3087, State::Playing, 2999.0);
    stands(&played, 3088, State::Paused, 3000.0);
    stands(&played, 5000, State::Paused, 3000.0);
}

fn rule_13_play_starts_and_pauses(make: Make) {
    let track = places(20_000);
    let script = Script::new(9000)
        .press(0, load(R, &track))
        .press(1000, Press::Play)
        .press(4000, Press::Play)
        .press(6000, Press::Play);
    let played = play(make, &script);
    stands(&played, 1000, State::Paused, 0.0);
    stands(&played, 1001, State::Playing, 0.0);
    stands(&played, 4001, State::Paused, 2912.0);
    plays_exactly(&played.sound, 6000 + S, &track, 2912, 2000);
}

fn rule_13_play_does_nothing_at_the_end_or_without_a_track(make: Make) {
    let empty = play(make, &Script::new(1000).press(0, Press::Play).press(500, Press::Play));
    silent(&empty.sound, 0, 1000);
    stands(&empty, 1000, State::Empty, 0.0);

    let script = Script::new(6000)
        .press(0, load(R, &places(3000)))
        .press(0, Press::Play)
        // On the frame where it ends, and heard then too: the last frame has already sounded.
        .press(3088, Press::Play)
        .press(4000, Press::Play)
        .press_heard(5000, 3088, Press::Play);
    let played = play(make, &script);
    silent(&played.sound, 3088, 6000);
    for n in [3089, 4001, 5001, 6000] {
        stands(&played, n, State::Paused, 3000.0);
    }
}

fn rule_13_play_just_after_the_end_pauses_where_the_owner_heard_it(make: Make) {
    let track = places(3000);
    // The end is at 3088. It pauses there: starting from the end isn't possible.
    for (at, heard, position) in [(3500, 3000, 2912), (3500, 3087, 2999), (3088, 3087, 2999), (3500, 50, 0)] {
        let script = Script::new(6000)
            .press(0, load(R, &track))
            .press(0, Press::Play)
            .press_heard(at, heard, Press::Play)
            .press(4000, Press::Play);
        let played = play(make, &script);
        silent(&played.sound, 3088, 4000);
        stands(&played, at + 1, State::Paused, position as f64);
        plays_exactly(&played.sound, 4000 + S, &track, position, 3000 - position.max(1100));
    }
}

fn rule_13_the_end_was_heard_when_the_position_reached_it_also_after_a_hole(make: Make) {
    // The last of 16,385 frames isn't decoded in time, so the sound falls from 16,031 on (see `RUNS_OUT`). The position goes
    // on and reaches the end at 88 + 16,385 = 16,473. Large blocks look at the decoder only after that.
    let track = soft_low_notes(R, 16_385, 0);
    for size in [1, 512, 2206] {
        for ready in [15_954, 17_500] {
            for (heard, position) in [(16_100, 16_012.0), (16_472, 16_384.0), (16_473, 16_385.0), (17_000, 16_385.0)] {
                let (mut feed, shared) = Feed::new(R, track.clone(), &[(0, CHUNK), (ready, 16_385)], true);
                let script = Script::new(19_000)
                    .press(0, load_track(shared, Beats::default()))
                    .press(0, Press::Play)
                    .press_heard(18_141, heard, Press::Play);
                let played = run_with(&mut *make(R), &script, &Blocks::Same(size), &mut |n| feed.before(n));
                let last = played.blocks.last().map(|block| (block.status.state, block.status.position));
                assert_eq!(last, Some((State::Paused, position)), "blocks of {size}, ready at {ready}, heard {heard}");
            }
        }
    }
}

fn rule_13_a_start_past_an_end_that_is_not_known_yet_was_never_heard(make: Make) {
    // As above, but a pause in the hole at 17,000 stands at 16,912, and the next start waits there. Then the length becomes
    // known, and the position is the end. Nothing was heard since, so there is nothing to pause.
    let track = soft_low_notes(R, 16_385, 0);
    for size in [1, 512, 2206] {
        for heard in [16_990, 17_000, 18_000, 20_290] {
            let (mut feed, shared) = Feed::new(R, track.clone(), &[(0, CHUNK), (18_500, 16_385)], true);
            let script = Script::new(22_000)
                .press(0, load_track(shared, Beats::default()))
                .press(0, Press::Play)
                .press(17_000, Press::Play)
                .press(17_000, Press::Play)
                .press_heard(21_000, heard, Press::Play);
            let played = run_with(&mut *make(R), &script, &Blocks::Same(size), &mut |n| feed.before(n));
            let last = played.blocks.last().map(|block| (block.status.state, block.status.position));
            assert_eq!(last, Some((State::Paused, 16_385.0)), "blocks of {size}, heard {heard}");
        }
    }
}

fn rule_13_the_end_was_heard_when_the_position_reached_it_also_with_a_loop_on(make: Make) {
    // The loop goes from 0 to the beat at 17,600. The track has only 16,385 frames, but nobody knows that yet, so the position
    // goes on past them. It reaches the end at 88 + 16,385 = 16,473. At 17,000 the length becomes known and Exit ends the
    // loop, both at the same frame, so the deck pauses at the end.
    let track = soft_low_notes(R, 16_385, 0);
    for (heard, position) in [(16_472, 16_384.0), (16_473, 16_385.0), (16_900, 16_385.0)] {
        let script = Script::new(17_100)
            .press(0, Press::Quantize(true))
            .press(0, Press::LoopIn)
            .press(0, Press::Play)
            .press(10_000, Press::LoopOut)
            .press(17_000, Press::LoopExit)
            .press_heard(17_000, heard, Press::Play);
        let played = play_fed(make, &track, &[0.0, 17_600.0], &[(0, CHUNK), (17_000, 16_385)], true, script);
        let status = before(&played, 17_001);
        assert_eq!((status.state, status.position), (State::Paused, position), "heard {heard}");
    }
}

fn rule_14_play_while_cue_is_held_changes_nothing_in_the_sound(make: Make) {
    let track = places(20_000);
    let script = longer(cued_at(5000, load(R, &track)), 7000)
        .press(6000, Press::CueDown)
        .press(6500, Press::Play)
        .press(7000, Press::CueUp)
        .press_heard(10_000, 9900, Press::Play);
    let played = play(make, &script);
    stands(&played, 6500, State::Previewing, 5412.0);
    stands(&played, 6501, State::Playing, 5413.0);
    stands(&played, 7001, State::Playing, 5913.0);
    plays_exactly(&played.sound, 6000 + S, &track, 5000, 4000 - S);
    // From then on Play pauses, as after any Play.
    stands(&played, 10_001, State::Paused, 8812.0);
    silent(&played.sound, 10_000 + F, 13_000);
}

fn rule_14_the_order_decides_even_on_the_same_frame(make: Make) {
    let track = places(20_000);
    let start = || longer(cued_at(5000, load(R, &track)), 5000);

    // Cue then Play, and Play then release: it goes on.
    let together = start().press(6000, Press::CueDown).press(6000, Press::Play).press(7000, Press::CueUp);
    let last = start().press(6000, Press::CueDown).press(7000, Press::Play).press(7000, Press::CueUp);
    for script in [together, last] {
        let played = play(make, &script);
        plays_exactly(&played.sound, 6000 + S, &track, 5000, 4000);
        stands(&played, 7001, State::Playing, 5913.0);
    }

    // Release then Play: it goes back to the cue point and starts again there.
    let script = start().press(6000, Press::CueDown).press(7000, Press::CueUp).press(7000, Press::Play);
    let played = play(make, &script);
    stands(&played, 7001, State::Playing, 5000.0);
    for k in 0..F {
        let old = times(track[(5912 + k) as usize], down(k, F));
        let new = times(track[(4912 + k) as usize], up(k, S));
        close(played.sound[(7000 + k) as usize], plus(old, new), 2.0 * FADE, 7000 + k);
    }
    plays_exactly(&played.sound, 7000 + F, &track, 4912 + F, 1000);
}

fn rule_15_cue_while_playing_goes_back_to_the_cue_point_and_stays_there(make: Make) {
    let track = places(20_000);
    let script = longer(cued_at(5000, load(R, &track)), 7000)
        .press(6000, Press::Play)
        .press(9000, Press::CueDown)
        .press(11_000, Press::CueUp);
    let played = play(make, &script);
    plays_exactly(&played.sound, 6088, &track, 5000, 9000 - 6088);
    close(played.sound[9100], times(track[7912 + 100], down(100, F)), FADE, 9100);
    silent(&played.sound, 9000 + F, 13_000);
    for n in [9001, 10_999, 11_001, 13_000] {
        stands(&played, n, State::Paused, 5000.0);
        cue_is(&played, n, 5000);
    }
}

fn rule_16_cue_at_the_cue_point_plays_as_long_as_it_is_held(make: Make) {
    let track = places(20_000);
    let script =
        longer(cued_at(5000, load(R, &track)), 7000).press(6000, Press::CueDown).press_heard(9000, 8500, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 6001, State::Previewing, 5000.0);
    stands(&played, 9000, State::Previewing, 7912.0);
    plays_exactly(&played.sound, 6000 + S, &track, 5000, 3000 - S);
    silent(&played.sound, 9000 + F, 13_000);
    stands(&played, 9001, State::Paused, 5000.0);
}

fn rule_16_a_hold_across_the_end_still_goes_back_on_release(make: Make) {
    let track = places(5500);
    // Started at 6000, so the end is at 6000 + 88 + 500 = 6588.
    let script = longer(cued_at(5000, load(R, &track)), 4000)
        .press(6000, Press::CueDown)
        .press_heard(6600, 6500, Press::Play)
        .press(6700, Press::Play)
        .press(8000, Press::CueUp);
    let played = play(make, &script);
    plays_exactly(&played.sound, 6088, &track, 5000, 500);
    silent(&played.sound, 6588, 10_000);
    stands(&played, 6587, State::Previewing, 5499.0);
    for n in [6588, 6601, 6701, 8000] {
        stands(&played, n, State::Paused, 5500.0);
    }
    stands(&played, 8001, State::Paused, 5000.0);
}

fn rule_17_cue_elsewhere_moves_the_cue_point_without_a_sound(make: Make) {
    let script =
        longer(paused_at(5000, load(R, &places(20_000))), 2000).press(6000, Press::CueDown).press(7000, Press::CueUp);
    let played = play(make, &script);
    cue_is(&played, 6000, 0);
    cue_is(&played, 6001, 5000);
    silent(&played.sound, 6000, 8000);
    for n in [6001, 7001, 8000] {
        stands(&played, n, State::Paused, 5000.0);
    }
}

/// Pauses at `position`, presses Cue with quantize on, and returns the cue point. The position must follow it.
fn quantized(make: Make, frames: usize, beats: &[f64], position: u64) -> u64 {
    let track = load_with_beats(R, &vec![[0.1, 0.2]; frames], beats);
    let at = position + 1000;
    let script = longer(paused_at(position, track), 1000).press(at, Press::Quantize(true)).press(at, Press::CueDown);
    let played = play(make, &script);
    silent(&played.sound, at, at + 1000);
    let cue = before(&played, at + 1).cue;
    stands(&played, at + 1, State::Paused, cue as f64);
    cue
}

fn rule_18_quantize_takes_the_nearest_beat_within_half_a_beat(make: Make) {
    let beats = [1000.4, 2000.0, 4000.0];
    for (position, cue) in [
        (1400, 1000),
        (1500, 1000),
        (1501, 2000),
        (2999, 2000),
        (3001, 4000),
        // Exactly between two beats: the earlier one.
        (3000, 2000),
        // Before the first beat, half a beat is 499.8.
        (501, 1000),
        (500, 500),
        // After the last one it is 1000.
        (5000, 4000),
        (5001, 5001),
    ] {
        assert_eq!(quantized(make, 6000, &beats, position), cue, "from {position}");
    }
    // The beat at 4000 is past the end, so it doesn't count, and half the last beat is 499.8 again.
    assert_eq!(quantized(make, 3900, &beats, 2499), 2000);
    assert_eq!(quantized(make, 3900, &beats, 2500), 2500);
    assert_eq!(quantized(make, 3900, &beats, 3500), 3500);
    // Exactly on the end doesn't count either.
    assert_eq!(quantized(make, 4000, &beats, 3500), 3500);
    // Fewer than two beats, also when the others are past the end.
    assert_eq!(quantized(make, 6000, &[], 1400), 1400);
    assert_eq!(quantized(make, 6000, &[1500.0], 1400), 1400);
    assert_eq!(quantized(make, 6000, &[1500.0, 6000.0], 1400), 1400);
    // This beat rounds to 3000, which is past the last frame.
    assert_eq!(quantized(make, 3000, &[2000.0, 2999.7], 2900), 2999);
}

fn rule_18_switching_quantize_moves_nothing(make: Make) {
    let track = load_with_beats(R, &places(20_000), &[1000.0, 2000.0, 3000.0, 4000.0]);
    let script = longer(cued_at(2100, track), 2000)
        .press(3200, Press::Quantize(true))
        .press(3300, Press::Quantize(false))
        .press(3400, Press::Quantize(true));
    let played = play(make, &script);
    for (n, on) in [(3200, false), (3201, true), (3301, false), (3401, true)] {
        assert_eq!(before(&played, n).quantize, on, "before {n}");
        stands(&played, n, State::Paused, 2100.0);
        cue_is(&played, n, 2100);
    }
}

fn rule_19_cue_at_the_end_goes_back_to_the_cue_point(make: Make) {
    let track = places(5500);
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6000, Press::Play)
        .press(7000, Press::CueDown)
        .press(7500, Press::CueUp)
        .press(8000, Press::CueDown);
    let played = play(make, &script);
    stands(&played, 7000, State::Paused, 5500.0);
    silent(&played.sound, 6588, 8000);
    for n in [7001, 7501] {
        stands(&played, n, State::Paused, 5000.0);
        cue_is(&played, n, 5000);
    }
    plays_exactly(&played.sound, 8000 + S, &track, 5000, 500);
}

fn rule_19_a_track_without_a_frame_stays_silent(make: Make) {
    let script = Script::new(4000)
        .press(0, load(R, &[]))
        .press(500, Press::CueDown)
        .press(1000, Press::Play)
        .press(1500, Press::CueUp)
        .press(2000, Press::Play)
        .press(2500, Press::Quantize(true))
        .press(3000, Press::CueDown);
    let played = play(make, &script);
    silent(&played.sound, 0, 4000);
    for n in [1, 501, 1001, 1501, 2001, 3001, 4000] {
        stands(&played, n, State::Paused, 0.0);
        cue_is(&played, n, 0);
    }
}

fn rule_20_a_second_press_during_a_hold_is_ignored(make: Make) {
    let track = places(20_000);
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6000, Press::CueDown)
        .press(6050, Press::CueDown)
        .press(7000, Press::CueDown)
        .press(8000, Press::CueUp)
        .press(9000, Press::CueUp);
    let played = play(make, &script);
    plays_exactly(&played.sound, 6000 + S, &track, 5000, 2000 - S);
    stands(&played, 7001, State::Previewing, 5913.0);
    stands(&played, 8001, State::Paused, 5000.0);
    silent(&played.sound, 8000 + F, 11_000);
}

fn rule_20_a_second_press_after_the_hold_is_a_new_press(make: Make) {
    let track = places(20_000);
    // The release of the first one was lost. Play took the hold over, so the next Cue stops the track.
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6000, Press::CueDown)
        .press(6500, Press::Play)
        .press(8000, Press::CueDown);
    let played = play(make, &script);
    stands(&played, 8001, State::Paused, 5000.0);
    silent(&played.sound, 8000 + F, 11_000);

    // The track ended during the hold. The second press goes back to the cue point, and its release does nothing.
    let track = places(5500);
    let script = longer(cued_at(5000, load(R, &track)), 5000)
        .press(6000, Press::CueDown)
        .press(7000, Press::CueDown)
        .press(7100, Press::Play)
        .press(7300, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 7001, State::Paused, 5000.0);
    stands(&played, 7301, State::Playing, 5113.0);
    plays_exactly(&played.sound, 7100 + S, &track, 5000, 500);
}

fn rule_20_a_release_that_ends_no_hold_is_ignored(make: Make) {
    let track = places(20_000);
    let empty =
        play(make, &Script::new(500).press(0, Press::CueUp).press(100, Press::CueDown).press(200, Press::CueUp));
    stands(&empty, 500, State::Empty, 0.0);
    let script = longer(paused_at(5000, load(R, &track)), 5000)
        .press(5900, Press::CueUp)
        .press(6000, Press::Play)
        .press(7000, Press::CueUp)
        .press(7500, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 5901, State::Paused, 5000.0);
    plays_exactly(&played.sound, 6000 + S, &track, 5000, 4000);
    stands(&played, 7501, State::Playing, 6413.0);
}

fn rule_21_a_new_track_is_there_at_once_while_the_old_one_falls(make: Make) {
    let (old, new) = (tracks::places(0, 20_000), tracks::places(1_000_000, 20_000));
    let script = longer(cued_at(5000, load(R, &old)), 9000)
        .press(6000, Press::Play)
        .press(9000, load(R, &new))
        .press(9200, Press::Play);
    let played = play(make, &script);
    assert_eq!((before(&played, 9000).track, before(&played, 9001).track), (1, 2));
    stands(&played, 9001, State::Paused, 0.0);
    cue_is(&played, 9000, 5000);
    cue_is(&played, 9001, 0);
    for k in 0..F {
        let fall = times(old[(7912 + k) as usize], down(k, F));
        // The new one starts at 9200, so its first frame is at 9288, at full volume.
        let rise = if k < 288 { [0.0; 2] } else { times(new[(k - 288) as usize], 1.0) };
        close(played.sound[(9000 + k) as usize], plus(fall, rise), 2.0 * FADE, 9000 + k);
    }
    plays_exactly(&played.sound, 9000 + F, &new, F - 288, 5000);
}

fn rule_21_a_held_cue_is_forgotten_and_quantize_stays(make: Make) {
    let new = places(20_000);
    let script = longer(cued_at(5000, load(R, &new)), 5000)
        .press(5990, Press::Quantize(true))
        .press(6000, Press::CueDown)
        .press(7000, load(R, &new))
        .press(7500, Press::Play)
        .press(8000, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 7000, State::Previewing, 5912.0);
    stands(&played, 7001, State::Paused, 0.0);
    assert!(before(&played, 7001).quantize);
    // The release was for the old track.
    stands(&played, 8001, State::Playing, 413.0);
    plays_exactly(&played.sound, 7500 + S, &new, 0, 3000);
}

fn rule_22_presses_meant_for_the_old_track_are_ignored(make: Make) {
    let held = |press: Press| Script::new(6000).press(0, load(R, &places(20_000))).press(0, press);
    for old in [Press::Play, Press::CueDown] {
        for (press, state) in [(Press::Play, State::Playing), (Press::CueDown, State::Previewing)] {
            for (heard, wanted) in [(3000, State::Paused), (3999, State::Paused), (4000, state), (4500, state)] {
                let script =
                    held(old.clone()).press(4000, load(R, &places(20_000))).press_heard(4500, heard, press.clone());
                let played = play(make, &script);
                stands(&played, 4501, wanted, 0.0);
                if wanted == State::Paused {
                    silent(&played.sound, 4000 + F, 6000);
                }
            }
        }
    }
}

fn rule_22_only_a_load_that_interrupts_something_counts(make: Make) {
    let new = || load(R, &places(3000));
    // The second load comes while nothing plays. What was heard after the first one counts.
    for (heard, wanted) in [(3999, State::Paused), (4050, State::Playing)] {
        let script = Script::new(6000)
            .press(0, new())
            .press(1500, Press::Play)
            .press(4000, new())
            .press(4100, new())
            .press_heard(4500, heard, Press::Play);
        stands(&play(make, &script), 4501, wanted, 0.0);
    }
    // Nothing played when the new track came: paused at 2000, or ended at 3088.
    let paused = Script::new(6000).press(0, new()).press(0, Press::Play).press(2000, Press::Play);
    let ended = Script::new(6000).press(0, new()).press(0, Press::Play);
    for script in [paused, ended] {
        let script = script.press(4000, new()).press_heard(4500, 1900, Press::Play);
        stands(&play(make, &script), 4501, State::Playing, 0.0);
    }
}

fn rule_22_a_release_is_never_ignored(make: Make) {
    let script = Script::new(7000)
        .press(0, load(R, &places(20_000)))
        .press(0, Press::Play)
        .press(4000, load(R, &places(20_000)))
        .press(4500, Press::CueDown)
        .press_heard(5000, 3900, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 5000, State::Previewing, 412.0);
    stands(&played, 5001, State::Paused, 0.0);
    silent(&played.sound, 5000 + F, 7000);
}

fn rule_23_every_old_track_comes_back_once(make: Make) {
    let tracks: Vec<_> = (0..6).map(|i| Track::from_frames(R, &tracks::places(i * 100_000, 20_000))).collect();
    let mut script = Script::new(9000);
    // Paused, playing, held, and three in 20 frames.
    for (track, at) in tracks.iter().zip([0, 1000, 3000, 5000, 5010, 5020]) {
        script = script.press(at, load_track(track.clone(), Beats::default()));
    }
    script.presses.insert(2, Stamped { press: Press::Play, at: 1500, heard: 1500 });
    script.presses.insert(4, Stamped { press: Press::CueDown, at: 3500, heard: 3500 });
    // `run` stops with an error when the deck frees a track or keeps a way to reach it.
    let played = run(&mut *make(R), &script, &Blocks::Same(256));
    assert_eq!(played.returned.len(), 5);
    for track in &tracks[..5] {
        assert_eq!(played.returned.iter().filter(|back| back.track.same(track)).count(), 1);
    }
    assert_eq!(before_block(&played, 9000).track, 6);
}

/// The status after the last block.
fn before_block(played: &deck_bench::run::Recording, n: u64) -> deck_core::Status {
    let status = played.blocks[played.blocks.len() - 1].status;
    assert_eq!(status.frame, n);
    status
}

fn rule_23_without_a_free_place_a_load_is_refused_unchanged(make: Make) {
    let track = Track::from_frames(R, &places(1000));
    let mut hand = Hand::new(make);
    let mut taken = 0;
    let refused = loop {
        let frame = hand.deck.status().frame;
        match hand.deck.press(Stamped { press: load_track(track.another(), Beats::default()), at: frame, heard: frame })
        {
            Ok(()) => taken += 1,
            Err(back) => break back,
        }
        hand.render(64);
        // A load that is accepted always happens.
        assert_eq!(hand.deck.status().track, taken);
        assert!(taken < 100_000, "nobody takes the old tracks back, and the deck still accepts more");
    };
    let frame = hand.deck.status().frame;
    assert_eq!((refused.at, refused.heard), (frame, frame));
    assert!(matches!(&refused.press, Press::Load(back) if back.track.same(&track)));

    // The deck still works, and a place that is free again is enough.
    hand.press(frame, frame, Press::Play);
    plays_exactly(&hand.render(600), S, &places(1000), 0, 500);
    assert!(hand.deck.take_back().is_some());
    assert!(hand.deck.press(refused).is_ok());
    hand.render(1000);
    assert_eq!(hand.deck.status().track, taken + 1);
    let left = std::iter::from_fn(|| hand.deck.take_back()).count() as u64;
    assert_eq!(left + 1, taken, "each track but the last one comes back once");
}

/// Plays a track that is decoded while it plays: `steps` says from which output frame on how many frames are decoded.
/// The rates are the same, and there is one status for each output frame.
fn fed(make: Make, track: &[Frame], steps: &[(u64, usize)], ends: bool, script: Script) -> deck_bench::run::Recording {
    let (mut feed, shared) = Feed::new(R, track.to_vec(), steps, ends);
    let mut script = script;
    script.presses.insert(0, Stamped { press: load_track(shared, Beats::default()), at: 0, heard: 0 });
    run_with(&mut *make(R), &script, &Blocks::Same(1), &mut |frame| feed.before(frame))
}

/// With 16,384 frames decoded and a start at 0, track frame 16,384 would sound at 16,472. The fall begins 441 before.
const RUNS_OUT: u64 = 16_472 - 441;

#[track_caller]
fn falls_before_the_hole(sound: &[Frame], track: &[Frame]) {
    plays_exactly(sound, S, track, 0, RUNS_OUT - S);
    for k in 0..F {
        let n = RUNS_OUT + k;
        close(sound[n as usize], times(track[(n - S) as usize], down(k, F)), FADE, n);
    }
}

fn rule_24_the_sound_falls_before_the_decoded_part_ends_and_comes_back_in_time(make: Make) {
    let track = places(40_000);
    let steps = [(0, CHUNK), (20_000, 2 * CHUNK), (30_000, 40_000)];
    let played = fed(make, &track, &steps, true, Script::new(42_000).press(0, Press::Play));
    let sound = &played.sound;
    falls_before_the_hole(sound, &track);
    silent(sound, 16_472, 20_000);
    // It comes back at 20,000, and track frame `p` is still at output frame `p + 88`.
    for k in 0..S {
        close(sound[(20_000 + k) as usize], times(track[(20_000 - S + k) as usize], up(k, S)), FADE, 20_000 + k);
    }
    plays_exactly(sound, 20_088, &track, 20_000, 20_000);
    // The position never stopped, and it isn't the starting point again while the sound comes back.
    for n in [16_000, 17_000, 19_999, 20_001, 20_050, 20_088, 30_000] {
        stands(&played, n, State::Playing, (n - S) as f64);
    }
    assert_eq!(before(&played, 16_472).missing, 0);
    assert_eq!(before(&played, 16_473).missing, 1);
    assert_eq!(before(&played, 20_000).missing, 20_000 - 16_472);
    assert_eq!(before(&played, 42_000).missing, 20_000 - 16_472);
    stands(&played, 40_088, State::Paused, 40_000.0);
}

fn rule_24_the_sound_comes_back_with_50_ms_ahead_and_not_with_less(make: Make) {
    let track = places(3 * CHUNK);
    // 32,768 frames are decoded, and 50 ms are 2205 frames. Track frame 30,563 is at output frame 30,651.
    for (fed_at, comes_back) in [(30_651, true), (30_652, false)] {
        let steps = [(0, CHUNK), (fed_at, 2 * CHUNK)];
        let played = fed(make, &track, &steps, false, Script::new(34_000).press(0, Press::Play));
        if comes_back {
            // Track frame 32,768 would sound at 32,856.
            plays_exactly(&played.sound, fed_at + S, &track, fed_at, 32_856 - F - fed_at - S);
            silent(&played.sound, 32_856, 34_000);
        } else {
            silent(&played.sound, 16_472, 34_000);
            assert_eq!(before(&played, 34_000).missing, 34_000 - 16_472);
        }
    }
}

fn rule_24_a_fall_that_has_begun_is_finished_first(make: Make) {
    let track = places(2 * CHUNK);
    let steps = [(0, CHUNK), (RUNS_OUT + 1, 2 * CHUNK)];
    let played = fed(make, &track, &steps, true, Script::new(20_000).press(0, Press::Play));
    falls_before_the_hole(&played.sound, &track);
    for k in 0..S {
        close(played.sound[(16_472 + k) as usize], times(track[(16_384 + k) as usize], up(k, S)), FADE, 16_472 + k);
    }
    plays_exactly(&played.sound, 16_472 + S, &track, 16_472, 3000);
    assert_eq!(before(&played, 20_000).missing, 0);

    // One frame earlier it hasn't begun, and nothing is heard of it.
    let steps = [(0, CHUNK), (RUNS_OUT, 2 * CHUNK)];
    let played = fed(make, &track, &steps, true, Script::new(20_000).press(0, Press::Play));
    plays_exactly(&played.sound, S, &track, 0, 20_000 - S);
}

fn rule_24_a_start_waits_for_the_decoder_at_the_starting_point(make: Make) {
    let track = places(2 * CHUNK);
    let start = Script::new(9000).press(1000, Press::Play);
    let played = fed(make, &track, &[(5000, CHUNK)], false, start);
    silent(&played.sound, 0, 5000 + S);
    plays_exactly(&played.sound, 5000 + S, &track, 0, 3000);
    for n in [1001, 3000, 5000, 5001, 5088] {
        stands(&played, n, State::Playing, 0.0);
    }
    stands(&played, 5089, State::Playing, 1.0);
    assert_eq!(before(&played, 1000).missing, 0);
    assert_eq!(before(&played, 5000).missing, 4000);
    assert_eq!(before(&played, 9000).missing, 4000);

    // Held by Cue it is the same, and a release during the wait makes no sound.
    let held = Script::new(9000).press(1000, Press::CueDown).press(4000, Press::CueUp);
    let played = fed(make, &track, &[(5000, CHUNK)], false, held);
    stands(&played, 1001, State::Previewing, 0.0);
    stands(&played, 4001, State::Paused, 0.0);
    silent(&played.sound, 0, 9000);
    assert_eq!(before(&played, 9000).missing, 3000);
}

fn rule_24_the_whole_rest_of_a_track_is_enough_to_start(make: Make) {
    let track = places(100);
    let played = fed(make, &track, &[(0, 0), (3000, 100)], true, Script::new(5000).press(1000, Press::Play));
    silent(&played.sound, 0, 3000 + S);
    plays_exactly(&played.sound, 3000 + S, &track, 0, 100);
    stands(&played, 3188, State::Paused, 100.0);
    assert_eq!(before(&played, 5000).missing, 2000);
}

fn rule_24_pause_while_a_start_waits_goes_back_to_the_starting_point(make: Make) {
    let track = places(3 * CHUNK);
    // Paused at 20,000 in the hole. Nothing is decoded there when it starts again.
    let script = Script::new(30_000)
        .press(0, Press::Play)
        .press(20_088, Press::Play)
        .press(22_000, Press::Play)
        .press(24_000, Press::Play);
    let played = fed(make, &track, &[(0, CHUNK), (26_000, 3 * CHUNK)], true, script);
    stands(&played, 20_089, State::Paused, 20_000.0);
    stands(&played, 23_999, State::Playing, 20_000.0);
    stands(&played, 24_001, State::Paused, 20_000.0);
    silent(&played.sound, 16_472, 30_000);
}

fn rule_24_a_pause_in_a_hole_stops_the_count_and_keeps_the_position_heard(make: Make) {
    let track = places(3 * CHUNK);
    let script = Script::new(22_000).press(0, Press::Play).press_heard(18_000, 17_000, Press::Play);
    let played = fed(make, &track, &[(0, CHUNK)], false, script);
    stands(&played, 18_001, State::Paused, 16_912.0);
    assert_eq!(before(&played, 18_000).missing, 18_000 - 16_472);
    assert_eq!(before(&played, 22_000).missing, 18_000 - 16_472);
    silent(&played.sound, 16_472, 22_000);
}

fn rule_24_a_stop_during_the_fall_multiplies_both_volumes(make: Make) {
    let track = places(3 * CHUNK);
    let stop = RUNS_OUT + 200;
    let script = Script::new(18_000).press(0, Press::Play).press(stop, Press::Play);
    let played = fed(make, &track, &[(0, CHUNK)], false, script);
    for k in 0..F {
        let n = RUNS_OUT + k;
        let second = if n < stop { 1.0 } else { down(n - stop, F) };
        close(played.sound[n as usize], times(track[(n - S) as usize], down(k, F) * second), FADE, n);
    }
    silent(&played.sound, 16_472, 18_000);
    // Paused, so nothing is missing.
    assert_eq!(before(&played, 18_000).missing, 0);
}

fn rule_24_a_track_that_turns_out_shorter_ends_where_it_really_ends(make: Make) {
    let track = places(CHUNK);
    // Playing past the real end.
    let played = fed(make, &track, &[(0, CHUNK), (30_000, CHUNK)], true, Script::new(31_000).press(0, Press::Play));
    stands(&played, 30_000, State::Playing, 29_912.0);
    stands(&played, 30_001, State::Paused, 16_384.0);
    assert_eq!(before(&played, 31_000).missing, 30_000 - 16_472);

    // Paused past it, with the cue point there too, on it, or just before it.
    for (position, moved, cue) in [(20_000, 16_384, 0), (16_384, 16_384, 0), (16_383, 16_383, 16_383)] {
        let at = position + S;
        let script = Script::new(31_000).press(0, Press::Play).press(at, Press::Play).press(at + 1000, Press::CueDown);
        let played = fed(make, &track, &[(0, CHUNK), (30_000, CHUNK)], true, script);
        stands(&played, 30_000, State::Paused, position as f64);
        cue_is(&played, 30_000, position);
        stands(&played, 30_001, State::Paused, moved as f64);
        cue_is(&played, 30_001, cue);
    }
}

fn rule_24_it_also_holds_when_the_rates_differ(make: Make) {
    // A file at 48,000 Hz on a card at 44,100. A filter reads around each place, so the fall may begin a little earlier
    // than without one. How much isn't tested, only that it is less than 3 ms.
    let frames = soft_low_notes(48_000, 4 * CHUNK, 0);
    let (mut feed, track) = Feed::new(48_000, frames, &[(0, CHUNK), (20_000, 4 * CHUNK)], true);
    let script = Script::new(40_000).press(0, load_track(track, Beats::default())).press(0, Press::Play);
    let played = run_with(&mut *make(R), &script, &Blocks::Same(1), &mut |frame| feed.before(frame));
    // Track frame 16,384 would sound at 88 + 16,384 x 147/160 = 15,140.8.
    let begins = played.blocks.iter().find(|b| b.status.missing > 0).map(|b| b.from).unwrap();
    assert!((15_141 - 132..=15_141).contains(&begins), "the first missing frame is {begins}");
    silent(&played.sound, begins, 20_000);
    assert!(played.sound[begins as usize - 300] != SILENCE);
    assert!(played.sound[20_088] != SILENCE);
    for n in [15_000u64, 18_000, 20_050, 30_000] {
        let wanted = (n - S) as f64 * 160.0 / 147.0;
        assert!((before(&played, n).position - wanted).abs() < 1e-6, "before {n}");
    }
    let click = measure::click(&played.sound, R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, click.frame);
}

fn rule_25_the_position_moves_by_file_rate_over_card_rate(make: Make) {
    for (file, card) in [(48_000u32, 44_100u32), (44_100, 48_000), (96_000, 44_100), (44_100, 96_000)] {
        let track = soft_low_notes(file, file as usize / 2, 0);
        let script = Script::new(20_000).press(0, load(file, &track)).press(0, Press::Play);
        let played = play_at(make, card, &script);
        let rise = u64::from(card) / 500;
        for n in (rise..=20_000).step_by(97) {
            let wanted = (n - rise) as f64 * f64::from(file) / f64::from(card);
            let status = before(&played, n);
            assert!((status.position - wanted).abs() < 1e-6, "{file} on {card} Hz: {} at {n}", status.position);
        }
        // What sounds is what the position says.
        for n in rise + 1000..19_000 {
            let place = (n - rise) as f64 * f64::from(file) / f64::from(card);
            let around = low_note_at(&track, place);
            close(played.sound[n as usize], around, 2e-3, n);
        }
    }
}

/// A straight line between two frames. On notes below 200 Hz it is right to about a thousandth.
fn low_note_at(track: &[Frame], place: f64) -> [f64; 2] {
    let (i, part) = (place as usize, place.fract());
    plus(times(track[i], 1.0 - part), times(track[i + 1], part))
}

fn rule_25_notes_keep_their_pitch_and_stay_clean_at_every_pair_of_rates(make: Make) {
    for file in [44_100, 48_000, 96_000] {
        for card in [44_100, 48_000, 96_000] {
            for hz in [440.0, 10_000.0] {
                let track = tracks::note(file, file as usize, hz, 0.9);
                let script = Script::new(u64::from(card) * 7 / 10).press(0, load(file, &track)).press(0, Press::Play);
                let sound = run(&mut *make(card), &script, &Blocks::Same(256)).sound;
                let sound = &sound[card as usize / 10..];
                let pitch = measure::pitch(sound, card).unwrap();
                let noise = measure::noise(sound, card).unwrap();
                assert!((pitch / hz - 1.0).abs() < 1e-5, "{file} on {card} Hz: {pitch} Hz instead of {hz}");
                assert!(noise < -90.0, "{file} on {card} Hz: {noise:.1} dB of noise on {hz} Hz");
            }
        }
    }
}

fn rule_25_a_note_too_high_for_the_card_makes_no_false_note(make: Make) {
    // 30 kHz in a file at 96,000 Hz would come out at 14.1 kHz on a card at 44,100.
    let track = tracks::note(96_000, 48_000, 30_000.0, 0.9);
    let script = Script::new(15_000).press(0, load(96_000, &track)).press(0, Press::Play);
    let sound = run(&mut *make(R), &script, &Blocks::Same(256)).sound;
    let peak = sound[2000..].iter().flatten().fold(0.0_f32, |most, side| most.max(side.abs()));
    let db = 20.0 * f64::from(peak / 0.9).log10();
    assert!(db < -80.0, "a false note at {db:.1} dB");
}

fn rule_25_places_are_exact_two_hours_into_a_track(make: Make) {
    // Quantize goes to this beat from the start of the track, because the first beat lasts more than twice as long.
    const FAR: u64 = 357_900_000;
    // 100 turns in each piece, so the note goes on without a seam.
    let hz = f64::from(R) * 100.0 / CHUNK as f64;
    let track = Track::repeating(R, &tracks::note(R, CHUNK, hz, 0.9), 65_536);
    let beats = Beats::new([FAR as f64, 3.0 * FAR as f64 + 10_000.0]);
    let script = Script::new(50_000)
        .press(0, load_track(track, beats))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(500, Press::Play)
        .press(1000, Press::CueDown)
        .press(1500, Press::CueUp)
        .press(2000, Press::Play);
    let played = play_at(make, 48_000, &script);
    stands(&played, 1001, State::Paused, FAR as f64);
    for n in (2096..50_000).step_by(131) {
        let place = FAR as f64 + ((n - 2096) * 147) as f64 / 160.0;
        let got = before(&played, n).position;
        assert!((got - place).abs() < 1e-6, "{got} instead of {place}");
        let turn = std::f64::consts::TAU * (place % CHUNK as f64) * 100.0 / CHUNK as f64;
        close(played.sound[n as usize], [0.9 * turn.sin(), -0.9 * turn.cos()], FILTER, n);
    }
}

/// Drift over 3 hours, on the real deck only: the reference deck would need minutes.
/// `cargo test --release -p deck-bench -- --ignored rule_25`.
#[test]
#[ignore = "plays 3 hours of sound, which takes a while"]
fn rule_25_places_are_exact_after_playing_for_3_hours() {
    let hz = f64::from(R) * 100.0 / CHUNK as f64;
    let track = Track::repeating(R, &tracks::note(R, CHUNK, hz, 0.9), 40_000);
    let mut deck = engine(48_000);
    for press in [load_track(track, Beats::default()), Press::Play] {
        assert!(deck.press(Stamped { press, at: 0, heard: 0 }).is_ok());
    }
    let mut block = vec![SILENCE; 480];
    for i in 1..=3 * 3600 * 100_u64 {
        deck.render(&mut block);
        let place = |n: u64| ((n - 96) * 147) as f64 / 160.0;
        let status = deck.status();
        assert!((status.position - place(480 * i)).abs() < 1e-3, "{} at {}", status.position, status.frame);
        let turn = std::f64::consts::TAU * (place(480 * i - 1) % CHUNK as f64) * 100.0 / CHUNK as f64;
        close(block[479], [0.9 * turn.sin(), -0.9 * turn.cos()], FILTER, 480 * i - 1);
    }
}

fn rule_26_a_playing_track_goes_on_with_a_new_start_at_the_new_rate(make: Make) {
    let script = Script::new(15_000).press(0, load(R, &note(20_000))).press(0, Press::Play).rate(10_000, 48_000);
    let played = play(make, &script);
    // At the change the position is 9912. On the new card 2 ms is 96 output frames.
    for k in 0..4000 {
        let place = 9912.0 - (96.0 - k as f64) * 147.0 / 160.0;
        let wanted = note_at(place).map(|side| side * up(k, 96));
        close(played.sound[(10_000 + k) as usize], wanted, FILTER, 10_000 + k);
    }
    stands(&played, 10_000, State::Playing, 9912.0);
    stands(&played, 10_001, State::Playing, 9912.0);
    stands(&played, 10_096, State::Playing, 9912.0);
    let position = before(&played, 10_096 + 1600).position;
    assert!((position - (9912.0 + 1470.0)).abs() < 1e-6, "{position}");
}

fn rule_26_the_same_rate_is_also_another_card(make: Make) {
    let track = places(20_000);
    let script = Script::new(15_000).press(0, load(R, &track)).press(0, Press::Play).rate(10_000, R);
    let played = play(make, &script);
    for k in 0..S {
        close(played.sound[(10_000 + k) as usize], times(track[(9912 - S + k) as usize], up(k, S)), FADE, 10_000 + k);
    }
    plays_exactly(&played.sound, 10_088, &track, 9912, 4000);
    stands(&played, 10_050, State::Playing, 9912.0);
}

fn rule_26_a_held_cue_goes_on_and_its_release_still_works(make: Make) {
    let script = longer(cued_at(5000, load(R, &note(20_000))), 6000)
        .press(6000, Press::CueDown)
        .rate(8000, 48_000)
        .press(10_000, Press::CueUp);
    let played = play(make, &script);
    stands(&played, 8001, State::Previewing, 6912.0);
    stands(&played, 10_001, State::Paused, 5000.0);
    assert!(played.sound[10_300] != SILENCE);
    // 10 ms on the new card.
    silent(&played.sound, 10_480, 12_000);
}

fn rule_26_falls_are_dropped_and_a_paused_deck_stays_where_it_was(make: Make) {
    let script = Script::new(15_000)
        .press(0, load(R, &note(20_000)))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(9900, Press::Play)
        .rate(10_000, 48_000);
    let played = play(make, &script);
    assert!(played.sound[9999] != SILENCE);
    silent(&played.sound, 10_000, 15_000);
    for n in [10_001, 15_000] {
        stands(&played, n, State::Paused, 9812.0);
        let status = before(&played, n);
        assert_eq!((status.cue, status.quantize, status.track), (0, true, 1));
    }
}

fn rule_26_waiting_presses_take_effect_first_in_order_and_without_sound(make: Make) {
    // Playing. Pause, Cue and Play wait for later moments.
    let track = note(20_000);
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &track));
    hand.press(0, 0, Press::Play);
    hand.render(5000);
    hand.press(6000, 5900, Press::Play);
    hand.press(6100, 6000, Press::CueDown);
    hand.press(6200, 6100, Press::CueUp);
    hand.deck.set_rate(48_000);
    // Paused at 5000, where track frame 4912 sounded, with the cue point there.
    hand.stands(State::Paused, 4912.0);
    assert_eq!((hand.deck.status().cue, hand.deck.status().frame), (4912, 5000));
    silent(&hand.render(3000), 0, 3000);

    // A Play that waits starts at once, with the new rate.
    hand.press(9000, 9000, Press::Play);
    hand.deck.set_rate(R);
    hand.stands(State::Playing, 4912.0);
    let sound = hand.render(2000);
    for k in 0..S {
        close(sound[k as usize], times(track[(4912 - S + k) as usize], up(k, S)), FADE, k);
    }
    plays_exactly(&sound, S, &track, 4912, 1900);

    // Two that cancel each other out make no sound.
    hand.press(20_000, 20_000, Press::Play);
    hand.press(20_000, 20_000, Press::Play);
    hand.press(20_000, 20_000, Press::CueDown);
    hand.deck.set_rate(48_000);
    silent(&hand.render(3000), 0, 3000);
    hand.stands(State::Paused, 4912.0);
}

fn rule_26_what_was_heard_before_the_change_counts_as_heard_at_the_change(make: Make) {
    let script = Script::new(15_000)
        .press(0, load(R, &places(20_000)))
        .press(0, Press::Play)
        .rate(10_000, R)
        .press_heard(11_000, 9500, Press::Play);
    // At the change the starting point wasn't heard yet.
    stands(&play(make, &script), 11_001, State::Paused, 9912.0);

    // The same for a track that ended before the change (rule 13), and for one that was replaced before it (rule 22).
    let ended = Script::new(6000).press(0, load(R, &places(3000))).press(0, Press::Play);
    let script = ended.rate(3200, R).press_heard(3300, 3000, Press::Play);
    stands(&play(make, &script), 3301, State::Paused, 3000.0);
    let replaced = Script::new(6000).press(0, load(R, &places(20_000))).press(0, Press::Play);
    let script = replaced.press(4000, load(R, &places(3000))).rate(4100, R).press_heard(4200, 3900, Press::Play);
    stands(&play(make, &script), 4201, State::Playing, 0.0);
}
