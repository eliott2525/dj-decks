//! How long a loop is, in beats or in frames, and whether that is allowed (rules 74 to 76 of `engine/SPEC.md`).
#![cfg_attr(not(test), expect(dead_code, reason = "the engine begins to use it when steps 3 and 4 are joined"))]

use crate::loops::min_loop_frames;
use crate::{BEATS_MAX, BEATS_MIN, Beats, Loop, MAX_FRAMES};

/// Places closer than this, in track frames, are the same place. The same limit as in `beats.rs`.
pub(crate) const SAME: f64 = 1e-3;

/// How often a size can be halved until it is smaller than allowed: from 64 to 1/32 is 11 times.
const HALVINGS: usize = 12;

/// What a track knows about its beats and its length.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Grid<'a> {
    pub beats: &'a Beats,
    /// The length of the track, once it is known.
    pub end: Option<u64>,
    pub file_rate: u32,
}

impl Grid<'_> {
    /// Where the track ends, as far as we know. No track is longer than [`MAX_FRAMES`].
    pub fn end_place(&self) -> f64 {
        self.end.unwrap_or(MAX_FRAMES) as f64
    }

    /// How long a loop of `count` beats is that begins at `exact` (rule 74). `None` with fewer than two beats.
    fn length(&self, exact: f64, count: f64) -> Option<f64> {
        Some(self.beats.place(self.beats.number(exact, self.end)? + count, self.end)? - exact)
    }

    /// Whether a loop ends in the track.
    fn fits(&self, exact: f64, length: f64) -> bool {
        exact + length <= self.end_place() + SAME
    }

    /// The limits of rule 76: 10 ms, and 1/32 of a beat. A loop of beats has its number to compare. Any other loop is
    /// compared with the beat that its start lies in, and without beats with the 10 ms alone.
    fn is_long_enough(&self, exact: f64, length: f64, count: Option<f64>) -> bool {
        let of_a_beat = match count {
            Some(count) => count >= BEATS_MIN,
            None => self.beat_at(exact).is_none_or(|beat| length >= beat * BEATS_MIN - SAME),
        };
        of_a_beat && length >= min_loop_frames(self.file_rate) - SAME
    }

    /// How long the beat is that `place` lies in.
    fn beat_at(&self, place: f64) -> Option<f64> {
        let number = self.beats.number(place, self.end)?.floor();
        Some(self.beats.place(number + 1.0, self.end)? - self.beats.place(number, self.end)?)
    }

    /// The biggest of `count`, `count / 2`, `count / 4` and so on that fits in the track from `exact` on, and its length
    /// (rule 75). `None` when none fits, or when `count` isn't a size.
    fn fitting(&self, exact: f64, count: f64) -> Option<(f64, f64)> {
        if !(BEATS_MIN..=BEATS_MAX).contains(&count) {
            return None;
        }
        let mut count = count;
        for _ in 0..HALVINGS {
            let length = self.length(exact, count)?;
            if self.fits(exact, length) {
                return self.is_long_enough(exact, length, Some(count)).then_some((count, length));
            }
            count /= 2.0;
        }
        None
    }
}

/// A loop with what rule 74 keeps of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SizedLoop {
    pub lp: Loop,
    /// The start with its fraction. The laps begin on the whole frame `lp.start`.
    pub exact: f64,
    /// The number of beats, when it is a loop of beats.
    pub beats: Option<f64>,
}

impl SizedLoop {
    /// A new loop of `count` beats, or of the biggest half of it that fits (rule 75).
    pub fn of_beats(grid: &Grid<'_>, start: u64, exact: f64, count: f64) -> Option<SizedLoop> {
        let (count, length) = grid.fitting(exact, count)?;
        Some(SizedLoop { lp: Loop { start, length }, exact, beats: Some(count) })
    }

    /// An automatic loop is pressed while this one is on: it gets that size (rule 75). `None` when the press does nothing.
    pub fn with_beats(&self, grid: &Grid<'_>, count: f64) -> Option<SizedLoop> {
        if self.beats == Some(count) {
            return None;
        }
        // Made to fit, it can turn out to be the size that it has.
        SizedLoop::of_beats(grid, self.lp.start, self.exact, count).filter(|new| new.beats != self.beats)
    }

