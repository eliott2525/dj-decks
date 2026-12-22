//! The nudge keys and the edge of the wheel together with everything else: rules 83 to 86 of `engine/SPEC.md`, and its
//! rows "Nudge". Each test runs on the reference deck of `jump_reference` and on the real one.
//!
//! Most tests turn the edge by a known way and look at where the deck is long after: a turn is a distance, whatever
//! happens during it. The card and the file run at 48 kHz, unless a test says something else.

mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_core::{Nudge, Press, State, Wheel, frames_in};
use jump_reference::compare::{Plan, PressPlan, Sounds, TrackPlan, What, same, wanted};
use jump_reference::tools::*;

on_both_jump_decks! {
    the_way_is_the_same_at_every_speed_and_block_size,
    the_way_is_the_same_for_other_files_and_cards,
    many_small_turns_add_up,
    a_turn_across_a_beat_jump,
    a_turn_across_the_end_of_a_loop,
    a_turn_across_a_pause,
    a_turn_while_the_tempo_moves,
    a_turn_across_0_percent,
    a_turn_on_top_of_a_key_and_the_tempo,
    both_keys_one_after_the_other,
    a_key_that_bounces,
    a_key_held_while_a_new_track_comes,
    a_key_held_on_another_card,
    a_key_at_the_frame_of_everything_else,
    a_nudge_over_the_end_of_the_track,
    a_start_and_a_pause_during_a_steady_turn,
}

/// A deck that plays low notes, with a beat every half second.
fn playing(file: u32, frames: u64, wheel: Wheel) -> Script {
    playing_at(file, frames, wheel, 0.0, 0.0)
}

/// The same with a tempo and a held key from the start on.
fn playing_at(file: u32, frames: u64, wheel: Wheel, tempo: f64, bend: f64) -> Script {
    let count = file as usize * 6;
    let notes = load(file, &soft_low_notes(file, count, 0), &steady(f64::from(file) / 2.0, count));
    Script::new(frames)
        .on_wheel(wheel)
        .press(0, notes)
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Bend(bend))
        .press(0, Press::Play)
}

/// Reports every millisecond, from `from` to `to` seconds of music, along a line that starts and stops softly.
fn turn(mut script: Script, rate: u32, at: u64, frames: u64, from: f64, to: f64) -> Script {
    let every = u64::from(rate / 1000);
    for k in (0..frames).step_by(every as usize).chain([frames]) {
        let t = k as f64 / frames as f64;
        script = script.nudge(at + k, from + (to - from) * (t * t * (3.0 - 2.0 * t)));
    }
    script
}

fn at_the_end(make: Make, rate: u32, script: &Script, block: usize) -> f64 {
    let recording = run(&mut *make(rate), script, &Blocks::Same(block));
    recording.blocks[recording.blocks.len() - 1].status.position
}

/// The row "Nudge": less than 1 number. Rule 84 says the same distance, and the numbers here allow a hundredth.
fn the_way_is_the_same_at_every_speed_and_block_size(make: Make) {
    for wheel in [Wheel::JOG, Wheel::TRACKPAD] {
        // 12 ms of music: 576 frames.
        for (frames, way) in [(3000, 0.012), (24_000, 0.012), (90_000, 0.012), (24_000, -0.012), (90_000, -0.1)] {
            let script = turn(playing(R, 100_000, wheel), R, 4800, frames, 0.0, way);
            for block in [1, 64, 127, 512] {
                let off = at_the_end(make, R, &script, block) - (100_000.0 - 96.0 + way * 48_000.0);
                assert!(off.abs() < 0.01, "{way} s in {frames} frames, blocks of {block}: {off} frames off");
            }
        }
    }
}

fn the_way_is_the_same_for_other_files_and_cards(make: Make) {
    for (file, card) in [(44_100, 48_000), (96_000, 44_100), (48_000, 96_000)] {
        let frames = u64::from(card);
        let script = turn(playing(file, frames, Wheel::JOG), card, frames / 10, frames / 4, 0.0, 0.03);
        let start = frames_in(deck_core::START_MS, card);
        let wanted = (frames - start) as f64 * f64::from(file) / f64::from(card) + 0.03 * f64::from(file);
        let off = at_the_end(make, card, &script, 256) - wanted;
        assert!(off.abs() < 0.02, "a file of {file} on a card of {card}: {off} frames off");
    }
}

fn many_small_turns_add_up(make: Make) {
    let mut script = playing(R, 200_000, Wheel::JOG);
    // 1 ms forwards and half of it back, 30 times.
    for i in 0..30u32 {
        let (at, from) = (4800 + u64::from(i) * 6000, f64::from(i) * 0.0005);
        script = turn(script, R, at, 2400, from, from + 0.001);
        script = turn(script, R, at + 2448, 2400, from + 0.001, from + 0.0005);
    }
    let off = at_the_end(make, R, &script, 256) - (200_000.0 - 96.0 + 30.0 * 24.0);
    assert!(off.abs() < 0.01, "{off} frames off after 60 turns");
}

