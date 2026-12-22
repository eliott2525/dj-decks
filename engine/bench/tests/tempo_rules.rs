//! The tempo: rules 40 to 47 of "Exact rules" in `engine/SPEC.md`, each with numbers worked out by hand.
//!
//! The file and the card run at 44.1 kHz, unless a test says otherwise. There, 2 ms are 88 output frames and 10 ms are 441.
//! After Load and Play at 0, track frame `p` sounds at output frame `p + 88`.
//!
//! Readings, where the rules allow two:
//!
//! - When the deck stops at the very frame where a start is over, the move that waited was first, so the fall has it. Before
//!   that, the sound falls on the line it had (rule 43), and the move counts from the next start on (rule 42).
//! - Presses at the same output frame count in their order (rule 3). So a move just before Play is there from the start, and
//!   one just after it comes during the 2 ms of the start, and waits.
//! - With a move, Play and another move at the same output frame, the two moves are one, the last (rule 40). It counts from
//!   the place of the first. So a start has the last speed at once, and the fall of a pause follows the last move.
//! - `Status::tempo` is the slider, so it changes when the press takes effect, also while the move waits. `Status::speed`
//!   is what the track does. It is 0 while a start waits for the decoder, because the track stands still.
//! - A move and a pause at the same output frame count in their order. A move just before the pause belongs to the line of
//!   the fall, and one just after it doesn't.
//! - A press of the slider or of key lock is not meant for one track, so rule 22 never ignores it.

mod reference;

use deck_bench::measure;
use deck_bench::run::Script;
use deck_core::{CHUNK, Frame, Press, State, TEMPO_MAX};
use reference::tools::*;
use std::f64::consts::TAU;

on_both_decks! {
    rule_40_a_tempo_outside_the_limits_is_the_nearest_limit,
    rule_40_a_move_counts_at_its_own_time,
    rule_40_a_new_track_a_pause_and_another_card_leave_the_tempo,
    rule_40_a_move_is_never_ignored_because_of_a_new_track,
    rule_40_two_moves_around_play_at_the_same_frame_are_one,
    rule_40_two_moves_around_a_pause_at_the_same_frame_are_one,
    rule_41_the_speed_goes_in_a_straight_line_over_10_ms,
    rule_41_the_sound_is_on_that_line,
    rule_41_a_move_during_the_line_starts_from_the_speed_reached,
    rule_41_two_moves_at_the_same_frame_are_one,
    rule_41_other_rates_multiply_the_line,
    rule_42_a_paused_deck_starts_at_the_new_speed,
    rule_42_a_move_during_a_start_waits_and_the_last_one_counts,
    rule_42_a_move_and_play_at_the_same_frame_count_in_their_order,
    rule_42_after_a_stop_during_a_start_the_move_counts_for_the_next_one,
    rule_42_a_start_that_waits_for_the_decoder_takes_the_new_speed_at_once,
    rule_43_a_stop_keeps_its_line,
    rule_43_a_move_just_before_the_pause_still_counts,
    rule_43_the_fall_before_a_hole_keeps_its_line,
    rule_43_the_fall_before_a_hole_is_finished_when_a_move_brings_the_end_nearer,
    rule_44_back_at_0_the_position_keeps_its_fraction,
    rule_44_the_next_start_is_exactly_the_file_again,
    rule_45_a_pause_heard_before_the_last_moves,
    rule_45_a_loop_heard_before_the_last_moves,
    rule_45_play_heard_before_the_end_and_before_a_move,
    rule_45_cue_goes_to_the_cue_point_whatever_was_heard,
    rule_46_a_loop_jumps_on_time_at_any_speed,
    rule_46_half_a_short_loop_is_counted_at_normal_speed,
    rule_46_a_blend_lasts_its_whole_length_when_the_track_gets_slower,
    rule_32_an_exit_before_a_late_jump_goes_back_to_the_lap_that_was_heard,
    rule_46_a_move_that_brings_the_jump_nearer_makes_the_blend_shorter,
    rule_46_a_blend_lasts_its_whole_length_when_the_track_gets_faster,
    rule_46_the_shortest_loop_is_counted_in_the_track,
    rule_47_notes_that_the_card_cannot_play_are_silent,
    rule_47_high_notes_stay_when_the_track_is_slower,
    rule_47_two_filters_fade_into_each_other,
    rule_12_the_track_ends_when_its_place_does,
    rule_24_the_sound_is_gone_before_the_decoded_part_ends_and_comes_back_on_the_line,
    twenty_moves_in_one_block,
    a_thousand_moves_in_a_minute,
}

/// A note that can be calculated at any place, also between two frames. It turns once in 100 frames on the left and once
/// in 170 on the right.
fn note_at(place: f64) -> [f64; 2] {
    [0.5 * (TAU * place / 100.0).sin(), 0.5 * (TAU * place / 170.0).sin()]
}

fn note(frames: usize) -> Vec<Frame> {
    (0..frames).map(|i| note_at(i as f64).map(|side| side as f32)).collect()
}

fn times(frame: [f64; 2], volume: f64) -> [f64; 2] {
    frame.map(|side| side * volume)
}

