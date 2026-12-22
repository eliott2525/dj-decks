//! Key lock by joining similar waveforms, with separate rules for attacks and steady notes.
//!
//! On a generated mix at 48 kHz, plain waveform matching missed two kick peaks
//! and put another 627 frames out of time. Finishing the join before the attack
//! kept every peak within 5 frames. Rotating the phase of a steady 440 Hz note
//! cut the worst residual from -4.7 dB to below -120 dB.
//!
//! These are the worst cases over eleven speeds and one moving tempo.
//! Run `cargo test --release -p stretch-own compare -- --ignored --nocapture`.
//! A soft attack under other sounds can still be missed. Chords and voices
//! share one join, so individual notes in them can change phase.
#![forbid(unsafe_code)]

use deck_core::{Frame, LOUDEST, QUIETEST, SILENCE, Stretch};
use std::f64::consts::TAU;

#[cfg(test)]
mod tests;

/// Makes one for a sound card that runs at `rate`. Everything it will ever need is reserved here.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    Box::new(Grains::new(rate))
}

struct Grains {
    hop: usize,
    fade: Vec<f32>,
    input: Vec<Frame>,
    tail: Vec<Frame>,
    next: Vec<Frame>,
    previous: Option<Place>,
    hold: usize,
}

#[derive(Clone, Copy, Default)]
struct Place {
    offset: isize,
    phase: f64,
}

impl Grains {
    fn new(rate: u32) -> Self {
        // Eight milliseconds, in sixteen pieces for the attack detector.
        let hop = 16 * ((rate.clamp(8_000, 192_000) + 1000) / 2000) as usize;
        let fade = (0..hop).map(|i| (0.5 - 0.5 * (TAU * 0.5 * i as f64 / (hop - 1) as f64).cos()) as f32).collect();
        Self {
            hop,
            fade,
            input: vec![SILENCE; 6 * hop],
            tail: vec![SILENCE; hop],
            next: vec![SILENCE; hop * 2],
            previous: None,
            hold: 0,
        }
    }

    // A grain starts one hop before its centre. Blend the first half
    // with the tail left by the last grain. Save its second half for the
    // next call. Both channels always use the same place and weights.
    fn render<const PROTECT: bool>(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let h = self.hop;
        if material.len() != 6 * h || out.len() != h {
            out.fill(SILENCE);
            self.begin();
            return;
        }
        let moved = if self.previous.is_none() { h } else { moved.min(2 * h) };
        let old = self.previous.unwrap_or_default();
        let delta = h as isize - moved as isize;
        let straight = old.offset + delta;
        // An uninterrupted run at normal speed needs no arithmetic on the music.
        if straight == 0 && old.phase == 0.0 && delta == 0 {
            self.previous = Some(Place::default());
            self.hold = self.hold.saturating_sub(1);
            for (dst, src) in out.iter_mut().chain(&mut self.tail).zip(&material[2 * h..]) {
                *dst = src.map(clean);
            }
            return;
        }
        for (dst, src) in self.input.iter_mut().zip(material) {
            *dst = src.map(clean);
        }
        let x = &self.input;
        let middle = &x[2 * h..4 * h];
        let mut place = Place::default();
        let mut end = h;
        // Only the first rise sets the time. The body of a kick can
        // rise again in the next two hops.
        let holding = self.hold > 0 && straight.unsigned_abs() <= 2 * h;
        let attack = if PROTECT && !holding { onset(x, h) } else { None };
        self.hold = self.hold.saturating_sub(1);
        if let Some(at) = attack.filter(|&at| at <= 3 * h + h / 4) {
            // At 'at', the two clocks differ by this many samples. Finish
            // the blend before either copy reaches the attack.
            let distance = at as isize - (3 * h) as isize;
            let shift = -(distance as f64 * delta as f64 / moved.max(1) as f64).round() as isize;
            place.offset = shift.clamp(-(h as isize) / 2, h as isize / 2);
            end =
                (h as isize + distance - straight.max(place.offset) - (h / 16) as isize).clamp(1, h as isize) as usize;
            self.hold = 2;
        } else if holding {
            place.offset = straight;
        } else if PROTECT && let Some((w, k)) = tone(middle) {
            // A whole-sample join can miss the right phase even on a steady
            // note. Two samples k apart also give its cosine.
            let phase = if old.phase == 0.0 { old.offset as f64 * w } else { old.phase };
            place.phase = (phase + delta as f64 * w) % TAU;
            rotate(middle, &mut self.next, w, k, place.phase);
        } else {
            // A join can skip an attack on the way forward, or play one
            // twice on the way back. Limit the search as it approaches.
            let ahead = attack.map_or(2 * h, |at| (at - 3 * h).saturating_sub(h));
            place.offset = if old.phase == 0.0 && straight.unsigned_abs() <= h && straight <= ahead as isize {
                straight
            } else {
                best_join(&self.tail, x, ahead)
            };
        }
        if place.phase == 0.0 {
            // The search stays within two hops of the nominal start.
            let start = (2 * h).saturating_add_signed(place.offset);
            self.next.copy_from_slice(&x[start..start + 2 * h]);
        }
        blend(out, &self.tail, &self.next[..h], &self.fade, end);
        self.tail.copy_from_slice(&self.next[h..]);
        self.previous = Some(place);
    }
}

