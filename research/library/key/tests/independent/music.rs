//! Makes music in a key that we know. A song is a list of notes at exact times, so it can be played at any sample rate,
//! and a little higher or lower, without changing anything else.

use deck_core::Frame;
use library_types::Key;
use std::f64::consts::TAU;

/// Random numbers that are the same each time (SplitMix64).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to, but without, `end`.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    pub fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }

    /// From `from` to `to`.
    pub fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A bass on one note, a short chord now and then, and drums.
    Techno,
    /// Four chords on a piano, off the beat, with a bass and drums.
    HousePiano,
    /// Held chords. Each note is played three times, a little too low, right, and a little too high.
    DetunedSynth,
    /// One voice alone.
    Melody,
    /// One chord that comes slowly and stays.
    Pad,
    /// Drums that are tuned to the notes of a chord.
    TunedDrums,
    /// A house piano, with a quarter of the time in another key.
    Break,
}

pub const KINDS: [Kind; 7] =
    [Kind::Techno, Kind::HousePiano, Kind::DetunedSynth, Kind::Melody, Kind::Pad, Kind::TunedDrums, Kind::Break];

/// How a note sounds.
#[derive(Clone, Copy)]
struct Voice {
    /// How loud 1, 2, 3... times the frequency are.
    overtones: &'static [f64],
    /// Seconds until it is loud.
    attack: f64,
    /// Seconds until it has fallen to a third. The overtones fall faster.
    fall: f64,
    /// How much too high the overtones are, as on a piano string.
    stiff: f64,
    /// How much higher a drum starts, as a part of its frequency. It is gone after some hundredths of a second.
    drop: f64,
}

const SAW: Voice =
    Voice { overtones: &[1.0, 0.5, 0.33, 0.25, 0.2, 0.16], attack: 0.004, fall: 0.2, stiff: 0.0, drop: 0.0 };
const BASS: Voice = Voice { overtones: &[1.0, 0.4, 0.2], attack: 0.005, fall: 0.3, stiff: 0.0, drop: 0.0 };
const PIANO: Voice =
    Voice { overtones: &[1.0, 0.6, 0.35, 0.25, 0.1], attack: 0.003, fall: 0.6, stiff: 0.0004, drop: 0.0 };
const SYNTH: Voice = Voice { overtones: &[1.0, 0.5, 0.33, 0.2], attack: 0.03, fall: 9.0, stiff: 0.0, drop: 0.0 };
const LEAD: Voice = Voice { overtones: &[1.0, 0.0, 0.3, 0.0, 0.1], attack: 0.01, fall: 0.8, stiff: 0.0, drop: 0.0 };
const PAD: Voice = Voice { overtones: &[1.0, 0.3, 0.1], attack: 2.0, fall: 60.0, stiff: 0.0, drop: 0.0 };
const TOM: Voice = Voice { overtones: &[1.0, 0.1], attack: 0.002, fall: 0.15, stiff: 0.0, drop: 0.4 };
const KICK: Voice = Voice { overtones: &[1.0], attack: 0.001, fall: 0.1, stiff: 0.0, drop: 3.0 };

struct Note {
    voice: Voice,
    start: f64,
    length: f64,
    /// 69 is the A of 440 Hz, and 1 is a semitone.
    pitch: f64,
    volume: f64,
    /// From 0, left, to 1, right.
    side: f64,
}

/// A short hiss, for hats and claps.
struct Hiss {
    start: f64,
    fall: f64,
    volume: f64,
    seed: u64,
}

#[derive(Default)]
pub struct Song {
    seconds: f64,
    notes: Vec<Note>,
    hisses: Vec<Hiss>,
}

/// Random numbers 24,000 times each second, joined by lines. So it is the same sound at each sample rate.
fn hiss_at(seed: u64, t: f64) -> f64 {
    let place = t * 24_000.0;
    let value = |n: u64| Rng(seed ^ (n << 20)).between(-1.0, 1.0);
    let n = place as u64;
    let part = place - n as f64;
    value(n) * (1.0 - part) + value(n + 1) * part
}

impl Song {
    fn note(&mut self, voice: Voice, start: f64, length: f64, pitch: f64, volume: f64, side: f64) {
        self.notes.push(Note { voice, start, length, pitch, volume, side });
    }

