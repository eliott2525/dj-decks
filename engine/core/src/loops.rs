use crate::{Beats, LOOP_LONG_MS, LOOP_SHORT_MS, Loop, blend_at};

/// Places closer than this, in frames, are the same place (matches `beats.rs`).
const SAME: f64 = 1e-3;

/// Shortest allowed loop, in milliseconds of track time (rules 28 and 37).
const MIN_LOOP_MS: f64 = 10.0;

/// Output frames processed per scratch batch when mixing two voices of a blend.
pub(crate) const BLEND_CHUNK: usize = 256;

/// A Loop in mark waiting for Loop out (rules 27 and 28).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    /// Whole track frame reported in `Status::mark`, used for `cue` and `Loop::start`.
    pub start: u64,
    /// Exact beat position if quantized, or `start as f64` if not, so `length = end - start` keeps beat fractions.
    pub exact: f64,
}

/// The volumes of a blend from an old sound to a new one, and of a way back that can multiply it (rules 29 and 31).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fade {
    pub start_frame: u64,
    pub len: usize,
    /// Start and length of the second blend, when an Exit turns back during this one.
    pub back: Option<(u64, usize)>,
}

impl Fade {
    pub fn new(start_frame: u64, len: usize) -> Fade {
        Fade { start_frame, len, back: None }
    }

    pub fn end_frame(&self) -> u64 {
        let end = self.start_frame.saturating_add(self.len as u64);
        match self.back {
            Some((start, len)) => end.max(start.saturating_add(len as u64)),
            None => end,
        }
    }

    /// Volumes `[old, new]` at output `frame`.
    #[inline]
    pub fn weights_at(&self, frame: u64) -> [f32; 2] {
        let since = |start: u64| usize::try_from(frame.saturating_sub(start)).unwrap_or(usize::MAX);
        let [g_old, n1] = blend_at(since(self.start_frame), self.len);
        match self.back {
            Some((start, len)) if frame >= start => {
                let [keep_new, _] = blend_at(since(start), len);
                let g_new = n1 * keep_new;
                [1.0 - g_new, g_new]
            }
            _ => [g_old, n1],
        }
    }
}

/// An active two-voice blend between two laps (rules 29, 31 and 35).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActiveBlend {
    pub old_behind: u64,
    pub new_behind: u64,
    pub old_lap: u64,
    pub new_lap: u64,
    /// Loop session id that created this blend (`0` for an Exit-return blend).
    pub loop_id: u32,
    pub fade: Fade,
    /// Start of the loop for a loop jump (rule 32), or `None` for an Exit-return blend (rule 29).
    pub guard_start: Option<u64>,
    /// True when the loop was shortened mid-blend (rule 37), so lap counting rebases once this blend ends.
    pub rebase_on_end: bool,
    /// True once the sound came back from a hole during this blend (rule 37): only the lap that stays is heard.
    pub alone: bool,
}

impl ActiveBlend {
    pub fn end_frame(&self) -> u64 {
        self.fade.end_frame()
    }

    /// The behind offset that stays active once this blend finishes.
    pub fn dest_behind(&self) -> u64 {
        if self.fade.back.is_some() { self.old_behind } else { self.new_behind }
    }

    /// Volumes `[g_old, g_new]` for `old_behind` and `new_behind` at output `frame` (rules 29, 31 and 37).
    #[inline]
    pub fn weights_at(&self, frame: u64) -> [f32; 2] {
        if self.alone {
            return if self.fade.back.is_some() { [1.0, 0.0] } else { [0.0, 1.0] };
        }
        self.fade.weights_at(frame)
    }
}

/// An Exit-return blend waiting for the current loop blend to finish (rule 29).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingExit {
    pub target_behind: u64,
    pub blend_len: usize,
    /// The loop that was left, because its length still limits the blend if the setting changes before it begins.
    pub left: Loop,
}

