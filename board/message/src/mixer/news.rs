use core::fmt;

use super::{Choice, KNOBS, Key, Knob};
use crate::{Away, Flags, Unreadable, Why};

/// What the mixer has to know. All times are microseconds on the clock of the mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// The board is there, and this is where everything stands. `waiting` was already down, one bit for each [`Key`]: it does
    /// nothing until a finger has let go of it. `again` is false only for the first time since the mixer started.
    Here {
        again: bool,
        waiting: u16,
        /// Simulated hands, a start after a hang.
        flags: Flags,
        /// `None`: the converter doesn't answer. Then every knob is told by [`News::Moved`] as soon as it does.
        places: Option<[u16; KNOBS]>,
        choice: Choice,
        at: u64,
    },
    /// A knob or a slider stands somewhere else. The board leaves out what is only trembling.
    Moved {
        knob: Knob,
        place: u16,
        at: u64,
    },
    Down {
        key: Key,
        at: u64,
    },
    /// Only for a button that went [`News::Down`] before. Each of those gets exactly one.
    Up {
        key: Key,
        at: u64,
        why: Why,
    },
    /// The TIME knob: clicks since the last news of it. Clockwise is more than 0.
    Turned {
        clicks: i32,
        at: u64,
    },
    /// One of the two turning switches stands somewhere else.
    Chosen {
        choice: Choice,
        at: u64,
    },
    Fault(Fault),
    /// Nothing comes from the board any more. What was held was let go just before.
    Gone(Away),
}

/// Something that must be seen, and be in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// More changes than a message repeats, or a change while the board was out of reach, or a press while the mixer was still
    /// finding out what is true. None of them was done.
    Missed {
        unseen: u32,
    },
    /// What the list of changes says doesn't fit what is down. A fault in a program.
    Confused,
    /// This press was made too long ago, or nobody knows when, so it does nothing.
    TooLate {
        key: Key,
    },
    /// The converter doesn't answer any more, so all knobs and sliders stay where they were. When it does again, every one of
    /// them is told by [`News::Moved`].
    NoKnobs,
    /// The board hears nothing from the mixer any more, so its lights don't show what the mixer does.
    NoLights,
    Unreadable(Unreadable),
}

/// Short, and without a word that only a builder knows.
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Missed { .. } => f.write_str("Mixer buttons: a press may be lost"),
            Fault::Confused => f.write_str("Mixer buttons: something went wrong"),
            Fault::TooLate { key } => write!(f, "Too late: {}", key.name()),
            Fault::NoKnobs => f.write_str("The knobs and sliders don't answer"),
            Fault::NoLights => f.write_str("The lights of the mixer don't follow"),
            Fault::Unreadable(_) => f.write_str("Knobs and mixer don't have the same version"),
        }
    }
}
