//! In-place radix-2 Cooley-Tukey FFT in 64-bit floating point.

use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub(super) fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub(super) fn add(self, other: Self) -> Self {
        Self { re: self.re + other.re, im: self.im + other.im }
    }

    pub(super) fn sub(self, other: Self) -> Self {
        Self { re: self.re - other.re, im: self.im - other.im }
    }

    pub(super) fn mul(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im, im: self.re * other.im + self.im * other.re }
    }

    pub(super) fn mul_conj(self, other: Self) -> Self {
        Self { re: self.re * other.re + self.im * other.im, im: self.im * other.re - self.re * other.im }
    }

    pub(super) fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
}

/// Forward (`inverse = false`) or inverse (`inverse = true`, scaled by `1/n`) FFT.
/// `buf.len()` must be a power of two.
pub(super) fn fft_in_place(buf: &mut [Complex], inverse: bool) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    if n <= 1 {
        return;
    }

    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = sign * TAU / len as f64;
        let (w_step_im, w_step_re) = angle.sin_cos();
        let w_step = Complex::new(w_step_re, w_step_im);

        for chunk in buf.chunks_exact_mut(len) {
            let (left, right) = chunk.split_at_mut(half);
            let mut w = Complex::new(1.0, 0.0);
            for (u, v) in left.iter_mut().zip(right.iter_mut()) {
                let t = w.mul(*v);
                *v = u.sub(t);
                *u = u.add(t);
                w = w.mul(w_step);
            }
        }
        len <<= 1;
    }

    if inverse {
        let scale = 1.0 / n as f64;
        for c in buf.iter_mut() {
            c.re *= scale;
            c.im *= scale;
        }
    }
}
