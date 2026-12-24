//! Loop sizes, automatic loops and beat jumps in places where something can go wrong: rules 71 to 82 of `engine/SPEC.md`,
//! its rows "Loop sizes" and "Beat jump", and the bug reports of `notes/05`. Each test runs on the reference deck of
//! `jump_reference` and on the real one.
//!
//! The card and the file run at 48 kHz, unless a test says something else. Play at output frame 0 makes track frame `p`
//! sound at output frame `p + 96`.

mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, CHUNK, Press, SILENCE, State, Track, Wheel, blend_at};
use jump_reference::compare::{Plan, PressPlan, Sounds, TrackPlan, What, same_with};
use jump_reference::tools::*;

on_both_jump_decks! {
    a_hundred_halvings_and_doublings_lose_nothing,
    a_hundred_halvings_stop_at_the_smallest_loop,
    the_smallest_loop_at_every_block_size,
    a_small_loop_grows_just_before_its_end,
    a_loop_of_three_beats,
    doubling_up_to_the_end_of_the_track,
    halving_during_the_blend_of_the_loop,
    halving_then_exit_or_pause_at_once,
    exit_during_the_blend_of_the_loop,
    twenty_jumps_in_a_second,
    twenty_jumps_in_a_second_in_a_loop,
    a_jump_past_the_loop_itself,
    a_jump_during_the_blend_of_a_loop,
    a_hair_before_and_after_a_beat,
    outside_the_list_of_beats,
    the_first_and_the_last_place_of_the_track,
    size_buttons_without_a_loop,
    small_jumps_with_quantize_on,
    a_jump_in_the_first_moment_of_a_track,
    another_card_keeps_the_new_loop,
}

/// Six beats a second on a slow card: a lot happens in few frames.
const SLOW: u32 = 8000;
const GAP: f64 = 1333.0;

fn slow_plan(presses: Vec<PressPlan>, frames: u64) -> Plan {
    let track = |skip| TrackPlan { rate: SLOW, frames: 24_000, skip, beats: steady(GAP, 24_000) };
    Plan {
        rate: SLOW,
        wheel: Wheel::JOG,
        blend: None,
        tracks: vec![track(0), track(5000)],
        presses,
        nudges: Vec::new(),
        rates: Vec::new(),
        frames,
    }
}

/// Every new press at one frame with every press, in both orders, heard up to a second before.
#[track_caller]
fn each_two_presses(make: Make, before: &[(u64, What)], at: u64) {
    let new = [
        What::LoopBeats(0.5),
        What::LoopBeats(2.0),
        What::LoopHalve,
        What::LoopDouble,
        What::Jump(2.0),
        What::Jump(-0.5),
        What::Bend(0.05),
    ];
    let old = [
        What::Load(1),
        What::Play,
        What::CueDown,
        What::CueUp,
        What::Quantize(false),
        What::LoopIn,
        What::LoopOut,
        What::LoopExit,
        What::Tempo(-0.03),
        What::KeyLock(true),
    ];
    let head: Vec<PressPlan> = [(0, What::Load(0)), (0, What::Quantize(true))]
        .iter()
        .chain(before)
        .map(|(at, what)| PressPlan { what: *what, at: *at, heard: *at })
        .collect();
    let sounds = Sounds::of(&slow_plan(Vec::new(), 0));
    let (mut all, mut sure) = (0, 0);
    // Nothing, one block and a fast sound card, a slow one, and as long as the rules allow. A normal run takes two of them
    // for each pair, in turns.
    let lags = [0, 40, 1000, 8000];
    let everything = std::env::var_os("DECK_SCRIPTS").is_some();
    for first in new {
        for second in old.into_iter().chain(new) {
            for pair in [[first, second], [second, first]] {
                for (i, late) in lags.into_iter().enumerate() {
                    if !everything && i > 0 && i != 1 + all % 3 {
                        continue;
                    }
                    let mut presses = head.clone();
                    let heard = at.saturating_sub(late);
                    presses.extend(pair.map(|what| PressPlan { what, at, heard }));
                    let plan = slow_plan(presses, at + 2500);
                    all += 1;
                    // An odd size, so that a press falls in the middle of a block.
                    sure +=
                        usize::from(same_with(&plan, &sounds, &make, 127, &format!("{pair:?}, {late} frames late")));
                }
            }
        }
    }
    println!("{sure} of {all} pairs have one answer");
    assert!(sure * 10 >= all * 9, "the rules leave {} of {all} pairs open", all - sure);
}

