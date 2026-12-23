//! Rule 23a of `engine/SPEC.md`: new beats for the track that is on the deck.
//!
//! - **Nothing changes.** The same script with and without the press gives the same sound, bit for bit, and the same status
//!   after each block. The press comes at many moments of each difficult situation, also before and after another press at
//!   the same frame.
//! - **What uses beats** uses the new ones from then on. The expected numbers are worked out by hand, and also run on the two
//!   slow reference decks.
//! - **What comes back**: exactly the old beats, once and in order, with the tracks around them.
//! - **Random scripts**, against the reference deck and against the same deck without the press.
//!
//! `DECK_SCRIPTS=20000` plays that many random scripts of each kind instead of 400.
//!
//! # Where the rule can be read in two ways
//!
//! These tests take this reading:
//!
//! - **`heard`** has no meaning for this press. It isn't a button, so rule 22 doesn't touch it: it also counts when it was
//!   made while the old track was still heard. So whoever sends it must know that these are the beats of the track that is
//!   on the deck then.
//! - **A marked start keeps its fraction.** It came from an old beat, and `Status` only shows the whole frame. A Loop out
//!   after the press counts the new beats from that exact place.
//! - **In the same way as a track** says nothing about the order of beats and tracks. Beats have no fall, so they may come
//!   back before an older track that still falls. They may also wait for it. Two things always hold: tracks keep their order
//!   and beats keep theirs, and a track comes back after the beats that left before it.

mod hand_reference;
mod reference;

use deck_bench::run::{Blocks, Recording, Script, run, run_with};
use deck_core::{Beats, Deck, Engine, Loaded, Press, ROOM, Stamped, State, Status, Track, Wheel};
use hand_reference::compare::{Plan, PressPlan, TrackPlan, What, difference, out_of_order};
use reference::Reference;
use reference::compare::Right;
use reference::machines::{self, MACHINES};
use reference::tools::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn list(first: f64, gap: f64) -> Vec<f64> {
    (0..).map(|i| first + f64::from(i) * gap).take_while(|beat| *beat < 70_000.0).collect()
}

fn beats(places: &[f64]) -> Press {
    Press::Beats(Arc::new(Beats::new(places.iter().copied())))
}

/// Every 10,000 frames, from the first one.
fn old() -> Vec<f64> {
    list(0.0, 10_000.0)
}

/// Every 10,000 frames too, but 3000 later.
fn new() -> Vec<f64> {
    list(3000.0, 10_000.0)
}

/// The deck plays a track with these beats, and quantize is on. Track frame `p` sounds at output frame `p + 88`.
fn playing(frames: u64, beats: &[f64]) -> Script {
    let load = load_with_beats(R, &places(60_000), beats);
    Script::new(frames).press(0, load).press(0, Press::Quantize(true)).press(0, Press::Play)
}

// Nothing changes.

/// A script, and the moments between which the new beats come. No press after `from` uses beats.
struct Scene {
    script: Script,
    from: u64,
    until: u64,
    step: u64,
    /// The track is decoded in these steps while it plays.
    steps: Option<Vec<(u64, usize)>>,
}

impl Scene {
    fn new(script: Script, from: u64, until: u64, step: u64) -> Scene {
        Scene { script, from, until, step, steps: None }
    }

    /// Plays it with `extra` in its list of presses.
    fn play(&self, extra: Option<(usize, Vec<Stamped>)>, block: usize) -> Recording {
        let mut script = self.script.clone();
        if let Some((index, presses)) = extra {
            script.presses.splice(index..index, presses);
        }
        let mut deck = Engine::with_key_lock(R, Some(stretch_own::make));
        let Some(steps) = &self.steps else {
            return run(&mut deck, &script, &Blocks::Same(block));
        };
        let (mut feed, track) = Feed::new(R, notes(), steps, true);
        let Press::Load(loaded) = &mut script.presses[0].press else { panic!("the track comes first") };
        loaded.track = track;
        run_with(&mut deck, &script, &Blocks::Same(block), &mut |frame| feed.before(frame))
    }

    fn check(&self) {
        let blocks = [256, 32];
        let without = blocks.map(|block| self.play(None, block));
        let presses = &self.script.presses;
        let mut moments: Vec<u64> = (self.from + 1..self.until).step_by(self.step as usize).collect();
        moments.extend(presses.iter().map(|press| press.at).filter(|at| (self.from..self.until).contains(at)));
        moments.sort_unstable();
        moments.dedup();
        for (i, at) in moments.into_iter().enumerate() {
            let before = presses.iter().filter(|press| press.at < at).count();
            let after = presses.iter().filter(|press| press.at <= at).count();
            // At `from` itself, only what comes after all other presses.
            let first = if at == self.from { after } else { before };
            for index in first..=after {
                let lists = [list(1234.5, 2777.7), Vec::new(), list(0.0, 500.0)];
                // One press, or three at once, and some of them made earlier.
                let count = if (i + index) % 4 == 0 { 3 } else { 1 };
                let heard = if i % 2 == 0 { at } else { at.saturating_sub(700) };
                let news = |k: usize| Stamped { press: beats(&lists[(i + index + k) % 3]), at, heard };
                let which = i % 2;
                let with = self.play(Some((index, (0..count).map(news).collect())), blocks[which]);
                let what = format!("{count} new lists at {at}, before press {index}, blocks of {}", blocks[which]);
                nothing_changed(&with, &without[which], &what);
                assert_eq!(with.returned.len(), without[which].returned.len() + count, "{what}");
            }
        }
    }
}

#[track_caller]
fn nothing_changed(with: &Recording, without: &Recording, what: &str) {
    only_the_sound_changed(with, without, u64::MAX, what);
}

/// The deck shows the same, and the sound is the same before output frame `from`.
fn only_the_sound_changed(with: &Recording, without: &Recording, from: u64, what: &str) {
    let bits = |side: f32| side.to_bits();
    let sound = with.sound.iter().zip(&without.sound).position(|(a, b)| a.map(bits) != b.map(bits));
    let sound = sound.filter(|frame| (*frame as u64) < from);
    assert_eq!(sound, None, "{what}: the first output frame that differs");
    for (a, b) in with.blocks.iter().zip(&without.blocks) {
        assert_eq!(a.status, b.status, "{what}");
    }
}

fn notes() -> Vec<deck_core::Frame> {
    soft_low_notes(R, 60_000, 0)
}

