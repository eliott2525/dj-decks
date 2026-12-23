use crate::{Frame, Hand, Loaded, Nudge, Stamped, Wheel};

/// Presses that a deck can always keep waiting. Nobody presses this often in the time that a press waits.
pub const ROOM: usize = 64;

/// Turns presses into sound. The real engine is one, and the bench has pretend ones with faults.
///
/// All methods except [`Deck::set_rate`] run inside the sound card's deadline: no memory reserved or freed, no lock,
/// no file, no system call, no panic.
///
/// The sound depends only on the presses and their stamps. It never depends on how the output is cut into blocks, as long
/// as no press was refused and the track is decoded far enough. How far it is decoded is looked at once in each block.
pub trait Deck: Send {
    /// Hands over a press. Presses take effect in the order they were handed over, never one before an earlier one.
    /// At least [`ROOM`] presses can wait for their moment. When the deck has no room left, it gives the press back
    /// unchanged, and the caller tries again after the next block.
    fn press(&mut self, press: Stamped) -> Result<(), Stamped>;

    /// Hands over where the hand on the wheel is (rules 55 to 60). Reports are handed over in the order they were made.
    /// At least [`HAND_ROOM`](crate::HAND_ROOM) can wait, next to the presses. When the deck has no room left, it gives
    /// the report back unchanged. At the same output frame, presses take effect before reports, whatever the order in
    /// which the two kinds were handed over.
    ///
    /// A deck without a wheel ignores it.
    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        let _ = hand;
        Ok(())
    }

    /// Hands over how far the edge of the wheel has gone (rules 84 to 86), in the order in which the reports were made. At
    /// least [`HAND_ROOM`](crate::HAND_ROOM) can wait, next to the presses and the reports of the hand. When the deck has no
    /// room left, it gives the report back unchanged. At the same output frame, presses and hands take effect first.
    ///
    /// A deck without a wheel ignores it.
    fn nudge(&mut self, nudge: Nudge) -> Result<(), Nudge> {
        let _ = nudge;
        Ok(())
    }

    /// Says what the hand is on. [`Wheel::TRACKPAD`] before the first call. It counts from the next output frame at which
    /// no hand is on and the path rests. A deck without a wheel ignores it.
    fn set_wheel(&mut self, wheel: Wheel) {
        let _ = wheel;
    }

    /// Makes the next `out.len()` output frames. `out` can have any length, including 0, and any content.
    fn render(&mut self, out: &mut [Frame]);

    /// Where the deck stands, just before the next output frame.
    fn status(&self) -> Status;

    /// The place of [`Status::position`], but not cut to the track (rule 63). A hand can pull the track before its first
    /// frame, and then this is below 0. A deck that doesn't know it gives the position.
    fn real_position(&self) -> f64 {
        self.status().position
    }

    /// A track the deck doesn't need any more, to be freed on another thread. The deck keeps no other way to reach it or
    /// its beats. Call this after each block, until it gives nothing.
    ///
    /// After a [`Press::Beats`](crate::Press::Beats) it gives the beats that the deck doesn't need any more. The deck keeps
    /// no other way to reach these beats either. But the track with them is the one that is still on the deck, or an empty
    /// one if there was none.
    fn take_back(&mut self) -> Option<Loaded>;

    /// The sound card now runs at another rate. Never called during a block, so it may reserve memory.
    /// The track, the position and the buttons stay as they were, as in rule 26 of `engine/SPEC.md`. `frame` goes on
    /// counting, and what was heard before the change counts as heard at the change.
    fn set_rate(&mut self, rate: u32);

    /// How long the blend at the jump of a loop lasts at most, in milliseconds. It is [`LOOP_MS`](crate::LOOP_MS) before
    /// the first call. It can be from [`LOOP_SHORT_MS`](crate::LOOP_SHORT_MS) to [`LOOP_LONG_MS`](crate::LOOP_LONG_MS): a
    /// value outside counts as the nearest one inside, and one that isn't a number does nothing.
    /// It counts for each blend that hasn't begun, and stays with a new track and another sound card.
    /// A deck without this setting ignores it.
    fn set_loop_blend(&mut self, _ms: f64) {}
}

/// What the deck is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    /// No track.
    #[default]
    Empty,
    /// Silent, waiting at a position.
    Paused,
    /// Playing.
    Playing,
    /// Playing only while Cue is held.
    Previewing,
}

/// What the deck tells the screen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Status {
    /// The next output frame to be made.
    pub frame: u64,
    pub state: State,
    /// How many tracks were put on the deck so far. 0 before the first.
    pub track: u64,
    /// The track frame that belongs to `frame`. Between 0 and the length of the track, also when the hand is further
    /// (rule 63). While a start rises or waits for the decoder, it is the starting point (rules 11 and 24 of
    /// `engine/SPEC.md`).
    pub position: f64,
    /// The cue point, in track frames.
    pub cue: u64,
    pub quantize: bool,
    /// Where the tempo slider stands: 0.04 is 4% faster.
    pub tempo: f64,
    /// How fast the track moves at `frame`: 1 at normal speed, 0 when it stands still (no track, paused, or a start that
    /// waits for the decoder). While it plays, it differs from `1 + tempo` only while the speed is on its way to a new
    /// tempo, during a nudge, and under the hand. There it can be below 0, which is backwards.
    pub speed: f64,
    /// The hand is on the wheel, or the track still follows it after the release (rules 57 and 59). `state` says what the
    /// deck does without the hand.
    pub hand: bool,
    /// The pitch stays the same when the tempo changes.
    pub key_lock: bool,
    /// The start that Loop in marked, as long as no loop is on.
    pub mark: Option<u64>,
    /// The loop that is on.
    pub looping: Option<Loop>,
    /// How many beats the loop that is on has, if it is a loop of beats (rule 74).
    pub loop_beats: Option<f64>,
    /// Slip is on.
    pub slip: bool,
    /// While slip is in use: where the track would be, which is where it returns to (rules 88 to 90). Between 0 and the
    /// length of the track.
    pub ghost: Option<f64>,
    /// Output frames that needed a part of the track that wasn't decoded yet. Counted since the deck was made.
    pub missing: u64,
}

/// A loop that is on, in track frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    /// The first frame of each lap.
    pub start: u64,
    /// Can have a fraction, because beats rarely fall on a whole frame. Each lap is a whole number of frames, and the
    /// fraction is carried into the next one (rule 30).
    pub length: f64,
}

impl Loop {
    /// Where the next lap would begin.
    pub fn end(&self) -> f64 {
        self.start as f64 + self.length
    }

    /// `O(k)` of rule 30: how many track frames lap `k` lies behind the straight place.
    pub fn behind(&self, lap: u64) -> u64 {
        (lap as f64 * self.length + 0.5).floor() as u64
    }
}