/// Rule 41: how far the track moves in `k` output frames, when the speed goes from `a` to `b`.
fn moved(a: f64, b: f64, k: u64) -> f64 {
    let k = k as f64;
    if k <= 441.0 { a * k + (b - a) * k * k / 882.0 } else { (a + b) / 2.0 * 441.0 + b * (k - 441.0) }
}

/// Two good readers of these notes differ by less than -94 dB between two frames.
const NEAR: f64 = 2e-5;

#[track_caller]
fn sounds(sound: &[Frame], n: u64, place: f64) {
    close(sound[n as usize], note_at(place), NEAR, n);
}

/// The position and the speed just before output frame `n`.
#[track_caller]
fn moves(recording: &deck_bench::run::Recording, n: u64, place: f64, speed: f64) {
    let status = before(recording, n);
    let near = (status.position - place).abs() < 1e-6 && (status.speed - speed).abs() < 1e-9;
    assert!(near, "just before output frame {n}, at {place} with speed {speed}: {status:?}");
}

fn playing(frames: u64, track: usize) -> Script {
    Script::new(frames).press(0, load(R, &note(track))).press(0, Press::Play)
}

fn rule_40_a_tempo_outside_the_limits_is_the_nearest_limit(make: Make) {
    let moves = [
        (0.5, TEMPO_MAX),
        (f64::NAN, TEMPO_MAX),
        (-0.161, -TEMPO_MAX),
        (f64::NAN, -TEMPO_MAX),
        (f64::INFINITY, TEMPO_MAX),
        (f64::NEG_INFINITY, -TEMPO_MAX),
        (0.16, 0.16),
        (-0.0837, -0.0837),
    ];
    let mut script = Script::new(100);
    for (i, (to, _)) in (0..).zip(moves) {
        script = script.press(10 * i, Press::Tempo(to));
    }
    // Without a track too, and nothing moves.
    let recording = play(make, &script);
    for (i, (_, wanted)) in (0..).zip(moves) {
        let status = before(&recording, 10 * i + 5);
        assert_eq!((status.tempo, status.speed), (wanted, 0.0), "after move {i}");
    }
}

fn rule_40_a_move_counts_at_its_own_time(make: Make) {
    let recording = play(make, &playing(1200, 5000).press_heard(1000, 200, Press::Tempo(0.08)));
    assert_eq!(before(&recording, 1000).tempo, 0.0);
    assert_eq!(before(&recording, 1001).tempo, 0.08);
    // A press for the tempo is not one for what was heard: the track moves at the old speed until frame 1000.
    moves(&recording, 1000, 912.0, 1.0);
}

fn rule_40_a_new_track_a_pause_and_another_card_leave_the_tempo(make: Make) {
    let script = playing(6000, 9000)
        .press(1000, Press::Tempo(-0.1))
        .press(2000, Press::Play)
        .press(3000, Press::Play)
        .press(4500, load(R, &note(9000)))
        .press(5000, Press::Play)
        .rate(4000, 48_000);
    let recording = play(make, &script);
    for n in [1500, 2500, 3500, 4100, 4600, 5500] {
        assert_eq!(before(&recording, n).tempo, -0.1, "just before output frame {n}");
    }
    let speeds = [(2500, 0.0), (3500, 0.9), (4100, 0.9), (4600, 0.0), (5500, 0.9)];
    for (n, speed) in speeds {
        assert!((before(&recording, n).speed - speed).abs() < 1e-9, "{:?}", before(&recording, n));
    }
}

/// Play, Cue and the loop buttons that were heard on the old track are ignored (rule 22). The slider isn't: it would then
/// stand somewhere else than the tempo.
fn rule_40_a_move_is_never_ignored_because_of_a_new_track(make: Make) {
    let script = playing(3000, 5000).press(2000, load(R, &note(5000))).press_heard(2100, 1900, Press::Tempo(0.05));
    assert_eq!(before(&play(make, &script), 2101).tempo, 0.05);
}

fn rule_40_two_moves_around_play_at_the_same_frame_are_one(make: Make) {
    let script = longer(paused_at(2000, load(R, &note(6000))), 1500)
        .press(3000, Press::Tempo(0.16))
        .press(3000, Press::Play)
        .press(3000, Press::Tempo(-0.1));
    let recording = play(make, &script);
    moves(&recording, 3001, 2000.0, 0.9);
    for k in 0..1300 {
        sounds(&recording.sound, 3088 + k, 2000.0 + k as f64 * 0.9);
    }
}

fn rule_40_two_moves_around_a_pause_at_the_same_frame_are_one(make: Make) {
    for first in [0.16, 0.0] {
        let script = playing(3000, 6000)
            .press(2000, Press::Tempo(first))
            .press(2000, Press::Play)
            .press(2000, Press::Tempo(-0.1));
        let sound = play(make, &script).sound;
        for k in 0..441 {
            let wanted = times(note_at(1912.0 + moved(1.0, 0.9, k)), down(k, F));
            close(sound[2000 + k as usize], wanted, NEAR, 2000 + k);
        }
    }
}

