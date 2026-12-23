//! Keep the audio band at 44.1 or 48 kHz. Asking the deck for the
//! entire window at the card rate would already cost too much on a
//! start. Collect it in short pieces and remember their exact places.

use super::{Frame, Grains, SILENCE, Stretch, clean};
use std::f64::consts::PI;

const HOP: usize = 256;
const WINDOW: usize = 8 * HOP;
// The search for attacks looks back 32 ms, as on a slow card. This
// window alone holds 16 ms before the first attack. One wave of a
// low bass is longer, and each wave would count as a drum.
const EARLIER: usize = 3 * HOP;

pub(super) struct FastCard<const HALF: usize> {
    factor: usize,
    clean_input: Vec<Frame>,
    down: Vec<f32>,
    up: Vec<Vec<f32>>,
    inner: Grains,
    history: Vec<Frame>,
    sound: Vec<Frame>,
    normal: Vec<Frame>,
    steps: Vec<usize>,
    remainder: usize,
    phase: usize,
    slot: usize,
    advance: usize,
    late: usize,
    straight: bool,
    priming: usize,
}

impl<const HALF: usize> FastCard<HALF> {
    pub fn new(factor: usize) -> Self {
        // A Blackman-Harris window around a sinc at the inner Nyquist
        // frequency. The passband includes 20 kHz even at 44.1 kHz.
        let kernel = |x: f64| {
            if x == 0. {
                return 1.;
            }
            let a = PI * x / HALF as f64;
            let w = 0.35875 + 0.48829 * a.cos() + 0.14128 * (2. * a).cos() + 0.01168 * (3. * a).cos();
            (w * (PI * x).sin() / (PI * x)) as f32
        };
        let down =
            (0..2 * HALF * factor).map(|i| kernel(i as f64 / factor as f64 - HALF as f64) / factor as f32).collect();
        let up = (0..factor)
            .map(|phase| (0..2 * HALF).map(|i| kernel(i as f64 - HALF as f64 - phase as f64 / factor as f64)).collect())
            .collect();
        Self {
            factor,
            clean_input: vec![SILENCE; 2 * HOP + 2 * (HALF + 1) * factor],
            down,
            up,
            inner: Grains { block: HOP / 8, ..Grains::with_size(WINDOW) },
            // Even at double speed it reaches back to the earlier sound.
            history: vec![SILENCE; 2 * WINDOW + 2 * HOP],
            sound: vec![SILENCE; 2 * HALF + HOP],
            normal: vec![SILENCE; (7 * factor - 1) * HOP],
            steps: vec![0; 5 * factor],
            remainder: 0,
            phase: 0,
            slot: 0,
            advance: 0,
            late: 0,
            straight: true,
            priming: 12 * factor - 1,
        }
    }

    fn collect(&mut self, material: &[Frame], moved: usize) {
        // Carry the fraction to the next call. Rounding each hop
        // independently would change the pitch and let the beats drift.
        // Collect up to one hop ahead. A two-hop move then fits
        // inside one hop on each side, plus the filter's ends.
        let end = self.reach() + HOP - HALF * self.factor;
        let count = (self.remainder + moved) / self.factor;
        let start = end - moved - self.remainder;
        self.remainder = (self.remainder + moved) % self.factor;
        // Filter only bounded samples. A fade into subnormal values
        // would slow every multiply of the resampling filter.
        for (dst, s) in self.clean_input.iter_mut().zip(material) {
            *dst = s.map(clean);
        }
        self.history.copy_within(count.., 0);
        let at = self.history.len() - count;
        for (i, dst) in self.history[at..].iter_mut().enumerate() {
            *dst = filter(&self.clean_input[start + i * self.factor..], &self.down).map(clean);
        }
        let last = self.steps.len() - 1;
        self.advance += self.steps[0];
        self.steps.copy_within(1.., 0);
        self.steps[last] = count;
    }

    fn analyse(&mut self) {
        // The middle was here five inner hops ago. At -16% the sound
        // that has come since covers four hops, half a window. When a
        // nudge makes the track slower than that, the window waits a
        // little behind its place. With silence instead of what is
        // missing, each window would end like a drum.
        let since = self.steps.iter().sum::<usize>() + HOP / self.factor;
        let late = (WINDOW / 2).saturating_sub(since);
        let start = self.history.len() - since - late - WINDOW / 2;
        let moved = (self.advance + self.late).saturating_sub(late);
        self.late = late;
        self.inner.analyse(&self.history[start - EARLIER..start], &self.history[start..start + WINDOW], moved);
        self.advance = 0;
    }
}

fn filter(samples: &[Frame], weights: &[f32]) -> Frame {
    // Four independent sums let the processor multiply several
    // stereo frames together. All kernels contain whole groups of four.
    let mut lanes = [SILENCE; 4];
    for (x, w) in samples.as_chunks::<4>().0.iter().zip(weights.as_chunks::<4>().0) {
        for j in 0..4 {
            lanes[j][0] += x[j][0] * w[j];
            lanes[j][1] += x[j][1] * w[j];
        }
    }
    [0, 1].map(|i| (lanes[0][i] + lanes[1][i]) + (lanes[2][i] + lanes[3][i]))
}