fn on_the_deck(frames: u64) -> Script {
    let load = load_with_beats(R, &notes(), &list(0.25, 3000.25));
    Script::new(frames).press(0, load).press(0, Press::Quantize(true)).press(0, Press::Play)
}

/// A loop of two beats from 3000. Its first jump is at 9089, and then there is one about every 6000 frames.
fn in_a_loop(frames: u64) -> Script {
    on_the_deck(frames).press(3100, Press::LoopIn).press(8800, Press::LoopOut)
}

#[test]
fn nothing_changes_while_it_plays_starts_or_stops() {
    let script = on_the_deck(8000).press(5000, Press::Play).press(6000, Press::Play).press(6050, Press::Play);
    Scene::new(script.press(6100, Press::Play), 4900, 6700, 11).check();
}

#[test]
fn nothing_changes_while_cue_is_held() {
    // It pauses at 4000, and the first Cue takes it to the beat at 3000. The second one plays from there.
    let held = on_the_deck(12_000).press(4088, Press::Play).press(5000, Press::CueDown).press(5100, Press::CueUp);
    let held = held.press(6000, Press::CueDown);
    Scene::new(held.clone().press(8000, Press::CueUp), 5100, 8600, 31).check();
    Scene::new(held.press(7000, Press::Play).press(8000, Press::CueUp).press(9000, Press::CueDown), 6900, 9600, 31)
        .check();
}

#[test]
fn nothing_changes_in_a_loop_and_in_the_blend_of_its_jump() {
    let script = in_a_loop(27_000).press(20_000, Press::Play).press(21_000, Press::Play).press(24_000, Press::LoopExit);
    Scene::new(script.clone(), 8800, 9120, 5).check();
    Scene::new(script.clone(), 14_600, 15_120, 11).check();
    Scene::new(script, 19_900, 24_600, 101).check();
}

#[test]
fn nothing_changes_with_a_marked_start_only() {
    let script = on_the_deck(12_000).press(3100, Press::LoopIn).press(5000, Press::Play).press(6000, Press::Play);
    Scene::new(script.press(8000, Press::LoopExit), 3100, 8300, 83).check();
}

/// Laps of 1000 frames. An Exit in the blend to lap 2 was heard in lap 0, so the way back waits for the end of the blend.
#[test]
fn nothing_changes_while_a_way_back_waits() {
    let zero = 12_088;
    let load = load_with_beats(R, &notes(), &list(0.25, 3000.25));
    let script = Script::new(zero + 5000).press(0, load).press(0, Press::Play).press(10_088, Press::LoopIn);
    let script = script.press(11_088, Press::Play).press(11_088, Press::LoopOut).press(11_500, Press::Quantize(true));
    let script = script.press(zero - 88, Press::Play).press_heard(zero + 1780, zero + 900, Press::LoopExit);
    Scene::new(script, zero + 1500, zero + 2500, 7).check();
}

#[test]
fn nothing_changes_while_the_tempo_moves() {
    let script = on_the_deck(8000).press(3000, Press::Tempo(0.08)).press(3200, Press::Tempo(-0.1));
    Scene::new(script.press(5000, Press::Play).press(5200, Press::Tempo(0.0)), 2990, 5500, 23).check();
}

#[test]
fn nothing_changes_with_key_lock() {
    let script = in_a_loop(20_000).press(10_000, Press::Tempo(0.08)).press(11_000, Press::KeyLock(true));
    let script = script.press(13_000, Press::Tempo(-0.05)).press(17_000, Press::KeyLock(false));
    Scene::new(script, 9900, 18_000, 139).check();
}

/// The hand is on from 10,000 to 14,000 and lets go while it moves. The track follows it until about 15,600.
fn scratch(mut script: Script) -> Script {
    for k in 0..10 {
        script = script.hand(10_000 + 400 * k, 1, 0.02 * (k as f64 * 0.7).sin());
    }
    script.release(14_000, 1, 0.03).on_wheel(Wheel::TRACKPAD)
}

#[test]
fn nothing_changes_under_a_hand_and_during_its_release() {
    Scene::new(scratch(on_the_deck(18_000)), 9900, 16_000, 67).check();
    // In a loop, and with a Pause and a Play under the hand.
    let script = scratch(in_a_loop(24_000)).press(12_000, Press::Play).press(13_000, Press::Play);
    Scene::new(script, 9900, 16_000, 67).check();
    // On a paused deck.
    Scene::new(scratch(on_the_deck(18_000).press(8000, Press::Play)), 9900, 16_000, 67).check();
}

/// The sound runs out before 16,472 and comes back after 20,000. The end is known at 40,000.
#[test]
fn nothing_changes_while_the_track_is_still_decoding() {
    let mut scene = Scene::new(on_the_deck(44_000), 15_900, 21_000, 173);
    scene.steps = Some(vec![(0, 16_384), (20_000, 33_000), (30_000, 49_500), (40_000, 60_000)]);
    scene.check();
    scene.script = in_a_loop(44_000);
    (scene.from, scene.until, scene.step) = (39_000, 41_000, 97);
    scene.check();
    // A start that waits for the decoder.
    scene.script = on_the_deck(12_000);
    scene.steps = Some(vec![(5000, 40_000), (6000, 60_000)]);
    (scene.from, scene.until, scene.step) = (4900, 5300, 7);
    scene.check();
}

#[test]
fn nothing_changes_at_the_end_of_the_track_at_a_load_and_on_another_card() {
    // The end is heard at 6088, and a Pause that was heard before that brings the track back (rule 13).
    let short = load_with_beats(R, &soft_low_notes(R, 6000, 0), &list(0.25, 3000.25));
    let script = Script::new(9000).press(0, short).press(0, Press::Quantize(true)).press(0, Press::Play);
    Scene::new(script.clone().press_heard(6400, 6000, Press::Play), 6000, 6500, 9).check();
    // Cue is held past the end (rule 16).
    let mut held = script;
    held.presses[2].press = Press::CueDown;
    Scene::new(held.press(7000, Press::CueUp), 6000, 7100, 19).check();
    // The first Play was meant for the old track (rule 22).
    let next = load_with_beats(R, &soft_low_notes(R, 50_000, 700), &list(0.0, 4000.0));
    let script = on_the_deck(9000).press(5000, next).press_heard(5100, 4900, Press::Play).press(5200, Press::Play);
    Scene::new(script, 4900, 5900, 13).check();
    Scene::new(in_a_loop(14_000).rate(9000, 48_000), 8900, 9200, 3).check();
}

// What uses beats.

