//! The one place where presses come in: keys, drawn buttons, the touch screen, and later the real buttons. This part says
//! what each of them does to the deck. It never waits for the screen. No files, no threads, no clock. The rules are in
//! `../SPEC.md`.
#![forbid(unsafe_code)]

use deck_core::{BEATS_MAX, BEATS_MIN, Beats, Press, Status, TEMPO_MAX};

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
    /// Goes to this part of the whole track, from 0 to 1, on a deck that doesn't play. Whoever holds the track does it:
    /// the engine has no press for it.
    Place(f64),
    /// Moves the tempo slider to this place: 0.04 is 4% faster.
    Tempo(f64),
    /// Moves it by this much from where it was last put.
    TempoBy(f64),
}

/// What the deck is told, in order.
pub type Presses = Vec<Press>;

/// The deck answers a press a moment later. For this long after a press, a switch stands where that press put it (C2).
const ASKED: u64 = 400_000_000;
/// A worn contact gives two presses for one. For this long after Loop out made a loop, it doesn't leave it (C3).
const BOUNCE: u64 = 500_000_000;
/// A Loop in that waits is forgotten at most this often (C9).
const FORGET: u64 = 1_000_000_000;
/// How much slower or faster the track goes while Push back or Push on is down (C7).
const PUSH: f64 = 0.02;
/// The tempo goes in steps of a tenth of a percent (C8).
const STEPS: f64 = 1000.0;

/// What the hands did so far, as far as the next press depends on it.
#[derive(Debug, Clone)]
pub struct Controls {
    jump: f64,
    tempo: f64,
    /// When Loop out made a loop.
    looped: Option<u64>,
    /// When a Loop in that waited too long was forgotten.
    forgot: Option<u64>,
    quantize: Asked,
    key_lock: Asked,
    slip: Asked,
    /// Which of the two push buttons are down. The last one counts.
    pushing: Vec<f64>,
}

/// Where a press wanted a switch, and when.
type Asked = Option<(bool, u64)>;

impl Default for Controls {
    fn default() -> Controls {
        Controls {
            jump: 4.0,
            tempo: 0.0,
            looped: None,
            forgot: None,
            quantize: None,
            key_lock: None,
            slip: None,
            pushing: Vec::new(),
        }
    }
}

/// The other place of a switch that the deck says is `on` (C2).
fn other(asked: &mut Asked, on: bool, now: u64) -> bool {
    let on = asked.filter(|(_, at)| now.saturating_sub(*at) < ASKED).map_or(on, |(wanted, _)| wanted);
    *asked = Some((!on, now));
    !on
}

