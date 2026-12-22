//! The edge cases of `engine/SPEC.md` for loops: "Loop presses", "Loop shapes" and "During a loop", without tempo, key
//! lock and the wheel. Each one is its own test, on the reference deck and on the real one. The random scripts are in
//! `play_random.rs`, and `loop_rules.rs` says how these tests read the rules.

mod reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_core::{Beats, CHUNK, Frame, LOOP_SHORT_MS, Press, State, Track, blend_at};
use reference::FILTERED;
use reference::tools::*;
use std::f64::consts::TAU;

on_both_decks! {
    out_1_ms_late,
    out_20_ms_late,
    out_60_ms_late,
    out_120_ms_late,
    out_200_ms_late,
    out_exactly_on_the_beat,
    out_early,
    out_heard_before_in,
    out_twice_within_10_ms,
    in_and_out_in_the_same_block,
    out_several_loop_lengths_late,
    a_loop_of_one_beat,
    a_loop_of_one_bar,
    a_loop_of_64_bars,
    a_loop_of_10_ms_without_quantize,
    a_loop_of_20_ms_without_quantize,
    loops_of_odd_lengths_without_quantize,
    a_loop_from_frame_0,
    a_loop_from_frame_1,
    a_loop_from_frame_100,
    a_loop_from_frame_440,
    a_loop_that_ends_on_the_last_frame,
    a_beat_longer_than_what_is_left_of_the_track,
    after_100_laps_at_127_bpm_less_than_a_frame_is_lost,
    after_1000_laps_less_than_a_frame_is_lost,
    beats_with_changing_gaps,
    exit_at_every_place_around_the_jump,
    exit_heard_a_little_before_at_every_place_around_the_jump,
    pause_and_play_at_every_place_around_the_jump,
    cue_at_every_place_around_the_jump,
    a_held_cue_released_at_every_place_around_the_jump,
    nothing_clicks_around_the_jump,
    late_loop_outs_never_click,
    late_loop_outs_where_the_decoded_part_ends_never_click,
    a_loop_that_ends_where_the_decoded_part_ends,
    a_loop_that_ends_one_frame_after_the_decoded_part,
    a_new_track_during_a_blend,
    a_card_that_changes_its_rate_during_a_loop,
    a_card_that_changes_its_rate_during_a_blend,
    files_with_another_rate_than_the_card,
    blocks_of_every_size_give_the_same_loop,
}

const START: u64 = 10_000;
const END: u64 = 30_000;
const LENGTH: u64 = END - START;

/// Loop out is pressed `late` milliseconds after the beat at 30,000 was heard, and takes effect 500 frames after that.
/// The start is quantized to the beat at 10,000.
fn out_late(make: Make, late: f64) {
    let track = places(80_000);
    let late = (late * f64::from(R) / 1000.0).round() as u64;
    let at = END + S + late + 500;
    let script = Script::new(at + 2 * LENGTH)
        .press(0, load_with_beats(R, &track, &[10_000.0, 30_000.0, 50_000.0]))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press_heard(11_500, 11_000, Press::LoopIn)
        .press_heard(at, at - 500, Press::LoopOut);
    let played = play(make, &script);
    let sound = &played.sound;
    let frames = blend_frames(R, LENGTH as f64);
    loop_is(&played, at + 1, START, LENGTH as f64);
    plays_exactly(sound, S, &track, 0, at - S);
    // As far after the start as the press took effect after the end.
    let into = late + 500;
    blends(sound, at, frames, &track, END + into, (START + into) as i64);
    plays_exactly(sound, at + frames, &track, START + into + frames, LENGTH - into - 2 * frames);
    // And the lap after that one begins one loop length after the first jump should have come.
    let next = END + S + LENGTH;
    blends(sound, next - frames, frames, &track, END - frames, START as i64 - frames as i64);
    plays_exactly(sound, next, &track, START, 10_000);
}

fn out_1_ms_late(make: Make) {
    out_late(make, 1.0);
}

fn out_20_ms_late(make: Make) {
    out_late(make, 20.0);
}

fn out_60_ms_late(make: Make) {
    out_late(make, 60.0);
}

fn out_120_ms_late(make: Make) {
    out_late(make, 120.0);
}