fn each_two_presses_in_a_loop(make: Make) {
    // The loop goes from 2,666 to 7,998, and it is in its second half.
    let before = [(0, What::Play), (3016, What::LoopBeats(4.0))];
    each_two_presses(make, &before, 6716);
}

fn each_two_presses_without_a_loop(make: Make) {
    each_two_presses(make, &[(0, What::Play), (7000, What::LoopIn)], 9016);
}

fn each_two_presses_on_a_paused_deck(make: Make) {
    let before = [(0, What::Play), (500, What::CueUp), (5000, What::Play)];
    each_two_presses(make, &before, 9016);
}

fn each_two_presses_during_a_start(make: Make) {
    each_two_presses(make, &[(0, What::Play), (4000, What::Play), (9000, What::Play)], 9010);
}

fn each_two_presses_with_the_tempo_away_from_0(make: Make) {
    let before = [(0, What::Tempo(0.0625)), (0, What::Play), (2016, What::LoopBeats(1.0))];
    each_two_presses(make, &before, 4516);
}

/// How far the deck is from the beat it would be on without any loop, in track frames. Beats are `gap` frames long.
fn off_the_beat(place: f64, n: u64, gap: f64) -> f64 {
    let straight = (n - S) as f64;
    let off = (place - straight).rem_euclid(gap);
    off.min(gap - off)
}

/// Mixxx 5857: no drift. The gap has a fraction, so each length is rounded, and the rest is carried (rule 77).
fn a_hundred_halvings_and_doublings_lose_nothing(make: Make) {
    let gap = 20_671.875;
    let sheet = Sheet::with(400_000, &steady(gap, 400_000));
    let mut script = sheet.quantized(500_000).press(196, Press::LoopBeats(4.0));
    for i in 0..100u64 {
        // Halve and Double in turns, everywhere in the loop.
        let press = if i % 2 == 0 { Press::LoopHalve } else { Press::LoopDouble };
        script = script.press(10_000 + i * 4777, press);
    }
    let recording = run(&mut *make(R), &script, &Blocks::Same(64));
    for block in recording.blocks.iter().skip(4) {
        let status = block.status;
        let off = off_the_beat(status.position, status.frame, gap);
        assert!(off <= 1.0, "at output frame {} the deck is {off} frames off the beat", status.frame);
        let Some(on) = status.looping else { panic!("the loop is gone at output frame {}", status.frame) };
        let inside = (0.0..on.length + 1.0).contains(&status.position);
        assert!(on.start == 0 && inside, "outside of the loop: {status:?}");
    }
    loop_is_at_the_end(&recording, 4.0 * gap, 4.0);
}

#[track_caller]
fn loop_is_at_the_end(recording: &deck_bench::run::Recording, length: f64, beats: f64) {
    let status = recording.blocks[recording.blocks.len() - 1].status;
    let on = status.looping.unwrap();
    assert!((on.length - length).abs() < 1e-6, "the loop is {} long, and not {length}", on.length);
    assert_eq!(status.loop_beats, Some(beats));
}

fn a_hundred_halvings_stop_at_the_smallest_loop(make: Make) {
    let sheet = Sheet::new(200_000);
    let mut script = sheet.quantized(60_000).press(196, Press::LoopBeats(4.0));
    for i in 0..100 {
        script = script.press(20_000 + i * 100, Press::LoopHalve);
    }
    let script = script.press(50_000, Press::LoopBeats(64.0));
    let recording = play(make, &script);
    // 750 frames, 15.6 ms. Half of it would be 1/64 of a beat.
    loop_is(&recording, 45_000, 0, 750.0, Some(1.0 / 32.0));
    place_is(&recording, 45_096, 0.0);
    // 64 beats don't fit, and 8 do.
    loop_is(&recording, 50_001, 0, 192_000.0, Some(8.0));
}

