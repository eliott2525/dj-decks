//! Key lock with separate phases for held notes and direct playback of attacks.
//!
//! The first version joined pieces where the waves looked alike. On the
//! generated music it missed or repeated two kicks. A chord rarely had
//! one good join for every note. Now the pitches share a long window,
//! but each peak in it gets its own phase (Laroche and Dolson, 1999).
//! Only the middle quarter plays. That keeps the overlap short, so we
//! can finish a blend before a kick. Across that join we keep turning
//! the notes already present, and copy the new sound at normal speed.
//! If a drum takes over the low frequencies in a dense mix,
//! copy it whole. Rotating the bass can otherwise cancel the drum.
#![forbid(unsafe_code)]

use deck_core::{Frame, LOUDEST, QUIETEST, SILENCE, Stretch};
use spectrum::Spectrum;
use std::f64::consts::TAU;

mod fast_card;
mod spectrum;
#[cfg(test)]
mod tests;

/// Reserve the transform, phases and both halves of the overlap before play.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    match rate {
        // At 48 kHz the gap from 20 kHz to Nyquist is twice as wide
        // as at 44.1 kHz, so half as many filter taps suffice.
        192_000.. => Box::new(fast_card::FastCard::<24>::new(4)),
        176_400.. => Box::new(fast_card::FastCard::<48>::new(4)),
        96_000.. => Box::new(fast_card::FastCard::<24>::new(2)),
        88_200.. => Box::new(fast_card::FastCard::<48>::new(2)),
        _ => Box::new(Grains::new(rate)),
    }
}

struct Grains {
    hop: usize,
    fade: Vec<f32>,
    input: Vec<Frame>,
    tail: Vec<Frame>,
    next: Vec<Frame>,
    spectrum: Spectrum,
    mode: spectrum::Mode,
    end: usize,
    spread: f32,
    age: usize,
    after: usize,
    straight: bool,
    offset: isize,
    hold: usize,
    skip: usize,
    // Material frames from the centre to a drum we are copying whole.
    kick: Option<isize>,
}

impl Grains {
    fn new(rate: u32) -> Self {
        // Use 4096 samples at both 44.1 and 48 kHz. We need fine
        // frequency spacing to separate the notes of a low chord.
        let n = 1 << (rate.clamp(8_000, 192_000) * 4096 / 44_100).ilog2();
        Self::with_size(n)
    }

    fn with_size(n: usize) -> Self {
        let hop = n / 8;
        let fade = (0..hop).map(|i| (0.5 - 0.5 * (TAU * 0.5 * i as f64 / (hop - 1) as f64).cos()) as f32).collect();
        Self {
            hop,
            fade,
            input: vec![SILENCE; n],
            tail: vec![SILENCE; hop],
            next: vec![SILENCE; hop * 2],
            spectrum: Spectrum::new(n),
            mode: spectrum::Mode::default(),
            end: 0,
            spread: 0.,
            age: 0,
            after: 0,
            straight: true,
            offset: 0,
            hold: 0,
            skip: 0,
            kick: None,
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
        self.age = 0;
        self.after = 0;
        self.straight = true;
        self.hold = 0;
        self.skip = 0;
        self.kick = None;
        self.offset = 0;
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let h = self.hop;
        if material.len() != self.input.len() || out.len() != h {
            out.fill(SILENCE);
            self.begin();
            return;
        }
        self.analyse(material, moved);
        self.shift();
        self.render(out);
    }
}

impl Grains {
    // At high card rates these three stages run in separate calls.
    fn analyse(&mut self, material: &[Frame], moved: usize) {
        let h = self.hop;
        let r = self.reach();
        let moved = if self.age == 0 { h } else { moved.min(2 * h) };
        let delta = h as isize - moved as isize;
        self.straight &= delta == 0;
        for (dst, src) in self.input.iter_mut().zip(material) {
            *dst = src.map(clean);
        }
        let x = &self.input;
        let mut end = h;
        self.skip = self.skip.saturating_sub(moved);
        // A drum can occupy the same frequencies as the last bass
        // note. Turning those frequencies would also turn the drum
        // and can move part of its body ahead of the attack.
        self.kick = self.kick.map(|d| d - moved as isize).filter(|&d| d >= -(4 * h as isize));
        let continuing = self.kick.is_some();
        if !continuing && !self.straight && self.age > 1 {
            self.kick = kick_in_mix(x, h).map(|t| t as isize - r as isize);
        }
        let attack = if self.kick.is_none() { onset(x, h, self.age == 1, self.skip) } else { None };
        let mut direct = self.straight;
        let mut offset = 0;
        // The deck moves by `moved`, while a direct copy advances by
        // one hop. Carry their difference until the attack has passed.
        // A second attack can claim its own time once there is room
        // for the two copies to crossfade between their leading edges.
        if let Some(distance) = self.kick {
            // Update the predicted position as the tempo moves.
            // Once the hit passes, carry its offset into the tail.
            offset = if continuing && distance + moved as isize <= 0 {
                (self.offset + delta).clamp(-(h as isize), h as isize)
            } else {
                (-(distance as f64 * delta as f64 / moved.max(1) as f64).round() as isize)
                    .clamp(-(h as isize), h as isize)
            };
            self.skip = 0;
            self.after = 0;
            self.hold = 0;
            direct = true;
        } else if self.hold > 0 && attack.is_none_or(|t| t > r + h / 3) {
            self.hold -= 1;
            offset = self.offset + delta;
            direct = true;
        } else if let Some(at) = attack.filter(|&t| t <= r + 2 * h) {
            let distance = at as isize - r as isize;
            let shift = -(distance as f64 * delta as f64 / moved.max(1) as f64).round() as isize;
            // The detector locates a short block. If the cue lies inside
            // it, keep the first sample, even at a slower tempo.
            offset = if self.age == 1 && (distance + moved as isize).unsigned_abs() <= h / 16 {
                delta
            } else {
                shift.clamp(-(h as isize) / 2, h as isize / 2)
            };
            // Predict the offset two hops ahead, then fix it near the
            // attack where the actual speed is known. A very short
            // change can click, so keep at least a quarter hop.
            if self.age > 0 && distance <= (h / 4) as isize {
                end = (h as isize + distance - offset.max(self.offset + delta) - (h / 16) as isize)
                    .clamp((h / 4) as isize, h as isize) as usize;
                self.hold = 2;
                self.skip = at + h;
                // A kick can cover the bass for about a tenth of a
                // second, longer than the part we play directly.
                self.after = 10;
            }
            direct = true;
        }
        // The spectrum follows the shifted audio, so it must measure
        // the distance between the two shifted positions too.
        self.mode = spectrum::Mode {
            moved: moved.saturating_add_signed(offset - self.offset),
            offset,
            reset: self.straight || self.kick.is_some(),
            direct,
            cut: attack.unwrap_or(x.len()),
            after: self.after,
        };
        self.end = end;
        self.offset = offset;
        self.spectrum.analyse(x, self.mode);
    }

