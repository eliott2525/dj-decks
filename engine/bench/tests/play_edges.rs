//! The edge cases of `engine/SPEC.md` that step 1 can meet: Cue, tracks and the sound card. Each one is its own test, on
//! the reference deck and on the real one. The random scripts are in `play_random.rs`.

mod reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{guard, measure, tracks};
use deck_core::{Beats, Frame, LOUDEST, Press, ROOM, SILENCE, Stamped, State, Track};
use reference::FADED;
use reference::tools::*;

on_both_decks! {
    cue_pressed_20_times_in_a_second,
    release_and_play_in_the_same_block,
    cue_on_the_first_frame,
    cue_on_the_last_frame,
    hold_across_the_end_of_the_track,
    a_mono_track_stays_the_same_on_both_sides,
    kicks_land_in_time_when_file_and_card_have_different_rates,
    a_track_of_one_second_plays_whole,
    a_track_of_one_frame_plays_whole,
    a_track_of_three_hours_starts_like_any_other,
    a_silent_track_stays_exactly_silent,
    a_track_louder_than_full_volume_is_played_as_it_is,
    live_drums_quantize_to_their_own_uneven_beats,
    a_track_without_beats_ignores_quantize,
    blocks_of_every_size_give_the_same_sound,
    a_block_of_zero_frames_changes_nothing,
    a_card_that_changes_its_rate_again_and_again,
    a_card_that_is_unplugged_for_a_while,
    a_card_with_a_senseless_rate_does_no_harm,
    a_deck_that_nobody_touches_is_silent,
    a_full_queue_gives_the_press_back_unchanged,
    a_press_for_the_end_of_time_waits_for_ever,
    a_deck_needs_less_than_20_mb,
}

/// The deck stands at `position`, which is also the cue point, and is silent from `position + 1000` on.
fn cued_at(position: u64, load: Press) -> Script {
    paused_at(position, load).press(position + 900, Press::CueDown).press(position + 950, Press::CueUp)
}

fn cue_pressed_20_times_in_a_second(make: Make) {
    let track = soft_low_notes(R, 60_000, 0);
    let mut script = longer(cued_at(20_000, load(R, &track)), 50_000);
    let presses: Vec<u64> = (0..20).map(|i| 22_000 + i * u64::from(R) / 20).collect();
    for at in &presses {
        script = script.press(*at, Press::CueDown).press(at + 1000, Press::CueUp);
    }
    let played = play(make, &script);
    for at in &presses {
        plays_exactly(&played.sound, at + S, &track, 20_000, 1000 - S);
        stands(&played, at + 1000, State::Previewing, 20_912.0);
        stands(&played, at + 1001, State::Paused, 20_000.0);
        silent(&played.sound, at + 1000 + F, at + 2205);
    }
    let click = measure::click(&played.sound, R);
    assert!(click.db < -80.0, "{:.1} dB at output frame {}", click.db, click.frame);
}

fn release_and_play_in_the_same_block(make: Make) {
    let track = places(20_000);
    let start = || longer(cued_at(5000, load(R, &track)), 7000).press(6000, Press::CueDown);
    for blocks in [Blocks::Same(1), Blocks::Same(64), Blocks::Same(512), Blocks::Cycle(vec![1, 700, 3])] {
        // Play first: it goes on. The release first: it starts again from the cue point.
        let goes_on = start().press(8000, Press::Play).press(8003, Press::CueUp);
        let sound = run(&mut *make(R), &goes_on, &blocks).sound;
        plays_exactly(&sound, 6088, &track, 5000, 5000);
        let again = start().press(8000, Press::CueUp).press(8003, Press::Play);
        let sound = run(&mut *make(R), &again, &blocks).sound;
        plays_exactly(&sound, 8003 + F, &track, 4912 + F, 3000);
    }
}

fn cue_on_the_first_frame(make: Make) {
    let track = places(3000);
    let script = Script::new(4000)
        .press(0, load(R, &track))
        .press(500, Press::CueDown)
        .press(1500, Press::CueUp)
        .press(2500, Press::CueDown);
    let played = play(make, &script);
    silent(&played.sound, 0, 500 + S);
    plays_exactly(&played.sound, 500 + S, &track, 0, 1000 - S);
    stands(&played, 1501, State::Paused, 0.0);
    silent(&played.sound, 1500 + F, 2500 + S);
    plays_exactly(&played.sound, 2500 + S, &track, 0, 1000);
}

