//! The sounds of the second exam. A song is a list of drums, notes and noises, each at its place in the track. It can be
//! drawn directly on any ride, and that is what a perfect key lock gives: each thing starts where the ride puts it, and
//! keeps its pitch.

use super::super::exam::Dice;
use super::super::{Ride, scatter, smooth};
use crate::measure::fft::Complex;
use deck_core::Frame;
use std::f64::consts::{PI, TAU};

/// Two versions of a song with other numbers here are both perfect: nobody hears the difference.
#[derive(Debug, Clone, Copy, Default)]
pub struct Taste {
    /// The tail of a drum follows the tempo. If not, it keeps its length.
    pub long_tails: bool,
    /// How the partials of notes are turned. 0 is as in the track.
    pub turned: u64,
    /// Which noise is used for breath. 0 is as in the track.
    pub noise: u64,
}

/// A drum: a wave that falls in pitch, a click and a noise, all from one moment on.
#[derive(Debug, Clone, Copy)]
pub struct Drum {
    pub kind: Kind,
    /// Where it starts, in seconds of the track.
    pub at: f64,
    pub level: f64,
    /// How loud it is on the left and on the right.
    pub sides: [f64; 2],
    /// Its pitch at the end and at the start, and how fast it falls, in seconds.
    pub(super) low: f64,
    pub(super) high: f64,
    pub(super) fall: f64,
    /// Level and seconds until it has lost two thirds of it.
    pub(super) body: [f64; 2],
    pub(super) click: [f64; 2],
    pub(super) click_hz: f64,
    pub(super) noise: [f64; 2],
    /// The lowest and highest frequency of the noise.
    pub(super) band: [f64; 2],
    pub(super) seed: u64,
    /// Seconds until it is at full level.
    pub attack: f64,
    /// How far its body is turned at the start, in turns.
    pub turned: f64,
    /// A planted fault: it comes this many seconds of sound too late.
    pub late: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Kick,
    Clap,
    Hat,
    Snare,
    Rim,
}

impl Drum {
    pub fn new(kind: Kind, at: f64, level: f64, dice: &mut Dice) -> Self {
        let none = Self {
            kind,
            at,
            level,
            sides: [1.0; 2],
            low: 100.0,
            high: 100.0,
            fall: 1.0,
            body: [0.0, 0.01],
            click: [0.0, 0.01],
            click_hz: 2000.0,
            noise: [0.0, 0.01],
            band: [1000.0, 8000.0],
            // `scatter` works with any number, and drums must not share a part of their noise.
            seed: (dice.from(0.0, 1e9) as u64) << 20,
            attack: 0.0004,
            turned: 0.0,
            late: 0.0,
        };
        match kind {
            Kind::Kick => {
                let low = dice.hz(44.0, 62.0);
                Self {
                    low,
                    high: low * dice.from(2.5, 5.0),
                    fall: dice.from(0.012, 0.035),
                    body: [0.75, dice.from(0.03, 0.09)],
                    click: [0.3, dice.from(0.001, 0.003)],
                    click_hz: dice.hz(1800.0, 3500.0),
                    ..none
                }
            }
            Kind::Clap => Self {
                noise: [0.4, dice.from(0.02, 0.07)],
                band: [dice.hz(700.0, 1200.0), dice.hz(4000.0, 7000.0)],
                ..none
            },
            Kind::Hat => {
                Self { noise: [0.25, dice.from(0.006, 0.03)], band: [dice.hz(6500.0, 9000.0), 16_000.0], ..none }
            }
            Kind::Snare => {
                let low = dice.hz(170.0, 240.0);
                Self {
                    low,
                    high: 1.4 * low,
                    fall: 0.01,
                    body: [0.25, dice.from(0.02, 0.05)],
                    noise: [0.4, dice.from(0.03, 0.08)],
                    band: [dice.hz(1200.0, 2200.0), dice.hz(8000.0, 12_000.0)],
                    ..none
                }
            }
            Kind::Rim => {
                let low = dice.hz(1300.0, 1900.0);
                Self { low, high: low, body: [0.35, dice.from(0.004, 0.012)], ..none }
            }
        }
    }

    pub fn sides(self, sides: [f64; 2]) -> Self {
        Self { sides, ..self }
    }

