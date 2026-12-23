//! The edge cases of the hand on the wheel: the row "Wheel" of `engine/SPEC.md`, and more. Each one is its own test, on the
//! reference deck of `tests/hand_reference` and on the real one. What a sweep over many frames should give comes from the
//! reference deck. Everything else is worked out by hand. `hand_rules.rs` says how the rules are read.

mod hand_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Script, run};
use deck_core::{CHUNK, GONE_MAX, HAND_ROOM, Hand, Loop, Press, ROOM, State, Track, Wheel};
use hand_reference::compare::{Plan, PressPlan, TrackPlan, What, record, same, same_unless_open};
use hand_reference::tools::*;

on_both_hand_decks! {
    lost_reports_change_nothing_as_long_as_the_others_are_near,
    doubled_reports_change_nothing,
    reports_that_arrive_late_count_from_the_next_frame,
    a_release_that_arrives_late_and_twice,
    reports_of_an_older_touch_are_ignored,
    a_thousand_reports_wait_and_one_more_is_not_lost,
    a_report_that_is_not_a_number_is_ignored,
    a_place_far_beyond_the_track,
    a_touch_at_each_frame_of_a_start,
    a_touch_at_each_frame_of_a_fall,
    a_touch_at_each_frame_of_a_tempo_move,
    a_touch_at_each_frame_of_the_last_release,
    a_touch_at_each_frame_of_the_wait_for_the_decoder,
    before_the_first_frame_and_back,
    let_go_before_the_first_frame,
    past_the_end_and_back,
    let_go_past_the_end,
    every_button_at_the_same_frame_as_a_touch,
    every_button_at_the_same_frame_as_a_release,
    a_new_track_at_each_moment_of_a_scratch,
    direction_changes_every_50_ms,
    two_turns_in_one_block,
    a_hand_that_stays_still_for_a_minute,
    a_hand_that_trembles_makes_no_click,
    another_wheel_right_after_the_hand,
    a_hand_on_an_empty_deck,
    reports_handed_over_early_or_just_in_time_sound_the_same,
    the_track_rests_at_the_same_moment_whatever_the_numbers,
    a_tempo_move_after_the_release_does_not_keep_the_hand_on,
    cue_before_the_start_finds_the_same_beat_now_and_a_moment_ago,
    letting_go_in_full_movement_makes_no_click,
    a_pause_right_after_a_short_touch_goes_to_the_place_that_was_heard,
    a_pause_right_after_the_decoder_came_back_falls_from_full_volume,
    cue_in_a_hole_of_the_decoder_stays_silent_when_the_track_comes,
    the_sound_rises_over_2_ms_when_the_track_arrives_under_the_hand,
    a_new_track_while_the_old_one_still_arrives_goes_on_with_its_rise,
    a_scratch_with_slow_reports_stays_near_the_hand,
    a_fast_scratch_into_what_is_not_decoded_makes_no_click,
}

fn seconds(frames: f64) -> f64 {
    frames / f64::from(R)
}

fn lost_reports_change_nothing_as_long_as_the_others_are_near(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // Every 4 ms, and then only every fourth one: 16 ms, just within `gap`.
    let script = |every| steady(standing(10_000, load(R, &track), 9000), 1, 12_000, 6144, every, 0.0, 1.5);
    let (all, some) = (play(make, &script(192)), play(make, &script(768)));
    for n in 12_000..19_999 {
        let (a, b) = (before(&all, n).position, before(&some, n).position);
        assert!((a - b).abs() < 1e-6, "just before output frame {n}: {a} and {b}");
    }
    assert_eq!(measure::first_difference(&all.sound, &some.sound, 1e-6), None);
}

fn doubled_reports_change_nothing(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let once = steady(playing(load(R, &track), 20_000), 1, 5000, 4800, 480, 0.0, -0.7).release(12_000, 1, -0.07);
    let mut twice = once.clone();
    twice.hands = once.hands.iter().flat_map(|hand| [*hand, *hand]).collect();
    assert!(play(make, &once).sound == play(make, &twice).sound, "a report that comes twice is heard");
}

fn reports_that_arrive_late_count_from_the_next_frame(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let sound = |late: u64| {
        let mut deck = ByHand::new(make);
        deck.press(0, load(R, &track));
        deck.press(0, Press::Play);
        let mut sound = deck.render_to(5000);
        // Three reports that come together, all of them late.
        deck.hand(5000 - late, 1, 0.0);
        deck.hand(5000 - late / 2, 1, 0.01);
        deck.hand(5000, 1, 0.02);
        sound.extend(deck.render_to(6000));
        deck.hand(6000 - late, 1, 0.03);
        sound.extend(deck.render_to(9000));
        // 4904 when the hand came, 240 more, and 0.03 seconds.
        deck.place_is(5144.0 + 1440.0);
        sound
    };
    let right = sound(0);
    for late in [1, 700, 5000] {
        assert!(sound(late) == right, "{late} frames late");
    }
}

fn a_release_that_arrives_late_and_twice(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &track));
    deck.press(0, Press::Play);
    deck.hand(5000, 1, 0.0);
    deck.render_to(9000);
    deck.release(6000, 1, 0.0);
    deck.render_to(9100);
    deck.release(6000, 1, 0.0);
    deck.render_to(15_000);
    // It counts from 9000, so the track is 4000 frames late.
    deck.place_is(15_000.0 - 96.0 - 4000.0);
    assert!(!deck.deck.status().hand);
}

