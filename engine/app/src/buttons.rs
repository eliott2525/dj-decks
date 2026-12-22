//! Turns keys into presses.

use deck_core::Press;
use deck_live::Report;

/// The keys that do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Play and pause.
    Space,
    /// Cue, held or tapped.
    C,
    /// Quantize, on and off.
    Q,
    /// Loop in.
    I,
    /// Loop out, or Exit when a loop is on.
    O,
}

/// Decides whether pressing O (key or on-screen button) means Loop out or Exit, from the newest `Report`.
///
/// Why pressing O twice within the wait of a press cannot turn a loop on and off again:
/// while the first press is still waiting to take effect in the engine, `report.status.looping` has not changed yet.
/// Both presses therefore see the same state and emit the same `Press`: two `LoopOut`s when no loop is on, or two
/// `LoopExit`s when a loop is on. Rule 28 ignores the second `LoopOut` once the loop is on, and rule 29 ignores the
/// second `LoopExit` once it is off.
pub fn loop_out_or_exit(report: &Report) -> Press {
    if report.status.looping.is_some() { Press::LoopExit } else { Press::LoopOut }
}

/// Which keys are down, and whether quantize is on.
#[derive(Debug, Default)]
pub struct Buttons {
    space_down: bool,
    c_down: bool,
    q_down: bool,
    i_down: bool,
    o_down: bool,
    quantize: bool,
}

impl Buttons {
    /// Nothing is down. Quantize starts off, as in a new deck.
    pub fn new() -> Buttons {
        Buttons::default()
    }

    /// A key went down. `None` when it was down already: a computer repeats a key that is held.
    /// For [`Key::O`], use [`Buttons::down_for`] so the decision between Loop out and Exit comes from [`Report`].
    pub fn down(&mut self, key: Key) -> Option<Press> {
        self.down_for(key, &Report::default())
    }

    /// A key went down, with the newest [`Report`] so [`Key::O`] sends Loop out or Exit.
    pub fn down_for(&mut self, key: Key, report: &Report) -> Option<Press> {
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
            Key::I => {
                if self.i_down {
                    return None;
                }
                self.i_down = true;
                Some(Press::LoopIn)
            }
            Key::O => {
                if self.o_down {
                    return None;
                }
                self.o_down = true;
                Some(loop_out_or_exit(report))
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
            Key::I => {
                self.i_down = false;
                None
            }
            Key::O => {
                self.o_down = false;
                None
            }
        }
    }

    /// The window lost the keyboard, so we won't hear about keys that come up from now on. All keys count as up: a held
    /// Cue is released.
    pub fn focus_lost(&mut self) -> Option<Press> {
        self.space_down = false;
        self.q_down = false;
        self.i_down = false;
        self.o_down = false;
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
