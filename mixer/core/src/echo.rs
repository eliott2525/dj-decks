//! The echo, in time with the beat. The rules are 60 to 67 in `mixer/SPEC.md`.
//!
//! It is a memory of 4 seconds and a loop. What comes in is added to 0.6 times what comes out, goes through two filters,
//! and is written down. What comes out is read some time further back. So the sound passes the filters once before the first
//! echo, and once more before each next one.
//!
//! **When it comes.** Both filters answer in the same frame, so echo number k starts exactly k times the asked time after
//! its input. That is how we count: the first frame that isn't 0. What the filters do to the waves after that belongs to
//! the sound of the echo, not to its time.
//!
//! **How loud it is.** The bass filter is a Butterworth high pass of order 2 at 200 Hz, the same edge as the EQ's. With order
//! 1, a kick of 50 Hz would only be 12 dB down in its first echo, and two kicks at the same moment would add up to nearly
//! 2 dB more. With order 2 it is 24 dB, and half a dB. The treble filter is a shelf: 3 dB less far above 5,000 Hz, each time.
//! So the eighth echo has lost 22 dB at 10 kHz. Between 950 and 1,300 Hz both filters together take less than 0.1 dB, even
//! after eight echoes. That is the echo's own band.
//!
//! **It always ends.** Neither filter is louder than 1 at any frequency, so the loop is at most 0.6 at all of them. In a
//! blend it reads two places. Their volumes add up to at most the root of 2, which gives 0.85. What falls below -140 dB is
//! written down as 0. A note at full volume, in the echo's own band, is exactly 0 after 32 echoes. With the longest time
//! that is 128 seconds.
//!
//! **Each moment is read once.** A longer time looks further back, at sound that was already repeated and has died away. So
//! the echo then pauses until its new time is over, and goes on exactly where it stopped. Without this pause, an old track
//! would come back at full volume when somebody turns the time up, long after its echo had ended.

use crate::math::warp;
use crate::mixer::LONGEST_ECHO;
use crate::section::{Section, Tuning};
use crate::{LONGEST_STEP, Wide};

/// How loud each echo is against the one before it: -4.4 dB.
const AGAIN: f64 = 0.6;

/// Under this many Hz, an echo loses its bass.
const BASS: f64 = 200.0;
/// Around this many Hz, the loss of treble begins.
const TREBLE: f64 = 5_000.0;
/// The square root of the volume that the treble keeps each time: -3 dB.
const TREBLE_ROOT: f64 = 0.841_395_141_645_195_1;

/// Below -140 dB, a number is written down as 0. That ends the echo, and is far below what a converter can play.
const QUIET: f64 = 1e-7;
/// No sound of the mixer goes over this. It keeps a damaged number out of the loop.
const MOST: f64 = 1_000.0;

/// How long a blend from one place to another takes, in seconds.
const BLEND: f64 = 0.020;
/// Two places closer than this still sound nearly the same, so their waves add up. See [`Echo::weights`].
const ALIKE: f64 = 0.000_5;

// When a blend may start. In the middle of a blend, two places play at the same time, and some notes are quieter for a
// moment. One blend is not heard. Forty per second would make the echo rough. So a new time waits until it matters:
/// A change of this size or more is a new time. An echo that is 2 ms off is still heard as in time.
const FAR: f64 = 0.002;
/// It counts as soon as it has stood still for this long. A control that jumps needs 30 ms to arrive, and the places on its
/// way are not meant.
const SETTLED: f64 = 0.005;
/// While a hand keeps moving it, it counts after this time.
const MOVING: f64 = 0.050;
/// A smaller change counts when it has stood still for this long. From then on the echo is exact again.
const RESTED: f64 = 0.500;
/// The shortest time between two blends.
const PAUSE: f64 = 0.080;

