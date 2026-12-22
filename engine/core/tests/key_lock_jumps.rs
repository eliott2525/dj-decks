//! Presses just before and during the blend of a loop, while one way of reading takes over from another (rules 31, 48, 50
//! and 51). None of them may click.

use deck_core::{
    Beats, Deck, Engine, Frame, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, LOOP_LONG_MS, LOOP_MS, Loaded, Press, Stamped,
    Stretch, Track, frames_in,
};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate: the rise of a start.
const S: u64 = 88;
const TEMPO: f64 = 0.06;
const START: u64 = 2_400;
const END: u64 = 6_900;
/// The sound of the track goes round in this many frames. The loop is one and an eighth of it, so its two ends are far
/// apart, and a lap that is read at the wrong moment can be heard.
const ROUND: f64 = 4_000.0;
/// -80 dB.
const QUIET: f64 = 1e-4;

/// A grain machine that gives back its material along the line, without any grain to hear.
struct Follow;

const HOP: usize = 64;
const REACH: usize = 1024;

impl Stretch for Follow {
    fn hop(&self) -> usize {
        HOP
    }
    fn reach(&self) -> usize {
        REACH
    }
    fn behind(&self) -> usize {
        HOP
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {}
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let moved = moved.min(REACH);
        for (i, frame) in out.iter_mut().enumerate() {
            let place = (REACH - moved) as f32 + (moved * i) as f32 / HOP as f32;
            let (whole, part) = (place as usize, place.fract());
            *frame = [0, 1].map(|side| material[whole][side] * (1.0 - part) + material[whole + 1][side] * part);
        }
    }
}