/// Mixxx 16889: the sound must not get out of a very short loop.
fn the_smallest_loop_at_every_block_size(make: Make) {
    let sheet = Sheet::new(200_000);
    let script = sheet.quantized(40_000).press(24_396, Press::LoopBeats(1.0 / 32.0));
    let one = play(make, &script);
    loop_is(&one, 24_397, 24_000, 750.0, Some(1.0 / 32.0));
    for n in [25_000, 30_000, 39_999] {
        place_is(&one, n, 24_000.0 + ((n - 24_096) % 750) as f64);
    }
    // Between two blends of 375 frames, the numbers of the file.
    sheet.plays(&one.sound, 24_096 + 7500, 24_000, 375);
    sheet.blends(&one.sound, 24_096 + 7500 + 375, 375, 24_375, 23_625);
    for size in [2, 63, 256, 512, 1024] {
        let other = run(&mut *make(R), &script, &Blocks::Same(size));
        assert!(one.sound == other.sound, "blocks of {size} sound different");
    }
}

fn a_small_loop_grows_just_before_its_end(make: Make) {
    let sheet = Sheet::new(200_000);
    let script = sheet.quantized(60_000).press(24_106, Press::LoopBeats(1.0 / 32.0));
    // The third lap begins at output frame 24,096 + 1,500, and its blend 375 frames before.
    for before in [500, 376] {
        let recording = play(make, &script.clone().press(25_596 - before, Press::LoopBeats(1.0)));
        // The second lap plays on through the longer loop.
        place_is(&recording, 25_596, 24_750.0);
        place_is(&recording, 24_096 + 750 + 24_000, 24_000.0);
        sheet.plays(&recording.sound, 25_596 - before, 24_750 - before, before + 10_000);
    }
}

fn a_loop_of_three_beats(make: Make) {
    let sheet = Sheet::new(200_000);
    let mut script = sheet.quantized(60_000).press(196, Press::LoopBeats(3.0));
    for i in 0..7 {
        script = script.press(1000 + i * 1000, Press::LoopHalve);
    }
    let recording = play(make, &script.press(30_000, Press::LoopBeats(3.0)));
    for i in 0..6 {
        let beats = 3.0 / f64::from(2 << i);
        loop_is(&recording, 1001 + i * 1000, 0, beats * BEAT as f64, Some(beats));
    }
    // 3/128 of a beat is too small.
    loop_is(&recording, 7001, 0, 1125.0, Some(3.0 / 64.0));
    loop_is(&recording, 30_001, 0, 72_000.0, Some(3.0));
}

fn doubling_up_to_the_end_of_the_track(make: Make) {
    // The track ends exactly on a beat.
    let sheet = Sheet::new(144_000);
    let script = sheet.quantized(130_000).press(72_196, Press::LoopBeats(1.5)).press(73_000, Press::LoopDouble);
    let recording = play(make, &script.press(74_000, Press::LoopDouble));
    loop_is(&recording, 73_001, 72_000, 72_000.0, Some(3.0));
    loop_is(&recording, 74_001, 72_000, 72_000.0, Some(3.0));
    // Rule 76: Double may put the end one frame after the track, but not two.
    for (frames, length, beats) in [(143_999, 72_000.0, 3.0), (143_998, 36_000.0, 1.5)] {
        let sheet = Sheet::with(frames, &steady(BEAT as f64, frames));
        let script = sheet.quantized(80_000).press(72_196, Press::LoopBeats(1.5)).press(73_000, Press::LoopDouble);
        loop_is(&play(make, &script), 73_001, 72_000, length, Some(beats));
    }
}

/// A loop of 2 beats blends to its next lap, which begins at output frame 48,096.
fn halving_during_the_blend_of_the_loop(make: Make) {
    let sheet = Sheet::new(200_000);
    for at in [48_097 - B, 48_096 - B / 2, 48_094] {
        let script = sheet.quantized(80_000).press(196, Press::LoopBeats(2.0)).press(at, Press::LoopHalve);
        let recording = play(make, &script);
        // The blend goes on, and ends on the start of the loop. Then the new length counts.
        sheet.next_lap(&recording.sound, 48_096, 48_000, 0);
        sheet.plays(&recording.sound, 48_096, 0, BEAT - B);
        // Until then the position is the one of before.
        place_is(&recording, at + 1, (at + 1 - S) as f64);
        place_is(&recording, 48_095, 47_999.0);
        place_is(&recording, 48_096, 0.0);
        place_is(&recording, 48_096 + 24_000, 0.0);
        loop_is(&recording, at + 1, 0, 24_000.0, Some(1.0));
    }
}