on_both_decks! {
    loop_in_takes_a_new_beat,
    loop_in_with_an_earlier_heard_takes_a_new_beat_too,
    cue_on_a_paused_deck_takes_a_new_beat,
    cue_at_the_cue_point_plays_from_there_as_before,
    loop_out_counts_new_beats_from_the_exact_marked_start,
    loop_out_counts_along_a_new_uneven_list,
    a_loop_that_is_on_keeps_its_length_until_the_next_one,
    fewer_than_two_new_beats_are_none,
    a_track_without_beats_gets_some,
    the_last_list_counts_with_loads_around_it,
    the_last_of_many_at_one_frame_counts,
    with_quantize_off_the_new_beats_wait,
    cue_near_the_new_beat_at_the_end_of_a_loop_goes_to_its_start,
    new_beats_count_when_buttons_for_the_old_track_do_not,
    new_beats_for_a_track_that_is_still_decoding,
    beats_come_back_in_order_with_the_loads,
    many_in_one_block_come_back_in_order,
    exactly_the_old_beats_come_back_at_once,
    without_a_track_the_new_beats_come_back_at_once,
    without_a_free_place_new_beats_are_refused_unchanged,
    another_card_takes_the_beats_that_wait,
}

/// The marked start and the cue point just before output frame `n`.
#[track_caller]
fn marked(played: &Recording, n: u64, start: u64) {
    no_loop(played, n, Some(start));
    cue_is(played, n, start);
}

/// Place 12,000 is heard at 12,088. The old beat near it is at 10,000, and the new one at 13,000.
fn loop_in_takes_a_new_beat(make: Make) {
    let script = playing(13_000, &old());
    let at = 12_088;
    marked(&play(make, &script.clone().press(at, Press::LoopIn)), at + 1, 10_000);
    marked(&play(make, &script.clone().press(at, beats(&new())).press(at, Press::LoopIn)), at + 1, 13_000);
    // The other order: the start is marked already, and it stays.
    let after = play(make, &script.press(at, Press::LoopIn).press(at, beats(&new())));
    marked(&after, at + 1, 10_000);
    marked(&after, 13_000, 10_000);
}

fn loop_in_with_an_earlier_heard_takes_a_new_beat_too(make: Make) {
    let script = playing(13_500, &old()).press(12_088, Press::LoopIn).press(12_500, beats(&new()));
    let played = play(make, &script.press_heard(12_600, 12_088, Press::LoopIn));
    marked(&played, 12_600, 10_000);
    marked(&played, 12_601, 13_000);
}

/// The deck pauses at 12,000.
fn cue_on_a_paused_deck_takes_a_new_beat(make: Make) {
    let script = playing(14_000, &old()).press(12_088, Press::Play);
    let at = 13_000;
    for (presses, cue) in [
        (vec![Press::CueDown], 10_000),
        (vec![beats(&new()), Press::CueDown], 13_000),
        (vec![Press::CueDown, beats(&new())], 10_000),
    ] {
        let script = presses.into_iter().fold(script.clone(), |script, press| script.press(at, press));
        let played = play(make, &script);
        for n in [at + 1, 14_000] {
            stands(&played, n, State::Paused, cue as f64);
            cue_is(&played, n, cue);
        }
    }
}

/// Rule 16. The cue point isn't on a beat any more, and that changes nothing.
fn cue_at_the_cue_point_plays_from_there_as_before(make: Make) {
    let script = playing(16_000, &old()).press(12_088, Press::Play).press(13_000, Press::CueDown);
    let script = script.press(13_100, Press::CueUp).press(13_200, beats(&new()));
    let played = play(make, &script.press(13_300, Press::CueDown).press(15_000, Press::CueUp));
    plays_exactly(&played.sound, 13_388, &places(60_000), 10_000, 1600);
    stands(&played, 14_388, State::Previewing, 11_000.0);
    stands(&played, 15_001, State::Paused, 10_000.0);
    cue_is(&played, 15_001, 10_000);
}

/// The start is marked at a beat at 10,000.25, which shows as 10,000. Place 18,100 is heard at 18,188. The gap was 5000, and
/// is 4000.5 now.
fn loop_out_counts_new_beats_from_the_exact_marked_start(make: Make) {
    let script = playing(20_000, &list(0.25, 5000.0)).press(10_188, Press::LoopIn);
    let now = || beats(&list(0.0, 4000.5));
    let out = |script: Script| play(make, &script.press(18_188, Press::LoopOut));
    loop_is(&out(script.clone()), 18_189, 10_000, 10_000.0);
    loop_is(&out(script.clone().press(15_000, now())), 18_189, 10_000, 8001.0);
    loop_is(&out(script.clone().press(18_188, now())), 18_189, 10_000, 8001.0);
    let earlier = script.clone().press(18_300, now()).press_heard(18_400, 18_188, Press::LoopOut);
    loop_is(&play(make, &earlier), 18_401, 10_000, 8001.0);
    let played = play(make, &script.press(18_188, Press::LoopOut).press(18_188, now()));
    loop_is(&played, 18_189, 10_000, 10_000.0);
    loop_is(&played, 20_000, 10_000, 10_000.0);
}

/// 10,000 is half way between the beats at 8000 and 12,000. One beat further is half way between 12,000 and 20,000, and two
/// are half way between 20,000 and 22,000. Place 18,100 is nearer to the first.
fn loop_out_counts_along_a_new_uneven_list(make: Make) {
    let script = playing(20_000, &old()).press(10_188, Press::LoopIn);
    let script = script.press(15_000, beats(&[0.0, 8000.0, 12_000.0, 20_000.0, 22_000.0]));
    loop_is(&play(make, &script.press(18_188, Press::LoopOut)), 18_189, 10_000, 6000.0);
}

/// The old loop is 10,000 long, from 10,000. Its first jump is at 20,088.
fn a_loop_that_is_on_keeps_its_length_until_the_next_one(make: Make) {
    let track = places(60_000);
    let frames = blend_frames(R, 10_000.0);
    let script = playing(52_000, &old()).press(10_188, Press::LoopIn).press(18_088, Press::LoopOut);
    let script = script.press(19_000, beats(&list(1000.0, 2500.0))).press(35_000, Press::LoopExit);
    // After the second lap from 30,088, place 16,000 is heard at 36,088 and place 21,900 at 41,988.
    let script = script.press(36_088, Press::LoopIn).press(41_988, Press::LoopOut);
    let played = play(make, &script);
    laps_are(&played.sound, 10_088, &track, 10_000, &[10_000, 20_000], frames);
    loop_is(&played, 34_000, 10_000, 10_000.0);
    no_loop(&played, 35_001, None);
    marked(&played, 36_089, 16_000);
    loop_is(&played, 41_989, 16_000, 5000.0);
}

