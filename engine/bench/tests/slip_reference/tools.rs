//! What the `slip_` tests share: tracks, scripts, and a way to run each test on both decks.

use super::SlipDeck;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_bench::tracks;
use deck_core::{
    Beats, Engine, Frame, LOOP_MS, LOOP_SHORT_MS, Loaded, Press, SILENCE, START_MS, STOP_MS, State, Status, Track,
    Wheel, blend_at, rise,
};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Plays a script on a new deck for a sound card with this rate, with a status after each output frame.
pub type Play = fn(u32, &Script) -> Recording;

pub fn reference(rate: u32, script: &Script) -> Recording {
    SlipDeck::new(rate, None).play(script)
}

pub fn engine(rate: u32, script: &Script) -> Recording {
    run(&mut Engine::new(rate), script, &Blocks::Same(1))
}

/// The real deck with key lock, as the tests of step 3 make it.
pub fn locked(rate: u32, script: &Script, block: usize) -> Recording {
    run(&mut Engine::with_key_lock(rate, Some(stretch_own::make)), script, &Blocks::Same(block))
}

/// Runs each test on the reference deck and on the real one: `reference_deck::name` and `real_deck::name`.
#[macro_export]
macro_rules! on_both_slip_decks {
    ($($(#[$note:meta])* $name:ident,)*) => {
        mod reference_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::slip_reference::tools::reference); })*
        }
        mod real_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::slip_reference::tools::engine); })*
        }
    };
}

/// Most tests use this rate for the file and the card.
pub const R: u32 = 48_000;

const fn frames(ms: f64) -> u64 {
    (ms * R as f64 / 1000.0) as u64
}

/// 2 ms: a start.
pub const S: u64 = frames(START_MS);
/// 10 ms: a stop, a touch and a move of the tempo.
pub const F: u64 = frames(STOP_MS);
/// 5 ms: the blend of a return.
pub const SHORT: u64 = frames(LOOP_SHORT_MS);
/// The blend of a loop, when half the loop isn't shorter.
pub const LAP: u64 = frames(LOOP_MS);
/// A beat of [`notes`]: 100 ms, so every size down to 1/32 is a whole number of frames.
pub const BEAT: u64 = 4800;

/// How far two right decks can be where the sound is read between two frames.
pub const FILTERED: f64 = 1.3e-4;
/// How far two right places can be, in track frames.
pub const PLACE: f64 = 1e-3;

pub fn load(rate: u32, frames: &[Frame]) -> Press {
    load_with(rate, frames, Beats::default())
}

pub fn load_with(rate: u32, frames: &[Frame], beats: Beats) -> Press {
    Press::Load(Loaded { track: Track::from_frames(rate, frames), beats: Arc::new(beats) })
}

/// Low notes that start and stop softly, so every click in the sound was made by the deck.
pub fn soft_low_notes(rate: u32, frames: usize) -> Vec<Frame> {
    let mut notes = tracks::low_notes(rate, frames);
    let edge = rise((rate as usize / 50).min(frames / 2));
    for (i, volume) in edge.iter().enumerate() {
        for at in [i, frames - 1 - i] {
            notes[at] = notes[at].map(|side| side * volume);
        }
    }
    notes
}

/// Low notes, with a beat every [`BEAT`] frames from the first frame on.
pub fn notes(frames: usize) -> (Vec<Frame>, Press) {
    let sound = soft_low_notes(R, frames);
    let press = load_with(R, &sound, even(frames as u64, BEAT));
    (sound, press)
}

pub fn even(frames: u64, gap: u64) -> Beats {
    Beats::new((0..=frames / gap).map(|beat| (beat * gap) as f64))
}

/// A deck that plays `track` from its first frame, at normal speed. Just before output frame `n` it is at track frame
/// `n - 96`.
pub fn playing(track: Press, frames: u64) -> Script {
    Script::new(frames).press(0, track).press(0, Press::Play)
}

/// The same with slip on.
pub fn slipping(track: Press, frames: u64) -> Script {
    Script::new(frames).press(0, track).press(0, Press::Slip(true)).press(0, Press::Play)
}

/// The place of such a deck when nothing happens.
pub fn line(n: u64) -> f64 {
    n as f64 - S as f64
}

