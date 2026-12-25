//! The only sounds that this program makes: one note, and one short pattern to measure a delay with.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing))]

use crate::RATE;
use crate::guard::LIMIT;
use std::f64::consts::TAU;

/// Two pitches, in vibrations per second. Both are at least 20 away from every multiple of 50 and of 60, so the hum of the
/// mains is never taken for a note. Both fit into a window a whole number of times.
pub const PITCHES: [f64; 2] = [930.0, 1230.0];

/// How loud the note is: the limit, and a hair less, so that rounding never reaches it.
pub const LEVEL: f64 = LIMIT as f64 * 0.9999;

/// The longest note. It ends by itself.
pub const LONGEST: u64 = 25 * RATE as u64;

/// How long a sound takes to rise: 50 ms. And to fall: 30 ms. With the usual blocks, everything is then silent within 50 ms
/// after a stop, also what still waits in the card. And when something is wrong: 5 ms.
const RISE: f64 = 0.05 * RATE as f64;
const FADE: f64 = 0.03 * RATE as f64;
const QUICK: f64 = 0.005 * RATE as f64;

/// From closed to open and back, without a corner.
#[derive(Debug, Clone, Default)]
pub struct Gate {
    x: f64,
    step: f64,
}

impl Gate {
    pub fn open(&mut self) {
        self.step = 1.0 / RISE;
    }

    pub fn close(&mut self) {
        // A quick end stays quick.
        if self.step > -1.0 / QUICK {
            self.step = -1.0 / FADE;
        }
    }

    pub fn close_quickly(&mut self) {
        self.step = -1.0 / QUICK;
    }

    /// Silent at once. For a card that is gone: nobody hears the end.
    pub fn cut(&mut self) {
        (self.x, self.step) = (0.0, 0.0);
    }

    pub fn is_closed(&self) -> bool {
        self.x == 0.0 && self.step <= 0.0
    }

    pub fn is_open(&self) -> bool {
        self.x == 1.0
    }

    /// The factor for the next frame.
    pub fn play(&mut self) -> f64 {
        self.x = (self.x + self.step).clamp(0.0, 1.0);
        0.5 - 0.5 * (std::f64::consts::PI * self.x).cos()
    }
}

/// One note. It begins and ends without a click, and it ends by itself.
#[derive(Debug, Clone)]
pub struct Note {
    pub gate: Gate,
    at: u64,
    frames: u64,
}

impl Note {
    pub fn new(frames: u64) -> Self {
        let mut gate = Gate::default();
        gate.open();
        Self { gate, at: 0, frames: frames.min(LONGEST) }
    }

    pub fn play(&mut self) -> f32 {
        if self.at + FADE as u64 >= self.frames {
            self.gate.close();
        }
        let x = wave(PITCHES[0], self.at) * LEVEL * self.gate.play();
        self.at += 1;
        x as f32
    }

    pub fn is_over(&self) -> bool {
        self.gate.is_closed()
    }
}

/// A steady wave from -1 to 1.
pub fn wave(pitch: f64, frame: u64) -> f64 {
    (TAU * (pitch * frame as f64 / f64::from(RATE)).fract()).sin()
}

/// How loud the pattern is: 6 dB below the note.
pub const PATTERN_LEVEL: f32 = LIMIT / 2.0;

/// How many frames the pattern has: 21 ms.
pub const PATTERN: usize = 1023;

/// Numbers that jump between two values and look like noise (a maximum length sequence, x^10 + x^7 + 1). Moved by a single
/// frame, it has nothing in common with itself. So its place can be found to the frame, also below other sounds.
pub fn pattern() -> Vec<f32> {
    let mut state = 1_u32;
    let next = |_| {
        let bit = (state >> 9 ^ state >> 6) & 1;
        state = (state << 1 | bit) & 0x3ff;
        if bit == 1 { PATTERN_LEVEL } else { -PATTERN_LEVEL }
    };
    (0..PATTERN).map(next).collect()
}

/// Where the pattern is in a sound, with how sure that is: how much better this place fits than any other one. Below 0, the
/// wave came back upside down.
pub fn find_pattern(sound: &[f32]) -> Option<(usize, f64)> {
    let pattern = pattern();
    let fits: Vec<f64> =
        sound.windows(PATTERN).map(|w| w.iter().zip(&pattern).map(|(x, y)| f64::from(x * y)).sum()).collect();
    let (place, best) = fits.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    let second =
        fits.iter().enumerate().filter(|(i, _)| i.abs_diff(place) > 8).map(|(_, x)| x.abs()).fold(1e-12, f64::max);
    (*best != 0.0).then_some((place, best / second))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_ends_by_itself_below_the_limit_and_without_a_step() {
        for (frames, stop) in [(48_000, None), (48_000, Some(20_011)), (3_000, None), (u64::MAX, Some(700))] {
            let mut note = Note::new(frames);
            let mut all = Vec::new();
            while !note.is_over() {
                if stop == Some(all.len()) {
                    note.gate.close();
                }
                all.push(note.play());
                assert!(all.len() <= LONGEST as usize + 1);
            }
            assert!(all.iter().all(|x| x.abs() < LIMIT));
            assert_eq!(all.last(), Some(&0.0));
            // A wave of this pitch and level changes by at most this much from one frame to the next, plus the fade.
            let most = TAU * PITCHES[0] / f64::from(RATE) * LEVEL + TAU / 4.0 / FADE * LEVEL;
            assert!(all.windows(2).all(|w| f64::from((w[1] - w[0]).abs()) <= most));
        }
    }

    #[test]
    fn the_longest_note_is_the_longest() {
        let mut note = Note::new(u64::MAX);
        let mut frames = 0;
        while !note.is_over() {
            note.play();
            frames += 1;
        }
        assert!((LONGEST - 5..=LONGEST + 5).contains(&frames), "{frames}");
    }

    #[test]
    fn the_pattern_is_found_to_the_frame_below_noise() {
        let mut z = 1_u32;
        let mut noise = || {
            z = z.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (z >> 8) as f32 / 8_388_608.0 - 1.0
        };
        for (place, level) in [(0, 1.0), (777, 0.01), (4_000, -0.01)] {
            let mut sound: Vec<f32> = (0..6_000).map(|_| noise() * 0.000_2).collect();
            for (i, x) in pattern().into_iter().enumerate() {
                sound[place + i] += x * level;
            }
            let (found, sure) = find_pattern(&sound).unwrap();
            assert_eq!(found, place);
            assert!(sure.abs() > 4.0, "{sure}");
            assert_eq!(sure < 0.0, level < 0.0);
        }
        let (_, sure) = find_pattern(&(0..6_000).map(|_| noise() * 0.1).collect::<Vec<_>>()).unwrap();
        assert!(sure.abs() < 2.0, "noise isn't the pattern: {sure}");
        assert_eq!(find_pattern(&[0.0; 3_000]), None);
    }
}
