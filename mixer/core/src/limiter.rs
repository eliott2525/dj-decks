//! The last thing before each output: no number may leave the mixer louder than a converter can play.
//!
//! Below the ceiling it changes no bit. It only makes the sound 1.5 ms late. In that time it sees a peak come, and turns the
//! volume down in a smooth curve that has arrived when the peak leaves. The rules are 70 to 76 in `mixer/SPEC.md`.

use crate::Wide;
use crate::math::exp;

/// The loudest number that leaves the mixer. It is 1 dB below full volume, because the wave between two numbers can be a
/// little higher than both.
pub const CEILING: f32 = 0.890_625;

/// How far the limiter looks ahead, and so how late the whole mixer is, in milliseconds.
pub const LOOK_AHEAD_MS: f64 = 1.5;

/// How long it stays down after a peak. It is longer than half a wave of 35 Hz, so a held bass note keeps its shape.
const HOLD_MS: f64 = 15.0;
/// How long it takes to come back most of the way.
const RELEASE_MS: f64 = 150.0;

/// 1.0 as a whole number. Sums of whole numbers are exact, so the volume comes back to exactly 1.
const ONE: f64 = 4_294_967_296.0;

/// The average of the last numbers, as their sum.
#[derive(Debug, Clone)]
struct Window {
    last: Box<[u64]>,
    place: usize,
    sum: u64,
}

impl Window {
    fn new(size: usize, full: u64) -> Self {
        Self { last: vec![full; size].into(), place: 0, sum: full * size as u64 }
    }

    #[inline]
    fn take(&mut self, n: u64) -> u64 {
        if let Some(slot) = self.last.get_mut(self.place) {
            self.sum = self.sum + n - *slot;
            *slot = n;
        }
        self.place = if self.place + 1 >= self.last.len() { 0 } else { self.place + 1 };
        self.sum
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Limiter {
    late: Box<[Wide]>,
    place: usize,
    /// The volume that is allowed, before it is smoothed.
    allowed: f64,
    wait: usize,
    hold: usize,
    back: f64,
    windows: [Window; 2],
    size: f64,
    lowest: f64,
}

impl Limiter {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        let look = ((LOOK_AHEAD_MS / 1000.0 * rate).round() as usize).max(2);
        // Two averages behind each other, that together look at one more frame than the delay.
        let (first, second) = (look / 2 + 1, look - look / 2 + 1);
        Self {
            late: vec![[0.0; 2]; look].into(),
            place: 0,
            allowed: 1.0,
            wait: 0,
            hold: look + (HOLD_MS / 1000.0 * rate) as usize,
            back: 1.0 - exp(-1000.0 / (RELEASE_MS * rate)),
            windows: [Window::new(first, ONE as u64), Window::new(second, ONE as u64 * first as u64)],
            size: ONE * (first * second) as f64,
            lowest: 1.0,
        }
    }

    /// How many frames later the sound comes out.
    pub(crate) fn delay(&self) -> usize {
        self.late.len()
    }

    /// Starts a step: the light forgets the last one.
    pub(crate) fn step(&mut self) {
        self.lowest = 1.0;
    }

    /// The lowest volume that it gave in this step. 1 is nothing.
    pub(crate) fn held(&self) -> f32 {
        self.lowest as f32
    }

    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        let ceiling = f64::from(CEILING);
        for x in sound {
            let peak = x[0].abs().max(x[1].abs());
            let need = if peak > ceiling { ceiling / peak } else { 1.0 };
            if need <= self.allowed {
                self.allowed = need;
                self.wait = if need < 1.0 { self.hold } else { 0 };
            } else if self.wait > 0 {
                self.wait -= 1;
            } else {
                self.allowed = (self.allowed + (1.0 - self.allowed) * self.back).min(need);
                if self.allowed > 0.999_999_9 {
                    self.allowed = 1.0_f64.min(need);
                }
            }
            let [first, second] = &mut self.windows;
            // Rounded down, so the volume is never too high.
            let volume = second.take(first.take((self.allowed * ONE) as u64)) as f64 / self.size;
            if let Some(slot) = self.late.get_mut(self.place) {
                std::mem::swap(slot, x);
            }
            self.place = if self.place + 1 >= self.late.len() { 0 } else { self.place + 1 };
            self.lowest = self.lowest.min(volume);
            *x = [(x[0] * volume).clamp(-ceiling, ceiling), (x[1] * volume).clamp(-ceiling, ceiling)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_below_the_ceiling_only_comes_later() {
        let mut l = Limiter::new(48_000);
        let input: Vec<Wide> = (0..5_000).map(|i| [(f64::from(i) * 0.1).sin() * 0.89, 0.1]).collect();
        let mut sound = input.clone();
        l.run(&mut sound);
        let late = l.delay();
        assert_eq!(late, 72);
        assert_eq!(sound[late..], input[..5_000 - late]);
        assert_eq!(l.held(), 1.0);
    }

    #[test]
    fn nothing_gets_over_the_ceiling_and_it_comes_back_exactly() {
        for rate in [44_100, 48_000, 192_000] {
            let mut l = Limiter::new(rate);
            let mut seed = 7u64;
            let mut next = || {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (seed >> 40) as f64 / 8_388_608.0 - 1.0
            };
            let mut sound: Vec<Wide> = (0..rate).map(|i| [next() * 30.0 / f64::from(1 + i % 999), next()]).collect();
            l.run(&mut sound);
            assert!(sound.iter().flatten().all(|x| x.abs() <= f64::from(CEILING)));
            let mut quiet = vec![[0.5, -0.5]; 4 * rate as usize];
            l.run(&mut quiet);
            assert_eq!(quiet.last(), Some(&[0.5, -0.5]));
        }
    }
}
