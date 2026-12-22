//! Where an automatic loop begins, and how long it is (rule 75 of `engine/SPEC.md`).
#![cfg_attr(not(test), expect(dead_code, reason = "the engine begins to use it when steps 3 and 4 are joined"))]

use crate::BEATS_MIN;
use crate::laps::whole;
use crate::sizes::{Grid, SAME, SizedLoop};

/// The sizes for which a beat is cut into parts, so that a loop can begin between two beats.
const PARTS: [f64; 5] = [0.5, 0.25, 0.125, 0.0625, BEATS_MIN];

/// The loop that a press for `count` beats turns on while no loop is on. `heard` is the place that was heard, as in rule
/// 27. `None` when the press does nothing.
pub(crate) fn automatic_loop(grid: &Grid<'_>, heard: f64, count: f64, quantize: bool) -> Option<SizedLoop> {
    let exact = if quantize { point_near(grid, heard, count).unwrap_or(heard) } else { heard };
    // A beat of the last half frame would be rounded to the end, where nothing is left.
    let start = u64::try_from(whole(exact)).ok()?.min((grid.end_place() as u64).checked_sub(1)?);
    SizedLoop::of_beats(grid, start, exact, count)
}

/// Where quantize puts the start. `None` when no beat is near enough for rule 18, or when the point is outside the track.
fn point_near(grid: &Grid<'_>, heard: f64, count: f64) -> Option<f64> {
    let beat = grid.beats.nearest(heard, grid.end)?;
    let point = if PARTS.contains(&count) {
        grid.beats.place(grid.beats.nearest_number(heard, count, grid.end)?, grid.end)?
    } else {
        beat
    };
    (point >= 0.0 && grid.end_place() - point >= SAME).then_some(point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Beats;

    /// A beat is 20,000 frames, and the first one is on 1000.25.
    fn beats() -> Beats {
        Beats::new((0..10).map(|i| 1000.25 + f64::from(i) * 20_000.0))
    }

    fn start(heard: f64, count: f64, quantize: bool) -> Option<(u64, f64, Option<f64>)> {
        let beats = beats();
        let grid = Grid { beats: &beats, end: Some(200_000), file_rate: 40_000 };
        automatic_loop(&grid, heard, count, quantize).map(|on| (on.lp.start, on.exact, on.beats))
    }

    #[test]
    fn it_begins_on_the_nearest_beat_and_keeps_its_fraction() {
        assert_eq!(start(29_000.0, 4.0, true), Some((21_000, 21_000.25, Some(4.0))));
        assert_eq!(start(32_000.0, 4.0, true), Some((41_000, 41_000.25, Some(4.0))));
        assert_eq!(start(32_000.0, 4.0, false), Some((32_000, 32_000.0, Some(4.0))));
        // 3/4 isn't one of the parts.
        assert_eq!(start(29_000.0, 0.75, true), Some((21_000, 21_000.25, Some(0.75))));
    }

    #[test]
    fn a_small_loop_can_begin_between_two_beats() {
        assert_eq!(start(29_000.0, 0.5, true), Some((31_000, 31_000.25, Some(0.5))));
        assert_eq!(start(27_000.0, 0.25, true), Some((26_000, 26_000.25, Some(0.25))));
        // Exactly between two points it is the earlier one.
        assert_eq!(start(26_000.25, 0.5, true), Some((21_000, 21_000.25, Some(0.5))));
    }

    #[test]
    fn far_from_every_beat_it_begins_at_the_place_itself() {
        let far = Beats::new([100_000.0, 120_000.0]);
        let grid = Grid { beats: &far, end: Some(200_000), file_rate: 40_000 };
        for count in [2.0, 0.25] {
            assert_eq!(automatic_loop(&grid, 5000.0, count, true).unwrap().lp.start, 5000);
        }
    }

    #[test]
    fn a_point_outside_the_track_doesnt_count() {
        // The nearest quarter is on the beat, and then one before the start.
        let beats = Beats::new([1000.25, 21_000.25]);
        let grid = Grid { beats: &beats, end: Some(22_000), file_rate: 40_000 };
        assert_eq!(point_near(&grid, 0.0, 0.25), Some(1000.25));
        assert_eq!(point_near(&Grid { beats: &Beats::new([4000.0, 24_000.0]), ..grid }, 0.0, 0.25), None);
        // At the end: the beat there doesn't count for rule 18, and the nearest eighth is on the end.
        let beats = Beats::new([0.0, 10_000.0, 20_000.0]);
        let grid = Grid { beats: &beats, end: Some(20_000), file_rate: 40_000 };
        assert_eq!(point_near(&grid, 14_900.0, 0.125), Some(15_000.0));
        assert_eq!(point_near(&Grid { end: Some(12_500), ..grid }, 12_300.0, 0.125), None);
    }

    #[test]
    fn it_gets_smaller_until_it_fits_and_is_never_cut() {
        assert_eq!(start(161_000.0, 32.0, true), Some((161_000, 161_000.25, Some(1.0))));
        assert_eq!(start(199_999.0, 32.0, false), None);
    }

    #[test]
    fn without_beats_it_does_nothing() {
        let one = Beats::new([5000.0]);
        let grid = Grid { beats: &one, end: None, file_rate: 40_000 };
        assert_eq!(automatic_loop(&grid, 5000.0, 4.0, true), None);
        assert_eq!(automatic_loop(&grid, 5000.0, 4.0, false), None);
    }
}
