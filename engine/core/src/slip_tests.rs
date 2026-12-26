//! Loop sizes, beat jumps and slip on the whole deck, where they meet a hand that has just left (rules 69 to 93 of
//! `engine/SPEC.md`). The files that they are in have no tests of their own, because each of them needs the deck.

use crate::{Beats, CHUNK, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, Status, Track, Wheel};
use std::sync::Arc;

const RATE: u32 = 48_000;
/// At 600 beats a minute.
const BEAT: f64 = 4800.0;

/// A low note. From one frame to the next it moves by less than 0.004.
fn note(len: usize) -> Vec<Frame> {
    let turn = std::f64::consts::TAU * 60.0 / f64::from(RATE);
    (0..len).map(|i| [(0.5 * (i as f64 * turn).sin()) as f32; 2]).collect()
}

fn on_beats(track: Arc<Track>) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(Beats::steady(600.0, 0.0, RATE, 200_000)) })
}

/// Plays a track from output frame 0 on. `status[n]` is the status just before output frame `n`. The sound must be the same in
/// big blocks.
fn play(
    track: &Arc<Track>,
    presses: &[(u64, Press)],
    hands: &[(u64, u64, f64, bool)],
    frames: usize,
) -> (Vec<Frame>, Vec<Status>) {
    let run = |size: usize| {
        let mut deck = Engine::new(RATE);
        let all = [(0, on_beats(track.clone())), (0, Press::Play)].into_iter().chain(presses.iter().cloned());
        for (at, press) in all {
            deck.press(Stamped { press, at, heard: at }).unwrap();
        }
        for &(at, touch, gone, on) in hands {
            deck.hand(Hand { touch, at, gone, on }).unwrap();
        }
        let (mut sound, mut status) = (vec![SILENCE; frames], vec![deck.status()]);
        for block in sound.chunks_mut(size) {
            deck.render(block);
            status.push(deck.status());
        }
        (sound, status)
    };
    let (sound, status) = run(1);
    assert!(sound == run(512).0, "big blocks sound different");
    (sound, status)
}

fn biggest_step(sound: &[Frame]) -> f32 {
    sound.windows(2).map(|two| (two[1][0] - two[0][0]).abs()).fold(0.0, f32::max)
}

/// A hand that touches at 10,000 and leaves at 12,000. The track follows it for a moment longer.
const STILL_HAND: [(u64, u64, f64, bool); 2] = [(10_000, 1, 0.0, true), (12_000, 1, 0.0, false)];

#[test]
fn a_beat_jump_in_the_glide_after_a_hand_counts_at_once() {
    let track = Track::from_frames(RATE, &note(100_000));
    let (_, plain) = play(&track, &[], &STILL_HAND, 20_000);
    let (sound, jumped) = play(&track, &[(12_050, Press::Jump(2.0))], &STILL_HAND, 20_000);
    assert!(plain[12_051].hand);
    assert_eq!(plain[12_050].position, jumped[12_050].position);
    for n in [12_051, 12_300, 13_000, 20_000] {
        let gone = jumped[n].position - plain[n].position;
        assert!((gone - 2.0 * BEAT).abs() < 1e-6, "{gone} at {n}");
    }
    assert!(biggest_step(&sound) < 0.02, "{}", biggest_step(&sound));
    // Under the hand itself it does nothing (rule 80).
    let (_, held) = play(&track, &[(11_999, Press::Jump(2.0))], &STILL_HAND, 20_000);
    assert_eq!(held[20_000].position, plain[20_000].position);
}

/// Rules 63 and 80: a hand can leave the deck before the track. A jump counts from there, and not from the first frame.
#[test]
fn a_beat_jump_from_before_the_track_counts_from_the_real_place() {
    let track = Track::from_frames(RATE, &note(100_000));
    // Half a second back, so the track stands about 14,000 frames before its beginning.
    let hands = [(10_000, 1, 0.0, true), (11_000, 1, -0.5, true), (14_000, 1, -0.5, false)];
    let (_, plain) = play(&track, &[], &hands, 40_000);
    assert!(!plain[17_000].hand && plain[17_000].position == 0.0 && plain[40_000].position > 9_000.0);
    // Two beats are too few to come into the track.
    let (_, early) = play(&track, &[(17_000, Press::Jump(2.0))], &hands, 40_000);
    assert_eq!(early[40_000].position, plain[40_000].position);
    let (_, later) = play(&track, &[(22_000, Press::Jump(2.0))], &hands, 40_000);
    assert_eq!(later[40_000].position, plain[40_000].position + 2.0 * BEAT);
}