/// Blend length for `lp` in whole output frames: `ms` or half the loop, rounded down (rule 31).
pub(crate) fn blend_frames(ms: f64, lp: Loop, file_rate: u32, card_rate: u32) -> usize {
    let cap = ms * f64::from(card_rate) / 1000.0;
    let half_loop = 0.5 * lp.length * f64::from(card_rate) / f64::from(file_rate.max(1));
    cap.min(half_loop).floor().max(0.0) as usize
}

/// Shortest blend allowed when `J - B` is already past but `J` is still ahead, rounded down (rule 31).
pub(crate) fn short_blend_frames(card_rate: u32) -> usize {
    (LOOP_SHORT_MS * f64::from(card_rate) / 1000.0).floor().max(0.0) as usize
}

/// Longest possible loop blend at `card_rate`, in whole output frames rounded down (rule 31).
pub(crate) fn max_blend_frames(card_rate: u32) -> usize {
    (LOOP_LONG_MS * f64::from(card_rate) / 1000.0).floor().max(0.0) as usize
}

/// Actual length of a loop blend starting at `now` for jump frame `j` (rule 31).
/// When `J - B` is already past and `J` is still at least `LOOP_SHORT_MS` away, the blend ends at `J`.
/// Otherwise it lasts `b_full` frames.
pub(crate) fn jump_blend_len(now: u64, j: u64, b_full: usize, short_min: usize) -> usize {
    if j > now {
        let rem = j - now;
        if rem < b_full as u64 && rem >= short_min as u64 {
            return rem as usize;
        }
    }
    b_full
}

/// Shortest allowed loop length in track frames (10 ms, and at least 1 frame so `O(k)` always grows).
pub(crate) fn min_loop_frames(file_rate: u32) -> f64 {
    (MIN_LOOP_MS * f64::from(file_rate) / 1000.0).max(1.0)
}

/// Beats up to and including `end` (to `SAME`), for Loop out (rule 28).
fn beats_inclusive(beats: &Beats, end: Option<u64>) -> &[f64] {
    let places = beats.places();
    let count = places.partition_point(|b| end.is_none_or(|e| *b <= e as f64 + SAME));
    places.get(..count).unwrap_or(&[])
}

/// Nearest beat to `place` including a beat on the very end of the track (rule 28).
pub(crate) fn nearest_beat_inclusive(beats: &Beats, place: f64, end: Option<u64>) -> Option<f64> {
    let slice = beats_inclusive(beats, end);
    let at = |i: usize| slice.get(i).copied();
    let after = slice.partition_point(|b| *b < place);
    match (after.checked_sub(1).and_then(at), at(after)) {
        (Some(previous), Some(next)) => Some(if (place - previous) - (next - place) <= SAME { previous } else { next }),
        (Some(last), None) => {
            let gap = last - at(after.checked_sub(2)?)?;
            (place - last <= gap / 2.0 + SAME).then_some(last)
        }
        (None, Some(first)) => {
            let gap = at(1)? - first;
            (first - place <= gap / 2.0 + SAME).then_some(first)
        }
        (None, None) => None,
    }
}

/// One-beat gap at `start_exact` for rule 28: between the last beat at or before `start_exact` and the next one.
/// Before the first beat it is the first gap; at or after the last beat it is the last gap.
pub(crate) fn one_beat_gap(beats: &Beats, start_exact: f64, end: Option<u64>) -> Option<f64> {
    let slice = beats_inclusive(beats, end);
    if slice.len() < 2 {
        return None;
    }
    let after = slice.partition_point(|b| *b <= start_exact);
    let i = after.saturating_sub(1).min(slice.len() - 2);
    let a = slice.get(i).copied()?;
    let b = slice.get(i + 1).copied()?;
    Some(b - a)
}

