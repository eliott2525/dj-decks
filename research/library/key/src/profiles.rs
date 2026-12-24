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
const OFFSET: [f64; 2] = [-0.49, 0.49];
#[rustfmt::skip]
const PROFILES: [[[f64; 12]; OCTAVES]; 2] = [
    [
        [ 1.02, -0.16, -0.30, -0.34,  0.05, -0.24, -0.03, -0.25, -0.05, -0.06,  0.30,  0.05],
        [ 2.00, -0.25, -0.50, -0.58,  0.28,  0.16, -0.34,  0.63, -0.03, -0.12, -0.85, -0.39],
        [ 2.57, -0.42, -0.32, -0.89,  0.79, -0.34, -0.36,  1.26, -0.64, -0.45, -0.95, -0.25],
        [ 3.12, -1.08, -0.07, -1.81,  1.93, -0.19, -1.29,  1.88, -1.14, -0.44, -0.98,  0.06],
        [ 2.24, -1.30,  0.41, -1.50,  1.95, -0.17, -1.26,  1.73, -1.66, -0.26, -0.86,  0.69],
        [ 1.73, -0.93,  0.71, -1.51,  1.48, -0.82, -0.73,  1.67, -0.90, -0.43, -0.71,  0.43],
        [ 0.54, -0.70,  0.72, -0.96,  0.58, -0.68, -0.65,  0.91,  0.09,  0.02, -0.43,  0.56],
    ],
    [
        [ 1.42,  0.33, -0.04,  0.24, -0.47, -0.46, -0.06, -0.22,  0.02, -0.49,  0.09, -0.36],
        [ 2.92, -0.17, -0.59,  0.19, -0.79, -0.75, -0.40,  0.02, -0.23, -0.63,  0.26,  0.18],
        [ 2.68, -0.63, -0.43,  0.24, -0.15, -0.87, -0.44,  2.12, -0.44, -1.26, -0.24, -0.59],
        [ 2.81, -1.06, -0.08,  0.48,  0.60, -0.82, -1.01,  2.47, -1.26, -2.17,  0.67, -0.61],
        [ 2.15, -1.27,  0.11,  1.01, -0.54, -0.27, -0.79,  2.34, -0.59, -1.51,  0.88, -1.52],
        [ 1.72, -0.35,  0.44,  0.24, -0.14, -0.59, -0.48,  1.58, -1.31, -0.85,  0.54, -0.81],
        [ 0.61, -0.10,  0.40,  0.40,  0.31, -0.09, -0.10,  1.12, -0.72, -0.67, -0.30, -0.87],
    ],
];