/// Rule 81: the old sound falls in its blend, and doesn't stop at once.
#[test]
fn a_beat_jump_in_the_glide_to_a_part_that_is_not_decoded_makes_no_click() {
    let (mut writer, track) = Track::new(RATE, None);
    writer.push(&note(2 * CHUNK)).unwrap();
    let (sound, status) = play(&track, &[(12_050, Press::Jump(8.0))], &STILL_HAND, 20_000);
    assert!(status[12_051].position > 45_000.0 && status[20_000].position > 52_000.0);
    assert!(status[20_000].missing > 7_000, "{}", status[20_000].missing);
    assert!(biggest_step(&sound) < 0.02, "{}", biggest_step(&sound));
    assert!(sound[12_300..].iter().all(|frame| *frame == SILENCE));
}

/// Rules 69 and 76: the loop is shorter at once, and the deck goes back into it when it no longer follows the hand.
#[test]
fn a_loop_can_be_halved_in_the_glide_after_a_hand() {
    let track = Track::from_frames(RATE, &note(100_000));
    let presses = [(5_000, Press::LoopBeats(2.0)), (12_050, Press::LoopHalve)];
    let (_, status) = play(&track, &presses, &STILL_HAND, 30_000);
    let on = |n: usize| status[n].looping.unwrap();
    assert_eq!((on(12_050).length, on(12_051).length), (2.0 * BEAT, BEAT));
    let end = on(12_051).end();
    assert!(status[12_051].hand && status[12_051].position > end - BEAT && status[12_051].position >= 9_904.0);
    for (n, status) in status.iter().enumerate().skip(15_000) {
        assert!((end - BEAT - 1.0..end).contains(&status.position), "{} at {n}", status.position);
    }
}

/// Rules 24 and 81: a jump into a part that isn't decoded, and back while the old sound still falls. The fall is finished first,
/// so the same sound is never there twice.
#[test]
fn a_jump_into_a_hole_and_back_at_once_is_never_too_loud() {
    let (mut writer, track) = Track::new(RATE, None);
    writer.push(&vec![[0.5; 2]; 40_000]).unwrap();
    for later in [1, 24, 48, 96, 200, 239, 240, 300] {
        let presses = [(12_000, Press::Jump(8.0)), (12_000 + later, Press::Jump(-8.0))];
        let (sound, _) = play(&track, &presses, &[], 14_000);
        let loudest = sound.iter().map(|frame| frame[0]).fold(0.0, f32::max);
        assert!(loudest < 0.501, "back after {later} frames: {loudest}");
        assert!(sound[12_000 + later as usize + 340][0] > 0.499, "back after {later} frames");
    }
}

/// Rules 23 and 91: the sound of a hand that has left goes on from its own track, also when another track comes, and the one
/// before was still falling.
#[test]
fn two_loads_after_a_hand_in_slip_never_mix_up_the_tracks() {
    let [up, down] = [0.5, -0.5].map(|level| Track::from_frames(RATE, &vec![[level; 2]; 60_000]));
    let presses =
        [(12_000, on_beats(up.clone())), (12_000, Press::Slip(true)), (12_000, Press::Play), (12_250, on_beats(down))];
    let (sound, _) = play(&up, &presses, &[(12_200, 1, 0.0, true), (12_210, 1, 0.0, false)], 20_000);
    assert!(sound[12_260][0] > 0.1, "{:?}", sound[12_260]);
    // Next to its first frame, a filter can swing a little under 0.
    let lowest = sound.iter().map(|frame| frame[0]).fold(0.0, f32::min);
    assert!(lowest > -0.05, "{lowest}");
}

/// Rule 72: ten quick returns make one more blend at most.
#[test]
fn quick_hands_in_slip_make_one_more_blend_at_most() {
    let track = Track::from_frames(RATE, &note(100_000));
    let mut hands = vec![(20_000, 1, 0.0, true), (30_000, 1, 0.0, false)];
    for touch in 2..12 {
        let at = 30_000 + 20 * (touch - 1);
        hands.extend([(at, touch, 0.0, true), (at + 10, touch, 0.0, false)]);
    }
    let (sound, status) = play(&track, &[(100, Press::Slip(true))], &hands, 40_000);
    let (straight, _) = play(&track, &[], &[], 40_000);
    assert_eq!(status[30_300].position, 30_300.0 - 96.0);
    assert!(sound[30_480..] == straight[30_480..]);
    assert!(biggest_step(&sound) < 0.02, "{}", biggest_step(&sound));
}