fn rule_41_the_speed_goes_in_a_straight_line_over_10_ms(make: Make) {
    let recording = play(make, &playing(3000, 5000).press(1000, Press::Tempo(0.16)));
    moves(&recording, 1000, 912.0, 1.0);
    // A third of the way: 912 + 147 + 0.16 x 147^2 / 882.
    moves(&recording, 1147, 1062.92, 1.0 + 0.16 / 3.0);
    // At the end of the line, the track moved 441 frames at 1.08 on average.
    moves(&recording, 1441, 1388.28, 1.16);
    moves(&recording, 2000, 2036.72, 1.16);
}

fn rule_41_the_sound_is_on_that_line(make: Make) {
    for tempo in [0.16, -0.16, 0.013] {
        let sound = play(make, &playing(4000, 6000).press(1000, Press::Tempo(tempo))).sound;
        for k in 0..2900 {
            sounds(&sound, 1000 + k, 912.0 + moved(1.0, 1.0 + tempo, k));
        }
    }
}

fn rule_41_a_move_during_the_line_starts_from_the_speed_reached(make: Make) {
    let script = playing(3000, 5000).press(1000, Press::Tempo(0.16)).press(1147, Press::Tempo(-0.16));
    let recording = play(make, &script);
    let reached = 1.0 + 0.16 / 3.0;
    moves(&recording, 1147, 1062.92, reached);
    for k in [1, 100, 441, 1000] {
        let speed = reached + (0.84 - reached) * k.min(441) as f64 / 441.0;
        moves(&recording, 1147 + k, 1062.92 + moved(reached, 0.84, k), speed);
        sounds(&recording.sound, 1147 + k, 1062.92 + moved(reached, 0.84, k));
    }
}

fn rule_41_two_moves_at_the_same_frame_are_one(make: Make) {
    let script = playing(3000, 5000).press(1000, Press::Tempo(-0.16)).press(1000, Press::Tempo(0.1));
    let recording = play(make, &script);
    for k in [1, 300, 441, 1500] {
        moves(&recording, 1000 + k, 912.0 + moved(1.0, 1.1, k), 1.0 + 0.1 * k.min(441) as f64 / 441.0);
    }
}

fn rule_41_other_rates_multiply_the_line(make: Make) {
    // A file at 48 kHz on a card at 96 kHz: 2 ms are 192 output frames, 10 ms are 960, and a step is half a frame.
    let script =
        Script::new(6000).press(0, load(48_000, &note(5000))).press(0, Press::Play).press(2000, Press::Tempo(-0.08));
    let recording = play_at(make, 96_000, &script);
    moves(&recording, 2000, 904.0, 1.0);
    // 904 + (480 - 0.08 x 480^2 / 1920) / 2.
    moves(&recording, 2480, 904.0 + 235.2, 0.96);
    // 904 + (960 x 0.96 + 1040 x 0.92) / 2.
    moves(&recording, 4000, 904.0 + 939.2, 0.92);
    sounds(&recording.sound, 4000, 1843.2);
}

fn rule_42_a_paused_deck_starts_at_the_new_speed(make: Make) {
    let script = longer(paused_at(2000, load(R, &note(6000))), 2000)
        .press(2900, Press::Tempo(0.1))
        .press(2950, Press::Tempo(0.16))
        .press(3000, Press::Play);
    let recording = play(make, &script);
    assert_eq!((before(&recording, 2960).tempo, before(&recording, 2960).speed), (0.16, 0.0));
    for k in 0..88 {
        // Rule 4: the 2 ms before the starting point, each step multiplied by the speed.
        let place = 2000.0 - (88 - k) as f64 * 1.16;
        close(recording.sound[3000 + k as usize], times(note_at(place), up(k, S)), NEAR, 3000 + k);
        if k > 0 {
            moves(&recording, 3000 + k, 2000.0, 1.16);
        }
    }
    for k in 0..1900 {
        sounds(&recording.sound, 3088 + k, 2000.0 + k as f64 * 1.16);
    }
    moves(&recording, 4088, 3160.0, 1.16);
}

fn rule_42_a_move_during_a_start_waits_and_the_last_one_counts(make: Make) {
    let base = || longer(paused_at(2000, load(R, &note(6000))), 1500).press(3000, Press::Play);
    // Also in the first and the last frame of the start.
    for first in [3001, 3010, 3086] {
        let script = base().press(first, Press::Tempo(-0.16)).press(3087, Press::Tempo(0.1));
        let recording = play(make, &script);
        assert_eq!(before(&recording, first + 1).tempo, -0.16);
        moves(&recording, 3087, 2000.0, 1.0);
        moves(&recording, 3088, 2000.0, 1.0);
        for k in 0..1300 {
            sounds(&recording.sound, 3088 + k, 2000.0 + moved(1.0, 1.1, k));
        }
        moves(&recording, 4088, 2000.0 + moved(1.0, 1.1, 1000), 1.1);
    }
}

