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

/// `Heard` is for the screen. It may be one block late around a press, a start and the end, and never more.
#[test]
fn the_screen_is_at_most_one_block_behind_a_cue_a_start_and_the_end() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..3 {
        block(&mut card, i * 240, 240, 240);
    }
    // Cue takes effect at 1200, on the first frame of a block, and rule 15 returns to the cue point.
    window.press(Press::CueDown, ns(672));
    for i in 3..7 {
        block(&mut card, i * 240, 240, 240);
    }
    assert_eq!(window.report(ns(1440)).status.state, State::Paused);
    let heard = window.report(ns(1440 + 240)).heard;
    assert_eq!((heard.position, heard.state), (0.0, State::Paused));

    // Rule 11 holds position 0 for 96 frames. The screen may be ahead by those 2 ms.
    let (mut window, mut card) = playing(48_000);
    block(&mut card, 0, 64, 64);
    block(&mut card, 64, 64, 64);
    let heard = window.report(ns(64 + 96)).heard;
    assert!((0.0..=96.0).contains(&heard.position), "{heard:?}");

    // Rule 12 pauses at the end, output frame 396, which leaves at 636.
    let (mut window, mut card) = playing(300);
    for i in 0..3 {
        block(&mut card, i * 240, 240, 240);
    }
    let heard = window.report(ns(636 + 240)).heard;
    assert_eq!((heard.position, heard.state), (300.0, State::Paused));
}

/// A card with 250 ms of delay and small blocks: a window that was hidden still finds the sound that leaves now.
#[test]
fn the_current_sound_survives_a_hidden_window_on_a_slow_card() {
    let (mut window, mut card) = playing(48_000);
    for i in 0..24_000 / 32 {
        block(&mut card, i * 32, 32, 12_000);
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
