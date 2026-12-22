//! How far a beat jump goes, alone and with a loop (rules 78 to 80 of `engine/SPEC.md`).
#![cfg_attr(not(test), expect(dead_code, reason = "the engine begins to use it when steps 3 and 4 are joined"))]

use crate::laps::whole;
use crate::sizes::{Grid, SizedLoop};
use crate::{BEATS_MAX, BEATS_MIN};

/// Two lengths this close are the same, and a place this close to an end of the track is on it. Calculating with fractions
/// is never exact.
const HAIR: f64 = 1e-6;

/// What a beat jump does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BeatJump {
    /// How far the place moves, in track frames.
    pub distance: i64,
    /// The loop on its new place, if one is on.
    pub looping: Option<MovedLoop>,
}

/// A loop after a beat jump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum MovedLoop {
    /// It is as long as before, and the laps go on.
    Same(SizedLoop),
    /// The beats aren't steady and it has another length, so the laps count from 0 again, as in rule 76.
    Resized(SizedLoop),
}

/// What a jump by `count` beats does to a deck that is at `place`, with the loop `on`. `None` when it does nothing.
pub(crate) fn beat_jump(grid: &Grid<'_>, place: f64, count: f64, on: Option<&SizedLoop>) -> Option<BeatJump> {
    if !(BEATS_MIN..=BEATS_MAX).contains(&count.abs()) {
        return None;
    }
    let jump = match on {
        Some(on) => with_loop(grid, count, on)?,
        None => BeatJump { distance: distance_from(grid, place, count)?, looping: None },
    };
    let to = place + jump.distance as f64;
    (to >= -HAIR && to < grid.end_place() - HAIR).then_some(jump)
}

/// How far something at `place` goes that jumps by `count` beats without a loop: the distance between two beats, so it
/// stays as far from the beat as it was (rule 78).
pub(crate) fn distance_from(grid: &Grid<'_>, place: f64, count: f64) -> Option<i64> {
    let from = grid.beats.jump_number(place, count.abs(), grid.end)?;
    let beat = |number: f64| grid.beats.place(number, grid.end).map(whole);
    Some(beat(from + count)? - beat(from)?)
}