/// A loop from track frame 9904 to 19504, turned on at output frame 19600.
pub fn looped(script: Script) -> Script {
    script.press(10_000, Press::LoopIn).press(19_600, Press::LoopOut)
}

/// A hand that comes at `from`, stands still and lets go at `to`.
pub fn still_hand(script: Script, touch: u64, from: u64, to: u64) -> Script {
    moved_hand(script, touch, from, to, 0.0)
}

/// A hand that comes at `from`, moves at a steady `speed` and lets go at `to` while it moves.
pub fn moved_hand(mut script: Script, touch: u64, from: u64, to: u64, speed: f64) -> Script {
    let gone = |n: u64| speed * (n - from) as f64 / f64::from(R);
    for n in (from..to).step_by(384) {
        script = script.hand(n, touch, gone(n));
    }
    script.release(to, touch, gone(to))
}

/// A hand that scratches `turns` times a second, `wide` seconds of music each way. It begins and ends at rest.
pub fn scratch(mut script: Script, rate: u32, touch: u64, from: u64, to: u64, wide: f64, turns: f64) -> Script {
    let every = match script.wheel.unwrap_or(Wheel::TRACKPAD) {
        wheel if wheel == Wheel::JOG => u64::from(rate) / 1000,
        _ => u64::from(rate) / 125,
    };
    let edge = f64::from(rate) / 10.0;
    let gone = |n: u64| {
        let soft = deck_core::soft((n - from) as f64 / edge) * deck_core::soft((to - n) as f64 / edge);
        wide * soft * (TAU * turns * (n - from) as f64 / f64::from(rate)).sin()
    };
    for n in (from..to).step_by(every as usize) {
        script = script.hand(n, touch, gone(n));
    }
    script.release(to, touch, gone(to))
}

/// A push of the edge from output frame `from` for `frames`, from `before` to `before + way` seconds of music in all.
pub fn push(mut script: Script, rate: u32, from: u64, frames: u64, before: f64, way: f64) -> Script {
    for k in (0..=frames).step_by(rate as usize / 125) {
        script = script.nudge(from + k, before + way * k as f64 / frames as f64);
    }
    script.nudge(from + frames, before + way)
}

/// Two scripts for the same track in one. At the same output frame, the presses of `common` come first.
pub fn together(common: &Script, more: Script) -> Script {
    let mut both = common.clone();
    both.presses.extend(more.presses);
    both.presses.sort_by_key(|press| press.at);
    both.hands.extend(more.hands);
    both.hands.sort_by_key(|hand| hand.at);
    both.nudges.extend(more.nudges);
    both.nudges.sort_by_key(|nudge| nudge.at);
    both.wheel = more.wheel.or(both.wheel);
    both
}

/// Where the deck stood just before output frame `n`, before the presses of that frame.
#[track_caller]
pub fn before(recording: &Recording, n: u64) -> Status {
    let status = recording.blocks[n as usize - 1].status;
    assert_eq!(status.frame, n, "the deck counts its output frames wrong");
    status
}

/// The place just before output frame `n`.
#[track_caller]
pub fn place_is(recording: &Recording, n: u64, wanted: f64) {
    let got = before(recording, n).position;
    assert!((got - wanted).abs() < PLACE, "just before output frame {n} the place is {got}, and should be {wanted}");
}

/// The ghost just before output frame `n`.
#[track_caller]
pub fn ghost_is(recording: &Recording, n: u64, wanted: f64) {
    let got = before(recording, n).ghost;
    let near = got.is_some_and(|got| (got - wanted).abs() < PLACE);
    assert!(near, "just before output frame {n} the ghost is {got:?}, and should be {wanted}");
}

#[track_caller]
pub fn no_ghost(recording: &Recording, from: u64, to: u64) {
    for n in from..to {
        let ghost = before(recording, n).ghost;
        assert!(ghost.is_none(), "just before output frame {n} there is a ghost at {ghost:?}");
    }
}

/// Without this, a test that only looks for something that must not happen would pass on a deck without slip.
#[track_caller]
pub fn slip_is(recording: &Recording, n: u64, on: bool) {
    assert_eq!(before(recording, n).slip, on, "whether slip is on just before output frame {n}");
}