    fn draw(&self, out: &mut [Frame], rate: f64, ride: &Ride, taste: Taste) {
        let Some(start) = start(self.at, rate, ride, out.len()) else { return };
        let start = start + self.late * rate;
        let first = start.ceil() as usize;
        // From here on it is 80 dB down.
        let length = 9.2 * self.body[1].max(self.click[1]).max(self.noise[1]) + self.attack;
        let mut turns = self.turned;
        let mut filter = Filter::band(self.band[0], self.band[1], rate);
        // The noise is as loud at any rate and through any filter.
        let noise = self.noise[0] * (0.5 * rate / (self.band[1] - self.band[0])).sqrt();
        for (i, frame) in out.iter_mut().enumerate().skip(first) {
            let sound = (i as f64 - start) / rate;
            let t = if taste.long_tails { ride.place(i as i64) / rate - self.at - self.late } else { sound }.max(0.0);
            if t > length {
                break;
            }
            let fading = |part: [f64; 2]| part[0] * (-t / part[1]).exp();
            let step = if i == first { sound } else { 1.0 / rate };
            turns += step * (self.low + (self.high - self.low) * (-t / self.fall).exp());
            let mut value = fading(self.body) * (TAU * turns).sin();
            value += fading(self.click) * (TAU * self.click_hz * sound).sin();
            if self.noise[0] > 0.0 {
                let hiss = filter.next(scatter(self.seed + (i - first) as u64));
                value += noise * (-t / self.noise[1]).exp() * hiss;
            }
            value *= self.level * smooth(sound / self.attack);
            add(frame, value, self.sides);
        }
    }
}

/// A note with its overtones.
#[derive(Debug, Clone)]
pub struct Note {
    pub at: f64,
    /// How long it is, rises and falls, in seconds of the track.
    pub length: f64,
    pub attack: f64,
    pub release: f64,
    pub hz: f64,
    /// The level of each overtone. The first one is the note itself.
    pub overtones: Vec<f64>,
    pub sides: [f64; 2],
    /// How far right is turned from left, in turns.
    pub wide: f64,
    /// It starts this many cents below its pitch, and arrives after some seconds.
    pub slide: [f64; 2],
    /// Its pitch trembles some times a second, by some cents.
    pub trembles: [f64; 2],
    /// A mouth that opens and closes: the overtones get louder and quieter.
    pub mouth: bool,
    /// A planted fault: how many cents it is off, and when.
    pub off: Off,
    /// A planted fault: its level goes up and down 1.5 times a second, by this part.
    pub wobble: f64,
}

/// A wrong pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Off {
    Never,
    /// By some cents until some seconds after the start.
    Until(f64, f64),
    /// By some cents from some seconds after the start.
    From(f64, f64),
}

impl Note {
    pub fn new(at: f64, length: f64, hz: f64, overtones: Vec<f64>) -> Self {
        Self {
            at,
            length,
            attack: 0.005,
            release: 0.01,
            hz,
            overtones,
            sides: [1.0; 2],
            wide: 0.0,
            slide: [0.0, 0.1],
            trembles: [0.0; 2],
            mouth: false,
            off: Off::Never,
            wobble: 0.0,
        }
    }

    /// How loud it is some seconds of the track after its start, between 0 and 1.
    pub fn volume(&self, t: f64) -> f64 {
        smooth(t / self.attack) * smooth((self.length - t) / self.release)
    }

    /// How many times faster it swings than its pitch says.
    fn faster(&self, t: f64) -> f64 {
        let off = match self.off {
            Off::Until(cents, until) if t < until => cents,
            Off::From(cents, from) if t >= from => cents,
            _ => 0.0,
        };
        let cents = off + self.trembles[1] * (TAU * self.trembles[0] * t).sin() * smooth(t / 0.2)
            - self.slide[0] * (1.0 - smooth(t / self.slide[1]));
        if cents == 0.0 { 1.0 } else { 2.0_f64.powf(cents / 1200.0) }
    }

    /// How loud an overtone is some seconds after the start.
    fn open(&self, hz: f64, t: f64) -> f64 {
        if !self.mouth {
            return 1.0;
        }
        let open = 0.5 - 0.5 * (TAU * t / 0.9).cos();
        let near = |middle: f64, width: f64| 1.0 / (1.0 + ((hz - middle) / width).powi(2));
        0.15 + near(400.0 + 450.0 * open, 250.0) + 0.7 * near(2200.0 - 1000.0 * open, 400.0)
    }

