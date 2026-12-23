use crate::laps::Laps;
use crate::{Beats, LOOP_LONG_MS, LOOP_SHORT_MS, Loop, blend_at};

/// Places closer than this, in frames, are the same place (matches `beats.rs`).
pub(crate) const SAME: f64 = 1e-3;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// An active blend of two places of the track: the jump of a loop, a way back, or a jump that nobody could foresee (rules 29,
/// 31, 35 and 72).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActiveBlend {
    pub old_behind: i64,
    pub new_behind: i64,
    /// Loop session id that created this blend (`0` for the others).
    pub loop_id: u32,
    pub fade: Fade,
    /// It is the jump of a loop, so the position goes over where the new lap reaches the start (rule 32).
    pub of_loop: bool,
    /// When `Some((new_id, new_lp))`, the loop was shortened mid-blend (rule 37), so laps rebase with the new id once
    /// this blend ends.
    pub rebase_on_end: Option<(u32, Loop)>,
    /// True once the sound came back from a hole during this blend (rule 37): only the lap that stays is heard.
    pub alone: bool,
}

impl ActiveBlend {
    pub fn end_frame(&self) -> u64 {
        self.fade.end_frame()
    }

    /// The behind offset that stays active once this blend finishes.
    pub fn dest_behind(&self) -> i64 {
        if self.fade.back.is_some() { self.old_behind } else { self.new_behind }
    }
}

/// An Exit-return blend waiting for the current loop blend to finish (rule 29).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingExit {
    /// The lap that was heard, with what was left there (rule 77).
    pub to: Laps,
    pub blend_len: usize,
    /// The loop that was on. What is heard until then still counts as its laps.
    pub loop_id: u32,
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
/// When `J - B` is already past, the blend ends at `J`, but lasts at least `LOOP_SHORT_MS`.
/// At `J` or after it, it lasts `b_full` frames.
pub(crate) fn jump_blend_len(now: u64, j: u64, b_full: usize, short_min: usize) -> usize {
    if j > now {
        let rem = j - now;
        if rem < b_full as u64 {
            return (rem as usize).max(short_min).min(b_full);
        }
    }
    b_full
}

/// Shortest allowed loop length in track frames (10 ms, and at least 1 frame so `O(k)` always grows).
pub(crate) fn min_loop_frames(file_rate: u32) -> f64 {
    (MIN_LOOP_MS * f64::from(file_rate) / 1000.0).max(1.0)
}

/// A position in beat units along a beat list: integer beat `index` plus fraction `frac` in `[0.0, 1.0)`.
/// Keeping `index` and `frac` separate preserves exact beat hits and full fraction precision over hours of music.
#[derive(Debug, Clone, Copy, PartialEq)]
struct BeatNumber {
    index: i64,
    frac: f64,
}

impl BeatNumber {
    /// Shifts by `beats` whole beats while preserving the exact fractional offset within a beat.
    fn add(self, beats: i64) -> BeatNumber {
        BeatNumber { index: self.index.saturating_add(beats), frac: self.frac }
    }
}

/// Maps a track `place` to its beat number along `slice` (which must have at least two beats, rule 28).
/// Before the first beat the list continues with its first gap; after the last beat with its last gap.
fn place_to_beat(slice: &[f64], place: f64) -> Option<BeatNumber> {
    if slice.len() < 2 || !place.is_finite() {
        return None;
    }
    let first = *slice.first()?;
    let second = *slice.get(1)?;
    let last_idx = slice.len() - 1;
    let prev_last = *slice.get(last_idx - 1)?;
    let last = *slice.get(last_idx)?;

    if place < first {
        let gap = second - first;
        if !gap.is_finite() || gap <= 0.0 {
            return None;
        }
        let raw = (place - first) / gap;
        let fl = raw.floor();
        let mut index = fl.clamp(-1e15, 0.0) as i64;
        let mut frac = raw - fl;
        if frac >= 1.0 {
            index = index.saturating_add(1);
            frac = 0.0;
        } else if frac < 0.0 {
            frac = 0.0;
        }
        return Some(BeatNumber { index, frac });
    }

    if place >= last {
        if place == last {
            return Some(BeatNumber { index: last_idx as i64, frac: 0.0 });
        }
        let gap = last - prev_last;
        if !gap.is_finite() || gap <= 0.0 {
            return None;
        }
        let raw = (place - last) / gap;
        let fl = raw.floor();
        let mut extra = fl.clamp(0.0, 1e15) as i64;
        let mut frac = raw - fl;
        if frac >= 1.0 {
            extra = extra.saturating_add(1);
            frac = 0.0;
        } else if frac < 0.0 {
            frac = 0.0;
        }
        return Some(BeatNumber { index: (last_idx as i64).saturating_add(extra), frac });
    }

    let after = slice.partition_point(|b| *b <= place);
    let i = after.saturating_sub(1).min(last_idx - 1);
    let a = *slice.get(i)?;
    if place == a {
        return Some(BeatNumber { index: i as i64, frac: 0.0 });
    }
    let b = *slice.get(i + 1)?;
    let gap = b - a;
    if !gap.is_finite() || gap <= 0.0 {
        return None;
    }
    let frac = ((place - a) / gap).clamp(0.0, 1.0);
    if frac >= 1.0 {
        return Some(BeatNumber { index: (i + 1) as i64, frac: 0.0 });
    }
    Some(BeatNumber { index: i as i64, frac })
}