/// The biggest corner of a sound: how far a frame lies from the line through the two before it. A click of any size is a
/// corner of that size, and this sound has none.
fn corner(sound: &[Frame]) -> (usize, f64) {
    let bend = |three: &[Frame]| {
        let side = |s: usize| (f64::from(three[2][s]) - 2.0 * f64::from(three[1][s]) + f64::from(three[0][s])).abs();
        side(0).max(side(1))
    };
    sound.windows(3).map(bend).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// Plays the loop with `presses(at, key_lock)`, for each `at` from 15 ms before its blend to the end of it.
fn sweep(presses: impl Fn(u64, bool) -> Vec<(u64, Press)>) {
    for ms in [LOOP_MS, LOOP_LONG_MS] {
        sweep_with(ms, &presses);
    }
}

/// The same with blends of `ms` milliseconds.
fn sweep_with(ms: f64, presses: impl Fn(u64, bool) -> Vec<(u64, Press)>) {
    let turn = |p: u64| p as f64 / ROUND * std::f64::consts::TAU;
    let frames: Vec<Frame> = (0..20_000).map(|p| [0.25 * turn(p).sin() as f32, 0.25 * turn(p).cos() as f32]).collect();
    let track = Track::from_frames(R, &frames);
    let beats = Arc::new(Beats::new([START as f64, END as f64]));
    let blend = frames_in(ms, R);
    let begins = when(END) - blend;
    // Long enough for the machine to get ready again after the last press.
    let until = begins + 2 * blend + frames_in(KEY_LOCK_READY_MS + 2.0 * KEY_LOCK_BLEND_MS, R);
    for key_lock in [false, true] {
        for at in (begins - frames_in(15.0, R)..=begins + blend).step_by(47) {
            let play = |block: usize| {
                let mut deck = Engine::with_key_lock(R, Some(|_| Box::new(Follow)));
                deck.set_loop_blend(ms);
                let mut press = |at: u64, press: Press| {
                    assert!(deck.press(Stamped { press, at, heard: at }).is_ok(), "the deck refused a press");
                };
                press(0, Press::Load(Loaded { track: track.clone(), beats: beats.clone() }));
                press(0, Press::Quantize(true));
                press(0, Press::Tempo(TEMPO));
                press(0, Press::KeyLock(key_lock));
                press(0, Press::Play);
                press(when(START), Press::LoopIn);
                for (at, what) in presses(at, key_lock) {
                    press(at, what);
                }
                let mut sound = vec![[0.0; 2]; until as usize];
                sound.chunks_mut(block).for_each(|part| deck.render(part));
                let status = deck.status();
                assert!(status.looping.is_some() && status.position < END as f64, "no jump: {status:?}");
                sound.split_off(when(START) as usize)
            };
            let sound = play(64);
            let (n, size) = corner(&sound);
            let after = |n: u64| n as f64 - begins as f64;
            let (pressed, clicked) = (after(at), after(when(START) + n as u64));
            let db = 20.0 * size.log10();
            assert!(
                size < QUIET,
                "blend of {ms} ms, pressed {pressed} after it began, key lock {key_lock}: {db:.1} dB at {clicked}"
            );
            for block in [1, 7] {
                assert!(play(block) == sound, "pressed at {pressed}, key lock {key_lock}: blocks of {block} matter");
            }
        }
    }
}

/// The output frame that plays a place before the first jump.
fn when(place: u64) -> u64 {
    S + (place as f64 / (1.0 + TEMPO)).ceil() as u64
}

/// Loop out long before the jump, so the machine has it in its material.
fn early() -> (u64, Press) {
    (when(START) + 200, Press::LoopOut)
}

/// The second press comes this long after the first one.
fn soon() -> u64 {
    frames_in(2.0, R)
}

#[test]
fn loop_out() {
    sweep(|at, _| vec![(at, Press::LoopOut)]);
}

#[test]
fn the_button() {
    sweep(|at, on| vec![early(), (at, Press::KeyLock(!on))]);
}

#[test]
fn a_tempo_move() {
    sweep(|at, _| vec![early(), (at, Press::Tempo(0.02))]);
}

#[test]
fn loop_out_and_the_button() {
    sweep(|at, on| vec![(at, Press::LoopOut), (at + soon(), Press::KeyLock(!on))]);
}

#[test]
fn loop_out_and_a_tempo_move() {
    sweep(|at, _| vec![(at, Press::LoopOut), (at + soon(), Press::Tempo(0.02))]);
}

#[test]
fn the_button_two_times() {
    sweep(|at, on| vec![early(), (at, Press::KeyLock(!on)), (at + soon(), Press::KeyLock(on))]);
}

/// Each frame of this track says its place.
const PLACES: f32 = 20_000.0;

/// Plays the track of the places at +6% with these presses and blends of `ms` milliseconds. Gives the places that sound,
/// and the positions.
fn places(ms: f64, presses: &[(u64, Press)], until: u64) -> Vec<(f64, f64)> {
    let frames: Vec<Frame> = (0..PLACES as usize).map(|p| [p as f32 / PLACES; 2]).collect();
    let beats = Arc::new(Beats::new([START as f64, END as f64]));
    let mut deck = Engine::with_key_lock(R, Some(|_| Box::new(Follow)));
    deck.set_loop_blend(ms);
    let mut press = |at: u64, press: Press| {
        assert!(deck.press(Stamped { press, at, heard: at }).is_ok(), "the deck refused a press");
    };
    press(0, Press::Load(Loaded { track: Track::from_frames(R, &frames), beats }));
    press(0, Press::Quantize(true));
    press(0, Press::Tempo(TEMPO));
    press(0, Press::KeyLock(true));
    press(0, Press::Play);
    press(when(START), Press::LoopIn);
    for (at, what) in presses {
        press(*at, what.clone());
    }
    let play = |_| {
        let position = deck.status().position;
        let mut out = [[0.0; 2]];
        deck.render(&mut out);
        (f64::from(out[0][0] * PLACES), position)
    };
    (0..until).map(play).collect()
}

/// Rule 51: a press that comes after the machine has read the jump changes nothing until the blend. Where the blend ends,
/// the new sound is on the line, and it stays near it until the machine is back.
#[test]
fn a_late_press_changes_the_sound_only_in_the_blend_and_lands_on_the_line() {
    for ms in [LOOP_MS, LOOP_LONG_MS] {
        let blend = frames_in(ms, R);
        let jump = when(END);
        // Until the next blend begins.
        let until = jump + ((END - START) as f64 / (1.0 + TEMPO)) as u64 - blend - 64;
        let straight = places(ms, &[], until);
        let looped = places(ms, &[early()], until);
        for before in [1100, 900, 700, 500, 441, 300, 221] {
            let at = jump - before;
            let begins = at.max(jump - blend) as usize;
            for (name, presses, old) in [
                ("Loop out", vec![(at, Press::LoopOut)], &straight),
                ("Exit", vec![early(), (at, Press::LoopExit)], &looped),
            ] {
                let heard = places(ms, &presses, until);
                let first = heard.iter().zip(old).position(|(a, b)| a.0 != b.0).unwrap();
                assert!(
                    first >= begins,
                    "{ms} ms, {name} {before} before the jump: the sound changed at {first}, before {begins}"
                );
                for (n, (place, position)) in heard.iter().enumerate().skip(jump as usize) {
                    let since = n as f64 - jump as f64;
                    // The natural sound leaves the line at the speed of the slider, for 60 ms and the blend of 10 ms.
                    let most = 1.0 + if since < 3200.0 { TEMPO * since } else { 0.0 };
                    assert!(
                        (place - position).abs() < most,
                        "{ms} ms, {name} {before} before: {place} at {position}, {since} after"
                    );
                }
            }
        }
    }
}