fn reports_of_an_older_touch_are_ignored(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = || {
        standing(10_000, load(R, &track), 6000)
            .hand(12_000, 7, 0.0)
            .hand(12_300, 7, 0.005)
            .release(13_130, 7, 0.005)
            .hand(13_140, 9, 0.0)
    };
    let plain = play(make, &script().hand(13_500, 9, 0.01));
    let mixed = script().hand(13_150, 7, 0.5).hand(13_200, 8, -0.5).release(13_300, 8, 1.0).hand(13_500, 9, 0.01);
    let mixed = play(make, &mixed);
    assert!(plain.sound == mixed.sound, "a report of an older touch is heard");
    place_is(&mixed, 16_000, 10_720.0);
    hand_is(&mixed, 16_000, true);
}

fn a_thousand_reports_wait_and_one_more_is_not_lost(make: Make) {
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &soft_low_notes(R, 96_000, 0)));
    for _ in 1..ROOM {
        deck.press(0, Press::CueUp);
    }
    let report = |i: u64| Hand { touch: 1, at: 1000 + i * 10, gone: i as f64 * 1e-4, on: true };
    let mut next = 0;
    // As many as it takes. A deck can have more room than it promises.
    while next < 5000 {
        if let Err(back) = deck.deck.hand(report(next)) {
            assert_eq!(back, report(next), "the deck changed a report that it refused");
            break;
        }
        next += 1;
    }
    assert!(next >= HAND_ROOM as u64, "only {next} reports can wait");
    deck.render_to(2000);
    let last = next + 50;
    while next < last {
        deck.hand(report(next).at, 1, report(next).gone);
        next += 1;
    }
    deck.render_to(report(last - 1).at + REST);
    deck.place_is((last - 1) as f64 * 4.8);
}

fn a_report_that_is_not_a_number_is_ignored(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = || standing(10_000, load(R, &track), 9000).hand(12_000, 1, 0.0).hand(12_480, 1, 0.01);
    let plain = play(make, &script().hand(12_960, 1, 0.02));
    let strange = script()
        .hand(12_600, 1, f64::NAN)
        // Neither the release nor the new touch happens.
        .release(12_700, 1, f64::NAN)
        .hand(12_800, 2, -f64::NAN)
        .hand(12_960, 1, 0.02);
    let strange = play(make, &strange);
    assert!(plain.sound == strange.sound, "a report that isn't a number is heard");
    place_is(&strange, 18_000, 10_960.0);
    hand_is(&strange, 18_000, true);
}

fn a_place_far_beyond_the_track(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    for far in [GONE_MAX, 1e300, f64::INFINITY] {
        for (far, end) in [(far, 48_000.0), (-far, 0.0)] {
            let script = playing(load(R, &track), 26_000)
                .hand(10_000, 1, 0.0)
                .hand(12_000, 1, far)
                .hand(16_000, 1, 0.05)
                .release(20_000, 1, 0.05);
            let played = play(make, &script);
            stands(&played, 15_000, State::Playing, end);
            // Everything adds up again, although the hand was 4,800,000,000 frames away.
            place_is(&played, 19_000, 10_144.0 + 2400.0);
            place_is(&played, 25_000, 12_544.0 + 5000.0 - 240.0);
            // And the track of that length isn't more than a limit: 1e300 is the same place as `GONE_MAX`.
            assert!(played.sound.iter().flatten().all(|side| side.is_finite()));
        }
    }
}

/// The sweeps use a slow card. There 2 ms are 16 frames, 10 ms are 80, and the sound rests 224 after the hand.
const SLOW: u32 = 8000;

fn press(at: u64, what: What) -> PressPlan {
    PressPlan { what, at, heard: at }
}

/// A plan on the slow card, with a hand that comes at `at`, moves and lets go. Without `presses`, nothing plays.
fn sweep(presses: &[PressPlan], touch: u64, at: u64) -> Plan {
    let report = |k: u64, ms: f64, on| Hand { touch, at: at + k, gone: ms / 1000.0, on };
    let hands = vec![report(0, 0.0, true), report(90, 9.0, true), report(180, -4.0, true), report(200, -4.0, false)];
    let mut all = vec![press(0, What::Load(0))];
    all.extend(presses);
    Plan {
        rate: SLOW,
        wheel: EASY,
        tracks: vec![TrackPlan::whole(SLOW, 4000), TrackPlan { skip: 777, ..TrackPlan::whole(SLOW, 1000) }],
        presses: all,
        hands,
        frames: at + 700,
        locks: false,
        card: None,
    }
}

fn a_touch_at_each_frame_of_a_start(make: Make) {
    for k in 0..=20 {
        // Pause at 500 stands at 484, so the start is inside the track. A preview starts in the same way.
        let play = [press(0, What::Play), press(500, What::Play), press(700, What::Play)];
        same(&sweep(&play, 1, 700 + k), &make, 1, &format!("frame {k} of a start"));
        let cue = [press(0, What::Play), press(500, What::Play), press(600, What::CueDown), press(700, What::CueDown)];
        same(&sweep(&cue, 1, 700 + k), &make, 1, &format!("frame {k} of a preview"));
    }
}

fn a_touch_at_each_frame_of_a_fall(make: Make) {
    for k in 0..=84 {
        same(
            &sweep(&[press(0, What::Play), press(500, What::Play)], 1, 500 + k),
            &make,
            1,
            &format!("frame {k} of a pause"),
        );
        let cue = [press(0, What::Play), press(500, What::CueDown)];
        same(&sweep(&cue, 1, 500 + k), &make, 1, &format!("frame {k} of a cue"));
    }
}