fn rule_42_a_move_and_play_at_the_same_frame_count_in_their_order(make: Make) {
    let base = || longer(paused_at(2000, load(R, &note(6000))), 1500);
    let before_play = play(make, &base().press(3000, Press::Tempo(0.1)).press(3000, Press::Play));
    let after_play = play(make, &base().press(3000, Press::Play).press(3000, Press::Tempo(0.1)));
    moves(&before_play, 3001, 2000.0, 1.1);
    moves(&after_play, 3001, 2000.0, 1.0);
    for k in 0..1300 {
        sounds(&before_play.sound, 3088 + k, 2000.0 + k as f64 * 1.1);
        sounds(&after_play.sound, 3088 + k, 2000.0 + moved(1.0, 1.1, k));
    }
}

fn rule_42_after_a_stop_during_a_start_the_move_counts_for_the_next_one(make: Make) {
    let base = || longer(paused_at(2000, load(R, &note(6000))), 1500).press(3000, Press::Play);
    let without = play(make, &base().press(3050, Press::Play)).sound;
    let script = base().press(3020, Press::Tempo(0.16)).press(3050, Press::Play).press(3800, Press::Play);
    let with = play(make, &script);
    // The sound that falls keeps its line.
    for n in 0..3800 {
        close(with.sound[n], without[n].map(f64::from), NEAR, n as u64);
    }
    for k in 0..600 {
        sounds(&with.sound, 3888 + k, 2000.0 + k as f64 * 1.16);
    }
}

fn rule_42_a_start_that_waits_for_the_decoder_takes_the_new_speed_at_once(make: Make) {
    let track = note(60_000);
    let script = Script::new(6000).press(100, Press::Play).press(2000, Press::Tempo(0.1));
    let recording = play_fed(make, &track, &[], &[(0, 0), (3000, CHUNK), (5900, 60_000)], true, script);
    let waits = before(&recording, 2500);
    assert_eq!((waits.state, waits.position, waits.tempo, waits.speed), (State::Playing, 0.0, 0.1, 0.0));
    // The start begins in the block at 3000.
    for k in [0, 1, 1000, 2000] {
        moves(&recording, 3088 + k, k as f64 * 1.1, 1.1);
    }
    sounds(&recording.sound, 5000, 1912.0 * 1.1);
}

fn rule_43_a_stop_keeps_its_line(make: Make) {
    for tempo in [0.0, 0.07] {
        let base = || {
            Script::new(3000)
                .press(0, load(R, &note(6000)))
                .press(0, Press::Tempo(tempo))
                .press(0, Press::Play)
                .press(2000, Press::Play)
        };
        let without = play(make, &base()).sound;
        for at in [2000, 2001, 2220, 2440] {
            let with = play(make, &base().press(at, Press::Tempo(-0.16))).sound;
            assert_eq!(measure::first_difference(&without, &with, 0.0), None, "with a move at {at}");
        }
    }
}

fn rule_43_a_move_just_before_the_pause_still_counts(make: Make) {
    let script = playing(3000, 6000).press(2000, Press::Tempo(0.16)).press(2000, Press::Play);
    let sound = play(make, &script).sound;
    for k in 0..441 {
        let wanted = times(note_at(1912.0 + moved(1.0, 1.16, k)), down(k, F));
        close(sound[2000 + k as usize], wanted, NEAR, 2000 + k);
    }
    silent(&sound, 2441, 3000);
}

fn rule_43_the_fall_before_a_hole_keeps_its_line(make: Make) {
    // At 0%, the fall before track frame 16,384 begins at output frame 16,384 + 88 - 441.
    let track = note(60_000);
    let fed = |script: Script| play_fed(make, &track, &[], &[(0, CHUNK), (20_000, 60_000)], true, script);
    let from = CHUNK as u64 + S - F;
    let without = fed(Script::new(24_000).press(0, Press::Play));
    let with = fed(Script::new(24_000).press(0, Press::Play).press(from + 100, Press::Tempo(-0.16)));
    for k in 0..441 {
        let n = (from + k) as usize;
        close(without.sound[n], times(note_at((from + k - S) as f64), down(k, F)), 1e-6, from + k);
        assert_eq!(with.sound[n], without.sound[n], "output frame {n}");
    }
    silent(&with.sound, from + F, 20_000);
    // The position went on with the move, and the sound comes back there.
    let place = |n: u64| (from + 100 - S) as f64 + moved(1.0, 0.84, n - from - 100);
    moves(&with, 19_000, place(19_000), 0.84);
    for n in 20_088..23_900 {
        sounds(&with.sound, n, place(n));
    }
}

fn rule_43_the_fall_before_a_hole_is_finished_when_a_move_brings_the_end_nearer(make: Make) {
    // The last frame of the track is missing until after the fall has begun. The faster position reaches the end about 30
    // output frames before the fall is over.
    let track = note(CHUNK + 1);
    let from = CHUNK as u64 + S - F;
    let script = Script::new(18_000).press(0, Press::Play).press(from + 1, Press::Tempo(0.16));
    let played = play_fed(make, &track, &[], &[(0, CHUNK), (from + 200, CHUNK + 1)], true, script);
    stands(&played, from + F - 10, State::Paused, (CHUNK + 1) as f64);
    for k in 0..F {
        let n = from + k;
        close(played.sound[n as usize], times(note_at((n - S) as f64), down(k, F)), 1e-6, n);
    }
    silent(&played.sound, from + F, 18_000);
}

