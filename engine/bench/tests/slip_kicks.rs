//! What one hears of a return: the first kick after it, and clicks. The rows "Jumps", "Beat" and "Clicks" of
//! `engine/SPEC.md`, with the measures of the bench.
//!
//! The right moment of a kick is worked out from the positions of a second deck that got no action. Those come from the
//! rules of tempo alone.

mod slip_reference;

use deck_bench::run::{Recording, Script};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Press, Wheel};
use slip_reference::tools::*;
use slip_reference::{Mistake, SlipDeck};

on_both_slip_decks! {
    the_first_kick_after_each_return_is_whole_and_in_time,
    the_first_kick_is_in_time_when_the_tempo_moved_in_secret,
    no_return_clicks,
    a_return_during_another_blend_does_not_click,
    the_first_kick_of_the_loop_is_whole_after_a_return_just_before_it,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Exit,
    Hand,
    Pause,
    HandInLoop,
}

const KINDS: [Kind; 4] = [Kind::Exit, Kind::Hand, Kind::Pause, Kind::HandInLoop];

/// An action from `from` to `to`.
fn action(kind: Kind, rate: u32, wheel: Wheel, from: u64, to: u64) -> Script {
    let script = Script::new(0).on_wheel(wheel);
    let ms = |ms: u64| ms * u64::from(rate) / 1000;
    match kind {
        Kind::Exit => script.press(from, Press::LoopBeats(1.0)).press(to, Press::LoopExit),
        Kind::Hand => scratch(script, rate, 1, from, to, 0.05, 3.0),
        Kind::Pause => script.press(from, Press::Play).press(to, Press::Play),
        Kind::HandInLoop => {
            let script = script.press(from, Press::LoopBeats(1.0)).press(to - ms(20), Press::LoopExit);
            scratch(script, rate, 1, from + ms(100), to, 0.05, 3.0)
        }
    }
}

/// Kicks that no steady tempo has: the gaps are 0.45 to 0.55 s.
fn drifting(rate: u32, seconds: f64) -> Vec<f64> {
    let mut at = 0.2;
    let mut all = Vec::new();
    let mut i = 0;
    while at < seconds {
        all.push(at * f64::from(rate));
        at += 0.5 + 0.05 * f64::from(i % 7 - 3) / 3.0;
        i += 1;
    }
    all
}

/// The output frame, with its fraction, at which the plain deck is at `place`.
fn when(plain: &Recording, place: f64) -> f64 {
    let after = plain.blocks.iter().position(|block| block.status.position >= place && block.status.frame > 2_000);
    let after = after.expect("the deck comes to this kick");
    let [one, two] = [after - 1, after].map(|i| plain.blocks[i].status);
    one.frame as f64 + (place - one.position) / (two.position - one.position)
}

struct Case {
    rate: u32,
    tempo: f64,
    /// Where the tempo was until 0.8 s, when it isn't steady.
    before: f64,
    kind: Kind,
}

/// The kicks after a return at 1.3 s or a little later, and when they should come. The return comes when the ghost is
/// between two kicks, `early` milliseconds before the next one.
fn kicks_after(play: impl Fn(u32, &Script) -> Recording, case: &Case, early: f64) -> (Vec<measure::Kick>, Vec<f64>) {
    let Case { rate, tempo, before, kind } = *case;
    let ms = |ms: f64| (ms * f64::from(rate) / 1000.0) as u64;
    let kicks = drifting(rate, 5.0);
    let sound = tracks::kicks(rate, rate as usize * 5, &kicks);
    let common = Script::new(ms(2_600.0))
        .press(0, load_with(rate, &sound, Beats::new(kicks.iter().copied())))
        .press(0, Press::Slip(true))
        .press(0, Press::Tempo(before))
        .press(0, Press::Play)
        .press(ms(800.0), Press::Tempo(tempo));
    let mut plain = SlipDeck::new(rate, None);
    plain.quiet = true;
    let plain = plain.play(&common);
    let next = kicks.iter().copied().find(|kick| when(&plain, *kick) > ms(1_350.0) as f64).expect("a kick");
    let back = when(&plain, next) as u64 - ms(early);
    let played = play(rate, &together(&common, action(kind, rate, Wheel::TRACKPAD, ms(400.0), back)));
    // Of the kick before, nothing is left there. What still falls after a return into silence is no kick.
    let from = (back + ms(11.0)).min(when(&plain, next) as u64 - ms(5.0));
    let sound = &played.sound[from as usize..];
    let whole = |at: &f64| *at + ms(210.0) as f64 / 0.84 < common.frames as f64;
    let wanted: Vec<f64> =
        kicks.iter().filter(|kick| **kick >= next).map(|kick| when_or_end(&plain, *kick)).filter(whole).collect();
    let end = wanted.last().map_or(0, |last| *last as u64 + ms(245.0) - from) as usize;
    let mut found = measure::kicks(&sound[..end.min(sound.len())], rate, 1.0 + tempo);
    found.iter_mut().for_each(|kick| kick.at += from as f64);
    (found, wanted)
}