/// The deck can loop and jump this many beats.
fn possible(beats: f64) -> bool {
    (BEATS_MIN..=BEATS_MAX).contains(&beats)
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
        match act {
            Act::Down(button) => self.down(button, now, status, beats),
            Act::Up(Button::Cue) => vec![Press::CueUp],
            Act::Up(Button::PushBack) => self.push(-PUSH, false),
            Act::Up(Button::PushOn) => self.push(PUSH, false),
            Act::Up(_) => Vec::new(),
            Act::LoopSize(size) if beats && possible(size) => sized(size, status),
            Act::Jump(by) if beats && possible(by.abs()) => {
                self.jump = by.abs();
                vec![Press::Jump(by)]
            }
            Act::LoopSize(_) | Act::Jump(_) | Act::Place(_) => Vec::new(),
            Act::Tempo(to) => self.tempo_to(to),
            Act::TempoBy(by) => self.tempo_to(((self.tempo + by) * STEPS).round() / STEPS),
        }
    }

    fn down(&mut self, button: Button, now: u64, status: &Status, beats: bool) -> Presses {
        match button {
            Button::Play => vec![Press::Play],
            Button::Cue => vec![Press::CueDown],
            Button::LoopIn => vec![Press::LoopIn],
            Button::LoopOut => match self.looped {
                _ if status.looping.is_none() => {
                    // Without a start there is no loop to protect.
                    self.looped = status.mark.map(|_| now);
                    vec![Press::LoopOut]
                }
                Some(made) if now.saturating_sub(made) < BOUNCE => Vec::new(),
                _ => vec![Press::LoopExit],
            },
            Button::Four => quick(4.0, 0.5, Press::LoopHalve, status, beats),
            Button::Eight => quick(8.0, 2.0, Press::LoopDouble, status, beats),
            Button::JumpBack if beats => vec![Press::Jump(-self.jump)],
            Button::JumpAhead if beats => vec![Press::Jump(self.jump)],
            Button::Quantize => vec![Press::Quantize(other(&mut self.quantize, status.quantize, now))],
            Button::KeyLock => vec![Press::KeyLock(other(&mut self.key_lock, status.key_lock, now))],
            Button::Slip => vec![Press::Slip(other(&mut self.slip, status.slip, now))],
            Button::PushBack => self.push(-PUSH, true),
            Button::PushOn => self.push(PUSH, true),
            Button::JumpBack | Button::JumpAhead => Vec::new(),
            Button::Browse | Button::Search | Button::Waveform | Button::Back | Button::Knob => Vec::new(),
        }
    }

    /// One of the push buttons goes down or comes up (C7).
    fn push(&mut self, by: f64, down: bool) -> Presses {
        let bend = |pushing: &[f64]| pushing.last().copied().unwrap_or(0.0);
        let before = bend(&self.pushing);
        self.pushing.retain(|held| *held != by);
        if down {
            self.pushing.push(by);
        }
        let after = bend(&self.pushing);
        if before == after { Vec::new() } else { vec![Press::Bend(after)] }
    }

    fn tempo_to(&mut self, to: f64) -> Presses {
        if to.is_nan() {
            return Vec::new();
        }
        // Never a zero below 0, which would be written with a minus.
        self.tempo = to.clamp(-TEMPO_MAX, TEMPO_MAX) + 0.0;
        vec![Press::Tempo(self.tempo)]
    }

    /// Another track comes: what was asked of the old one counts no more. A new track is off the loop, and slip is off.
    pub fn new_track(&mut self) {
        self.looped = None;
        self.slip = None;
    }

    /// What must be told without a press, at least 10 times a second (rule C9). `beats` are those of the track.
    pub fn tick(&mut self, now: u64, status: &Status, beats: Option<&Beats>) -> Presses {
        let (Some(mark), None, Some(beats)) = (status.mark, status.looping, beats) else {
            return Vec::new();
        };
        if self.forgot.is_some_and(|at| now.saturating_sub(at) < FORGET) {
            return Vec::new();
        }
        let number = |place: f64| beats.number(place, None);
        let waits = number(status.position).zip(number(mark as f64)).map_or(0.0, |(here, start)| here - start);
        // With quantize, Loop out takes the nearest beat, so half a beat more still makes a loop of 64.
        let most = if status.quantize { BEATS_MAX + 0.5 } else { BEATS_MAX };
        if waits <= most {
            return Vec::new();
        }
        self.forgot = Some(now);
        vec![Press::LoopExit]
    }
}

/// `4 beat` and `8 beat`: a loop of that many beats, or the one that is on half or double as long (C4).
fn quick(size: f64, times: f64, change: Press, status: &Status, beats: bool) -> Presses {
    if status.looping.is_none() {
        return if beats { vec![Press::LoopBeats(size)] } else { Vec::new() };
    }
    if possible(status.loop_beats.unwrap_or(1.0) * times) { vec![change] } else { Vec::new() }
}

/// A key of the row of loop sizes (C5).
fn sized(size: f64, status: &Status) -> Presses {
    let on = status.loop_beats.unwrap_or(f64::NAN);
    if status.looping.is_none() {
        return vec![Press::LoopBeats(size)];
    }
    if on == size {
        return vec![Press::LoopExit];
    }
    let times = (size / on).log2();
    // Not a number and without end fail here too.
    if times.fract() == 0.0 {
        let change = if times > 0.0 { Press::LoopDouble } else { Press::LoopHalve };
        return vec![change; times.abs() as usize];
    }
    vec![Press::LoopExit, Press::LoopBeats(size)]
}