fn a_touch_at_each_frame_of_a_tempo_move(make: Make) {
    for k in 0..=84 {
        let presses = [press(0, What::Play), press(500, What::Tempo(0.16))];
        same(&sweep(&presses, 1, 500 + k), &make, 1, &format!("frame {k} of a tempo move"));
    }
}

fn a_touch_at_each_frame_of_the_last_release(make: Make) {
    for state in ["playing", "paused"] {
        for k in 0..=230 {
            let mut presses = vec![press(0, What::Play)];
            if state == "paused" {
                presses.push(press(400, What::Play));
            }
            let mut plan = sweep(&presses, 2, 700 + k);
            let report = |at, ms: f64, on| Hand { touch: 1, at, gone: ms / 1000.0, on };
            plan.hands.splice(0..0, [report(500, 0.0, true), report(590, 5.0, true), report(700, 12.0, false)]);
            same(&plan, &make, 1, &format!("frame {k} after a release, on a deck that is {state}"));
        }
    }
}

fn a_touch_at_each_frame_of_the_wait_for_the_decoder(make: Make) {
    // Nothing is decoded before output frame 60. Then the whole track is there at once.
    for k in 0..=80 {
        let mut plan = sweep(&[press(10, What::Play)], 1, 10 + k);
        plan.tracks[0].grows = vec![(60, 4000)];
        let what = format!("frame {k} of a start that waits");
        // The hand takes over a start that hasn't begun. Nothing sounds before the decoder comes.
        same(&plan, &make, 1, &what);
    }
}

fn before_the_first_frame_and_back(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // From 1000 to -11,000 and back to 2200.
    let mut script = steady(standing(1000, load(R, &track), 20_000), 1, 3000, 4800, 480, 0.0, -2.5);
    script = steady(script, 1, 7800, 4800, 480, -0.25, 2.75).release(13_500, 1, 0.025);
    let played = play(make, &script);
    // Frame 0 passes 400 frames after the start of the way, and again 4000 after the turn, both heard 1056 later.
    for n in (4600..12_700).step_by(100) {
        stands(&played, n, State::Paused, 0.0);
    }
    silent(&played.sound, 4600, 12_700);
    stands(&played, 14_500, State::Paused, 2200.0);
}

fn let_go_before_the_first_frame(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // Let go 3000 frames before the start: a paused deck goes to frame 0, and Play starts there.
    let script = steady(standing(1000, load(R, &track), 20_000), 1, 3000, 1600, 400, 0.0, -2.5)
        .release(6000, 1, -4000.0 / 48_000.0)
        .press(9000, Press::Play);
    let played = play(make, &script);
    stands(&played, 8000, State::Paused, 0.0);
    place_is(&played, 12_000, 2904.0);
    sounds(&played.sound, 12_000, &track, 2904.0, 1.0);
}

fn past_the_end_and_back(make: Make) {
    let track = soft_low_notes(R, 12_000, 0);
    let mut script = steady(playing(load(R, &track), 40_000), 1, 10_000, 4800, 480, 0.0, 2.0);
    script = steady(script, 1, 14_800, 4800, 480, 0.2, -2.0).release(21_000, 1, 0.0);
    let played = play(make, &script);
    // Held at 10,144. The end is 1856 frames away: 928 frames of the way.
    for n in (12_000..19_500).step_by(100) {
        stands(&played, n, State::Playing, 12_000.0);
    }
    silent(&played.sound, 12_000, 19_500);
    place_is(&played, 21_000, 10_144.0);
    // The deck plays on to the end, 1856 + 240 frames after the release.
    assert_eq!(before(&played, 23_095).state, State::Playing);
    stands(&played, 23_097, State::Paused, 12_000.0);
}

fn let_go_past_the_end(make: Make) {
    let track = soft_low_notes(R, 12_000, 0);
    let hands = |script| steady(script, 1, 10_000, 4800, 480, 0.0, 2.0).release(18_000, 1, 0.2);
    let played = play(make, &hands(playing(load(R, &track), 30_000)).press(25_000, Press::Play));
    stands(&played, 20_000, State::Paused, 12_000.0);
    // Rule 13: Play at the end does nothing.
    stands(&played, 26_000, State::Paused, 12_000.0);
    silent(&played.sound, 18_000, 30_000);
}

/// All buttons, on a deck that plays, one that is paused and one where Cue is held, with the hand at the same frame.
fn every_button(make: Make, moment: &str) {
    let all = [
        What::Load(1),
        What::Play,
        What::CueDown,
        What::CueUp,
        What::Quantize(true),
        What::Tempo(-0.1),
        What::KeyLock(true),
    ];
    let playing = vec![press(0, What::Play)];
    let paused = vec![press(0, What::Play), press(400, What::Play)];
    let held = vec![press(0, What::Play), press(400, What::Play), press(600, What::CueDown), press(601, What::CueUp)];
    let held = [held, vec![press(610, What::CueDown)]].concat();
    let (mut compared, mut open) = (0, 0);
    for (state, start) in [("playing", playing), ("paused", paused), ("held", held)] {
        for what in all {
            // A second press of a button that is already down has no meaning.
            if state == "held" && what == What::CueDown {
                continue;
            }
            let mut plan = sweep(&start, 1, 800);
            let at = if moment == "a touch" { 800 } else { 1000 };
            plan.presses.push(press(at, what));
            // A second button later shows what the deck thinks that it does.
            for next in [What::Play, What::CueUp, What::CueDown] {
                if state == "held" && next == What::CueDown {
                    continue;
                }
                let mut plan = plan.clone();
                plan.presses.push(press(at + 40, next));
                plan.frames += 400;
                let name = format!("{what:?} at the same frame as {moment}, {state}, then {next:?}");
                // Play on a paused deck that still glides is open (rules 59 and 65).
                *(if same_unless_open(&plan, &make, 1, &name) { &mut compared } else { &mut open }) += 1;
            }
        }
    }
    assert!(open * 5 <= compared, "{open} scripts are open, and only {compared} are not");
}