/// Rule 79: the start moves by the beats, and the place as far as the start.
fn with_loop(grid: &Grid<'_>, count: f64, on: &SizedLoop) -> Option<BeatJump> {
    let mut new = on.moved(grid, count)?;
    let looping = if (new.lp.length - on.lp.length).abs() < HAIR {
        // Bit for bit the old length, so that jumps there and back change nothing.
        new.lp.length = on.lp.length;
        MovedLoop::Same(new)
    } else {
        MovedLoop::Resized(new)
    };
    Some(BeatJump { distance: new.lp.start as i64 - on.lp.start as i64, looping: Some(looping) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Beats;

    const RATE: u32 = 44_100;

    fn grid(beats: &Beats) -> Grid<'_> {
        Grid { beats, end: Some(10_000_000), file_rate: RATE }
    }

    #[test]
    fn it_never_goes_to_the_grid() {
        let beats = Beats::steady(120.0, 0.0, RATE, 10_000_000);
        // 300 frames early, on the beat, and 300 frames late: always 4 beats.
        for place in [220_200.0, 220_500.0, 220_800.0, 220_200.4] {
            for count in [4.0, -4.0, 0.5] {
                let jump = beat_jump(&grid(&beats), place, count, None).unwrap();
                assert_eq!(jump, BeatJump { distance: (count * 22_050.0) as i64, looping: None });
            }
        }
    }

    #[test]
    fn on_live_drums_the_next_kick_comes_when_it_would_have_come() {
        let places = [0.0, 20_000.0, 43_000.0, 62_000.0, 84_000.0, 103_000.0];
        let beats = Beats::new(places);
        // Halfway between beat 1 and beat 2, it counts from beat 2. Just after beat 1, it counts from that one.
        for (place, from) in [(31_000.0, 2), (20_100.0, 1), (19_000.0, 1)] {
            let jump = beat_jump(&grid(&beats), place, 2.0, None).unwrap();
            assert_eq!(jump.distance as f64, places[from + 2] - places[from], "{place}");
        }
    }

    #[test]
    fn there_and_back_ends_where_it_began() {
        // Gaps with a fraction: each jump is a whole number of frames, and the way back is the same one.
        let beats = Beats::steady(127.3, 0.123, RATE, 10_000_000);
        for i in 0..500 {
            let place = 1_000_000.0 + f64::from(i) * 4321.0;
            for count in [0.031_25, 0.25, 1.0, 3.0, 16.0] {
                let there = beat_jump(&grid(&beats), place, count, None).unwrap().distance;
                let back = beat_jump(&grid(&beats), place + there as f64, -count, None).unwrap().distance;
                assert!((there + back).abs() <= 1, "{place} by {count}: {there} and {back}");
            }
        }
    }

    #[test]
    fn it_does_nothing_outside_the_track() {
        let beats = Beats::steady(120.0, 0.0, RATE, 100_000);
        let grid = Grid { beats: &beats, end: Some(100_000), file_rate: RATE };
        assert_eq!(beat_jump(&grid, 22_049.0, -1.0, None), None);
        assert_eq!(beat_jump(&grid, 22_050.0, -1.0, None).unwrap().distance, -22_050);
        assert_eq!(beat_jump(&grid, 77_949.0, 1.0, None).unwrap().distance, 22_050);
        assert_eq!(beat_jump(&grid, 77_950.0, 1.0, None), None);
        // From the end of the track, back into it.
        assert_eq!(beat_jump(&grid, 100_000.0, -1.0, None).unwrap().distance, -22_050);
        for count in [0.0, 65.0, 0.01, f64::NAN, f64::INFINITY] {
            assert_eq!(beat_jump(&grid, 50_000.0, count, None), None);
        }
        let none = Grid { beats: &Beats::default(), ..grid };
        assert_eq!(beat_jump(&none, 50_000.0, 1.0, None), None);
    }

    #[test]
    fn a_loop_goes_along() {
        let beats = Beats::steady(128.0, 0.0, RATE, 10_000_000);
        let on = SizedLoop::of_beats(&grid(&beats), 0, 0.0, 4.0).unwrap();
        // One beat is 20,671.875 frames.
        let jump = beat_jump(&grid(&beats), 5000.0, 1.0, Some(&on)).unwrap();
        let Some(MovedLoop::Same(new)) = jump.looping else { panic!("{jump:?}") };
        assert_eq!((jump.distance, new.lp.start, new.exact), (20_672, 20_672, 20_671.875));
        assert_eq!((new.lp.length, new.beats), (on.lp.length, Some(4.0)));
        let back = beat_jump(&grid(&beats), 25_672.0, -1.0, Some(&new)).unwrap();
        assert_eq!(back, BeatJump { distance: -20_672, looping: Some(MovedLoop::Same(on)) });
    }

    #[test]
    fn a_loop_on_live_drums_gets_another_length() {
        let beats = Beats::new([0.0, 20_000.0, 43_000.0, 62_000.0]);
        let on = SizedLoop::of_beats(&grid(&beats), 0, 0.0, 1.0).unwrap();
        let jump = beat_jump(&grid(&beats), 7000.0, 1.0, Some(&on)).unwrap();
        let Some(MovedLoop::Resized(new)) = jump.looping else { panic!("{jump:?}") };
        assert_eq!((jump.distance, new.lp.start, new.lp.length), (20_000, 20_000, 23_000.0));
    }

    #[test]
    fn a_loop_that_doesnt_fit_stays() {
        let beats = Beats::steady(120.0, 0.0, RATE, 100_000);
        let grid = Grid { beats: &beats, end: Some(100_000), file_rate: RATE };
        let on = SizedLoop::of_beats(&grid, 0, 0.0, 4.0).unwrap();
        assert_eq!(beat_jump(&grid, 5000.0, 1.0, Some(&on)), None);
        assert_eq!(beat_jump(&grid, 5000.0, -1.0, Some(&on)), None);
    }
}