fn a_turn_across_a_beat_jump(make: Make) {
    for at in [6000, 9000, 14_399] {
        let script = turn(playing(R, 40_000, Wheel::JOG), R, 4800, 9600, 0.0, 0.02);
        let place = at_the_end(make, R, &script.press(at, Press::Jump(4.0)), 64);
        let off = place - (39_904.0 + 960.0 + 96_000.0);
        assert!(off.abs() < 0.01, "with a jump at {at}: {off} frames off");
    }
}

fn a_turn_across_the_end_of_a_loop(make: Make) {
    // The lap ends at output frame 24,096, a little earlier with the turn.
    for way in [0.02, -0.02] {
        let script = playing(R, 60_000, Wheel::JOG).press(0, Press::Quantize(true));
        let script = turn(script.press(196, Press::LoopBeats(1.0)), R, 19_200, 9600, 0.0, way);
        let off = at_the_end(make, R, &script, 64) - (59_904.0 + way * 48_000.0 - 48_000.0);
        assert!(off.abs() < 0.01, "a turn of {way}: {off} frames off");
    }
}

/// Rule 85: what is turned while the deck is paused is lost. The half before the pause counts.
fn a_turn_across_a_pause(make: Make) {
    let script = turn(playing(R, 60_000, Wheel::JOG), R, 4800, 9600, 0.0, 0.02);
    let recording = play(make, &script.press(9600, Press::Play).press(30_000, Press::Play));
    let paused = before(&recording, 20_000);
    assert_eq!(paused.state, State::Paused);
    // The path is behind the hand by less than 5 ms, and the turn is at its fastest here: 0.15 times the normal speed.
    let nudged = paused.position - 9504.0;
    assert!((440.0..=480.0).contains(&nudged), "{nudged} frames of the turn count before the pause");
    place_is(&recording, 59_000, paused.position + 59_000.0 - 30_096.0);
}

fn a_turn_while_the_tempo_moves(make: Make) {
    let script = turn(playing(R, 40_000, Wheel::JOG), R, 4800, 9600, 0.0, 0.02);
    let script = script.press(8096, Press::Tempo(0.08)).press(12_096, Press::Tempo(-0.04));
    // 480 frames of each line, at the speed in its middle.
    let own = 8000.0 + 480.0 * 1.04 + 3520.0 * 1.08 + 480.0 * 1.02 + (40_000.0 - 12_576.0) * 0.96;
    let off = at_the_end(make, R, &script, 64) - (own + 960.0);
    assert!(off.abs() < 0.01, "{off} frames off");
}

/// The speed goes through the normal one, where the engine reads the file number by number.
fn a_turn_across_0_percent(make: Make) {
    let script = playing_at(R, 60_000, Wheel::JOG, 0.03125, 0.0);
    let script = turn(turn(script, R, 4800, 24_000, 0.0, -0.03), R, 28_848, 9600, -0.03, 0.01);
    let off = at_the_end(make, R, &script, 64) - (59_904.0 * 1.03125 + 480.0);
    assert!(off.abs() < 0.01, "{off} frames off");
}

fn a_turn_on_top_of_a_key_and_the_tempo(make: Make) {
    let script = playing_at(R, 60_000, Wheel::JOG, 0.16, 0.16);
    // Up to 1.32 + 0.3, which is no limit: the limits of the slider, the keys and the edge are three.
    let recording = play(make, &turn(script, R, 4800, 9600, 0.0, 0.04));
    place_is(&recording, 59_000, 58_904.0 * 1.32 + 1920.0);
    let fastest = recording.blocks.iter().map(|block| block.status.speed).fold(0.0, f64::max);
    assert!((1.6..1.63).contains(&fastest), "the highest speed is {fastest}");
}

fn both_keys_one_after_the_other(make: Make) {
    // Slower goes down before faster comes up. Whoever sends them sends the newest one each time.
    let script = playing(R, 40_000, Wheel::JOG)
        .press(5096, Press::Bend(0.04))
        .press(10_096, Press::Bend(-0.04))
        .press(15_096, Press::Bend(0.0));
    let recording = play(make, &script);
    // Lines of 480 frames, and between them 4,520 frames at each speed.
    let more = 0.02 * 480.0 + 0.04 * 4520.0 - 0.04 * 4520.0 - 0.02 * 480.0;
    place_is(&recording, 40_000 - 1, 39_903.0 + more);
    place_is(&recording, 10_096, 10_000.0 + 0.02 * 480.0 + 0.04 * 4520.0);
}

/// A new value in the middle of a move starts from the speed of that moment (rule 41).
fn a_key_that_bounces(make: Make) {
    let script = playing(R, 20_000, Wheel::JOG)
        .press(5096, Press::Bend(0.04))
        .press(5336, Press::Bend(0.0))
        .press(5576, Press::Bend(0.04));
    let recording = play(make, &script);
    // Up to 0.02 in 240 frames, half of the way back in 240, and from 0.01 to 0.04 in 480.
    let more = 0.01 * 240.0 + 0.015 * 240.0 + 0.025 * 480.0;
    place_is(&recording, 6056, 5960.0 + more);
    let speed = before(&recording, 5576).speed;
    assert!((speed - 1.01).abs() < 1e-9, "the speed is {speed}");
}