fn fewer_than_two_new_beats_are_none(make: Make) {
    for few in [vec![], vec![12_500.0]] {
        let script = playing(23_000, &old()).press(12_000, beats(&few)).press(12_088, Press::LoopIn);
        let played = play(make, &script.press(17_188, Press::LoopOut).press(18_000, beats(&new())));
        marked(&played, 12_089, 12_000);
        loop_is(&played, 17_189, 12_000, 5100.0);
        loop_is(&played, 23_000, 12_000, 5100.0);
        let script = playing(14_000, &old()).press(12_088, Press::Play).press(12_500, beats(&few));
        cue_is(&play(make, &script.press(13_000, Press::CueDown)), 13_001, 12_000);
    }
}

fn a_track_without_beats_gets_some(make: Make) {
    let script = playing(25_000, &[]).press(5000, beats(&new())).press(12_088, Press::LoopIn);
    let played = play(make, &script.press(22_688, Press::LoopOut));
    marked(&played, 12_089, 13_000);
    loop_is(&played, 22_689, 13_000, 10_000.0);
}

/// The next track has a beat every 7000 frames. Its place 12,000 is heard at 32,088.
fn the_last_list_counts_with_loads_around_it(make: Make) {
    let next = || load_with_beats(R, &places(50_000), &list(0.0, 7000.0));
    let script = playing(33_000, &old());
    let then = |script: Script| {
        let script = script.press(20_000, Press::Play).press(32_088, Press::LoopIn);
        before(&play(make, &script), 32_089).mark
    };
    assert_eq!(then(script.clone().press(20_000, next())), Some(14_000));
    assert_eq!(then(script.clone().press(20_000, beats(&new())).press(20_000, next())), Some(14_000));
    assert_eq!(then(script.clone().press(20_000, next()).press(20_000, beats(&new()))), Some(13_000));
    // For the old track, for the new one, and the new one again.
    let script = script.press(19_000, beats(&[])).press(20_000, next()).press(20_000, beats(&old()));
    assert_eq!(then(script.press(20_000, beats(&new()))), Some(13_000));
}

fn the_last_of_many_at_one_frame_counts(make: Make) {
    let script = (0..10)
        .fold(playing(13_000, &old()), |script, i| script.press(12_088, beats(&list(100.0 * f64::from(i), 4000.0))));
    // The last list has a beat at 12,900.
    marked(&play(make, &script.press(12_088, Press::LoopIn)), 12_089, 12_900);
}

fn with_quantize_off_the_new_beats_wait(make: Make) {
    let script = playing(14_000, &old()).press(5000, Press::Quantize(false)).press(6000, beats(&new()));
    let script = script.press(12_088, Press::LoopIn).press(12_500, Press::Quantize(true));
    let played = play(make, &script.press_heard(12_600, 12_088, Press::LoopIn));
    marked(&played, 12_089, 12_000);
    marked(&played, 12_601, 13_000);
}

/// Rule 34. The loop goes from 10,000 to 20,000, and the deck is paused at 18,000.
fn cue_near_the_new_beat_at_the_end_of_a_loop_goes_to_its_start(make: Make) {
    let script = playing(21_000, &list(0.0, 5000.0)).press(10_188, Press::LoopIn).press(18_088, Press::LoopOut);
    let script = script.press(18_088, Press::Play);
    // The nearest beat, and where the cue point comes.
    for (new, cue) in [(list(500.0, 10_000.0), 10_000), (list(0.0, 3000.0), 18_000), (list(1000.0, 8000.0), 17_000)] {
        let played = play(make, &script.clone().press(19_500, beats(&new)).press(20_000, Press::CueDown));
        stands(&played, 20_000, State::Paused, 18_000.0);
        stands(&played, 20_001, State::Paused, cue as f64);
        cue_is(&played, 20_001, cue);
        loop_is(&played, 20_001, 10_000, 10_000.0);
    }
}

/// Rule 22: the Loop in at 5100 was meant for the old track. New beats are no button. Place 12,000 is heard at 17,288.
fn new_beats_count_when_buttons_for_the_old_track_do_not(make: Make) {
    let next = load_with_beats(R, &places(50_000), &old());
    let script = playing(18_000, &old()).press(5000, next).press_heard(5050, 4000, beats(&new()));
    let script = script.press_heard(5100, 4900, Press::LoopIn).press(5200, Press::Play);
    let played = play(make, &script.press(17_288, Press::LoopIn));
    no_loop(&played, 17_288, None);
    marked(&played, 17_289, 13_000);
}

/// The list goes on after what is decoded.
fn new_beats_for_a_track_that_is_still_decoding(make: Make) {
    let steps = [(0, 16_384), (15_000, 40_000), (30_000, 60_000)];
    let script = Script::new(33_000).press(0, Press::Quantize(true)).press(0, Press::Play);
    let script = script.press(5000, beats(&new())).press(12_088, Press::LoopIn).press(22_688, Press::LoopOut);
    let played = play_fed(make, &places(60_000), &old(), &steps, true, script);
    marked(&played, 12_089, 13_000);
    loop_is(&played, 22_689, 13_000, 10_000.0);
    loop_is(&played, 33_000, 13_000, 10_000.0);
}

mod hand {
    use super::hand_reference::tools::*;
    use super::{Press, beats, list};
    use deck_core::Beats;

    crate::on_both_hand_decks! {
        cue_and_loop_in_under_a_hand_take_a_new_beat,
        cue_and_loop_in_with_an_earlier_heard_under_a_hand,
    }

    /// The deck plays from 0, and a hand stops it at 10,144 from output frame 10,000 on.
    fn stopped() -> Script {
        let track = Track::from_frames(R, &soft_low_notes(R, 48_000, 0));
        let load = load_track(track, Beats::new(list(0.0, 10_000.0)));
        playing(load, 16_000).press(0, Press::Quantize(true)).hand(10_000, 1, 0.0)
    }

    use deck_bench::run::Script;
    use deck_core::Track;