fn cue_on_the_last_frame(make: Make) {
    let track = places(3000);
    let script = longer(cued_at(2999, load(R, &track)), 3000).press(4000, Press::CueDown).press(5000, Press::CueUp);
    let played = play(make, &script);
    cue_is(&played, 4000, 2999);
    // The last frame sounds, whole and alone, after the 2 ms before it.
    let last = 4000 + S;
    close(played.sound[last as usize - 1], times(track[2998], up(S - 1, S)), f64::from(FADED), last - 1);
    plays_exactly(&played.sound, last, &track, 2999, 1);
    silent(&played.sound, last + 1, 6999);
    stands(&played, last, State::Previewing, 2999.0);
    stands(&played, last + 1, State::Paused, 3000.0);
    stands(&played, 5001, State::Paused, 2999.0);
}

fn hold_across_the_end_of_the_track(make: Make) {
    let track = places(8000);
    for block in [1, 127, 512] {
        // Started at 7000 from 6000, so the end is at 7000 + 88 + 2000 = 9088.
        let script = longer(cued_at(6000, load(R, &track)), 8000)
            .press(7000, Press::CueDown)
            .press(11_000, Press::CueUp)
            .press(12_000, Press::Play);
        let played = run(&mut *make(R), &script, &Blocks::Same(block));
        plays_exactly(&played.sound, 7088, &track, 6000, 2000);
        silent(&played.sound, 9088, 12_000);
        plays_exactly(&played.sound, 12_088, &track, 6000, 2000);
    }
}

fn a_mono_track_stays_the_same_on_both_sides(make: Make) {
    for card in [R, 48_000] {
        let track: Vec<Frame> = soft_low_notes(R, 20_000, 0).iter().map(|f| [f[0], f[0]]).collect();
        let script = Script::new(15_000)
            .press(0, load(R, &track))
            .press(0, Press::Play)
            .press(5000, Press::Play)
            .press(5100, Press::Play);
        let sound = run(&mut *make(card), &script, &Blocks::Same(256)).sound;
        assert!(sound.iter().all(|f| f[0] == f[1]));
        assert!(sound[12_000] != SILENCE);
    }
}

fn kicks_land_in_time_when_file_and_card_have_different_rates(make: Make) {
    for (file, card) in [(48_000u32, R), (96_000, R), (R, 48_000), (R, 96_000)] {
        let at: Vec<f64> = (0..3).map(|i| f64::from(file) * (0.1 + 0.25 * f64::from(i))).collect();
        let track = tracks::kicks(file, file as usize, &at);
        let script = Script::new(u64::from(card) * 9 / 10).press(0, load(file, &track)).press(0, Press::Play);
        let sound = run(&mut *make(card), &script, &Blocks::Same(256)).sound;
        let kicks = measure::kicks(&sound, card, 1.0);
        assert_eq!(kicks.len(), 3, "{file} on {card} Hz");
        for (kick, at) in kicks.iter().zip(&at) {
            // 2 ms for the start.
            let wanted = f64::from(card) * (at / f64::from(file)) + (f64::from(card) * 0.002).round();
            let late = (kick.at - wanted) * 1000.0 / f64::from(card);
            assert!(late.abs() < 0.01, "{file} on {card} Hz: {late:.4} ms late");
            assert!(kick.db.abs() < 0.1 && kick.rest < -60.0, "{file} on {card} Hz: {kick:?}");
        }
    }
}

fn a_track_of_one_second_plays_whole(make: Make) {
    let track = places(R as usize);
    let script = Script::new(46_000).press(100, load(R, &track)).press(100, Press::Play);
    let played = run(&mut *make(R), &script, &Blocks::Same(512));
    silent(&played.sound, 0, 188);
    plays_exactly(&played.sound, 188, &track, 0, 44_100);
    silent(&played.sound, 188 + 44_100, 46_000);
}

fn a_track_of_one_frame_plays_whole(make: Make) {
    let track = places(1);
    let script = Script::new(4000)
        .press(0, load(R, &track))
        .press(0, Press::Quantize(true))
        .press(500, Press::Play)
        .press(1000, Press::CueDown)
        .press(1500, Press::CueUp)
        .press(2000, Press::CueDown)
        .press(3000, Press::CueUp);
    let played = play(make, &script);
    for at in [588, 2088] {
        plays_exactly(&played.sound, at, &track, 0, 1);
        silent(&played.sound, at + 1, at + 1400);
        stands(&played, at + 1, State::Paused, 1.0);
    }
    stands(&played, 1001, State::Paused, 0.0);
    stands(&played, 3001, State::Paused, 0.0);
}