    /// How many turns the note has made at each frame of a ride, from its start on. The first number is that frame.
    pub fn turns(&self, rate: f64, ride: &Ride, frames: usize) -> Option<(usize, Vec<f64>)> {
        let start = start(self.at, rate, ride, frames)?;
        let first = start.ceil() as usize;
        let mut turns = 0.0;
        let mut all = Vec::new();
        for i in first..frames {
            let t = ride.place(i as i64) / rate - self.at;
            if t >= self.length {
                break;
            }
            let step = if i == first { i as f64 - start } else { 1.0 };
            turns += step * self.hz * self.faster(t.max(0.0)) / rate;
            all.push(turns);
        }
        Some((first, all))
    }

    fn draw(&self, out: &mut [Frame], rate: f64, ride: &Ride, taste: Taste, which: u64) {
        let Some((first, turns)) = self.turns(rate, ride, out.len()) else { return };
        let mut dice = Dice::new(taste.turned, 9000 + which);
        // Where each overtone starts on each side, as a cosine and a sine.
        let own: Vec<[Complex; 2]> = (0..self.overtones.len())
            .map(|i| {
                let turned = 0.381 * i as f64 + if taste.turned == 0 { 0.0 } else { dice.from(0.0, 1.0) };
                [turned, turned + self.wide].map(|turns| Complex::new((TAU * turns).cos(), (TAU * turns).sin()))
            })
            .collect();
        let mut levels = self.overtones.clone();
        for (i, (frame, turns)) in out[first..].iter_mut().zip(&turns).enumerate() {
            let t = (ride.place((first + i) as i64) / rate - self.at).max(0.0);
            if self.mouth && i % 32 == 0 {
                for (n, (level, overtone)) in levels.iter_mut().zip(&self.overtones).enumerate() {
                    *level = overtone * self.open((n + 1) as f64 * self.hz, t);
                }
            }
            let volume = self.volume(t) * (1.0 + self.wobble * (TAU * 1.5 * t).sin());
            let (im, re) = (TAU * turns.fract()).sin_cos();
            let once = Complex::new(re, im);
            let mut wave = once;
            let mut sum = [0.0; 2];
            for (level, own) in levels.iter().zip(&own) {
                sum[0] += level * wave.mul(own[0]).im;
                sum[1] += level * wave.mul(own[1]).im;
                wave = wave.mul(once);
            }
            frame[0] += (volume * self.sides[0] * sum[0]) as f32;
            frame[1] += (volume * self.sides[1] * sum[1]) as f32;
        }
    }
}

/// A noise with a start and an end: breath, or an S.
#[derive(Debug, Clone, Copy)]
pub struct Air {
    pub at: f64,
    pub length: f64,
    /// How long it rises and falls, in seconds of the track.
    pub edge: f64,
    pub band: [f64; 2],
    pub level: f64,
    pub sides: [f64; 2],
    pub seed: u64,
    /// It lies over a whole note. If not, it is an S.
    pub breath: bool,
}

impl Air {
    fn draw(&self, out: &mut [Frame], rate: f64, ride: &Ride, taste: Taste) {
        let Some(start) = start(self.at, rate, ride, out.len()) else { return };
        let first = start.ceil() as usize;
        let mut filter = Filter::band(self.band[0], self.band[1], rate);
        let level = self.level * (0.5 * rate / (self.band[1] - self.band[0])).sqrt();
        let seed = (self.seed + 7919 * taste.noise) << 22;
        for (i, frame) in out.iter_mut().enumerate().skip(first) {
            let t = ride.place(i as i64) / rate - self.at;
            if t >= self.length {
                break;
            }
            let volume = level * smooth(t / self.edge) * smooth((self.length - t) / self.edge);
            add(frame, volume * filter.next(scatter(seed + (i - first) as u64)), self.sides);
        }
    }
}

fn add(frame: &mut Frame, value: f64, sides: [f64; 2]) {
    frame[0] += (value * sides[0]) as f32;
    frame[1] += (value * sides[1]) as f32;
}

/// The moment in frames when something sounds that starts at a place in seconds.
fn start(at: f64, rate: f64, ride: &Ride, frames: usize) -> Option<f64> {
    ride.when(at * rate, frames)
}

#[derive(Debug, Clone, Default)]
pub struct Song {
    pub drums: Vec<Drum>,
    pub notes: Vec<Note>,
    pub airs: Vec<Air>,
    /// Where the beats are, in seconds of the track.
    pub beats: Vec<f64>,
    /// Both sides are the same.
    pub mono: bool,
    /// The mix is made this many times louder, and pressed under full level as a modern master is.
    pub master: Option<f64>,
}

