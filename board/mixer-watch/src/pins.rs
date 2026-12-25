//! Which wire goes where. The program of the board and the tests read this one table. PROVISIONAL: nothing is wired yet.
use board_message::mixer::{Key, Knob};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// The small display.
    DisplayData,
    DisplayClock,
    /// High: the next bits are dots, and not words.
    DisplayDots,
    /// Low: the clock is for the display. High between two messages.
    DisplaySelect,
    /// Low while the display must forget everything.
    DisplayReset,
    /// A switch to ground, with a resistor to 3.3 V. Pressed is 0 V.
    Key(Key),
    TimeA,
    TimeB,
    /// The chain of light chips.
    LightsClock,
    LightsData,
    /// High for a moment: the lights take over what was shifted in.
    LightsLatch,
    /// High: all lights are dark, whatever they were told.
    LightsOff,
    /// What converter 1, 2 or 3 answers.
    Answer(u8),
    /// Low while the converters are asked.
    Select,
    Clock,
    /// The question to all three.
    Question,
    /// Changes each time the board is sure of a change, to measure how long the rest takes.
    Saw,
    /// High while the board looks at everything, to measure how much of its time that takes.
    Busy,
    Free,
}

#[derive(Debug, Clone, Copy)]
pub struct Pin {
    /// GP number: the name in the program.
    pub gp: u8,
    /// The place on the edge of the Pico, from 1 to 40.
    pub leg: u8,
    pub is: Use,
    pub to: &'static str,
    /// The part between the pin and the control.
    pub part: &'static str,
}

const fn pin(gp: u8, leg: u8, is: Use, to: &'static str, part: &'static str) -> Pin {
    Pin { gp, leg, is, to, part }
}

const PULL_UP: &str = "4.7 kΩ to 3.3 V";
const SERIES: &str = "330 Ω in series";

pub const PINS: [Pin; 26] = [
    pin(0, 1, Use::DisplayData, "Display: data", SERIES),
    pin(1, 2, Use::DisplayClock, "Display: clock", SERIES),
    pin(2, 4, Use::Key(Key::CueA), "Cue A", PULL_UP),
    pin(3, 5, Use::Key(Key::CueB), "Cue B", PULL_UP),
    pin(4, 6, Use::Key(Key::Effect), "ON/OFF", PULL_UP),
    pin(5, 7, Use::Key(Key::Tap), "TAP", PULL_UP),
    pin(6, 9, Use::Key(Key::Shorter), "BEAT ◀", PULL_UP),
    pin(7, 10, Use::Key(Key::Longer), "BEAT ▶", PULL_UP),
    pin(8, 11, Use::DisplaySelect, "Display: select", "330 Ω in series, 100 kΩ to 3.3 V"),
    pin(9, 12, Use::DisplayDots, "Display: word or dots", SERIES),
    pin(10, 14, Use::LightsClock, "Lights: clock", SERIES),
    pin(11, 15, Use::LightsData, "Lights: data", SERIES),
    pin(12, 16, Use::LightsLatch, "Lights: latch", SERIES),
    pin(13, 17, Use::LightsOff, "Lights: off", "10 kΩ to 3.3 V"),
    pin(14, 19, Use::TimeA, "TIME A", PULL_UP),
    pin(15, 20, Use::TimeB, "TIME B", PULL_UP),
    pin(16, 21, Use::Answer(0), "Converter 1: data out", SERIES),
    pin(17, 22, Use::Answer(1), "Converter 2: data out", SERIES),
    pin(18, 24, Use::Answer(2), "Converter 3: data out", SERIES),
    pin(19, 25, Use::Select, "Converters: select", SERIES),
    pin(20, 26, Use::Clock, "Converters: clock", SERIES),
    pin(21, 27, Use::Question, "Converters: data in", SERIES),
    pin(22, 29, Use::Saw, "Test: the board saw it", ""),
    pin(26, 31, Use::Busy, "Test: the board looks", ""),
    pin(27, 32, Use::DisplayReset, "Display: reset", ""),
    pin(28, 34, Use::Free, "", ""),
];

/// The buttons of the panel. `TIME` can't be pushed.
pub const KEYS: [Key; 6] = [Key::CueA, Key::CueB, Key::Effect, Key::Tap, Key::Shorter, Key::Longer];

/// The pin with this use. A use that isn't in the table stops the build.
pub const fn gp(is: Use) -> u8 {
    let mut i = 0;
    while i < PINS.len() {
        let same = match (PINS[i].is, is) {
            (Use::Key(a), Use::Key(b)) => a as u8 == b as u8,
            (Use::Answer(a), Use::Answer(b)) => a == b,
            (Use::DisplayData, Use::DisplayData)
            | (Use::DisplayClock, Use::DisplayClock)
            | (Use::DisplayDots, Use::DisplayDots)
            | (Use::DisplaySelect, Use::DisplaySelect)
            | (Use::DisplayReset, Use::DisplayReset)
            | (Use::TimeA, Use::TimeA)
            | (Use::TimeB, Use::TimeB)
            | (Use::LightsClock, Use::LightsClock)
            | (Use::LightsData, Use::LightsData)
            | (Use::LightsLatch, Use::LightsLatch)
            | (Use::LightsOff, Use::LightsOff)
            | (Use::Select, Use::Select)
            | (Use::Clock, Use::Clock)
            | (Use::Question, Use::Question)
            | (Use::Saw, Use::Saw)
            | (Use::Busy, Use::Busy) => true,
            _ => false,
        };
        if same {
            return PINS[i].gp;
        }
        i += 1;
    }
    panic!("no pin has this use")
}

/// How many converters there are, and how many ways each of them has.
pub const CONVERTERS: usize = 3;
pub const WAYS: usize = 8;

/// The converter and the way of a knob: strip A, strip B, and the middle of the panel.
pub const fn way(knob: Knob) -> (usize, usize) {
    let number = knob as usize;
    (number / 6, number % 6)
}

/// The two turning switches, and how many places they have. Only two effects exist so far.
pub const EFFECT: (usize, usize) = (2, 4);
pub const CHANNEL: (usize, usize) = (2, 5);
pub const EFFECTS: u8 = 6;
pub const CHANNELS: u8 = 3;