    /// The nearest old beat is at 10,000, and the nearest new one at 11,000.
    fn cue_and_loop_in_under_a_hand_take_a_new_beat(make: Make) {
        for press in [Press::CueDown, Press::LoopIn] {
            let new = || beats(&list(3000.0, 4000.0));
            let cue = |script: Script| before(&play(make, &script), 12_001).cue;
            assert_eq!(cue(stopped().press(12_000, press.clone())), 10_000);
            assert_eq!(cue(stopped().press(11_000, new()).press(12_000, press.clone())), 11_000);
            assert_eq!(cue(stopped().press(12_000, new()).press(12_000, press.clone())), 11_000);
            assert_eq!(cue(stopped().press(12_000, press.clone()).press(12_000, new())), 10_000);
        }
    }

    /// Place 9000 was heard at 9096, before the hand and before the new beats.
    fn cue_and_loop_in_with_an_earlier_heard_under_a_hand(make: Make) {
        for press in [Press::CueDown, Press::LoopIn] {
            let script = stopped().press(11_000, beats(&list(500.0, 4000.0))).press_heard(12_000, 9096, press);
            assert_eq!(before(&play(make, &script), 12_001).cue, 8500);
        }
    }
}

// What comes back.

/// A track, or none, and the places of the beats.
type Gone = (Option<Arc<Track>>, Vec<f64>);

/// What a script must give back, in the order in which it leaves the deck, with `true` for old beats.
fn leaves(script: &Script) -> Vec<(bool, Gone)> {
    let (mut on_deck, mut back) = (None::<Loaded>, Vec::new());
    for stamped in &script.presses {
        match &stamped.press {
            Press::Load(loaded) => {
                let old = on_deck.replace(loaded.clone());
                back.extend(old.map(|old| (false, (Some(old.track), old.beats.places().to_vec()))));
            }
            Press::Beats(beats) => {
                let gone = match &mut on_deck {
                    Some(on) => {
                        let old = std::mem::replace(&mut on.beats, beats.clone());
                        (Some(on.track.clone()), old.places().to_vec())
                    }
                    None => (None, beats.places().to_vec()),
                };
                back.push((true, gone));
            }
            _ => {}
        }
    }
    back
}

/// All of it came back once, no track or beats out of order, and the deck can't reach a track any more that it gave back for good. The
/// script must go on for 10 ms after its last load.
fn comes_back(script: &Script, played: &Recording) -> Result<(), String> {
    let wanted = leaves(script);
    let got = &played.returned;
    if got.len() != wanted.len() {
        return Err(format!("{} came back, and {} should have", got.len(), wanted.len()));
    }
    let same = |got: &Loaded, (track, beats): &Gone| {
        track.as_ref().map_or(got.track.is_empty(), |track| got.track.same(track)) && got.beats.places() == beats
    };
    if let Some(i) = out_of_order(got, &wanted, same) {
        return Err(format!("number {i} that came back is wrong or out of order: {:?}", got[i].beats));
    }
    let on_deck = script.presses.iter().rev().find_map(|stamped| match &stamped.press {
        Press::Load(loaded) => Some(loaded.track.clone()),
        _ => None,
    });
    for one in got.iter().filter(|one| on_deck.as_ref().is_some_and(|on| !on.same(&one.track)) && !one.track.is_empty())
    {
        let known = got.iter().filter(|other| Arc::ptr_eq(&other.track, &one.track)).count();
        if Arc::strong_count(&one.track) != known {
            return Err("the deck still has a track that it gave back".into());
        }
    }
    Ok(())
}

fn track(i: usize) -> Press {
    load_with_beats(R, &soft_low_notes(R, 20_000 + i, 0), &[100.0 * i as f64, 101.0 * i as f64 + 1.0])
}

fn some(i: usize) -> Press {
    beats(&[i as f64, i as f64 + 1000.0])
}

fn beats_come_back_in_order_with_the_loads(make: Make) {
    let script = Script::new(9000).press(0, track(1)).press(0, Press::Play).press(3000, some(1));
    // The first track still falls while everything else happens.
    let script = script.press(5000, some(2)).press(5000, track(2)).press(5000, some(3)).press(5001, track(3));
    let script = script.press(5001, Press::Play).press(5100, some(4)).press(5200, track(4)).press(5200, track(5));
    let script = script.press(5300, some(5)).press(7000, some(6)).press(7000, some(7));
    for block in [1, 64, 441, 4096] {
        let mut deck = make(R);
        let played = run(&mut *deck, &script, &Blocks::Same(block));
        assert_eq!(comes_back(&script, &played), Ok(()), "blocks of {block}");
        assert_eq!(before_the_end(&played).track, 5);
    }
}

fn before_the_end(played: &Recording) -> Status {
    played.blocks[played.blocks.len() - 1].status
}

fn many_in_one_block_come_back_in_order(make: Make) {
    let mut script = Script::new(8000).press(0, track(1)).press(0, Press::Play);
    for i in 0..60 {
        let at = 1000 + i as u64 * 3;
        script = script.press(at, if i % 20 == 13 { track(i + 2) } else { some(i) });
    }
    for block in [64, 4096] {
        let mut deck = make(R);
        let played = run(&mut *deck, &script, &Blocks::Same(block));
        assert_eq!(comes_back(&script, &played), Ok(()), "blocks of {block}");
    }
}

/// Not a copy: whoever frees them must have the ones that the deck had.
fn exactly_the_old_beats_come_back_at_once(make: Make) {
    let mut hand = Hand::new(make);
    let lists = [0, 1, 2].map(|i| Arc::new(Beats::new([f64::from(i), 5000.0])));
    let loaded = Loaded { track: Track::from_frames(R, &places(20_000)), beats: lists[0].clone() };
    let sound = Arc::clone(&loaded.track);
    hand.press(0, 0, Press::Load(loaded));
    hand.press(0, 0, Press::Play);
    hand.render(1000);
    assert!(hand.deck.take_back().is_none());
    for i in [1, 2] {
        hand.press(1000 * i as u64 + 500, 0, Press::Beats(lists[i].clone()));
        hand.render(500);
        assert!(hand.deck.take_back().is_none(), "the new beats don't count yet");
        hand.render(500);
        let back = hand.deck.take_back().expect("the old beats come back in the block in which the new ones come");
        assert!(Arc::ptr_eq(&back.beats, &lists[i - 1]) && back.track.same(&sound));
        assert!(hand.deck.take_back().is_none());
        drop(back);
        assert_eq!(Arc::strong_count(&lists[i - 1]), 1, "the deck still has the old beats");
    }
    let end = hand.deck.status().frame;
    hand.press(end, end, track(1));
    hand.render(1000);
    let back = hand.deck.take_back().expect("the track comes back after its fall");
    assert!(Arc::ptr_eq(&back.beats, &lists[2]) && back.track.same(&sound));
    drop(back);
    assert_eq!((Arc::strong_count(&lists[2]), Arc::strong_count(&sound)), (1, 1), "the deck still has a way to them");
}

