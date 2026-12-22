use crate::MAX_FRAMES;
use crate::sinc::{SincTable, track_pos};

/// Where the playhead reads from a straight line started at `start_at` and `start_pos`.
/// Kept separate from volume envelopes so speed changes and jumps stay independent of loudness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Playhead {
    /// The start that the owner made. Every frame's place is counted from here, also after a hole, so it never picks
    /// up a rounding error.
    pub start_at: u64,
    pub start_pos: f64,
}

impl Playhead {
    pub fn new(start_at: u64, start_pos: f64) -> Playhead {
        Playhead { start_at, start_pos }
    }

    /// Track frame belonging to output frame `n`. During the 2 ms of a start it is the starting point (rule 11).
    pub fn place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        let k = n.saturating_sub(self.start_at).max(start_frames);
        track_pos(self.start_pos, k, start_frames, file_rate, card_rate)
    }

    /// Number of frames in `0..=limit` from `k0` until the end of the track is reached. During the 2 ms of a start the
    /// track can't end, because the position doesn't move yet (rule 11).
    pub fn frames_until_end(
        &self,
        k0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: u64,
        limit: usize,
    ) -> usize {
        let len = len as f64;
        if k0 >= start_frames {
            return frames_until(self.start_pos, k0, start_frames, file_rate, card_rate, len, limit);
        }
        if self.start_pos >= len {
            return 0;
        }
        let rest = usize::try_from(start_frames - k0).unwrap_or(usize::MAX);
        if rest >= limit {
            return limit;
        }
        rest + frames_until(self.start_pos, start_frames, start_frames, file_rate, card_rate, len, limit - rest)
    }

    /// Number of frames in `0..=limit` from `k0` until exactly one fall is left in the decoded part.
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_underrun(
        &self,
        k0: u64,
        start_frames: u64,
        stop_frames: usize,
        file_rate: u32,
        card_rate: u32,
        decoded: u64,
        limit: usize,
    ) -> usize {
        let end = decoded as f64 - fall_before_underrun(stop_frames, file_rate, card_rate);
        frames_until(self.start_pos, k0, start_frames, file_rate, card_rate, end, limit)
    }
}

/// Track frames advanced per output frame.
pub(crate) fn step_for(file_rate: u32, card_rate: u32) -> f64 {
    f64::from(file_rate) / f64::from(card_rate)
}

/// Track frames that one fall needs before the decoded part runs out. The last ones are those that the rate converter
/// needs after a place.
pub(crate) fn fall_before_underrun(stop_frames: usize, file_rate: u32, card_rate: u32) -> f64 {
    stop_frames as f64 * step_for(file_rate, card_rate) + SincTable::reach(file_rate, card_rate) as f64
}

/// Rounds a raw track position to a valid paused whole frame (rules 9 and 10).
pub(crate) fn round_pause_pos(raw: f64, len: Option<u64>) -> u64 {
    let whole = if raw.is_finite() && raw >= 0.0 { raw.round().min(MAX_FRAMES as f64) as u64 } else { 0 };
    match len {
        Some(0) => 0,
        Some(l) => whole.min(l - 1),
        None => whole.min(MAX_FRAMES - 1),
    }
}

/// Number of frames in `0..=limit` from `k0` until the place in the track is `end` or later.
fn frames_until(
    start_pos: f64,
    k0: u64,
    start_frames: u64,
    file_rate: u32,
    card_rate: u32,
    end: f64,
    limit: usize,
) -> usize {
    let place = |n: usize| track_pos(start_pos, k0.saturating_add(n as u64), start_frames, file_rate, card_rate);
    let first = place(0);
    if limit == 0 || first >= end {
        return 0;
    }
    let about = ((end - first) / step_for(file_rate, card_rate)).ceil().max(0.0);
    let mut n = if about >= limit as f64 { limit } else { about as usize };
    // The estimate can be a frame off, because `track_pos` rounds in its own way. 8 is more than enough.
    for _ in 0..8 {
        if n < limit && place(n) < end {
            n += 1;
        } else if n > 0 && place(n - 1) >= end {
            n -= 1;
        } else {
            break;
        }
    }
    n
}