    /// `times`: all notes are this many times higher. 1 changes nothing.
    pub fn play(&self, rate: u32, times: f64) -> Vec<Frame> {
        let speed = f64::from(rate);
        let mut out = vec![[0.0_f64; 2]; (self.seconds * speed) as usize];
        for note in &self.notes {
            let hz = 440.0 * ((note.pitch - 69.0) / 12.0).exp2() * times;
            let first = (note.start * speed).ceil() as usize;
            let last = (((note.start + note.length) * speed) as usize).min(out.len());
            let voice = note.voice;
            for (k, loud) in voice.overtones.iter().enumerate().filter(|(_, loud)| **loud > 0.0) {
                let k = k as f64 + 1.0;
                let hz = hz * k * (1.0 + voice.stiff * k * k).sqrt();
                if hz > 18_000.0 {
                    continue;
                }
                // A note is a number that turns round a circle. It turns a bit more with each frame.
                let offset = first as f64 / speed - note.start;
                let (mut sin, mut cos) = (TAU * hz * offset + k).sin_cos();
                let (step_sin, step_cos) = (TAU * hz / speed).sin_cos();
                let fall = (-k.sqrt() / (voice.fall * speed)).exp();
                let mut volume = note.volume * loud * (-offset * k.sqrt() / voice.fall).exp();
                for (i, frame) in out[first.min(last)..last].iter_mut().enumerate() {
                    let t = offset + i as f64 / speed;
                    if voice.drop > 0.0 {
                        let turns = hz * (t + voice.drop * 0.02 * (1.0 - (-t / 0.02).exp()));
                        sin = (TAU * turns).sin();
                    } else {
                        (sin, cos) = (sin * step_cos + cos * step_sin, cos * step_cos - sin * step_sin);
                    }
                    let edge = (t / voice.attack).min((note.length - t) / 0.02).clamp(0.0, 1.0);
                    let x = sin * volume * edge;
                    frame[0] += x * (1.0 - note.side);
                    frame[1] += x * note.side;
                    volume *= fall;
                }
            }
        }
        for hiss in &self.hisses {
            let first = (hiss.start * speed).ceil() as usize;
            let last = (first + (hiss.fall * 6.0 * speed) as usize).min(out.len());
            for (i, frame) in out.iter_mut().enumerate().take(last).skip(first) {
                let t = i as f64 / speed - hiss.start;
                let x = hiss.volume * (-t / hiss.fall).exp() * hiss_at(hiss.seed, t);
                *frame = frame.map(|old| old + x);
            }
        }
        out.iter().map(|frame| frame.map(|x| (x * 0.4) as f32)).collect()
    }

    /// Kicks on each beat, hats between them, and a clap on the second and the fourth.
    fn drums(&mut self, beat: f64, from: f64, to: f64, rng: &mut Rng) {
        let (kick, seed) = (rng.between(30.0, 34.0), rng.next());
        let mut n = 0;
        while from + f64::from(n) * beat < to - 0.01 {
            let start = from + f64::from(n) * beat;
            self.note(KICK, start, 0.3, kick, 1.6, 0.5);
            self.hisses.push(Hiss { start: start + beat / 2.0, fall: 0.03, volume: 0.25, seed });
            if n % 2 == 1 {
                self.hisses.push(Hiss { start, fall: 0.06, volume: 0.4, seed: seed + 1 });
            }
            n += 1;
        }
    }

    /// Four chords of one bar each, again and again. They leave no doubt about the key.
    fn piano(&mut self, key: Key, beat: f64, from: f64, to: f64, rng: &mut Rng) {
        let steps = rng.pick(&[[3, 6, 11, 14], [2, 6, 10, 14], [0, 3, 6, 10]]);
        for bar in 0..((to - from) / (4.0 * beat)).round() as usize {
            let start = from + bar as f64 * 4.0 * beat;
            let (root, chord) = chords(key, false)[bar % 4];
            for note in chord {
                // Each note as close to the middle of the piano as possible.
                let pitch = 57.0 + f64::from((root + note + 120 - 57) % 12);
                for step in steps {
                    let volume = rng.between(0.3, 0.5);
                    self.note(PIANO, start + step as f64 * beat / 4.0, beat * 0.7, pitch, volume, 0.4);
                }
            }
            for step in 0..4 {
                self.note(
                    BASS,
                    start + (f64::from(step) + 0.5) * beat,
                    beat * 0.4,
                    f64::from(36 + root % 12),
                    0.6,
                    0.5,
                );
            }
        }
    }
}