fn every_button_at_the_same_frame_as_a_touch(make: Make) {
    every_button(make, "a touch");
}

fn every_button_at_the_same_frame_as_a_release(make: Make) {
    every_button(make, "a release");
}

fn a_new_track_at_each_moment_of_a_scratch(make: Make) {
    for k in 0..=440 {
        let plan = sweep(&[press(0, What::Play), press(700 + k, What::Load(1)), press(1000 + k, What::Play)], 1, 700);
        let compared =
            same_unless_open(&Plan { frames: 1800, ..plan }, &make, 1, &format!("a new track {k} frames after"));
        // At the same frame, the hand holds the new track, and Play comes in its glide.
        assert_eq!(compared, k > 0, "whether the rules leave open a new track {k} frames after a touch");
    }
}

fn direction_changes_every_50_ms(make: Make) {
    let track = soft_low_notes(R, 96_000, 0);
    let mut script = standing(40_000, load(R, &track), 30_000);
    // 2400 frames each way at twice the speed, with a report every 8 ms at most.
    for turn in 0..10 {
        for k in (0..2400).step_by(240) {
            let way = if turn % 2 == 0 { k } else { 2400 - k };
            script = script.hand(42_000 + turn * 2400 + k, 1, seconds(2.0 * way as f64));
        }
    }
    script = script.release(66_000, 1, 0.0);
    let played = play(make, &script);
    // In the middle of each way, the average lies on it: half of `smooth` is less than half a way.
    for turn in 0..10 {
        place_is(&played, 42_000 + turn * 2400 + 1200 + DELAY, 42_400.0);
        speed_is(&played, 42_000 + turn * 2400 + 1200 + DELAY, if turn % 2 == 0 { 2.0 } else { -2.0 });
    }
    // It lets go at -2 times the normal speed, and goes 240 frames further for each time.
    stands(&played, 68_000, State::Paused, 40_000.0 - 480.0);
    // No hand turns round like this, from one frame to the next. By the rules it gives -48 dB on this trackpad.
    let click = measure::click(&played.sound[41_500..68_000], R);
    assert!(click.db < -45.0, "{:.1} dB at output frame {}", click.db, 41_500 + click.frame);
}

fn two_turns_in_one_block(make: Make) {
    // Two turns in 48 output frames, on a wheel that reports every millisecond.
    let mut plan = sweep(&[press(0, What::Play)], 1, 800);
    plan.wheel = Wheel::JOG;
    plan.hands = (0..60)
        .map(|k| Hand {
            touch: 1,
            at: 800 + k * 8,
            gone: [0.0, 1.0, 2.0, 1.0, 0.0, -1.0][k as usize % 6] / 1000.0,
            on: true,
        })
        .collect();
    for block in [1, 64, 512] {
        same(&plan, &make, block, &format!("blocks of {block}"));
    }
}

fn a_hand_that_stays_still_for_a_minute(make: Make) {
    let track = soft_low_notes(SLOW, 16_000, 0);
    let minute = 60 * u64::from(SLOW);
    let script = Script::new(5000 + minute + 2000)
        .press(0, load(SLOW, &track))
        .press(0, Press::Play)
        .hand(5000, 1, 0.0)
        .hand(5000 + minute, 1, 0.1)
        .release(5200 + minute, 1, 0.1);
    let played = run(&mut *make(SLOW), &script, &Blocks::Same(100));
    // Touched at 4984, and held 40 frames further.
    let still = |n: u64| played.blocks[n as usize / 100 - 1].status;
    for n in [5100, 100_000, 400_000, 5000 + minute] {
        assert_eq!((still(n).state, still(n).position, still(n).hand), (State::Playing, 5024.0, true), "at {n}");
    }
    silent(&played.sound, 5080, 5000 + minute);
    // 0.1 seconds are 800 frames. The release loses 40.
    let end = still(7000 + minute).position;
    assert!((end - (5824.0 + 1800.0 - 40.0)).abs() < 1e-4, "it ends at {end}");
}

fn a_hand_that_trembles_makes_no_click(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
        let mut script = standing(20_000, load(R, &track), 26_000).on_wheel(wheel);
        // Half a millisecond of music to and fro, 10 times a second.
        let every = if wheel == Wheel::JOG { 48 } else { 384 };
        for k in (0..24_000).step_by(every) {
            script = script.hand(22_000 + k, 1, 0.0005 * (std::f64::consts::TAU * 10.0 * seconds(k as f64)).sin());
        }
        let sound = play(make, &script).sound;
        let click = measure::click(&sound[21_500..], R);
        assert!(click.db < -80.0, "{wheel:?}: {:.1} dB at output frame {}", click.db, 21_500 + click.frame);
    }
}