/// +10% for 300 output frames, and then 0% again, both on their way.
fn there_and_back() -> (Script, f64) {
    let script = playing(6000, 9000).press(1000, Press::Tempo(0.1)).press(1300, Press::Tempo(0.0));
    // 912 + 300 + 0.1 x 300^2 / 882, and then 441 frames at 1 + 0.1 x 300 / 441 / 2 on average.
    (script, 1_678.204_081_632_653)
}

fn rule_44_back_at_0_the_position_keeps_its_fraction(make: Make) {
    let (script, place) = there_and_back();
    let recording = play(make, &script);
    moves(&recording, 1741, place, 1.0);
    moves(&recording, 5741, place + 4000.0, 1.0);
    for k in 0..4000 {
        sounds(&recording.sound, 1741 + k, place + k as f64);
    }
}

fn rule_44_the_next_start_is_exactly_the_file_again(make: Make) {
    let (script, place) = there_and_back();
    let recording = play(make, &script.press(3000, Press::Play).press(4000, Press::Play));
    // Paused at 1678.2 + 1259, to the nearest whole frame.
    stands(&recording, 3500, State::Paused, (place + 1259.0).round());
    plays_exactly(&recording.sound, 4088, &note(9000), 2937, 1900);
}

/// 0% until 2000, then +16% until 2300, and then -16%, both on their way.
fn two_moves(frames: u64) -> Script {
    playing(frames, 9000).press(2000, Press::Tempo(0.16)).press(2300, Press::Tempo(-0.16))
}

fn rule_45_a_pause_heard_before_the_last_moves(make: Make) {
    // At 2300: 1912 + 300 + 0.16 x 300^2 / 882 = 2228.33, at speed 1.1088.
    for (heard, place) in [(1500, 1412.0), (2000, 1912.0), (2100, 2014.0), (2300, 2228.0), (2400, 2336.0)] {
        let recording = play(make, &two_moves(3000).press_heard(2600, heard, Press::Play));
        stands(&recording, 2900, State::Paused, place);
    }
}

fn rule_45_a_loop_heard_before_the_last_moves(make: Make) {
    let script = two_moves(4000).press_heard(2350, 2100, Press::LoopIn).press(3000, Press::Tempo(0.0)).press_heard(
        3200,
        2900,
        Press::LoopOut,
    );
    let recording = play(make, &script);
    cue_is(&recording, 2351, 2014);
    // At 2900: 2228.33 + 441 frames at 0.97442 on average, and 159 frames at 0.84, is 2791.61.
    loop_is(&recording, 3201, 2014, 778.0);
}

fn rule_45_play_heard_before_the_end_and_before_a_move(make: Make) {
    // At +16% from 1000 on, the end of 5000 frames comes 441 + (5000 - 1388.28) / 1.16 frames later: at 4554.6.
    let script = playing(6000, 5000).press(1000, Press::Tempo(0.16)).press(4600, Press::Tempo(-0.16)).press_heard(
        4900,
        4000,
        Press::Play,
    );
    let recording = play(make, &script);
    stands(&recording, 4555, State::Paused, 5000.0);
    // 1388.28 + 2559 x 1.16 = 4356.72.
    stands(&recording, 5500, State::Paused, 4357.0);
}

fn rule_45_cue_goes_to_the_cue_point_whatever_was_heard(make: Make) {
    let script = longer(paused_at(1500, load(R, &note(9000))), 3000)
        .press(2600, Press::CueDown)
        .press(2650, Press::CueUp)
        .press(2700, Press::Play)
        .press(3500, Press::Tempo(0.16))
        .press_heard(3700, 3300, Press::CueDown);
    let recording = play(make, &script);
    stands(&recording, 3699, State::Playing, 1500.0 + 712.0 + moved(1.0, 1.16, 199));
    stands(&recording, 3701, State::Paused, 1500.0);
}

fn rule_46_a_loop_jumps_on_time_at_any_speed(make: Make) {
    // 10,000 track frames last 8620.7 output frames at +16%, and 11,904.8 at -16%.
    for (tempo, jump, ms, frames) in [(0.16, 8621, 10.0, F), (-0.16, 11_905, 10.0, F), (0.16, 8621, 40.0, 1764)] {
        let speed = 1.0 + tempo;
        let (script, zero) = loop_playing(3000, 13_000, load(R, &note(20_000)), 16_000);
        let mut script = script.press(13_500, Press::Tempo(tempo));
        script.presses.sort_by_key(|press| press.at);
        let recording = play_with_blends(make, &script, &[(0, ms)]);
        let line = |n: u64| 3000.0 + (n - zero) as f64 * speed;
        let jump = zero + jump;
        for n in zero..jump - frames {
            sounds(&recording.sound, n, line(n));
        }
        for (i, [old, new]) in (0..).zip(deck_core::blend(frames as usize)) {
            let n = jump - frames + i;
            let wanted =
                plus(times(note_at(line(n)), f64::from(old)), times(note_at(line(n) - 10_000.0), f64::from(new)));
            close(recording.sound[n as usize], wanted, NEAR, n);
        }
        for n in jump..jump + 3000 {
            sounds(&recording.sound, n, line(n) - 10_000.0);
        }
        moves(&recording, jump - 1, line(jump - 1), speed);
        moves(&recording, jump, line(jump) - 10_000.0, speed);
    }
}

