//! What a major and a minor key look like, for the candidate.

use library_key::notes::{Notes, OCTAVES};

/// A note with one part in 300 of all notes counts `ln 2`. Louder ones count more, but not much more.
const LOUD: f64 = 300.0;

/// The logarithm brings loud and quiet notes nearer together. The third of a chord is often quiet.
pub fn nearer(notes: &Notes) -> Notes {
    let all = notes.iter().flatten().sum::<f64>().max(f64::MIN_POSITIVE);
    notes.map(|octave| octave.map(|x| (LOUD * (x / all)).ln_1p()))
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

// `profiles.py` made these two tables from 1155 tracks. When a track has several keys, the first one named counts
// (24 tracks). The keys come from the Beatport EDM Key Dataset by Ángel Faraldo and Eduard Mas Marín (CC BY-SA 4.0,
// see `../../SOURCES.md`). Each line is an octave, the lowest one first. Each column is a note, from the tonic up in
// semitones: the fourth one is the minor third, the fifth one the major third. A negative number speaks against the
// key.

const OFFSET: [f64; 2] = [-0.47, 0.47];
#[rustfmt::skip]
const PROFILES: [[[f64; 12]; OCTAVES]; 2] = [
    [
        [ 0.87, -0.17, -0.18, -0.27,  0.02, -0.20,  0.08, -0.26, -0.03, -0.17,  0.26,  0.06],
        [ 1.96, -0.26, -0.48, -0.51,  0.27,  0.13, -0.28,  0.58,  0.04, -0.17, -0.89, -0.39],
        [ 2.52, -0.30, -0.46, -0.74,  0.76, -0.36, -0.31,  1.28, -0.58, -0.45, -1.01, -0.36],
        [ 3.11, -1.09, -0.15, -1.83,  1.97, -0.11, -1.25,  1.80, -1.11, -0.39, -1.00,  0.06],
        [ 2.20, -1.27,  0.46, -1.42,  1.97, -0.09, -1.38,  1.58, -1.61, -0.31, -0.92,  0.78],
        [ 1.89, -0.95,  0.68, -1.49,  1.36, -0.84, -0.69,  1.64, -0.81, -0.50, -0.75,  0.46],
        [ 0.47, -0.67,  0.71, -0.90,  0.53, -0.58, -0.60,  1.05, -0.03, -0.06, -0.48,  0.55],
    ],
    [
        [ 1.27,  0.36, -0.03,  0.09, -0.28, -0.43, -0.04, -0.22,  0.08, -0.48,  0.14, -0.46],
        [ 2.75, -0.08, -0.60,  0.08, -0.73, -0.73, -0.32, -0.00, -0.22, -0.58,  0.28,  0.15],
        [ 2.67, -0.70, -0.34,  0.05, -0.14, -0.81, -0.34,  2.08, -0.38, -1.19, -0.33, -0.57],
        [ 2.87, -1.09, -0.07,  0.58,  0.49, -0.85, -1.02,  2.46, -1.31, -2.07,  0.64, -0.62],
        [ 2.05, -1.20,  0.06,  1.14, -0.60, -0.27, -0.86,  2.51, -0.56, -1.52,  0.73, -1.47],
        [ 1.67, -0.45,  0.45,  0.25, -0.02, -0.57, -0.53,  1.54, -1.28, -0.77,  0.50, -0.79],
        [ 0.77, -0.21,  0.34,  0.46,  0.31, -0.09, -0.08,  1.18, -0.66, -0.80, -0.40, -0.83],
    ],
];
