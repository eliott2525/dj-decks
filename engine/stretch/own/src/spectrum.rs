use deck_core::{Frame, SILENCE};
use std::array::from_fn;
use std::f64::consts::TAU;

fn product([a, b]: Frame, [c, d]: Frame) -> Frame {
    [a * c - b * d, a * d + b * c]
}

fn conjugate([x, y]: Frame) -> Frame {
    [x, -y]
}

// Four complex numbers, first the real parts and then the imaginary
// parts, so that one instruction can work on four of them.
type Four = [[f32; 4]; 2];

fn turn([re, im]: Four, [c, s]: Four) -> Four {
    [from_fn(|i| re[i] * c[i] - im[i] * s[i]), from_fn(|i| re[i] * s[i] + im[i] * c[i])]
}

fn sum(a: Four, b: Four) -> Four {
    [from_fn(|i| a[0][i] + b[0][i]), from_fn(|i| a[1][i] + b[1][i])]
}

fn difference(a: Four, b: Four) -> Four {
    [from_fn(|i| a[0][i] - b[0][i]), from_fn(|i| a[1][i] - b[1][i])]
}

// Written out, because the compiler can leave a `map` here as a call.
fn repeat([c, s]: Frame) -> Four {
    [[c; 4], [s; 4]]
}

fn split(x: &[Frame; 4]) -> Four {
    [from_fn(|i| x[i][0]), from_fn(|i| x[i][1])]
}

fn join([re, im]: Four) -> [Frame; 4] {
    from_fn(|i| [re[i], im[i]])
}

// Cooley and Tukey's radix-two FFT. Left and right share one complex transform.
// Conjugating before and after the same transform gives the inverse.
//
// Each stage writes its results to the other buffer, in the order that
// Stockham found. Numbers with the same turn then lie next to each
// other, and the last stage leaves them all in their right place.
// Two stages at a time save half the trips through memory.
struct Transform {
    roots: Vec<Frame>,
    // The three turns of the last two stages, for four bins at a time.
    last: Vec<[Four; 3]>,
    from: Vec<Four>,
    to: Vec<Four>,
}

impl Transform {
    fn new(n: usize) -> Self {
        let roots: Vec<Frame> = (1..n)
            .map(|i| {
                let len = 1 << i.ilog2();
                let a = -TAU * (i - len) as f64 / (2 * len) as f64;
                [a.cos() as f32, a.sin() as f32]
            })
            .collect();
        let q = n / 4;
        let four = |at: usize| split(&from_fn(|i| roots[at - 1 + i]));
        let last = (0..q).step_by(4).map(|k| [four(q + k), four(2 * q + k), four(3 * q + k)]).collect();
        Self { roots, last, from: vec![[[0.; 4]; 2]; q], to: vec![[[0.; 4]; 2]; q] }
    }

    fn run(&mut self, x: &mut [Frame]) {
        self.all_but_two(x);
        let (a, rest) = x.as_chunks_mut::<4>().0.split_at_mut(self.last.len());
        let (b, rest) = rest.split_at_mut(self.last.len());
        let (c, d) = rest.split_at_mut(self.last.len());
        for ((((row, turns), a), b), (c, d)) in
            self.from.as_chunks().0.iter().zip(&self.last).zip(a).zip(b).zip(c.iter_mut().zip(d))
        {
            [*a, *b, *c, *d] = two_stages(columns(row), *turns).map(join);
        }
    }

    // The same, but only the middle quarter of the result.
    fn middle(&mut self, x: &[Frame], out: &mut [Frame]) {
        self.all_but_two(x);
        let half = self.last.len() / 2;
        let rows = self.from.as_chunks().0.iter().zip(&self.last);
        let (early, late) = out.as_chunks_mut::<4>().0.split_at_mut(half);
        for ((row, turns), out) in rows.clone().skip(half).zip(early) {
            *out = join(two_stages(columns(row), *turns)[1]);
        }
        for ((row, turns), out) in rows.zip(late) {
            *out = join(two_stages(columns(row), *turns)[2]);
        }
    }

