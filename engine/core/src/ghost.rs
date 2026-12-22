//! Where the track runs in secret while slip is on: the ghost, and its place in a loop (rules 88 and 89 of
//! `engine/SPEC.md`).
#![cfg_attr(not(test), expect(dead_code, reason = "the engine begins to use it when steps 3 and 4 are joined"))]

use crate::Loop;
use crate::beat_jump::distance_from;
use crate::laps::Laps;
use crate::sizes::Grid;

/// The ghost, seen from its own straight place: the one of a deck that simply plays on. Whoever has the ghost knows that
/// place, with the tempo, the bend and the nudges in it, and gives it as `straight`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ghost {
    /// The ghost itself. It goes round a loop that was on before the first action, and no other.
    own: Laps,
    /// The place in the loop, while a loop is on that was turned on in slip.
    inside: Option<Laps>,
}

impl Ghost {
    /// The first action: the ghost begins where the deck is (rule 88).
    pub fn begin(deck: Laps) -> Ghost {
        Ghost { own: deck, inside: None }
    }

    /// A loop is turned on in slip. The place in it begins at the ghost, or whole laps before that (rule 89).
    pub fn loop_on(&mut self, straight: f64, lp: &Loop) {
        let mut inside = self.own;
        inside.turn(straight, lp);
        self.inside = Some(inside);
    }

    /// The loop `lp` is off. One that was turned on in slip leaves the ghost alone. From one that was on before, the ghost
    /// plays on, like a deck that is there.
    pub fn loop_off(&mut self, lp: &Loop) {
        if self.inside.take().is_none() {
            self.own.count_again(lp.length);
        }
    }

    /// The loop gets another size (rule 89). `deck` is where the deck is by now, if it plays in the loop itself: then the
    /// place in the loop is there too.
    pub fn resize(&mut self, straight: f64, old: &Loop, new: &Loop, deck: Option<Laps>) {
        match (&mut self.inside, deck) {
            (Some(inside), Some(deck)) => *inside = deck,
            (Some(inside), None) => {
                inside.resize(straight, old.length, new);
            }
            (None, _) => {
                self.own.resize(straight, old.length, new);
            }
        }
    }

    /// The deck plays in the loop itself, so the place in the loop is where the deck is (rule 89).
    pub fn is_with(&mut self, deck: Laps) {
        if let Some(inside) = &mut self.inside {
            *inside = deck;
        }
    }

    /// A beat jump by `count` beats (rule 89). With the loop `on`, its start has moved by `distance` frames. The ghost goes
    /// the same way in a loop from before, and else by its own beats. It never goes before frame 0.
    pub fn jump(&mut self, grid: &Grid<'_>, straight: f64, count: f64, on: Option<&Loop>, distance: i64) {
        let place = self.own_place(straight, on);
        let way = match (&mut self.inside, on) {
            (None, Some(_)) => distance,
            (inside, _) => {
                if let Some(inside) = inside {
                    inside.jump(distance);
                }
                distance_from(grid, place, count).unwrap_or(0)
            }
        };
        // Whole frames, so that a deck at normal speed plays the exact numbers of the file again.
        self.own.jump(way.max((-place).ceil().min(0.0) as i64));
    }

    /// Goes to the lap that has begun by now, in the loop that it goes round. The loop is `on`.
    pub fn turn(&mut self, straight: f64, on: Option<&Loop>) {
        if let Some(lp) = on {
            self.inside.as_mut().unwrap_or(&mut self.own).turn(straight, lp);
        }
    }

    /// Where the deck goes back to: the place in the loop when there is one, and else the ghost (rule 90).
    pub fn back(&self) -> Laps {
        self.inside.unwrap_or(self.own)
    }

    /// Whether a loop is on that was turned on in slip.
    pub fn has_loop(&self) -> bool {
        self.inside.is_some()
    }

    /// Whether the last action is over, and with it the ghost (rule 88). `action` is a hand that is on, or a pause.
    pub fn is_over(&self, action: bool) -> bool {
        !action && self.inside.is_none()
    }

