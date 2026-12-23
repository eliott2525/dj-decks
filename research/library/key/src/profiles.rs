//! What a major and a minor key look like.

use crate::notes::{Notes, OCTAVES};

/// How the numbers of a track are made ready for the profiles.
fn ready(notes: &Notes) -> Notes {
    // The root brings loud and quiet notes nearer together.
    let mut out = notes.map(|octave| octave.map(f64::sqrt));
    for octave in &mut out {
        let mean = octave.iter().sum::<f64>() / 12.0;
        octave.iter_mut().for_each(|x| *x -= mean);
    }
    let length = out.iter().flatten().map(|x| x * x).sum::<f64>().sqrt();
    out.map(|octave| octave.map(|x| x / length.max(f64::MIN_POSITIVE)))
}

/// The chance of each of the 24 keys, in the order of `Key::all`.
pub fn chances(notes: &Notes) -> [f64; 24] {
    let notes = ready(notes);
    let mut fits = [0.0; 24];
    for (i, fit) in fits.iter_mut().enumerate() {
        let (tonic, minor) = (i / 2, i % 2);
        *fit = OFFSET[minor];
        for (octave, profile) in notes.iter().zip(&PROFILES[minor]) {
            *fit += (0..12).map(|step| octave[(tonic + step) % 12] * profile[step]).sum::<f64>();
        }
    }
    let best = fits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let fits = fits.map(|fit| (fit - best).exp());
    let sum: f64 = fits.iter().sum();
    fits.map(|fit| fit / sum)
}

// `profiles.py` made these two tables from the 1159 tracks of the GiantSteps MTG key set with one clear key. Each line is
// an octave, the lowest one first. Each column is a note, from the tonic up in semitones: the fourth one is the minor
// third, the fifth one the major third. A negative number speaks against the key.
const OFFSET: [f64; 2] = [-0.50, 0.50];
#[rustfmt::skip]
const PROFILES: [[[f64; 12]; OCTAVES]; 2] = [
    [
        [ 0.93, -0.04, -0.29, -0.48, -0.14, -0.25,  0.04, -0.16,  0.05,  0.06,  0.34, -0.06],
        [ 2.10, -0.18, -0.55, -0.45,  0.22,  0.24, -0.34,  0.22, -0.05, -0.01, -0.96, -0.24],
        [ 2.48, -0.47, -0.38, -0.99,  0.47, -0.17, -0.39,  1.69, -0.72, -0.27, -0.93, -0.32],
        [ 3.19, -1.03,  0.11, -1.83,  2.18, -0.14, -1.40,  1.97, -1.16, -0.58, -1.00, -0.33],
        [ 2.47, -1.44,  0.33, -1.55,  1.97, -0.27, -1.16,  1.68, -1.52, -0.35, -0.77,  0.61],
        [ 1.93, -1.07,  0.89, -1.87,  1.35, -0.83, -0.62,  1.88, -1.12, -0.25, -0.74,  0.47],
        [ 0.22, -0.79,  0.58, -0.85,  0.79, -0.92, -0.78,  0.93,  0.33,  0.09, -0.31,  0.73],
    ],
    [
        [ 1.27,  0.42,  0.21,  0.23, -0.29, -0.59, -0.10,  0.01,  0.27, -0.86, -0.33, -0.24],
        [ 2.96, -0.20, -0.86,  0.27, -0.71, -0.66, -0.67, -0.14, -0.57, -0.47,  0.66,  0.39],
        [ 2.76, -0.25, -0.64,  0.28, -0.47, -0.66, -0.38,  2.22, -0.25, -1.15, -0.51, -0.95],
        [ 2.96, -1.48, -0.15,  0.61,  0.65, -0.84, -0.73,  2.65, -1.26, -2.03,  0.41, -0.79],
        [ 2.06, -0.98,  0.13,  1.00, -0.28, -0.10, -0.76,  2.51, -0.85, -2.01,  0.87, -1.58],
        [ 1.54, -0.44,  0.53,  0.43, -0.05, -0.78, -0.35,  1.69, -1.01, -1.06,  0.58, -1.08],
        [ 1.14, -0.46,  0.19, -0.08,  0.11, -0.09, -0.14,  0.97, -0.77, -0.22,  0.10, -0.76],
    ],
];