fn when_or_end(plain: &Recording, place: f64) -> f64 {
    let last = plain.blocks.last().map_or(0.0, |block| block.status.position);
    if place < last { when(plain, place) } else { f64::INFINITY }
}

/// The targets of the row "Beat" without key lock: 0.1 ms, 0.1 dB, and nothing left above -60 dB.
fn right_kicks(play: Play, case: &Case) {
    let (found, wanted) = kicks_after(play, case, 40.0);
    let Case { rate, tempo, before, kind } = *case;
    let what = format!("{kind:?} at {rate} Hz, tempo {before} then {tempo}");
    assert_eq!(found.len(), wanted.len(), "{what}: {found:?}, wanted {wanted:?}");
    assert!(!wanted.is_empty(), "{what}: no kick");
    for (kick, wanted) in found.iter().zip(&wanted) {
        let off = (kick.at - wanted) * 1000.0 / f64::from(rate);
        assert!(off.abs() < 0.1, "{what}: a kick is {off:.3} ms off");
        assert!(kick.db.abs() < 0.1, "{what}: a kick is {:.2} dB louder", kick.db);
        assert!(kick.rest < -60.0, "{what}: {:.1} dB are left without the kick", kick.rest);
    }
}

fn the_first_kick_after_each_return_is_whole_and_in_time(play: Play) {
    for kind in KINDS {
        for (rate, tempo) in [
            (44_100, -0.16),
            (44_100, 0.0),
            (44_100, 0.06),
            (48_000, -0.03),
            (48_000, 0.16),
            (96_000, -0.08),
            (96_000, 0.16),
        ] {
            right_kicks(play, &Case { rate, tempo, before: tempo, kind });
        }
    }
}

fn the_first_kick_is_in_time_when_the_tempo_moved_in_secret(play: Play) {
    for kind in KINDS {
        for (before, tempo) in [(0.0, 0.16), (0.16, -0.16), (0.04, 0.0)] {
            right_kicks(play, &Case { rate: 44_100, tempo, before, kind });
        }
    }
}

/// The time target with key lock is 1 ms, also for a kick that comes 10 ms after the return, when the sound is natural.
///
/// Only on the real deck: the reference has no sound of key lock, so no deck has confirmed this test yet.
#[test]
fn with_key_lock_the_first_kick_is_within_a_millisecond() {
    let mut worst = 0.0_f64;
    for rate in [44_100, 48_000] {
        for kind in KINDS {
            for (before, tempo) in [(0.16, 0.16), (-0.16, -0.16), (0.06, 0.06), (0.0, -0.06), (0.0, 0.0)] {
                for early in [40.0, 10.0] {
                    let case = Case { rate, tempo, before, kind };
                    let play = |rate: u32, script: &Script| {
                        let mut script = script.clone();
                        // Key lock keeps the pitch and the length of a kick.
                        script.presses.insert(1, script.presses[0].clone());
                        script.presses[1].press = Press::KeyLock(true);
                        locked(rate, &script, 256)
                    };
                    let (found, wanted) = kicks_at_normal_pitch(play, &case, early);
                    let what =
                        format!("{kind:?} at {rate} Hz, tempo {before} then {tempo}, {early} ms before the kick");
                    let first = wanted.first().copied().unwrap_or(f64::NAN);
                    let near = found.iter().map(|kick| (kick.at - first) * 1000.0 / f64::from(rate));
                    let off = near.min_by(|one, two| one.abs().total_cmp(&two.abs())).unwrap_or(f64::INFINITY);
                    assert!(off.abs() < 1.0, "{what}: the first kick is {off:.2} ms off");
                    worst = worst.max(off.abs());
                }
            }
        }
    }
    println!("the worst kick is {worst:.2} ms off");
}

