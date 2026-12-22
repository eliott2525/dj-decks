use deck_core::{Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Track};
use deck_live::{Player, Remote, connect};

const RATE: u32 = 48_000;

fn ns(frame: u64) -> u64 {
    (frame * 1_000_000_000 + 24_000) / 48_000
}

fn playing(frames: usize) -> (Remote, Player<Engine>) {
    let mut deck = Engine::new(RATE);
    let load = Loaded { track: Track::from_frames(RATE, &vec![[0.5; 2]; frames]), beats: Default::default() };
    for press in [Press::Load(load), Press::Play] {
        deck.press(Stamped { press, heard: 0, at: 0 }).unwrap();
    }
    connect(deck, RATE)
}

fn block(player: &mut Player<Engine>, frame: u64, size: usize, latency: u64) {
    player.fill(&mut vec![SILENCE; size], Some(ns(frame + latency)), || ns(frame));
}

/// Rule 2 gives the same delay after the card clock has settled. A press during
/// the first three uncertain blocks must not hold later presses for the length of a sleep.
#[test]
fn a_press_on_wake_does_not_block_the_next_press() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..10 {
        block(&mut card, i * 240, 240, 240);
    }
    let wake = 2400 + 60 * 48_000;
    window.press(Press::Quantize(true), ns(wake));
    for i in 0..10 {
        block(&mut card, wake + i * 240, 240, 240);
    }
    let pause = wake + 2400;
    window.press(Press::Play, ns(pause));
    for i in 0..5 {
        block(&mut card, pause + i * 240, 240, 240);
    }
    let report = window.report(ns(pause + 1200));
    let mut elapsed = 1200;
    while !window.report(ns(pause + elapsed)).status.quantize && elapsed < 61 * 48_000 {
        block(&mut card, pause + elapsed, 240, 240);
        elapsed += 240;
    }
    assert_eq!(report.status.state, State::Paused, "first press seen by {} ms after Pause, {report:?}", elapsed / 48);
    assert!(report.status.quantize);
    assert_eq!(report.status.position, 4464.0);
}

/// Rule 2 preserves the time between presses. Play was pressed again
/// before the first pause took effect and before the block size grew.
#[test]
fn a_larger_block_does_not_stretch_two_presses() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..10 {
        block(&mut card, i * 240, 240, 240);
    }
    // Old delay 528. Pause takes effect at 2688, at track position 2160 - 96.
    window.press(Press::Play, ns(2400));
    block(&mut card, 2400, 480, 240);
    // Play should take effect at 2904, keeping the 216-frame interval.
    window.press(Press::Play, ns(2616));
    block(&mut card, 2880, 480, 240);
    let status = window.report(ns(3360)).status;
    assert_eq!(status.position, 2064.0 + (3360 - 2904 - 96) as f64);
}

/// Heard promises the exact position at block boundaries. Rule 15 returns
/// to the cue point on the very first frame of this block.
#[test]
fn cue_on_the_first_frame_is_visible_at_that_frame() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..3 {
        block(&mut card, i * 240, 240, 240);
    }
    window.press(Press::CueDown, ns(672));
    block(&mut card, 720, 240, 240);
    block(&mut card, 960, 240, 240);
    let report = window.report(ns(1200));
    assert_eq!(report.status.state, State::Paused);
    assert_eq!(report.heard.position, 0.0, "{report:?}");
    assert_eq!(report.heard.state, State::Paused);
}

/// No press in this block. Rule 11 holds position 0 for 32 more frames
/// and the position target permits less than one frame of error.
#[test]
fn position_holds_until_the_rise_ends_in_the_next_block() {
    let (mut window, mut card) = playing(48_000);
    block(&mut card, 0, 64, 64);
    block(&mut card, 64, 64, 64);
    let heard = window.report(ns(64 + 96)).heard;
    assert!(heard.position.abs() < 1.0, "{heard:?}");
}

/// Rule 12 pauses exactly at the end. There was no press or load in this
/// block, so Heard has no allowance for getting the position wrong.
#[test]
fn automatic_stop_is_visible_before_the_end_of_the_block() {
    let (mut window, mut card) = playing(300);
    block(&mut card, 0, 240, 240);
    block(&mut card, 240, 240, 240);
    let heard = window.report(ns(240 + 420)).heard;
    assert_eq!((heard.position, heard.state), (300.0, State::Paused));
}

/// Player::fill accepts one-frame blocks and 250 ms latency. After a hidden
/// window catches up, Heard still promises the exact place at a block boundary.
#[test]
fn the_current_sound_survives_a_hidden_window_on_a_slow_card() {
    let (mut window, mut card) = playing(48_000);
    for frame in 0..24_000 {
        card.fill(&mut [SILENCE], Some(ns(frame + 12_000)), || ns(frame));
    }
    let report = window.report(ns(24_000));
    assert_eq!(report.status.frame, 24_000);
    assert_eq!(report.heard.position, 12_000.0 - 96.0);
}

/// Rule 10 uses the place heard at the press. Four new timestamps may
/// change the clock for future sound, but cannot move a beat already heard.
#[test]
fn a_delayed_pause_before_a_clock_jump_uses_the_old_clock() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..20 {
        block(&mut card, i * 240, 240, 240);
    }
    let pause = ns(4500);
    let audible = window.report(pause).heard.position;
    assert_eq!(audible, 4164.0);
    // A 50 ms gap, then four blocks confirm the new timeline before delivery.
    for i in 0..4 {
        block(&mut card, 7200 + i * 240, 240, 240);
    }
    window.press(Press::Play, pause);
    block(&mut card, 8160, 240, 240);
    let report = window.report(ns(8400));
    assert_eq!(report.late_presses, 1);
    assert_eq!(report.status.position, audible);
}

/// Remote returns old tracks for release off the card thread. Neither
/// closing order should keep pending loads or returned tracks alive.
#[test]
fn either_end_can_close_with_loads_waiting() {
    use std::sync::Arc;
    for window_first in [true, false] {
        let (mut window, mut card) = playing(1000);
        let track = Track::from_frames(RATE, &[SILENCE]);
        let weak = Arc::downgrade(&track);
        let load = Loaded { track, beats: Default::default() };
        for _ in 0..400 {
            window.press(Press::Load(load.clone()), 0);
        }
        drop(load);
        block(&mut card, 0, 240, 240);
        block(&mut card, 240, 240, 240);
        if window_first {
            drop(window);
            block(&mut card, 480, 240, 240);
            drop(card);
        } else {
            drop(card);
            window.report(ns(480));
            drop(window);
        }
        assert_eq!(weak.strong_count(), 0);
    }
}
