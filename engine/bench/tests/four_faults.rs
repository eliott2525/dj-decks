//! The test that ends step 0: the bench catches a click, a late kick, a wrong pitch and a slow block, and finds
//! nothing wrong with the right deck. The targets are the ones of `engine/SPEC.md`.

mod sounds;

use deck_bench::measure::{cents, click, kicks, noise, pitch};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Deck, Frame, Track};
use sounds::{CLICK, LATE, NOISE, PITCH, RATES, SLOW};
use std::sync::Arc;

/// What the bench says about a deck. `true` is over the target.
#[derive(Debug, PartialEq, Eq)]
struct Verdict {
    click: bool,
    late: bool,
    pitch: bool,
    slow: bool,
}

const FINE: Verdict = Verdict { click: false, late: false, pitch: false, slow: false };

fn play(rate: u32, track: &[Frame], jumps: &[(u64, u64)], fault: Fault, seconds: u64) -> Vec<Frame> {
    let mut deck = Pretend::new(Track::from_frames(rate, track), rate, jumps, fault);
    run(&mut deck, &Script::new(seconds * u64::from(rate)), &Blocks::Same(256)).sound
}

/// Two jumps, each from a whole half second to another one.
fn jumps(rate: u32) -> [(u64, u64); 2] {
    let half = u64::from(rate) / 2;
    [(2 * half, 6 * half), (4 * half, half)]
}

/// Over -80 dB, or over the same track without a jump by more than 6 dB. The track itself only promises to stay below
/// -120 dB, so 6 dB are counted from there when the measurement without a jump goes even lower.
fn has_a_click(rate: u32, fault: Fault) -> bool {
    let track = tracks::low_notes(rate, 5 * rate as usize);
    // An odd place, so the jump doesn't land where the notes happen to be at the same point of their turn.
    let jumps = jumps(rate).map(|(at, to)| (at, to + 1234));
    let found = click(&play(rate, &track, &jumps, fault, 3), rate).db;
    let without = click(&play(rate, &track, &[], Fault::None, 3), rate).db;
    found > CLICK || found > without.max(-120.0) + 6.0
}

/// A kick is missing, there is one too many, or one is further than the target from where it should be.
fn has_a_wrong_kick(rate: u32, fault: Fault) -> bool {
    let second = f64::from(rate);
    let at: Vec<f64> = (0..10).map(|i| (f64::from(i) * 0.5 + 0.1) * second).collect();
    let track = tracks::kicks(rate, 5 * rate as usize, &at);
    let found = kicks(&play(rate, &track, &jumps(rate), fault, 3), rate, 1.0);
    // The jumps go from half second to half second, so the kicks go on as if nothing happened.
    found.len() != 6 || found.iter().zip(&at).any(|(kick, at)| (kick.at - at).abs() * 1000.0 / second > LATE)
}

fn has_a_wrong_pitch(rate: u32, fault: Fault) -> bool {
    let track = tracks::note(rate, 6 * rate as usize, 440.0, 0.8);
    let sound = play(rate, &track, &[], fault, 5);
    pitch(&sound, rate).is_none_or(|hz| cents(hz, 440.0).abs() > PITCH)
}

/// The jump is in the middle of a block of 256.
fn has_a_slow_block(rate: u32, fault: Fault) -> bool {
    let track: Arc<Track> = Track::from_frames(rate, &tracks::low_notes(rate, rate as usize));
    let make = || -> Box<dyn Deck> { Box::new(Pretend::new(track.clone(), rate, &[(256 * 50 + 128, 100)], fault)) };
    slowest(&make, &Script::new(u64::from(rate) / 2), 256, rate, 8).share > SLOW
}

fn judge(rate: u32, fault: Fault) -> Verdict {
    Verdict {
        click: has_a_click(rate, fault),
        late: has_a_wrong_kick(rate, fault),
        pitch: has_a_wrong_pitch(rate, fault),
        slow: has_a_slow_block(rate, fault),
    }
}

#[test]
fn the_right_deck_has_no_fault() {
    for rate in RATES {
        assert_eq!(judge(rate, Fault::None), FINE, "at {rate} Hz");
    }
}

#[test]
fn a_click_is_caught_and_nothing_else_is() {
    for rate in RATES {
        assert_eq!(judge(rate, Fault::Click), Verdict { click: true, ..FINE }, "at {rate} Hz");
    }
}

#[test]
fn a_late_kick_is_caught_and_a_kick_within_the_target_passes() {
    for rate in RATES {
        for late in [0.15, 1.0, 20.0] {
            assert!(has_a_wrong_kick(rate, Fault::Late(late)), "{late} ms at {rate} Hz");
        }
        assert!(!has_a_wrong_kick(rate, Fault::Late(0.05)), "0.05 ms at {rate} Hz");
        assert!(!has_a_wrong_pitch(rate, Fault::Late(0.15)));
        assert!(!has_a_slow_block(rate, Fault::Late(0.15)));
    }
}

#[test]
fn a_wrong_pitch_is_caught_and_a_pitch_within_the_target_passes() {
    for rate in RATES {
        for wrong in [1.3, 10.0] {
            assert!(has_a_wrong_pitch(rate, Fault::Pitch(wrong)), "{wrong} cents at {rate} Hz");
        }
        assert!(!has_a_wrong_pitch(rate, Fault::Pitch(0.7)), "0.7 cents at {rate} Hz");
        assert!(!has_a_slow_block(rate, Fault::Pitch(1.3)));
    }
}

#[test]
fn a_slow_block_is_caught_and_nothing_else_is() {
    // Far over the target, because how long the rest of a block takes depends on the computer.
    for rate in RATES {
        assert_eq!(judge(rate, Fault::Slow(0.3)), Verdict { slow: true, ..FINE }, "at {rate} Hz");
    }
}

#[test]
fn a_block_that_is_a_little_slow_passes() {
    for rate in RATES {
        assert!(!has_a_slow_block(rate, Fault::Slow(0.02)), "at {rate} Hz");
    }
}

#[test]
fn the_right_deck_adds_no_noise() {
    for rate in RATES {
        let track = tracks::note(rate, 3 * rate as usize, 440.0, 0.8);
        let found = noise(&play(rate, &track, &[], Fault::None, 2), rate).expect("a clear note");
        assert!(found < NOISE, "{found} dB at {rate} Hz");
    }
}
