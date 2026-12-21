//! What came out, against what should have. Nothing here knows how the deck works: it only reads the sound.
//!
//! Levels are in dB, where 0 dB is a full volume peak of 1.0. Silence is `f64::NEG_INFINITY`.

use deck_core::Frame;

/// Frames of a [`crate::tracks::places`] track that came out one after the other, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// Where the run starts in the sound.
    pub out: usize,
    /// Which track frame that is.
    pub place: u64,
    pub frames: usize,
}

/// The parts of `sound` that are exactly the track, in order. Frames in between (silence, blends) belong to no run.
pub fn runs(sound: &[Frame]) -> Vec<Run> {
    todo!()
}

/// The loudest moment above 3 kHz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    pub db: f64,
    /// Where it is in the sound, to within 1 ms.
    pub frame: usize,
}

/// Looks for a click in the sound of a [`crate::tracks::low_notes`] track, where nothing above 3 kHz is in the music.
/// Takes the louder of left and right. The start and the end of `sound` are not jumps: what comes before and after is
/// taken as unknown, and not as silence, so cutting a piece out of a recording doesn't make a click.
/// What is measured doesn't depend on `rate`, from 44.1 to 96 kHz.
pub fn click(sound: &[Frame], rate: u32) -> Click {
    todo!()
}

/// Where a kick landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kick {
    /// Where it starts, in frames of the sound. Exact to 0.01 ms for a kick that wasn't changed.
    pub at: f64,
    /// Its level against the kick of [`crate::tracks::kicks`], in dB. 0 when it wasn't changed.
    pub db: f64,
}

/// Every kick in the sound of a [`crate::tracks::kicks`] track, in order. It finds them without being told where they
/// should be, so a kick that is missing, doubled or far too late can't hide. `speed` is how fast the track was played:
/// 1.0 is normal, and a kick played faster is shorter and higher.
pub fn kicks(sound: &[Frame], rate: u32, speed: f64) -> Vec<Kick> {
    todo!()
}

/// The frequency of one pure note, in Hz, for a note between 20 Hz and 20 kHz that lasts at least half a second.
/// Exact to one part in a million over 5 seconds. `None` when there is no clear note.
pub fn pitch(sound: &[Frame], rate: u32) -> Option<f64> {
    todo!()
}

/// How far `hz` is from `wanted`, in cents. A cent is a hundredth of a semitone.
pub fn cents(hz: f64, wanted: f64) -> f64 {
    todo!()
}

/// Everything in the sound that isn't the pure note itself, against the level of the note, in dB. The note is fitted
/// on the sound itself: its exact frequency, level and phase. False notes, hiss, wobbles and drop-outs all count.
/// `None` when there is no clear note.
pub fn noise(sound: &[Frame], rate: u32) -> Option<f64> {
    todo!()
}

/// The first frame where two recordings differ by more than `threshold`, on either side.
/// When one is longer, the shorter one is taken as silent after its end.
pub fn first_difference(a: &[Frame], b: &[Frame], threshold: f32) -> Option<usize> {
    todo!()
}
