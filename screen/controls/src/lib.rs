//! The one place where presses come in: keys, drawn buttons, the touch screen, and later the real buttons. This part says
//! what each of them does to the deck. It never waits for the screen. No files, no threads, no clock. The rules are in
//! `../SPEC.md`.
#![forbid(unsafe_code)]

use deck_core::{Press, Status};

/// A button of the player. Those before [`Button::Browse`] work on the sound, and the rest on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Play,
    Cue,
    LoopIn,
    /// Loop out, and Exit while a loop is on.
    LoopOut,
    /// `4 beat ½×`
    Four,
    /// `8 beat 2×`
    Eight,
    JumpBack,
    JumpAhead,
    Quantize,
    KeyLock,
    Slip,
    /// Slower for as long as it is down, as a push against the edge of the wheel.
    PushBack,
    PushOn,
    Browse,
    Search,
    Waveform,
    Back,
    /// The big knob, pushed.
    Knob,
}

impl Button {
    pub const ALL: [Button; 18] = [
        Button::Play,
        Button::Cue,
        Button::LoopIn,
        Button::LoopOut,
        Button::Four,
        Button::Eight,
        Button::JumpBack,
        Button::JumpAhead,
        Button::Quantize,
        Button::KeyLock,
        Button::Slip,
        Button::PushBack,
        Button::PushOn,
        Button::Browse,
        Button::Search,
        Button::Waveform,
        Button::Back,
        Button::Knob,
    ];

    /// It works on the sound, so it must work also when the screen stands still.
    pub fn is_sound(self) -> bool {
        !matches!(self, Button::Browse | Button::Search | Button::Waveform | Button::Back | Button::Knob)
    }

    /// Its name in the robot and in `--help`.
    pub fn name(self) -> &'static str {
        match self {
            Button::Play => "play",
            Button::Cue => "cue",
            Button::LoopIn => "loop-in",
            Button::LoopOut => "loop-out",
            Button::Four => "four",
            Button::Eight => "eight",
            Button::JumpBack => "jump-back",
            Button::JumpAhead => "jump-ahead",
            Button::Quantize => "quantize",
            Button::KeyLock => "key-lock",
            Button::Slip => "slip",
            Button::PushBack => "push-back",
            Button::PushOn => "push-on",
            Button::Browse => "browse",
            Button::Search => "search",
            Button::Waveform => "waveform",
            Button::Back => "back",
            Button::Knob => "knob",
        }
    }

    pub fn from_name(name: &str) -> Option<Button> {
        Button::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// Something that a hand does to the sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Down(Button),
    Up(Button),
    /// A key of the row of loop sizes, in beats.
    LoopSize(f64),
    /// A key of the row of jumps, in beats, below 0 for backwards.
    Jump(f64),
    /// Moves the tempo slider to this place: 0.04 is 4% faster.
    Tempo(f64),
    /// Moves it by this much from where it was last put.
    TempoBy(f64),
}

/// What the deck is told, in order.
pub type Presses = Vec<Press>;

/// What the hands did so far, as far as the next press depends on it.
#[derive(Debug, Clone)]
pub struct Controls {
    jump: f64,
    tempo: f64,
    looped: Option<u64>,
}

impl Default for Controls {
    fn default() -> Controls {
        Controls { jump: 4.0, tempo: 0.0, looped: None }
    }
}

impl Controls {
    /// How many beats the two jump buttons jump.
    pub fn jump(&self) -> f64 {
        self.jump
    }

    /// Where the tempo slider was put. The deck follows a moment later.
    pub fn tempo(&self) -> f64 {
        self.tempo
    }

    /// What this does to the deck (rules C1 to C10). `now` is in nanoseconds. `status` is what the deck said last.
    /// `beats`: the beats of the track are known.
    pub fn act(&mut self, act: Act, now: u64, status: &Status, beats: bool) -> Presses {
        let _ = (act, now, status, beats, self.looped);
        Vec::new()
    }

    /// What must be told without a press, at least 10 times a second (rule C9).
    pub fn tick(&mut self, now: u64, status: &Status) -> Presses {
        let _ = (now, status);
        Vec::new()
    }
}
