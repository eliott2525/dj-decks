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

// A fast card has a spare block between shifting and rendering.
// Resume at the first frequency that has not yet been turned.
pub(super) struct Pending {
    start: usize,
    limit: usize,
    total: f32,
}

pub(super) struct Spectrum {
    fft: Transform,
    window: Vec<f32>,
    bins: Vec<Frame>,
    last: Vec<Frame>,
    phase: Vec<f64>,
    // Frequency in bins, or zero when there is no clear note to follow.
    pitch: Vec<f32>,
    power: Vec<f32>,
    clear: Vec<bool>,
    covered: usize,
    bright: bool,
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
            pitch: vec![0.; n / 2 + 1],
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
            for k in 1..n / 2 {
                let p = energy(&self.bins, k);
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
                self.clear[k] = energy(&self.bins, k) > 0.001 * present && self.steady(k);
            }
        }
        (limit, present)
    }

    // Identity phase locking (Laroche and Dolson, 1999). Each peak and its
    // neighbours turn together. Opposite turns at negative frequencies keep
    // the phase difference between left and right intact.
    fn lock(&mut self, mode: Mode, split: bool) -> (f32, Option<Pending>) {
        let n = self.bins.len();
        let direct = mode.direct;
        let masked = direct || mode.after > 0;
        let (limit, present) = self.under_attack(masked);
        let end = if direct { limit } else { n / 2 };
        for k in 1..end {
            let current = energy(&self.bins, k);
            // Give brief, broad changes little say over the locations
            // of peaks. A narrow, persistent note can change even while
            // there is a drum in every window.
            let weight = if !masked
                || (k < limit
                    && (self.clear[k - 1] || self.clear[k] || self.clear[k + 1] || current < 0.4 * self.power[k]))
            {
                0.45
            } else if direct {
                0.
            } else {
                0.025
            };
            let smoothed = self.power[k] + weight * (current - self.power[k]);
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
        // A sparse peak map during a drum can make individual bins of
        // noise look important. Count all the incoming sound too.
        if limit > 0 {
            total = total.max(present);
        }
        let mut pending = Pending { start: 1, limit, total };
        // Measuring the peaks takes some of the first block.
        let end = if split { n / 5 } else { n / 2 };
        pending.start = self.turn(mode, &pending, end);
        (spread, split.then_some(pending))
    }

    pub fn finish(&mut self, mode: Mode, pending: Pending) {
        self.turn(mode, &pending, self.bins.len() / 2);
    }

    fn turn(&mut self, mode: Mode, pending: &Pending, end: usize) -> usize {
        let n = self.bins.len();
        let hop = n / 8;
        let Mode { moved, direct, .. } = mode;
        let masked = direct || mode.after > 0;
        let Pending { mut start, limit, total } = *pending;
        let mut peak = start;
        for k in pending.start..end {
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
            for j in start..=k {
                self.phase[j] = phase;
                self.last[j] = self.bins[j];
                self.last[n - j] = self.bins[n - j];
                // In a direct copy the original sound is added back
                // after the inverse transform. Return only the change
                // to the narrow band around each continuing note.
                let r = if !direct {
                    rot
                } else if keep && j.abs_diff(peak) <= 4 {
                    [rot[0] - 1., rot[1]]
                } else {
                    SILENCE
                };
                self.bins[j] = product(self.bins[j], r);
                self.bins[n - j] = product(self.bins[n - j], conjugate(r));
            }
            if !direct && start == 1 && peak <= 32 {
                self.low_edge(peak, fraction as f32, rot, k);
            }
            start = k + 1;
            peak = start;
        }
        if direct {
            self.bins[0] = SILENCE;
            self.bins[n / 2] = SILENCE;
        }
        start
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
        let p = energy(&self.bins, k);
        let last = energy(&self.last, k);
        p > 0.75 * last && p < 1.33 * last && energy(&self.bins, k - 2) + energy(&self.bins, k + 2) < 0.14 * p
    }

    fn similar_power(&self, k: usize) -> bool {
        let p = self.power[k];
        let now = energy(&self.bins, k);
        now > 0.16 * p && now < 6. * p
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

    // Keep products of quiet bins out of the subnormal range.
    const SCALE: f32 = 1_048_576.;

    pub fn analyse(&mut self, x: &[Frame], mode: Mode) {
        let n = x.len();
        let h = n / 8;
        let Mode { direct, offset, cut, after, .. } = mode;
        // A direct copy can start on either side of the centre.
        // Multiply the whole available slice before tapering its ends.
        let begin = 0_usize.saturating_add_signed(-offset);
        let end = n.saturating_add_signed(-offset).min(n);
        self.bins[..begin].fill(SILENCE);
        self.bins[end..].fill(SILENCE);
        let src = &x[begin.saturating_add_signed(offset)..];
        for ((z, &w), &s) in self.bins[begin..end].iter_mut().zip(&self.window[begin..end]).zip(src) {
            *z = s.map(|v| v * w * Self::SCALE);
        }
        // Exclude the last click on the left and a coming one on
        // the right. Only the two short slopes need a changing gain.
        if !direct && after >= 6 {
            self.bins[..2 * h].fill(SILENCE);
            for (i, z) in self.bins[2 * h..3 * h].iter_mut().enumerate() {
                *z = z.map(|v| v * (i as f32 / h as f32));
            }
        }
        if !direct && cut < n {
            self.bins[cut..].fill(SILENCE);
            for (i, z) in self.bins[..cut].iter_mut().rev().take(h / 2).enumerate() {
                *z = z.map(|v| v * ((i + 1) as f32 / (h / 2) as f32));
            }
        }
        self.fft.run(&mut self.bins);
    }

    pub fn shift(&mut self, mode: Mode) -> f32 {
        self.start_shift(mode, false).0
    }

    pub fn start_shift(&mut self, mode: Mode, split: bool) -> (f32, Option<Pending>) {
        if mode.reset {
            self.last.copy_from_slice(&self.bins);
            self.covered = 0;
            self.bright = false;
            self.phase.fill(0.);
            self.pitch.fill(0.);
            self.power.fill(0.);
            self.bins.fill(SILENCE);
            (0., None)
        } else {
            self.lock(mode, split)
        }
    }

    pub fn render(&mut self, x: &[Frame], mode: Mode, spread: f32, out: &mut [Frame]) {
        let n = x.len();
        let h = n / 8;
        // A reset has no correction to transform back.
        if mode.reset {
            let from = (n / 2 - h).saturating_add_signed(mode.offset);
            out.copy_from_slice(&x[from..from + 2 * h]);
            return;
        }
        for s in &mut self.bins {
            s[1] = -s[1];
        }
        self.fft.run(&mut self.bins);
        let start = n / 2 - h;
        for (i, dst) in out.iter_mut().enumerate() {
            let gain = 1.0 / (self.window[start + i] * n as f32 * Self::SCALE);
            *dst = conjugate(self.bins[start + i]).map(|v| v * gain);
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