fn out_200_ms_late(make: Make) {
    out_late(make, 200.0);
}

fn out_exactly_on_the_beat(make: Make) {
    // Heard on the beat, so it can only take effect after it.
    out_late(make, 0.0);
}

fn out_early(make: Make) {
    // 4000 frames before the beat. The track plays on to the beat, and the very first jump is in time.
    let track = places(60_000);
    let script = Script::new(END + 2 * LENGTH)
        .press(0, load_with_beats(R, &track, &[10_000.0, 30_000.0]))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(9000, Press::LoopIn)
        .press_heard(26_588, 26_088, Press::LoopOut);
    let sound = play(make, &script).sound;
    laps_are(&sound, START + S, &track, START, &[LENGTH, 2 * LENGTH], blend_frames(R, LENGTH as f64));
}

fn out_heard_before_in(make: Make) {
    // The frame heard at Out is 1000 frames before the one that In marked.
    for (quantize, length) in [(false, None), (true, Some(5000.0))] {
        let script = Script::new(20_000)
            .press(0, load_with_beats(R, &places(60_000), &[5000.0, 10_000.0, 15_000.0]))
            .press(0, Press::Quantize(quantize))
            .press(0, Press::Play)
            .press_heard(10_500, 10_088, Press::LoopIn)
            .press_heard(10_500, 9088, Press::LoopOut);
        let played = play(make, &script);
        match length {
            None => no_loop(&played, 10_501, Some(START)),
            Some(length) => loop_is(&played, 10_501, START, length),
        }
    }
}

fn out_twice_within_10_ms(make: Make) {
    // A button that bounces. The second press changes nothing, not even one frame.
    let once = Script::new(60_000)
        .press(0, load(R, &places(60_000)))
        .press(0, Press::Play)
        .press(10_088, Press::LoopIn)
        .press_heard(30_300, 30_088, Press::LoopOut);
    let wanted = play(make, &once);
    for after in [0, 1, 100, 440] {
        let twice = once.clone().press_heard(30_300 + after, 30_088 + after, Press::LoopOut);
        let played = play(make, &twice);
        assert!(played.sound == wanted.sound, "a second Loop out {after} frames later changes the sound");
        loop_is(&played, 60_000, START, LENGTH as f64);
    }
}

fn in_and_out_in_the_same_block(make: Make) {
    let track = places(40_000);
    for (first, second) in [(5188, 5188), (5130, 5250)] {
        for quantize in [false, true] {
            let script = Script::new(30_000)
                .press(0, load_with_beats(R, &track, &[5000.0, 12_000.0, 19_000.0]))
                .press(0, Press::Quantize(quantize))
                .press(0, Press::Play)
                .press(first, Press::LoopIn)
                .press(second, Press::LoopOut);
            for block in [1, 512, 2048] {
                let played = run(&mut *make(R), &script, &Blocks::Same(block));
                let end = played.blocks.last().unwrap().status;
                if quantize {
                    laps_are(&played.sound, 5088, &track, 5000, &[7000, 14_000], blend_frames(R, 7000.0));
                } else {
                    assert_eq!((end.looping, end.mark), (None, Some(first - S)));
                    plays_exactly(&played.sound, S, &track, 0, 29_000);
                }
            }
        }
    }
}

fn out_several_loop_lengths_late(make: Make) {
    // Loops of 6000 frames, and Out takes effect up to 7 laps after it was heard: nearly a whole second.
    let track = places(80_000);
    let frames = blend_frames(R, 6000.0);
    for laps in [1, 2, 3, 7] {
        let at = 16_088 + laps * 6000 + 300;
        let script = Script::new(at + 8000)
            .press(0, load(R, &track))
            .press(0, Press::Play)
            .press(10_088, Press::LoopIn)
            .press_heard(at, 16_088, Press::LoopOut);
        let played = play(make, &script);
        blends(&played.sound, at, frames, &track, at - S, 10_300);
        plays_exactly(&played.sound, at + frames, &track, 10_300 + frames, 5700 - 2 * frames);
        plays_exactly(&played.sound, at + 5700, &track, START, 2000);
    }
}