#[track_caller]
pub fn state_is(recording: &Recording, n: u64, state: State) {
    assert_eq!(before(recording, n).state, state, "just before output frame {n}");
}

#[track_caller]
pub fn silent(sound: &[Frame], from: u64, to: u64) {
    for n in from..to {
        assert!(sound[n as usize] == SILENCE, "output frame {n} is {:?}, and should be silent", sound[n as usize]);
    }
}

/// From output frame `from` to `to`, the output is the track from frame `place` on, bit for bit.
#[track_caller]
pub fn is_the_file(sound: &[Frame], from: u64, to: u64, track: &[Frame], place: u64) {
    for n in from..to {
        let (got, wanted) = (sound[n as usize], track[(place + n - from) as usize]);
        assert!(
            got == wanted,
            "output frame {n} is {got:?}, and should be track frame {}: {wanted:?}",
            place + n - from
        );
    }
}

#[track_caller]
pub fn close(got: Frame, wanted: [f64; 2], n: u64) {
    // Written so that a sound that isn't a number is far too.
    let near = (0..2).all(|side| (f64::from(got[side]) - wanted[side]).abs() <= FILTERED);
    assert!(near, "output frame {n} is {got:?}, and should be {wanted:?}");
}

/// The volumes of the old and the new sound, `k` frames after a return.
pub fn shares(k: u64) -> [f64; 2] {
    blend_at(k as usize, SHORT as usize).map(f64::from)
}

/// The volume `k` frames after a start began.
pub fn up(k: u64) -> f64 {
    rise(S as usize).get(k as usize).map_or(1.0, |volume| f64::from(*volume))
}

/// A track of low notes between two of its frames, by the curve through the four frames around the place.
pub fn between(track: &[Frame], place: f64) -> [f64; 2] {
    let at = |i: f64| track.get(i as usize).filter(|_| i >= 0.0).copied().unwrap_or(SILENCE).map(f64::from);
    let (first, x) = (place.floor(), place - place.floor());
    let near = [at(first - 1.0), at(first), at(first + 1.0), at(first + 2.0)];
    let weights = [
        -x * (x - 1.0) * (x - 2.0) / 6.0,
        (x + 1.0) * (x - 1.0) * (x - 2.0) / 2.0,
        -(x + 1.0) * x * (x - 2.0) / 2.0,
        (x + 1.0) * x * (x - 1.0) / 6.0,
    ];
    [0, 1].map(|side| near.iter().zip(weights).map(|(frame, weight)| frame[side] * weight).sum())
}

/// A second deck as the judge. It gets only `common`: the same Load, Play, tempo and nudges. The first one also gets
/// `actions` with slip on.
///
/// While the first deck has a ghost, the second one must be there. From output frame `back` on, both must play the same.
/// `exact` asks for the same numbers, bit for bit. Without it the sound may be read between two frames.
#[track_caller]
pub fn judge(play: Play, rate: u32, common: &Script, actions: Script, back: u64, exact: bool) -> [Recording; 2] {
    let slipped = play(rate, &together(common, actions));
    let plain = play(rate, common);
    let mut ghosts = 0;
    for (one, two) in slipped.blocks.iter().zip(&plain.blocks) {
        let n = one.status.frame;
        if let Some(ghost) = one.status.ghost {
            ghosts += 1;
            let wanted = two.status.position;
            assert!(
                (ghost - wanted).abs() < PLACE,
                "just before output frame {n} the ghost is {ghost}, and the second deck is at {wanted}"
            );
        } else if n > back {
            let (got, wanted) = (one.status.position, two.status.position);
            assert!(
                (got - wanted).abs() < PLACE,
                "just before output frame {n} the deck is at {got}, and the second deck at {wanted}"
            );
        }
    }
    assert!(ghosts > 0, "there was never a ghost");
    let most = if exact { 0.0 } else { FILTERED as f32 };
    let (one, two) = (&slipped.sound[back as usize..], &plain.sound[back as usize..]);
    if let Some(i) = deck_bench::measure::first_difference(one, two, most) {
        panic!("output frame {} is {:?}, and the second deck plays {:?}", back + i as u64, one[i], two[i]);
    }
    [slipped, plain]
}