fn halving_then_exit_or_pause_at_once(make: Make) {
    let sheet = Sheet::new(200_000);
    let halved = sheet.quantized(50_000).press(196, Press::LoopBeats(2.0)).press(30_096, Press::LoopHalve);
    // The place goes from 30,000 to 6,000, and an Exit doesn't bring it back, also when the old place was still heard.
    let recording = play(make, &halved.clone().press_heard(30_100, 29_000, Press::LoopExit));
    place_is(&recording, 40_096, 16_000.0);
    no_loop(&recording, 30_101);
    sheet.plays(&recording.sound, 30_096 + SHORT, 6240, 19_000);
    let recording = play(make, &halved.press(30_096, Press::Play));
    stands(&recording, 30_097, State::Paused, 6000.0);
    loop_is(&recording, 30_097, 0, 24_000.0, Some(1.0));
}

/// Rule 29, for a loop made by one press: the next lap blends in, but the old one is still what is heard.
fn exit_during_the_blend_of_the_loop(make: Make) {
    let sheet = Sheet::new(200_000);
    let script = sheet.quantized(60_000).press(196, Press::LoopBeats(1.0)).press(24_096 - B / 2, Press::LoopExit);
    let recording = play(make, &script);
    // The way back doesn't wait: a second blend multiplies the first one, and ends with it.
    let at = 24_096 - B / 2;
    for k in 0..B / 2 {
        let rising = f64::from(blend_at((B / 2 + k) as usize, B as usize)[1]);
        let new = rising * f64::from(blend_at(k as usize, SHORT as usize)[0]);
        // The start of the loop hasn't come yet, and before frame 0 there is silence.
        let one = |side: usize| f64::from(sheet.frames[(24_000 - B / 2 + k) as usize][side]) * (1.0 - new);
        for (side, got) in recording.sound[(at + k) as usize].iter().enumerate() {
            let (got, wanted) = (f64::from(*got), one(side));
            assert!((got - wanted).abs() < 3e-6, "{k} frames after the Exit it is {got}, and should be {wanted}");
        }
    }
    sheet.plays(&recording.sound, 24_096, 24_000, 30_000);
    place_is(&recording, 24_097, 24_001.0);
    // After the blend the same press is late by nothing: the new lap is heard, and it plays on.
    let script = sheet.quantized(60_000).press(196, Press::LoopBeats(1.0)).press(24_096, Press::LoopExit);
    sheet.plays(&play(make, &script).sound, 24_096, 0, 30_000);
}

fn twenty_jumps_in_a_second(make: Make) {
    let sheet = Sheet::new(400_000);
    let mut script = sheet.quantized(120_000);
    for i in 0..20 {
        let beats = if i % 2 == 0 { 2.0 } else { -1.0 };
        script = script.press(30_096 + i * 2400, Press::Jump(beats));
    }
    let recording = play(make, &script);
    let mut place = 30_000;
    for i in 0..20 {
        let (out, was) = (30_096 + i * 2400, place);
        place += if i % 2 == 0 { 48_000 } else { 0 };
        place -= if i % 2 == 0 { 0 } else { 24_000 };
        sheet.blends(&recording.sound, out, SHORT, was as i64, place as i64);
        sheet.plays(&recording.sound, out + SHORT, place + SHORT, 2400 - SHORT);
        place += 2400;
    }
    // Ten beats further.
    place_is(&recording, 100_096, 340_000.0);
}

/// Mixxx 12901: each jump takes the loop along, also when the sound isn't in the new loop yet.
fn twenty_jumps_in_a_second_in_a_loop(make: Make) {
    let sheet = Sheet::new(700_000);
    let mut script = sheet.quantized(120_000).press(196, Press::LoopBeats(1.0));
    for i in 0..20 {
        script = script.press(5096 + i * 2400, Press::Jump(1.0));
    }
    let recording = play(make, &script);
    for i in 0..20 {
        loop_is(&recording, 5097 + i * 2400, (i + 1) * BEAT, 24_000.0, Some(1.0));
        let inside = before(&recording, 5097 + i * 2400).position - ((i + 1) * BEAT) as f64;
        assert!((0.0..24_000.0).contains(&inside), "after jump {i} the deck is outside of the loop");
    }
    // The laps go on under the jumps.
    place_is(&recording, 100_096, (20 * BEAT) as f64 + 4000.0);
    place_is(&recording, 120_000, (20 * BEAT) as f64 + 23_904.0);
}