    // Leave the numbers of the last two stages in `from`.
    fn all_but_two(&mut self, x: &[Frame]) {
        let quarter = x.len() / 4;
        // The first two stages use only quarter turns.
        {
            let x = x.as_chunks::<4>().0;
            let (a, rest) = x.split_at(quarter / 4);
            let (c, rest) = rest.split_at(quarter / 4);
            let (b, d) = rest.split_at(quarter / 4);
            let (to0, rest) = self.from.split_at_mut(quarter / 4);
            let (to1, rest) = rest.split_at_mut(quarter / 4);
            let (to2, to3) = rest.split_at_mut(quarter / 4);
            for (i, (((to0, to1), to2), to3)) in to0.iter_mut().zip(to1).zip(to2).zip(to3).enumerate() {
                let [a, b, c, d] = [&a[i], &b[i], &c[i], &d[i]].map(split);
                let (plus, minus) = (sum(a, b), difference(a, b));
                let even = sum(c, d);
                let odd = [from_fn(|i| c[1][i] - d[1][i]), from_fn(|i| d[0][i] - c[0][i])];
                *to0 = sum(plus, even);
                *to1 = sum(minus, odd);
                *to2 = difference(plus, even);
                *to3 = difference(minus, odd);
            }
        }
        let mut done = 4;
        // An odd number of stages leaves one to do alone.
        if quarter.ilog2() % 2 == 1 {
            let row = self.from.len() / done;
            let (low, high) = self.to.split_at_mut(self.from.len() / 2);
            for (k, from) in self.from.chunks_exact(row).enumerate() {
                let w = repeat(self.roots[done - 1 + k]);
                let (a, b) = from.split_at(row / 2);
                let to = low[k * row / 2..].iter_mut().zip(&mut high[k * row / 2..]);
                for ((&a, &b), (low, high)) in a.iter().zip(b).zip(to) {
                    let b = turn(b, w);
                    *low = sum(a, b);
                    *high = difference(a, b);
                }
            }
            std::mem::swap(&mut self.from, &mut self.to);
            done *= 2;
        }
        while done < quarter {
            let row = self.from.len() / done;
            let part = row / 4;
            let (to0, rest) = self.to.split_at_mut(quarter / 4);
            let (to1, rest) = rest.split_at_mut(quarter / 4);
            let (to2, to3) = rest.split_at_mut(quarter / 4);
            let to = to0.chunks_exact_mut(part).zip(to1.chunks_exact_mut(part));
            let to = to.zip(to2.chunks_exact_mut(part).zip(to3.chunks_exact_mut(part)));
            for (k, (from, ((to0, to1), (to2, to3)))) in self.from.chunks_exact(row).zip(to).enumerate() {
                let turn = |i: usize| repeat(self.roots[i - 1]);
                let turns = [turn(done + k), turn(2 * done + k), turn(3 * done + k)];
                let (a, rest) = from.split_at(part);
                let (b, rest) = rest.split_at(part);
                let (c, d) = rest.split_at(part);
                let from = a.iter().zip(b).zip(c.iter().zip(d));
                let to = to0.iter_mut().zip(to1).zip(to2.iter_mut().zip(to3));
                for (((&a, &b), (&c, &d)), ((to0, to1), (to2, to3))) in from.zip(to) {
                    [*to0, *to1, *to2, *to3] = two_stages([a, b, c, d], turns);
                }
            }
            std::mem::swap(&mut self.from, &mut self.to);
            done *= 4;
        }
    }
}

#[inline(always)]
fn two_stages([a, b, c, d]: [Four; 4], [first, even, odd]: [Four; 3]) -> [Four; 4] {
    let (c, d) = (turn(c, first), turn(d, first));
    let (a, c) = (sum(a, c), difference(a, c));
    let (b, d) = (sum(b, d), difference(b, d));
    let (b, d) = (turn(b, even), turn(d, odd));
    [sum(a, b), sum(c, d), difference(a, b), difference(c, d)]
}

// The first numbers of four rows, then the second ones, and so on.
fn columns(rows: &[Four; 4]) -> [Four; 4] {
    from_fn(|i| [from_fn(|row| rows[row][0][i]), from_fn(|row| rows[row][1][i])])
}