/// A steady track with a loop from the beat number `from` that lasts `beats` beats, on a card of 8000 Hz to be quick.
/// Checks the first two jumps.
fn steady_loop(make: Make, bpm: f64, beats: u64) {
    const RATE: u32 = 8000;
    let gap = 60.0 / bpm * f64::from(RATE);
    let from = 4.0 * gap;
    let length = gap * beats as f64;
    let track = places((from + length + 3.0 * gap) as usize);
    // Quantize needs a press half a beat from the end at most. The first 2 ms are 16 output frames there.
    let at = |place: f64| (place + 16.0) as u64;
    let press = load_track(Track::from_frames(RATE, &track), Beats::steady(bpm, 0.0, RATE, track.len() as u64));
    let script = Script::new(at(from + 2.2 * length))
        .press(0, press)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(at(from + 0.1 * gap), Press::LoopIn)
        .press(at(from + length - 0.2 * gap), Press::LoopOut);
    let sound = run(&mut *make(RATE), &script, &Blocks::Same(512)).sound;
    let start = from.round() as u64;
    let behind = [1.0, 2.0].map(|lap| (lap * length + 0.5).floor() as u64);
    laps_are(&sound, 16 + start, &track, start, &behind, blend_frames(RATE, length));
}

fn a_loop_of_one_beat(make: Make) {
    for bpm in [70.0, 120.0, 127.0, 174.0] {
        steady_loop(make, bpm, 1);
    }
}

fn a_loop_of_one_bar(make: Make) {
    for bpm in [70.0, 120.0, 127.0, 174.0] {
        steady_loop(make, bpm, 4);
    }
}

fn a_loop_of_64_bars(make: Make) {
    steady_loop(make, 174.0, 256);
}

/// Five laps of a loop that was set without quantize.
fn plain_loop(make: Make, start: u64, length: u64) {
    let track = places(20_000);
    let (script, zero) = loop_playing(start, start + length, load(R, &track), 6 * length + 1000);
    let played = play(make, &script);
    loop_is(&played, zero, start, length as f64);
    let behind = [1, 2, 3, 4, 5].map(|lap| lap * length);
    laps_are(&played.sound, zero, &track, start, &behind, blend_frames(R, length as f64));
}

fn a_loop_of_10_ms_without_quantize(make: Make) {
    plain_loop(make, 5000, 441);
}

fn a_loop_of_20_ms_without_quantize(make: Make) {
    plain_loop(make, 5000, 882);
}

fn loops_of_odd_lengths_without_quantize(make: Make) {
    for length in [443, 997, 1763, 3529, 7919] {
        plain_loop(make, 5001, length);
    }
}

// There is less than a blend before these starts, so it begins with silence (rule 36).

fn a_loop_from_frame_0(make: Make) {
    plain_loop(make, 0, 5000);
}

fn a_loop_from_frame_1(make: Make) {
    plain_loop(make, 1, 5000);
}

fn a_loop_from_frame_100(make: Make) {
    plain_loop(make, 100, 5000);
}

fn a_loop_from_frame_440(make: Make) {
    plain_loop(make, 440, 5000);
}

fn a_loop_that_ends_on_the_last_frame(make: Make) {
    // The last beat is on the very end, or half a frame before it.
    let track = places(20_000);
    for (last, behind) in [(20_000.0, [10_000, 20_000, 30_000]), (19_999.5, [10_000, 19_999, 29_999])] {
        let script = Script::new(45_000)
            .press(0, load_with_beats(R, &track, &[10_000.0, last]))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(10_088, Press::LoopIn)
            .press(17_000, Press::LoopOut);
        let played = play(make, &script);
        assert_eq!(before(&played, 45_000).state, State::Playing);
        laps_are(&played.sound, 10_088, &track, 10_000, &behind, blend_frames(R, last - 10_000.0));
    }
}

fn a_beat_longer_than_what_is_left_of_the_track(make: Make) {
    // A beat is 9000 frames, and the track ends 5000 frames after the last one. A loop of half a beat would leave the
    // beat, so nothing happens (rule 28).
    let track = places(23_000);
    let script = Script::new(40_000)
        .press(0, load_with_beats(R, &track, &[0.0, 9000.0, 18_000.0]))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(18_100, Press::LoopIn)
        .press(18_500, Press::LoopOut);
    let played = play(make, &script);
    no_loop(&played, 18_501, Some(18_000));
    plays_exactly(&played.sound, S, &track, 0, 23_000);
    stands(&played, 40_000, State::Paused, 23_000.0);
}

