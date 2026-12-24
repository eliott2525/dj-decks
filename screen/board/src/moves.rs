use crate::{Feel, Micros, wheel::Jog};
use board_message::{Button as Key, Fault, News, Why};
use deck_controls::Button;

/// What a hand on the board does to the player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Does {
    /// A button went down, or came up.
    Button(Button, bool),
    /// Clicks of the Browse knob, clockwise more than 0.
    Turn(i32),
    /// The slider: 0.04 is 4% faster.
    Tempo(f64),
    /// A hand on top of the wheel, or a wheel that it threw: how many seconds of music it moved the record since it came
    /// down. `first`: it comes down now. `on` is false once, when the record goes back to the deck.
    Hand { gone: f64, first: bool, on: bool },
    /// The edge moved the track by this many seconds.
    Nudge(f64),
}

/// The button of the player for one of the board. `None`: the hand on the wheel is no button.
pub fn button(key: Key) -> Option<Button> {
    Some(match key {
        Key::Play => Button::Play,
        Key::Cue => Button::Cue,
        Key::LoopIn => Button::LoopIn,
        Key::LoopOut => Button::LoopOut,
        Key::Four => Button::Four,
        Key::Eight => Button::Eight,
        Key::Knob => Button::Knob,
        Key::JumpBack => Button::JumpBack,
        Key::JumpAhead => Button::JumpAhead,
        Key::Hand => return None,
    })
}

/// Turns the news of one `Reader` into what the player does. Make both together: the steps of the wheel count from there.
///
/// Give it each news in the order it came, and call [`Moves::tick`] about every 20 ms, or more often: a wheel that stands
/// still says nothing. `deck` gives the speed that the deck has without a hand: 0 when it stands still, and 1.04 when it
/// plays 4% faster. It is only asked when that counts.
#[derive(Debug)]
pub struct Moves {
    feel: Feel,
    jog: Jog,
    /// The newest time that was given out. Nothing goes back in time.
    last: Micros,
    out: Vec<Does>,
}

impl Moves {
    pub fn new(feel: Feel) -> Moves {
        Moves { feel, jog: Jog::new(), last: 0, out: Vec::new() }
    }

    pub fn feel(&self) -> &Feel {
        &self.feel
    }

    pub fn news(&mut self, news: &News, now: Micros, deck: impl Fn() -> f64, does: &mut impl FnMut(Does, Micros)) {
        let at = match *news {
            News::Down { button: Key::Hand, at } => {
                self.jog.down(&mut self.out);
                at
            }
            News::Up { button: Key::Hand, at, why } => {
                self.jog.up(&self.feel, at.max(self.last), why == Why::Finger, deck, &mut self.out);
                at
            }
            News::Down { button: key, at } => return self.button(key, true, at, does),
            News::Up { button: key, at, .. } => return self.button(key, false, at, does),
            News::Browse { clicks, at } => return does(Does::Turn(clicks), at),
            News::Tempo { place, at } => return does(Does::Tempo(self.feel.tempo(place)), at),
            News::Wheel { place, at, .. } => {
                self.jog.turned(&self.feel, place, at, deck, &mut self.out);
                at
            }
            News::Gone(_) | News::Fault(Fault::NoWheel) => {
                self.jog.lost(&self.feel, &mut self.out);
                now
            }
            News::Here { .. } | News::Fault(_) => return,
        };
        self.give(at, does);
    }

    /// Nothing is waiting to be read, and it is this late.
    pub fn tick(&mut self, now: Micros, deck: impl Fn() -> f64, does: &mut impl FnMut(Does, Micros)) {
        self.jog.tick(&self.feel, now, deck, &mut self.out);
        self.give(now, does);
    }

    fn button(&self, key: Key, down: bool, at: Micros, does: &mut impl FnMut(Does, Micros)) {
        if let Some(button) = button(key) {
            does(Does::Button(button, down), at);
        }
    }

    fn give(&mut self, at: Micros, does: &mut impl FnMut(Does, Micros)) {
        if self.out.is_empty() {
            return;
        }
        // The board is sure of a release a moment after it was made, so a report of the wheel can be newer.
        self.last = at.max(self.last);
        for one in self.out.drain(..) {
            does(one, self.last);
        }
    }
}