fn without_a_track_the_new_beats_come_back_at_once(make: Make) {
    let mut hand = Hand::new(make);
    let empty = hand.deck.status();
    let list = [1, 2].map(|i| Arc::new(Beats::new([f64::from(i), 5000.0])));
    hand.press(10, 10, Press::Beats(list[0].clone()));
    hand.press(10, 10, Press::Beats(list[1].clone()));
    assert!(hand.render(64).iter().all(|frame| *frame == deck_core::SILENCE));
    assert_eq!(hand.deck.status(), Status { frame: 64, ..empty });
    for list in &list {
        let back = hand.deck.take_back().expect("they come back at once");
        assert!(Arc::ptr_eq(&back.beats, list) && back.track.is_empty());
    }
    assert!(hand.deck.take_back().is_none());
    // The next track has its own beats. The new ones were not kept for it.
    let script = Script::new(13_000).press(0, beats(&new())).press(0, load_with_beats(R, &places(60_000), &old()));
    let script = script.press(0, Press::Quantize(true)).press(0, Press::Play).press(12_088, Press::LoopIn);
    let played = play(make, &script);
    marked(&played, 12_089, 10_000);
    assert_eq!(comes_back(&script, &played), Ok(()));
}

fn without_a_free_place_new_beats_are_refused_unchanged(make: Make) {
    let mut hand = Hand::new(make);
    hand.press(0, 0, track(1));
    hand.press(0, 0, Press::Play);
    let mut taken = Vec::new();
    let refused = loop {
        let frame = hand.deck.status().frame;
        let list = Arc::new(Beats::new([taken.len() as f64, 5000.0]));
        match hand.deck.press(Stamped { press: Press::Beats(list.clone()), at: frame, heard: frame }) {
            Ok(()) => taken.push(list),
            Err(Stamped { press: Press::Beats(back), at, heard }) => {
                assert!(Arc::ptr_eq(&back, &list) && at == frame && heard == frame);
                break back;
            }
            Err(other) => panic!("another press comes back: {other:?}"),
        }
        hand.render(16);
        assert!(taken.len() < 1000, "nobody takes the old beats back, and the deck still accepts more");
    };
    assert!(taken.len() >= ROOM, "only {} fit", taken.len());
    // One free place is enough.
    let first = hand.deck.take_back().expect("the beats of the track");
    assert_eq!(first.beats.places(), [100.0, 102.0]);
    let frame = hand.deck.status().frame;
    taken.push(refused.clone());
    hand.press(frame, frame, Press::Beats(refused));
    hand.render(16);
    let left: Vec<Loaded> = std::iter::from_fn(|| hand.deck.take_back()).collect();
    assert_eq!(left.len(), taken.len() - 1, "the last list stays on the deck");
    assert!(left.iter().zip(&taken).all(|(back, list)| Arc::ptr_eq(&back.beats, list)));
}

/// Rule 26: what still waits takes effect first.
fn another_card_takes_the_beats_that_wait(make: Make) {
    let mut hand = Hand::new(make);
    hand.press(0, 0, load_with_beats(R, &places(60_000), &old()));
    hand.press(0, 0, Press::Quantize(true));
    hand.press(0, 0, Press::Play);
    hand.render(12_088);
    hand.press(12_500, 12_088, beats(&new()));
    hand.press(12_500, 12_088, Press::LoopIn);
    hand.deck.set_rate(48_000);
    hand.render(64);
    assert_eq!(hand.deck.status().mark, Some(13_000));
    assert_eq!(hand.deck.take_back().expect("the old beats").beats.places(), old());
    assert!(hand.deck.take_back().is_none());
}

// Random scripts.

/// The same numbers on every machine.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % end.max(1)
    }

    fn chance(&mut self, times: u64) -> bool {
        self.below(100) < times
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }

    fn beats(&mut self) -> Vec<f64> {
        let gap = self.pick(&[1500.0, 2756.25, 4000.5, 700.3, 9000.0]);
        let first = self.below(9000) as f64 * gap / 9000.0;
        match self.below(10) {
            0 => Vec::new(),
            1 => vec![first],
            // Uneven, as from a drummer.
            2 | 3 => list(first, gap).into_iter().map(|beat| beat + self.below(1000) as f64 * gap / 4000.0).collect(),
            _ => list(first, gap),
        }
    }
}

/// Restless buttons at one rate. The new beats often come at the frame of another press or just beside it.
fn random_script(seed: u64) -> Script {
    let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let load = |dice: &mut Dice| {
        let frames = dice.pick(&[7000, 20_000, 60_000, 60_000]);
        load_with_beats(R, &soft_low_notes(R, frames, dice.below(900) as usize), &dice.beats())
    };
    let first = load(&mut dice);
    let mut script = Script::new(0);
    if dice.chance(90) {
        script = script.press(0, first);
    }
    script = script.press(0, Press::Quantize(dice.chance(85))).press(0, Press::Play);
    let mut at = 0;
    for _ in 0..8 + dice.below(12) {
        at += dice.pick(&[0, 1, 40, 300, 441, 900, 2500, 5000]) + dice.below(900) * dice.below(2);
        let heard = at.saturating_sub(dice.pick(&[0, 0, 200, 1500]));
        let what = match dice.below(100) {
            0..30 => beats(&dice.beats()),
            30..45 => Press::LoopIn,
            45..60 => Press::LoopOut,
            60..66 => Press::LoopExit,
            66..76 => Press::Play,
            76..84 => Press::CueDown,
            84..88 => Press::CueUp,
            88..93 => Press::Tempo(dice.pick(&[0.0, 0.08, -0.16, 0.013])),
            93..95 => Press::KeyLock(dice.chance(60)),
            95..97 => Press::Quantize(dice.chance(70)),
            _ => load(&mut dice),
        };
        script = script.press_heard(at, heard, what);
    }
    script.frames = at + 3000;
    script
}

fn count() -> u64 {
    std::env::var("DECK_SCRIPTS").ok().and_then(|count| count.parse().ok()).unwrap_or(400)
}

