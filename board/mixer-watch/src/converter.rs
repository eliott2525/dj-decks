use crate::pins::{CONVERTERS, WAYS};

/// What this way of each converter must say: the middle, from two equal resistors. If it doesn't, the converter has no
/// supply or measures wrong.
pub const MIDDLE_WAY: usize = 7;
pub const MIDDLE: u16 = 2048;
/// Resistors of 1% and the converter itself make at most 25 codes. This is much more, and much less than a fault.
pub const OFF: u16 = 100;
/// This way feels the ground of the controls, with a wire of its own: at slider A, at slider B and at the headphones volume.
/// When their ground wire breaks, everything on it reads the top, and the sliders would open. This way then reads the top
/// too. It also finds a converter that always answers for the same way.
pub const GROUND_WAY: usize = 6;
/// After this many bad rounds in a row, the board says that it can't read its knobs: 2 ms.
pub const LOST: u8 = 5;
/// After this many good ones, it says that it can again: 20 ms.
pub const BACK: u8 = 50;

/// All ways of all converters, once. `None`: no converter answered.
pub type Round = [[Option<u16>; WAYS]; CONVERTERS];

/// Which converters can be believed. The places of a bad round never count, not even the first one.
#[derive(Debug, Clone, Default)]
pub struct Converters {
    bad: [u8; CONVERTERS],
    good: [u8; CONVERTERS],
}

impl Converters {
    /// Which of the three were right in this round.
    pub fn look(&mut self, round: &Round) -> [bool; CONVERTERS] {
        core::array::from_fn(|i| {
            let right = is_right(&round[i]);
            if right {
                self.bad[i] = 0;
                self.good[i] = (self.good[i] + 1).min(BACK);
            } else {
                self.bad[i] = (self.bad[i] + 1).min(LOST);
                if self.bad[i] == LOST {
                    self.good[i] = 0;
                }
            }
            right
        })
    }

    /// All three can be believed.
    pub fn are_there(&self) -> bool {
        self.good.iter().all(|good| *good == BACK)
    }
}

fn is_right(ways: &[Option<u16>; WAYS]) -> bool {
    ways.iter().all(Option::is_some)
        && ways[MIDDLE_WAY].is_some_and(|code| code.abs_diff(MIDDLE) <= OFF)
        && ways[GROUND_WAY].is_some_and(|code| code <= OFF)
}