fn rule_46_half_a_short_loop_is_counted_at_normal_speed(make: Make) {
    // 600 track frames last 517.2 output frames at +16%, and the blend lasts 300 of them.
    let (script, zero) = loop_playing(4000, 4600, load(R, &note(20_000)), 3000);
    let mut script = script.press(5100, Press::Tempo(0.16));
    script.presses.sort_by_key(|press| press.at);
    let sound = play(make, &script).sound;
    let line = |n: u64| 4000.0 + (n - zero) as f64 * 1.16;
    let jump = zero + 518;
    for n in zero..jump - 300 {
        sounds(&sound, n, line(n));
    }
    for (i, [old, new]) in (0..).zip(deck_core::blend(300)) {
        let n = jump - 300 + i;
        let old = times(note_at(line(n)), f64::from(old));
        close(sound[n as usize], plus(old, times(note_at(line(n) - 600.0), f64::from(new))), NEAR, n);
    }
    // The second jump comes 1034.5 output frames after the start.
    for n in jump..zero + 1035 - 300 {
        sounds(&sound, n, line(n) - 600.0);
    }
}

/// A loop of 10,000 frames at 0%, with a move 125 output frames after the start of its first blend. Gives the script and
/// that start.
fn move_in_blend(tempo: f64) -> (Script, u64) {
    let (script, zero) = loop_playing(3000, 13_000, load(R, &note(20_000)), 14_000);
    let blend = zero + 10_000 - F;
    (script.press(blend + 125, Press::Tempo(tempo)), blend)
}

/// The place of the old lap in that script, `i` output frames after the start of the blend.
fn old_lap(tempo: f64, i: u64) -> f64 {
    13_000.0 - 441.0 + i.min(125) as f64 + moved(1.0, 1.0 + tempo, i.saturating_sub(125))
}

/// Checks the sound of that blend, and what comes after it.
#[track_caller]
fn whole_blend(sound: &[Frame], blend: u64, tempo: f64) {
    let line = |i: u64| old_lap(tempo, i);
    for (i, [old, new]) in (0..).zip(deck_core::blend(441)) {
        let old = times(note_at(line(i)), f64::from(old));
        let wanted = plus(old, times(note_at(line(i) - 10_000.0), f64::from(new)));
        close(sound[(blend + i) as usize], wanted, NEAR, blend + i);
    }
    for i in 441..2700 {
        sounds(sound, blend + i, line(i) - 10_000.0);
    }
}

fn rule_46_a_blend_lasts_its_whole_length_when_the_track_gets_slower(make: Make) {
    let (script, blend) = move_in_blend(-0.16);
    let recording = play(make, &script);
    whole_blend(&recording.sound, blend, -0.16);
    // At the end of the blend the line is 125 + 316 - 0.16 x 316^2 / 882 = 422.89 frames further, 18.11 before the end of
    // the loop. That comes at 461.6, and only there the position goes over (rule 32).
    for i in [440, 441, 461] {
        moves(&recording, blend + i, old_lap(-0.16, i), 1.0 - 0.16 * (i - 125) as f64 / 441.0);
    }
    moves(&recording, blend + 462, old_lap(-0.16, 462) - 10_000.0, 1.0 - 0.16 * 337.0 / 441.0);
}

fn rule_32_an_exit_before_a_late_jump_goes_back_to_the_lap_that_was_heard(make: Make) {
    // Between the end of the blend and the jump, which comes 462 frames after the start of the blend.
    let (script, blend) = move_in_blend(-0.16);
    let line = |i: u64| old_lap(-0.16, i);
    let exit = play(make, &script.clone().press(blend + 455, Press::LoopExit)).sound;
    for (k, [new, old]) in (0..).zip(deck_core::blend(short() as usize)) {
        let i = 455 + k;
        let new = times(note_at(line(i) - 10_000.0), f64::from(new));
        close(exit[(blend + i) as usize], plus(new, times(note_at(line(i)), f64::from(old))), NEAR, blend + i);
    }
    for i in 455 + short()..2700 {
        sounds(&exit, blend + i, line(i));
    }
    // One frame later the lap that is heard is the new one.
    let exit = play(make, &script.press(blend + 463, Press::LoopExit)).sound;
    for i in 441..2700 {
        sounds(&exit, blend + i, line(i) - 10_000.0);
    }
}

fn rule_46_a_blend_lasts_its_whole_length_when_the_track_gets_faster(make: Make) {
    let (script, blend) = move_in_blend(0.16);
    let recording = play(make, &script);
    whole_blend(&recording.sound, blend, 0.16);
    // The end of the loop comes 125 + 299.7 frames after the start of the blend. From there on the position is the one of
    // the new lap (rule 32), and both laps still sound.
    moves(&recording, blend + 424, old_lap(0.16, 424), 1.0 + 0.16 * 299.0 / 441.0);
    moves(&recording, blend + 425, old_lap(0.16, 425) - 10_000.0, 1.0 + 0.16 * 300.0 / 441.0);
}