/// Largest lap `k >= 0` that has begun at `straight_place`: `start + O(k) <= straight_place` (rule 30).
/// Computed in O(1) so a press many laps late never loops over laps.
pub(crate) fn lap_at_place(lp: Loop, straight_place: f64) -> u64 {
    let start = lp.start as f64;
    if !straight_place.is_finite() || !lp.length.is_finite() || lp.length < 1.0 || straight_place < start {
        return 0;
    }
    let delta = straight_place - start;
    let est = ((delta.floor() + 0.5) / lp.length).floor().max(0.0);
    let mut k = if est >= (u64::MAX / 2) as f64 { u64::MAX / 2 } else { est as u64 };
    // `O(k)` is within 0.5 of `k * length`, so the estimate is at most 1 lap away. 8 steps is fixed and ample.
    for _ in 0..8 {
        let next = k.saturating_add(1);
        if start + lp.behind(next) as f64 <= straight_place {
            k = next;
        } else if k > 0 && start + lp.behind(k) as f64 > straight_place {
            k -= 1;
        } else {
            break;
        }
    }
    k
}

/// Wraps a paused whole track frame back into `lp` if it is at or past `start + O(1)`, or at the very end of the track,
/// because a loop may end one frame after it (rules 28 and 33).
pub(crate) fn wrap_paused_pos(pos: u64, lp: Loop, len: Option<u64>) -> u64 {
    let place = if pos < lp.start.saturating_add(lp.behind(1)) {
        pos
    } else {
        pos.saturating_sub(lp.behind(lap_at_place(lp, pos as f64)))
    };
    if len.is_some_and(|l| place >= l) { lp.start } else { place }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lap_at_place_matches_linear_scan_for_fractional_lengths() {
        let lp = Loop { start: 100, length: 441.37 };
        for k_expected in [0u64, 1, 2, 10, 99, 1_000, 100_000] {
            let edge = (lp.start + lp.behind(k_expected)) as f64;
            assert_eq!(lap_at_place(lp, edge), k_expected);
            assert_eq!(lap_at_place(lp, edge + 0.99), k_expected);
            if k_expected > 0 {
                assert_eq!(lap_at_place(lp, edge - 1e-6), k_expected - 1);
            }
        }
    }

    #[test]
    fn jump_blend_len_shortens_to_j_above_min_and_uses_full_below() {
        let b_full = 1764;
        let short_min = 220;
        // Normal on-time start at `J - B`.
        assert_eq!(jump_blend_len(5000 - 1764, 5000, b_full, short_min), 1764);
        // Past `J - B` with 500 frames left (>= 220): shortened to 500, ends at J.
        assert_eq!(jump_blend_len(4500, 5000, b_full, short_min), 500);
        // Exactly `short_min` frames before J: shortened to 220, ends at J.
        assert_eq!(jump_blend_len(4780, 5000, b_full, short_min), 220);
        // 1 frame closer than `short_min`: uses full B frames.
        assert_eq!(jump_blend_len(4781, 5000, b_full, short_min), 1764);
        // At or past J: uses full B frames.
        assert_eq!(jump_blend_len(5000, 5000, b_full, short_min), 1764);
        assert_eq!(jump_blend_len(6000, 5000, b_full, short_min), 1764);
        // J < B (trigger clamped to 0) with 300 frames left: shortened to 300.
        assert_eq!(jump_blend_len(0, 300, b_full, short_min), 300);
    }

    #[test]
    fn one_beat_gap_handles_before_inside_and_after_beats() {
        let beats = Beats::new([100.0, 600.0, 1200.0]);
        assert_eq!(one_beat_gap(&beats, 50.0, None), Some(500.0));
        assert_eq!(one_beat_gap(&beats, 100.0, None), Some(500.0));
        assert_eq!(one_beat_gap(&beats, 599.9, None), Some(500.0));
        assert_eq!(one_beat_gap(&beats, 600.0, None), Some(600.0));
        assert_eq!(one_beat_gap(&beats, 1200.0, None), Some(600.0));
        assert_eq!(one_beat_gap(&beats, 2000.0, None), Some(600.0));
        // Beat on the exact end counts for Loop out.
        assert_eq!(nearest_beat_inclusive(&beats, 1190.0, Some(1200)), Some(1200.0));
    }
}