    /// Halve (rule 76). `None` when the press does nothing.
    pub fn halved(&self, grid: &Grid<'_>) -> Option<SizedLoop> {
        self.scaled(grid, 0.5)
    }

    /// Double (rule 76). `None` when the press does nothing.
    pub fn doubled(&self, grid: &Grid<'_>) -> Option<SizedLoop> {
        self.scaled(grid, 2.0).filter(|new| grid.fits(new.exact, new.lp.length))
    }

    fn scaled(&self, grid: &Grid<'_>, by: f64) -> Option<SizedLoop> {
        let beats = self.beats.map(|count| count * by);
        let length = match beats {
            Some(count) => grid.length(self.exact, count)?,
            None => self.lp.length * by,
        };
        let new = SizedLoop { lp: Loop { length, ..self.lp }, beats, ..*self };
        grid.is_long_enough(self.exact, length, beats).then_some(new)
    }

    /// The same loop, moved by `count` beats (rule 79). A loop of beats keeps its number, and any other loop its length.
    /// `None` when it wouldn't be in the track.
    pub fn moved(&self, grid: &Grid<'_>, count: f64) -> Option<SizedLoop> {
        let exact = grid.beats.place(grid.beats.number(self.exact, grid.end)? + count, grid.end)?;
        let start = u64::try_from(crate::laps::whole(exact)).ok()?;
        let length = match self.beats {
            Some(size) => grid.length(exact, size)?,
            None => self.lp.length,
        };
        // Beats that go on without end can fall together where numbers get rough. A lap is a frame at least.
        let new = SizedLoop { lp: Loop { start, length }, exact, beats: self.beats };
        (length >= 1.0 && grid.fits(exact, length)).then_some(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    fn grid(beats: &Beats, end: u64) -> Grid<'_> {
        Grid { beats, end: Some(end), file_rate: RATE }
    }

    fn by_hand(start: u64, length: f64) -> SizedLoop {
        SizedLoop { lp: Loop { start, length }, exact: start as f64, beats: None }
    }

    #[test]
    fn a_loop_of_beats_stays_on_uneven_beats() {
        // Live drums: the gaps are 20,000, 22,000, 21,000 and 19,000.
        let beats = Beats::new([1000.4, 21_000.4, 43_000.4, 64_000.4, 83_000.4]);
        let grid = grid(&beats, 200_000);
        let four = SizedLoop::of_beats(&grid, 1000, 1000.4, 4.0).unwrap();
        assert!((four.lp.length - 82_000.0).abs() < 1e-9);
        let two = four.halved(&grid).unwrap();
        assert!((two.lp.length - 42_000.0).abs() < 1e-9 && two.beats == Some(2.0));
        assert_eq!(two.doubled(&grid).unwrap(), four);
        // The start never moves.
        assert_eq!((two.lp.start, two.exact), (1000, 1000.4));
    }

    #[test]
    fn a_loop_by_hand_has_only_a_length() {
        let beats = Beats::steady(120.0, 0.0, RATE, 10_000_000);
        let on = by_hand(5000, 30_001.0);
        assert_eq!(on.halved(&grid(&beats, 10_000_000)).unwrap(), by_hand(5000, 15_000.5));
        assert_eq!(on.doubled(&grid(&beats, 10_000_000)).unwrap(), by_hand(5000, 60_002.0));
        // It becomes a loop of beats when a size is given.
        let sized = on.with_beats(&grid(&beats, 10_000_000), 2.0).unwrap();
        assert_eq!((sized.beats, sized.exact), (Some(2.0), 5000.0));
        assert!((sized.lp.length - 44_100.0).abs() < 1e-9);
    }

    #[test]
    fn halving_stops_at_a_32nd_of_a_beat_or_10_ms() {
        // A beat is 22,050 frames, and 1/32 of it 689.0625.
        let slow = Beats::steady(120.0, 0.0, RATE, 1_000_000);
        let grid_slow = grid(&slow, 1_000_000);
        let mut on = SizedLoop::of_beats(&grid_slow, 0, 0.0, 1.0).unwrap();
        for size in [0.5, 0.25, 0.125, 0.0625, 0.03125] {
            on = on.halved(&grid_slow).unwrap();
            assert_eq!(on.beats, Some(size));
        }
        assert_eq!(on.halved(&grid_slow), None);
        assert_eq!(by_hand(0, 1378.0).halved(&grid_slow), None);
        assert_eq!(by_hand(0, 1380.0).halved(&grid_slow).unwrap().lp.length, 690.0);

        // A beat is 13,230 frames. 1/32 of it is 413, and 10 ms are 441.
        let fast = Beats::steady(200.0, 0.0, RATE, 1_000_000);
        let on = SizedLoop::of_beats(&grid(&fast, 1_000_000), 0, 0.0, 0.0625).unwrap();
        assert_eq!(on.halved(&grid(&fast, 1_000_000)), None);
        assert_eq!(SizedLoop::of_beats(&grid(&fast, 1_000_000), 0, 0.0, 0.03125), None);

        // Without beats, only the 10 ms count.
        let none = Beats::default();
        assert_eq!(by_hand(0, 882.0).halved(&grid(&none, 1_000_000)).unwrap().lp.length, 441.0);
        assert_eq!(by_hand(0, 880.0).halved(&grid(&none, 1_000_000)), None);
    }

    #[test]
    fn a_size_is_made_to_fit_and_double_is_not() {
        let beats = Beats::steady(120.0, 0.0, RATE, 100_000);
        let grid = grid(&beats, 100_000);
        // From beat 1 on, 77,950 frames are left: 3.5 beats.
        let on = SizedLoop::of_beats(&grid, 22_050, 22_050.0, 32.0).unwrap();
        assert_eq!(on.beats, Some(2.0));
        assert_eq!(on.doubled(&grid), None);
        assert_eq!(by_hand(22_050, 38_975.0).doubled(&grid).unwrap().lp.end(), 100_000.0);
        assert_eq!(by_hand(22_050, 38_976.0).doubled(&grid), None);
        // Nothing fits in the last frames.
        assert_eq!(SizedLoop::of_beats(&grid, 99_900, 99_900.0, 4.0), None);
    }

    #[test]
    fn the_same_number_does_nothing() {
        let beats = Beats::steady(120.0, 0.0, RATE, 100_000);
        let grid = grid(&beats, 100_000);
        let on = SizedLoop::of_beats(&grid, 0, 0.0, 4.0).unwrap();
        assert_eq!(on.with_beats(&grid, 4.0), None);
        // 8 beats don't fit, and what fits is what is on.
        assert_eq!(on.with_beats(&grid, 8.0), None);
        assert_eq!(on.with_beats(&grid, 2.0).unwrap().beats, Some(2.0));
    }

    #[test]
    fn a_size_that_isnt_one_does_nothing() {
        let beats = Beats::steady(120.0, 0.0, RATE, 100_000);
        for count in [0.0, -1.0, 0.03, 64.1, f64::NAN, f64::INFINITY] {
            assert_eq!(SizedLoop::of_beats(&grid(&beats, 100_000), 0, 0.0, count), None, "{count}");
        }
        assert_eq!(SizedLoop::of_beats(&grid(&Beats::new([5.0]), 100_000), 0, 0.0, 1.0), None);
    }

    #[test]
    fn a_moved_loop_keeps_its_number_or_its_length() {
        let beats = Beats::new([1000.0, 21_000.0, 43_000.0, 64_000.0]);
        let grid = grid(&beats, 64_000);
        let on = SizedLoop::of_beats(&grid, 1000, 1000.0, 1.0).unwrap();
        let next = on.moved(&grid, 1.0).unwrap();
        assert_eq!((next.lp, next.beats), (Loop { start: 21_000, length: 22_000.0 }, Some(1.0)));
        assert_eq!(by_hand(1000, 20_000.0).moved(&grid, 1.0).unwrap().lp.length, 20_000.0);
        assert_eq!(on.moved(&grid, 3.0), None, "past the end");
        assert_eq!(on.moved(&grid, -1.0), None, "before the start");
    }
}