/// Sets a loop of one beat and compares lap number `laps` with the beat it should be on.
fn long_loop(make: Make, rate: u32, gap: f64, laps: u64) {
    let track = places(6 * gap as usize);
    let rise = (f64::from(rate) * 0.002).round() as u64;
    let beats: Vec<f64> = (0..6).map(|i| f64::from(i) * gap).collect();
    let begins = |lap: u64| rise + (gap.round() + (lap as f64 * gap + 0.5).floor()) as u64;
    let script = Script::new(begins(laps + 1))
        .press(0, load_with_beats(rate, &track, &beats))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(gap as u64 + rise + 50, Press::LoopIn)
        .press(gap as u64 + rise + 60, Press::LoopOut);
    let sound = run(&mut *make(rate), &script, &Blocks::Same(512)).sound;
    let start = gap.round() as u64;
    let whole = gap as u64 - blend_frames(rate, gap);
    for lap in [1, 2, 3, laps / 2, laps - 1, laps] {
        // The first frame of the loop is less than one frame away from its exact time.
        let exact = rise as f64 + gap.round() + lap as f64 * gap;
        assert!((begins(lap) as f64 - exact).abs() < 1.0);
        plays_exactly(&sound, begins(lap), &track, start, whole);
    }
}

fn after_100_laps_at_127_bpm_less_than_a_frame_is_lost(make: Make) {
    // A beat lasts 20,834.6457 frames. With whole frames only, lap 100 would come 35 frames late.
    long_loop(make, R, 60.0 / 127.0 * 44_100.0, 100);
}

fn after_1000_laps_less_than_a_frame_is_lost(make: Make) {
    long_loop(make, R, 701.3712, 1000);
}

fn beats_with_changing_gaps(make: Make) {
    let beats = [2100.0, 4350.0, 6480.25, 8810.0, 11_500.5, 15_000.0];
    let track = places(20_000);
    for i in 0..4 {
        let (start, next) = (beats[i], beats[i + 1]);
        // A little late on the first beat and a little early on the next one, and both presses on the first one.
        for out in [next - 500.0, start + 300.0] {
            let script = Script::new(30_000)
                .press(0, load_with_beats(R, &track, &beats))
                .press(0, Press::Quantize(true))
                .press(0, Press::Play)
                .press(start as u64 + S + 200, Press::LoopIn)
                .press(out as u64 + S, Press::LoopOut);
            let played = play(make, &script);
            let length = next - start;
            loop_is(&played, out as u64 + S + 1, start.round() as u64, length);
            // Out comes too late for a whole blend before the first jump, so the check begins there.
            let [first, second, third] = [1.0, 2.0, 3.0].map(|lap| (lap * length + 0.5).floor() as u64);
            let start = start.round() as u64;
            let laps = [second - first, third - first];
            laps_are(&played.sound, start + S + first, &track, start, &laps, blend_frames(R, length));
        }
    }
}

/// A loop of 600 frames that plays, so that trying every frame around its first jump is quick. Returns the output frame
/// of that jump and the length of the blend.
fn small_loop(track: &[Frame]) -> (Script, u64, u64) {
    let script = Script::new(2200)
        .press(0, load(R, track))
        .press(0, Press::Play)
        .press(1000 + S, Press::LoopIn)
        .press(1600 + S, Press::Play)
        .press(1600 + S, Press::LoopOut)
        .press(2200, Press::Play);
    (script, 2200 + S + 600, blend_frames(R, 600.0))
}

