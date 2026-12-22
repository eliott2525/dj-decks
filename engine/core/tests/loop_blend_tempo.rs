//! The length of the blend as a setting, together with tempo and key lock (rules 31, 46 and 51).

use deck_core::{
    Beats, Deck, Engine, Frame, LOOP_LONG_MS, LOOP_SHORT_MS, Loaded, Press, Stamped, State, Stretch, Track, blend_at,
};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate: the rise of a start.
const S: u64 = 88;
const TEMPO: f64 = 0.08;
/// The loop. Its first half is on the right side, and so is what comes before. The rest is on the left. So during a jump
/// the left side is the volume of the old lap, and the right side that of the new one.
const START: u64 = 10_000;
const END: u64 = 24_000;
const HALF: u64 = 17_000;

/// A grain machine that gives back its material along the line.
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

/// The first output frame at a place, on the straight line.
fn when(place: f64) -> u64 {
    S + (place / (1.0 + TEMPO) - 1e-6).ceil() as u64
}

/// The frame of jump `lap`.
fn jump(lap: u64) -> u64 {
    when((START + lap * (END - START)) as f64)
}

fn in_frames(ms: f64) -> u64 {
    (ms * f64::from(R) / 1000.0) as u64
}

/// Plays three jumps. `set` holds output frames and the length that is set there. Gives the sound.
fn play(key_lock: bool, set: &[(u64, f64)], block: usize) -> Vec<Frame> {
    let frames: Vec<Frame> = (0..60_000).map(|p| if p < HALF { [0.0, 1.0] } else { [1.0, 0.0] }).collect();
    let mut deck = Engine::with_key_lock(R, Some(|_| Box::new(Follow)));
    let mut press = |at: u64, press: Press| {
        assert!(deck.press(Stamped { press, at, heard: at }).is_ok(), "the deck refused a press");
    };
    let beats = Arc::new(Beats::new([START as f64, END as f64]));
    press(0, Press::Load(Loaded { track: Track::from_frames(R, &frames), beats }));
    press(0, Press::Quantize(true));
    press(0, Press::Tempo(TEMPO));
    press(0, Press::KeyLock(key_lock));
    press(0, Press::Play);
    press(when(START as f64), Press::LoopIn);
    press(when(20_000.0), Press::LoopOut);
    let mut sound = vec![[0.0; 2]; jump(3) as usize + 3000];
    let mut done = 0;
    let end = sound.len();
    for (at, ms) in set.iter().copied().chain([(end as u64, LOOP_LONG_MS)]) {
        sound[done..at as usize].chunks_mut(block).for_each(|part| deck.render(part));
        done = at as usize;
        deck.set_loop_blend(ms);
    }
    let status = deck.status();
    assert!(status.state == State::Playing && status.looping.is_some(), "{status:?}");
    sound
}

/// Checks that jump `lap` has a blend of `ms` that ends on it. With key lock the material has the blend, so it goes by a
/// little faster, and one frame of it may be on the other side of the jump.
fn check_jump(sound: &[Frame], lap: u64, ms: f64, in_material: bool, name: &str) {
    let len = in_frames(ms);
    let speed = if in_material { 1.0 + TEMPO } else { 1.0 };
    for n in jump(lap) - 3000..jump(lap) + 3000 {
        let [old, new] = sound[n as usize];
        assert!((old + new - 1.0).abs() < 4e-3, "{name}: {} at {n} around jump {lap}", old + new);
        let left = (jump(lap) as f64 - n as f64) * speed;
        let wanted = |left: f64| blend_at((len as f64 - left).max(0.0) as usize, len as usize)[1];
        let (low, high) = (wanted(left + 2.0), wanted(left - 2.0));
        let from = jump(lap) as f64 - n as f64;
        assert!(
            new > low - 5e-3 && new < high + 5e-3,
            "{name}: {new} at {from} before jump {lap}, not {low} to {high}"
        );
    }
}

/// Rule 31 with key lock and without it: the setting says how long each blend lasts that hasn't begun.
#[test]
fn the_blend_has_the_length_of_the_setting_at_plus_8() {
    for key_lock in [false, true] {
        for ms in [LOOP_SHORT_MS, 10.0, LOOP_LONG_MS] {
            let sound = play(key_lock, &[(0, ms)], 256);
            for lap in 1..=3 {
                check_jump(&sound, lap, ms, key_lock, &format!("{ms} ms, key lock {key_lock}"));
            }
        }
    }
}

/// The setting changes while the loop runs: long before a jump, when the machine has already read it, during a blend, and
/// after it. A blend that has begun keeps its length, and the next ones have the new one.
#[test]
fn a_new_length_counts_from_the_next_blend_while_a_loop_runs() {
    for key_lock in [false, true] {
        for (first, then) in [
            (LOOP_LONG_MS, 5.0),
            (LOOP_LONG_MS, 10.0),
            (10.0, 5.0),
            (5.0, 10.0),
            (10.0, LOOP_LONG_MS),
            (5.0, LOOP_LONG_MS),
        ] {
            let longest = in_frames(first.max(then)) as i64;
            for before in [6000, 3500, longest + 700, longest + 60, longest + 1, in_frames(first) as i64 / 2, -1, -200]
            {
                let at = (jump(2) as i64 - before) as u64;
                let name = format!("{first} to {then} ms, {before} before a jump, key lock {key_lock}");
                let sound = play(key_lock, &[(0, first), (at, then)], 256);
                let begun = before < longest;
                check_jump(&sound, 1, first, key_lock, &name);
                check_jump(&sound, 3, then, key_lock, &name);
                if begun {
                    // On its way when the setting changed, or already over.
                    if before <= in_frames(first) as i64 {
                        check_jump(&sound, 2, first, key_lock, &name);
                    }
                } else if !key_lock || before > 3000 {
                    check_jump(&sound, 2, then, key_lock, &name);
                }
                for (n, f) in sound.iter().enumerate().skip(S as usize + 100) {
                    assert!((f[0] + f[1] - 1.0).abs() < 4e-3, "{name}: {f:?} at {n}");
                }
                assert!(play(key_lock, &[(0, first), (at, then)], 7) == sound, "{name}: the blocks matter");
            }
        }
    }
}
