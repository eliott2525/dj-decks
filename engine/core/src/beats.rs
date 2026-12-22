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

    /// The place of beat `number`, counted from 0. A number with a fraction lies between two beats, in a straight line.
    /// Outside the list, beats go on with the first or the last gap, also below 0 (rule 71).
    /// Beats after `end`, the length of the track, don't exist for this. One on the very end does.
    /// `None` with fewer than two beats, or when `number` isn't finite.
    pub fn place(&self, number: f64, end: Option<u64>) -> Option<f64> {
        let beats = self.until(end)?;
        if !number.is_finite() {
            return None;
        }
        // The first beat of the gap that counts: the one that the number is in, or the nearest one of the list.
        let first = number.floor().clamp(0.0, beats.len().checked_sub(2)? as f64);
        let from = *beats.get(first as usize)?;
        let to = *beats.get(first as usize + 1)?;
        // Written so that a beat of the list comes out exactly.
        let part = number - first;
        Some(if part == 1.0 { to } else { from + part * (to - from) })
    }

    /// The number of the beat at `place`, with a fraction between two beats: the way back of [`Beats::place`].
    /// Closer than a thousandth of a frame to a beat, it is that beat.
    pub fn number(&self, place: f64, end: Option<u64>) -> Option<f64> {
        let beats = self.until(end)?;
        if !place.is_finite() {
            return None;
        }
        let last = beats.len().checked_sub(2)?;
        let first = beats.partition_point(|b| *b <= place).saturating_sub(1).min(last);
        let from = *beats.get(first)?;
        let to = *beats.get(first + 1)?;
        let number = first as f64 + (place - from) / (to - from);
        let whole = number.round();
        let near = (number - whole).abs() * (to - from) < SAME;
        Some(if near { whole } else { number })
    }

    /// The number of the point nearest to `place` where a loop of `size` beats can begin (rule 75). For 1/2, 1/4, 1/8,
    /// 1/16 and 1/32, each beat is cut into parts of that size. For any other size, only whole beats count.
    /// Exactly between two points, to a thousandth of a frame, it is the earlier one.
    pub fn nearest_number(&self, place: f64, size: f64, end: Option<u64>) -> Option<f64> {
        let [before, after, gone, left] = self.around(place, size, end)?;
        Some(if gone - left <= SAME { before } else { after })
    }

    /// The number of the point that a beat jump of `size` beats counts from (rule 78): the one before `place` when less than
    /// a quarter of the way to the next one has gone, and else the next one. The points are those of
    /// [`Beats::nearest_number`].
    pub fn jump_number(&self, place: f64, size: f64, end: Option<u64>) -> Option<f64> {
        let [before, after, gone, left] = self.around(place, size, end)?;
        Some(if gone < (gone + left) / 4.0 { before } else { after })
    }

    /// The numbers of the two points around `place`, and how far it is from each, in frames.
    fn around(&self, place: f64, size: f64, end: Option<u64>) -> Option<[f64; 4]> {
        let step = if [0.5, 0.25, 0.125, 0.0625, 0.03125].contains(&size) { size } else { 1.0 };
        let number = self.number(place, end)?;
        let before = (number / step).floor() * step;
        let after = before + step;
        Some([before, after, place - self.place(before, end)?, self.place(after, end)? - place])
    }

    /// The beats that aren't after the end of the track, when there are at least two.
    pub(crate) fn until(&self, end: Option<u64>) -> Option<&[f64]> {
        let inside = self.0.partition_point(|b| end.is_none_or(|end| *b - end as f64 <= SAME));
        self.0.get(..inside).filter(|beats| beats.len() >= 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_have_numbers_also_between_and_outside() {
        let beats = Beats::new([100.0, 200.0, 310.0, 410.5]);
        for (number, place) in [(0.0, 100.0), (1.0, 200.0), (1.5, 255.0), (3.0, 410.5), (4.0, 511.0), (-1.5, -50.0)] {
            assert!((beats.place(number, None).unwrap() - place).abs() < 1e-9, "{number}");
            assert!((beats.number(place, None).unwrap() - number).abs() < 1e-12, "{place}");
        }
        // Without the last beat, the gap before it goes on. A beat on the very end counts.
        assert_eq!(beats.place(3.0, Some(410)), Some(420.0));
        assert_eq!(beats.place(2.0, Some(310)), Some(310.0));
        assert_eq!(beats.place(1.0, Some(199)), None);
        assert_eq!(beats.place(f64::NAN, None), None);
        assert_eq!(beats.number(f64::NAN, None), None);
        assert_eq!(Beats::new([5.0]).number(5.0, None), None);
    }

    #[test]
    fn a_place_next_to_a_beat_is_on_it() {
        let beats = Beats::steady(128.0, 0.2, 44_100, 1_000_000);
        for (number, place) in beats.places().iter().enumerate() {
            for off in [-0.0009, 0.0, 0.0009] {
                assert_eq!(beats.number(place + off, None), Some(number as f64));
            }
        }
    }

    #[test]
    fn the_nearest_point_depends_on_the_size() {
        let beats = Beats::new([0.0, 100.0, 200.0]);
        for (place, size, number) in [
            (50.0, 4.0, 0.0),
            (50.01, 4.0, 1.0),
            (50.0, 0.75, 0.0),
            (30.0, 0.5, 0.5),
            (25.0, 0.5, 0.0),
            (30.0, 0.25, 0.25),
            (260.0, 1.0, 3.0),
            (-60.0, 1.0, -1.0),
            (250.0, 2.0, 2.0),
        ] {
            assert_eq!(beats.nearest_number(place, size, None), Some(number), "{place} for {size}");
        }
    }

    #[test]
    fn a_jump_counts_from_the_next_point_except_just_after_one() {
        let beats = Beats::new([0.0, 100.0, 200.0]);
        for (place, size, number) in [
            (0.0, 4.0, 0.0),
            (24.9, 4.0, 0.0),
            (25.0, 4.0, 1.0),
            (99.0, 1.0, 1.0),
            (100.0, 1.0, 1.0),
            (12.4, 0.5, 0.0),
            (12.5, 0.5, 0.5),
            (-10.0, 1.0, 0.0),
            (-80.0, 1.0, -1.0),
        ] {
            assert_eq!(beats.jump_number(place, size, None), Some(number), "{place} for {size}");
        }
    }
}