#[derive(Clone, Copy, Default)]
pub(super) struct Mode {
    pub moved: usize,
    pub reset: bool,
    pub direct: bool,
    pub offset: isize,
    pub cut: usize,
    // Hops left while the attack can still hide a pitch.
    pub after: usize,
}

pub(super) struct Spectrum {
    fft: Transform,
    // The Hann window, made louder to keep products of quiet bins out of
    // the subnormal range.
    window: Vec<f32>,
    // Takes the window out again, in the part that we play.
    level: Vec<f32>,
    bins: Vec<Frame>,
    last: Vec<Frame>,
    // The turn of each bin from zero to the middle.
    turns: Vec<Frame>,
    phase: Vec<f64>,
    // Frequency in bins, or zero when there is no clear note to follow.
    pitch: Vec<f32>,
    // The energy of each bin and the one across zero: in this window,
    // and smoothed over time.
    now: Vec<f32>,
    power: Vec<f32>,
    clear: Vec<bool>,
    covered: usize,
    bright: bool,
}

impl Spectrum {
    pub fn new(n: usize) -> Self {
        let window: Vec<f32> = (0..n)
            .map(|i| {
                let a = TAU * i as f64 / n as f64;
                (0.5 - 0.5 * a.cos()) as f32 * Self::SCALE
            })
            .collect();
        let level = window[n / 2 - n / 8..n / 2 + n / 8].iter().map(|w| 1.0 / (w * n as f32)).collect();
        Self {
            fft: Transform::new(n),
            window,
            level,
            bins: vec![SILENCE; n],
            last: vec![SILENCE; n],
            turns: vec![SILENCE; n / 2 + 1],
            phase: vec![0.; n / 2 + 1],
            pitch: vec![0.; n / 2 + 1],
            now: vec![0.; n / 2 + 1],
            power: vec![0.; n / 2 + 1],
            clear: vec![false; n / 2 + 1],
            covered: 0,
            bright: false,
        }
    }

    // Estimate the turn per sample from the same frequency in the previous
    // window. The bin number tells us how many whole turns to include.
    fn advance(&self, k: usize, moved: usize, hop: usize) -> (f64, f64) {
        let n = self.bins.len();
        let dot = |i: usize| product(self.bins[i], conjugate(self.last[i]));
        let a = dot(k);
        let b = dot(n - k);
        let nominal = TAU * k as f64 / n as f64;
        let frequency = |imag: f32, real: f32| {
            if moved == 0 {
                return nominal;
            }
            let measured = (imag as f64).atan2(real as f64);
            let turns = ((nominal * moved as f64 - measured) / TAU).round();
            (measured + TAU * turns) / moved as f64
        };
        let re = a[0] + b[0];
        let im = a[1] - b[1];
        let mut w = frequency(im, re);
        // Near zero each of the two peaks also contributes to the other.
        // Remove that overlap from the phase measurement on both sides.
        if k <= 8 {
            let cross = product(self.bins[k], conjugate(self.last[n - k]))[0]
                + product(self.bins[n - k], conjugate(self.last[k]))[0];
            for _ in 0..2 {
                let d = ((w - nominal) * n as f64 / TAU).clamp(-0.5, 0.5) as f32;
                let v = overlap(k, d);
                w = frequency((1. - v * v) * im, (1. + v * v) * re - 2. * v * cross);
            }
        }
        let phase = (self.phase[k] + w * (hop as f64 - moved as f64)) % TAU;
        (phase, ((w - nominal) * n as f64 / TAU).clamp(-0.5, 0.5))
    }

