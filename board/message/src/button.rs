use core::fmt;

/// Everything on the player that is down or up. The numbers go over the cable, so they never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Button {
    Play = 0,
    Cue = 1,
    LoopIn = 2,
    /// Loop out, and Exit while a loop is on.
    LoopOut = 3,
    /// `4 beat ½×`
    Four = 4,
    /// `8 beat 2×`
    Eight = 5,
    /// The Browse knob, pushed.
    Knob = 6,
    JumpBack = 7,
    JumpAhead = 8,
    /// Not a button: a hand is on the wheel. It needs the same care, so it goes the same way.
    Hand = 31,
}

impl Button {
    pub const ALL: [Button; 10] = [
        Button::Play,
        Button::Cue,
        Button::LoopIn,
        Button::LoopOut,
        Button::Four,
        Button::Eight,
        Button::Knob,
        Button::JumpBack,
        Button::JumpAhead,
        Button::Hand,
    ];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(number: u8) -> Option<Button> {
        Button::ALL.into_iter().find(|b| b.number() == number)
    }

    /// The names of the screen's robot, and `hand`.
    pub fn name(self) -> &'static str {
        match self {
            Button::Play => "play",
            Button::Cue => "cue",
            Button::LoopIn => "loop-in",
            Button::LoopOut => "loop-out",
            Button::Four => "four",
            Button::Eight => "eight",
            Button::Knob => "knob",
            Button::JumpBack => "jump-back",
            Button::JumpAhead => "jump-ahead",
            Button::Hand => "hand",
        }
    }
}

/// A set of buttons, one bit for each number from 0 to 31.
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Buttons(pub u32);

impl Buttons {
    pub const NONE: Buttons = Buttons(0);

    pub fn has(self, button: Button) -> bool {
        self.has_number(button.number())
    }

    pub fn has_number(self, number: u8) -> bool {
        self.0 >> (number & 31) & 1 == 1
    }

    pub fn put(&mut self, number: u8, down: bool) {
        let bit = 1 << (number & 31);
        self.0 = if down { self.0 | bit } else { self.0 & !bit };
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The numbers in it, from low to high.
    pub fn numbers(self) -> impl Iterator<Item = u8> {
        (0..32).filter(move |n| self.has_number(*n))
    }
}

impl fmt::Debug for Buttons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Buttons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return f.write_str("none");
        }
        for (i, number) in self.numbers().enumerate() {
            f.write_str(if i > 0 { "+" } else { "" })?;
            match Button::from_number(number) {
                Some(button) => f.write_str(button.name())?,
                None => write!(f, "number-{number}")?,
            }
        }
        Ok(())
    }
}
