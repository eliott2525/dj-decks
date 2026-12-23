//! The two nudge keys and the edge of the wheel: rules 83 to 86 of `engine/SPEC.md`, with values worked out by hand. Each
//! test runs on the reference deck of `jump_reference` and on the real one.
//!
//! The card and the file run at 48 kHz. Play at output frame 0 makes track frame `p` sound at output frame `p + 96`. The
//! wheel reports every 1 ms, so its `gap` is 72 output frames and its `smooth` 288.
//!
//! # Where the rules can be read in two ways
//!
//! - Rule 85, a turn while the deck is paused, just before Play: is the smoothed end of it, which falls after the start,
//!   lost too? No test here depends on it.
//! - Rule 43, a sound that falls during a turn of the edge: it keeps the speed of that moment (rule 85).

mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_core::{Press, State, Wheel};
use jump_reference::tools::*;

on_both_jump_decks! {
    a_key_changes_the_speed_in_a_straight_line,
    the_key_comes_up_and_the_way_stays,
    keys_and_tempo_add_up,
    a_key_has_the_limits_of_the_tempo,
    a_key_stays_over_a_pause_and_a_new_track,
    a_key_during_a_start_waits,
    two_moves_at_one_frame_are_one,
    a_press_counts_what_was_heard_during_a_nudge,
    a_turn_is_a_distance_fast_or_slow,
    a_turn_backwards,
    more_than_half_the_speed_is_lost,
    lost_and_repeated_reports_do_no_harm,
    a_turn_on_a_paused_deck_is_lost,
    a_nudge_does_not_change_the_loop,
    a_jump_keeps_the_fraction_of_a_nudge,
    blocks_change_nothing,
}

const NOTES: usize = 200_000;

fn notes() -> Press {
    load(R, &soft_low_notes(R, NOTES, 0), &steady(BEAT as f64, NOTES))
}

fn playing(frames: u64) -> Script {
    Script::new(frames).on_wheel(Wheel::JOG).press(0, notes()).press(0, Press::Play)
}

/// A steady turn from `from` to `to` seconds of music, which begins at output frame `at` and lasts `frames`.
fn turn(mut script: Script, at: u64, frames: u64, from: f64, to: f64) -> Script {
    for k in (0..=frames).step_by(48) {
        script = script.nudge(at + k, from + (to - from) * k as f64 / frames as f64);
    }
    script
}

fn a_key_changes_the_speed_in_a_straight_line(make: Make) {
    let recording = play(make, &playing(20_000).press(1096, Press::Bend(0.02)));
    place_is(&recording, 1096, 1000.0);
    // After k frames: k + 0.02 k² / 960.
    place_is(&recording, 1336, 1241.2);
    place_is(&recording, 1576, 1484.8);
    place_is(&recording, 11_576, 11_684.8);
    let status = before(&recording, 11_576);
    assert!((status.speed - 1.02).abs() < 1e-9, "the speed is {}", status.speed);
    assert_eq!(status.tempo, 0.0, "a nudge shows in the tempo");
}

fn the_key_comes_up_and_the_way_stays(make: Make) {
    let script = playing(20_000).press(1096, Press::Bend(-0.04)).press(11_096, Press::Bend(0.0));
    let recording = play(make, &script);
    // The line down and the line back are 480 frames each, and together they lose as much as one of 480 at full strength.
    place_is(&recording, 16_096, 16_000.0 - 400.0);
    assert_eq!(before(&recording, 16_096).speed, 1.0);
}

fn keys_and_tempo_add_up(make: Make) {
    let script = playing(20_000).press(1096, Press::Tempo(0.05)).press(1096, Press::Bend(0.02));
    let recording = play(make, &script.press(11_576, Press::Tempo(-0.02)));
    place_is(&recording, 11_576, 1000.0 + 480.0 + 0.07 * 240.0 + 10_000.0 * 1.07);
    let status = before(&recording, 12_100);
    assert!((status.speed - 1.0).abs() < 1e-9, "the speed is {}", status.speed);
    assert_eq!(status.tempo, -0.02);
}

fn a_key_has_the_limits_of_the_tempo(make: Make) {
    for (bend, speed) in [(5.0, 1.32), (0.16, 1.32), (-0.05, 1.11), (-9.0, 1.0), (f64::NAN, 1.16)] {
        let script = playing(4000).press(0, Press::Tempo(0.16)).press(1096, Press::Bend(bend));
        let got = before(&play(make, &script), 3000).speed;
        assert!((got - speed).abs() < 1e-9, "with {bend}, the speed is {got} and not {speed}");
    }
}

fn a_key_stays_over_a_pause_and_a_new_track(make: Make) {
    let script = playing(20_000)
        .press(1096, Press::Bend(0.1))
        .press(4000, Press::Play)
        .press(6000, Press::Play)
        .press(9000, notes())
        .press(10_000, Press::Play);
    let recording = play(make, &script);
    assert_eq!(before(&recording, 5000).speed, 0.0);
    // The new start is at the new speed at once (rule 42).
    let from = before(&recording, 5000).position;
    place_is(&recording, 7096, from + 1100.0);
    place_is(&recording, 11_096, 1100.0);
}

fn a_key_during_a_start_waits(make: Make) {
    let recording = play(make, &playing(4000).press(40, Press::Bend(0.1)));
    assert_eq!(before(&recording, 90).speed, 1.0);
    place_is(&recording, 96, 0.0);
    place_is(&recording, 576, 480.0 + 24.0);
}