    // Return the range of peaks that can still change under a drum
    // and the total energy of the incoming grain.
    fn under_attack(&mut self, masked: bool) -> (usize, f32) {
        let n = self.bins.len();
        let mut present = 0.;
        // An isolated low drum can cover even a strong bass. A short
        // burst of treble usually leaves the lower notes clear. Never
        // keep the same estimate through a whole run of attacks.
        self.covered = if masked { self.covered.saturating_add(1) } else { 0 };
        let mut treble = 0.;
        if masked {
            for (k, &p) in self.now[..n / 2].iter().enumerate().skip(1) {
                present += p;
                if k > n / 8 {
                    treble += p;
                }
            }
        }
        // During a single bright burst, only follow the low notes
        // already underneath it (below about 700 Hz). When attacks
        // run together, allow any isolated pitch to be learned again.
        let low = n / 64;
        self.bright = masked
            && (self.bright || (treble > 0.002 * present && self.power[..low].iter().any(|&p| p > 0.01 * present)));
        let limit = if self.covered > 13 {
            n / 2
        } else if self.bright {
            low
        } else {
            0
        };
        if limit > 0 {
            self.clear[limit] = false;
            for k in 1..limit {
                self.clear[k] = self.now[k] > 0.001 * present && self.steady(k);
            }
        }
        (limit, present)
    }

    // Identity phase locking (Laroche and Dolson, 1999). Each peak and its
    // neighbours turn together. Opposite turns at negative frequencies keep
    // the phase difference between left and right intact.
    fn lock(&mut self, hop: usize, moved: usize, direct: bool, after: bool) -> f32 {
        let n = self.bins.len();
        let masked = direct || after;
        energies(&self.bins, &mut self.now);
        let (limit, present) = self.under_attack(masked);
        // Give brief, broad changes little say over the locations
        // of peaks. A narrow, persistent note can change even while
        // there is a drum in every window.
        let smooth = |old: f32, now: f32, weight: f32| {
            let new = old + weight * (now - old);
            if new > 1e-30 { new } else { 0. }
        };
        let weight = if !masked {
            0.45
        } else if direct {
            0.
        } else {
            0.025
        };
        for k in 1..limit {
            let (old, now) = (self.power[k], self.now[k]);
            let note = self.clear[k - 1] || self.clear[k] || self.clear[k + 1] || now < 0.4 * old;
            self.power[k] = smooth(old, now, if note { 0.45 } else { weight });
        }
        if !direct {
            let rest = limit.max(1)..n / 2;
            for (p, &now) in self.power[rest.clone()].iter_mut().zip(&self.now[rest]) {
                *p = smooth(*p, now, weight);
            }
        }
        // Many occupied frequencies give less coherent overlap.
        let mut sum = 0.;
        let mut total = 1e-18;
        for &p in &self.power {
            sum += p.sqrt();
            total += p;
        }
        let spread = sum * sum / (self.power.len() as f32 * total);
        // A sparse peak map during a drum can make individual bins of
        // noise look important. Count all the incoming sound too.
        if limit > 0 {
            total = total.max(present);
        }
        let mut low = None;
        let mut start = 1;
        let mut peak = 1;
        for k in 1..n / 2 {
            if self.power[k] > self.power[peak] {
                peak = k;
            }
            if k + 1 < n / 2 && (self.power[k] > self.power[k - 1] || self.power[k] >= self.power[k + 1]) {
                continue;
            }
            // The drum can hide the pitch of a continuing note. Use
            // its last clean measurement until the attack has passed.
            let pitch = self.pitch[peak] as f64;
            // During a change of note the old and new pitches share
            // a broad peak for a few grains. Keep turning a strong
            // component below the treble instead of restarting it.
            let changing = limit > 0 && peak < n / 64 && self.power[peak] > 0.02 * total && self.similar_power(peak);
            let learn = !masked || changing || (peak < limit && self.clear[peak] && self.held(peak, total));
            let (phase, fraction) = if learn {
                self.advance(peak, moved, hop)
            } else if pitch > 0. {
                let w = TAU * pitch / n as f64;
                let phase = (self.phase[peak] + w * (hop as f64 - moved as f64)) % TAU;
                (phase, pitch - peak as f64)
            } else if direct {
                (0., 0.)
            } else {
                self.advance(peak, moved, hop)
            };
            if learn {
                self.pitch[start..=k].fill(0.);
                if self.held(peak, total) {
                    self.pitch[peak] = (peak as f64 + fraction) as f32;
                }
            }
            let keep = direct
                && (changing
                    || (self.pitch[peak] > 0.
                        && (limit == 0 || self.power[peak] > 0.006 * total)
                        && self.similar_power(peak)));
            let (sin, cos) = phase.sin_cos();
            let rot = [cos as f32, sin as f32];
            self.phase[start..=k].fill(phase);
            // In a direct copy the original sound is added back
            // after the inverse transform. Return only the change
            // to the narrow band around each continuing note.
            self.turns[start..=k].fill(if direct { SILENCE } else { rot });
            if keep {
                self.turns[start.max(peak.saturating_sub(4))..=k.min(peak + 4)].fill([rot[0] - 1., rot[1]]);
            }
            if !direct && start == 1 && peak <= 32 {
                low = Some((peak, fraction as f32, rot, k));
            }
            start = k + 1;
            peak = start;
        }
        std::mem::swap(&mut self.bins, &mut self.last);
        turn_all(&self.last, &self.turns, &mut self.bins);
        // The two bins without an opposite one don't turn.
        for k in [0, n / 2] {
            self.bins[k] = if direct { SILENCE } else { self.last[k] };
        }
        if let Some((peak, fraction, rot, end)) = low {
            self.low_edge(peak, fraction, rot, end);
        }
        spread
    }

