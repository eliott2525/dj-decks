//! The few functions that the mixer needs, made of plus, minus, times and divide only.
//!
//! The ones of the system give slightly different numbers on each computer. These give the same bits on a Mac, on a
//! Raspberry Pi and in a browser, so the same input gives the same sound everywhere.

use std::f64::consts::{FRAC_PI_2, LN_2};

/// 2 to the power of `x`, for `x` from -1000 to 1000. Exactly 1 at 0.
pub(crate) fn exp2(x: f64) -> f64 {
    let x = if x.is_nan() { 0.0 } else { x.clamp(-1000.0, 1000.0) };
    let whole = x.floor();
    let y = (x - whole) * LN_2;
    // The series of e to the power of y. The first part that is left out is below 1e-17.
    let mut sum = 1.0;
    let mut k = 18.0;
    while k > 0.0 {
        sum = 1.0 + sum * y / k;
        k -= 1.0;
    }
    f64::from_bits(((1023 + whole as i64) as u64) << 52) * sum
}

/// The factor of a number of dB.
pub(crate) fn from_db(db: f64) -> f64 {
    // log2(10) / 20
    exp2(db * 0.166_096_404_744_368_1)
}

/// e to the power of `x`.
pub(crate) fn exp(x: f64) -> f64 {
    exp2(x * std::f64::consts::LOG2_E)
}

/// The sine and the cosine, for `x` from 0 to a quarter turn.
pub(crate) fn sin_cos(x: f64) -> (f64, f64) {
    let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, FRAC_PI_2) };
    let square = x * x;
    let series = |first: f64| {
        let mut sum = 1.0;
        let mut k = first + 24.0;
        while k > first {
            sum = 1.0 - sum * square / (k * (k - 1.0));
            k -= 2.0;
        }
        sum
    };
    (x * series(1.0), series(0.0))
}

/// The number that a filter needs for a frequency at a rate: the tangent of pi times their ratio. The ratio stays below
/// 0.49, close under the highest frequency that a rate can hold.
pub(crate) fn warp(hz: f64, rate: f64) -> f64 {
    let (sin, cos) = sin_cos((hz / rate).clamp(1e-6, 0.49) * std::f64::consts::PI);
    sin / cos
}

/// From 0 to 1 without a corner at either end.
pub(crate) fn soft(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_the_ones_of_the_system() {
        assert_eq!(exp2(0.0), 1.0);
        assert_eq!(exp2(-3.0), 0.125);
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
        for i in 0..=2000 {
            let x = f64::from(i - 1000) / 37.0;
            assert!((exp2(x) / x.exp2() - 1.0).abs() < 1e-14, "2 to the power of {x}");
            let turn = f64::from(i) / 2000.0 * FRAC_PI_2;
            let (sin, cos) = sin_cos(turn);
            assert!((sin - turn.sin()).abs() < 1e-15 && (cos - turn.cos()).abs() < 1e-15, "at {turn}");
        }
        for hz in [20.0, 200.0, 2_500.0, 20_000.0] {
            let expected = (std::f64::consts::PI * hz / 44_100.0).tan();
            assert!((warp(hz, 44_100.0) / expected - 1.0).abs() < 1e-13);
        }
        assert!((from_db(-20.0) - 0.1).abs() < 1e-15);
    }

    #[test]
    fn a_bad_number_stays_harmless() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
            assert!(exp2(x).is_finite() && exp(x).is_finite());
            assert!(warp(x, 48_000.0).is_finite() || x.is_nan());
        }
    }
}