/// Like [`kicks_after`], for a sound that keeps the pitch of the track.
fn kicks_at_normal_pitch(
    play: impl Fn(u32, &Script) -> Recording,
    case: &Case,
    early: f64,
) -> (Vec<measure::Kick>, Vec<f64>) {
    let kept = std::cell::RefCell::new(Recording::default());
    let keep = |rate: u32, script: &Script| {
        let played = play(rate, script);
        *kept.borrow_mut() = played.clone();
        played
    };
    let (_, wanted) = kicks_after(keep, case, early);
    let first = wanted.first().copied().unwrap_or(0.0);
    let ms = |ms: f64| ms * f64::from(case.rate) / 1000.0;
    // From the end of the blend of the return to a moment before the next kick.
    let from = (first - ms(early - 5.0).min(ms(5.0))) as usize;
    let sound = kept.into_inner().sound;
    let mut found = measure::kicks(&sound[from..from + ms(250.0) as usize], case.rate, 1.0);
    found.iter_mut().for_each(|kick| kick.at += from as f64);
    (found, wanted)
}

/// The loudest click of each return, in low notes.
fn clicks(play: impl Fn(u32, &Script) -> Recording, limit: f64) {
    for rate in [44_100, 48_000, 96_000] {
        let ms = |ms: u64| ms * u64::from(rate) / 1000;
        let gap = rate as usize / 10;
        let track = load_with(rate, &soft_low_notes(rate, rate as usize * 4), even(u64::from(rate) * 4, gap as u64));
        for (kind, wheel) in [
            (Kind::Exit, Wheel::JOG),
            (Kind::Hand, Wheel::JOG),
            (Kind::Hand, Wheel::TRACKPAD),
            (Kind::Pause, Wheel::JOG),
            (Kind::HandInLoop, Wheel::JOG),
        ] {
            for (tempo, back) in [(-0.16, 900), (0.0, 937), (0.07, 951), (0.16, 900)] {
                let common = Script::new(ms(1_500))
                    .press(0, track.clone())
                    .press(0, Press::Slip(true))
                    .press(0, Press::Tempo(tempo))
                    .press(0, Press::Play)
                    .press(ms(700), Press::Tempo(-tempo));
                let actions = action(kind, rate, wheel, ms(200), ms(back));
                let played = play(rate, &together(&common, actions));
                assert!(played.blocks.last().is_some_and(|block| block.status.slip), "slip is off");
                let from = ms(100) as usize;
                let click = measure::click(&played.sound[from..], rate);
                assert!(
                    click.db < limit,
                    "{kind:?} at {rate} Hz and {tempo}, back at {back} ms: {:.1} dB at {} ms",
                    click.db,
                    (from + click.frame) * 1000 / rate as usize
                );
            }
        }
    }
}

fn no_return_clicks(play: Play) {
    clicks(play, -80.0);
}

/// Only on the real deck: the reference has no sound of key lock, so no deck has confirmed this test yet.
#[test]
fn no_return_clicks_with_key_lock() {
    let play = |rate: u32, script: &Script| {
        let mut script = script.clone();
        script.presses.insert(1, script.presses[0].clone());
        script.presses[1].press = Press::KeyLock(true);
        locked(rate, &script, 256)
    };
    clicks(play, -80.0);
}

fn a_return_during_another_blend_does_not_click(play: Play) {
    let (_, track) = notes(150_000);
    // The jumps of the loop are at 24496, 29296 and so on, and their blends come before them.
    for back in [29_296 - LAP + 10, 29_296 - LAP / 2, 29_100, 29_295, 29_296, 29_306] {
        let looped = slipping(track.clone(), 60_000).press(19_696, Press::LoopBeats(1.0)).press(back, Press::LoopExit);
        // And a hand that comes and goes while the blend of that return goes on.
        for twice in [false, true] {
            let mut script = looped.clone();
            if twice {
                script = still_hand(script, 1, back + 50, back + 130);
            }
            let played = play(R, &script);
            place_is(&played, 40_000, line(40_000));
            let click = measure::click(&played.sound[5_000..], R);
            assert!(click.db < -80.0, "back at {back}, {twice}: {:.1} dB at {}", click.db, 5_000 + click.frame);
        }
    }
}

