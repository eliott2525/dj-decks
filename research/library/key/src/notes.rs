//! How much of each note is in the track.

use deck_core::{CHUNK, SILENCE, Track};
use realfft::RealFftPlanner;
use std::f64::consts::TAU;
use std::ops::Range;

/// The lowest note is the A of 27.5 Hz. The highest one is the G sharp seven octaves higher, 3322 Hz.
pub const OCTAVES: usize = 7;
const NOTES: usize = 12 * OCTAVES;
const LOWEST_HZ: f64 = 27.5;
/// We keep the place of a tone in steps of 10 cents until we know the tuning. 100 cents are one semitone.
const IN_NOTE: usize = 10;

/// We listen to pieces of this many seconds.
const PIECE: f64 = 0.4;
/// A new piece begins this many seconds after the one before.
const STEP: f64 = 0.2;
/// The track begins with the first sound that has this part of its loudest one.
const BEGINS: f32 = 0.001;
/// Around each tone, we compare with the sounds up to this part of its frequency lower and higher.
const AROUND: f64 = 0.19;
/// A tone counts from here on: the natural logarithm of how much louder it is than the middle one of its neighbours.
const STANDS_OUT: f32 = 1.0;
const MOST: f32 = 6.0;
/// A tone below this part of the loudest one is no sound (-100 dB). For a pure tone, the rounding errors of the
/// calculation would look like more tones, and each processor makes other errors.
const TOO_QUIET: f32 = 1e-5;
/// A tone that stands out this much comes from a note, and hardly ever from noise.
const CLEARLY: f32 = 1.6;
/// Of the 50 cents to each side of a note, the outer ones count less, and the last ones nothing.
const FULL_CENTS: f64 = 25.0;
/// How strongly we believe in the usual tuning before we listen. It only decides when the notes hardly say anything.
const USUAL: f64 = 0.03;

/// For each of the seven octaves, how much of each note from C to B. Neighbour octaves overlap, see [`in_tune`].
pub type Notes = [[f64; 12]; OCTAVES];

pub struct Heard {
    pub notes: Notes,
    /// How many tones stand out clearly in an average piece.
    pub clear: f64,
}