/// Maps a `beat` number back to a track place along `slice` (at least two beats, rule 28).
/// When `beat.frac == 0.0` and `beat.index` is inside `slice`, returns the exact value from `slice`.
fn beat_to_place(slice: &[f64], beat: BeatNumber) -> Option<f64> {
    if slice.len() < 2 {
        return None;
    }
    let last_idx = slice.len() - 1;
    if beat.index < 0 {
        let first = *slice.first()?;
        let second = *slice.get(1)?;
        return Some(first + (beat.index as f64 + beat.frac) * (second - first));
    }
    if beat.index >= last_idx as i64 {
        let last = *slice.get(last_idx)?;
        if beat.index == last_idx as i64 && beat.frac == 0.0 {
            return Some(last);
        }
        let prev_last = *slice.get(last_idx - 1)?;
        return Some(last + ((beat.index - last_idx as i64) as f64 + beat.frac) * (last - prev_last));
    }
    let i = beat.index as usize;
    let a = *slice.get(i)?;
    if beat.frac == 0.0 {
        return Some(a);
    }
    let b = *slice.get(i + 1)?;
    Some(a + beat.frac * (b - a))
}

/// The number of beats of a loop from `mark` to the heard `place`, and its length (rules 28 and 74). It is the whole number,
/// at least 1, whose end is nearest to `place`: the smaller one on a tie, to a thousandth of a frame. When the length of the
/// track is known, it is at most the biggest number whose end is one frame after it. `None` when not even one beat fits,
/// or with fewer than two beats.
pub(crate) fn whole_beat_length(beats: &Beats, mark: Mark, place: f64, len: Option<u64>) -> Option<(f64, f64)> {
    let slice = beats.until(len)?;
    let start_beat = place_to_beat(slice, mark.exact)?;
    let heard_beat = place_to_beat(slice, place)?;

    let raw_lo =
        heard_beat.index.saturating_sub(start_beat.index).saturating_sub(i64::from(heard_beat.frac < start_beat.frac));
    let mut n = if raw_lo < 1 {
        1
    } else {
        let lo = raw_lo;
        let hi = lo.saturating_add(1);
        let end_lo = beat_to_place(slice, start_beat.add(lo))?;
        let end_hi = beat_to_place(slice, start_beat.add(hi))?;
        if (place - end_lo) - (end_hi - place) <= SAME { lo } else { hi }
    };

    if let Some(l) = len {
        let max_end = l as f64 + 1.0 + (mark.exact - mark.start as f64);
        let limit_beat = place_to_beat(slice, max_end)?;
        let mut max_k = limit_beat
            .index
            .saturating_sub(start_beat.index)
            .saturating_sub(i64::from(limit_beat.frac < start_beat.frac));
        let fits = |k: i64| -> bool {
            if k < 1 {
                return false;
            }
            let Some(end_k) = beat_to_place(slice, start_beat.add(k)) else {
                return false;
            };
            let len_k = end_k - mark.exact;
            len_k.is_finite() && mark.start as f64 + len_k <= l as f64 + 1.0
        };
        // Fixed 2-step check eliminates any 1-ULP rounding at the `l + 1.0` boundary.
        for _ in 0..2 {
            if fits(max_k.saturating_add(1)) {
                max_k = max_k.saturating_add(1);
            } else if max_k > 0 && !fits(max_k) {
                max_k -= 1;
            } else {
                break;
            }
        }
        if max_k < 1 {
            return None;
        }
        n = n.min(max_k);
    }

    let end_exact = beat_to_place(slice, start_beat.add(n))?;
    let length = end_exact - mark.exact;
    length.is_finite().then_some((n as f64, length))
}

