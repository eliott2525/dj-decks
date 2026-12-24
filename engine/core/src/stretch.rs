use crate::Frame;

/// Keeps the pitch while the speed changes. Key lock is made with it.
///
/// It works in **grains**: short pieces of the track that overlap. The deck decides which place of the track belongs in
/// the middle of each grain, so the sound can never drift away from the position. The grain machine only makes the pieces
/// fit together.
///
/// Its input is called **material**: the track read at its own pitch and at the sound card's rate, as if the speed was
/// normal. The deck has already joined the laps of a loop in it.
///
/// All methods run inside the sound card's deadline: no memory reserved or freed, no lock, no system call, no panic. The
/// result depends only on what is given, and never on the clock or on what was made before [`Stretch::begin`].
pub trait Stretch: Send {
    /// The output frames that one grain completes. At least 32, and it never changes.
    fn hop(&self) -> usize;

    /// The material frames that a grain looks at, on each side of its place.
    fn reach(&self) -> usize;

    /// How many output frames the first completed frame lies before the middle of its grain. A grain whose middle belongs
    /// at output frame `n` completes the frames from `n - behind()` to `n - behind() + hop() - 1`.
    fn behind(&self) -> usize;

    /// How many grains after [`Stretch::begin`] give a sound that isn't complete yet. The deck makes them early, and
    /// doesn't play what they give.
    fn lead(&self) -> usize;

    /// How many of the lead grains, from the first one on, only show the machine the sound before the start. The deck puts
    /// each of them two hops before the next one, the longest way that `moved` allows, also when the track is slower. So
    /// they bring enough earlier sound at any speed.
    ///
    /// Leave it at 0 when the machine needs no more earlier sound than the other lead grains bring at the slowest speed.
    /// That is so when each grain gets its whole window in `material`. A machine that puts its window together out of many
    /// small grains needs some.
    fn run_up(&self) -> usize {
        0
    }

    /// Forgets everything. The next grain is the first one of a new sound.
    fn begin(&mut self);

    /// Makes the next grain, whose middle belongs `hop()` output frames after the middle of the one before.
    ///
    /// `material` has `2 * reach()` frames, and `material[reach()]` is the place of this grain. `moved` is how many
    /// material frames this place lies after the one of the grain before: `hop()` at normal speed, more when the track is
    /// faster. It changes at any grain, between 0 and `2 * hop()`, and is anything at the first grain. `out` has `hop()`
    /// frames with any content, and gets the frames that are now complete.
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]);
}

/// Makes a grain machine for a sound card's rate. The deck calls it when it is made and when the rate changes, never
/// during a block.
pub type MakeStretch = fn(rate: u32) -> Box<dyn Stretch>;

/// The longest time that a grain machine may take to get ready after a start, in milliseconds (rule 49).
pub const KEY_LOCK_READY_MS: f64 = 60.0;

/// How long the sound takes to go from one way of reading to another, in milliseconds (rules 49 and 50).
pub const KEY_LOCK_BLEND_MS: f64 = 10.0;