/// Rule 88: in a pause, a new tempo moves the ghost at once, and Play goes back to it.
#[test]
fn the_ghost_takes_the_tempo_in_a_pause() {
    let track = Track::from_frames(RATE, &note(100_000));
    let presses = [(100, Press::Slip(true)), (20_000, Press::Play), (20_000, Press::Tempo(0.1)), (40_000, Press::Play)];
    let (_, status) = play(&track, &presses, &[], 50_000);
    assert_eq!((status[30_000].position, status[20_000].ghost), (19_904.0, None));
    let [ghost, back] = [status[40_000].ghost.unwrap(), status[45_000].position];
    // The speed needs 480 frames to get there.
    assert!((ghost - (19_904.0 + 1.1 * 20_000.0 - 0.1 * 240.0)).abs() < 0.2, "{ghost}");
    assert!((back - ghost - 1.1 * 5_000.0).abs() < 1e-3, "{back} after {ghost}");
    assert_eq!(status[40_001].ghost, None);
}

/// Rules 73 and 80: a jump in the 2 ms of a start takes the starting point along, once, also when a hand has just left.
#[test]
fn a_beat_jump_in_the_start_moves_the_starting_point_once() {
    let track = Track::from_frames(RATE, &note(100_000));
    let pause_at = |hands: &[(u64, u64, f64, bool)], heard: u64| {
        let mut deck = Engine::new(RATE);
        for (at, heard, press) in
            [(0, 0, on_beats(track.clone())), (0, 0, Press::Play), (70, 30, Press::Jump(2.0)), (80, heard, Press::Play)]
        {
            deck.press(Stamped { press, at, heard }).unwrap();
        }
        for &(at, touch, gone, on) in hands {
            deck.hand(Hand { touch, at, gone, on }).unwrap();
        }
        deck.render(&mut [SILENCE; 5_000]);
        deck.status().position
    };
    // Heard before and after the moment at which the jump was heard.
    for heard in [20, 60] {
        assert_eq!(pause_at(&[], heard), 2.0 * BEAT, "heard at {heard}, without a hand");
        let hand = [(40, 1, 0.0, true), (50, 1, 0.0, false)];
        assert_eq!(pause_at(&hand, heard), 2.0 * BEAT, "heard at {heard}, after a hand");
    }
}

/// A hand that touches at 10,000, moves at `speed`, and lets go at [`LET_GO`] while it moves. The speed of the deck comes back
/// in two parts then (rule 59), and the second one goes on until 1,776 frames after the release.
fn moving_hand(speed: f64) -> Vec<(u64, u64, f64, bool)> {
    (10_000..=LET_GO).step_by(400).map(|at| (at, 1, speed * (at - 10_000) as f64 / 48_000.0, at < LET_GO)).collect()
}

const LET_GO: u64 = 14_000;

/// The speeds of a hand for which the first part is everything, half of it, or nothing.
const SPEEDS: [f64; 5] = [0.0, 0.5, 1.0, -0.5, 3.0];

/// Rules 59 and 88: the ghost goes on with both parts of a release, whenever the next hand comes. So it is always where the
/// deck would be without that hand, and the deck comes back to there.
#[test]
fn the_ghost_goes_on_with_both_parts_of_a_release() {
    let track = Track::from_frames(RATE, &note(100_000));
    for speed in SPEEDS {
        let hands = moving_hand(speed);
        // A new tempo waits for the end of the release (rule 65), in the ghost too.
        let presses = [(LET_GO + 5, Press::Slip(true)), (LET_GO + 100, Press::Tempo(0.08))];
        let (_, plain) = play(&track, &presses, &hands, 20_000);
        // Before the second part, at its first frame, in it, and just before it is over. The last hand comes and goes at one
        // frame.
        for (touch, release) in [(10, 3_000), (300, 400), (816, 1_500), (1_300, 1_400), (1_770, 1_900), (1_000, 1_000)]
        {
            let label = format!("a hand at {speed}, and another one from {touch} to {release}");
            let next = [(LET_GO + touch, 2, 0.0, true), (LET_GO + release, 2, 0.02, false)];
            let hands: Vec<_> = hands.iter().copied().chain(next).collect();
            let (sound, status) = play(&track, &presses, &hands, 20_000);
            for n in (LET_GO + touch + 1) as usize..=20_000 {
                let (place, wanted) = (status[n].ghost.unwrap_or(status[n].position), plain[n].position);
                assert!((place - wanted).abs() < 1e-6, "{label}: {place} for {wanted} at {n}");
                assert_eq!(status[n].ghost.is_some(), n as u64 <= LET_GO + release, "{label}: {n}");
            }
            assert_eq!(status[20_000].speed, 1.08, "{label}");
            assert!(biggest_step(&sound) < 0.03, "{label}: {}", biggest_step(&sound));
        }
    }
}

