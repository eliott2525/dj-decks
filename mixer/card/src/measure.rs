//! How loud a socket is: in all, and at the pitch of each note alone. A hum or a hiss is then not taken for the note.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing))]

use crate::RATE;
use crate::tone::PITCHES;
use std::f64::consts::TAU;

/// Frames in one window: half a second. Pitches 4 Hz apart are told apart.
pub const WINDOW: usize = RATE as usize / 2;

/// Frames in one small part of a window: 1.25 ms. Each note swings at least once in it, so the peak of a part is that of the
/// note.
pub const PART: usize = WINDOW / 400;

/// What one socket did in one window. A wave from -1 to 1 counts as 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sound {
    /// Everything together, without a constant offset. A steady wave from -1 to 1 has 1.
    pub loud: f32,
    /// The largest number.
    pub peak: f32,
    /// The peak of the quietest 1.25 ms. When a steady note has a gap of 2.5 ms, this is 0.
    pub low: f32,
    /// The wave at each of [`PITCHES`].
    pub at: [f32; 2],
}

/// What each frame of a window counts for each pitch. The window rises and falls softly (Hann), so that a loud sound at one
/// pitch hardly shows at others.
#[derive(Debug)]
pub struct Table(Vec<[[f32; 2]; 2]>);

impl Table {
    pub fn new() -> Self {
        let n = WINDOW as f64;
        let row = |i: usize| {
            let hann = (1.0 - (TAU * i as f64 / n).cos()) * 2.0 / n;
            PITCHES.map(|pitch| {
                let (sin, cos) = (TAU * (pitch * i as f64 / f64::from(RATE)).fract()).sin_cos();
                [(hann * cos) as f32, (hann * sin) as f32]
            })
        };
        Self((0..WINDOW).map(row).collect())
    }
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

/// Collects one window of `N` sockets at once. Side by side, so that the processor can take several in one step.
#[derive(Debug, Clone, Copy)]
pub struct Meters<const N: usize> {
    sum: [f64; N],
    squares: [f64; N],
    peak: [f32; N],
    part: [f32; N],
    low: [f32; N],
    /// For each pitch, both halves of the wave.
    at: [[[f64; N]; 2]; 2],
}

impl<const N: usize> Default for Meters<N> {
    fn default() -> Self {
        Self {
            sum: [0.0; N],
            squares: [0.0; N],
            peak: [0.0; N],
            part: [0.0; N],
            low: [f32::INFINITY; N],
            at: [[[0.0; N]; 2]; 2],
        }
    }
}

impl<const N: usize> Meters<N> {
    /// Frame `i` of the window.
    pub fn take(&mut self, table: &Table, i: usize, all: &[f32; N]) {
        let wide = all.map(f64::from);
        for (sum, x) in self.sum.iter_mut().zip(wide) {
            *sum += x;
        }
        for (squares, x) in self.squares.iter_mut().zip(wide) {
            *squares += x * x;
        }
        for (part, x) in self.part.iter_mut().zip(all) {
            *part = part.max(x.abs());
        }
        for (at, by) in self.at.iter_mut().flatten().zip(table.0.get(i).into_iter().flatten().flatten()) {
            let by = f64::from(*by);
            for (at, x) in at.iter_mut().zip(wide) {
                *at += x * by;
            }
        }
    }

    /// The end of a part.
    pub fn part(&mut self) {
        for ((part, peak), low) in self.part.iter_mut().zip(&mut self.peak).zip(&mut self.low) {
            *peak = peak.max(*part);
            *low = low.min(*part);
            *part = 0.0;
        }
    }

    /// The end of the window.
    pub fn end(&mut self) -> [Sound; N] {
        let it = std::mem::take(self);
        let n = WINDOW as f64;
        let mut all = [Sound::default(); N];
        for (sound, (sum, squares)) in all.iter_mut().zip(it.sum.iter().zip(it.squares)) {
            let mean = sum / n;
            sound.loud = (2.0 * (squares / n - mean * mean).max(0.0)).sqrt() as f32;
        }
        for (sound, (peak, low)) in all.iter_mut().zip(it.peak.iter().zip(it.low)) {
            sound.peak = *peak;
            sound.low = if low.is_finite() { low } else { 0.0 };
        }
        for (pitch, [a, b]) in it.at.iter().enumerate() {
            for (sound, (a, b)) in all.iter_mut().zip(a.iter().zip(b)) {
                if let Some(at) = sound.at.get_mut(pitch) {
                    *at = a.hypot(*b) as f32;
                }
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::tone::wave;

    fn measure(sound: impl Fn(u64) -> f64) -> Sound {
        let (table, mut meter) = (Table::new(), Meters::<1>::default());
        for i in 0..WINDOW {
            // Not from the beginning, because a window begins anywhere.
            meter.take(&table, i, &[sound(i as u64 + 12_345) as f32]);
            if i % PART == PART - 1 {
                meter.part();
            }
        }
        meter.end()[0]
    }

    #[test]
    fn a_note_is_measured_exactly_and_the_other_pitch_is_not_there() {
        let it = measure(|i| 0.01 * wave(PITCHES[1], i) + 0.003);
        assert!((db(it.at[1].into()) + 40.0).abs() < 0.001 && (db(it.loud.into()) + 40.0).abs() < 0.001, "{it:?}");
        assert!(db(it.at[0].into()) < -130.0, "{it:?}");
        // A player has a clock of its own. 300 millionths are 0.28 Hz here, and this window then shows 0.11 dB less [calculated].
        let it = measure(|i| 0.01 * wave(PITCHES[0] * 1.0003, i));
        assert!((db(it.at[0].into()) + 40.11).abs() < 0.01, "{it:?}");
    }

    #[test]
    fn a_hum_with_all_its_harmonics_is_not_a_note() {
        for mains in [49.8, 50.0, 50.2, 59.8, 60.0, 60.2] {
            let hum = |i| (1..60).map(|k| wave(mains * f64::from(k), i) * 0.001).sum::<f64>();
            let it = measure(hum);
            assert!(db(it.loud.into()) > -45.0);
            for at in it.at {
                assert!(db(at.into()) < -118.0, "{mains} Hz: {}", db(at.into()));
            }
        }
    }

    #[test]
    fn a_gap_of_two_and_a_half_milliseconds_shows_in_the_quietest_part() {
        let whole = measure(|i| 0.01 * wave(PITCHES[0], i));
        assert!(whole.low > 0.0099 && whole.peak <= 0.01, "{whole:?}");
        let gap = measure(|i| if (20_011..20_131).contains(&i) { 0.0 } else { 0.01 * wave(PITCHES[0], i) });
        assert_eq!(gap.low, 0.0);
        assert!((gap.at[0] / whole.at[0] - 1.0).abs() < 0.05, "and the level alone hides it");
    }
}
