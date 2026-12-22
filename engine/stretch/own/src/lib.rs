//! Key lock with separate phases for held notes and direct playback of attacks.
//!
//! The first version joined pieces where the waves looked alike. On the
//! generated music it missed or repeated two kicks. A chord rarely had
//! one good join for every note. Now the pitches share a long window,
//! but each peak in it gets its own phase (Laroche and Dolson, 1999).
//! Only the middle quarter plays. That keeps the overlap short, so we
//! can finish a blend before a kick and play through the attack unchanged.
#![forbid(unsafe_code)]

use deck_core::{Frame, LOUDEST, QUIETEST, SILENCE, Stretch};
use spectrum::Spectrum;
use std::f64::consts::TAU;

mod spectrum;
#[cfg(test)]
mod tests;

/// Reserve the transform, phases and both halves of the overlap before play.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    Box::new(Grains::new(rate))
}

struct Grains {
    hop: usize,
    fade: Vec<f32>,
    input: Vec<Frame>,
    tail: Vec<Frame>,
    next: Vec<Frame>,
    spectrum: Spectrum,
    first: bool,
    straight: bool,
    offset: isize,
    hold: usize,
}

impl Grains {
    fn new(rate: u32) -> Self {
        // Use 4096 samples at both 44.1 and 48 kHz. We need fine
        // frequency spacing to separate the notes of a low chord.
        let n = 1 << (rate.clamp(8_000, 192_000) * 4096 / 44_100).ilog2();
        let hop = n / 8;
        let fade = (0..hop).map(|i| (0.5 - 0.5 * (TAU * 0.5 * i as f64 / (hop - 1) as f64).cos()) as f32).collect();
        Self {
            hop,
            fade,
            input: vec![SILENCE; n],
            tail: vec![SILENCE; hop],
            next: vec![SILENCE; hop * 2],
            spectrum: Spectrum::new(n),
            first: true,
            straight: true,
            offset: 0,
            hold: 0,
        }
    }
}

impl Stretch for Grains {
    fn hop(&self) -> usize {
        self.hop
    }
    fn reach(&self) -> usize {
        self.input.len() / 2
    }
    fn behind(&self) -> usize {
        self.hop
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {
        self.first = true;
        self.straight = true;
        self.hold = 0;
        self.offset = 0;
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let h = self.hop;
        let r = self.reach();
        if material.len() != self.input.len() || out.len() != h {
            out.fill(SILENCE);
            self.begin();
            return;
        }
        let moved = if self.first { h } else { moved.min(2 * h) };
        let delta = h as isize - moved as isize;
        self.straight &= delta == 0;
        for (dst, src) in self.input.iter_mut().zip(material) {
            *dst = src.map(clean);
        }
        let x = &self.input;
        let mut end = h;
        let attack = onset(x, h);
        let mut direct = self.straight;
        let mut offset = 0;
        // The deck moves by `moved`, while a direct copy advances by
        // one hop. Carry their difference until the attack has passed.
        if self.hold > 0 {
            self.hold -= 1;
            offset = self.offset + delta;
            direct = true;
        } else if let Some(at) = attack.filter(|&t| t <= r + 2 * h) {
            let distance = at as isize - r as isize;
            let shift = -(distance as f64 * delta as f64 / moved.max(1) as f64).round() as isize;
            offset = shift.clamp(-(h as isize) / 2, h as isize / 2);
            // Predict the offset two hops ahead, then fix it near the
            // attack where the actual speed is known. A very short
            // change can click, so keep at least a quarter hop.
            if distance <= (h / 4) as isize {
                end = (h as isize + distance - offset.max(self.offset + delta) - (h / 16) as isize)
                    .clamp((h / 4) as isize, h as isize) as usize;
                self.hold = 2;
            }
            direct = true;
        }
        // Keep analysing during a direct copy. The first notes after
        // the kick start with its phase and time offset.
        self.spectrum.render(x, moved, direct, self.offset, attack.unwrap_or(x.len()), &mut self.next);
        if direct {
            let start = (r - h).saturating_add_signed(offset);
            self.next.copy_from_slice(&x[start..start + 2 * h]);
        }
        if self.first || self.straight {
            out.copy_from_slice(&self.next[..h]);
        } else {
            blend(out, &self.tail, &self.next[..h], &self.fade, end);
        }
        self.tail.copy_from_slice(&self.next[h..]);
        self.first = false;
        self.offset = offset;
    }
}

fn clean(x: f32) -> f32 {
    if x.abs() >= QUIETEST { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 }
}

fn power([l, r]: Frame) -> f32 {
    // Keep squared samples out of the slow subnormal range during fades.
    let l = l * 65_536.0;
    let r = r * 65_536.0;
    l * l + r * r
}

// A bass wave can rise as fast as a kick. It has already done so
// once in the last 30 ms. Look for an increase in the largest rise,
// also in the differences between samples for a click over a bass.
fn onset(x: &[Frame], h: usize) -> Option<usize> {
    let n = h / 16;
    let mut peak = [1e-21_f32; 3];
    let mut prev = x[0];
    let mut last_delta = [0.; 2];
    for (i, block) in x.chunks_exact(n).enumerate() {
        let mut now = [0.; 3];
        for &s in block {
            let delta = [s[0] - prev[0], s[1] - prev[1]];
            now[0] += power(s);
            now[1] += power(delta);
            now[2] += power([delta[0] - last_delta[0], delta[1] - last_delta[1]]);
            prev = s;
            last_delta = delta;
        }
        if i >= 48
            && (now[0] > 3. * peak[0]
                || now[1] > 2.5 * peak[1].max(0.0004 * peak[0])
                || now[2] > 3. * peak[2].max(0.00001 * peak[0]))
        {
            return Some(i * n);
        }
        // The first difference at the edge of the material is unknown.
        if i > 0 {
            for j in 0..3 {
                peak[j] = peak[j].max(now[j]);
            }
        }
    }
    None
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