/// Rule 91: in slip, a hand that still moves when it lets go gives nothing over. The deck is at full speed at once, as if no
/// hand had come.
#[test]
fn a_return_from_a_hand_that_moves_has_no_two_parts() {
    let track = Track::from_frames(RATE, &note(100_000));
    let presses = [(100, Press::Slip(true)), (LET_GO + 300, Press::Tempo(0.08))];
    let (_, plain) = play(&track, &presses, &[], 20_000);
    for speed in SPEEDS {
        let (sound, status) = play(&track, &presses, &moving_hand(speed), 20_000);
        for n in LET_GO as usize + 1..=20_000 {
            assert!((status[n].position - plain[n].position).abs() < 1e-6, "{speed} at {n}: {}", status[n].position);
            assert_eq!((status[n].speed, status[n].hand), (plain[n].speed, false), "{speed} at {n}");
        }
        assert!(biggest_step(&sound) < 0.03, "{speed}: {}", biggest_step(&sound));
    }
}

/// Rules 59 and 78: a beat jump in either part of a release moves the deck by the beats, and the release goes on.
#[test]
fn a_beat_jump_in_both_parts_of_a_release_counts_at_once() {
    let track = Track::from_frames(RATE, &note(100_000));
    for speed in SPEEDS {
        let hands = moving_hand(speed);
        let (_, plain) = play(&track, &[], &hands, 20_000);
        for at in [50, 700, 816, 1_300, 1_775] {
            let (_, jumped) = play(&track, &[(LET_GO + at, Press::Jump(2.0))], &hands, 20_000);
            for n in (LET_GO + at + 1) as usize..=20_000 {
                let gone = jumped[n].position - plain[n].position;
                assert!((gone - 2.0 * BEAT).abs() < 1e-6, "{speed}, jump at {at}: {gone} at {n}");
                assert!((jumped[n].speed - plain[n].speed).abs() < 1e-9, "{speed}, jump at {at}: speed at {n}");
            }
        }
    }
}

/// Rule 76: a new size comes 340 frames before the next lap, so its blend goes straight to that lap and is over 100 frames before
/// that begins. From then on the position is on that lap, because only that one sounds. An Exit doesn't go back from there, and
/// after another new size or an Exit, the position isn't on the lap before either.
#[test]
fn after_a_jump_straight_to_a_lap_the_position_is_where_it_sounds() {
    let track = Track::from_frames(RATE, &note(100_000));
    // A loop of 8 beats begins at 0, and the deck is at 100 at the output frame 196. The jump comes in the fourth beat.
    let at = 4 * 4_800 + 96 - 340;
    let sized = [(96, Press::LoopBeats(8.0)), (at, Press::LoopBeats(1.0))];
    let (straight, _) = play(&track, &[], &[], 40_000);
    let (_, alone) = play(&track, &sized, &[], 40_000);
    // The blend is over, and the lap reaches the start 100 frames later. Without another press, rule 32 holds.
    let press = at + 290;
    assert!(alone[press as usize + 1].position > 4_700.0);
    for next in [Press::LoopExit, Press::LoopHalve, Press::LoopDouble] {
        let presses: Vec<_> = sized.iter().cloned().chain([(press, next.clone())]).collect();
        let (sound, status) = play(&track, &presses, &[], 40_000);
        // The lap before the start of the loop is before the track here, so the position is cut to frame 0.
        assert_eq!(status[press as usize + 1].position, 0.0, "{next:?}");
        assert_eq!(status[press as usize + 149].position, 99.0, "{next:?}");
        // The lap that sounds goes on, and nothing goes back. After Halve, the next blend begins at 1,920.
        let from = press as usize + 50;
        assert!(sound[from..from + 1_900] == straight[96..1_996], "{next:?}");
    }
}

