//! How long a block of the real deck takes, for each two rates, at the presses that cost the most. Found by the attack on
//! step 1. The times are the fastest of several runs, so other work on the machine counts little.

use deck_bench::run::{Script, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track};
use std::sync::{Arc, Mutex};

static ALONE: Mutex<()> = Mutex::new(());

fn load(rate: u32, sound: &[Frame]) -> Press {
    Press::Load(Loaded { track: Track::from_frames(rate, sound), beats: Arc::new(Beats::default()) })
}

/// Pairs of file and card, from the usual ones to a 192 kHz card.
const PAIRS: [(u32, u32); 6] =
    [(96_000, 44_100), (192_000, 48_000), (44_100, 96_000), (192_000, 96_000), (44_100, 192_000), (96_000, 192_000)];

/// Plays a file for 40 blocks of 256, and then presses Play at the given frames of the next one. No block may take 10% of
/// its deadline.
fn check_time(presses: &[u64], fastest_card: u32, sound: impl Fn(u32) -> Vec<Frame>) {
    // GitHub's machines are shared, so their times mean nothing.
    if std::env::var_os("CI").is_some() {
        return;
    }
    // One at a time, and in a file of their own, so nothing else uses the processor.
    let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut bad = Vec::new();
    for (file, card) in PAIRS.into_iter().filter(|&(_, card)| card <= fastest_card) {
        let mut script = Script::new(50 * 256).press(0, load(file, &sound(file))).press(0, Press::Play);
        for after in presses {
            script = script.press(40 * 256 + after, Press::Play);
        }
        let worst = slowest(&|| Box::new(Engine::new(card)), &script, 256, card, 9);
        if worst.share >= 0.10 {
            bad.push(format!("{file} on {card}: {:.1}% of the deadline in block {}", worst.share * 100.0, worst.block));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn loud(rate: u32) -> Vec<Frame> {
    tracks::note(rate, rate as usize, 440.0, 0.9)
}

/// Numbers below 1.2e-38, which this kind of processor calculates in a slow way.
fn tiny(rate: u32) -> Vec<Frame> {
    (0..rate).map(|i| [1e-39 * (i % 7 + 1) as f32; 2]).collect()
}

/// Rule 6: "a block in which 8 of them start still keeps the time target, on a card of 44.1 or 48 kHz". The target is 10% of the deadline for a block
/// of 256. Every stop calculates its whole fall of 10 ms inside the block where it is pressed.
#[test]
fn eight_falls_in_one_block_keep_the_time_target() {
    let presses: Vec<u64> = (0..16).map(|i| i * 16).collect();
    check_time(&presses, 48_000, loud);
}

/// The time target is 10% of the deadline for a block of 256. On a 192 kHz card one single Pause is over it.
#[test]
fn one_pause_keeps_the_time_target_at_every_rate() {
    check_time(&[5], 192_000, loud);
}

/// The time target again, on a track that is nearly silent. The end of a long fade-out in a file of 32-bit floats is made
/// of such numbers, and `TrackWriter::push` keeps every finite number bit for bit.
#[test]
fn a_nearly_silent_track_keeps_the_time_target_while_it_plays() {
    check_time(&[], 192_000, tiny);
}

/// The same, with one Pause.
#[test]
fn one_pause_on_a_nearly_silent_track_keeps_the_time_target() {
    check_time(&[5], 192_000, tiny);
}
