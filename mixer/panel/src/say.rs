//! What happened, as a sentence for a person.

use board_message::mixer::{Fault, KNOBS, Knob};
use board_message::{Away, Flags};
use std::fmt;

/// Something that a person should read. Each one is said once, when it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    /// The board is there. `walks` has one bit for each [`Knob`] that goes back to its place slowly.
    Here {
        flags: Flags,
        walks: u16,
    },
    /// The board is there, and doesn't know where its knobs stand.
    Blind,
    /// The converter answers again.
    Sees {
        walks: u16,
    },
    Gone(Away),
    Fault(Fault),
}

/// A knob as a person calls it.
pub fn name(knob: Knob) -> &'static str {
    match knob {
        Knob::GainA => "Gain A",
        Knob::HighA => "High A",
        Knob::MidA => "Mid A",
        Knob::LowA => "Low A",
        Knob::FilterA => "Filter A",
        Knob::SliderA => "slider A",
        Knob::GainB => "Gain B",
        Knob::HighB => "High B",
        Knob::MidB => "Mid B",
        Knob::LowB => "Low B",
        Knob::FilterB => "Filter B",
        Knob::SliderB => "slider B",
        Knob::Main => "the main volume",
        Knob::Blend => "Blend",
        Knob::Phones => "the headphones volume",
        Knob::Amount => "LEVEL/DEPTH",
    }
}

/// "`Gain A`, `slider B` and `Blend` go to where the knobs stand".
fn walk(f: &mut fmt::Formatter<'_>, walks: u16) -> fmt::Result {
    let count = walks.count_ones() as usize;
    if count == 0 {
        return Ok(());
    }
    f.write_str(": ")?;
    if count == KNOBS {
        return f.write_str("everything goes to where the knobs stand");
    }
    let which = Knob::ALL.into_iter().filter(|knob| walks & 1 << knob.number() != 0);
    for (i, knob) in which.enumerate() {
        let before = if i == 0 {
            ""
        } else if i + 1 == count {
            " and "
        } else {
            ", "
        };
        write!(f, "{before}{}", name(knob))?;
    }
    f.write_str(if count == 1 { " goes to where its knob stands" } else { " go to where their knobs stand" })
}

impl fmt::Display for Say {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Say::Here { flags, walks } => {
                f.write_str("The knobs are there")?;
                if flags.has(Flags::SIMULATED) {
                    f.write_str(", but only pretended")?;
                }
                if flags.has(Flags::HUNG) {
                    f.write_str(", after their board hung and started again")?;
                }
                walk(f, *walks)
            }
            Say::Blind => f.write_str("The board of the knobs is there, but it can't say where they stand"),
            Say::Sees { walks } => {
                f.write_str("The knobs and sliders answer again")?;
                walk(f, *walks)
            }
            Say::Gone(away) => {
                f.write_str(match away {
                    Away::Unplugged => "The cable of the knobs is out",
                    Away::Silent => "The board of the knobs says nothing",
                    Away::Restarted => "The board of the knobs starts again",
                })?;
                f.write_str(". The music goes on as it was")
            }
            Say::Fault(fault) => fault.fmt(f),
        }
    }
}

/// The sentences that nobody has read yet. When too many wait, the oldest one is dropped.
#[derive(Debug, Clone, Default)]
pub(crate) struct Says {
    waiting: [Option<Say>; 16],
}

impl Says {
    pub(crate) fn add(&mut self, say: Say) {
        if self.waiting.iter().all(Option::is_some) {
            self.next();
        }
        if let Some(free) = self.waiting.iter_mut().find(|slot| slot.is_none()) {
            *free = Some(say);
        }
    }

    /// One more knob walks, in the sentence that was added last.
    pub(crate) fn walks_too(&mut self, knob: u16) {
        if let Some(Say::Sees { walks }) = self.waiting.iter_mut().flatten().last() {
            *walks |= knob;
        }
    }

    pub(crate) fn next(&mut self) -> Option<Say> {
        self.waiting.rotate_left(1);
        self.waiting.last_mut().and_then(Option::take)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_like_a_sentence() {
        let bits = |knobs: &[Knob]| knobs.iter().fold(0, |all, knob| all | 1 << knob.number());
        for (say, text) in [
            (Say::Here { flags: Flags(0), walks: 0 }, "The knobs are there"),
            (
                Say::Here { flags: Flags(Flags::HUNG), walks: bits(&[Knob::SliderB]) },
                "The knobs are there, after their board hung and started again: slider B goes to where its knob stands",
            ),
            (
                Say::Sees { walks: bits(&[Knob::GainA, Knob::Main, Knob::Blend]) },
                "The knobs and sliders answer again: Gain A, the main volume and Blend go to where their knobs stand",
            ),
            (Say::Gone(Away::Unplugged), "The cable of the knobs is out. The music goes on as it was"),
            (Say::Fault(Fault::NoKnobs), "The knobs and sliders don't answer"),
        ] {
            assert_eq!(say.to_string(), text);
        }
        assert!(Say::Here { flags: Flags(0), walks: u16::MAX }.to_string().contains(": everything goes"));
    }

    #[test]
    fn the_newest_sentences_are_kept_in_order() {
        let mut says = Says::default();
        assert_eq!(says.next(), None);
        for i in 0..20 {
            says.add(Say::Sees { walks: i });
        }
        for i in 4..20 {
            assert_eq!(says.next(), Some(Say::Sees { walks: i }));
        }
        assert_eq!(says.next(), None);
    }
}