/// Rules 11, 80 and 90: Play in the glide after a hand is a start too. Until its starting point is heard, the position stands
/// there, and an Exit in that time takes it along. A hand moves the track at once, but a Pause still finds that point.
#[test]
fn play_in_the_glide_after_a_hand_has_a_starting_point() {
    let track = Track::from_frames(RATE, &note(100_000));
    let begin = [(11_000, Press::Slip(true)), (12_050, Press::Play), (12_100, Press::Play)];
    let with = |more: &[(u64, Press)], hands: &[(u64, u64, f64, bool)]| {
        play(&track, &[&begin[..], more].concat(), &[&STILL_HAND[..], hands].concat(), 20_000)
    };
    let (_, plain) = play(&track, &[], &STILL_HAND, 20_000);
    let from = plain[12_196].position;
    let (sound, status) = with(&[], &[]);
    assert!((12_101..12_196).all(|n| (status[n].position - from).abs() < 1e-6), "{}", status[12_150].position);
    assert!((12_196..20_000).all(|n| (status[n].position - plain[n].position).abs() < 1e-6));
    assert!(biggest_step(&sound) < 0.02, "{}", biggest_step(&sound));
    let paused_at = |status: &[Status]| status[12_300].position;
    let (_, looped) = with(&[(12_120, Press::LoopBeats(1.0)), (12_140, Press::LoopExit), (12_180, Press::Play)], &[]);
    assert_eq!(paused_at(&looped), (from + 0.5).floor());
    let (_, touched) = with(&[(12_180, Press::Play)], &[(12_120, 2, 0.0, true), (12_140, 2, 0.0, false)]);
    assert_eq!(paused_at(&touched), (from + 0.5).floor());
}

/// Rule 91: the glide ends in the blend of a return, and the sound goes on in the same blend.
#[test]
fn a_glide_that_ends_in_the_blend_of_a_return_makes_no_click() {
    let track = Track::from_frames(RATE, &note(100_000));
    let (straight, plain) = play(&track, &[], &STILL_HAND, 20_000);
    for back in [12_400, 12_440, 12_470, 12_479, 12_480] {
        let hands = [&STILL_HAND[..], &[(back - 40, 2, 0.0, true), (back, 2, 0.0, false)]].concat();
        let (sound, status) = play(&track, &[(11_000, Press::Slip(true))], &hands, 20_000);
        assert!(status[12_481..].iter().zip(&plain[12_481..]).all(|(a, b)| a.hand == b.hand), "back at {back}");
        // The blend lasts 5 ms.
        assert!(sound[back as usize + 240..] == straight[back as usize + 240..], "back at {back}");
        assert!(biggest_step(&sound) < 0.02, "{} back at {back}", biggest_step(&sound));
    }
}

/// Rules 86 and 90: a nudge that slows the deck down counts from Play on. With it the end of the loop is 7 ms away, and not 6.
/// So the start rises in the lap that plays, and an Exit at the same frame lets the deck out of the loop from there.
#[test]
fn play_looks_for_the_end_of_the_loop_with_the_nudge() {
    const SLOW: f64 = -0.15;
    let track = Track::from_frames(16_000, &note(10_816));
    let place_after = |play_at: u64| {
        let mut deck = Engine::new(16_000);
        let beats = Arc::new(Beats::steady(800.0, 0.0, 16_000, 10_816));
        let presses = [
            (0, Press::Load(Loaded { track: track.clone(), beats })),
            (0, Press::Play),
            (80, Press::LoopBeats(1.0)),
            (128, Press::Slip(true)),
            (3_000, Press::Play),
            (play_at, Press::Play),
            (play_at, Press::LoopExit),
        ];
        for (at, press) in presses {
            deck.press(Stamped { press, at, heard: at }).unwrap();
        }
        // The edge turns evenly, long before the return and after it.
        for i in 0..60 {
            let gone = SLOW * f64::from(i) * 0.01;
            deck.nudge(crate::Nudge { at: 3_200 + u64::try_from(i).unwrap() * 160, gone }).unwrap();
        }
        let mut before = None;
        for n in 0..play_at + 400 {
            if n == play_at {
                before = deck.status().ghost;
            }
            deck.render(&mut [SILENCE; 1]);
        }
        (before.unwrap(), deck.status().position)
    };
    let mut near = 0;
    // That is around output frame 6403.
    for play_at in 6_380..6_430 {
        let (ghost, position) = place_after(play_at);
        // The loop goes from 48 to 1248. From 100 frames before its end it takes 118 output frames with the nudge.
        if (1_148.0..1_152.0).contains(&ghost) {
            near += 1;
            let gone = position - ghost;
            assert!((gone - 400.0 * (1.0 + SLOW)).abs() < 0.5, "Play at {play_at} from {ghost} came to {position}");
        }
    }
    assert!(near >= 3, "{near}");
}