impl Stretch for Grains {
    fn hop(&self) -> usize {
        self.hop
    }
    fn reach(&self) -> usize {
        3 * self.hop
    }
    fn behind(&self) -> usize {
        self.hop
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {
        self.previous = None;
        self.hold = 0;
    }
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        self.render::<true>(material, moved, out);
    }
}

fn clean(x: f32) -> f32 {
    if x.abs() >= QUIETEST { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 }
}

fn power([l, r]: Frame) -> f32 {
    // Keep squared samples out of the slow subnormal range during fades.
    let l = l * 65536.0;
    let r = r * 65536.0;
    l * l + r * r
}

// Compare half a millisecond with the eight milliseconds before it.
// The difference between neighbours also finds a click over a loud bass.
fn onset(x: &[Frame], h: usize) -> Option<usize> {
    let n = h / 16;
    let mut history = [[0.0; 2]; 16];
    let start = h;
    let mut prev = x[start - 1];
    for (i, block) in x[start..].chunks_exact(n).enumerate() {
        let mut now = [0.0; 2];
        for &s in block {
            now[0] += power(s);
            now[1] += power([s[0] - prev[0], s[1] - prev[1]]);
            prev = s;
        }
        if i >= history.len() {
            let mut sum = [1e-21; 2];
            for v in history {
                sum[0] += v[0];
                sum[1] += v[1];
            }
            if now[0] > sum[0] || now[1] > 1.5 * sum[1] {
                return Some(start + i * n);
            }
        }
        history[i % 16] = now;
    }
    None
}

// On a single sinusoid, x[t-k] + x[t+k] = 2 cos(k w) x[t].
// A longer interval keeps the estimate precise for very low notes.
fn tone(x: &[Frame]) -> Option<(f64, usize)> {
    fn fit(x: &[Frame], k: usize) -> Option<f64> {
        let mut energy = 0.0;
        let mut cross = 0.0;
        let mut total = 0.0;
        for ((a, b), c) in x.iter().zip(&x[k..]).zip(&x[2 * k..]) {
            for i in 0..2 {
                let v = b[i] as f64;
                let mean = 0.5 * (a[i] as f64 + c[i] as f64);
                energy += v * v;
                cross += v * mean;
                total += mean * mean;
            }
        }
        if energy < 1e-32 || total * energy - cross * cross > 1e-7 * energy * energy {
            return None;
        }
        Some((cross / energy).clamp(-1.0, 1.0).acos() / k as f64)
    }
    let w = fit(x, 1)?;
    let k = ((1.5 / w) as usize).clamp(1, x.len() / 4);
    let w = if k > 1 { fit(x, k)? } else { w };
    ((w * k as f64).sin() > 0.1).then_some((w, k))
}

fn rotate(x: &[Frame], out: &mut [Frame], w: f64, k: usize, phase: f64) {
    let h = x.len() / 2;
    let (sin, cos) = (w * k as f64).sin_cos();
    let b = phase.sin() / sin;
    let a = (phase.cos() - b * cos) as f32;
    let c = (phase.cos() + b * cos) as f32;
    let b = b as f32;
    // Use only samples included in the frequency fit. An attack
    // just outside it would otherwise be amplified on a low note.
    for (i, dst) in out.iter_mut().enumerate() {
        for (j, y) in dst.iter_mut().enumerate() {
            *y = if i < h { a * x[i][j] + b * x[i + k][j] } else { c * x[i][j] - b * x[i - k][j] };
        }
    }
}

// Waveform similarity overlap-add (Verhelst and Roelands, 1993).
// Search coarsely, then measure all the samples around the best place.
fn best_join(tail: &[Frame], x: &[Frame], ahead: usize) -> isize {
    let h = tail.len();
    let step = (h / 96).max(1);
    let nominal = 2 * h;
    let limit = nominal + ahead;
    let search = |lo: usize, hi: usize, stride: usize, count: usize| {
        let mut high = f32::NEG_INFINITY;
        let mut best = nominal;
        for start in (lo..=hi).step_by(stride) {
            let mut error = 0.0;
            let mut energy = 1e-21;
            for i in (0..h).step_by(h / count) {
                let a = tail[i];
                let b = x[start + i];
                error += power([a[0] - b[0], a[1] - b[1]]);
                energy += power(a) + power(b);
            }
            let distance = start.abs_diff(nominal) as f32 / h as f32;
            let score = -error / energy - 0.1 * distance * distance;
            if score > high {
                high = score;
                best = start;
            }
        }
        best
    };
    let coarse = search(0, limit, step, 32);
    let fine = search(coarse.saturating_sub(step), (coarse + step).min(limit), 1, h);
    fine as isize - nominal as isize
}

fn blend(out: &mut [Frame], old: &[Frame], new: &[Frame], fade: &[f32], end: usize) {
    // At the middle of a linear blend two unrelated sounds lose 3 dB.
    // Correct only the missing power. Matching sounds need no gain.
    let mut error = 0.0;
    let mut energy = 1e-21;
    for (&a, &b) in old[..end].iter().zip(new) {
        error += power([a[0] - b[0], a[1] - b[1]]);
        energy += power(a) + power(b);
    }
    let loss = (error / energy).min(1.0);
    for i in 0..end {
        let t = fade[i * fade.len() / end];
        let gain = (1.0 - 2.0 * t * (1.0 - t) * loss).sqrt().recip();
        for j in 0..2 {
            out[i][j] = (old[i][j] + t * (new[i][j] - old[i][j])) * gain;
        }
    }
    out[end..].copy_from_slice(&new[end..]);
}