impl<const HALF: usize> Stretch for FastCard<HALF> {
    fn hop(&self) -> usize {
        HOP
    }
    fn reach(&self) -> usize {
        HOP + (HALF + 1) * self.factor
    }
    fn behind(&self) -> usize {
        // Five hops of lookahead, one for the overlap, a partial
        // hop to spread the work and the delay of the output filter.
        self.normal.len() + HALF * self.factor
    }
    fn lead(&self) -> usize {
        12 * self.factor - 1
    }
    fn run_up(&self) -> usize {
        // The first window and what the search for attacks hears
        // before it take 11 inner hops. At a slow speed the other
        // lead grains bring too little, so these bring 8 of them.
        4 * self.factor
    }

    fn begin(&mut self) {
        self.inner.begin();
        self.history.fill(SILENCE);
        self.sound.fill(SILENCE);
        self.steps.fill(0);
        self.normal.fill(SILENCE);
        self.remainder = 0;
        self.phase = 0;
        self.slot = 0;
        self.advance = 0;
        self.late = 0;
        self.straight = true;
        self.priming = self.lead();
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        if material.len() != 2 * self.reach() || out.len() != HOP {
            out.fill(SILENCE);
            self.begin();
            return;
        }
        let moved = if self.priming == self.lead() { HOP } else { moved.min(2 * HOP) };
        self.collect(material, moved);
        // First collect the history. Only the last two inner grains
        // contribute to the initial overlap and the output filter.
        if self.priming >= 3 * self.factor {
            self.advance = 0;
        } else if self.phase == 0 {
            self.analyse();
        } else {
            if self.phase == 1 {
                self.inner.shift();
            }
            if self.phase == self.factor - 1 {
                self.sound.copy_within(HOP.., 0);
                self.inner.render(&mut self.sound[2 * HALF..]);
            }
        }
        self.phase = (self.phase + 1) % self.factor;
        self.straight &= moved == HOP;
        if self.straight {
            let from = self.reach() - HALF * self.factor;
            let delay = &mut self.normal[self.slot * HOP..][..HOP];
            out.copy_from_slice(delay);
            for (dst, s) in delay.iter_mut().zip(&material[from..]) {
                *dst = s.map(clean);
            }
        } else if self.priming > 0 {
            out.fill(SILENCE);
        } else {
            let offset = self.phase * HOP / self.factor;
            for (i, frame) in out.chunks_exact_mut(self.factor).enumerate() {
                let src = &self.sound[offset + i..];
                frame[0] = src[HALF];
                for (s, kernel) in frame[1..].iter_mut().zip(&self.up[1..]) {
                    *s = filter(src, kernel);
                }
            }
        }
        self.priming = self.priming.saturating_sub(1);
        self.slot = (self.slot + 1) % (7 * self.factor - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn fast_cards_keep_normal_speed_exact_and_stretched_tones_in_tune() {
        for rate in [88_200, 96_000, 176_400, 192_000] {
            let mut g = super::super::make(rate);
            let mut out = [SILENCE; HOP];
            let mut input = vec![SILENCE; g.reach() * 2];
            let wave = |i: f64| [73.42, 20_000.].map(|hz| (TAU * i * hz / f64::from(rate)).sin() as f32);
            for speed in [1., 0.84, 1.08] {
                g.begin();
                let mut prev = 0;
                let mut corr = [[0_f64; 2]; 2];
                let mut count = 0;
                for block in 0..g.lead() + rate as usize / HOP {
                    let output = (block as i64 - g.lead() as i64) * HOP as i64;
                    let center = ((output + g.behind() as i64) as f64 * speed).round() as i64;
                    for (i, s) in input.iter_mut().enumerate() {
                        *s = wave((center + i as i64 - g.reach() as i64) as f64);
                    }
                    g.grain(&input, center.abs_diff(prev) as usize, &mut out);
                    prev = center;
                    if output < 0 {
                        continue;
                    }
                    for (i, s) in out.iter().enumerate() {
                        let t = (output + i as i64) as f64;
                        if speed == 1. {
                            assert_eq!(*s, wave(t).map(clean));
                        }
                        if output > i64::from(rate) / 10 {
                            for (c, hz) in [73.42, 20_000.].into_iter().enumerate() {
                                let (sin, cos) = (TAU * t * hz / f64::from(rate)).sin_cos();
                                corr[c][0] += sin * s[c] as f64;
                                corr[c][1] += cos * s[c] as f64;
                            }
                            count += 1;
                        }
                    }
                }
                for [s, c] in corr {
                    let gain = 2. * s.hypot(c) / count as f64;
                    assert!((gain - 1.).abs() < 0.012, "{rate} Hz, {speed}x: {gain}");
                }
            }
        }
    }
}