fn another_wheel_right_after_the_hand(make: Make) {
    let mut deck = ByHand::new(make);
    deck.press(0, load(R, &soft_low_notes(R, 48_000, 0)));
    deck.deck.set_wheel(Wheel::JOG);
    for k in 0..=20 {
        deck.hand(1000 + k * 48, 1, seconds(48.0) * k as f64 * 5.0);
    }
    deck.release(2040, 1, seconds(4800.0));
    // On this wheel it rests after 360 frames. The next one looks back 1296, and must not find that movement again.
    deck.render_to(1960 + 362);
    deck.place_is(4800.0);
    deck.deck.set_wheel(EASY);
    deck.hand(1960 + 363, 2, 0.0);
    for n in [2400, 2800, 3300, 5000] {
        deck.render_to(n);
        deck.place_is(4800.0);
    }
    deck.hand(6000, 2, 0.01);
    deck.render_to(6000 + REST);
    deck.place_is(5280.0);
}

fn a_hand_on_an_empty_deck(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The hand is already there when the first track comes. Rule 68: it is forgotten until the next touch.
    let script = steady(Script::new(30_000), 1, 100, 4800, 480, 0.0, 1.0).press(2000, load(R, &track));
    let script = script.release(6000, 1, 0.1).press(8000, Press::Play).hand(12_000, 2, 0.0);
    let played = play(make, &script);
    silent(&played.sound, 0, 8000);
    stands(&played, 2001, State::Paused, 0.0);
    stands(&played, 7900, State::Paused, 0.0);
    place_is(&played, 12_000, 3904.0);
    place_is(&played, 20_000, 4144.0);
}

fn reports_handed_over_early_or_just_in_time_sound_the_same(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let script = playing(load(R, &track), 20_000).on_wheel(EASY);
    let script = steady(script, 1, 5000, 9600, 480, 0.0, -0.4).release(15_000, 1, -0.08);
    let right = play(make, &script).sound;
    for blocks in [Blocks::Same(64), Blocks::Same(127), Blocks::Same(4096), Blocks::Cycle(vec![0, 1, 700, 33])] {
        assert!(run(&mut *make(R), &script, &blocks).sound == right, "{blocks:?}");
    }
    // Everything before the first frame.
    let mut deck = ByHand::new(make);
    for press in &script.presses {
        deck.press(press.at, press.press.clone());
    }
    for hand in &script.hands {
        assert!(deck.deck.hand(*hand).is_ok());
    }
    assert!(deck.render_to(20_000) == right, "handed over at the start");
}

fn the_track_rests_at_the_same_moment_whatever_the_numbers(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The hand moved for the last time at 23,018. That it lets go 882 frames later changes nothing.
    for (first, second, third) in [
        (0.25, 0.125, -0.0625),
        // The same with numbers whose sum can't be written down exactly.
        (0.016_370_744_600_319_304, -0.000_261_071_784_794_330_63, -0.007_247_853_773_839_3),
    ] {
        let script = Script::new(26_000)
            .press(0, load(R, &track))
            .hand(3060, 1, first)
            .hand(4420, 2, second)
            .hand(23_018, 3, third)
            .release(23_900, 3, third);
        let played = play(make, &script);
        hand_is(&played, 23_018 + REST - 1, true);
        hand_is(&played, 23_018 + REST + 2, false);
    }
}

fn a_tempo_move_after_the_release_does_not_keep_the_hand_on(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    let hands = |script: Script| script.hand(5000, 1, 0.0).hand(6000, 1, 0.01).release(6800, 1, 0.01);
    // The release has one part, and is over at 7280. The path rests at 7344, in the middle of the move.
    let wheel = Wheel { gap: 16.0, smooth: 12.0 };
    let script = hands(playing(load(R, &track), 12_000).on_wheel(wheel)).press(7300, Press::Tempo(0.08));
    let played = play(make, &script);
    hand_is(&played, 7343, true);
    hand_is(&played, 7346, false);
    speed_is(&played, 7540, 1.04);
    speed_is(&played, 7780, 1.08);
}

fn cue_before_the_start_finds_the_same_beat_now_and_a_moment_ago(make: Make) {
    let mut plan = sweep(&[press(0, What::Quantize(true)), press(0, What::Play)], 1, 800);
    plan.tracks[0].beats = vec![100.0, 1100.0, 2100.0];
    // The hand lets go 860 frames before the start, and the deck plays on towards it. Then the hand comes back.
    plan.hands = vec![
        Hand { touch: 1, at: 800, gone: 0.0, on: true },
        Hand { touch: 1, at: 850, gone: -0.21, on: true },
        Hand { touch: 1, at: 900, gone: -0.21, on: false },
        Hand { touch: 2, at: 1400, gone: 0.0, on: true },
    ];
    for heard in [1500, 1499, 1420, 1390, 1300] {
        let mut plan = plan.clone();
        plan.presses.push(PressPlan { what: What::CueDown, at: 1500, heard });
        plan.frames = 1600;
        let status = record(&plan, &make, &Blocks::Same(1)).blocks[1550].status;
        // The nearest frame inside is 0, and the first beat is less than half a gap away.
        assert_eq!((status.position, status.cue), (0.0, 100), "heard at {heard}");
    }
}