/// Rule 40, also with a pause or a start between the two.
fn two_moves_at_one_frame_are_one(make: Make) {
    let paused = playing(12_000).press(5096, Press::Play);
    let moved = playing(12_000).press(5096, Press::Bend(0.1)).press(5096, Press::Play).press(5096, Press::Bend(0.0));
    let (paused, moved) = (play(make, &paused), play(make, &moved));
    for (n, (a, b)) in paused.sound.iter().zip(&moved.sound).enumerate() {
        assert!((0..2).all(|side| (a[side] - b[side]).abs() < 1e-6), "output frame {n} is {b:?}, and should be {a:?}");
    }
    let script = playing(12_000).press(5096, Press::Play).press(7000, Press::Bend(0.1));
    let script = script.press(8000, Press::Bend(0.05)).press(8000, Press::Play).press(8000, Press::Bend(-0.05));
    let recording = play(make, &script);
    // It starts at the last speed at once.
    place_is(&recording, 9096, 5950.0);
}

fn a_press_counts_what_was_heard_during_a_nudge(make: Make) {
    let script = playing(8000).press(1096, Press::Bend(0.02)).press_heard(5096, 3096, Press::Play);
    // 1,000, then 484.8 during the line, then 1,520 frames at 1.02: 3,035.2.
    stands(&play(make, &script), 5097, State::Paused, 3035.0);
}

fn a_turn_is_a_distance_fast_or_slow(make: Make) {
    // 10 ms of music are 480 frames.
    for frames in [1440, 2400, 9600, 48_000] {
        let recording = play(make, &turn(playing(60_000), 2000, frames, 0.0, 0.01));
        place_is(&recording, 2000, 1904.0);
        place_is(&recording, 2000 + frames + 400, 1904.0 + frames as f64 + 400.0 + 480.0);
        place_is(&recording, 59_000, 58_904.0 + 480.0);
    }
}

fn a_turn_backwards(make: Make) {
    let recording = play(make, &turn(turn(playing(20_000), 2000, 4800, 0.0, -0.02), 9000, 4800, -0.02, -0.005));
    place_is(&recording, 8000, 7904.0 - 960.0);
    place_is(&recording, 16_000, 15_904.0 - 240.0);
    // In the middle of the first turn: 960 frames in 4,800 are 0.2.
    let speed = before(&recording, 4400).speed;
    assert!((speed - 0.8).abs() < 1e-3, "the speed is {speed}");
}

/// 480 frames of music in 480 output frames is the normal speed once more. The averaged speed goes up along `core::soft`
/// over 288 frames, stays for 192, and goes down over 288. Below one half lies 0.078125 + 0.25 of each side.
fn more_than_half_the_speed_is_lost(make: Make) {
    let recording = play(make, &turn(playing(10_000), 2000, 480, 0.0, 0.01));
    let got = before(&recording, 9000).position - 8904.0;
    assert!((got - 285.0).abs() < 0.01, "the track moved by {got}");
    let fastest = recording.blocks.iter().map(|block| block.status.speed).fold(0.0, f64::max);
    assert!((fastest - 1.5).abs() < 1e-9, "the speed goes up to {fastest}");
}

fn lost_and_repeated_reports_do_no_harm(make: Make) {
    let mut whole = turn(playing(20_000), 2000, 9600, 0.0, 0.01);
    let last = whole.nudges.len() - 1;
    let mut i = 0;
    whole.nudges.retain(|_| {
        i += 1;
        i % 3 != 1 || i > last
    });
    let twice: Vec<_> = whole.nudges.iter().flat_map(|nudge| [*nudge, *nudge]).collect();
    whole.nudges = twice;
    whole = whole.nudge(13_000, f64::NAN);
    place_is(&play(make, &whole), 15_000, 14_904.0 + 480.0);
    // Of two at one frame, the last one counts. The first report of all can already be far.
    let script = playing(20_000).nudge(3000, 0.2).nudge(3000, 0.0002).nudge(5000, 0.0004);
    place_is(&play(make, &script), 8000, 7904.0 + 19.2);
}

fn a_turn_on_a_paused_deck_is_lost(make: Make) {
    let script = playing(30_000).press(5096, Press::Play).press(12_000, Press::Play);
    let script = turn(turn(script, 6000, 2400, 0.0, 0.01), 15_000, 2400, 0.01, 0.02);
    let recording = play(make, &script);
    stands(&recording, 11_000, State::Paused, 5000.0);
    place_is(&recording, 14_096, 7000.0);
    place_is(&recording, 20_096, 13_480.0);
}

fn a_nudge_does_not_change_the_loop(make: Make) {
    let script = playing(60_000).press(0, Press::Quantize(true)).press(196, Press::LoopBeats(1.0));
    let recording = play(make, &turn(script, 5000, 4800, 0.0, 0.01));
    loop_is(&recording, 40_000, 0, 24_000.0, Some(1.0));
    // 480 frames ahead, so the lap begins 480 frames earlier.
    place_is(&recording, 23_617, 1.0);
    place_is(&recording, 47_617, 1.0);
}

fn a_jump_keeps_the_fraction_of_a_nudge(make: Make) {
    let script = turn(playing(60_000), 5000, 4800, 0.0, 0.000_105).press(30_096, Press::Jump(2.0));
    place_is(&play(make, &script), 40_096, 88_000.0 + 5.04);
}

fn blocks_change_nothing(make: Make) {
    let script = turn(playing(30_000), 3000, 4800, 0.0, 0.013).press(6000, Press::Bend(0.04));
    let script = turn(script, 9000, 960, 0.013, -0.02).press(15_000, Press::Bend(0.0));
    let one = play(make, &script);
    for size in [64, 127, 512] {
        let other = run(&mut *make(R), &script, &Blocks::Same(size));
        assert!(one.sound == other.sound, "blocks of {size} sound different");
        assert_eq!(one.blocks.last().map(|b| b.status), other.blocks.last().map(|b| b.status), "blocks of {size}");
    }
}