fn exit_around_the_jump(make: Make, wait: u64) {
    let track = places(8000);
    let (script, jump, frames) = small_loop(&track);
    for at in jump - frames - 3..jump + 600 - frames {
        let script = longer(script.clone(), 3000).press_heard(at, at - wait, Press::LoopExit);
        let sound = run(&mut *make(R), &script, &Blocks::Same(512)).sound;
        if at <= jump - frames {
            // Before the blend: as if there were no loop.
            plays_exactly(&sound, jump - 600, &track, 1000, 2000);
            continue;
        }
        let laps = (1600 - frames as i64, 1000 - frames as i64);
        if at < jump {
            // The old lap was heard. It comes back at once, and is whole at the jump if that is 5 ms away.
            let until = turns_back(&sound, (jump - frames, frames), at, &track, laps, |_| 1.0);
            plays_exactly(&sound, until, &track, 1600 + until - jump, 1000);
            continue;
        }
        blends(&sound, jump - frames, frames, &track, 1600 - frames, laps.1);
        if at - wait >= jump {
            // The new lap was heard, and goes on.
            plays_exactly(&sound, jump, &track, 1000, 1800);
        } else {
            // The old lap was heard, and the blend is over. So it comes back with a new one.
            plays_exactly(&sound, jump, &track, 1000, at - jump);
            blends(&sound, at, short(), &track, 1000 + at - jump, (1600 + at - jump) as i64);
            plays_exactly(&sound, at + short(), &track, 1600 + at - jump + short(), 1000);
        }
    }
}

fn exit_at_every_place_around_the_jump(make: Make) {
    exit_around_the_jump(make, 0);
}

fn exit_heard_a_little_before_at_every_place_around_the_jump(make: Make) {
    exit_around_the_jump(make, 150);
}

fn pause_and_play_at_every_place_around_the_jump(make: Make) {
    let track = places(8000);
    let (script, jump, frames) = small_loop(&track);
    for wait in [0, 150] {
        for at in jump - frames - 3..jump + 600 - frames {
            let heard = at - wait;
            let place = if heard < jump { 1600 - (jump - heard) } else { 1000 + heard - jump };
            let again = at + F + 50;
            let script = longer(script.clone(), 3000)
                .press_heard(at, heard, Press::Play)
                .press(again, Press::Play)
                .press(again + 1300, Press::Play);
            let played = play(make, &script);
            stands(&played, at + 1, State::Paused, place as f64);
            loop_is(&played, at + 1, 1000, 600.0);
            silent(&played.sound, at + F, again);
            // It goes on in the loop, and the next pause is 1212 frames after the place where the first one was.
            stands(&played, again + 1301, State::Paused, (1000 + (place - 1000 + 1300 - S) % 600) as f64);
        }
    }
}

fn cue_at_every_place_around_the_jump(make: Make) {
    let track = places(8000);
    let (script, jump, frames) = small_loop(&track);
    for at in jump - frames - 3..jump + 600 - frames {
        let script = longer(script.clone(), 3000).press(at, Press::CueDown).press(at + 100, Press::CueUp);
        let played = play(make, &script.press(at + 1000, Press::Play));
        stands(&played, at + 1, State::Paused, 1000.0);
        loop_is(&played, at + 1, 1000, 600.0);
        silent(&played.sound, at + F, at + 1000);
        laps_are(&played.sound, at + 1000 + S, &track, 1000, &[600], frames);
    }
}

fn a_held_cue_released_at_every_place_around_the_jump(make: Make) {
    let track = places(8000);
    let (script, jump, frames) = small_loop(&track);
    // The loop plays from the held Cue this time, at the same moment.
    let mut script = script;
    script.presses.pop();
    let script = script.press(2200, Press::CueDown);
    for at in jump - frames - 3..jump + 600 - frames {
        let played = play(make, &longer(script.clone(), 2000).press(at, Press::CueUp));
        assert_eq!(before(&played, at).state, State::Previewing);
        plays_exactly(&played.sound, jump - 600, &track, 1000, (600 - frames).min(at + 600 - jump));
        stands(&played, at + 1, State::Paused, 1000.0);
        loop_is(&played, at + 1, 1000, 600.0);
        silent(&played.sound, at + F, 4200);
    }
}

#[track_caller]
fn no_click(sound: &[Frame], what: &str) {
    let click = measure::click(sound, R);
    assert!(click.db < -80.0, "{what}: {:.1} dB at output frame {}", click.db, click.frame);
}