const MAJOR: [u8; 3] = [0, 4, 7];
const MINOR: [u8; 3] = [0, 3, 7];

/// The first chord, the one on the fourth note, the one on the fifth note (always major), and the first one again.
/// With `back`, the first one is also in the middle.
fn chords(key: Key, back: bool) -> [(u8, [u8; 3]); 4] {
    let own = if key.minor { MINOR } else { MAJOR };
    let (one, four, five) = ((key.tonic, own), (key.tonic + 5, own), (key.tonic + 7, MAJOR));
    if back { [one, four, one, five] } else { [one, four, five, one] }
}

pub fn song(kind: Kind, key: Key, rng: &mut Rng) -> Song {
    let beat = 60.0 / rng.between(118.0, 138.0);
    // Eight bars: 14 to 16 seconds.
    let seconds = 32.0 * beat;
    let mut song = Song { seconds, ..Song::default() };
    let own = if key.minor { MINOR } else { MAJOR };
    let tonic = f64::from(key.tonic);
    match kind {
        Kind::Techno => {
            song.drums(beat, 0.0, seconds, rng);
            let steps = rng.pick(&[&[3, 11][..], &[2, 5, 10], &[7, 10, 14], &[6]]);
            let turn = rng.below(3);
            for sixteenth in 0..128 {
                let start = f64::from(sixteenth) * beat / 4.0;
                if sixteenth % 4 != 0 {
                    song.note(BASS, start, beat / 5.0, 36.0 + tonic, 0.6, 0.5);
                }
                if steps.contains(&(sixteenth % 16)) {
                    for (i, note) in own.into_iter().enumerate() {
                        let up = if i < turn { 12.0 } else { 0.0 };
                        song.note(SAW, start, beat * 0.8, 48.0 + tonic + f64::from(note) + up, 0.35, 0.6);
                    }
                }
            }
        }
        Kind::HousePiano => {
            song.drums(beat, 0.0, seconds, rng);
            song.piano(key, beat, 0.0, seconds, rng);
        }
        Kind::DetunedSynth => {
            let off = rng.between(0.08, 0.18);
            for bar in 0..8 {
                let (root, chord) = chords(key, true)[bar % 4];
                for note in chord {
                    for (side, shift) in [(0.1, -off), (0.5, 0.0), (0.9, off)] {
                        let pitch = f64::from(48 + (root + note) % 12) + shift;
                        song.note(SYNTH, bar as f64 * 4.0 * beat, 4.0 * beat, pitch, 0.2, side);
                        song.note(SYNTH, bar as f64 * 4.0 * beat, 4.0 * beat, pitch + 12.0, 0.1, 1.0 - side);
                    }
                }
            }
        }
        Kind::Melody => {
            // Semitones above the first note, one for each beat. Both begin and end at home, and go through the chord.
            let tune: [i32; 32] = if key.minor {
                rng.pick(&[
                    [0, 3, 7, 3, 5, 3, 2, 0, 7, 8, 7, 5, 3, 2, 3, 3, 0, 3, 7, 12, 8, 7, 5, 3, 2, 3, 5, 2, 0, -1, 0, 0],
                    [0, 0, 7, 7, 8, 8, 7, 7, 5, 5, 3, 3, 2, 2, 0, 0, 7, 7, 5, 5, 3, 3, 2, -1, 0, 0, 7, 7, 3, 2, 0, 0],
                ])
            } else {
                rng.pick(&[
                    [0, 4, 7, 4, 5, 4, 2, 0, 7, 9, 7, 5, 4, 2, 4, 4, 0, 4, 7, 12, 9, 7, 5, 4, 2, 4, 5, 2, 0, -1, 0, 0],
                    [0, 0, 7, 7, 9, 9, 7, 7, 5, 5, 4, 4, 2, 2, 0, 0, 7, 7, 5, 5, 4, 4, 2, -1, 0, 0, 7, 7, 4, 2, 0, 0],
                ])
            };
            let octave = rng.pick(&[48.0, 60.0, 72.0]);
            for (n, step) in tune.into_iter().enumerate() {
                song.note(LEAD, n as f64 * beat, beat * 0.95, octave + tonic + f64::from(step), 0.8, 0.5);
            }
        }
        Kind::Pad => {
            let low = rng.pick(&[36.0, 48.0]) + tonic;
            for (note, up) in [(0, 0.0), (2, 0.0), (0, 12.0), (1, 12.0), (2, 12.0)] {
                let volume = rng.between(0.15, 0.3);
                song.note(PAD, 0.0, seconds, low + f64::from(own[note]) + up, volume, rng.between(0.2, 0.8));
            }
        }
        Kind::TunedDrums => {
            for sixteenth in 0..128 {
                let start = f64::from(sixteenth) * beat / 4.0;
                let step = sixteenth % 16;
                if step % 4 == 0 {
                    song.note(TOM, start, 0.4, 36.0 + tonic, 1.0, 0.5);
                }
                if let Some(n) = [3, 6, 10, 13, 15].iter().position(|&at| at == step) {
                    let note = own[[0, 1, 2, 1, 0][n]];
                    song.note(TOM, start, 0.4, 48.0 + tonic + f64::from(note), 0.7, rng.between(0.2, 0.8));
                }
                if step % 4 == 2 {
                    song.hisses.push(Hiss { start, fall: 0.03, volume: 0.2, seed: 5 });
                }
            }
        }
        Kind::Break => {
            // Four bars, then a break of two bars without drums, then two more bars.
            let bar = 4.0 * beat;
            let other = Key::new(key.tonic + rng.pick(&[1, 2, 3, 6, 8, 9, 11]), rng.below(2) == 0);
            song.drums(beat, 0.0, 8.0 * bar, rng);
            song.piano(key, beat, 0.0, 8.0 * bar, rng);
            song.piano(other, beat, 8.0 * bar, 12.0 * bar, rng);
            song.drums(beat, 12.0 * bar, 16.0 * bar, rng);
            song.piano(key, beat, 12.0 * bar, 16.0 * bar, rng);
            song.seconds = 16.0 * bar;
        }
    }
    song
}