/// Rules 29 and 76: a new size during the blend of a lap. The end of the old lap is still heard then. An Exit that heard it comes
/// after the first jump of the new size, so it takes that jump back, and the deck goes on from lap 0 of the new count.
#[test]
fn an_exit_that_heard_the_old_lap_after_a_halve_goes_back_to_lap_0() {
    let track = Track::from_frames(RATE, &note(100_000));
    let mut deck = Engine::new(RATE);
    // The loop is 4904 to 9704, and its second lap begins at output frame 9800. The blend begins 480 frames before that. The half
    // loop jumps for the first time at 12,200.
    let presses = [
        (0, 0, on_beats(track)),
        (0, 0, Press::Play),
        (5_000, 5_000, Press::LoopBeats(1.0)),
        (9_400, 9_400, Press::LoopHalve),
        (12_300, 9_700, Press::LoopExit),
    ];
    for (at, heard, press) in presses {
        deck.press(Stamped { press, at, heard }).unwrap();
    }
    for (n, place) in [(9_700, 9_604.0), (12_100, 7_204.0), (12_300, 5_004.0), (12_301, 7_405.0), (20_000, 15_104.0)] {
        while deck.status().frame < n {
            deck.render(&mut [SILENCE; 1]);
        }
        assert_eq!(deck.status().position, place, "at {n}");
    }
}

/// A wheel with long times, and one with short ones.
const SLOW: Wheel = Wheel { gap: 17.0, smooth: 14.0 };
const FAST: Wheel = Wheel::JOG;

/// Plays `track` with a wheel for each touch, told 100 frames before it. Gives the sound, and the status before each frame.
fn play_wheels(
    track: &Arc<Track>,
    presses: &[(u64, Press)],
    hands: &[(u64, u64, f64, bool)],
    wheels: &[(u64, Wheel)],
    frames: u64,
) -> (Vec<Frame>, Vec<Status>) {
    let mut deck = Engine::new(RATE);
    let all = [(0, on_beats(track.clone())), (0, Press::Play)].into_iter().chain(presses.iter().cloned());
    for (at, press) in all {
        deck.press(Stamped { press, at, heard: at }).unwrap();
    }
    let (mut sound, mut status) = (Vec::new(), Vec::new());
    for n in 0..frames {
        for &(_, wheel) in wheels.iter().filter(|(at, _)| at.saturating_sub(100) == n) {
            deck.set_wheel(wheel);
        }
        for &(at, touch, gone, on) in hands.iter().filter(|hand| hand.0 == n) {
            deck.hand(Hand { touch, at, gone, on }).unwrap();
        }
        status.push(deck.status());
        let mut out = [SILENCE; 1];
        deck.render(&mut out);
        sound.push(out[0]);
    }
    (sound, status)
}

/// The reports of a hand that goes at `speed`, one each millisecond.
fn even(touch: u64, from: u64, to: u64, speed: f64) -> Vec<(u64, u64, f64, bool)> {
    (from..to).step_by(48).map(|at| (at, touch, speed * (at - from) as f64 / f64::from(RATE), true)).collect()
}