#[derive(Debug, Clone)]
pub(crate) struct Echo {
    rate: f64,
    /// The last 4 seconds of the loop, after the filters.
    memory: Vec<[f32; 2]>,
    /// Where the next frame goes.
    at: usize,
    /// How many frames back the echo is read: where a blend comes from, and where it goes to. The same when there is none.
    /// 0 before the first step.
    from: usize,
    to: usize,
    /// The frames of this blend that are done. The old place goes away in the first `length` of them. The new one waits for
    /// `wait` frames, until it is where the old one stopped, and then comes in `length` frames.
    done: usize,
    wait: usize,
    length: usize,
    /// The volume of the old place when the blend began: 0 when it began in a pause, else 1.
    open: f64,
    /// How much the two places of this blend sound the same, from 0 to 1.
    alike: f64,
    /// The time that was asked last, and for how many frames it has been the same.
    wanted: usize,
    still: usize,
    /// For how many frames it has been far away from `to`.
    away: usize,
    /// Frames since the last blend.
    since: usize,
    bass: Section,
    bass_tuning: Tuning,
    treble: Section,
    treble_tuning: Tuning,
}

const DAMP: f64 = std::f64::consts::SQRT_2;

fn clean(n: f64) -> f64 {
    if n.is_nan() { 0.0 } else { n.clamp(-MOST, MOST) }
}

/// What is written down. Too quiet becomes 0, so the loop never works with tiny numbers.
fn keep(n: f64) -> f32 {
    if n.abs() < QUIET { 0.0 } else { n as f32 }
}

