//! Effects that a studio has. Each world uses its own ones, with its own settings.

use super::tools::{Dice, Filter};
use deck_core::Frame;

/// A sound that repeats itself after a fixed time.
struct Delay {
    held: Vec<f32>,
    at: usize,
    dull: f32,
}

impl Delay {
    fn new(seconds: f64, rate: f64) -> Delay {
        Delay { held: vec![0.0; ((seconds * rate) as usize).max(1)], at: 0, dull: 0.0 }
    }

    fn read(&self) -> f32 {
        self.held[self.at]
    }

    fn write(&mut self, x: f32) {
        self.held[self.at] = x + 1e-18;
        self.at = (self.at + 1) % self.held.len();
    }

    /// `back` is how much of the sound comes again. Each time, it has fewer high sounds.
    fn comb(&mut self, x: f32, back: f32) -> f32 {
        let old = self.read();
        self.dull += 0.6 * (old - self.dull);
        self.write(x + back * self.dull);
        old
    }

    fn smear(&mut self, x: f32) -> f32 {
        let old = self.read();
        self.write(x + 0.5 * old);
        old - 0.5 * x
    }
}

/// A hall made of delays next to each other. Adds itself to `to`.
pub fn hall(to: &mut [Frame], send: &[f32], back: f32, volume: f32, rate: f64) {
    let ms = |list: [f64; 4], more: f64| list.map(|m| Delay::new((m + more) / 1000.0, rate));
    let mut combs = [ms([29.7, 37.1, 41.1, 43.7], 0.0), ms([29.7, 37.1, 41.1, 43.7], 0.52)];
    let mut smears = [[5.0, 1.7], [5.3, 1.9]].map(|l| l.map(|m| Delay::new(m / 1000.0, rate)));
    for (to, x) in to.iter_mut().zip(send) {
        for side in 0..2 {
            let sum = combs[side].iter_mut().map(|c| c.comb(*x, back)).sum::<f32>() / 4.0;
            to[side] += volume * smears[side].iter_mut().fold(sum, |x, s| s.smear(x));
        }
    }
}

/// A plate: four delays that feed each other.
pub fn plate(to: &mut [Frame], send: &[f32], back: f32, volume: f32, rate: f64) {
    let mut lines = [13.3, 23.9, 31.7, 53.9].map(|m| Delay::new(m / 1000.0, rate));
    let mut dull = [0.0_f32; 4];
    for (to, x) in to.iter_mut().zip(send) {
        for (dull, line) in dull.iter_mut().zip(&lines) {
            *dull += 0.45 * (line.read() - *dull);
        }
        let [a, b, c, d] = dull;
        let mixed = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for (line, mixed) in lines.iter_mut().zip(mixed) {
            line.write(x + back * 0.5 * mixed);
        }
        to[0] += volume * (a - c);
        to[1] += volume * (b - d);
    }
}

/// Echoes that jump from side to side.
pub fn echo(to: &mut [Frame], send: &[f32], seconds: f64, back: f32, volume: f32, rate: f64) {
    let (mut left, mut right) = (Delay::new(seconds, rate), Delay::new(seconds, rate));
    for (to, x) in to.iter_mut().zip(send) {
        let (a, b) = (left.read(), right.read());
        left.write(x + back * b);
        right.write(a);
        to[0] += volume * a;
        to[1] += volume * b;
    }
}

/// The first echoes of a small room.
pub fn room(frames: &mut [Frame], volume: f32, rate: f64) {
    let places = [(0.0071, 0), (0.0113, 1), (0.0187, 0), (0.0231, 1)].map(|(s, side)| ((s * rate) as usize, side));
    for i in (places[3].0..frames.len()).rev() {
        for (n, (back, side)) in places.iter().enumerate() {
            frames[i][*side] += volume * (0.8_f32).powi(n as i32) * frames[i - back][1 - side];
        }
    }
}

/// Each kick pushes the music down for a moment: a curve that always looks the same.
pub fn duck(music: &mut [Frame], kicks: &[usize], much: f64, seconds: f64, rate: f64) {
    let long = (seconds * rate) as usize;
    let down = 0.002 * rate;
    for (i, start) in kicks.iter().enumerate() {
        let next = kicks.get(i + 1).copied().unwrap_or(usize::MAX);
        let end = (start + long).min(next);
        for (i, frame) in music.iter_mut().skip(*start).take(end - start).enumerate() {
            let part = i as f64;
            let gain = 1.0 - much * (part / down).min(1.0) * (1.0 - (part / long as f64).powf(1.5));
            *frame = frame.map(|x| x * gain as f32);
        }
    }
}

/// A compressor that listens to `key` and turns the frames down. `fast` and `slow` are how many seconds it needs to turn
/// down and up again.
pub fn squeeze(frames: &mut [Frame], key: impl Fn(usize, Frame) -> f32, set: Squeeze, rate: f64) {
    let speed = |seconds: f64| (1.0 - (-1.0 / (seconds * rate)).exp()) as f32;
    let (fast, slow) = (speed(set.fast), speed(set.slow));
    let mut now = 0.0_f32;
    let mut gain = 1.0;
    for (i, frame) in frames.iter_mut().enumerate() {
        let x = key(i, *frame).abs();
        now += if x > now { fast } else { slow } * (x - now);
        if i % 8 == 0 {
            gain = if now > set.above { (now / set.above).powf(1.0 / set.ratio - 1.0) } else { 1.0 };
        }
        *frame = frame.map(|x| x * gain);
    }
}

#[derive(Clone, Copy)]
pub struct Squeeze {
    pub fast: f64,
    pub slow: f64,
    pub above: f32,
    pub ratio: f32,
}

/// Nothing gets louder than `top`. It turns down at once, and up again slowly.
pub fn limit(frames: &mut [Frame], top: f32, slow: f64, rate: f64) {
    let up = (1.0 / (slow * rate)) as f32;
    let mut gain = 1.0_f32;
    for frame in frames {
        gain += up * (1.0 - gain);
        let peak = frame[0].abs().max(frame[1].abs());
        if peak * gain > top {
            gain = top / peak;
        }
        *frame = frame.map(|x| (x * gain).clamp(-top, top));
    }
}

/// More or fewer high sounds.
pub fn tilt(frames: &mut [Frame], high: f32, rate: f64) {
    for side in 0..2 {
        let mut low = 0.0_f32;
        let speed = (std::f64::consts::TAU * 900.0 / rate) as f32;
        for frame in frames.iter_mut() {
            low += speed * (frame[side] - low);
            frame[side] = low + high * (frame[side] - low);
        }
    }
}

/// Hiss, and the crackle of an old record.
pub fn dirt(frames: &mut [Frame], hiss: f32, crackles: f64, rate: f64, dice: &mut Dice) {
    if hiss == 0.0 && crackles == 0.0 {
        return;
    }
    let mut filter = Filter::new(2500.0, 1.5, rate);
    let part = crackles / rate;
    for frame in frames {
        let bits = dice.bits();
        let noise = [bits as u32, (bits >> 32) as u32].map(|b| b as f32 / u32::MAX as f32 - 0.5);
        let click = if part > 0.0 && dice.chance(part) { dice.between(-0.25, 0.25) } else { 0.0 };
        let click = if part > 0.0 { filter.band(click) as f32 } else { 0.0 };
        *frame = [frame[0] + hiss * noise[0] + click, frame[1] + hiss * noise[1] + click];
    }
}