fn a_key_held_while_a_new_track_comes(make: Make) {
    let script = playing(R, 40_000, Wheel::JOG).press(5096, Press::Bend(-0.08));
    let script = script.press(8000, load(R, &soft_low_notes(R, 90_000, 9000), &steady(20_000.0, 90_000)));
    let script = script.press(8000, Press::Play).press(20_096, Press::Bend(0.0));
    let recording = play(make, &script);
    place_is(&recording, 18_096, 10_000.0 * 0.92);
    place_is(&recording, 39_096, (20_096.0 - 8096.0) * 0.92 + 480.0 * 0.96 + (39_096.0 - 20_576.0));
    // It is no part of the tempo.
    assert!(recording.blocks.iter().all(|block| block.status.tempo == 0.0));
}

fn a_key_held_on_another_card(make: Make) {
    let script = playing_at(R, 60_000, Wheel::JOG, 0.0, 0.125).rate(8096, 96_000);
    let recording = play(make, &script);
    // It goes on from frame 9,000 after a start of 192 frames.
    place_is(&recording, 8096 + 192, 9000.0);
    place_is(&recording, 8096 + 192 + 40_000, 9000.0 + 20_000.0 * 1.125);
}

/// Against the reference deck: a key goes down or up at the frame of a start, a stop, a jump, a lap and a new tempo.
fn a_key_at_the_frame_of_everything_else(make: Make) {
    let others = [
        What::Play,
        What::CueDown,
        What::Jump(1.0),
        What::LoopBeats(0.5),
        What::LoopHalve,
        What::LoopExit,
        What::Tempo(0.0625),
        What::Load(0),
    ];
    let press = |at, what| PressPlan { what, at, heard: at };
    let mut sure = 0;
    for bend in [0.125, -0.02] {
        for other in others {
            for (first, second) in [(What::Bend(bend), other), (other, What::Bend(bend))] {
                let mut presses = vec![press(0, What::Load(0)), press(0, What::Quantize(true)), press(0, What::Play)];
                presses.extend([press(1000, What::LoopBeats(1.0)), press(5016, first), press(5016, second)]);
                presses.extend([press(9000, What::Bend(0.0)), press(9000, other)]);
                let plan = Plan {
                    rate: 8000,
                    wheel: Wheel::JOG,
                    blend: None,
                    tracks: vec![TrackPlan { rate: 8000, frames: 30_000, skip: 0, beats: steady(4000.0, 30_000) }],
                    presses,
                    nudges: Vec::new(),
                    rates: Vec::new(),
                    frames: 12_000,
                };
                sure += u32::from(same(&plan, &make, 64, &format!("{first:?} and {second:?}")));
            }
        }
    }
    assert!(sure >= 24, "the rules give one answer in only {sure} of 32 scripts");
}

fn a_nudge_over_the_end_of_the_track(make: Make) {
    let script = turn(playing(R, 300_000, Wheel::JOG), R, 270_000, 24_000, 0.0, 0.05).press(280_000, Press::Bend(0.16));
    let recording = run(&mut *make(R), &script, &Blocks::Same(64));
    let last = recording.blocks[recording.blocks.len() - 1].status;
    let end = f64::from(R) * 6.0;
    assert_eq!((last.state, last.position), (State::Paused, end));
    assert!(recording.blocks.iter().all(|block| (0.0..=end).contains(&block.status.position)));
}

/// Rule 85. The edge turns at one speed all the time. The way before the end of a start is lost, and a sound that falls keeps
/// the speed it had with the nudge.
fn a_start_and_a_pause_during_a_steady_turn(make: Make) {
    let press = |at, what| PressPlan { what, at, heard: at };
    for speed in [0.2, -0.1] {
        let plan = Plan {
            rate: 8000,
            wheel: Wheel::JOG,
            blend: None,
            tracks: vec![TrackPlan { rate: 8000, frames: 30_000, skip: 0, beats: steady(4000.0, 30_000) }],
            presses: vec![
                press(0, What::Load(0)),
                press(4000, What::Play),
                press(6000, What::Play),
                press(8000, What::Play),
            ],
            nudges: (0..1500).map(|ms| Nudge { at: ms * 8, gone: speed * ms as f64 / 1000.0 }).collect(),
            rates: Vec::new(),
            frames: 11_000,
        };
        let open = wanted(&plan, &Sounds::of(&plan)).deck.open_parts().to_vec();
        assert!(open.is_empty(), "the reference deck says nothing about {open:?}");
        assert!(same(&plan, &make, 64, &format!("a turn at {speed}")), "the rules give no answer for {speed}");
    }
}
