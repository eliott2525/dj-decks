//! The last stage before the card. It doesn't trust anything in front of it.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing))]

use crate::FOUR;
use std::fmt;

/// The loudest number that ever goes to the card: 20 dB below full.
pub const LIMIT: f32 = 0.1;

/// Why the outputs were closed for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    TooLoud,
    NotANumber,
    /// Something wanted to play on an output that has to be silent now. Counted from 1.
    Closed(usize),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::TooLoud => f.write_str("a number above -20 dB"),
            Refused::NotANumber => f.write_str("something that isn't a number"),
            Refused::Closed(n) => write!(f, "a sound on output {n}, which has to be silent now"),
        }
    }
}

/// Numbers that went through a [`Guard`]. Nobody else can make them, and a card takes nothing else.
#[derive(Debug, Clone, Copy)]
pub struct Quiet<'a>(&'a [f32]);

impl<'a> Quiet<'a> {
    pub fn numbers(&self) -> &'a [f32] {
        self.0
    }
}

/// Lets a block through, or makes it silent. After the first number that isn't allowed, everything stays silent until the
/// program ends: there is no way to open it again.
#[derive(Debug, Default)]
pub struct Guard {
    open: [bool; FOUR],
    refused: Option<Refused>,
}

impl Guard {
    /// All outputs are closed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Which outputs may sound from now on.
    pub fn open(&mut self, outputs: [bool; FOUR]) {
        self.open = outputs;
    }

    pub fn refused(&self) -> Option<Refused> {
        self.refused
    }

    /// `outs` numbers for each frame.
    pub fn pass<'a>(&mut self, block: &'a mut [f32], outs: usize) -> Quiet<'a> {
        for frame in block.chunks(outs.max(1)) {
            for (i, x) in frame.iter().enumerate() {
                let wrong = if !x.is_finite() {
                    Some(Refused::NotANumber)
                } else if x.abs() > LIMIT {
                    Some(Refused::TooLoud)
                } else if *x != 0.0 && !self.open.get(i).copied().unwrap_or(false) {
                    Some(Refused::Closed(i + 1))
                } else {
                    None
                };
                self.refused = self.refused.or(wrong);
            }
        }
        if self.refused.is_some() {
            block.fill(0.0);
        }
        Quiet(block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_allowed_goes_through_unchanged() {
        let mut guard = Guard::new();
        guard.open([true, false, true, false]);
        let block = [LIMIT, 0.0, -LIMIT, 0.0, 1e-9, -0.0, 0.05, 0.0];
        assert_eq!(guard.pass(&mut block.clone(), 4).numbers(), block);
        assert_eq!(guard.refused(), None);
    }

    #[test]
    fn one_wrong_number_closes_everything_for_good() {
        let above = f32::from_bits(LIMIT.to_bits() + 1);
        let wrongs = [
            (above, Refused::TooLoud),
            (-above, Refused::TooLoud),
            (1.0, Refused::TooLoud),
            (f32::MAX, Refused::TooLoud),
            (f32::INFINITY, Refused::NotANumber),
            (f32::NAN, Refused::NotANumber),
        ];
        for (wrong, name) in wrongs {
            for place in 0..16 {
                let mut guard = Guard::new();
                guard.open([true; 4]);
                let mut block = [0.05; 16];
                block[place] = wrong;
                assert_eq!(guard.pass(&mut block, 4).numbers(), [0.0; 16]);
                assert_eq!(guard.refused(), Some(name));
                guard.open([true; 4]);
                assert_eq!(guard.pass(&mut [0.05; 16], 4).numbers(), [0.0; 16], "it opened again");
            }
        }
    }

    #[test]
    fn a_closed_output_and_one_that_we_do_not_know_stay_silent() {
        for (outs, place, number) in [(4, 1, 2), (8, 4, 5), (8, 15, 8)] {
            let mut guard = Guard::new();
            guard.open([true, false, true, true]);
            let mut block = [0.0; 16];
            block[place] = 1e-6;
            assert_eq!(guard.pass(&mut block, outs).numbers(), [0.0; 16]);
            assert_eq!(guard.refused(), Some(Refused::Closed(number)));
        }
    }

    #[test]
    fn whatever_comes_nothing_above_the_limit_leaves() {
        let mut bits = 1_u32;
        for _ in 0..20_000 {
            let mut guard = Guard::new();
            guard.open([true; 4]);
            let mut block = [0.0_f32; 32];
            for x in &mut block {
                // Every pattern of bits: enormous, tiny, infinite and broken numbers.
                bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *x = f32::from_bits(bits ^ (bits >> 13));
            }
            assert!(guard.pass(&mut block, 4).numbers().iter().all(|x| x.abs() <= LIMIT));
        }
    }
}
