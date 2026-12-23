//! Made-up music whose key we know, because we calculate it. The same song gives the same sound each time.

use deck_core::{Frame, Track};
use library_types::Key;
use std::f64::consts::TAU;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct Song {
    pub key: Key,
    pub rate: u32,
    pub seconds: f64,
    /// How far all notes are from the usual tuning, in hundredths of a semitone.
    pub cents: f64,
    /// Chooses the chords, the melody and the noise.
    pub seed: u64,
    /// How loud each part is. 0 leaves it out.
    pub notes: f64,
    pub drums: f64,
    pub noise: f64,
}

impl Song {
    pub fn new(key: Key, seed: u64) -> Song {
        Song { key, rate: 44_100, seconds: 24.0, cents: 0.0, seed, notes: 1.0, drums: 1.0, noise: 0.0 }
    }

    pub fn track(self) -> Arc<Track> {
        Track::from_frames(self.rate, &self.frames())
    }

    pub fn frames(self) -> Vec<Frame> {
        let mut out = vec![0.0; (self.seconds * f64::from(self.rate)) as usize];
        if self.notes > 0.0 {
            self.add_notes(&mut out);
        }
        if self.drums > 0.0 {
            self.add_drums(&mut out);
        }
        if self.noise > 0.0 {
            let mut noise = Noise(self.seed ^ 0x5bd1);
            out.iter_mut().for_each(|x| *x += self.noise * noise.next());
        }
        out.iter().map(|x| [(0.3 * x) as f32; 2]).collect()
    }

    /// A bass, a chord and a melody. 120 beats per minute, a chord for each bar of 2 seconds.
    fn add_notes(&self, out: &mut [f64]) {
        // Steps above the tonic, and which chord. Each song begins at home, and has no four chords that fit two keys
        // equally well. E minor, C, G and D would be G major too.
        let (scale, songs): ([i32; 7], [[usize; 4]; 3]) = if self.key.minor {
            ([0, 2, 3, 5, 7, 8, 10], [[0, 3, 4, 0], [0, 3, 0, 4], [0, 0, 5, 6]])
        } else {
            ([0, 2, 4, 5, 7, 9, 11], [[0, 4, 3, 0], [0, 3, 4, 0], [0, 0, 3, 4]])
        };
        let note = |step: usize| scale[step % 7] + 12 * (step / 7) as i32;
        let chords = songs[self.seed as usize % 3];
        let mut dice = Noise(self.seed.wrapping_mul(77) + 5);
        let tonic = i32::from(self.key.tonic);
        for bar in 0..(self.seconds / 2.0).ceil() as usize {
            let (start, chord) = (2.0 * bar as f64, chords[bar % 4]);
            // The bass plays between the kicks, from the C of 33 Hz up.
            for beat in 0..4 {
                self.play(out, start + 0.5 * f64::from(beat) + 0.25, 0.22, 24 + (tonic + note(chord)) % 12, 0.5);
            }
            for voice in [chord, chord + 2, chord + 4] {
                self.play(out, start, 1.9, 48 + tonic + note(voice), 0.18);
            }
            for eighth in 0..8 {
                let step = if eighth == 0 { 0 } else { ((dice.next() + 1.0) * 3.5) as usize };
                self.play(out, start + 0.25 * f64::from(eighth), 0.2, 60 + tonic + note(step), 0.15);
            }
        }
    }

    /// One note with seven overtones. Note 69 is the A of 440 Hz.
    fn play(&self, out: &mut [f64], start: f64, seconds: f64, note: i32, loud: f64) {
        let rate = f64::from(self.rate);
        let hz = 440.0 * ((f64::from(note - 69) + self.cents / 100.0) / 12.0).exp2();
        let first = (start * rate) as usize;
        for (i, x) in out.iter_mut().skip(first).take((seconds * rate) as usize).enumerate() {
            let t = i as f64 / rate;
            let fade = (t / 0.005).min((seconds - t) / 0.02).clamp(0.0, 1.0);
            let sound: f64 = (1..=8).map(f64::from).map(|n| (TAU * hz * n * t).sin() / (n * n)).sum();
            *x += self.notes * loud * fade * sound;
        }
    }

    /// A kick that falls from 200 Hz to nothing, and a snare and a hat of noise. Each second is the same, as from a
    /// drum machine.
    fn add_drums(&self, out: &mut [f64]) {
        let rate = f64::from(self.rate);
        let mut noise = Noise(self.seed + 1);
        let (mut turn, mut last) = (0.0, 0.0);
        for (i, x) in out.iter_mut().enumerate() {
            let t = i as f64 / rate;
            let (in_beat, in_second, in_half) = (t % 0.5, t % 1.0, (t + 0.25) % 0.5);
            turn = if in_beat < 1.0 / rate { 0.0 } else { turn + TAU * 200.0 * (-in_beat / 0.1).exp() / rate };
            if i % self.rate as usize == 0 {
                noise = Noise(self.seed + 1);
            }
            let white = noise.next();
            // The difference of two numbers in a row has more high sounds.
            let bright = white - last;
            last = white;
            let snare = if in_second >= 0.5 { (-(in_second - 0.5) / 0.05).exp() * white } else { 0.0 };
            let kick = (-in_beat / 0.12).exp() * turn.sin();
            *x += self.drums * (0.9 * kick + 0.35 * snare + 0.15 * (-in_half / 0.03).exp() * bright);
        }
    }
}

/// Numbers from -1 to 1 that look random (splitmix64).
pub struct Noise(pub u64);

impl Noise {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}
