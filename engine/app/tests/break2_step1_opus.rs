//! Second attack on step 1: the parts of the window that need no window.

use deck_app::beats_file;
use deck_app::buttons::Key;
use deck_app::helpers::{MouseCueTracker, PhysicalKeyTracker};
use deck_core::{Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Track};

/// A deck that is paused at its cue point, and a hand on it.
struct Desk {
    deck: Engine,
    now: u64,
}

impl Desk {
    fn new() -> Desk {
        let mut deck = Engine::new(48_000);
        let track = Track::from_frames(48_000, &vec![[0.5; 2]; 96_000]);
        let load = Press::Load(Loaded { track, beats: Default::default() });
        deck.press(Stamped { press: load, heard: 0, at: 0 }).unwrap();
        Desk { deck, now: 0 }
    }

    /// Gives the presses to the deck, plays 100 ms and says what the deck does.
    fn after(&mut self, presses: impl IntoIterator<Item = Press>) -> State {
        for press in presses {
            self.deck.press(Stamped { press, heard: self.now, at: self.now }).unwrap();
        }
        self.deck.render(&mut [SILENCE; 4800]);
        self.now += 4800;
        self.deck.status().state
    }
}

/// `MouseCueTracker::focus_lost` "releases a held mouse Cue button when the window loses focus". The owner holds Cue with
/// the mouse and another window comes to the front. The hand never moved, so the next drawing still sees the button down.
/// It must not count as a new press: the track would start again from the cue point by itself.
#[test]
fn a_mouse_cue_that_was_released_by_the_focus_does_not_press_itself_again() {
    let (mut desk, mut mouse) = (Desk::new(), MouseCueTracker::default());
    let down = mouse.update(true, false, Some(0), None, 0);
    assert_eq!(desk.after(down.into_iter().map(|(press, _)| press)), State::Previewing);
    let lost = mouse.focus_lost(1);
    assert_eq!(desk.after(lost.into_iter().map(|(press, _)| press)), State::Paused);
    let drawn = mouse.update(true, false, None, None, 2);
    assert_eq!(desk.after(drawn.into_iter().map(|(press, _)| press)), State::Paused);
}

/// Rule 16: the track plays from the cue point as long as Cue is held. The key C is held, and the mouse taps the Cue
/// button on the screen. The key is still down after the tap, so the sound has to go on until the key comes up.
#[test]
fn a_tap_with_the_mouse_does_not_let_go_of_the_key() {
    let mut desk = Desk::new();
    let (mut mouse, mut keys) = (MouseCueTracker::default(), PhysicalKeyTracker::new());
    let (_, down) = keys.handle(8_u32, Some(Key::C), true, true);
    assert_eq!(desk.after(down), State::Previewing);
    let tap = mouse.update(false, true, Some(1), Some(2), 3);
    assert_eq!(desk.after(tap.into_iter().map(|(press, _)| press)), State::Previewing);
    let (_, up) = keys.handle(8_u32, Some(Key::C), false, true);
    assert_eq!(desk.after(up), State::Paused);
}

/// Rules 20 and 21: a new track forgets the held Cue, and the release that comes later does nothing. A key that is held
/// repeats itself, and those repeats are no presses either.
#[test]
fn a_load_while_cue_is_held_starts_nothing() {
    let (mut desk, mut keys) = (Desk::new(), PhysicalKeyTracker::new());
    assert_eq!(desk.after(keys.handle(8_u32, Some(Key::C), true, true).1), State::Previewing);
    let track = Track::from_frames(48_000, &vec![[0.5; 2]; 96_000]);
    assert_eq!(desk.after([Press::Load(Loaded { track, beats: Default::default() })]), State::Paused);
    for _ in 0..5 {
        assert_eq!(desk.after(keys.handle(8_u32, Some(Key::C), true, true).1), State::Paused);
    }
    assert_eq!(desk.after(keys.handle(8_u32, Some(Key::C), false, true).1), State::Paused);
    assert_eq!(desk.after(keys.handle(8_u32, Some(Key::C), true, true).1), State::Previewing);
}

/// People write the file by hand. Each odd text gives the right numbers or an error in plain words, never a wrong beat.
#[test]
fn odd_beats_files_give_the_right_numbers_or_an_error() {
    for good in ["BPM:128,5\r\nFIRST = 0,25", "\u{feff}first\t0.25 # intro\n\n bpm 128.5 ", "first=2.5e-1\rbpm=128.50"]
    {
        let beats = beats_file::parse(good).unwrap();
        assert_eq!((beats.bpm, beats.first), (128.5, 0.25), "{good:?}");
    }
    for bad in [
        "",
        "\0",
        "bpm 1,285.0\nfirst 0",
        "bpm 128 5\nfirst 0",
        "bpm nan\nfirst 0",
        "bpm 128\nfirst inf",
        "bpm 128\nfirst 0:15",
        "bpm 128\nfirst -0.1",
        "bpm 128\nbpm 129\nfirst 0",
        "128 bpm\nfirst 0",
        "bpm \u{ff11}28\nfirst 0",
    ] {
        assert!(beats_file::parse(bad).is_err(), "{bad:?}");
    }
}