/// The measures of this file hear a return without a blend, and one that is 2 ms late.
#[test]
fn the_measures_hear_the_mistakes() {
    let deck = |mistake| move |rate: u32, script: &Script| SlipDeck::new(rate, Some(mistake)).play(script);
    let cut = std::panic::catch_unwind(|| clicks(deck(Mistake::HardCut), -80.0));
    assert!(cut.is_err(), "nobody hears a return without a blend");
    let case = Case { rate: 44_100, tempo: 0.0, before: 0.0, kind: Kind::Pause };
    let (found, wanted) = kicks_after(deck(Mistake::StartsLate), &case, 40.0);
    let off = (found[0].at - wanted[0]) * 1000.0 / 44_100.0;
    assert!((off - 2.0).abs() < 0.05, "a start that is 2 ms late is measured at {off:.2} ms");
    for back in BACK {
        // The loop begins again just before the end of the blend or the start, and just after it.
        for early in [back.whole - 1, back.whole + 1] {
            let two = deck(Mistake::TwoBlends);
            let late = std::panic::catch_unwind(|| first_kick_of_the_loop(two, back, early));
            assert!(late.is_err(), "{back:?}, {early} frames before: nobody hears a blend that comes too late");
        }
    }
}

/// A way back into a loop, and the frames after which its sound is whole: the blend of a hand, or the start of Play.
#[derive(Debug, Clone, Copy)]
struct Back {
    by_play: bool,
    whole: u64,
}

const BACK: [Back; 2] = [Back { by_play: false, whole: SHORT }, Back { by_play: true, whole: S }];

/// Rule 72. The loop has a kick on its start and none after its end, so a blend that comes too late loses the kick.
fn the_first_kick_of_the_loop_is_whole_after_a_return_just_before_it(play: Play) {
    for back in BACK {
        let whole = back.whole;
        let before = [1, whole / 2, whole - 1, whole, whole + 1];
        let after = [whole + SHORT / 2, whole + SHORT - 1, whole + SHORT, whole + 2 * SHORT, whole + LAP];
        for early in before.into_iter().chain(after) {
            first_kick_of_the_loop(play, back, early);
        }
    }
}

/// The return comes `early` frames before the loop begins again.
fn first_kick_of_the_loop(play: impl Fn(u32, &Script) -> Recording, back: Back, early: u64) {
    let beats: Vec<f64> = (0..8).map(|beat| f64::from(beat) * 24_000.0 + 9_600.0).collect();
    let kicks: Vec<f64> = beats.iter().copied().filter(|kick| *kick != 105_600.0).collect();
    let sound = tracks::kicks(R, 200_000, &kicks);
    let track = load_with(R, &sound, Beats::new(beats));
    // The loop goes from 9600 to 105600. It begins again at output frame 105696.
    let next = 105_696;
    let at = next - early;
    let common = playing(track, 120_000).press(9_800, Press::Quantize(true));
    let from_before = common.clone().press(9_800, Press::LoopBeats(4.0)).press(20_000, Press::Slip(true));
    let in_slip = common.press(9_800, Press::Slip(true)).press(9_800, Press::LoopBeats(4.0));
    for script in [from_before, in_slip] {
        let script = if back.by_play {
            script.press(80_000, Press::Play).press(at, Press::Play)
        } else {
            still_hand(script, 1, 80_000, at)
        };
        let played = play(R, &script);
        // Rule 32: the position stays in the old lap until the next one begins. During a start it is the starting point.
        let gone = if back.by_play { S } else { 1 };
        let place = if early > gone { 105_600 - (early - gone) } else { 9_600 + (gone - early) };
        place_is(&played, at + 1, place as f64);
        let clean = next.max(at + back.whole);
        is_the_file(&played.sound, clean, 120_000, &sound, 9_600 + clean - next);
        if early >= back.whole {
            let kicks = measure::kicks(&played.sound[next as usize - 480..], R, 1.0);
            let kick = kicks.first().expect("the first kick of the loop");
            let off = (kick.at - 480.0) * 1000.0 / f64::from(R);
            assert!(off.abs() < 0.1, "{back:?}, {early} frames before: the kick is {off:.2} ms off");
            assert!(kick.db.abs() < 0.1, "{back:?}, {early} frames before: the kick is at {:.2} dB", kick.db);
        }
    }
}