impl Echo {
    /// Reserves all of its memory, for the longest time and this rate.
    pub(crate) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        let length = (BLEND * rate) as usize;
        Self {
            rate,
            memory: vec![[0.0; 2]; (LONGEST_ECHO * rate) as usize],
            at: 0,
            from: 0,
            to: 0,
            done: length,
            wait: 0,
            length,
            open: 1.0,
            alike: 0.0,
            wanted: 0,
            still: 0,
            away: 0,
            since: (PAUSE * rate) as usize,
            bass: Section::default(),
            bass_tuning: Tuning::new(warp(BASS, rate), DAMP),
            treble: Section::default(),
            treble_tuning: Tuning::new(warp(TREBLE, rate), DAMP),
        }
    }

    /// Starts a step of `frames` frames. `seconds` is the time between two echoes, up to [`crate::mixer::LONGEST_ECHO`].
    pub(crate) fn step(&mut self, seconds: f64, frames: usize) {
        self.bass.rest();
        self.treble.rest();
        // Something that isn't a number changes nothing. A step is never longer than the time, so `run` can read all of its
        // frames before it writes one.
        if !seconds.is_nan() {
            let wanted = (seconds * self.rate).round().clamp(LONGEST_STEP as f64, self.memory.len() as f64) as usize;
            self.still = if wanted == self.wanted { self.still.saturating_add(frames) } else { 0 };
            self.wanted = wanted;
        }
        if self.to == 0 {
            // Nothing has sounded yet, so there is nothing to blend.
            (self.from, self.to) = (self.wanted, self.wanted);
        }
        // A new blend can start when the last one has ended, or in its pause, when nothing is heard.
        let ended = self.done >= self.wait + self.length;
        if ended {
            self.from = self.to;
        } else if self.done < self.length || self.done > self.wait {
            return;
        }
        self.since = self.since.saturating_add(frames);
        let long = |frames: usize, seconds: f64| frames as f64 >= seconds * self.rate;
        let change = self.wanted.abs_diff(self.to);
        let far = long(change, FAR);
        self.away = if far { self.away.saturating_add(frames) } else { 0 };
        let counts = if far {
            long(self.still, SETTLED) || long(self.away, MOVING)
        } else {
            change > 0 && long(self.still, RESTED)
        };
        if counts && long(self.since, PAUSE) {
            // How far back the first frame is that wasn't read yet.
            let unread = self.to.saturating_sub(self.wait.saturating_sub(self.done));
            // A tempo that falls slowly looks a few frames further back, again and again. A pause each time would make the echo
            // waver. So up to the length of a blend may be read twice.
            let again = self.wanted.saturating_sub(unread);
            self.wait = if again > self.length { again } else { 0 };
            self.open = if ended { 1.0 } else { 0.0 };
            (self.from, self.to) = (self.to, self.wanted);
            self.alike = (1.0 - change as f64 / (ALIKE * self.rate)).max(0.0);
            (self.done, self.away, self.since) = (0, 0, 0);
        }
    }

    /// Takes what goes into the echo and leaves only the echoes in its place, without the sound itself.
    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        for piece in sound.chunks_mut(LONGEST_STEP) {
            self.piece(piece);
        }
    }

    fn piece(&mut self, sound: &mut [Wide]) {
        let (mut old, mut new, mut loops) =
            ([[0.0f32; 2]; LONGEST_STEP], [[0.0f32; 2]; LONGEST_STEP], [[0.0f32; 2]; LONGEST_STEP]);
        let n = sound.len();
        self.read(self.from, old.get_mut(..n).unwrap_or_default());
        self.read(self.to, new.get_mut(..n).unwrap_or_default());
        // The volumes of the shelf, as in the EQ: of the sound itself, of what is around the edge, and of what is under it.
        const DRY: f64 = TREBLE_ROOT * TREBLE_ROOT;
        const AROUND: f64 = DAMP * TREBLE_ROOT * (1.0 - TREBLE_ROOT);
        const UNDER: f64 = 1.0 - DRY;
        for (((x, o), w), kept) in sound.iter_mut().zip(&old).zip(&new).zip(&mut loops) {
            // Outside of a blend this gives exactly 0 and 1. It is calculated all the same, so each block takes as long.
            let part = |frames: usize| frames.min(self.length) as f64 / self.length as f64;
            let (gone, come) = (part(self.done), part(self.done.saturating_sub(self.wait)));
            let (a, b) = Self::weights(gone, come, self.open, self.alike);
            self.done = (self.done + 1).min(self.wait + self.length);
            let echo = [f64::from(o[0]) * a + f64::from(w[0]) * b, f64::from(o[1]) * a + f64::from(w[1]) * b];
            // What is heard in a blend is also what is repeated.
            let s = [clean(x[0]) + AGAIN * echo[0], clean(x[1]) + AGAIN * echo[1]];
            let (around, under) = self.bass.take(s, self.bass_tuning);
            let s = [s[0] - DAMP * around[0] - under[0], s[1] - DAMP * around[1] - under[1]];
            let (around, under) = self.treble.take(s, self.treble_tuning);
            *kept = [
                keep(s[0] * DRY + around[0] * AROUND + under[0] * UNDER),
                keep(s[1] * DRY + around[1] * AROUND + under[1] * UNDER),
            ];
            *x = echo;
        }
        self.write(loops.get(..n).unwrap_or_default());
    }

    /// The volumes of the old and the new place, when a part `gone` of the old one's way out is done, and a part `come` of
    /// the new one's way in.
    ///
    /// Two places with different sound need volumes whose squares add up to 1. Two places with the same sound need volumes
    /// that add up to 1 themselves. This does both, and what is in between. The way from 0 to 1 starts and ends without a
    /// corner, also in its bend, because a corner is a click.
    #[inline(always)]
    fn weights(gone: f64, come: f64, open: f64, alike: f64) -> (f64, f64) {
        let way = |t: f64| t * t * t * (10.0 - t * (15.0 - 6.0 * t));
        let (old, new) = (open * (1.0 - way(gone)), way(come));
        let power = old * old + new * new + 2.0 * old * new * alike;
        // In a pause both are 0.
        let even = if power > 0.0 { (old + new) / power.sqrt() } else { 0.0 };
        (old * even, new * even)
    }

    /// Copies the frames from `back` frames ago on.
    fn read(&self, back: usize, out: &mut [[f32; 2]]) {
        let start = if back <= self.at { self.at - back } else { (self.at + self.memory.len()).saturating_sub(back) };
        let until_the_end = self.memory.iter().skip(start);
        for (o, m) in out.iter_mut().zip(until_the_end.chain(&self.memory)) {
            *o = *m;
        }
    }

    /// Writes these frames down as the newest ones.
    fn write(&mut self, frames: &[[f32; 2]]) {
        let room = self.memory.len().saturating_sub(self.at).min(frames.len());
        let (first, second) = frames.split_at(room);
        for (m, f) in self.memory.iter_mut().skip(self.at).zip(first) {
            *m = *f;
        }
        for (m, f) in self.memory.iter_mut().zip(second) {
            *m = *f;
        }
        self.at += frames.len();
        if self.at >= self.memory.len() {
            self.at -= self.memory.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step_frames;
    use std::f64::consts::TAU;

    /// The echoes of a sound. `time` gives the seconds between two echoes at each moment, also in seconds.
    fn play(e: &mut Echo, time: impl Fn(f64) -> f64, sound: impl Fn(usize) -> f64, frames: usize) -> Vec<f64> {
        let n = step_frames(e.rate as u32);
        let mut out = Vec::with_capacity(frames);
        while out.len() < frames {
            let from = out.len();
            e.step(time(from as f64 / e.rate), n);
            let mut block: Vec<Wide> = (from..from + n).map(|i| [sound(i), -sound(i)]).collect();
            e.run(&mut block);
            assert!(block.iter().all(|x| x[0] == -x[1]));
            out.extend(block.iter().map(|x| x[0]));
        }
        out
    }

    fn noise(i: usize) -> f64 {
        let x = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    fn db(x: f64) -> f64 {
        20.0 * x.max(1e-30).log10()
    }

    /// How loud a frequency is in the answer to an impulse, in dB.
    fn level(answer: &[f64], hz: f64, rate: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in answer.iter().enumerate() {
            let (sin, cos) = (i as f64 * TAU * hz / rate).sin_cos();
            (re, im) = (re + x * cos, im + x * sin);
        }
        db((re * re + im * im).sqrt())
    }

    /// What the two filters do in one round, from the formulas of the filters without a rate, in dB.
    fn round(hz: f64, rate: f64) -> f64 {
        let r4 = |edge: f64| (warp(hz, rate) / warp(edge, rate)).powi(4);
        let (bass, treble) = (r4(BASS), r4(TREBLE));
        10.0 * (bass / (1.0 + bass)).log10() + 10.0 * ((1.0 + TREBLE_ROOT.powi(4) * treble) / (1.0 + treble)).log10()
    }

    #[test]
    fn each_echo_comes_in_its_frame_and_with_its_volume() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let r = f64::from(rate);
            for seconds in [0.015, 0.123_457, 0.25] {
                let d = (seconds * r).round() as usize;
                let first = 1_000;
                let out = play(&mut Echo::new(rate), |_| seconds, |i| f64::from(i == first), first + 9 * d);
                assert!(out[..first + d].iter().all(|&x| x == 0.0));
                // At 15 ms an echo has not ended when the next one starts, so there only the first arrival is judged.
                assert!(out[first + d].abs() > 0.5, "at {rate}");
                if seconds < 0.1 {
                    continue;
                }
                for k in 1..=8 {
                    let echo = &out[first + k * d - 50..first + (k + 1) * d - 50];
                    // Before its frame there is only the end of the last one, far below.
                    let most = echo.iter().fold(0.0f64, |m, x| m.max(x.abs()));
                    assert!(echo[..50].iter().all(|x| x.abs() < 1e-4 * most), "echo {k} at {rate} is early");
                    assert!(echo[50].abs() > 0.5 * most, "echo {k} at {rate} is late");
                    let expected = -4.436_975 * (k - 1) as f64;
                    let own = level(echo, 1_000.0, r) - expected;
                    assert!(own.abs() < 0.1, "echo {k} at {rate}: {own} dB");
                    for hz in [100.0, 400.0, 1_300.0, 5_000.0, 10_000.0, 18_000.0] {
                        // Further down, the numbers that were written as 0 are missing.
                        if expected + k as f64 * round(hz, r) < -60.0 {
                            continue;
                        }
                        let off = level(echo, hz, r) - expected - k as f64 * round(hz, r);
                        assert!(off.abs() < 0.1, "echo {k} at {rate}, {hz} Hz: {off} dB");
                    }
                }
            }
        }
    }

    #[test]
    fn the_loop_is_below_one_at_every_frequency() {
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut hz = 1.0;
            while hz < 0.489 * rate {
                assert!(round(hz, rate) <= 1e-12, "{hz} Hz at {rate}");
                hz *= 1.01;
            }
            // The echo's own band.
            assert!(8.0 * round(950.0, rate) > -0.1 && 8.0 * round(1_300.0, rate) > -0.1);
            assert!(8.0 * round(10_000.0, rate) < -20.0);
        }
        for i in 0..=1_000 {
            for alike in [0.0, 0.3, 1.0] {
                let (a, b) = Echo::weights(f64::from(i) / 1_000.0, f64::from(i) / 1_000.0, 1.0, alike);
                assert!(a >= 0.0 && b >= 0.0 && AGAIN * (a + b) < 0.8486);
                assert!((a * a + b * b + 2.0 * alike * a * b - 1.0).abs() < 1e-14);
            }
        }
        assert_eq!(Echo::weights(0.0, 0.0, 1.0, 0.0), (1.0, 0.0));
        assert_eq!(Echo::weights(1.0, 1.0, 1.0, 0.0), (0.0, 1.0));
        // In a pause.
        assert_eq!(Echo::weights(1.0, 0.0, 1.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn the_size_of_a_piece_changes_no_bit() {
        for rate in [44_100, 96_000, 192_000] {
            let n = step_frames(rate);
            let (mut whole, mut cut) = (Echo::new(rate), Echo::new(rate));
            let mut frame = 0;
            for step in 0..rate as usize * 2 / n {
                let seconds = [0.1, 0.017, 0.3, 0.301][step * n * 5 / rate as usize % 4];
                let sound: Vec<Wide> = (0..n).map(|i| [noise(frame + i), noise(frame + i + 7)]).collect();
                let (mut a, mut b) = (sound.clone(), sound);
                whole.step(seconds, n);
                whole.run(&mut a);
                cut.step(seconds, n);
                let mut rest = &mut b[..];
                let mut size = step;
                while !rest.is_empty() {
                    size = (size * 5 + 3) % 17;
                    let (piece, later) = rest.split_at_mut((size + 1).min(rest.len()));
                    cut.run(piece);
                    rest = later;
                }
                assert_eq!(a, b, "step {step} at {rate}");
                frame += n;
            }
        }
    }

    /// The loudest thing above 3 kHz after `from` seconds, against full volume, in dB. Eight poles take the note away.
    fn clicks(out: &[f64], from: f64, rate: f64) -> f64 {
        let t = Tuning::new(warp(3_000.0, rate), DAMP);
        let mut sections = [Section::default(); 4];
        let mut most = 0.0f64;
        for (i, &x) in out.iter().enumerate() {
            let mut x = [x; 2];
            for s in &mut sections {
                let (around, under) = s.take(x, t);
                x = [0, 1].map(|c| x[c] - DAMP * around[c] - under[c]);
            }
            if i as f64 > from * rate {
                most = most.max(x[0].abs());
            }
        }
        db(most)
    }

    /// 400 Hz: an octave above the bass cut, so nearly all of it is in the echo, and three octaves under the 3 kHz where we
    /// look for clicks.
    fn note(rate: f64) -> impl Fn(usize) -> f64 {
        move |i| {
            let t = i as f64 / rate;
            (t * TAU * 400.0).sin() * crate::math::soft(t / 0.2)
        }
    }

    #[test]
    fn a_new_time_never_clicks() {
        for rate in [44_100, 48_000, 192_000] {
            let r = f64::from(rate);
            let frames = rate as usize * 2;
            let jump = |to: f64| move |t: f64| if t < 1.0 { 0.25 } else { to };
            for to in [0.015, 0.125, 0.248_7, 0.250_2, 0.251_25, 0.253_75, 0.5] {
                let loud = clicks(&play(&mut Echo::new(rate), jump(to), note(r), frames), 0.7, r);
                assert!(loud < -80.0, "to {to} s at {rate}: {loud} dB");
            }
            // Half a beat, while a hand moves the tempo by 0.2, by 2 and by 20 BPM per second.
            for speed in [0.2, 2.0, 20.0, -0.2, -2.0, -20.0] {
                let creep = |t: f64| 30.0 / (120.0 + speed * (t - 0.5).max(0.0));
                let loud = clicks(&play(&mut Echo::new(rate), creep, note(r), 2 * frames), 0.7, r);
                assert!(loud < -80.0, "{speed} BPM per second at {rate}: {loud} dB");
            }
        }
        // The measure can fail: this echo jumps from place to place without a blend.
        let mut broken = Echo::new(48_000);
        (broken.length, broken.done) = (1, 1);
        let loud = clicks(
            &play(&mut broken, |t| if t < 1.0 { 0.25 } else { 0.253_75 }, note(48_000.0), 96_000),
            0.7,
            48_000.0,
        );
        assert!(loud > -40.0, "{loud} dB");
    }

    #[test]
    fn a_new_time_is_exact_soon_and_blends_stay_rare() {
        let r = 48_000.0;
        // A jump: 5 ms to be sure, and 20 ms of blend. To a longer time, the pause comes on top.
        let mut e = Echo::new(48_000);
        play(&mut e, |_| 0.5, noise, 24_000);
        play(&mut e, |_| 0.25, noise, 1_300);
        assert_eq!((e.from, e.to, e.done), (12_000, 12_000, e.length));
        play(&mut e, |_| 0.5, noise, 17_200);
        assert_eq!((e.from, e.to, e.done), (24_000, 24_000, 12_000 + e.length));
        // During a blend the next times wait, and only the last one counts.
        play(&mut e, |_| 0.25, noise, 8_000);
        play(&mut e, |t| if t < 0.003 { 0.3 } else { 0.4 }, noise, 800);
        play(&mut e, |_| 0.35, noise, 6_000);
        assert_eq!(e.to, 16_800);
        // One frame more: it waits for half a second.
        play(&mut e, |_| 16_801.0 / r, noise, 23_000);
        assert_eq!(e.to, 16_800);
        play(&mut e, |_| 16_801.0 / r, noise, 3_000);
        assert_eq!(e.from, 16_801);
        // A tempo that moves all the time.
        for (speed, most) in [(0.05, 1), (0.2, 2), (2.0, 21), (20.0, 60)] {
            let mut e = Echo::new(48_000);
            let (mut blends, mut last, mut off) = (0, 12_000, 0);
            for step in 0..5 * 3_000 {
                let t = step as f64 / 3_000.0;
                e.step(30.0 / (120.0 + speed * t), 16);
                e.run(&mut [[0.1; 2]; 16]);
                blends += usize::from(e.to != last);
                last = e.to;
                off = off.max(e.wanted.abs_diff(e.to));
            }
            assert!(blends <= most, "{speed}: {blends}");
        }
    }

    #[test]
    fn a_blend_keeps_the_volume() {
        // Noise, with the loop as it is. The volume in pieces of 10 ms, over many blends, against no blend at all.
        let rate = 48_000;
        let volume = |time: &dyn Fn(f64) -> f64| {
            let out = play(&mut Echo::new(rate), time, noise, 8 * 48_000);
            let pieces: Vec<f64> =
                out[96_000..].chunks(480).map(|c| (c.iter().map(|x| x * x).sum::<f64>() / 480.0).sqrt()).collect();
            let mean = pieces.iter().sum::<f64>() / pieces.len() as f64;
            let spread = (pieces.iter().map(|p| (p - mean).powi(2)).sum::<f64>() / pieces.len() as f64).sqrt();
            (db(mean), spread / mean)
        };
        let (still, still_spread) = volume(&|_| 0.25);
        for speed in [0.2, 2.0, 20.0, -0.2, -2.0, -5.0] {
            let (moving, spread) = volume(&|t| 30.0 / (100.0 + speed * t));
            let off = moving - still;
            assert!(off.abs() < 0.5 && spread < 1.3 * still_spread, "{speed}: {off} dB, {spread}, {still_spread}");
        }
    }

    #[test]
    fn the_loudest_input_never_makes_it_grow() {
        let rate = 44_100;
        // Far louder than two channels at +18 dB, at the frequencies and times where all echoes add up, and with a time that
        // jumps for ever.
        let loud = |i: usize| 100.0 * (i as f64 * TAU * 1_000.0 / f64::from(rate)).sin().signum();
        for (name, time) in [
            ("still", (|_| 0.05) as fn(f64) -> f64),
            ("jumps", |t| 0.015 + 0.3 * noise((t * 9.0) as usize).abs()),
            ("longer", |t| 0.02 + (t * 0.99) % 3.9),
        ] {
            let mut e = Echo::new(rate);
            let out = play(&mut e, time, loud, rate as usize * 60);
            let most = |s: &[f64]| s.iter().fold(0.0f64, |m, x| m.max(x.abs()));
            let parts: Vec<f64> = out.chunks(rate as usize * 10).map(most).collect();
            // 2.5 times the input is where all echoes add up. The filters make single peaks of this sound higher.
            assert!(parts.iter().all(|&p| p < 500.0), "{name}: {parts:?}");
            // Then nothing more comes in.
            play(&mut e, time, |_| 0.0, rate as usize * 60);
            let end = most(&play(&mut e, time, |_| 0.0, rate as usize));
            assert!(end < 0.01, "{name} ends at {end}");
        }
    }

    #[test]
    fn it_ends_in_exact_silence() {
        let rate = 44_100;
        for (seconds, most) in [(0.25, 9.0), (4.0, 132.0)] {
            let mut e = Echo::new(rate);
            let r = f64::from(rate);
            // The worst case: a note at full volume in the echo's own band, for as long as the memory is.
            let out = play(
                &mut e,
                |_| seconds,
                |i| if i < 176_400 { (i as f64 * TAU * 1_060.0 / r).sin() } else { 0.0 },
                ((most + 8.0) * r) as usize,
            );
            let last = out.iter().rposition(|&x| x != 0.0).unwrap();
            let after = (last as f64 - 176_400.0) / r;
            assert!(after < most, "{after}");
            let memory = e.memory.iter().flatten().all(|&x| x == 0.0);
            assert!(
                memory && [e.bass, e.treble].iter().all(|s| format!("{s:?}") == format!("{:?}", Section::default()))
            );
        }
    }

    #[test]
    fn nothing_in_gives_nothing_out() {
        let out = play(&mut Echo::new(48_000), |t| 0.015 + t, |_| 0.0, 48_000 * 5);
        assert!(out.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn damaged_numbers_stay_harmless() {
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, 5e-324, -0.0, 0.0];
        for rate in [44_100, 192_000] {
            let mut e = Echo::new(rate);
            for n in 0..20_000usize {
                e.step(bad[n / 7 % 8], 64);
                let mut sound: [Wide; 64] = std::array::from_fn(|i| [bad[(n + i) % 8], bad[(n * i) % 8]]);
                e.run(&mut sound);
                assert!(sound.iter().flatten().all(|x| x.abs() < 1e5));
            }
            e.run(&mut []);
            e.run(&mut vec![[f64::NAN; 2]; 1_000]);
        }
    }
    #[test]
    fn what_has_died_away_never_comes_back() {
        for rate in [44_100, 96_000] {
            let r = f64::from(rate);
            // A second of noise with short echoes. Two seconds later they have ended, and then the time moves.
            let time = |t: f64| match t {
                t if t < 3.0 => 0.03,
                t if t < 3.3 => 4.0,
                t if t < 3.5 => 0.25,
                t if t < 6.0 => 1.0 + 0.5 * (t * 3.0).sin(),
                t if t < 6.4 => 0.03,
                _ => 2.0,
            };
            let out =
                play(&mut Echo::new(rate), time, |i| if (i as f64) < r { noise(i) } else { 0.0 }, 12 * rate as usize);
            let quiet = 3 * rate as usize;
            assert!(out[..quiet].iter().any(|x| x.abs() > 0.5));
            assert!(out[quiet..].iter().all(|&x| x == 0.0), "at {rate}");
        }
    }

    #[test]
    fn a_longer_time_pauses_and_then_goes_on() {
        // One impulse at 0.5 s, echoes every 0.2 s. At 0.6 s the time becomes 1 s: the echo of 0.7 s isn't read yet.
        let out =
            play(&mut Echo::new(48_000), |t| if t < 0.6 { 0.2 } else { 1.0 }, |i| f64::from(i == 24_000), 5 * 48_000);
        let mut starts = Vec::new();
        let mut last = 0;
        for (i, x) in out.iter().enumerate().filter(|(_, x)| x.abs() > 0.02) {
            if starts.is_empty() || i > last + 9_600 {
                starts.push((i, x.abs()));
            }
            last = i;
        }
        let at: Vec<usize> = starts.iter().map(|s| s.0).collect();
        assert_eq!(at, [72_000, 120_000, 168_000, 216_000], "{starts:?}");
        assert!(starts.windows(2).all(|w| w[1].1 < 0.7 * w[0].1));
    }

    #[test]
    fn a_new_time_counts_also_in_the_pause() {
        // From short to the longest time, and back 0.3 s later: the echo doesn't stay away for 4 seconds.
        let time = |t: f64| if (1.0..1.3).contains(&t) { 4.0 } else { 0.25 };
        let out = play(&mut Echo::new(48_000), time, noise, 3 * 48_000);
        let loud = |from: f64, to: f64| {
            out[(from * 48e3) as usize..(to * 48e3) as usize].iter().fold(0.0f64, |m, x| m.max(x.abs()))
        };
        assert!(loud(0.5, 1.0) > 0.5);
        assert_eq!(loud(1.05, 1.3), 0.0);
        assert!(loud(1.4, 3.0) > 0.5);
    }
}