    // A held note has a narrow peak above the background, at about
    // the same level as in earlier grains. Ignore faint side lobes.
    fn held(&self, k: usize, total: f32) -> bool {
        let p = self.power[k];
        if p < 0.003 * total || k < 2 || k + 2 >= self.power.len() || self.power[k - 2] + self.power[k + 2] > 0.3 * p {
            return false;
        }
        self.similar_power(k)
    }

    fn steady(&self, k: usize) -> bool {
        if k < 2 || k + 2 >= self.power.len() {
            return false;
        }
        let p = self.now[k];
        let last = energy(&self.last, k);
        p > 0.75 * last && p < 1.33 * last && self.now[k - 2] + self.now[k + 2] < 0.14 * p
    }

    fn similar_power(&self, k: usize) -> bool {
        let p = self.power[k];
        self.now[k] > 0.16 * p && self.now[k] < 6. * p
    }

    // The two halves of a low note overlap across zero frequency.
    // The part that crossed zero needs the opposite turn. With a
    // Hann window its strength j bins from the peak follows
    // W(d+j)/W(d+j-1) = (d+j-2)/(d+j+1), including the centring sign.
    fn low_edge(&mut self, peak: usize, d: f32, rot: Frame, end: usize) {
        let n = self.bins.len();
        let v = overlap(peak, d);
        let unmix = |k: usize| {
            let a = self.last[k];
            let b = self.last[n - k];
            [(a[0] - v * b[0]) / (1. - v * v), (a[1] - v * b[1]) / (1. - v * v)]
        };
        let a = unmix(peak);
        let b = unmix(n - peak);
        let mut ratio = 1.;
        for j in 1..=peak + end.min(32) {
            let at = d + j as f32;
            ratio *= (at - 2.) / (at + 1.);
            if j < peak {
                continue;
            }
            let i = j - peak;
            if i == 0 {
                let r = [rot[0] - 1., rot[1]];
                let l = product(a, r);
                let r = product(b, conjugate(r));
                for c in 0..2 {
                    self.bins[0][c] += ratio * (l[c] + r[c]);
                }
            } else {
                let change = 2. * ratio * rot[1];
                self.bins[i][0] += b[1] * change;
                self.bins[i][1] -= b[0] * change;
                self.bins[n - i][0] -= a[1] * change;
                self.bins[n - i][1] += a[0] * change;
            }
        }
    }

    const SCALE: f32 = 1_048_576.;