fn letting_go_in_full_movement_makes_no_click(make: Make) {
    let track = soft_low_notes(R, 100_000, 0);
    for (wheel, every) in [(Wheel::TRACKPAD, 480), (Wheel::JOG, 48)] {
        for plays in [false, true] {
            for speed in [-2.0, -1.0, 0.5, 1.0, 1.5, 2.0] {
                let begin =
                    if plays { playing(load(R, &track), 48_000) } else { standing(25_000, load(R, &track), 22_000) };
                // The hand takes 100 ms to get to its speed, and then moves on for 200.
                let gone = |k: u64| {
                    let x = (k as f64 / 4800.0).min(1.0);
                    let begins = 4800.0 * (2.5 * x.powi(4) - 3.0 * x.powi(5) + x.powi(6));
                    speed * seconds(begins + (k as f64 - 4800.0).max(0.0))
                };
                let hands = (0..14_400).step_by(every);
                let script = hands.fold(begin.on_wheel(wheel), |script, k| script.hand(30_000 + k, 1, gone(k)));
                let sound = play(make, &script.release(44_400, 1, gone(14_400))).sound;
                let click = measure::click(&sound[43_800..], R);
                // One of the rare cases: backwards faster than normal speed, the track turns round in the middle of the glide.
                let limit = if plays && speed < -1.0 { -70.0 } else { -80.0 };
                assert!(
                    click.db < limit,
                    "every {every}, {speed} times, plays {plays}: {:.1} dB at {}",
                    click.db,
                    43_800 + click.frame
                );
            }
        }
    }
}

fn a_pause_right_after_a_short_touch_goes_to_the_place_that_was_heard(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // The hand taps the wheel for 10 ms. The deck pauses 25 ms after the tap began, and the owner heard it 5 ms before.
    let script = playing(load(R, &track), 14_000).hand(10_000, 1, 0.0).release(10_480, 1, 0.0);
    let played = play(make, &script.press_heard(11_200, 9760, Press::Play));
    stands(&played, 11_201, State::Paused, 9664.0);
}

/// A track of which nothing is decoded before `from`.
fn late(from: u64, presses: &[PressPlan], hands: Vec<Hand>) -> Plan {
    let track = TrackPlan { grows: vec![(from, 48_000)], ..TrackPlan::whole(R, 48_000) };
    let presses = [&[press(0, What::Load(0)), press(0, What::Play)], presses].concat();
    Plan { rate: R, wheel: EASY, tracks: vec![track], presses, hands, frames: 4000, locks: false, card: None }
}

fn a_pause_right_after_the_decoder_came_back_falls_from_full_volume(make: Make) {
    // The start still waits when the hand comes and goes. The sound rises from 2560 on, and is there at 2656.
    for gone in [0.0, 0.000_26] {
        let hands = vec![Hand { touch: 1, at: 906, gone, on: true }, Hand { touch: 1, at: 1361, gone, on: false }];
        for block in [1, 512] {
            let sound =
                |presses: &[PressPlan]| record(&late(2560, presses, hands.clone()), &make, &Blocks::Same(block)).sound;
            let plain = sound(&[]);
            for (at, heard) in [(2656, 2656), (2661, 2661), (2661, 2539), (2700, 2560), (3000, 2400)] {
                // Rule 5: at its first frame, the fall takes nothing away.
                let [left, right] = plain[at as usize].map(f64::from);
                let pause = PressPlan { what: What::Play, at, heard };
                close(sound(&[pause])[at as usize], [left, right], 1e-4, at);
            }
        }
    }
}

fn cue_in_a_hole_of_the_decoder_stays_silent_when_the_track_comes(make: Make) {
    let hands = vec![Hand { touch: 1, at: 100, gone: 0.0, on: true }, Hand { touch: 1, at: 200, gone: 0.0, on: false }];
    // Something would sound if the fall of a sound that wasn't there were heard. The track comes 5 ms after the press.
    for at in [400, 681, 1000, 1760] {
        let plan = late(at + 240, &[press(at, What::CueDown)], hands.clone());
        silent(&record(&plan, &make, &Blocks::Same(1)).sound, 0, 4000);
    }
}

fn the_sound_rises_over_2_ms_when_the_track_arrives_under_the_hand(make: Make) {
    // The hand moves a playing deck at normal speed into the part that isn't decoded, which comes at 19,000.
    let hands: Vec<Hand> =
        (0..40).map(|k| Hand { touch: 1, at: 2000 + k * 480, gone: seconds(480.0) * k as f64, on: true }).collect();
    let track = |grows| TrackPlan { grows, ..TrackPlan::whole(R, 60_000) };
    let sound = |grows| {
        let presses = vec![press(0, What::Load(0)), press(0, What::Play)];
        let (tracks, hands) = (vec![track(grows)], hands.clone());
        let plan = Plan { rate: R, wheel: EASY, tracks, presses, hands, frames: 20_500, locks: false, card: None };
        record(&plan, &make, &Blocks::Same(1)).sound
    };
    let whole = sound(vec![]);
    let late = sound(vec![(0, CHUNK), (19_000, 60_000)]);
    // The place is 1280 behind the output frame. The hole begins at frame 16,384.
    silent(&late, 17_700, 19_000);
    for n in 19_000..20_400 {
        let wanted = whole[n as usize].map(|side| f64::from(side) * up(n - 19_000));
        close(late[n as usize], wanted, 2e-4, n);
    }
}