fn rule_46_a_move_that_brings_the_jump_nearer_makes_the_blend_shorter(make: Make) {
    // At -16%, 10,000 track frames last 11,904.8 output frames. The slider moves to +16% just before the blend would begin:
    // 442 output frames before the jump, the end of the loop is 371.05 track frames away.
    let (script, zero) = loop_playing(3000, 13_000, load(R, &note(20_000)), 16_000);
    let at = zero + 11_905 - 442;
    let mut script = script.press(13_500, Press::Tempo(-0.16)).press(at, Press::Tempo(0.16));
    script.presses.sort_by_key(|press| press.at);
    let recording = play(make, &script);
    let from = 3000.0 + (at - zero) as f64 * 0.84;
    let line = |i: u64| from + moved(0.84, 1.16, i);
    // The first output frame at the end of the loop or after it.
    let frames = (0..).find(|i| line(*i) >= 13_000.0).unwrap_or(0);
    assert!((350..441).contains(&frames), "{frames}");
    for (i, [old, new]) in (0..).zip(deck_core::blend(frames as usize)) {
        let old = times(note_at(line(i)), f64::from(old));
        let wanted = plus(old, times(note_at(line(i) - 10_000.0), f64::from(new)));
        close(recording.sound[(at + i) as usize], wanted, NEAR, at + i);
    }
    for i in frames..2000 {
        sounds(&recording.sound, at + i, line(i) - 10_000.0);
    }
}

fn rule_46_the_shortest_loop_is_counted_in_the_track(make: Make) {
    // Track frame 0 sounds at output frame 88. The start is 1000 output frames later, at 1160 or at 840.
    // At +16%, 380 output frames later is 1600.8: 441 track frames, which is 10 ms, in less than 9 ms.
    // At -16%, 524 output frames later is 1280.16: 440 track frames, in almost 12 ms.
    for (tempo, start, after, length) in
        [(0.16, 1160, 380, Some(441.0)), (-0.16, 840, 524, None), (-0.16, 840, 525, Some(441.0))]
    {
        let script = Script::new(3000)
            .press(0, load(R, &note(9000)))
            .press(0, Press::Tempo(tempo))
            .press(0, Press::Play)
            .press(1088, Press::LoopIn)
            .press(1088 + after, Press::LoopOut);
        let recording = play(make, &script);
        match length {
            Some(length) => loop_is(&recording, 1089 + after, start, length),
            None => no_loop(&recording, 1089 + after, Some(start)),
        }
    }
}

/// A note of `hz` in a file at 44.1 kHz, at half of full volume.
fn high_note(hz: f64) -> Vec<Frame> {
    (0..60_000).map(|i| [high_wave(hz, i); 2]).collect()
}

fn high_wave(hz: f64, i: u32) -> f32 {
    (0.5 * (TAU * hz * f64::from(i) / f64::from(R)).sin()) as f32
}

fn loudest(sound: &[Frame]) -> f32 {
    sound.iter().flatten().fold(0.0, |most, side| most.max(side.abs()))
}

fn rule_47_notes_that_the_card_cannot_play_are_silent(make: Make) {
    // At +16%, 21 kHz would be 24.4 kHz. Without a filter it comes out as 19.7 kHz.
    let script = |tempo| {
        Script::new(40_000)
            .press(0, load(R, &high_note(21_000.0)))
            .press(0, Press::Play)
            .press(2000, Press::Tempo(tempo))
    };
    let sound = play(make, &script(0.16)).sound;
    assert!(loudest(&sound[1000..2000]) > 0.49);
    assert!(loudest(&sound[3000..39_000]) < 0.5e-3, "{}", loudest(&sound[3000..39_000]));
}

fn rule_47_high_notes_stay_when_the_track_is_slower(make: Make) {
    let script =
        Script::new(40_000).press(0, load(R, &high_note(18_000.0))).press(0, Press::Tempo(-0.16)).press(0, Press::Play);
    let sound = play(make, &script).sound;
    let sound = &sound[1000..39_000];
    let pitch = measure::pitch(sound, R).unwrap_or_default();
    assert!((pitch - 18_000.0 * 0.84).abs() < 0.1 && loudest(sound) > 0.49, "{pitch} Hz, {}", loudest(sound));
    assert!(measure::noise(sound, R).is_some_and(|db| db < -80.0), "{:?}", measure::noise(sound, R));
}

fn rule_47_two_filters_fade_into_each_other(make: Make) {
    // The slider goes slowly from end to end. A note close to the highest ones keeps its volume, and nobody hears where one
    // filter takes over from another.
    let mut script = Script::new(200_000)
        .press(0, load(R, &(0..240_000).map(|i| [high_wave(16_000.0, i); 2]).collect::<Vec<_>>()))
        .press(0, Press::Tempo(-0.16))
        .press(0, Press::Play);
    for i in 0..=320 {
        script = script.press(5000 + 600 * i, Press::Tempo(i as f64 / 1000.0 - 0.16));
    }
    let sound = play(make, &script).sound;
    for (i, part) in sound[2000..199_000].as_chunks::<500>().0.iter().enumerate() {
        let power = part.iter().map(|frame| f64::from(frame[0]).powi(2)).sum::<f64>() / 500.0;
        let db = 10.0 * (power / 0.125).log10();
        assert!(db.abs() < 0.1, "{db:.3} dB at {}", 2000 + 500 * i);
    }
}