fn nothing_clicks_around_the_jump(make: Make) {
    let track = soft_low_notes(R, 40_000, 0);
    let (start, end) = (8000, 14_000);
    let (script, zero) = loop_playing(start, end, load(R, &track), 20_000);
    let jump = zero + end - start;
    let frames = blend_frames(R, (end - start) as f64);
    // Also at the first frame of the blend, and where the way back after an Exit is the shortest.
    let limits = [jump - frames + 1, jump - short() - 1, jump - short(), jump - short() + 1, jump - 1];
    for at in (jump - frames - 40..jump + frames).step_by(211).chain(limits) {
        for wait in [0, 400] {
            for press in [Press::Play, Press::CueDown, Press::LoopExit] {
                let script = script.clone().press_heard(at, at - wait, press.clone()).press(at + 300, Press::Play);
                let sound = run(&mut *make(R), &script, &Blocks::Same(512)).sound;
                no_click(&sound, &format!("{press:?} at {at}, heard {wait} before, with the jump at {jump}"));
            }
        }
    }
}

fn late_loop_outs_never_click(make: Make) {
    let track = soft_low_notes(R, 60_000, 0);
    // Loops of 10 ms, 20 ms, and longer ones, turned on early and late.
    for length in [441, 882, 3000, 9001] {
        for wait in [0, 1, 200, 700, 2646, 8820] {
            let out = 10_088 + length;
            let script = Script::new(out + wait + 12_000)
                .press(0, load(R, &track))
                .press(0, Press::Play)
                .press(10_088, Press::LoopIn)
                .press_heard(out + wait, out, Press::LoopOut);
            let sound = run(&mut *make(R), &script, &Blocks::Same(512)).sound;
            no_click(&sound, &format!("a loop of {length} frames, {wait} frames late"));
        }
    }
}

fn late_loop_outs_where_the_decoded_part_ends_never_click(make: Make) {
    let track = soft_low_notes(R, 60_000, 0);
    let over = CHUNK as u64 + S;
    // Before the last decoded frame, on it, and in the hole.
    let lefts = [3000, 1765, 1764, 1000, F + 1, F, F - 1, short() + 1, short(), short() - 1, 100, 1, 0];
    for at in lefts.map(|left| over - left).into_iter().chain([over + 1, over + 700]) {
        let script = Script::new(at + 9000).press(0, Press::Play).press(2088, Press::LoopIn).press_heard(
            at,
            12_088,
            Press::LoopOut,
        );
        let sound = play_fed(make, &track, &[], &[(0, CHUNK)], false, script).sound;
        no_click(&sound, &format!("a Loop out at {at}, and the decoded part is over at {over}"));
    }
}

/// A loop from 2000 to `end`, while only the first 16,384 frames are decoded. Out is pressed early.
fn near_the_edge(make: Make, end: u64) -> Recording {
    let script = Script::new(50_000)
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(2088, Press::LoopIn)
        .press(2100, Press::LoopOut);
    play_fed(make, &places(60_000), &[2000.0, end as f64], &[(0, CHUNK)], false, script)
}

fn a_loop_that_ends_where_the_decoded_part_ends(make: Make) {
    let length = CHUNK as u64 - 2000;
    let played = near_the_edge(make, CHUNK as u64);
    laps_are(&played.sound, 2088, &places(60_000), 2000, &[length, 2 * length], blend_frames(R, length as f64));
    assert_eq!(before(&played, 50_000).missing, 0);
}

fn a_loop_that_ends_one_frame_after_the_decoded_part(make: Make) {
    // One frame is missing, so rule 24 holds: the sound falls for 10 ms and comes back at the jump, in time.
    let track = places(60_000);
    let length = CHUNK as u64 + 1 - 2000;
    let played = near_the_edge(make, CHUNK as u64 + 1);
    let sound = &played.sound;
    let frames = blend_frames(R, length as f64);
    for lap in [2088, 2088 + length] {
        let jump = lap + length;
        // The fall is over one frame before the jump.
        let fall = jump - 1 - F;
        let volume = |n: u64| if n < fall { 1.0 } else { down(n - fall, F) };
        plays_exactly(sound, lap + S, &track, 2000 + S, length - S - frames.max(F + 1));
        let old = (2000 + length - frames) as i64;
        blends_with(sound, jump - frames, frames, &track, old, 2000 - frames as i64, |k| volume(jump - frames + k));
        silent(sound, jump - 1, jump);
        for k in 0..S {
            close(sound[(jump + k) as usize], times(track[(2000 + k) as usize], up(k, S)), 1e-6, jump + k);
        }
        stands(&played, jump, State::Playing, 2000.0);
    }
    assert_eq!(before(&played, 2088 + 2 * length + 1).missing, 2);
}