fn a_track_of_three_hours_starts_like_any_other(make: Make) {
    let piece = places(1 << 14);
    let track = Track::repeating(R, &piece, 29_100);
    assert!(track.len().unwrap() > 3 * 3600 * u64::from(R));
    let script = Script::new(40_000).press(0, load_track(track, Beats::default())).press(0, Press::Play);
    let played = run(&mut *make(R), &script, &Blocks::Same(512));
    for lap in 0..2 {
        plays_exactly(&played.sound, S + lap * (1 << 14), &piece, 0, 1 << 14);
    }
}

fn a_silent_track_stays_exactly_silent(make: Make) {
    for card in [R, 48_000] {
        let script = Script::new(10_000)
            .press(0, load(R, &[SILENCE; 5000]))
            .press(0, Press::Play)
            .press(2000, Press::Play)
            .press(2100, Press::Play);
        let played = play_at(make, card, &script);
        silent(&played.sound, 0, 10_000);
        stands(&played, 10_000, State::Paused, 5000.0);
    }
}

fn a_track_louder_than_full_volume_is_played_as_it_is(make: Make) {
    let track: Vec<Frame> =
        (0..5000).map(|i| if i / 50 % 2 == 0 { [1.0, -LOUDEST] } else { [-1.0, LOUDEST] }).collect();
    let script = Script::new(5000).press(0, load(R, &track)).press(0, Press::Play);
    plays_exactly(&play(make, &script).sound, S, &track, 0, 4900);
}

fn live_drums_quantize_to_their_own_uneven_beats(make: Make) {
    let beats = [2100.0, 4350.0, 6480.0, 8810.0];
    for (position, cue) in [(3224, 2100), (3226, 4350), (5000, 4350), (6000, 6480), (7646, 8810)] {
        let track = load_with_beats(R, &places(12_000), &beats);
        let at = position + 1000;
        let script = longer(paused_at(position, track), 1000)
            .press(at, Press::Quantize(true))
            .press(at, Press::CueDown)
            .press(at + 100, Press::CueUp)
            .press(at + 200, Press::CueDown);
        let played = play(make, &script);
        stands(&played, at + 1, State::Paused, f64::from(cue));
        // The deck is on the beat, so the next press plays from it.
        plays_exactly(&played.sound, at + 200 + S, &places(12_000), cue as u64, 500);
    }
}

fn a_track_without_beats_ignores_quantize(make: Make) {
    let script = longer(paused_at(5000, load(R, &places(12_000))), 1000)
        .press(6000, Press::Quantize(true))
        .press(6001, Press::CueDown);
    let played = play(make, &script);
    stands(&played, 6002, State::Paused, 5000.0);
    cue_is(&played, 6002, 5000);
}

fn blocks_of_every_size_give_the_same_sound(make: Make) {
    for file in [R, 48_000] {
        let track = soft_low_notes(file, 30_000, 0);
        let script = Script::new(20_000)
            .press(0, load(file, &track))
            .press(77, Press::Play)
            .press(5000, Press::Play)
            .press(5063, Press::Play)
            .press(9000, Press::CueDown)
            .press(9001, Press::CueUp)
            .press(12_345, Press::CueDown)
            .press(12_400, load(file, &track))
            .press(12_600, Press::Play);
        let wanted = run(&mut *make(R), &script, &Blocks::Same(1));
        for blocks in [64, 127, 256, 512, 2206, 20_000]
            .map(Blocks::Same)
            .into_iter()
            .chain([Blocks::Cycle(vec![512, 1, 0, 127, 2206, 64]), Blocks::Cycle(vec![441, 0, 0, 440, 3])])
        {
            let played = run(&mut *make(R), &script, &blocks);
            assert_eq!(measure::first_difference(&played.sound, &wanted.sound, 0.0), None, "blocks of {blocks:?}");
            for block in played.blocks.iter().filter(|b| b.frames > 0) {
                assert_eq!(block.status, before(&wanted, block.status.frame), "blocks of {blocks:?}");
            }
        }
    }
}

fn a_block_of_zero_frames_changes_nothing(make: Make) {
    let mut hand = Hand::new(make);
    hand.render(0);
    assert_eq!(hand.deck.status(), deck_core::Status::default());
    hand.press(0, 0, load(R, &places(3000)));
    hand.press(0, 0, Press::Play);
    hand.render(1000);
    let status = hand.deck.status();
    for _ in 0..1000 {
        hand.render(0);
    }
    assert_eq!(hand.deck.status(), status);
    plays_exactly(&hand.render(500), 0, &places(3000), 912, 500);
}

