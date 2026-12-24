//! Which wire goes where. The program of the board, the tests and the drawing `pins.svg` all read this one table.
//! PROVISIONAL: nothing has been wired yet.
use board_message::Button;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A switch to ground, with a resistor to 3.3 V. Pressed is 0 V.
    Key(Button),
    BrowseA,
    BrowseB,
    /// The moving contact of track 1 or 2 of the tempo slider.
    Tempo(u8),
    Light(Button),
    /// The angle sensor of the wheel.
    SensorOut,
    SensorSelect,
    SensorClock,
    SensorIn,
    /// 3.3 V while a hand is on the wheel, with a resistor to ground.
    Hand,
    /// Feeds the chip that feels the hand. It learns what "no hand" is when it gets power.
    HandPower,
    /// Changes each time the board is sure of a change, to measure how long the rest takes.
    Saw,
    Free,
}

#[derive(Debug, Clone, Copy)]
pub struct Pin {
    /// GP number: the name in the program.
    pub gp: u8,
    /// The place on the edge of the Pico, from 1 to 40.
    pub leg: u8,
    pub is: Use,
    /// For the drawing.
    pub to: &'static str,
    /// The part between the pin and the control.
    pub part: &'static str,
}

const fn pin(gp: u8, leg: u8, is: Use, to: &'static str, part: &'static str) -> Pin {
    Pin { gp, leg, is, to, part }
}

const PULL_UP: &str = "4.7 kΩ to 3.3 V";

pub const PINS: [Pin; 26] = [
    pin(0, 1, Use::Free, "", ""),
    pin(1, 2, Use::Free, "", ""),
    pin(2, 4, Use::Key(Button::Play), "Play", PULL_UP),
    pin(3, 5, Use::Key(Button::Cue), "Cue", PULL_UP),
    pin(4, 6, Use::BrowseA, "Browse A", PULL_UP),
    pin(5, 7, Use::BrowseB, "Browse B", PULL_UP),
    pin(6, 9, Use::Key(Button::Knob), "Browse push", "2.2 kΩ to 3.3 V"),
    pin(7, 10, Use::Key(Button::LoopIn), "Loop in", PULL_UP),
    pin(8, 11, Use::Key(Button::LoopOut), "Loop out / Exit", PULL_UP),
    pin(9, 12, Use::Key(Button::Four), "4 beat ½×", PULL_UP),
    pin(10, 14, Use::Key(Button::Eight), "8 beat 2×", PULL_UP),
    pin(11, 15, Use::Key(Button::JumpBack), "Jump back", PULL_UP),
    pin(12, 16, Use::Key(Button::JumpAhead), "Jump ahead", PULL_UP),
    pin(13, 17, Use::Free, "", ""),
    pin(14, 19, Use::Light(Button::Play), "Play light", "330 Ω in series"),
    pin(15, 20, Use::Light(Button::Cue), "Cue light", "330 Ω in series"),
    pin(16, 21, Use::SensorOut, "Wheel sensor: data out", ""),
    pin(17, 22, Use::SensorSelect, "Wheel sensor: select", ""),
    pin(18, 24, Use::SensorClock, "Wheel sensor: clock", ""),
    pin(19, 25, Use::SensorIn, "Wheel sensor: data in", ""),
    pin(20, 26, Use::Hand, "Hand on the wheel", "330 Ω in series, 4.7 kΩ and 100 nF to ground"),
    pin(21, 27, Use::HandPower, "Power of the touch board", ""),
    pin(22, 29, Use::Saw, "Test: the board saw it", ""),
    pin(26, 31, Use::Tempo(1), "Tempo track 1", "100 nF to pin 33"),
    pin(27, 32, Use::Tempo(2), "Tempo track 2", "100 nF to pin 33"),
    pin(28, 34, Use::Free, "", ""),
];

/// Inside the Pico: high makes its 3.3 V steadier, for the tempo slider.
pub const STEADY_SUPPLY: u8 = 23;

/// Turn this round if the real sensor counts down when the wheel turns clockwise. Its datasheet doesn't say.
pub const WHEEL_COUNTS_BACKWARDS: bool = false;

/// The pin with this use. A use that isn't in the table stops the build.
pub const fn gp(is: Use) -> u8 {
    let mut i = 0;
    while i < PINS.len() {
        let same = match (PINS[i].is, is) {
            (Use::Key(a), Use::Key(b)) | (Use::Light(a), Use::Light(b)) => a as u8 == b as u8,
            (Use::Tempo(a), Use::Tempo(b)) => a == b,
            (Use::BrowseA, Use::BrowseA)
            | (Use::BrowseB, Use::BrowseB)
            | (Use::SensorOut, Use::SensorOut)
            | (Use::SensorSelect, Use::SensorSelect)
            | (Use::SensorClock, Use::SensorClock)
            | (Use::SensorIn, Use::SensorIn)
            | (Use::Hand, Use::Hand)
            | (Use::HandPower, Use::HandPower)
            | (Use::Saw, Use::Saw) => true,
            _ => false,
        };
        if same {
            return PINS[i].gp;
        }
        i += 1;
    }
    panic!("no pin has this use")
}

/// The switches that are wired to ground.
pub const KEYS: [Button; 9] = [
    Button::Play,
    Button::Cue,
    Button::LoopIn,
    Button::LoopOut,
    Button::Four,
    Button::Eight,
    Button::Knob,
    Button::JumpBack,
    Button::JumpAhead,
];