fn a_new_track_during_a_blend(make: Make) {
    let (old, new) = (places(60_000), soft_low_notes(R, 30_000, 0));
    let (script, zero) = loop_playing(START, END, load(R, &old), 2 * LENGTH);
    let jump = zero + LENGTH;
    let frames = blend_frames(R, LENGTH as f64);
    let at = jump - frames / 2;
    let script = script.press(at, load(R, &new)).press(at + 2000, Press::Play);
    let played = play(make, &script);
    no_loop(&played, at + 1, None);
    stands(&played, at + 1, State::Paused, 0.0);
    // Both laps of the old track fall together, for 10 ms.
    let volume = |k: u64| if jump - frames + k < at { 1.0 } else { down(jump - frames + k - at, F) };
    let from = START as i64 - frames as i64;
    blends_with(&played.sound, jump - frames, frames, &old, (END - frames) as i64, from, volume);
    silent(&played.sound, (at + F).max(jump), at + 2000);
    plays_exactly(&played.sound, at + 2000 + S, &new, 0, 15_000);
    assert!(played.returned.len() == 1, "the old track must come back once");
}

/// Low notes at any place of a file, in track frames.
fn low_at(place: f64, rate: u32) -> [f64; 2] {
    let turn = |hz: f64, from: f64| (TAU * (hz * place / f64::from(rate) + from)).sin();
    [0.4 * turn(55.0, 0.1) + 0.3 * turn(131.0, 0.6), 0.5 * turn(82.5, 0.3) + 0.2 * turn(147.0, 0.8)]
}

fn low_track(rate: u32, frames: u64) -> Vec<Frame> {
    (0..frames).map(|i| low_at(i as f64, rate).map(|side| side as f32)).collect()
}

/// A loop as rules 30 and 31 describe it, for a file and a card with different rates.
struct Formula {
    file: u32,
    card: u32,
    /// Track frame `from` sounds at output frame `full`.
    from: u64,
    full: u64,
    start: u64,
    length: u64,
    /// Nothing sounds before this output frame.
    begin: u64,
}

impl Formula {
    fn straight(&self, n: u64) -> f64 {
        self.from as f64 + (n as f64 - self.full as f64) * f64::from(self.file) / f64::from(self.card)
    }

    /// The first output frame of a lap, in whole numbers only.
    fn jump(&self, lap: u64) -> u64 {
        let ahead = (self.start + lap * self.length - self.from) * u64::from(self.card);
        self.full + ahead.div_ceil(u64::from(self.file))
    }

    /// Checks the sound and the position from output frame `since` on, until lap `laps` begins.
    #[track_caller]
    fn check(&self, played: &Recording, since: u64, laps: u64) {
        let ratio = f64::from(self.card) / f64::from(self.file);
        let frames = blend_frames(self.card, self.length as f64 * ratio);
        let short = (LOOP_SHORT_MS * f64::from(self.card) / 1000.0).floor() as u64;
        let low = |n: u64, lap: u64| low_at(self.straight(n) - (lap * self.length) as f64, self.file);
        let rise = self.full - self.begin;
        for n in since..self.jump(laps) {
            let lap = (0..laps).rev().find(|lap| *lap == 0 || self.jump(*lap) <= n).unwrap();
            // The blend to the next lap, if one has begun.
            let next = self.jump(lap + 1);
            let first = (next - frames).max(self.begin);
            assert!(next - first >= short, "this formula knows no blend that runs past the jump");
            let mut wanted = low(n, lap);
            if n >= first {
                let [old, new] = blend_at((n - first) as usize, (next - first) as usize).map(f64::from);
                wanted = plus(wanted.map(|side| side * old), low(n, lap + 1).map(|side| side * new));
            }
            let volume = up(n - self.begin, rise);
            let what = wanted.map(|side| side * volume);
            close(played.sound[n as usize], what, 1.1 * f64::from(FILTERED), n);
            let place = if n < self.full { self.from as f64 } else { self.straight(n) - (lap * self.length) as f64 };
            let got = before(played, n).position;
            // Just before the change of a card, the position is still the one of the old card.
            assert!(n == self.begin || (got - place).abs() < 1e-6, "{got} and not {place} at output frame {n}");
        }
    }
}

