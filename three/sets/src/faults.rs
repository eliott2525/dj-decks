//! Mistakes that are put in on purpose, to see whether the judge finds them.

use crate::judge::{Way, check};

/// One mistake.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// A way inside the mixer that it must not have. The copies of the judge have it too.
    Inside(Way),
    /// One player loses one piece in 10,000, and says nothing.
    LostPiece,
    /// Two pieces are changed over on their way, and each one has its number.
    Swapped,
    /// The mixer itself changes them over.
    SwappedInside,
    /// When pieces are missing, the mixer puts the new sound behind the old one as if nothing had happened.
    OldSound,
    OpensWithoutAsking,
    /// A player waits when the mixer doesn't read.
    WaitsForMixer,
    /// One bit of one number, once.
    OneBit,
    /// 3 ms, once.
    Gap,
    MemoryGrows,
    /// Its card never asks again: from some moment on, or after the first time that it was gone.
    Stops,
    StopsAfterCard,
    /// One number of one piece is another one when it comes out of the cable.
    CableChanges,
    /// Player B sends its pieces, and all of them are silent.
    Mute,
    /// Player B never finds the mixer.
    NeverConnects,
    /// The mixer never says that a player is gone.
    SaysNothing,
}

impl Fault {
    /// Every one, with its name and the check that has to find it.
    pub const ALL: [(&str, Fault, &str); 30] = [
        ("a leak of -120 dB through a closed slider", Fault::Inside(Way::PastTheSlider(1e-6)), check::LEAK),
        ("the same, 3.9 s late", Fault::Inside(Way::Late(1e-6, 187_200)), check::LEAK),
        ("the headphones in the room at -100 dB", Fault::Inside(Way::EarsIntoRoom(1e-5)), check::EARS),
        ("a channel without Cue in the headphones at -120 dB", Fault::Inside(Way::PastCue(1e-6)), check::CUE),
        ("a delay that grows by one frame a minute", Fault::Inside(Way::DelayGrows), check::DELAY),
        ("a clock that isn't corrected", Fault::Inside(Way::NotCorrected), check::RESERVE),
        ("a lost piece in 10,000", Fault::LostPiece, check::PIECES),
        ("two pieces changed over on the way", Fault::Swapped, check::PIECES),
        ("two pieces changed over by the mixer", Fault::SwappedInside, check::ALONE),
        ("old sound after a return", Fault::OldSound, check::ALONE),
        ("a mixer that opens without asking the hands", Fault::OpensWithoutAsking, check::GATE),
        ("a player that waits for the mixer", Fault::WaitsForMixer, check::WAITS),
        ("one changed bit", Fault::OneBit, check::BITS),
        ("a gap of 3 ms", Fault::Gap, check::BITS),
        ("memory that grows", Fault::MemoryGrows, check::MEMORY),
        ("a mixer that is too loud behind its limiter", Fault::Inside(Way::Louder(1.2)), check::LOUD),
        ("a player that is never heard again after a failure", Fault::Inside(Way::StaysAway), check::SILENCE),
        ("a mixer that doesn't say who is gone", Fault::SaysNothing, check::SAID),
        ("a mixer that stops for ever", Fault::Stops, check::BLOCKS),
        ("a mixer that never comes back when its card was gone", Fault::StopsAfterCard, check::BLOCKS),
        ("one number that the cable changes", Fault::CableChanges, check::MADE),
        ("a sound that begins with another delay", Fault::Inside(Way::BeginsWrong), check::RETURNS),
        ("a dead right side in the room", Fault::Inside(Way::Dead(1)), check::SOUND),
        ("a dead left side in the headphones", Fault::Inside(Way::Dead(2)), check::SOUND),
        ("left and right changed over", Fault::Inside(Way::Sides), check::SOUND),
        ("everything 1% too quiet", Fault::Inside(Way::Louder(0.99)), check::SOUND),
        ("a hole of one block every ten seconds", Fault::Inside(Way::Clicks), check::SOUND),
        ("a player that sends only silence", Fault::Mute, check::PLAYS),
        ("a player that never connects", Fault::NeverConnects, check::ARRIVES),
        ("a player that comes back after 0.9 s", Fault::Inside(Way::ComesLate), check::RECOVERY),
    ];

    /// The way inside the mixer that it has.
    pub fn inside(self) -> Option<Way> {
        if let Fault::Inside(way) = self { Some(way) } else { None }
    }
}