    /// The place for `Status::ghost`, where Exit goes. It is cut to the track. The loop is `on`.
    pub fn place(&self, straight: f64, on: Option<&Loop>, grid: &Grid<'_>) -> f64 {
        self.own_place(straight, on).clamp(0.0, grid.end_place())
    }

    /// Where the ghost is. It can be past the end of the track (rule 92).
    fn own_place(&self, straight: f64, on: Option<&Loop>) -> f64 {
        // Outside its own loop it is in lap 0, which has no length.
        let length = if self.inside.is_none() { on.map_or(0.0, |lp| lp.length) } else { 0.0 };
        straight - self.own.behind(length) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Beats;

    const RATE: u32 = 44_100;

    /// A beat is 22,050 frames.
    fn beats() -> Beats {
        Beats::steady(120.0, 0.0, RATE, 10_000_000)
    }

    fn grid(beats: &Beats) -> Grid<'_> {
        Grid { beats, end: Some(10_000_000), file_rate: RATE }
    }

    fn looping(start: u64, length: f64) -> Loop {
        Loop { start, length }
    }

    /// Where the way back leads, in the loop `lp`.
    fn back(ghost: &Ghost, straight: f64, lp: &Loop) -> f64 {
        straight - ghost.back().behind(lp.length) as f64
    }

    #[test]
    fn the_ghost_runs_on_while_its_second_place_goes_round() {
        let beats = beats();
        let grid = grid(&beats);
        let lp = looping(100_000, 22_050.0);
        let mut ghost = Ghost::begin(Laps { base: 5000, ..Laps::default() });
        ghost.loop_on(107_000.0, &lp);
        for i in 0..500 {
            let straight = 107_000.0 + f64::from(i) * 997.0;
            ghost.turn(straight, Some(&lp));
            assert_eq!(ghost.place(straight, Some(&lp), &grid), straight - 5000.0);
            assert_eq!(back(&ghost, straight, &lp), 100_000.0 + (straight - 105_000.0).rem_euclid(22_050.0));
        }
        // Exit goes to the ghost.
        ghost.loop_off(&lp);
        assert!(ghost.is_over(false) && !ghost.is_over(true));
        assert_eq!(ghost.back(), Laps { base: 5000, ..Laps::default() });
    }

    /// A late automatic loop: the ghost is past the end already.
    #[test]
    fn a_late_loop_takes_the_second_place_back_by_whole_laps() {
        let lp = looping(100_000, 1000.0);
        let mut ghost = Ghost::begin(Laps::default());
        ghost.loop_on(103_200.0, &lp);
        assert_eq!(back(&ghost, 103_200.0, &lp), 100_200.0);
        assert!(ghost.has_loop() && !ghost.is_over(false));
    }

    #[test]
    fn a_loop_from_before_is_part_of_the_ghost() {
        let beats = beats();
        let grid = grid(&beats);
        let (lp, half) = (looping(0, 44_100.0), looping(0, 22_050.0));
        let place = |ghost: &Ghost, straight: f64, on: Option<&Loop>| ghost.place(straight, on, &grid);
        let mut ghost = Ghost::begin(Laps { base: 0, lap: 1, rest: 0.0 });
        ghost.turn(100_000.0, Some(&lp));
        assert_eq!(place(&ghost, 100_000.0, Some(&lp)), 11_800.0);
        // In the second half, Halve takes it back by half the loop.
        ghost.resize(120_000.0, &lp, &half, None);
        assert_eq!(place(&ghost, 120_000.0, Some(&half)), 9750.0);
        // From Exit on it runs out of the loop.
        ghost.loop_off(&half);
        assert_eq!(place(&ghost, 150_000.0, None), 39_750.0);
        assert!(!ghost.has_loop() && ghost.is_over(false));
        // A new loop is one of slip then.
        ghost.loop_on(150_000.0, &half);
        assert_eq!(place(&ghost, 150_000.0, Some(&half)), 39_750.0);
        assert_eq!(back(&ghost, 150_000.0, &half), 17_700.0);
    }

