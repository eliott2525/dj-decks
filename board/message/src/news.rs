use core::fmt;

use crate::{Button, Buttons, Flags, Unreadable};

/// What the player has to know. All times are microseconds on the clock of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// The board is there. `waiting` was already down: it does nothing until a finger has let go of it. `again` is false
    /// only for the first time since the player started.
    Here {
        again: bool,
        waiting: Buttons,
        /// Simulated hands, a wheel, a start after a hang.
        flags: Flags,
    },
    Down {
        button: Button,
        at: u64,
    },
    /// Only for a button that went [`News::Down`] before. Each of those gets exactly one.
    Up {
        button: Button,
        at: u64,
        why: Why,
    },
    /// The Browse knob: clicks since the last news of it. Clockwise is more than 0.
    Browse {
        clicks: i32,
        at: u64,
    },
    /// The wheel: steps since the last news of it, and all steps so far.
    Wheel {
        steps: i32,
        place: i64,
        at: u64,
    },
    /// The tempo slider stands here: 0 at the end that is joined to ground, 65,520 at the other.
    Tempo {
        place: u16,
        at: u64,
    },
    Fault(Fault),
    /// Nothing comes from the board any more. What was held was let go just before.
    Gone(Away),
}

/// Why a button came up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A finger let go.
    Finger,
    /// It came up while changes were missed. When, nobody knows, so its time is now.
    Missed,
    /// The board is gone, and nobody can say if the finger is still there.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Away {
    /// The cable is out, or the board has no power.
    Unplugged,
    /// The cable is in, but the board says nothing. Also when it never said anything.
    Silent,
    /// It started again. [`News::Here`] follows when the player knows what is true, soon after.
    Restarted,
}

/// Something that must be seen: on the screen, and in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// More changes than a message repeats, or a change while the board was out of reach, or a press while the player was
    /// still finding out what is true. None of them was done.
    Missed {
        unseen: u32,
    },
    /// What the list of changes says doesn't fit what is down. A fault in a program.
    Confused,
    /// This press was made too long ago, or nobody knows when, so it does nothing.
    TooLate {
        button: Button,
    },
    /// The two tracks of the tempo slider say different things: dirt, or a loose wire. The tempo stays.
    TempoTracks {
        apart: u16,
    },
    /// The sensor of the wheel was there, and doesn't answer any more.
    NoWheel,
    /// The board hears nothing from the player any more, so its lights don't show what the deck does.
    NoLights,
    Unreadable(Unreadable),
}

/// For the screen. Short, and without a word that only a builder knows.
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Missed { .. } => f.write_str("Buttons: a press may be lost"),
            Fault::Confused => f.write_str("Buttons: something went wrong"),
            Fault::TooLate { button } => write!(f, "Too late: {}", button.name()),
            Fault::TempoTracks { .. } => f.write_str("Check the tempo slider"),
            Fault::NoWheel => f.write_str("The wheel doesn't answer"),
            Fault::NoLights => f.write_str("The lights of the buttons don't follow"),
            Fault::Unreadable(_) => f.write_str("Buttons and player don't have the same version"),
        }
    }
}

/// What to write in the log at the end of a night.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub messages: u64,
    /// Messages that never arrived. No harm by itself: the next one repeats what they said.
    pub messages_lost: u64,
    /// Changes that were done, each once.
    pub changes: u64,
    /// Changes that only a later message told.
    pub recovered: u64,
    /// Times that changes went by without being done.
    pub missed: u64,
    /// Presses that came too late to be done.
    pub too_late: u64,
    /// Movements of a contact without a press.
    pub ignored: u64,
    /// Impossible steps of the Browse knob and the wheel.
    pub bad_steps: u64,
    /// Times that the board was gone, for any reason.
    pub gone: u64,
}
