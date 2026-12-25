//! Calculated music, and WAV files. The example `measure` uses them too.
#![allow(dead_code)]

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

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    /// From -1 to 1.
    pub fn sound(&mut self) -> f64 {
        self.next() as f64 / u64::MAX as f64 * 2.0 - 1.0
    }
}

/// Calculated house music: a kick on each beat, a clap on every second one, hats between them, and a bass and chords
/// that change with each bar. The first beat of the first bar is at `first`.
pub fn music(rate: u32, seconds: f64, bpm: f64, first: f64) -> Vec<i16> {
    let mut rng = Rng(7);
    let gap = 60.0 / bpm;
    // A minor, F, C, G: the lowest note, then two more of each chord.
    let chords = [[110.0, 261.63, 329.63], [87.31, 220.0, 261.63], [130.81, 329.63, 392.0], [98.0, 246.94, 293.66]];
    let mut all = Vec::with_capacity((seconds * f64::from(rate)) as usize * 2);
    for n in 0..(seconds * f64::from(rate)) as usize {
        let time = n as f64 / f64::from(rate) - first;
        let mut x = 0.0;
        if time >= 0.0 {
            let beat = (time / gap) as usize;
            let since = time - beat as f64 * gap;
            let half = (time + gap / 2.0) % gap;
            let sine = |hz: f64| (std::f64::consts::TAU * hz * time).sin();
            let turns = 50.0 * since + 3.0 * (1.0 - (-since / 0.03).exp());
            x += 0.5 * (std::f64::consts::TAU * turns).sin() * (-since / 0.12).exp();
            let noise = rng.sound();
            if beat % 2 == 1 {
                x += 0.2 * noise * (-since / 0.05).exp();
            }
            x += 0.08 * noise * (-half / 0.02).exp();
            let [low, a, b] = chords[beat / 4 % 4];
            let start = (time - (beat / 4 * 4) as f64 * gap).min(0.02) / 0.02;
            x += start * (0.12 * sine(low) + 0.05 * (sine(2.0 * low) + sine(a) + sine(b)));
        }
        let x = (x * 32_000.0) as i16;
        all.extend([x, x]);
    }
    all
}

/// A piece of a WAV.
pub fn chunk(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut all = [&name[..], &(bytes.len() as u32).to_le_bytes(), bytes].concat();
    if bytes.len() % 2 == 1 {
        all.push(0);
    }
    all
}

/// A WAV with 16 bits, stereo. `before` and `after` are other chunks around the sound.
pub fn wav(rate: u32, samples: &[i16], before: &[u8], after: &[u8]) -> Vec<u8> {
    let format = [&[1, 0, 2, 0][..], &rate.to_le_bytes(), &(rate * 4).to_le_bytes(), &[4, 0, 16, 0]].concat();
    let sound: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let inside = [b"WAVE".to_vec(), chunk(b"fmt ", &format), before.to_vec(), chunk(b"data", &sound), after.to_vec()];
    chunk(b"RIFF", &inside.concat())
}