fn a_new_track_while_the_old_one_still_arrives_goes_on_with_its_rise(make: Make) {
    // As above, but another track is loaded in the middle of the rise. The hand has a steady speed, so rule 64 alone
    // changes the volume.
    let hands: Vec<Hand> =
        (0..40).map(|k| Hand { touch: 1, at: 2000 + k * 480, gone: seconds(480.0) * k as f64, on: true }).collect();
    let sound = |grows, loads: &[u64]| {
        let mut presses = vec![press(0, What::Load(0)), press(0, What::Play)];
        presses.extend(loads.iter().map(|at| press(*at, What::Load(1))));
        let tracks = vec![TrackPlan { grows, ..TrackPlan::whole(R, 60_000) }, TrackPlan::whole(R, 1000)];
        let plan = Plan {
            rate: R,
            wheel: EASY,
            tracks,
            presses,
            hands: hands.clone(),
            frames: 20_500,
            locks: false,
            card: None,
        };
        record(&plan, &make, &Blocks::Same(1)).sound
    };
    let whole = sound(vec![], &[]);
    let late = sound(vec![(0, CHUNK), (19_000, 60_000)], &[19_048]);
    for k in 0..480 {
        let volume = goes_on(up(47), up(48), k) * down(k);
        let n = 19_048 + k;
        close(late[n as usize], whole[n as usize].map(|side| f64::from(side) * volume), 2e-4, n);
    }
    silent(&late, 19_528, 20_500);
}

fn a_scratch_with_slow_reports_stays_near_the_hand(make: Make) {
    let track = soft_low_notes(R, 48_000, 0);
    // 60 ms of music each way, 4 times a second, with a report every 16.7 ms.
    let gone = |t: f64| 0.03 * (1.0 - (std::f64::consts::TAU * 4.0 * t / f64::from(R)).cos());
    let mut script = standing(10_000, load(R, &track), 60_000).on_wheel(Wheel::TRACKPAD);
    for k in 0..60 {
        let at = (f64::from(k) * 801.6).round();
        script = script.hand(12_000 + at as u64, 1, gone(at));
    }
    let played = play(make, &script);
    let far = |n: u64| {
        (before(&played, n).position - 10_000.0 - 48_000.0 * gone((n - 12_000) as f64 - delay(Wheel::TRACKPAD))).abs()
    };
    let furthest = (14_000..58_000).map(far).fold(0.0, f64::max);
    println!("{:.2} ms of music from the hand at most", furthest / 48.0);
    assert!(furthest < 48.0, "{:.2} ms of music from the hand", furthest / 48.0);
}

/// The hand gets faster in 12 ms, and runs into the part that isn't decoded.
fn a_fast_scratch_into_what_is_not_decoded_makes_no_click(make: Make) {
    let frames = soft_low_notes(R, 60_000, 0);
    for (wheel, every) in [(Wheel::TRACKPAD, 384), (Wheel::JOG, 48)] {
        for speed in [2.0, 4.0, 7.5] {
            // At normal speed for 4800 frames, then ever faster for 576.
            let gone = |k: u64| {
                let after = k.saturating_sub(4800) as f64;
                let x = (after / 576.0).min(1.0);
                let more = 576.0 * (2.5 * x.powi(4) - 3.0 * x.powi(5) + x.powi(6)) + (after - 576.0).max(0.0);
                seconds(k as f64 + (speed - 1.0) * more)
            };
            let (mut writer, track) = Track::new(R, Some(60_000));
            assert!(writer.push(&frames[..CHUNK]).is_ok());
            let begin = standing(1000, load_track(track, deck_core::Beats::default()), 20_000).on_wheel(wheel);
            let script = (0..16_000).step_by(every).fold(begin, |script, k| script.hand(3000 + k, 1, gone(k)));
            let sound = play(make, &script).sound;
            // The hand is at the hole then, and it is heard up to 24 ms later. So the piece that is measured ends in
            // silence, as it must with notes this high. It begins while the hand moves at normal speed.
            let hole = (0..16_000).find(|k| gone(*k) >= seconds((CHUNK - 1000) as f64)).unwrap_or(16_000);
            let ends = 3000 + hole + 2000;
            silent(&sound, ends - 800, ends);
            let click = measure::click(&sound[5400..ends as usize], R);
            println!("{speed} times, a report every {every} frames: {:.1} dB", click.db);
            assert!(click.db < -80.0, "{speed} times, a report every {every} frames: {:.1} dB", click.db);
            drop(writer);
        }
    }
}

// From here on, only the real deck: loops, another sound card, and more frames than the reference deck can count.

#[test]
fn an_hour_of_touches_adds_up_exactly() {
    let piece = soft_low_notes(SLOW, CHUNK * 4, 0);
    let track = Track::repeating(SLOW, &piece, 600);
    let second = u64::from(SLOW);
    let mut script =
        Script::new(3601 * second).press(0, load_track(track, deck_core::Beats::default())).press(0, Press::Play);
    let (mut held, mut moved) = (0, 0.0);
    for i in 1..=3600 {
        // Each touch lasts another time, and goes another way: a tenth of a second at most, with no round numbers.
        // The hand is still for a quarter of the touch before it lets go, so it doesn't glide.
        let (at, lasts) = (i * second, 1200 + (i * 37) % 3000);
        let way = 0.1 * (i as f64 * 0.7).sin();
        for k in 0..=3 {
            script = script.hand(at + k * lasts / 4, i, way * k as f64 / 3.0);
        }
        script = script.release(at + lasts, i, way);
        held += lasts;
        moved += way * f64::from(SLOW);
    }
    let mut deck = engine(SLOW);
    let played = run(&mut *deck, &script, &Blocks::Same(512));
    let end = played.blocks.last().expect("an hour has blocks").status;
    let wanted = (3601 * second - 16 - held) as f64 + moved;
    assert!((end.position - wanted).abs() < 1e-3, "after an hour it is at {}, and not at {wanted}", end.position);
    assert!(!end.hand);
}

