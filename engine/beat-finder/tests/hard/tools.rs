//! Small tools that both worlds use: dice, waves, a filter, and measuring how strong a sound is.

use deck_core::Frame;
use std::f64::consts::{PI, TAU};

/// One sound, from its first number to its last.
pub type Sound = Vec<f32>;

/// Random numbers that are the same each time for the same seeds.
#[derive(Clone)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seeds: &[u64]) -> Dice {
        let mut dice = Dice(0x5bd1_e995_9e37_79b9);
        for seed in seeds {
            dice.0 ^= seed.wrapping_mul(0xff51_afd7_ed55_8ccd);
            dice.0 = dice.bits();
        }
        dice
    }

    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// Between two loudnesses or lengths, so that half and double are equally likely.
    pub fn times(&mut self, low: f64, high: f64) -> f64 {
        low * (high / low).powf(self.unit())
    }

    /// From -1 to 1. Many of these in a row are noise.
    pub fn noise(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }

    pub fn chance(&mut self, part: f64) -> bool {
        self.unit() < part
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.bits() % end.max(1) as u64) as usize
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// `f(time in the sound)` for `seconds`, with a short fade at the end.
pub fn sound(rate: f64, seconds: f64, mut f: impl FnMut(f64) -> f64) -> Sound {
    let frames = (seconds * rate) as usize;
    let fade = 0.004 * rate;
    (0..frames).map(|i| (f(i as f64 / rate) * ((frames - i) as f64 / fade).min(1.0)) as f32).collect()
}

/// Makes the loudest number 1.
pub fn full(mut sound: Sound) -> Sound {
    let peak = sound.iter().fold(1e-9_f32, |a, b| a.max(b.abs()));
    sound.iter_mut().for_each(|x| *x /= peak);
    sound
}

/// Adds one sound to another from its first number on.
pub fn layer(mut a: Sound, b: &[f32], volume: f64) -> Sound {
    if b.len() > a.len() {
        a.resize(b.len(), 0.0);
    }
    for (to, from) in a.iter_mut().zip(b) {
        *to += from * volume as f32;
    }
    a
}

/// How strong a sound is: the average over its loudest 30 ms. A long and a short sound can have the same peak, but the ear
/// hears this number.
pub fn strength(sound: &[f32], rate: f64) -> f64 {
    let window = (0.03 * rate) as usize;
    let sums = sound.chunks(window / 3).map(|c| c.iter().map(|x| f64::from(x * x)).sum::<f64>()).collect::<Vec<_>>();
    let best = sums.windows(3).map(|w| w.iter().sum()).fold(sums.iter().sum::<f64>().min(sums[0]), f64::max);
    (best / window as f64).sqrt()
}

/// Goes round and round at a pitch. The saw and the square have rounded corners, so that they don't whistle.
pub struct Wave {
    turn: f64,
    step: f64,
}

impl Wave {
    pub fn new(hz: f64, rate: f64, turn: f64) -> Wave {
        Wave { turn, step: hz / rate }
    }

    pub fn tune(&mut self, hz: f64, rate: f64) {
        self.step = hz / rate;
    }

    fn next(&mut self) -> f64 {
        let now = self.turn;
        self.turn = (now + self.step).fract();
        now
    }

    fn corner(&self, turn: f64) -> f64 {
        if turn < self.step {
            let x = turn / self.step;
            2.0 * x - x * x - 1.0
        } else if turn > 1.0 - self.step {
            let x = (turn - 1.0) / self.step;
            x * x + 2.0 * x + 1.0
        } else {
            0.0
        }
    }

    pub fn sine(&mut self) -> f64 {
        (TAU * self.next()).sin()
    }

    pub fn saw(&mut self) -> f64 {
        let turn = self.next();
        2.0 * turn - 1.0 - self.corner(turn)
    }

    /// `width` is the part of a turn that is high.
    pub fn square(&mut self, width: f64) -> f64 {
        let turn = self.next();
        let other = (turn + 1.0 - width).fract();
        (if turn < width { 1.0 } else { -1.0 }) + self.corner(turn) - self.corner(other)
    }
}

/// A pure tone, by turning a pointer a little for each number. Much faster than a sine, for sounds with many tones.
pub struct Ring {
    now: [f64; 2],
    turn: [f64; 2],
}

impl Ring {
    pub fn new(hz: f64, rate: f64, turn: f64) -> Ring {
        let (a, b) = (TAU * turn, TAU * hz / rate);
        Ring { now: [a.cos(), a.sin()], turn: [b.cos(), b.sin()] }
    }

    pub fn next(&mut self) -> f64 {
        let ([x, y], [a, b]) = (self.now, self.turn);
        self.now = [x * a - y * b, x * b + y * a];
        y
    }
}

/// A filter as in a synthesizer. `q` is how much it rings: 0.7 not at all, 10 a lot.
#[derive(Default, Clone)]
pub struct Filter {
    a: [f64; 3],
    k: f64,
    held: [f64; 2],
}

impl Filter {
    pub fn new(hz: f64, q: f64, rate: f64) -> Filter {
        let mut filter = Filter::default();
        filter.set(hz, q, rate);
        filter
    }

    pub fn set(&mut self, hz: f64, q: f64, rate: f64) {
        let g = (PI * hz.clamp(5.0, 0.45 * rate) / rate).tan();
        self.k = 1.0 / q;
        let first = 1.0 / (1.0 + g * (g + self.k));
        self.a = [first, g * first, g * g * first];
    }

    /// The low, the middle and the high sounds.
    pub fn split(&mut self, x: f64) -> [f64; 3] {
        let rest = x - self.held[1];
        let band = self.a[0] * self.held[0] + self.a[1] * rest;
        let low = self.held[1] + self.a[1] * self.held[0] + self.a[2] * rest;
        self.held = [2.0 * band - self.held[0], 2.0 * low - self.held[1]];
        [low, self.k * band, x - self.k * band - low]
    }

    pub fn low(&mut self, x: f64) -> f64 {
        self.split(x)[0]
    }

    pub fn band(&mut self, x: f64) -> f64 {
        self.split(x)[1]
    }

    pub fn high(&mut self, x: f64) -> f64 {
        self.split(x)[2]
    }
}

/// The pitch of a note on a piano keyboard. 69 is the A of 440 Hz.
pub fn hz(note: i32) -> f64 {
    440.0 * 2_f64.powf(f64::from(note - 69) / 12.0)
}

/// Adds a sound to a mix. `pan` is -1 for left and 1 for right.
pub fn add(to: &mut [Frame], sound: &[f32], at: usize, volume: f64, pan: f64) {
    let (left, right) = ((volume * (1.0 - pan).min(1.0)) as f32, (volume * (1.0 + pan).min(1.0)) as f32);
    for (to, x) in to.iter_mut().skip(at).zip(sound) {
        to[0] += x * left;
        to[1] += x * right;
    }
}

pub fn add_one(to: &mut [f32], sound: &[f32], at: usize, volume: f64) {
    for (to, x) in to.iter_mut().skip(at).zip(sound) {
        *to += x * volume as f32;
    }
}

/// How loud the loud parts are: a peak that a fifth of the half seconds reach.
pub fn loud(frames: &[Frame], rate: f64) -> f32 {
    let mut peaks: Vec<f32> = frames
        .chunks((rate / 2.0) as usize)
        .map(|c| c.iter().fold(0.0_f32, |a, f| a.max(f[0].abs()).max(f[1].abs())))
        .collect();
    peaks.sort_by(f32::total_cmp);
    peaks.get(peaks.len() * 4 / 5).copied().unwrap_or(0.0).max(1e-6)
}