    pub fn analyse(&mut self, x: &[Frame], mode: Mode) {
        let n = x.len();
        let h = n / 8;
        let Mode { direct, offset, cut, after, .. } = mode;
        // Where the shifted sound leaves the material there is silence.
        let start = offset.min(0).unsigned_abs().min(n);
        let end = n.saturating_sub(offset.max(0) as usize).max(start);
        self.bins[..start].fill(SILENCE);
        self.bins[end..].fill(SILENCE);
        let sound = &x[start.saturating_add_signed(offset).min(n)..];
        for ((z, s), w) in self.bins[start..end].iter_mut().zip(sound).zip(&self.window[start..end]) {
            *z = [s[0] * w, s[1] * w];
        }
        if !direct {
            // In the first two grains back, the previous click
            // could spread into the tail. Exclude it on the left,
            // just as we exclude upcoming attacks on the right.
            let left_end = if after >= 6 { 3 * h } else { 0 };
            let right_start = if cut < n { cut.saturating_sub(h / 2).max(left_end) } else { n };
            for i in (0..left_end).chain(right_start..n) {
                let left = if after >= 6 { i.saturating_sub(2 * h).min(h) as f32 / h as f32 } else { 1. };
                let right = if cut < n { (cut.saturating_sub(i) as f32 / (h / 2) as f32).min(1.0) } else { 1.0 };
                let taper = left * right;
                self.bins[i] = self.bins[i].map(|v| v * taper);
            }
        }
        self.fft.run(&mut self.bins);
    }

    pub fn shift(&mut self, mode: Mode) -> f32 {
        if mode.reset {
            self.last.copy_from_slice(&self.bins);
            self.covered = 0;
            self.bright = false;
            self.phase.fill(0.);
            self.pitch.fill(0.);
            self.power.fill(0.);
            self.bins.fill(SILENCE);
            0.
        } else {
            self.lock(self.bins.len() / 8, mode.moved, mode.direct, mode.after > 0)
        }
    }

    pub fn render(&mut self, x: &[Frame], mode: Mode, spread: f32, out: &mut [Frame]) {
        let n = x.len();
        let h = n / 8;
        for s in &mut self.bins {
            s[1] = -s[1];
        }
        self.fft.middle(&self.bins, out);
        let start = n / 2 - h;
        for ([re, im], level) in out.iter_mut().zip(&self.level) {
            (*re, *im) = (*re * level, -*im * level);
        }
        if mode.direct {
            let from = start.saturating_add_signed(mode.offset);
            for (dst, s) in out.iter_mut().zip(&x[from..]) {
                dst[0] += s[0];
                dst[1] += s[1];
            }
            return;
        }
        let mut original = 1e-18;
        let mut made = 1e-18;
        for (src, dst) in x[start..].iter().zip(out.iter()) {
            original += super::power(*src);
            made += super::power(*dst);
        }
        // For broad spectra, match the energy in the middle of the window.
        let gain = 1. + ((spread - 0.05) * 1.8).clamp(0., 1.) * ((original / made).sqrt().clamp(0.8, 1.3) - 1.);
        for frame in out {
            *frame = frame.map(|s| gain * s);
        }
    }
}

// Strength of a peak in the bin across zero at the same distance.
fn overlap(k: usize, d: f32) -> f32 {
    let mut gain = 1.;
    for i in 1..=2 * k {
        let at = d + i as f32;
        gain *= (at - 2.) / (at + 1.);
    }
    gain
}

fn energy(x: &[Frame], k: usize) -> f32 {
    let [a, b] = x[k];
    let [c, d] = x[(x.len() - k) & (x.len() - 1)];
    a * a + b * b + c * c + d * d
}

// The same for all bins, from zero to the middle.
fn energies(x: &[Frame], out: &mut [f32]) {
    let half = x.len() / 2;
    let below = x[half..].iter().rev();
    for ((out, a), b) in out[1..].iter_mut().zip(&x[1..=half]).zip(below) {
        *out = a[0] * a[0] + a[1] * a[1] + b[0] * b[0] + b[1] * b[1];
    }
    out[0] = energy(x, 0);
}

// Bins at opposite frequencies turn in opposite directions.
fn turn_all(x: &[Frame], turns: &[Frame], out: &mut [Frame]) {
    let half = x.len() / 2;
    let (out_above, out_below) = out.split_at_mut(half);
    for ((out, x), turn) in out_above.iter_mut().zip(x).zip(turns) {
        *out = product(*x, *turn);
    }
    for ((out, x), turn) in out_below.iter_mut().zip(&x[half..]).zip(turns[1..].iter().rev()) {
        *out = product(*x, conjugate(*turn));
    }
}