/// Wraps a paused whole track frame back into `lp` if it is at or past `start + O(1)`, or at the very end of the track,
/// because a loop may end one frame after it (rules 28 and 33). The rest is 0, because the next start begins with that.
pub(crate) fn wrap_paused_pos(pos: u64, lp: Loop, len: Option<u64>) -> u64 {
    let place = if pos < lp.start.saturating_add(lp.behind(1)) {
        pos
    } else {
        pos.saturating_sub(lp.behind(Laps::default().last_begun(&lp, pos as f64)))
    };
    // Two laps can differ by one frame, so this can still be the first frame of the next one.
    let next_lap = place >= lp.start.saturating_add(lp.behind(1));
    if next_lap || len.is_some_and(|l| place >= l) { lp.start } else { place }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_blend_len_ends_at_j_but_never_below_the_shortest() {
        let b_full = 1764;
        let short_min = 220;
        // Normal on-time start at `J - B`.
        assert_eq!(jump_blend_len(5000 - 1764, 5000, b_full, short_min), 1764);
        // Past `J - B` with 500 frames left (>= 220): shortened to 500, ends at J.
        assert_eq!(jump_blend_len(4500, 5000, b_full, short_min), 500);
        // Exactly `short_min` frames before J: shortened to 220, ends at J.
        assert_eq!(jump_blend_len(4780, 5000, b_full, short_min), 220);
        // Closer than `short_min`: the shortest blend, a little past J.
        assert_eq!(jump_blend_len(4781, 5000, b_full, short_min), 220);
        assert_eq!(jump_blend_len(4999, 5000, b_full, short_min), 220);
        // Half a short loop can be shorter still.
        assert_eq!(jump_blend_len(4999, 5000, 200, short_min), 200);
        // At or past J: uses full B frames.
        assert_eq!(jump_blend_len(5000, 5000, b_full, short_min), 1764);
        assert_eq!(jump_blend_len(6000, 5000, b_full, short_min), 1764);
        // J < B (trigger clamped to 0) with 300 frames left: shortened to 300.
        assert_eq!(jump_blend_len(0, 300, b_full, short_min), 300);
    }

    #[test]
    fn whole_beat_length_handles_off_beat_starts_ties_and_eof_cap() {
        // Intro start before first beat (first beat at 14400, gap 24000): loop from frame 0 to 110400 -> 5 beats.
        let beats = Beats::steady(120.0, 0.3, 48_000, 24 * 24_000);
        let mark = Mark { start: 0, exact: 0.0 };
        assert_eq!(
            whole_beat_length(&beats, mark, 14_400.0 + 4.0 * 24_000.0, Some(24 * 24_000)),
            Some((5.0, 5.0 * 24_000.0))
        );

        // Uneven beats: tie-breaking in frames picks the smaller number of beats within SAME.
        let uneven = Beats::new([0.0, 1000.0, 3000.0, 4000.0]);
        let mid_mark = Mark { start: 500, exact: 500.0 }; // beat (0, 0.5): 1 beat -> 2000, 2 beats -> 3500, midpoint 2750
        assert_eq!(whole_beat_length(&uneven, mid_mark, 2750.0, Some(10_000)), Some((1.0, 1500.0)));
        assert_eq!(whole_beat_length(&uneven, mid_mark, 2750.0004, Some(10_000)), Some((1.0, 1500.0)));
        assert_eq!(whole_beat_length(&uneven, mid_mark, 2750.001, Some(10_000)), Some((2.0, 3000.0)));

        // Track length caps to the largest whole number of beats that fits (up to +1 frame), or None if 0 fit.
        let steady = Beats::new([0.0, 24_000.0, 48_000.0]);
        assert_eq!(
            whole_beat_length(&steady, Mark { start: 0, exact: 0.0 }, 62_000.0, Some(65_000)),
            Some((2.0, 48_000.0))
        );
        assert_eq!(whole_beat_length(&steady, Mark { start: 48_000, exact: 48_000.0 }, 49_000.0, Some(65_000)), None);

        // Beat on the very end stays exact even when start rounded up by up to 0.5 frame.
        let end_beats = Beats::new([23_999.2, 47_999.6, 72_000.0]);
        let (_, len) =
            whole_beat_length(&end_beats, Mark { start: 48_000, exact: 47_999.6 }, 68_000.0, Some(72_000)).unwrap();
        assert_eq!(len.to_bits(), (72_000.0_f64 - 47_999.6).to_bits());

        // Exactness over 3 hours of beats.
        let long_beats = Beats::steady(127.0, 0.123, 44_100, 3 * 3600 * 44_100);
        let i0 = 20_000;
        let start_b = long_beats.places()[i0];
        let end_b = long_beats.places()[i0 + 4];
        let (_, len) =
            whole_beat_length(&long_beats, Mark { start: start_b.round() as u64, exact: start_b }, end_b - 5.0, None)
                .unwrap();
        assert_eq!(len.to_bits(), (end_b - start_b).to_bits());
    }
}