/// Runs `check` for each number on four threads. Returns the sum, or what the lowest number that fails says.
fn for_each_seed(count: u64, check: impl Fn(u64) -> Result<f64, String> + Sync) -> Result<f64, (u64, String)> {
    let next = AtomicU64::new(0);
    let failed = AtomicU64::new(u64::MAX);
    let sum = std::sync::Mutex::new(0.0);
    let wrong = std::sync::Mutex::new(None::<(u64, String)>);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= count || seed > failed.load(Ordering::Relaxed) {
                        return;
                    }
                    match check(seed) {
                        Ok(share) => *sum.lock().unwrap() += share,
                        Err(why) => {
                            failed.fetch_min(seed, Ordering::Relaxed);
                            let mut wrong = wrong.lock().unwrap();
                            if wrong.as_ref().is_none_or(|(lowest, _)| seed < *lowest) {
                                *wrong = Some((seed, why));
                            }
                        }
                    }
                }
            });
        }
    });
    wrong.into_inner().unwrap().map_or(Ok(sum.into_inner().unwrap()), Err)
}

/// What is done with a deck.
type Play<'a> = &'a mut dyn FnMut(&mut dyn Deck);

/// Whether a deck does what the reference deck does. Returns how much of the script could be judged, from 0 to 1.
fn right(script: &Script, make: &dyn Fn(Play), loose: f64, block: usize) -> Result<f64, String> {
    let mut deck = Reference::new(R);
    deck.loose = loose;
    let recording = run(&mut deck, script, &Blocks::Same(1));
    comes_back(script, &recording).map_err(|wrong| format!("the REFERENCE deck: {wrong}"))?;
    let right = Right::new(&deck, recording);
    machines::listen(0);
    let mut result = Ok(());
    make(&mut |deck| {
        let got = run(deck, script, &Blocks::Same(block));
        result = right.check(&got, false).and_then(|()| comes_back(script, &got));
    });
    result.map(|()| right.until as f64 / script.frames as f64)
}

/// Leaves out one press after the other, as long as it still fails.
fn shorter(mut script: Script, fails: &dyn Fn(&Script) -> bool) -> String {
    let mut i = 0;
    while i < script.presses.len() {
        let mut less = script.clone();
        less.presses.remove(i);
        if fails(&less) { script = less } else { i += 1 }
    }
    let say = |stamped: &Stamped| {
        let what = match &stamped.press {
            Press::Load(on) => format!("Load({:?} frames, beats {:?})", on.track.len(), short(&on.beats)),
            Press::Beats(beats) => format!("Beats({:?})", short(beats)),
            other => format!("{other:?}"),
        };
        format!("  at {}, heard {}: {what}\n", stamped.at, stamped.heard)
    };
    script.presses.iter().map(say).collect()
}

fn short(beats: &Beats) -> &[f64] {
    &beats.places()[..beats.places().len().min(6)]
}

#[test]
fn random_scripts_agree_with_the_reference_deck() {
    let judge = |script: &Script, seed: u64| {
        let machine = MACHINES[seed as usize % 4];
        let block = [1, 64, 256, 2206][seed as usize / 4 % 4];
        right(script, &|play| play(&mut *engine_with(R, machine)), machine.loose(), block)
    };
    let all = count();
    match for_each_seed(all, |seed| judge(&random_script(seed), seed)) {
        Ok(judged) => {
            println!("{:.0}% of {all} scripts could be judged", 100.0 * judged / all as f64);
            assert!(judged > 0.7 * all as f64, "only {judged} of {all} scripts could be judged");
        }
        Err((seed, wrong)) => {
            let short = shorter(random_script(seed), &|script| judge(script, seed).is_err());
            panic!("script {seed}: {wrong}\nThe shortest script that still fails:\n{short}");
        }
    }
}

/// Buttons, a hand and a track that is still decoding. Either quantize is off and the beats are any, or it is on and the new
/// beats are the same as the old ones. Then the press changes nothing at all, whatever comes after it. One thing may change
/// with other beats: once key lock was on, the sound can meet its line at another beat (rules 23a and 82).
#[test]
fn random_presses_that_no_button_can_notice_change_nothing() {
    let check = |seed: u64| {
        let mut dice = Dice(seed ^ 0x5eed_0000);
        let quantize = seed.is_multiple_of(2);
        let steps = dice.chance(25).then(|| vec![(0, 16_384), (dice.below(30_000), 40_000), (35_000, 60_000)]);
        let load = load_with_beats(R, &notes(), &list(0.25, 3000.25));
        let mut scene = Scene::new(Script::new(0), 0, 0, 1);
        scene.steps = steps;
        let random = random_script(seed + 1_000_000).presses.into_iter();
        let buttons =
            random.filter(|stamped| !matches!(stamped.press, Press::Load(_) | Press::Beats(_) | Press::Quantize(_)));
        scene.script.presses = vec![
            Stamped { press: load, at: 0, heard: 0 },
            Stamped { press: Press::Quantize(quantize), at: 0, heard: 0 },
        ];
        scene.script.presses.extend(buttons);
        let end = scene.script.presses[scene.script.presses.len() - 1].at + 2000;
        let mut script = Script::new(end + 4000).on_wheel(dice.pick(&[Wheel::JOG, Wheel::TRACKPAD]));
        script.presses = std::mem::take(&mut scene.script.presses);
        let mut at = 0;
        for touch in 1..=dice.below(4) {
            at += 1000 + dice.below(end / 3);
            let speed = dice.pick(&[0.0, 1.0, -1.0, 3.0]);
            let every = dice.pick(&[45, 300]);
            let reports = 1 + dice.below(12);
            for k in 0..reports {
                script = script.hand(at + k * every, touch, speed * (k * every) as f64 / f64::from(R));
            }
            at += reports * every;
            script = script.release(at, touch, speed * (reports * every) as f64 / f64::from(R));
        }
        scene.script = script;
        let mut with = scene.script.clone();
        for _ in 0..1 + dice.below(6) {
            let same = Press::Beats(Arc::new(Beats::new(list(0.25, 3000.25))));
            let press = if quantize { same } else { beats(&dice.beats()) };
            // After the load, and often at the frame of another press, before or after it.
            let index = 1 + dice.below(with.presses.len() as u64) as usize;
            let near = with.presses[index - 1].at;
            let next = with.presses.get(index).map_or(end + 2000, |press| press.at);
            let at = if dice.chance(50) { near } else { near + dice.below(next - near + 1) };
            with.presses.insert(index, Stamped { press, at, heard: at.saturating_sub(dice.below(900)) });
        }
        let block = dice.pick(&[17, 64, 256]);
        let without = scene.play(None, block);
        scene.script = with;
        let played = scene.play(None, block);
        let first = |is: fn(&Press) -> bool| {
            scene.script.presses.iter().find(|stamped| is(&stamped.press)).map_or(u64::MAX, |stamped| stamped.at)
        };
        let key_lock = first(|press| matches!(press, Press::KeyLock(true)));
        let other_beats = if quantize { u64::MAX } else { first(|press| matches!(press, Press::Beats(_))) };
        only_the_sound_changed(
            &played,
            &without,
            key_lock.max(other_beats),
            &format!("script {seed}, blocks of {block}"),
        );
        // The track of a scene that decodes is another one than the one in its script.
        let back = if scene.steps.is_none() { comes_back(&scene.script, &played) } else { Ok(()) };
        back.map(|()| 1.0).map_err(|wrong| format!("script {seed}: {wrong}"))
    };
    if let Err((_, wrong)) = for_each_seed(count(), check) {
        panic!("{wrong}");
    }
}

