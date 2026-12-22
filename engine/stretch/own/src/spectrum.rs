use deck_core::{Frame, SILENCE};
use std::f64::consts::TAU;

fn product([a, b]: Frame, [c, d]: Frame) -> Frame {
    [a * c - b * d, a * d + b * c]
}

fn conjugate([x, y]: Frame) -> Frame {
    [x, -y]
}

// Cooley and Tukey's radix-two FFT. Left and right share one complex transform.
// Conjugating before and after the same transform gives the inverse.
struct Transform {
    swaps: Vec<(usize, usize)>,
    roots: Vec<Frame>,
}

impl Transform {
    fn new(n: usize) -> Self {
        let swaps = (0..n)
            .filter_map(|i| {
                let j = i.reverse_bits() >> (usize::BITS - n.ilog2());
                (i < j).then_some((i, j))
            })
            .collect();
        let roots = (1..n)
            .map(|i| {
                let len = 1 << i.ilog2();
                let a = -TAU * (i - len) as f64 / (2 * len) as f64;
                [a.cos() as f32, a.sin() as f32]
            })
            .collect();
        Self { swaps, roots }
    }

    fn run(&self, x: &mut [Frame]) {
        for &(i, j) in &self.swaps {
            x.swap(i, j);
        }
        // The first two stages use only quarter turns.
        for [a, b, c, d] in x.as_chunks_mut::<4>().0 {
            let sum = [a[0] + b[0], a[1] + b[1]];
            let diff = [a[0] - b[0], a[1] - b[1]];
            let even = [c[0] + d[0], c[1] + d[1]];
            let odd = [c[1] - d[1], d[0] - c[0]];
            *a = [sum[0] + even[0], sum[1] + even[1]];
            *b = [diff[0] + odd[0], diff[1] + odd[1]];
            *c = [sum[0] - even[0], sum[1] - even[1]];
            *d = [diff[0] - odd[0], diff[1] - odd[1]];
        }
        for order in 2..x.len().ilog2() {
            let half = 1 << order;
            let roots = &self.roots[half - 1..2 * half - 1];
            for pair in x.chunks_exact_mut(half * 2) {
                let (left, right) = pair.split_at_mut(half);
                for ((a, b), &w) in left.iter_mut().zip(right).zip(roots) {
                    let [re, im] = product(*b, w);
                    *b = [a[0] - re, a[1] - im];
                    *a = [a[0] + re, a[1] + im];
                }
            }
        }
    }
}

pub(super) struct Spectrum {
    fft: Transform,
    window: Vec<f32>,
    bins: Vec<Frame>,
    last: Vec<Frame>,
    phase: Vec<f64>,
    power: Vec<f32>,
}

impl Spectrum {
    pub fn new(n: usize) -> Self {
        let window = (0..n)
            .map(|i| {
                let a = TAU * i as f64 / n as f64;
                (0.5 - 0.5 * a.cos()) as f32
            })
            .collect();
        Self {
            fft: Transform::new(n),
            window,
            bins: vec![SILENCE; n],
            last: vec![SILENCE; n],
            phase: vec![0.; n / 2 + 1],
            power: vec![0.; n / 2 + 1],
        }
    }

    // Estimate the turn per sample from the same frequency in the previous
    // window. The bin number tells us how many whole turns to include.
    fn advance(&self, k: usize, moved: usize, hop: usize, offset: isize) -> (f64, f64) {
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
        let phase = (self.phase[k] + w * (hop as f64 - moved as f64 + offset as f64)) % TAU;
        (phase, ((w - nominal) * n as f64 / TAU).clamp(-0.5, 0.5))
    }

    // Identity phase locking (Laroche and Dolson, 1999). Each peak and its
    // neighbours turn together. Opposite turns at negative frequencies keep
    // the phase difference between left and right intact.
    fn lock(&mut self, hop: usize, moved: usize, offset: isize) -> f32 {
        let n = self.bins.len();
        for k in 1..n / 2 {
            let [a, b] = self.bins[k];
            let [c, d] = self.bins[n - k];
            let current = a * a + b * b + c * c + d * d;
            // Smooth across the beat between close notes. Changes
            // in level must not make two peaks look like one.
            let smoothed = self.power[k] + 0.45 * (current - self.power[k]);
            self.power[k] = if smoothed > 1e-30 { smoothed } else { 0. };
        }
        // Many occupied frequencies give less coherent overlap.
        let mut sum = 0.;
        let mut total = 1e-18;
        for &p in &self.power {
            sum += p.sqrt();
            total += p;
        }
        let spread = sum * sum / (self.power.len() as f32 * total);
        let mut start = 1;
        let mut peak = 1;
        for k in 1..n / 2 {
            if self.power[k] > self.power[peak] {
                peak = k;
            }
            if k + 1 < n / 2 && (self.power[k] > self.power[k - 1] || self.power[k] >= self.power[k + 1]) {
                continue;
            }
            let (phase, fraction) = self.advance(peak, moved, hop, offset);
            let (sin, cos) = phase.sin_cos();
            let rot = [cos as f32, sin as f32];
            for j in start..=k {
                self.phase[j] = phase;
                self.last[j] = self.bins[j];
                self.last[n - j] = self.bins[n - j];
                self.bins[j] = product(self.bins[j], rot);
                self.bins[n - j] = product(self.bins[n - j], conjugate(rot));
            }
            if start == 1 && peak <= 32 {
                self.low_edge(peak, fraction as f32, rot, k);
            }
            start = k + 1;
            peak = start;
        }
        spread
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

    pub fn render(&mut self, x: &[Frame], moved: usize, reset: bool, offset: isize, cut: usize, out: &mut [Frame]) {
        // Scaling by a power of two keeps products of quiet bins out of
        // the slow subnormal range. Undo it alongside the inverse FFT.
        const SCALE: f32 = 1_048_576.;
        let n = x.len();
        let h = out.len() / 2;
        for (i, ((z, &s), &w)) in self.bins.iter_mut().zip(x).zip(&self.window).enumerate() {
            // A future attack must not spread into the note before it.
            let taper = if cut < n { (cut.saturating_sub(i) as f32 / (h / 2) as f32).min(1.0) } else { 1.0 };
            *z = s.map(|v| v * w * taper * SCALE);
        }
        self.fft.run(&mut self.bins);
        let spread = if reset {
            self.last.copy_from_slice(&self.bins);
            self.phase.fill(0.);
            self.power.fill(0.);
            0.
        } else {
            self.lock(h, moved, offset)
        };
        for s in &mut self.bins {
            s[1] = -s[1];
        }
        self.fft.run(&mut self.bins);
        let start = n / 2 - h;
        for (i, dst) in out.iter_mut().enumerate() {
            let gain = 1.0 / (self.window[start + i] * n as f32 * SCALE);
            *dst = conjugate(self.bins[start + i]).map(|v| v * gain);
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