/// Mixxx 11381: a loop that moves further than its own length.
fn a_jump_past_the_loop_itself(make: Make) {
    let sheet = Sheet::new(700_000);
    let script = sheet.quantized(150_000).press(196, Press::LoopBeats(2.0));
    let recording = play(make, &script.press(60_096, Press::Jump(16.0)).press(110_096, Press::Jump(-15.0)));
    // In the second lap, 12,000 frames after its start.
    place_is(&recording, 60_097, 384_000.0 + 12_001.0);
    loop_is(&recording, 60_097, 384_000, 48_000.0, Some(2.0));
    place_is(&recording, 96_096, 384_000.0);
    // In the third lap, 14,000 frames after its start.
    place_is(&recording, 110_097, 24_000.0 + 14_001.0);
    place_is(&recording, 144_096, 24_000.0);
}

/// Rule 72: the blend of the lap goes on, and the jump follows as soon as it is over.
fn a_jump_during_the_blend_of_a_loop(make: Make) {
    let sheet = Sheet::new(400_000);
    let at = 24_096 - B / 2;
    let script = sheet.quantized(80_000).press(196, Press::LoopBeats(1.0)).press(at, Press::Jump(4.0));
    let recording = play(make, &script);
    // The old lap still counts as the place, until the new one is at the start.
    place_is(&recording, at, (at - S) as f64);
    place_is(&recording, at + 1, (96_000 + at + 1 - S) as f64);
    place_is(&recording, 24_097, 96_001.0);
    sheet.next_lap(&recording.sound, 24_096, 24_000, 0);
    sheet.blends(&recording.sound, 24_096, SHORT, 0, 96_000);
    sheet.plays(&recording.sound, 24_096 + SHORT, 96_000 + SHORT, 21_000);
    place_is(&recording, 48_097, 96_001.0);
}

/// Mixxx 7450, 10541 and 10510: a rounding error took the beat before, or a loop or a jump of 2 beats instead of 1.
fn a_hair_before_and_after_a_beat(make: Make) {
    for hair in [-0.01, -0.001, -0.0005, 0.0, 0.0005, 0.001, 0.01] {
        let beats: Vec<f64> = (0..8).map(|i| f64::from(i) * BEAT as f64 + if i == 2 { hair } else { 0.0 }).collect();
        let sheet = Sheet::with(180_000, &beats);
        // The deck is at 48,000.
        let at = 48_096;
        for (jump, wanted) in [(1.0, 72_000.0), (-1.0, 24_000.0), (0.5, 60_000.0), (2.0, 96_000.0)] {
            place_is(&play(make, &sheet.playing(at + 10).press(at, Press::Jump(jump))), at + 1, wanted + 1.0);
        }
        for size in [1.0, 0.5, 2.0] {
            let recording = play(make, &sheet.quantized(at + 10).press(at, Press::LoopBeats(size)));
            loop_is(&recording, at + 1, 48_000, size * BEAT as f64 - hair * size.min(1.0), Some(size));
        }
        // A loop of one beat that ends here.
        let script = sheet.quantized(at + 10).press(24_096, Press::LoopIn).press(at, Press::LoopOut);
        loop_is(&play(make, &script), at + 1, 24_000, 24_000.0 + hair, Some(1.0));
    }
}

fn outside_the_list_of_beats(make: Make) {
    // The gaps are 24,000 at the front and 23,000 at the back.
    let sheet = Sheet::with(300_000, &[30_000.0, 54_000.0, 78_000.0, 101_000.0]);
    let after = |at: u64, press: Press| before(&play(make, &sheet.playing(at + 97).press(at + S, press)), at + 97);
    // The beats before are at 6,000 and -18,000.
    assert_eq!(after(1000, Press::Jump(1.0)).position, 25_001.0);
    assert_eq!(after(8000, Press::Jump(2.0)).position, 56_001.0);
    assert_eq!(after(1000, Press::Jump(-1.0)).position, 1001.0);
    // The beats after it are at 124,000, 147,000 and 170,000.
    // The next beat is at 170,000, and three before it lies 101,000.
    assert_eq!(after(160_000, Press::Jump(-3.0)).position, 91_001.0);
    assert_eq!(after(160_000, Press::Jump(1.0)).position, 183_001.0);
    // 48,000 frames, from 78,000 to 30,000.
    assert_eq!(after(75_000, Press::Jump(-2.0)).position, 27_001.0);
    let on = after(160_000, Press::LoopBeats(2.0));
    // Without quantize it starts here, at beat number 3 + 59/23.
    assert_eq!(on.looping.map(|on| (on.start, on.length)), Some((160_000, 46_000.0)));
}