    /// After Double, a hand comes back to the part of the loop that was playing.
    #[test]
    fn a_new_size_counts_from_the_place_in_the_loop() {
        let (lp, double) = (looping(0, 1000.0), looping(0, 2000.0));
        let mut ghost = Ghost::begin(Laps::default());
        ghost.loop_on(500.0, &lp);
        ghost.turn(3700.0, Some(&lp));
        ghost.resize(3700.0, &lp, &double, None);
        assert_eq!(back(&ghost, 3700.0, &double), 700.0);
        ghost.turn(5000.0, Some(&double));
        assert_eq!(back(&ghost, 5000.0, &double), 0.0);
        // While the deck plays in the loop, it says where that is.
        let deck = Laps { base: 4900, ..Laps::default() };
        ghost.resize(5000.0, &double, &lp, Some(deck));
        assert_eq!(ghost.back(), deck);
        ghost.is_with(Laps::default());
        assert_eq!(ghost.back(), Laps::default());
    }

    #[test]
    fn a_jump_takes_both_along_each_by_its_own_beats() {
        // Live drums.
        let beats = Beats::new([0.0, 20_000.0, 43_000.0, 62_000.0, 84_000.0, 103_000.0]);
        let grid = grid(&beats);
        let lp = looping(0, 20_000.0);
        let mut ghost = Ghost::begin(Laps::default());
        ghost.loop_on(5000.0, &lp);
        ghost.turn(43_000.0, Some(&lp));
        assert_eq!(back(&ghost, 43_000.0, &lp), 3000.0);
        // The start goes from beat 0 to beat 1, and the ghost from beat 2 to beat 3.
        ghost.jump(&grid, 43_000.0, 1.0, Some(&lp), 20_000);
        assert_eq!(back(&ghost, 43_000.0, &lp), 23_000.0);
        assert_eq!(ghost.place(43_000.0, Some(&lp), &grid), 62_000.0);
    }

    #[test]
    fn in_a_loop_from_before_it_jumps_with_the_loop() {
        let beats = beats();
        let grid = grid(&beats);
        let lp = looping(44_100, 22_050.0);
        let mut ghost = Ghost::begin(Laps { base: 0, lap: 2, rest: 0.0 });
        let before = ghost.place(90_000.0, Some(&lp), &grid);
        ghost.jump(&grid, 90_000.0, 1.0, Some(&lp), 22_050);
        assert_eq!(ghost.place(90_000.0, Some(&lp), &grid), before + 22_050.0);
    }

    #[test]
    fn it_never_jumps_before_the_track_and_runs_past_its_end() {
        let beats = beats();
        let grid = Grid { end: Some(100_000), ..grid(&beats) };
        let mut ghost = Ghost::begin(Laps::default());
        ghost.jump(&grid, 10_000.0, -4.0, None, 0);
        assert_eq!(ghost.place(10_000.0, None, &grid), 0.0);
        assert_eq!(ghost.back().base, 10_000);
        // Past the end, the status stops there and the ghost goes on.
        let mut ghost = Ghost::begin(Laps::default());
        assert_eq!(ghost.place(120_000.0, None, &grid), 100_000.0);
        ghost.jump(&grid, 120_000.0, -2.0, None, 0);
        assert_eq!(ghost.place(120_000.0, None, &grid), 75_900.0);
    }

    /// Rule 77: the ghost keeps the rest of the deck, also in the loop.
    #[test]
    fn the_rest_is_carried_on() {
        let lp = looping(0, 1000.5);
        let mut ghost = Ghost::begin(Laps { rest: 0.25, ..Laps::default() });
        ghost.loop_on(0.0, &lp);
        ghost.turn(1001.0, Some(&lp));
        assert_eq!(ghost.back(), Laps { base: 0, lap: 1, rest: 0.25 });
        assert_eq!(back(&ghost, 1001.0, &lp), 0.0);
    }
}