impl Song {
    /// The song on a ride.
    pub fn draw(&self, rate: u32, ride: &Ride, frames: usize, taste: Taste) -> Vec<Frame> {
        let mut out = vec![[0.0; 2]; frames];
        let hz = f64::from(rate);
        self.drums.iter().for_each(|drum| drum.draw(&mut out, hz, ride, taste));
        self.notes.iter().zip(0..).for_each(|(note, which)| note.draw(&mut out, hz, ride, taste, which));
        self.airs.iter().for_each(|air| air.draw(&mut out, hz, ride, taste));
        if self.mono {
            out.iter_mut().for_each(|frame| *frame = [(frame[0] + frame[1]) / 2.0; 2]);
        }
        if let Some(louder) = self.master {
            press(&mut out, louder, hz);
        }
        out
    }

    /// The song as the track holds it.
    pub fn track(&self, rate: u32, seconds: f64) -> Vec<Frame> {
        self.draw(rate, &Ride::steady(0.0, 0.0), (seconds * f64::from(rate)) as usize, Taste::default())
    }

    pub fn without_drums(&self) -> Self {
        Self { drums: Vec::new(), ..self.clone() }
    }

    /// The drums alone.
    pub fn only_drums(&self) -> Self {
        Self { drums: self.drums.clone(), ..Self::default() }
    }
}

/// The highest level of a master, just under the largest number that a sound card takes.
const TOP: f64 = 0.97;

/// Makes a mix louder and keeps it under [`TOP`]. It looks 1.5 ms ahead, so it never cuts a wave.
fn press(sound: &mut [Frame], louder: f64, rate: f64) {
    let ahead = (0.0015 * rate) as usize;
    let back = (-1.0 / (0.06 * rate)).exp();
    let wanted: Vec<f64> = sound
        .iter()
        .map(|frame| {
            let peak = louder * f64::from(frame[0].abs().max(frame[1].abs()));
            if peak > TOP { TOP / peak } else { 1.0 }
        })
        .collect();
    // The smallest volume that any of the next frames asks for, which then comes back slowly.
    let mut lowest = vec![1.0_f64; wanted.len()];
    let mut now = 1.0_f64;
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut next = 0;
    for (i, lowest) in lowest.iter_mut().enumerate() {
        while next < wanted.len() && next <= i + ahead {
            while queue.back().is_some_and(|&last| wanted[last] >= wanted[next]) {
                queue.pop_back();
            }
            queue.push_back(next);
            next += 1;
        }
        while queue.front().is_some_and(|&first| first < i) {
            queue.pop_front();
        }
        let need = queue.front().map_or(1.0, |&first| wanted[first]);
        now = need.min(1.0 - (1.0 - now) * back);
        *lowest = now;
    }
    // The mean of the last frames goes down in a straight line and is never above what a peak needs.
    let mut sum = (ahead + 1) as f64;
    for i in 0..sound.len() {
        sum += lowest[i] - if i > ahead { lowest[i - ahead - 1] } else { 1.0 };
        let volume = louder * sum / (ahead + 1) as f64;
        sound[i] = sound[i].map(|side| (f64::from(side) * volume) as f32);
    }
}

/// Takes away what is below and above a band: two filters of the second order, one after the other.
#[derive(Debug, Clone, Copy)]
pub struct Filter {
    parts: [[f64; 5]; 2],
    memory: [[f64; 2]; 2],
}

impl Filter {
    pub fn band(low: f64, high: f64, rate: f64) -> Self {
        let part = |hz: f64, above: bool| {
            let (sin, cos) = (TAU * (hz / rate).min(0.45)).sin_cos();
            let soft = sin * std::f64::consts::FRAC_1_SQRT_2;
            let under = 1.0 + soft;
            let (side, middle) = if above { ((1.0 + cos) / 2.0, -(1.0 + cos)) } else { ((1.0 - cos) / 2.0, 1.0 - cos) };
            [side, middle, side, -2.0 * cos, 1.0 - soft].map(|part| part / under)
        };
        Self { parts: [part(low, true), part(high, false)], memory: [[0.0; 2]; 2] }
    }

    pub fn next(&mut self, mut x: f64) -> f64 {
        for ([b0, b1, b2, a1, a2], memory) in self.parts.iter().zip(&mut self.memory) {
            let y = b0 * x + memory[0];
            *memory = [b1 * x - a1 * y + memory[1], b2 * x - a2 * y];
            x = y;
        }
        x
    }
}

/// A window that is 0 at both ends of `size` numbers.
pub fn window(i: usize, size: usize) -> f64 {
    let s = (PI * (i as f64 + 0.5) / size as f64).sin();
    s * s
}
