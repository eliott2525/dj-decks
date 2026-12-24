//! What a major and a minor key look like.

use crate::notes::{Notes, OCTAVES};

/// A note with one part in 300 of all notes counts `ln 2`. Louder ones count more, but not much more.
const LOUD: f64 = 300.0;

/// The logarithm brings loud and quiet notes nearer together. The third of a chord is often quiet.
pub fn nearer(notes: &Notes) -> Notes {
    let all = notes.iter().flatten().sum::<f64>().max(f64::MIN_POSITIVE);
    notes.map(|octave| octave.map(|x| (LOUD * x / all).ln_1p()))
}

/// How the numbers of a track are made ready for the profiles.
fn ready(notes: &Notes) -> Notes {
    let mut out = nearer(notes);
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

// `profiles.py` made these two tables from 1131 tracks with one clear key. The keys come from the Beatport EDM Key Dataset by
// Ángel Faraldo and Eduard Mas Marín (https://zenodo.org/records/1101082, CC BY-SA 4.0). Each line is an octave, the lowest one first. Each column is a note, from the tonic up in semitones: the fourth one is the minor
// third, the fifth one the major third. A negative number speaks against the key.
const OFFSET: [f64; 2] = [-0.49, 0.49];
#[rustfmt::skip]
const PROFILES: [[[f64; 12]; OCTAVES]; 2] = [
    [
        [ 0.94, -0.12, -0.16, -0.24,  0.04, -0.37, -0.01, -0.32,  0.00, -0.13,  0.30,  0.06],
        [ 1.98, -0.25, -0.46, -0.45,  0.12,  0.06, -0.26,  0.66,  0.08, -0.15, -0.88, -0.45],
        [ 2.52, -0.28, -0.39, -0.73,  0.66, -0.30, -0.33,  1.31, -0.55, -0.44, -1.03, -0.46],
        [ 3.06, -1.07, -0.15, -1.82,  1.96, -0.05, -1.21,  1.78, -1.07, -0.40, -1.03,  0.01],
        [ 2.17, -1.36,  0.41, -1.44,  2.01, -0.17, -1.33,  1.65, -1.58, -0.31, -0.90,  0.86],
        [ 1.86, -1.01,  0.73, -1.49,  1.37, -0.86, -0.72,  1.57, -0.74, -0.55, -0.67,  0.51],
        [ 0.49, -0.61,  0.72, -0.94,  0.53, -0.58, -0.58,  1.03, -0.03, -0.03, -0.52,  0.51],
    ],
    [
        [ 1.29,  0.44, -0.13,  0.02, -0.28, -0.42,  0.01, -0.22,  0.11, -0.51,  0.15, -0.45],
        [ 2.79, -0.09, -0.63,  0.08, -0.74, -0.73, -0.34,  0.01, -0.26, -0.58,  0.27,  0.23],
        [ 2.66, -0.69, -0.33,  0.02, -0.20, -0.83, -0.32,  2.10, -0.37, -1.18, -0.34, -0.53],
        [ 2.87, -1.09, -0.07,  0.60,  0.44, -0.87, -1.01,  2.48, -1.37, -2.05,  0.64, -0.56],
        [ 2.06, -1.18,  0.03,  1.13, -0.60, -0.24, -0.87,  2.50, -0.55, -1.49,  0.68, -1.47],
        [ 1.62, -0.48,  0.43,  0.25,  0.01, -0.54, -0.54,  1.58, -1.26, -0.74,  0.49, -0.82],
        [ 0.74, -0.20,  0.33,  0.47,  0.34, -0.09, -0.09,  1.12, -0.60, -0.83, -0.40, -0.78],
    ],
];