/// Rules 57a and 88: a glide can hold the ways of two devices. A ghost that goes on alone in the middle of it keeps both, so it
/// is where the deck is when nothing takes it out of the glide.
#[test]
fn the_ghost_keeps_the_hand_of_another_device() {
    let track = Track::from_frames(RATE, &note(200_000));
    for (first, second) in [(SLOW, FAST), (FAST, SLOW)] {
        for lets_go in [false, true] {
            let mut hands = even(1, 10_000, 12_000, 3.0);
            if lets_go {
                hands.push((12_000, 1, 0.125, false));
            }
            hands.extend(even(2, 12_050, 12_250, -1.0));
            hands.push((12_250, 2, -200.0 / 48_000.0, false));
            let wheels = [(0, first), (12_050, second)];
            let slip = (12_260, Press::Slip(true));
            let (_, plain) = play_wheels(&track, std::slice::from_ref(&slip), &hands, &wheels, 20_000);
            let mut held = hands.clone();
            held.extend(even(3, 12_300, 16_000, -2.0));
            let (_, held) = play_wheels(&track, std::slice::from_ref(&slip), &held, &wheels, 20_000);
            let (_, paused) = play_wheels(&track, &[slip, (12_300, Press::Play)], &hands, &wheels, 20_000);
            assert!(plain[12_301].hand && !plain[19_999].hand);
            for (what, other) in [("a hand", held), ("a pause", paused)] {
                for n in 12_301..20_000 {
                    let ghost = other[n].ghost.unwrap();
                    let away = (ghost - plain[n].position).abs();
                    assert!(away < 1e-6, "{first:?}, lets go {lets_go}, {what}: {away} at {n}");
                }
            }
        }
    }
}

/// Rules 57a and 91: a hand lets go in slip while the way of another device still goes to its rest. The old sound falls along
/// both. The track turns once each 2048 frames, so the sound says its place. Where the deck goes back to, it is silent.
#[test]
fn a_sound_that_falls_keeps_the_hand_of_another_device() {
    let turn = |i: usize| std::f64::consts::TAU * i as f64 / 2048.0;
    let frames = (0..200_000).map(|i| if i < 20_000 { SILENCE } else { [turn(i).cos() as f32, turn(i).sin() as f32] });
    let track = Track::from_frames(RATE, &frames.collect::<Vec<_>>());
    let mut hands = even(1, 10_000, 14_000, 4.0);
    // It rests on the wheel for a moment only.
    hands.extend([(14_010, 2, 0.0, true), (14_100, 2, 0.0, false)]);
    let presses = [(0, Press::Slip(true))];
    let (sound, status) = play_wheels(&track, &presses, &hands, &[(0, SLOW), (14_010, FAST)], 20_000);
    assert!(status[14_090].position > 21_000.0 && status[14_110].position < 20_000.0);
    let angle = |frame: Frame| f64::from(frame[1]).atan2(f64::from(frame[0]));
    let steps: Vec<f64> = (14_000..14_480)
        .map(|n| (angle(sound[n + 1]) - angle(sound[n])) / std::f64::consts::TAU)
        .map(|step| (step - step.round()) * 2048.0)
        .collect();
    let loud = (14_000..14_480).take_while(|n| sound[*n][0].hypot(sound[*n][1]) > 0.02).count();
    assert!(loud > 300, "{loud}");
    for (n, two) in steps[..loud - 1].windows(2).enumerate() {
        assert!((two[1] - two[0]).abs() < 0.05, "from {} to {} at {n}", two[0], two[1]);
    }
}

/// Rules 57a and 59: a hand taps the wheel while the way of another device still goes to its rest, and that way is at the speed of
/// the deck. The deck's own speed comes back while the other one goes, however short the times of the second device are.
#[test]
fn a_tap_after_another_device_brings_no_jump_of_the_speed() {
    let track = Track::from_frames(RATE, &note(200_000));
    for first in [SLOW, FAST] {
        for second in [Wheel { gap: 0.5, smooth: 0.0 }, FAST, SLOW] {
            for lets_go in [false, true] {
                let mut hands = even(1, 10_000, 12_000, 1.0);
                if lets_go {
                    hands.push((12_000, 1, 2000.0 / 48_000.0, false));
                }
                hands.extend([(12_010, 2, 0.0, true), (12_058, 2, 0.0, false)]);
                let (_, status) = play_wheels(&track, &[], &hands, &[(0, first), (12_010, second)], 20_000);
                let places: Vec<f64> = status[12_000..16_000].iter().map(|status| status.position).collect();
                let speeds: Vec<f64> = places.windows(2).map(|two| two[1] - two[0]).collect();
                let name = format!("{first:?}, {second:?}, lets go {lets_go}");
                for (n, two) in speeds.windows(2).enumerate() {
                    assert!((two[1] - two[0]).abs() < 0.02, "{name}: from {} to {} at {n}", two[0], two[1]);
                }
                // A trackpad is heard later than a wheel, so for a moment both can be there (rule 57a).
                assert!(speeds.iter().all(|speed| (-0.001..1.98).contains(speed)), "{name}");
                assert_eq!(speeds[speeds.len() - 1], 1.0);
            }
        }
    }
}
