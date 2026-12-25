use crate::{Feel, Micros, wheel::Jog};
use board_message::{Button as Key, Fault, Flags, Message, News, Reader, Why};
use deck_controls::Button;

/// What a hand on the board does to the player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Does {
    /// A button went down, or came up.
    Button(Button, bool),
    /// Clicks of the Browse knob, clockwise more than 0.
    Turn(i32),
    /// A button that was down is gone, and no finger let go of it: the cable is out, or a release was lost.
    Lost(Button),
    /// The slider: 0.04 is 4% faster.
    Tempo(f64),
    /// A hand on top of the wheel, or a wheel that it threw: how many seconds of music it moved the record since it came
    /// down.
    Hand { gone: f64, top: Top },
    /// The edge turned.
    Nudge(Edge),
}

/// How far a turn of the edge moves the track, in seconds of music (rules B7 and B13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// While the track plays.
    pub plays: f64,
    /// While the deck stands still.
    pub stands: f64,
}

/// What the top of the wheel does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Top {
    /// A hand comes down. If a hand or a throw was there, it is over.
    Down,
    /// The hand is there.
    Holds,
    /// The hand is gone, and the wheel turns on with the record.
    Throws,
    /// Once, when the record goes back to the deck.
    Up,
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
/// Give it all news of one message, and then call [`Moves::message`]: a wheel that stands still makes no news. `deck`
/// gives the speed that the deck has without a hand: 0 when it stands still, and 1.04 when it plays 4% faster. It is only
/// asked when that counts.
#[derive(Debug)]
pub struct Moves {
    feel: Feel,
    jog: Jog,
    /// When the wheel moved last, on the clock of the player, and on that of the board as soon as it is known.
    step: Option<(Micros, Option<u32>)>,
    /// A finger let go of the wheel in the message that is being read, at this moment. How the wheel turned then is only
    /// known when all of that message was: the reader tells about the hand first, and about the way of the wheel last.
    let_go: Option<Micros>,
    /// The newest time that was given out. Nothing goes back in time.
    last: Micros,
    out: Vec<Does>,
}

impl Moves {
    pub fn new(feel: Feel) -> Moves {
        Moves { feel, jog: Jog::new(), step: None, let_go: None, last: 0, out: Vec::new() }
    }

    pub fn feel(&self) -> &Feel {
        &self.feel
    }

    pub fn news(&mut self, news: &News, now: Micros, deck: impl Fn() -> f64, does: &mut impl FnMut(Does, Micros)) {
        let at = match *news {
            News::Down { button: Key::Hand, at } => {
                self.hand_off(deck);
                self.jog.down(&mut self.out);
                at
            }
            News::Up { button: Key::Hand, at, why: Why::Finger } => {
                self.let_go = Some(at);
                return;
            }
            News::Up { button: Key::Hand, at, .. } => {
                self.jog.up(&self.feel, at.max(self.last), false, deck, &mut self.out);
                at
            }
            News::Down { button: key, at } => return self.button(key, true, at, does),
            News::Up { button: key, at, why } => {
                if why == Why::Finger {
                    return self.button(key, false, at, does);
                }
                return button(key).into_iter().for_each(|button| does(Does::Lost(button), at));
            }
            News::Browse { clicks, at } => return does(Does::Turn(clicks), at),
            News::Tempo { place, at } => return does(Does::Tempo(self.feel.tempo(place)), at),
            News::Wheel { place, at, .. } => {
                self.step = Some((at, None));
                self.jog.turned(&self.feel, place, at, deck, &mut self.out);
                at
            }
            News::Gone(_) | News::Fault(Fault::NoWheel) => {
                self.hand_off(deck);
                self.jog.lost(&self.feel, &mut self.out);
                self.step = None;
                now
            }
            News::Here { .. } | News::Fault(_) => return,
        };
        self.give(at, does);
    }

    /// The reader took this message, and its news were given. It says how the wheel stood when the board made it, also when
    /// it comes late: the board's clock tells how long that was after the last step.
    pub fn message(
        &mut self,
        reader: &Reader,
        bytes: &[u8],
        now: Micros,
        deck: impl Fn() -> f64,
        does: &mut impl FnMut(Does, Micros),
    ) {
        let Ok(message) = Message::read(bytes) else { return };
        if let Some(at) = self.let_go {
            self.hand_off(&deck);
            self.give(at, does);
        }
        if !reader.is_here() || !message.flags.has(Flags::WHEEL) {
            return;
        }
        if message.down.has(Key::Hand) && !self.jog.has_hand() {
            if reader.held().has(Key::Hand) {
                // The sensor was away for so short a time that the board didn't let go of the hand. It is still there.
                self.jog.down(&mut self.out);
            } else {
                // It was there before the board, or nobody knows when it came. Until it leaves, it does nothing, and the
                // reader doesn't tell how the wheel turns.
                self.jog.lost(&self.feel, &mut self.out);
            }
        }
        let known = self.step.as_mut().map_or(now, |(at, time)| {
            let time = *time.get_or_insert(message.time);
            now.min(*at + u64::from(message.time.wrapping_sub(time)))
        });
        self.jog.tick(&self.feel, known, deck, &mut self.out);
        self.give(known, does);
    }

    /// The hand is gone, if the news said so.
    fn hand_off(&mut self, deck: impl Fn() -> f64) {
        if let Some(at) = self.let_go.take() {
            self.jog.up(&self.feel, at.max(self.last), true, deck, &mut self.out);
        }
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
