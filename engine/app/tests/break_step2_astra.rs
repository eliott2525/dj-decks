use deck_app::{buttons::Key, helpers::DeckInput};
use deck_core::{Beats, Deck, Engine, Loaded, Press, SILENCE, Stamped, Track};
use deck_live::connect;
use std::sync::Arc;

/// loop_out_or_exit promises that two taps during the wait for one press
/// cannot turn a loop on and off. The card can render Out between those taps
/// while the speaker is still playing the part before Out.
#[test]
fn two_taps_of_o_six_ms_apart_with_a_sixteen_ms_wait() {
    let mut deck = Engine::new(48_000);
    let track = Track::from_frames(48_000, &vec![[0.25; 2]; 96_000]);
    let beats = Arc::new(Beats::steady(120.0, 0.0, 48_000, 96_000));
    for press in [Press::Load(Loaded { track, beats }), Press::Quantize(true), Press::LoopIn, Press::Play] {
        deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
    }
    deck.render(&mut vec![SILENCE; 20_000]);
    let (mut window, mut card) = connect(deck, 48_000);
    let mut keys = DeckInput::<u32>::new();
    let ms = 1_000_000;
    for t in (0..=55).step_by(5) {
        card.fill(&mut [SILENCE; 240], Some((t + 10) * ms), || t * ms);
        if t == 20 || t == 25 {
            let when = if t == 20 { 21 * ms } else { 27 * ms };
            let report = window.report(when);
            assert_eq!(report.delay, 0.016);
            let (_, down) = keys.handle_key_with_report(31, Some(Key::O), true, false, true, &report);
            window.press(down.unwrap(), when);
            let _ = keys.handle_key_with_report(31, Some(Key::O), false, false, true, &report);
        }
    }
    let result = window.report(55 * ms);
    assert_eq!(result.late_presses, 0);
    assert!(result.status.looping.is_some(), "after two taps: {:?}", result.status);
}

/// PhysicalKeyTracker promises to follow key releases across layout changes.
/// Hold C to preview a loop, switch layouts, press and release the new C.
/// Rule 20 ignores that extra press. The original C is still held.
#[test]
fn the_second_physical_c_cannot_release_the_first_one() {
    let mut keys = DeckInput::<u32>::new();
    let mut key = |code, mapped, down| keys.handle_key(code, mapped, down, false, true).1;
    assert!(matches!(key(1, Some(Key::C), true), Some(Press::CueDown)));
    assert!(matches!(key(2, Some(Key::I), true), Some(Press::LoopIn)));
    assert!(key(3, Some(Key::C), true).is_none());
    let first_release = key(3, Some(Key::C), false);
    let last_release = key(1, None, false);
    assert!(
        matches!((&first_release, &last_release), (None, Some(Press::CueUp))),
        "released second key: {first_release:?}, released original: {last_release:?}"
    );
}
