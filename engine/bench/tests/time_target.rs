//! How long a block of the real deck takes, for each two rates, at the presses that cost the most. Found by the attack on
//! step 1. The times are the fastest of several runs, so other work on the machine counts little.

use deck_bench::run::{Script, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, Track, Wheel};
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

/// Rule 6: "a block in which 8 of them start still keeps the time target, on a card of 44.1 or 48 kHz". The target is 10%
/// of the deadline for a block of 256.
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

/// Rules 5, 6 and 21. Loading the next song stops the first one. Finishing the
/// whole old fall in the block of the load must leave enough time for the card.
#[test]
fn replacing_a_playing_track_finishes_on_time() {
    if std::env::var_os("CI").is_some() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for (file, card) in [
        (22_050, 192_000),
        (11_025, 192_000),
        (384_000, 192_000),
        (384_000, 48_000),
        (384_000, 44_100),
        (192_000, 22_050),
    ] {
        let sound = Track::from_frames(file, &tracks::note(file, file as usize * 2, 440.0, 0.9));
        let next = Track::from_frames(card, &[[0.25; 2]; 512]);
        for block in [256, 64] {
            // A load near the end of the block leaves the most work for one callback.
            let at = (u64::from(card) / 8).div_ceil(block) * block - 1;
            let script = Script::new(at + 1 + block)
                .press(0, Press::Load(Loaded { track: sound.clone(), beats: Arc::default() }))
                .press(0, Press::Play)
                .press(at, Press::Load(Loaded { track: next.clone(), beats: Arc::default() }));
            let worst = slowest(&|| Box::new(Engine::new(card)), &script, block as usize, card, 9);
            let limit = if block == 256 { 0.10 } else { 1.0 };
            if worst.share >= limit {
                bad.push(format!("{file} -> {card} {block}: {} us {:.1}%", worst.nanos / 1000, worst.share * 100.0));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Hands that let go in slip, one each `apart` milliseconds. The sound of each goes on along its own path for up to 10 ms
/// (rule 91), while the next one is there already. All of it at once was up to 300% of a block. With key lock, each of these
/// hands makes a blend of its own (the known limit of rule 72), so there they are further apart.
#[test]
fn quick_hands_in_slip_keep_the_time_target() {
    if std::env::var_os("CI").is_some() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    // The speed is the one of the hand. Each block may take `most` of its deadline.
    for (card, block, most, key_lock, apart, stays, speed) in [
        (48_000, 256, 0.10, false, 0.5, 0.25, 1.0),
        (48_000, 256, 0.10, true, 2.0, 0.25, 1.0),
        (192_000, 64, 0.50, false, 0.5, 0.25, 1.0),
        (192_000, 64, 0.50, true, 2.5, 0.25, 1.0),
        (192_000, 256, 0.10, false, 60.0, 30.0, 8.0),
        (192_000, 64, 0.50, true, 60.0, 30.0, 8.0),
    ] {
        let frames = |ms: f64| (ms * f64::from(card) / 1000.0).round() as u64;
        let mut script = Script::new(frames(500.0)).on_wheel(Wheel::JOG).press(0, load(card, &loud(card)));
        for press in [Press::KeyLock(key_lock), Press::Tempo(0.16), Press::Slip(true), Press::Play] {
            script = script.press(0, press);
        }
        for touch in 1..=if apart < 5.0 { 60 } else { 4 } {
            let from = frames(200.0 + apart * touch as f64);
            for ms in 0..(stays as u64).max(1) {
                script = script.hand(from + frames(ms as f64), touch, speed * ms as f64 / 1000.0);
            }
            script = script.release(from + frames(stays), touch, speed * stays / 1000.0);
        }
        let worst =
            slowest(&|| Box::new(Engine::with_key_lock(card, Some(stretch_own::make))), &script, block, card, 9);
        if worst.share >= most {
            bad.push(format!(
                "{card}, blocks of {block}, key lock {key_lock}, a hand each {apart} ms: {:.1}% in block {}",
                worst.share * 100.0,
                worst.block
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The fastest card with key lock, also while the card changes: nothing big is there twice.
#[test]
fn the_deck_stays_below_its_memory_limit_on_the_fastest_card() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let (_deck, bytes) = deck_bench::guard::peak(|| {
        let mut deck = Engine::with_key_lock(47_999, Some(stretch_own::make));
        for card in [191_999, 192_000, 176_400, 192_000] {
            deck.set_rate(card);
        }
        deck
    });
    assert!(bytes < 20_000_000, "{bytes}");
}