    fn shift(&mut self) {
        self.spread = self.spectrum.shift(self.mode);
    }

    fn render(&mut self, out: &mut [Frame]) {
        let h = self.hop;
        self.spectrum.render(&self.input, self.mode, self.spread, &mut self.next);
        self.after = self.after.saturating_sub(1);
        if self.straight || (self.age == 1 && self.mode.direct) {
            out.copy_from_slice(&self.next[..h]);
        } else {
            blend(out, &self.tail, &self.next[..h], &self.fade, self.end);
        }
        self.tail.copy_from_slice(&self.next[h..]);
        self.age = self.age.saturating_add(1);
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
fn onset(x: &[Frame], h: usize, starting: bool, skip: usize) -> Option<usize> {
    let n = h / 16;
    let mut peak = [1e-21_f32; 3];
    let mut recent = [[0.; 3]; 16];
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
        // Several notes can line up to give a steep slope. Require
        // a larger jump in power for these slow changes than for a
        // sharp edge. At a cue the first audible hop can start early.
        let first = if starting { 44 } else { 48 };
        if i >= first.max(skip.div_ceil(n))
            && (now[0] > 6. * peak[0]
                || now[1] > 6. * peak[1].max(0.0004 * peak[0])
                || now[2] > 4. * peak[2].max(0.00001 * peak[0]))
        {
            return Some(i * n);
        }
        // In a roll the previous hit can still own the largest peak
        // of the window. Compare two milliseconds of highs with the
        // ten just before. A single loud noise sample is not enough.
        if i >= first + 2 && (i - 2) * n >= skip {
            let mut high = now[2];
            let mut floor = 0.;
            let mut body = 0_f32;
            for j in 1..=16 {
                let v = recent[(i - j) % 16];
                if j <= 2 {
                    high += v[2];
                } else {
                    floor += v[2];
                    body = body.max(v[0]);
                }
            }
            // After a hit, look for a fresh click above its tail.
            // A vowel can rise by as much as a roll, but has far less
            // energy in the second difference than a burst of noise.
            let click = skip > 0 && high > 5. * floor;
            if (skip > 0 && now[0] > 8. * body.max(1e-21))
                || (high > 0.53 * floor.max(0.00015 * peak[0]) && (click || now[2] > 0.8 * now[1]))
            {
                let edge = (1..=2).rev().find(|&j| recent[(i - j) % 16][2] > 0.14 * floor).unwrap_or(0);
                return Some((i - edge) * n);
            }
        }
        // The first difference at the edge of the material is unknown.
        recent[i % 16] = now;
        if i > 0 {
            for j in 0..3 {
                peak[j] = peak[j].max(now[j]);
            }
        }
    }
    None
}

// Look for a drum rising under other sounds. The ordinary detector
// compares peaks, but in a limited mix the peaks can all be equal.
// Average blocks of about 0.7 ms and smooth twice. The differences
// between these averages favour the body of a kick over a hat or sub.
fn kick_in_mix(x: &[Frame], h: usize) -> Option<usize> {
    let n = h / 16;
    let mut mid = [0.; 128];
    let mut low = [0.; 128];
    for (m, block) in mid.iter_mut().zip(x.chunks_exact(n)) {
        *m = block.iter().map(|s| s[0] + s[1]).sum::<f32>() * (65536. / n as f32);
    }
    for i in 2..126 {
        low[i] = (mid[i - 2] + 2. * mid[i - 1] + 3. * mid[i] + 2. * mid[i + 1] + mid[i + 2]) / 9.;
    }
    let mut energy = [0.; 128];
    for i in 3..125 {
        energy[i] = (low[i + 1] - low[i - 1]).powi(2) + 0.07 * low[i].powi(2);
    }
    // Each candidate needs enough history to check the background
    // and enough sound ahead to check the next ten milliseconds.
    let mut best = 3.2;
    let mut at = 0;
    for i in 53..=106 {
        let before = energy[i - 20..i - 1].iter().sum::<f32>() / 19.;
        let after = energy[i + 1..i + 16].iter().sum::<f32>() / 15.;
        let score = after / (before + 0.03 * after + 1e-18);
        if score > best {
            best = score;
            at = i;
        }
    }
    if at == 0 {
        return None;
    }
    // Look for treble in the difference between the channels on
    // both sides of the preceding 30 ms interval. A single centred
    // click or a chord alone should leave the held notes in place.
    let mut level = 1e-21;
    let mut width = [0.; 2];
    let before = &x[(at - 46) * n..(at - 6) * n];
    let mut last = 0.;
    let mut previous = 0.;
    for (i, &s) in before.iter().enumerate() {
        let side = s[0] - s[1];
        level += power(s);
        if i >= 2 {
            width[usize::from(i >= before.len() / 2)] += power([side - 2. * last + previous, 0.]);
        }
        previous = last;
        last = side;
    }
    // A rise from nearly zero also needs to account for a sizeable
    // share of the sound. Use the click for timing when one is clear.
    let hit = energy[at + 1..at + 16].iter().sum::<f32>() / 15.;
    let after = &x[(at + 1) * n..(at + 16) * n];
    let loud = after.iter().map(|&s| power(s)).sum::<f32>();
    if hit * before.len() as f32 <= 0.2 * level || hit * after.len() as f32 <= 0.4 * loud {
        return None;
    }
    let wide = width[0].min(width[1]) > 0.00005 * level;
    if !wide {
        // The hats may be centred, or the whole mix mono. Then
        // require a stronger drum over a chord with upper harmonics.
        // Leave a bass or a few high notes on their own in phase.
        let prior = energy[at - 46..at - 6].iter().sum::<f32>();
        if hit * (before.len() as f32) < 1.8 * level
            || hit * (after.len() as f32) < 0.95 * loud
            || prior * (n as f32) < 0.1 * level
            || !overtones(before, level)
        {
            return None;
        }
    }
    let click = onset(x, h, false, 0).filter(|k| k.abs_diff(at * n) < h);
    // A very clear rise can mark the start even without a click.
    if wide || best > 7. { Some(click.unwrap_or(at * n)) } else { click }
}

// Look for sustained harmonics in the upper midrange. A few bass
// notes have too little there, and a snare has much more treble.
// Compare the two halves so a fading drum cannot stand in for a chord.
fn overtones(before: &[Frame], level: f32) -> bool {
    let mut body = [0.; 2];
    for (power_mid, half) in body.iter_mut().zip(before.chunks_exact(before.len() / 2)) {
        let mut treble = 0.;
        let mut high = 0.;
        // The longest half contains 20 blocks of 32 frames.
        let mut means = [0.; 80];
        for (mean, group) in means.iter_mut().zip(half.as_chunks::<8>().0) {
            let mid = |i: usize| group[i][0] + group[i][1];
            treble += power([mid(0) - 2. * mid(1) + mid(2), 0.]);
            *mean = group.iter().map(|s| s[0] + s[1]).sum::<f32>() / 8.;
        }
        // Six differences at about 6 kHz suppress the low notes.
        // Two averages and two more differences separate the rest
        // into bands on either side of about 1.5 kHz.
        for w in means[..half.len() / 8].windows(9) {
            let pair = |i: usize| w[i] + w[8 - i];
            *power_mid += power([pair(0) - 4. * pair(1) + 4. * (pair(2) + pair(3)) - 10. * w[4], 0.]);
            high += power([pair(0) - 8. * pair(1) + 28. * pair(2) - 56. * pair(3) + 70. * w[4], 0.]);
        }
        if treble * 8. > 0.001 * level
            || *power_mid * 8. < 0.1 * level
            || high < 0.2 * *power_mid
            || high > 8. * *power_mid
        {
            return false;
        }
    }
    body[0].max(body[1]) < 4. * body[0].min(body[1])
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