/// `None` when the sound lasts less than one piece.
pub fn of(track: &Track) -> Option<Heard> {
    let sound = sounding(track)?;
    let rate = f64::from(track.rate());
    let size = (rate * PIECE).round() as usize;
    let fourier = RealFftPlanner::<f32>::new().plan_fft_forward(size);
    let (mut piece, mut spectrum) = (fourier.make_input_vec(), fourier.make_output_vec());
    // Fades each piece in and out (a Hann window). Otherwise its hard ends would look like sounds.
    let fade: Vec<f32> = (0..size).map(|i| (0.5 - 0.5 * (TAU * i as f64 / size as f64).cos()) as f32).collect();
    let mut frames = vec![SILENCE; size];

    // Each number of the spectrum stands for a sound this many Hz higher than the one before.
    let hz = rate / size as f64;
    let steps = NOTES * IN_NOTE;
    let highest = LOWEST_HZ * (OCTAVES as f64 * 1.03).exp2();
    let used = ((highest / hz) as usize + 2).min(spectrum.len());
    let (mut loud, mut near) = (vec![0.0_f32; used], Vec::new());
    let (mut sums, mut now) = (vec![0.0_f64; steps], vec![0.0_f64; steps]);

    let (mut pieces, mut clear) = (0, 0);
    for i in 0.. {
        let start = sound.start + (f64::from(i) * STEP * rate).round() as u64;
        if start + size as u64 > sound.end {
            break;
        }
        track.read(start as i64, &mut frames);
        for ((to, frame), fade) in piece.iter_mut().zip(&frames).zip(&fade) {
            *to = (frame[0] + frame[1]) * fade;
        }
        fourier.process(&mut piece, &mut spectrum).expect("the sizes fit");
        for (loud, number) in loud.iter_mut().zip(&spectrum) {
            *loud = number.norm();
        }
        let quiet = TOO_QUIET * loud.iter().copied().fold(0.0, f32::max);
        now.fill(0.0);
        for k in 2..used - 1 {
            let [before, top, after] = [loud[k - 1], loud[k], loud[k + 1]];
            if top <= quiet || top < before || top <= after {
                continue;
            }
            let width = ((k as f64 * AROUND) as usize).max(6);
            near.clear();
            near.extend_from_slice(&loud[k.saturating_sub(width).max(1)..(k + width).min(used)]);
            let middle = near.len() / 2;
            let (_, middle, _) = near.select_nth_unstable_by(middle, f32::total_cmp);
            let stands_out = (top / middle.max(f32::MIN_POSITIVE)).ln().min(MOST) - STANDS_OUT;
            if stands_out <= 0.0 {
                continue;
            }
            // The top lies between two numbers. A parabola through three logarithms finds it.
            let [a, b, c] = [before, top, after].map(|x| f64::from(x.max(f32::MIN_POSITIVE)).ln());
            let place = (k as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * hz;
            let step = ((place / LOWEST_HZ).log2() * 12.0 * IN_NOTE as f64).round();
            if (0.0..steps as f64).contains(&step) {
                now[step as usize] += f64::from(stands_out);
                clear += u32::from(stands_out + STANDS_OUT > CLEARLY);
            }
        }
        // Each moment counts the same, whether many notes play or few.
        let all: f64 = now.iter().sum();
        pieces += 1;
        if all > 0.0 {
            sums.iter_mut().zip(&now).for_each(|(sum, x)| *sum += x / all);
        }
    }
    (pieces > 0).then(|| Heard { notes: in_tune(&sums), clear: f64::from(clear) / f64::from(pieces) })
}

/// The part of the track from its first sound on.
fn sounding(track: &Track) -> Option<Range<u64>> {
    let end = track.decoded();
    let mut chunk = vec![SILENCE; CHUNK];
    let mut each_chunk = |start: u64| {
        let len = (end - start).min(CHUNK as u64) as usize;
        track.read(start as i64, &mut chunk[..len]);
        chunk[..len].iter().map(|[l, r]| l.abs().max(r.abs())).collect::<Vec<f32>>()
    };
    let starts = || (0..end).step_by(CHUNK);
    let loudest = starts().flat_map(&mut each_chunk).fold(0.0, f32::max);
    if loudest <= 0.0 {
        return None;
    }
    let first = starts().find_map(|start| {
        let place = each_chunk(start).iter().position(|x| *x >= BEGINS * loudest)?;
        Some(start + place as u64)
    })?;
    Some(first..end)
}

/// Finds how far the notes are from the usual tuning, and puts the steps of 10 cents together to notes.
fn in_tune(steps: &[f64]) -> Notes {
    // Each step is an arrow, and one semitone is a full turn. The sum of all arrows points to the tuning. Below 55 Hz,
    // kicks are louder than notes.
    let turn = |i: usize| TAU * i as f64 / IN_NOTE as f64;
    let (x, y) = steps.iter().enumerate().skip(12 * IN_NOTE).fold((0.0, 0.0), |(x, y), (i, much)| {
        let (sin, cos) = turn(i).sin_cos();
        (x + much * cos, y + much * sin)
    });
    let usual = USUAL * steps.iter().skip(12 * IN_NOTE).sum::<f64>();
    let off = y.atan2(x + usual) / TAU;

    let mut notes = Notes::default();
    for (i, much) in steps.iter().enumerate() {
        let place = i as f64 / IN_NOTE as f64 - off;
        let note = place.round();
        if !(0.0..NOTES as f64).contains(&note) {
            continue;
        }
        let much = much * ((50.0 - 100.0 * (place - note).abs()) / (50.0 - FULL_CENTS)).clamp(0.0, 1.0);
        // A note counts for the two octaves whose middle is nearest, more for the nearer one. With a hard border, a
        // track that goes up by one semitone could suddenly meet another profile.
        let octave = ((note + 0.5) / 12.0 - 0.5).clamp(0.0, (OCTAVES - 1) as f64);
        let (lower, upper) = (octave.floor(), octave.ceil());
        // The lowest note is an A, number 9 when C is 0.
        let note = (note as usize + 9) % 12;
        notes[lower as usize][note] += much * (1.0 - (octave - lower));
        notes[upper as usize][note] += much * (octave - lower);
    }
    notes
}