fn a_card_that_changes_its_rate_again_and_again(make: Make) {
    // Every 300 output frames, so 2 ms after each change the track goes on, for as long as the block lasts.
    let track = soft_low_notes(R, 40_000, 0);
    let mut script = Script::new(12_000).press(0, load(R, &track)).press(0, Press::Play);
    let mut position = 212.0_f64;
    let mut wanted = Vec::new();
    for i in 1..40_u64 {
        let rate = [48_000, 96_000, R][i as usize % 3];
        script = script.rate(300 * i, rate);
        wanted.push((300 * i, position));
        let rise = (f64::from(rate) * 0.002).round();
        // Rule 26: from the nearest whole frame.
        position = position.round() + (300.0 - rise) * f64::from(R) / f64::from(rate);
    }
    let played = play(make, &script);
    for (at, position) in wanted {
        let status = before(&played, at);
        assert!((status.position - position).abs() < 1e-6, "{} instead of {position} at {at}", status.position);
        assert_eq!(status.state, State::Playing);
    }
    assert!(played.sound.iter().flatten().all(|side| side.abs() < 1.01));
}

fn a_card_that_is_unplugged_for_a_while(make: Make) {
    // Nobody asks for sound any more. Presses still arrive, and another card comes later.
    let track = places(20_000);
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &track));
    hand.press(0, 0, Press::Play);
    hand.render(5000);
    hand.press(5400, 5000, Press::Quantize(true));
    hand.deck.set_rate(R);
    hand.stands(State::Playing, 4912.0);
    assert!(hand.deck.status().quantize);
    let sound = hand.render(1000);
    plays_exactly(&sound, S, &track, 4912, 1000 - S);
}

fn a_card_with_a_senseless_rate_does_no_harm(make: Make) {
    let track = places(20_000);
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &track));
    hand.deck.set_rate(0);
    assert!(hand.render(100).iter().flatten().all(|side| side.is_finite()));
    hand.deck.set_rate(R);
    hand.press(1000, 1000, Press::Play);
    let sound = hand.render(3000);
    plays_exactly(&sound, 1000 - 100 + S, &track, 0, 2000);
}

fn a_deck_that_nobody_touches_is_silent(make: Make) {
    let played = play(make, &Script::new(5000));
    silent(&played.sound, 0, 5000);
    stands(&played, 5000, State::Empty, 0.0);
    assert_eq!((before(&played, 5000).track, before(&played, 5000).missing), (0, 0));
}

fn a_full_queue_gives_the_press_back_unchanged(make: Make) {
    let mut hand = Hand::new(make);
    let track = Track::from_frames(R, &places(3000));
    hand.press(0, 0, load_track(track.another(), Beats::default()));
    hand.render(1);
    // An even number of Play presses for the same moment, so nothing is heard of them.
    for _ in 0..ROOM {
        hand.press(1000, 900, Press::Play);
    }
    let mut more = 0_usize;
    let refused = loop {
        match hand.deck.press(Stamped { press: Press::Quantize(true), at: 1000, heard: 950 }) {
            Ok(()) => more += 1,
            Err(back) => break back,
        }
        assert!(more < 100_000, "the queue has no end, so it reserves memory");
    };
    assert_eq!((refused.at, refused.heard), (1000, 950));
    assert!(matches!(refused.press, Press::Quantize(true)));
    silent(&hand.render(2000), 0, 2000);
    hand.stands(State::Paused, 0.0);
    assert!(hand.deck.press(refused).is_ok());
    hand.render(1);
    assert!(hand.deck.status().quantize);
}

fn a_press_for_the_end_of_time_waits_for_ever(make: Make) {
    let mut hand = Hand::new(make);
    hand.press(0, 0, load(R, &places(3000)));
    // `heard` can't be after `at`, so this counts as heard at 100.
    hand.press(100, u64::MAX, Press::Play);
    hand.press(u64::MAX, u64::MAX, Press::Play);
    plays_exactly(&hand.render(2000), 100 + S, &places(3000), 0, 1000);
}

/// The spec allows 20 MB without the track.
fn a_deck_needs_less_than_20_mb(make: Make) {
    let track = load(R, &soft_low_notes(R, 5000, 0));
    let (_, bytes) = guard::peak(|| {
        let mut deck = make(R);
        deck.set_rate(96_000);
        assert!(deck.press(Stamped { press: track, at: 0, heard: 0 }).is_ok());
        assert!(deck.press(Stamped { press: Press::Play, at: 0, heard: 0 }).is_ok());
        let mut block = [SILENCE; 512];
        deck.render(&mut block);
        deck
    });
    assert!(bytes < 20_000_000, "{bytes} bytes");
}