fn the_first_and_the_last_place_of_the_track(make: Make) {
    let sheet = Sheet::new(96_000);
    let after = |at: u64, beats: f64| {
        let script = sheet.playing(at + 97).press(at + S, Press::Jump(beats));
        before(&play(make, &script), at + 97).position - 1.0
    };
    // To frame 0, and to one frame before it.
    assert_eq!(after(24_000, -1.0), 0.0);
    assert_eq!(after(23_999, -1.0), 23_999.0);
    // To the last frame, and to the end.
    assert_eq!(after(71_999, 1.0), 95_999.0);
    assert_eq!(after(72_000, 1.0), 72_000.0);
    // The deck stops at the end one frame later, and the old sound still falls in its blend (rule 12).
    let recording = play(make, &sheet.playing(80_000).press(72_095, Press::Jump(1.0)));
    stands(&recording, 72_097, State::Paused, 96_000.0);
    sheet.blends(&recording.sound, 72_095, SHORT, 71_999, 95_999);
    assert!(recording.sound[72_095 + SHORT as usize..].iter().all(|frame| *frame == SILENCE));
}

/// Mixxx 7793: a size button without a loop moved the sound.
fn size_buttons_without_a_loop(make: Make) {
    let sheet = Sheet::new(200_000);
    let script = sheet
        .quantized(100_000)
        .press(3000, Press::LoopHalve)
        .press(4000, Press::LoopDouble)
        .press(5000, Press::LoopIn)
        .press(6000, Press::LoopHalve)
        .press(30_096, Press::LoopBeats(1.0))
        .press(40_096, Press::LoopExit)
        .press(40_096, Press::LoopHalve)
        .press(40_200, Press::LoopDouble);
    let recording = play(make, &script);
    sheet.plays(&recording.sound, 96, 0, 99_000);
    no_loop(&recording, 40_097);
    no_loop(&recording, 99_000);
}

/// Mixxx 10213: with quantize on, small jumps were pulled back to the same beat.
fn small_jumps_with_quantize_on(make: Make) {
    let sheet = Sheet::new(200_000);
    for beats in [0.5, 0.25, 0.125, 0.0625, 0.03125, -0.5, -0.03125] {
        let recording = play(make, &sheet.quantized(50_096).press(50_000, Press::Jump(beats)));
        place_is(&recording, 50_001, 49_905.0 + beats * BEAT as f64);
    }
}

fn a_jump_in_the_first_moment_of_a_track(make: Make) {
    let sheet = Sheet::new(200_000);
    // Before Play, at the frame of the track: the deck is paused, and the start is at the new place.
    let script = Script::new(9000).press(0, sheet.load()).press(0, Press::Jump(2.0)).press(0, Press::Play);
    let recording = play(make, &script);
    sheet.plays(&recording.sound, 96, 48_000, 8000);
    // While the old track still falls. What is heard then is the old track, so the jump is not for the new one (rule 94).
    let script = sheet.playing(30_000).press(20_000, sheet.load());
    let recording = play(make, &script.clone().press_heard(20_100, 19_999, Press::Jump(2.0)));
    stands(&recording, 20_101, State::Paused, 0.0);
    let recording = play(make, &script.press_heard(20_100, 20_000, Press::Jump(2.0)));
    stands(&recording, 20_101, State::Paused, 48_000.0);
}

/// Rule 38: the loop stays on another card, and the place is folded into it.
fn another_card_keeps_the_new_loop(make: Make) {
    let sheet = Sheet::new(400_000);
    let script = sheet.quantized(80_000).press(196, Press::LoopBeats(2.0)).press(5000, Press::Jump(1.0));
    let recording = play(make, &script.rate(30_096, 96_000));
    loop_is(&recording, 30_200, 24_000, 48_000.0, Some(2.0));
    // It starts again at 54,000: 2 ms are 192 frames now, and two output frames are one of the track.
    place_is(&recording, 30_096 + 192, 54_000.0);
    place_is(&recording, 30_096 + 192 + 20_000, 64_000.0);
    place_is(&recording, 30_096 + 192 + 36_000 + 200, 24_100.0);
}