/// The usual loop at the rate [`R`]. The card becomes another one `before_jump` frames before the first jump.
fn change_the_card(make: Make, before_jump: u64) {
    for card in [48_000, 96_000, 22_050] {
        let (script, zero) = loop_playing(START, END, load(R, &low_track(R, 40_000)), 5 * LENGTH);
        let change = zero + LENGTH - before_jump;
        let played = play(make, &script.rate(change, card));
        let full = change + (f64::from(card) * 0.002).round() as u64;
        let from = END - before_jump;
        let formula = Formula { file: R, card, from, full, start: START, length: LENGTH, begin: change };
        formula.check(&played, change, 2);
        loop_is(&played, change + 1, START, LENGTH as f64);
    }
}

fn a_card_that_changes_its_rate_during_a_loop(make: Make) {
    change_the_card(make, 9999);
}

fn a_card_that_changes_its_rate_during_a_blend(make: Make) {
    // 219 frames are at least 5 ms with the 2 ms of the new start, also on the slowest card.
    for before_jump in [219, blend_frames(R, LENGTH as f64) / 2 + 100, blend_frames(R, LENGTH as f64) - 1] {
        change_the_card(make, before_jump);
    }
}

fn files_with_another_rate_than_the_card(make: Make) {
    for (file, card) in [(48_000, R), (96_000, R), (R, 48_000), (R, 96_000), (96_000, 48_000), (48_000, 96_000)] {
        let track = low_track(file, 50_000);
        let rise = (f64::from(card) * 0.002).round() as u64;
        let out = |place: u64| rise + place * u64::from(card) / u64::from(file);
        let script = Script::new(out(60_000))
            .press(0, load_with_beats(file, &track, &[10_000.0, 24_001.0]))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(out(11_000), Press::LoopIn)
            .press(out(12_000), Press::LoopOut);
        let played = play_at(make, card, &script);
        loop_is(&played, out(12_000) + 1, 10_000, 14_001.0);
        let formula = Formula { file, card, from: 0, full: rise, start: 10_000, length: 14_001, begin: 0 };
        // Near the first frame a filter also feels the silence before the file, so the check begins later.
        formula.check(&played, out(1000), 3);
    }
}

fn blocks_of_every_size_give_the_same_loop(make: Make) {
    for (file, press) in [(R, Press::LoopExit), (48_000, Press::Play)] {
        let track = soft_low_notes(file, 40_000, 0);
        let script = Script::new(40_000)
            .press(0, load_with_beats(file, &track, &[5000.0, 7100.4, 9200.8]))
            .press(0, Press::Play)
            .press_heard(5000, 4800, Press::LoopIn)
            .press_heard(8000, 7300, Press::LoopOut)
            .press_heard(20_003, 19_400, press)
            .press(22_000, Press::Quantize(true))
            .press(22_100, Press::CueDown)
            .press(30_000, Press::LoopOut);
        let wanted = run(&mut *make(R), &script, &Blocks::Same(1));
        for blocks in [
            Blocks::Same(64),
            Blocks::Same(127),
            Blocks::Same(512),
            Blocks::Same(2206),
            Blocks::Same(40_000),
            Blocks::Cycle(vec![512, 1, 0, 127, 2206, 64]),
            Blocks::Cycle(vec![441, 0, 0, 440, 3]),
        ] {
            let played = run(&mut *make(R), &script, &blocks);
            assert_eq!(measure::first_difference(&played.sound, &wanted.sound, 0.0), None, "blocks of {blocks:?}");
            for block in played.blocks.iter().filter(|block| block.frames > 0) {
                assert_eq!(block.status, before(&wanted, block.status.frame), "blocks of {blocks:?}");
            }
        }
    }
}
