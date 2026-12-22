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

    /// The beat nearest to `place`, among those not after `end`. Exactly between two beats, to a
    /// thousandth of a frame, the earlier one.
    /// `None` when there is no such beat.
    pub fn nearest(&self, place: f64, end: Option<u64>) -> Option<f64> {
        let inside = match end {
            Some(end) => self.0.get(..self.0.partition_point(|b| *b <= end as f64))?,
            None => &self.0,
        };
        let after = inside.partition_point(|b| *b < place);
        let next = inside.get(after).copied();
        let previous = after.checked_sub(1).and_then(|i| inside.get(i)).copied();
        match (previous, next) {
            (Some(p), Some(n)) => Some(if (place - p) - (n - place) <= SAME { p } else { n }),
            (one, other) => one.or(other),
        }
    }
}