/// Each pair of presses is compared with the reference deck, so there is nothing to run on the reference deck itself. It
/// also has no track that is still being decoded (rules 24 and 81).
mod real_deck_alone {
    use super::*;

    #[test]
    fn presses_in_a_loop() {
        super::each_two_presses_in_a_loop(engine);
    }

    #[test]
    fn presses_without_a_loop() {
        super::each_two_presses_without_a_loop(engine);
    }

    #[test]
    fn presses_on_a_paused_deck() {
        super::each_two_presses_on_a_paused_deck(engine);
    }

    #[test]
    fn presses_during_a_start() {
        super::each_two_presses_during_a_start(engine);
    }

    #[test]
    fn presses_with_the_tempo_away_from_0() {
        super::each_two_presses_with_the_tempo_away_from_0(engine);
    }

    /// A track of `decoded` frames, whose writer still promises more.
    fn half_decoded(sheet: &Sheet, decoded: usize) -> (deck_core::TrackWriter, Press) {
        let (mut writer, track) = Track::new(R, Some(sheet.frames.len() as u64));
        assert!(writer.push(&sheet.frames[..decoded]).is_ok());
        (writer, load_track(track, Beats::new(sheet.beats.iter().copied())))
    }

    #[test]
    fn a_jump_to_a_part_that_is_not_decoded() {
        let sheet = Sheet::new(8 * CHUNK);
        let decoded = 2 * CHUNK;
        let (writer, load) = half_decoded(&sheet, decoded);
        // The first 32,768 frames are decoded. The position goes on in the silence, so the way back leads to 20,000.
        let at = 10_096;
        let beats = (4 * CHUNK as u64 / BEAT) as f64;
        let script = Script::new(at + 20_000)
            .press(0, load)
            .press(0, Press::Play)
            .press(at, Press::Jump(beats))
            .press(at + 10_000, Press::Jump(-beats));
        let recording = play(engine, &script);
        drop(writer);
        // The old sound falls in its blend, then there is silence that is counted, and the position goes on.
        let far = 10_000.0 + beats * BEAT as f64;
        place_is(&recording, at + 5000, far + 5000.0);
        for k in 0..SHORT {
            let down = blend_at(k as usize, SHORT as usize)[0];
            let (got, wanted) = (recording.sound[(at + k) as usize], sheet.frames[10_000 + k as usize]);
            for side in 0..2 {
                assert!((got[side] - wanted[side] * down).abs() < 1e-5, "{k} frames after the jump");
            }
        }
        for n in at + SHORT..at + 10_000 {
            assert_eq!(recording.sound[n as usize], SILENCE, "output frame {n}");
        }
        let missing = before(&recording, at + 9000).missing;
        assert!((8000..=9000).contains(&missing), "{missing} frames count as missing");
        // Back at a part that is there: at the latest 5 ms and the 2 ms of a start later, it is the file again.
        place_is(&recording, at + 15_000, 25_000.0);
        sheet.plays(&recording.sound, at + 10_000 + SHORT + S, 20_000 + SHORT + S, 9000);
        let last = before(&recording, at + 19_500).missing;
        assert!(last <= missing + 1000 + SHORT + S, "frames count as missing after the jump back: {last}");
    }

    #[test]
    fn a_loop_can_move_to_a_part_that_is_not_decoded() {
        let sheet = Sheet::new(8 * CHUNK);
        let (writer, load) = half_decoded(&sheet, 2 * CHUNK);
        let beats = (4 * CHUNK as u64 / BEAT) as f64;
        let script = Script::new(60_000)
            .press(0, load)
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
            .press(196, Press::LoopBeats(1.0))
            .press(5096, Press::Jump(beats))
            .press(40_096, Press::Jump(-beats));
        let recording = play(engine, &script);
        drop(writer);
        loop_is(&recording, 5097, (beats as u64) * BEAT, 24_000.0, Some(1.0));
        place_is(&recording, 30_096, beats * BEAT as f64 + 6000.0);
        place_is(&recording, 50_096, 2000.0);
        assert_eq!(tracks::place(recording.sound[50_096]), Some(2000));
    }
}