/// Cue and Loop in under a hand and in its glide, against the slow deck of the hand.
#[test]
fn random_scripts_with_a_hand_agree_with_the_reference_deck() {
    let plan = |seed: u64| {
        let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0xa11);
        let rate = 48_000;
        let mut tracks = vec![TrackPlan::whole(rate, 40_000); 5];
        for (i, track) in tracks.iter_mut().enumerate() {
            (track.skip, track.beats) = (100 * i, dice.beats());
        }
        let now = |what: What, at: u64| PressPlan { what, at, heard: at };
        let mut presses = vec![now(What::Load(0), 0), now(What::Quantize(true), 0), now(What::Play, 0)];
        let (mut hands, mut at) = (Vec::new(), 2000);
        for touch in 1..=2 + dice.below(3) {
            let speed = dice.pick(&[0.0, 0.0, 1.0, -1.0, 2.0]);
            let reports = 2 + dice.below(8);
            for k in 0..=reports {
                let gone = speed * (k * 400) as f64 / f64::from(rate);
                hands.push(deck_core::Hand { touch, at: at + k * 400, gone, on: k < reports });
            }
            at += reports * 400 + dice.below(4000);
        }
        let mut when = 1500;
        for _ in 0..4 + dice.below(8) {
            when += dice.pick(&[0, 0, 1, 200, 1000, 2000]) + dice.below(200);
            let what = match dice.below(10) {
                0..4 => What::Beats(dice.below(5) as usize),
                4..6 => What::CueDown,
                6 => What::CueUp,
                7 => What::Play,
                8 => What::LoopIn,
                _ => What::Load(dice.below(5) as usize),
            };
            presses.push(PressPlan { what, at: when, heard: when.saturating_sub(dice.pick(&[0, 0, 700])) });
        }
        let frames = at.max(when) + 3000;
        let wheel = dice.pick(&[Wheel::JOG, Wheel::TRACKPAD]);
        Plan { rate, wheel, tracks, presses, hands, frames, locks: false, card: None }
    };
    let make = |rate: u32| -> Box<dyn Deck> { Box::new(Engine::new(rate)) };
    let all = count() / 4;
    let judged = for_each_seed(all, |seed| {
        let plan = plan(seed);
        let (wanted, found) = difference(&plan, &make, [1, 64, 256][seed as usize % 3]);
        match (wanted.deck.unsure(), found) {
            (Some(_), _) => Ok(0.0),
            (None, None) => Ok(1.0),
            (None, Some(found)) => Err(format!("{found}\n{plan:?}")),
        }
    });
    let judged = judged.unwrap_or_else(|(seed, wrong)| panic!("script {seed}: {wrong}"));
    println!("{judged} of {all} scripts could be judged");
    assert!(judged > 0.7 * all as f64, "only {judged} of {all} scripts could be judged");
}

// The tests of the tests: decks that do one thing wrong.

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mistake {
    /// The old beats stay.
    Ignores,
    /// The new beats count from the next frame.
    OneFrameLate,
    /// The loop goes off, or the marked start is forgotten.
    ForgetsTheLoop,
    /// A start is marked again, on the new beat.
    MarksAgain,
    /// The old beats come back, but nobody hears of the last ones.
    LosesSome,
}

struct Wrong<'a> {
    deck: &'a mut dyn Deck,
    mistake: Mistake,
    count: u64,
}

impl Deck for Wrong<'_> {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        let Stamped { press: Press::Beats(beats), at, heard } = stamped else { return self.deck.press(stamped) };
        let press = |press: Press| Stamped { press, at, heard };
        match self.mistake {
            // The script's beats must live on, or the bench stops the deck for freeing memory.
            Mistake::Ignores => {
                std::mem::forget(beats);
                return Ok(());
            }
            Mistake::OneFrameLate => return self.deck.press(Stamped { press: Press::Beats(beats), at: at + 1, heard }),
            _ => self.deck.press(press(Press::Beats(beats)))?,
        }
        match self.mistake {
            Mistake::ForgetsTheLoop => self.deck.press(press(Press::LoopExit)),
            Mistake::MarksAgain if self.deck.status().mark.is_some() => self.deck.press(press(Press::LoopIn)),
            _ => Ok(()),
        }
    }

    fn render(&mut self, out: &mut [deck_core::Frame]) {
        self.deck.render(out);
    }

    fn status(&self) -> Status {
        self.deck.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        let back = self.deck.take_back()?;
        self.count += 1;
        if self.mistake == Mistake::LosesSome && self.count.is_multiple_of(5) {
            // Not the track: `run` itself stops when someone else still has it.
            std::mem::forget(back.beats);
            return None;
        }
        Some(back)
    }

    fn set_rate(&mut self, rate: u32) {
        self.deck.set_rate(rate);
    }
}

#[test]
fn random_scripts_find_each_planted_mistake() {
    use Mistake::*;
    for mistake in [Ignores, OneFrameLate, ForgetsTheLoop, MarksAgain, LosesSome] {
        let machine = MACHINES[0];
        let found = for_each_seed(100, |seed| {
            let make = |play: Play| {
                play(&mut Wrong { deck: &mut *engine_with(R, machine), mistake, count: 0 });
            };
            // What comes back tells the first mistake too. Here the place of a loop or of the cue point must do it.
            match right(&random_script(seed), &make, machine.loose(), 64) {
                Err(wrong) if mistake == Ignores && wrong.contains("came back") => Ok(0.0),
                other => other,
            }
        });
        let (seed, wrong) = found.expect_err("nobody finds this mistake");
        assert!(!wrong.contains("REFERENCE"), "{wrong}");
        println!("{mistake:?} is found by script {seed}: {}", &wrong[..wrong.len().min(160)]);
    }
}