/// Kicks that fall to about 50 Hz, hats and claps.
pub fn kick_drums(rng: &mut Rng) -> Song {
    let mut song = Song { seconds: 16.0, ..Song::default() };
    song.drums(0.48, 0.0, 16.0, rng);
    song
}

/// Hiss that is the same all the time: 0 for white, 1 for pink (each octave has the same loudness), 2 for brown (the
/// lower, the louder).
pub fn noise(rng: &mut Rng, color: usize, len: usize) -> Vec<Frame> {
    let mut slow = [[0.0_f64; 2]; 3];
    let mut one = |frame: &mut Frame| {
        for (side, x) in frame.iter_mut().enumerate() {
            let white = rng.between(-1.0, 1.0);
            let value = match color {
                0 => white * 0.5,
                1 => {
                    // Three soft low filters, one after the other in frequency (the usual recipe).
                    for (k, (keep, take)) in
                        [(0.997_65, 0.099_046), (0.963, 0.296_516_4), (0.57, 1.052_691_3)].iter().enumerate()
                    {
                        slow[k][side] = keep * slow[k][side] + take * white;
                    }
                    (slow.iter().map(|s| s[side]).sum::<f64>() + 0.184_8 * white) * 0.1
                }
                _ => {
                    slow[0][side] = 0.998 * slow[0][side] + 0.03 * white;
                    slow[0][side]
                }
            };
            *x = value as f32;
        }
    };
    let mut frames = vec![[0.0; 2]; len];
    frames.iter_mut().for_each(&mut one);
    frames
}

/// Drums without a pitch: only short hisses, and dull ones in place of the kick.
pub fn plain_drums(rng: &mut Rng, rate: u32, seconds: f64) -> Vec<Frame> {
    let beat = 60.0 / rng.between(110.0, 140.0);
    let len = (seconds * f64::from(rate)) as usize;
    let mut frames = vec![[0.0_f32; 2]; len];
    let mut low = 0.0;
    for (i, frame) in frames.iter_mut().enumerate() {
        let t = i as f64 / f64::from(rate);
        let since = |every: f64, late: f64| (t + every - late) % every;
        let white = rng.between(-1.0, 1.0);
        // Everything above about 150 Hz is softer.
        low += (white - low) * (150.0 * TAU / f64::from(rate));
        let x = 3.0 * low * (-since(beat, 0.0) / 0.08).exp()
            + 0.2 * white * (-since(beat, beat / 2.0) / 0.03).exp()
            + 0.4 * white * (-since(2.0 * beat, beat) / 0.08).exp();
        *frame = [x as f32; 2];
    }
    frames
}