fn rule_12_the_track_ends_when_its_place_does(make: Make) {
    // 10,000 frames at +16% last 8620.7 output frames.
    let script =
        Script::new(10_000).press(0, load(R, &note(10_000))).press(0, Press::Tempo(0.16)).press(0, Press::Play);
    let recording = play(make, &script);
    moves(&recording, 8708, 9999.2, 1.16);
    stands(&recording, 8709, State::Paused, 10_000.0);
    assert_eq!(before(&recording, 8709).speed, 0.0);
    silent(&recording.sound, 8709, 10_000);
    sounds(&recording.sound, 8500, 8412.0 * 1.16);
}

fn rule_24_the_sound_is_gone_before_the_decoded_part_ends_and_comes_back_on_the_line(make: Make) {
    for tempo in [0.16, -0.16] {
        let track = soft_low_notes(R, 60_000, 0);
        let speed = 1.0 + tempo;
        let script = Script::new(32_000).press(0, Press::Tempo(tempo)).press(0, Press::Play);
        let steps = [(0, CHUNK), (24_000, 60_000)];
        let recording = play_fed(make, &track, &[], &steps, true, script);
        let sound = &recording.sound;
        let last = (0..24_000).rev().find(|n| sound[*n] != [0.0; 2]).unwrap_or(0);
        let place = (last as f64 - 88.0) * speed;
        // It needs some numbers after each place, but not more than 10 ms of them.
        assert!(place < CHUNK as f64 && place > CHUNK as f64 - 900.0, "at {tempo} it still sounds at {place}");
        assert!(before(&recording, 24_000).missing > 0);
        moves(&recording, 23_000, 22_912.0 * speed, speed);
        moves(&recording, 31_000, 30_912.0 * speed, speed);
        // The whole track is there now, so nothing else can differ.
        let whole = Script::new(32_000).press(0, load(R, &track)).press(0, Press::Tempo(tempo)).press(0, Press::Play);
        let whole = play(make, &whole).sound;
        for n in 24_088..32_000 {
            close(sound[n], whole[n].map(f64::from), 1e-6, n as u64);
        }
        let click = measure::click(sound, R);
        assert!(click.db < -80.0, "{click:?}");
    }
}

fn twenty_moves_in_one_block(make: Make) {
    let mut script = playing(6000, 9000);
    let (mut place, mut speed, mut last) = (912.0, 1.0, 1000);
    for i in 0..20 {
        // From end to end, 9 output frames apart.
        let to = if i % 2 == 0 { 0.16 } else { -0.16 };
        script = script.press(1000 + 9 * i, Press::Tempo(to));
        if i > 0 {
            let old = if i % 2 == 0 { 0.84 } else { 1.16 };
            place += moved(speed, old, 9);
            speed += (old - speed) * 9.0 / 441.0;
        }
        last = 1000 + 9 * i;
    }
    let mut deck = make(R);
    let recording = deck_bench::run::run(&mut *deck, &script, &deck_bench::run::Blocks::Same(512));
    let end = place + moved(speed, 0.84, 6000 - last);
    let status = deck.status();
    assert!((status.position - end).abs() < 1e-6 && status.speed == 0.84, "{status:?}, and not at {end}");
    for k in 0..1000 {
        sounds(&recording.sound, last + k, place + moved(speed, 0.84, k));
    }
}

fn a_thousand_moves_in_a_minute(make: Make) {
    // At 8 kHz, a minute has 480,000 frames, and a line of 10 ms has 80.
    let rate = 8000;
    let mut script = Script::new(480_000).press(0, load(rate, &note(600_000))).press(0, Press::Play);
    // Any numbers, always the same: 1009 has no common factor with 321.
    for i in 0..1000_u64 {
        script = script.press(500 + 479 * i, Press::Tempo((i * 1009 % 321) as f64 / 1000.0 - 0.16));
    }
    let recording = deck_bench::run::run(&mut *make(rate), &script, &deck_bench::run::Blocks::Same(480));
    // The slow way: a sum with one step for each output frame. Inside a step the speed is the one of its middle.
    let (mut place, mut from, mut to, mut since) = (0.0_f64, 1.0, 1.0, 0_u64);
    let mut next = script.presses.iter().skip(2).peekable();
    let speed = |from: f64, to: f64, k: f64| from + (to - from) * (k / 80.0).min(1.0);
    for n in 16..480_000_u64 {
        while let Some(press) = next.next_if(|press| press.at == n) {
            let Press::Tempo(tempo) = press.press else { continue };
            (from, to, since) = (speed(from, to, (n - since) as f64), 1.0 + tempo, n);
        }
        if n % 480 == 0 {
            let status = recording.blocks[n as usize / 480 - 1].status;
            assert!((status.position - place).abs() < 1e-3, "at {n} the sum is {place}: {status:?}");
        }
        place += speed(from, to, (n - since) as f64 + 0.5);
    }
}
