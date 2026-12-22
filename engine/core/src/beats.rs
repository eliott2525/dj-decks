use crate::MAX_FRAMES;

/// Places closer than this, in frames, are the same place. Calculating with fractions is never exact.
const SAME: f64 = 1e-3;

/// Where the beats are, in track frames, from first to last. A steady tempo is a list with equal gaps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Beats(Box<[f64]>);

impl Beats {
    /// Keeps the places that are finite and not before the start, in order, each one once.
    pub fn new(places: impl IntoIterator<Item = f64>) -> Beats {
        let mut places: Vec<f64> = places.into_iter().filter(|p| p.is_finite() && *p >= 0.0).collect();
        places.sort_by(f64::total_cmp);
        places.dedup();
        Beats(places.into())
    }

    /// Equal gaps over the whole track. `first` is the time of any beat, in seconds: the list also goes back from it
    /// to the start of the track. Empty when `bpm` isn't between 1 and 1000, when `first` isn't finite, or when the beats
    /// would be less than 100 frames apart. Stops at [`MAX_FRAMES`].
    pub fn steady(bpm: f64, first: f64, rate: u32, frames: u64) -> Beats {
        if !(1.0..=1000.0).contains(&bpm) || !first.is_finite() {
            return Beats::default();
        }
        let gap = 60.0 / bpm * f64::from(rate);
        if gap < 100.0 {
            return Beats::default();
        }
        let mut start = (first * f64::from(rate)).rem_euclid(gap);
        // Rounding can turn a beat at 0 into one just before 0, which would come out as a whole gap.
        if gap - start < SAME {
            start = 0.0;
        }
        let end = frames.min(MAX_FRAMES) as f64;
        // Each place is calculated from the start, so rounding errors don't add up. A beat on the very end stays on it.
        let count = ((end + SAME - start) / gap).floor() + 1.0;
        Beats::new((0..count.max(0.0) as u64).map(|i| (start + i as f64 * gap).min(end)))
    }

    /// All the places, in order.
    pub fn places(&self) -> &[f64] {
        &self.0
    }

    /// Where quantize puts a press made at `place`: on the nearest beat, if it is at most half a beat away and before
    /// `end`, the length of the track. Beats from `end` on, to a thousandth of a frame, don't exist for this, also not to
    /// know how long a beat is.
    /// Exactly between two beats, to a thousandth of a frame, on the earlier one.
    /// Outside the list, a beat is as long as the first or the last one. `None` when no beat is that close, or when
    /// there are fewer than two.
    pub fn nearest(&self, place: f64, end: Option<u64>) -> Option<f64> {
        let inside = self.0.partition_point(|b| end.is_none_or(|end| end as f64 - *b >= SAME));
        let beats = self.0.get(..inside)?;
        let at = |i: usize| beats.get(i).copied();
        let after = beats.partition_point(|b| *b < place);
        match (after.checked_sub(1).and_then(at), at(after)) {
            (Some(previous), Some(next)) => {
                Some(if (place - previous) - (next - place) <= SAME { previous } else { next })
            }
            (Some(last), None) => {
                let gap = last - at(after.checked_sub(2)?)?;
                (place - last <= gap / 2.0 + SAME).then_some(last)
            }
            (None, Some(first)) => {
                let gap = at(1)? - first;
                // Written so that a place that isn't a number has no beat.
                (first - place <= gap / 2.0 + SAME).then_some(first)
            }
            (None, None) => None,
        }
    }
}
