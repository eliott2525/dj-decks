//! The sound of a file that is still being decoded stops before the end of a loop, and comes back during the blend of the
//! jump (rule 37), with a tempo (rule 43) and with key lock (rule 53).

use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, KEY_LOCK_READY_MS, LOOP_LONG_MS, Loaded, Press, STOP_MS, Stamped, State,
    Stretch, Track, frames_in,
};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate: the rise of a start.
const S: u64 = 88;
const TEMPO: f64 = 0.08;
const START: u64 = 3 * CHUNK as u64 + 1000;
/// Just after the part that is decoded at first, so the sound stops before the blend begins.
const END: u64 = FIRST as u64 + 3000;
const FIRST: usize = 7 * CHUNK;
const PLACES: usize = 14 * CHUNK;

/// A grain machine that must not be heard: the sound that comes back is natural for longer than these tests last.
struct Loud;

impl Stretch for Loud {
    fn hop(&self) -> usize {
        64
    }
    fn reach(&self) -> usize {
        1024
    }
    fn behind(&self) -> usize {
        64
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {}
    fn grain(&mut self, _: &[Frame], _: usize, out: &mut [Frame]) {
        out.fill([1.0; 2]);
    }
}

/// The output frame that plays a place before the first jump.
fn when(place: u64) -> u64 {
    S + (place as f64 / (1.0 + TEMPO)).ceil() as u64
}

/// Plays a track that says its place, and decodes the rest of it at the output frame `at`. Gives the places that sound.
fn play(key_lock: bool, at: u64, presses: &[(u64, Press)], until: u64, block: usize) -> (Vec<f64>, Said) {
    let frames: Vec<Frame> = (0..PLACES).map(|p| [p as f32 / PLACES as f32 / 2.0; 2]).collect();
    let (mut writer, track) = Track::new(R, None);
    writer.push(&frames[..FIRST]).unwrap();
    let mut deck = Engine::with_key_lock(R, Some(|_| Box::new(Loud)));
    deck.set_loop_blend(LOOP_LONG_MS);
    let mut press = |at: u64, press: Press| {
        assert!(deck.press(Stamped { press, at, heard: at }).is_ok(), "the deck refused a press");
    };
    let beats = Arc::new(Beats::new([START as f64, END as f64]));
    press(0, Press::Load(Loaded { track, beats }));
    press(0, Press::Quantize(true));
    press(0, Press::Tempo(TEMPO));
    press(0, Press::KeyLock(key_lock));
    press(0, Press::Play);
    press(when(START), Press::LoopIn);
    press(when(FIRST as u64) - 4000, Press::LoopOut);
    for (at, what) in presses {
        press(*at, what.clone());
    }
    let mut sound = vec![[0.0; 2]; until as usize];
    let (before, after) = sound.split_at_mut(at as usize);
    before.chunks_mut(block).for_each(|part| deck.render(part));
    writer.push(&frames[FIRST..]).unwrap();
    writer.finish();
    after.chunks_mut(block).for_each(|part| deck.render(part));
    let status = deck.status();
    assert_eq!(status.state, State::Playing);
    let places = sound.iter().map(|f| f64::from(f[0]) * PLACES as f64 * 2.0).collect();
    (places, Said { position: status.position, missing: status.missing })
}

/// What the deck says at the end.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Said {
    position: f64,
    missing: u64,
}

const LENGTH: f64 = (END - START) as f64;

#[test]
fn the_new_lap_sounds_alone_after_a_hole() {
    let jump = when(END);
    let blend = frames_in(LOOP_LONG_MS, R);
    for key_lock in [false, true] {
        for back in [blend - 1, 1200, 700, 300, 1] {
            let at = jump - back;
            let until = jump + 600;
            let (sound, said) = play(key_lock, at, &[], until, 64);
            let name = format!("key lock {key_lock}, back {back} before the jump");
            assert!(said.missing > 0, "{name}: no hole");
            assert!(sound[at as usize - 1] == 0.0, "{name}: still sounds");
            // The natural sound comes back at the speed of the track, and the other one at the speed of the slider.
            let speed = if key_lock { 1.0 } else { 1.0 + TEMPO };
            let begins = (at - S) as f64 * (1.0 + TEMPO) - LENGTH;
            for n in at + S..until {
                let wanted = begins + (n - at) as f64 * speed;
                let place = sound[n as usize];
                assert!((place - wanted).abs() < 0.5, "{name}: {place} at {n}, not {wanted}");
            }
            for block in [1, 7] {
                assert!(play(key_lock, at, &[], until, block) == (sound.clone(), said), "{name}: blocks");
            }
        }
    }
}

/// An Exit takes the deck back to the lap that is heard, with a blend from the new lap that sounds alone.
#[test]
fn an_exit_then_goes_back_with_a_blend() {
    let jump = when(END);
    for key_lock in [false, true] {
        let (at, exit) = (jump - 1200, jump - 700);
        // Just before the machine is ready.
        let until = at + frames_in(KEY_LOCK_READY_MS, R);
        let (sound, said) = play(key_lock, at, &[(exit, Press::LoopExit)], until, 64);
        let name = format!("key lock {key_lock}");
        let straight = (until - S) as f64 * (1.0 + TEMPO);
        assert!((said.position - straight).abs() < 1e-6, "{name}: {said:?}, not {straight}");
        // The two laps are far apart, so a jump without a blend would be a step of thousands of places.
        let steps = sound.windows(2).skip((at + S) as usize).map(|two| (two[1] - two[0]).abs());
        let (n, biggest) = steps.enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let most = LENGTH / 700.0 * 3.0;
        assert!(biggest < most, "{name}: a step of {biggest} at {n} after the sound came back");
        let last = sound[until as usize - 1];
        let drift = (until - at) as f64 * TEMPO;
        assert!((last - straight).abs() < drift + 2.0, "{name}: {last}, not {straight}");
        for block in [1, 7] {
            let again = play(key_lock, at, &[(exit, Press::LoopExit)], until, block);
            assert!(again == (sound.clone(), said), "{name}: blocks of {block} matter");
        }
    }
}

/// The fall before a hole lasts 10 ms, and nothing sounds after it until the file goes on.
#[test]
fn the_hole_is_silent() {
    let at = when(END) - 300;
    for key_lock in [false, true] {
        let (sound, said) = play(key_lock, at, &[], at + 500, 64);
        let begins = sound.iter().skip(S as usize + 10).position(|&p| p == 0.0).unwrap() as u64 + S + 10;
        assert!(begins + 100 < at, "key lock {key_lock}: silent from {begins}, sound back at {at}");
        assert!(sound[begins as usize..at as usize].iter().all(|&p| p == 0.0), "key lock {key_lock}: not silent");
        assert_eq!(said.missing, at - begins, "key lock {key_lock}: a stop of {STOP_MS} ms");
    }
}
