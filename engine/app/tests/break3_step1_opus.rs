//! Third attack on step 1: the mouse and the keys together, with everything that can happen in between.

use deck_app::buttons::Key;
use deck_app::helpers::{DeckInput, MouseTarget};
use deck_core::{Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Track};
use std::sync::Arc;

/// The physical key of the letter C. Its number means nothing.
const KEY_C: u32 = 8;
const KEY_Q: u32 = 12;

struct Desk {
    deck: Engine,
    now: u64,
}

impl Desk {
    /// A deck that is paused at its cue point.
    fn new(track: &Arc<Track>) -> Desk {
        let mut desk = Desk { deck: Engine::new(48_000), now: 0 };
        desk.press(Some(Press::Load(Loaded { track: Arc::clone(track), beats: Default::default() })));
        desk
    }

    /// Gives the press to the deck and plays 20 ms.
    fn press(&mut self, press: Option<Press>) {
        if let Some(press) = press {
            self.deck.press(Stamped { press, heard: self.now, at: self.now }).unwrap();
        }
        self.deck.render(&mut [SILENCE; 960]);
        self.now += 960;
    }
}

/// Rule 16: the track plays from the cue point as long as Cue is held. A hand holds and lets go of the key C and of the
/// Cue button on the screen in any order. In between, the key repeats itself, the window loses the focus, the owner
/// clicks into a number field, Quantize changes, and the sound card is lost and replaced. After each step the deck must
/// play only if something that was pressed since then is still down, and both sides must agree on Quantize.
#[test]
fn any_mix_of_mouse_and_keys_leaves_cue_and_quantize_right() {
    let track = Track::from_frames(48_000, &vec![[0.5; 2]; 960_000]);
    let mut dice = 88_172_645_463_325_252_u64;
    let mut below = |n: u64| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        dice % n
    };
    for night in 0..60 {
        let (mut desk, mut input) = (Desk::new(&track), DeckInput::new());
        // What the hand does, and what still counts as held.
        let (mut key, mut mouse) = (false, false);
        let (mut key_counts, mut mouse_counts) = (false, false);
        for step in 0..100 {
            let what = below(9);
            match what {
                0 | 1 => {
                    (key, key_counts) = (!key, !key);
                    desk.press(input.handle_key(KEY_C, Some(Key::C), key, false, true).1);
                }
                2 | 3 => {
                    (mouse, mouse_counts) = (!mouse, !mouse);
                    // The button can come up anywhere on the screen.
                    let on_cue = mouse || below(2) == 0;
                    desk.press(input.handle_left_mouse(mouse, on_cue.then_some(MouseTarget::Cue)));
                }
                4 if key => desk.press(input.handle_key(KEY_C, Some(Key::C), true, true, true).1),
                5 => {
                    (key_counts, mouse_counts) = (false, false);
                    desk.press(input.focus_lost());
                }
                6 => {
                    key_counts = false;
                    desk.press(input.keyboard_focus_lost());
                }
                7 => {
                    desk.press(input.handle_key(KEY_Q, Some(Key::Q), true, false, true).1);
                    desk.press(input.handle_key(KEY_Q, Some(Key::Q), false, false, true).1);
                }
                8 => {
                    // What the window does when it has to start again with a new card.
                    (key_counts, mouse_counts) = (false, false);
                    let _ = input.focus_lost();
                    desk = Desk::new(&track);
                    desk.press(input.quantize().then_some(Press::Quantize(true)));
                }
                _ => {}
            }
            let status = desk.deck.status();
            let wanted = if key_counts || mouse_counts { State::Previewing } else { State::Paused };
            assert_eq!(status.state, wanted, "night {night}, step {step}: {what}");
            assert_eq!(status.quantize, input.quantize(), "night {night}, step {step}: {what}");
        }
    }
}
