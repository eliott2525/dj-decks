//! Turns keys into presses.

use deck_core::Press;

/// The keys that do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Play and pause.
    Space,
    /// Cue, held or tapped.
    C,
    /// Quantize, on and off.
    Q,
}

/// Which keys are down, and whether quantize is on.
#[derive(Debug, Default)]
pub struct Buttons {
    space_down: bool,
    c_down: bool,
    q_down: bool,
    quantize: bool,
}

impl Buttons {
    /// Nothing is down. Quantize starts off, as in a new deck.
    pub fn new() -> Buttons {
        Buttons::default()
    }

    /// A key went down. `None` when it was down already: a computer repeats a key that is held.
    pub fn down(&mut self, key: Key) -> Option<Press> {
        match key {
            Key::Space => {
                if self.space_down {
                    return None;
                }
                self.space_down = true;
                Some(Press::Play)
            }
            Key::C => {
                if self.c_down {
                    return None;
                }
                self.c_down = true;
                Some(Press::CueDown)
            }
            Key::Q => {
                if self.q_down {
                    return None;
                }
                self.q_down = true;
                self.quantize = !self.quantize;
                Some(Press::Quantize(self.quantize))
            }
        }
    }

    /// A key came up. Only Cue does something then. `None` when it wasn't down.
    pub fn up(&mut self, key: Key) -> Option<Press> {
        match key {
            Key::Space => {
                self.space_down = false;
                None
            }
            Key::C => {
                if self.c_down {
                    self.c_down = false;
                    Some(Press::CueUp)
                } else {
                    None
                }
            }
            Key::Q => {
                self.q_down = false;
                None
            }
        }
    }

    /// The window lost the keyboard, so we won't hear about keys that come up from now on. All keys count as up: a held
    /// Cue is released.
    pub fn focus_lost(&mut self) -> Option<Press> {
        self.space_down = false;
        self.q_down = false;
        if self.c_down {
            self.c_down = false;
            Some(Press::CueUp)
        } else {
            None
        }
    }

    /// Whether quantize is on.
    pub fn quantize(&self) -> bool {
        self.quantize
    }

    /// Flips quantize from an on-screen button so keyboard and mouse stay in sync.
    pub fn toggle_quantize(&mut self) -> Press {
        self.quantize = !self.quantize;
        Press::Quantize(self.quantize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_repeats_are_ignored_until_key_up() {
        let mut b = Buttons::new();
        assert!(!b.quantize());

        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(b.down(Key::Space).is_none());
        assert!(b.up(Key::Space).is_none());
        assert!(matches!(b.down(Key::Space), Some(Press::Play)));

        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(true))));
        assert!(b.quantize());
        assert!(b.down(Key::Q).is_none());
        assert!(b.up(Key::Q).is_none());
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(false))));
        assert!(!b.quantize());
    }

    #[test]
    fn cue_releases_only_when_held() {
        let mut b = Buttons::new();
        assert!(b.up(Key::C).is_none());
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
        assert!(b.down(Key::C).is_none());
        assert!(matches!(b.up(Key::C), Some(Press::CueUp)));
        assert!(b.up(Key::C).is_none());
    }

    #[test]
    fn focus_lost_releases_cue_and_clears_other_keys() {
        let mut b = Buttons::new();
        assert!(b.focus_lost().is_none());

        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(true))));

        assert!(matches!(b.focus_lost(), Some(Press::CueUp)));
        assert!(b.focus_lost().is_none());
        // Quantize keeps its state across focus loss, and keys can be pressed again.
        assert!(b.quantize());
        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
    }

    #[test]
    fn toggle_quantize_keeps_keyboard_in_sync() {
        let mut b = Buttons::new();
        assert!(matches!(b.toggle_quantize(), Press::Quantize(true)));
        assert!(b.quantize());
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(false))));
        assert!(!b.quantize());
    }
}