/// Such small numbers are far below -400 dB, and a processor calculates them very slowly.
#[test]
fn nothing_is_too_small_to_be_calculated_fast() {
    let track = soft_low_notes(SLOW, 60_000, 0);
    let script = Script::new(5000)
        .press(0, load(SLOW, &track))
        .hand(1247, 2, 0.101_120_451_699_090_81)
        .hand(1757, 3, 0.0)
        .release(1843, 3, 0.005_702_477_768_447_716)
        .hand(3033, 5, -0.029_737_818_104_436_157)
        .release(3089, 5, -0.029_737_818_104_436_157);
    let sound = run(&mut *engine(SLOW), &script, &Blocks::Same(64)).sound;
    let small = sound.iter().flatten().filter(|side| side.is_subnormal()).count();
    assert_eq!(small, 0, "{small} numbers are too small");
}

#[test]
fn a_quick_push_sounds_the_same_in_every_block() {
    let track = soft_low_notes(R, 48_000, 0);
    let script = Script::new(13_000).on_wheel(Wheel::JOG).press(0, load(R, &track)).hand(12_528, 1, 0.03);
    let right = run(&mut *engine(R), &script, &Blocks::Same(256)).sound;
    for block in [1, 64, 127, 512] {
        let sound = run(&mut *engine(R), &script, &Blocks::Same(block)).sound;
        assert_eq!(measure::first_difference(&right, &sound, 0.0), None, "in blocks of {block}");
    }
}

#[test]
fn loop_buttons_at_the_same_frame_as_a_touch_or_a_release() {
    let track = soft_low_notes(R, 96_000, 0);
    // The touch comes at 9904, and the release leaves 10,144.
    let script = || playing(load(R, &track), 30_000).hand(10_000, 1, 0.0).release(14_000, 1, 0.0);
    let plain = play(engine, &script());

    // A press comes before a hand of the same frame.
    let at_touch = play(engine, &script().press(10_000, Press::LoopIn));
    assert_eq!(before(&at_touch, 10_001).mark, Some(9904));
    assert!(at_touch.sound == plain.sound, "Loop in is heard");
    let at_release = play(engine, &script().press(14_000, Press::LoopIn));
    assert_eq!(before(&at_release, 14_001).mark, Some(10_144));
    assert!(at_release.sound == plain.sound, "Loop in is heard");

    // The loop ends exactly where the hand lets go, so it is off again at once.
    let out = play(engine, &script().press(5096, Press::LoopIn).press(14_000, Press::LoopOut));
    let status = before(&out, 14_002 + REST);
    assert_eq!((status.looping, status.mark), (None, None));
    place_is(&out, 20_000, 10_144.0 + 6000.0 - 240.0);

    // An Exit at the frame of the release: the loop is off before anyone looks at it.
    let exit = script().press(5096, Press::LoopIn).press(9096, Press::LoopOut).press(14_000, Press::LoopExit);
    let exit = play(engine, &exit);
    assert_eq!(before(&exit, 13_999).looping, Some(Loop { start: 5000, length: 4000.0 }));
    let status = before(&exit, 14_001);
    assert_eq!((status.looping, status.mark), (None, None));
}

#[test]
fn another_card_drops_a_sound_that_falls_under_the_hand() {
    // Rule 26: the old card is already silent. The hand comes at 10,000, and the new track while the volume still changes.
    for (rate, k) in [(44_100, 0), (R, 100), (96_000, 300)] {
        let mut deck = ByHand::new(engine);
        deck.press(0, load(R, &soft_low_notes(R, 48_000, 0)));
        deck.press(0, Press::Play);
        deck.hand(10_000, 1, 0.0);
        deck.press(10_288, load(R, &soft_low_notes(R, 1000, 0)));
        deck.render_to(10_289 + k);
        deck.deck.set_rate(rate);
        let sound = deck.render_to(12_000);
        silent(&sound, 0, sound.len() as u64);
    }
}

#[test]
fn another_card_at_each_moment_of_a_scratch() {
    let track = soft_low_notes(R, 96_000, 0);
    for rate in [44_100, 48_000, 96_000] {
        for k in (0..6000).step_by(250) {
            let mut deck = ByHand::new(engine);
            deck.press(0, load(R, &track));
            deck.press(0, Press::Play);
            deck.render_to(10_000 + k);
            for (at, gone) in [(10_000, 0.0), (10_400, 0.01), (10_800, 0.03)] {
                deck.hand(at, 1, gone);
            }
            deck.deck.set_rate(rate);
            deck.render_to(10_000 + k + 200);
            deck.release(10_200 + k, 1, 0.03);
            let sound = deck.render_to(30_000);
            assert!(sound.iter().flatten().all(|side| side.is_finite() && side.abs() < 2.0));
            let status = deck.deck.status();
            assert_eq!((status.state, status.hand), (State::Playing, false), "{rate} Hz, {k} frames after the touch");
            // The reports counted before the card changed: 9904 + k where the hand came, and 1440 that it moved. How far
            // the deck slowed down by itself before the change is open: from 0 to 240. The rest is 48,000 a second. How fast
            // a hand is whose reports count all at once is open too. So the deck's own speed can come back in two parts
            // (rule 59), which makes it up to 1056 frames later.
            let after = (30_000 - 10_200 - k) as f64 * f64::from(R) / f64::from(rate);
            let least = 9904.0 + k as f64 + 1440.0 + after - 241.0 - 1056.0;
            let far = status.position - least;
            assert!((-1.0..=1756.0).contains(&far), "{rate} Hz, {k} frames after the touch: {far} from the least");
        }
    }
}
