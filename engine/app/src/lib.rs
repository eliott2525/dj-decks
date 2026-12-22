//! The parts of the test window that need no window and no sound card, so that they can be tested everywhere.
#![forbid(unsafe_code)]

pub mod beats_file;
pub mod buttons;
pub mod helpers;
pub mod shape;

use deck_core::Frame;

/// The last thing before the sound card: nothing louder than full volume, and nothing that isn't a number. Everything
/// else goes through bit for bit.
pub fn protect(out: &mut [Frame]) {
    for frame in out {
        for sample in frame {
            *sample = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::protect;

    #[test]
    fn protect_passes_valid_samples_bit_for_bit() {
        let orig =
            [[-1.0_f32, 1.0], [-0.0, 0.0], [0.123_456_79, -0.987_654_3], [f32::MIN_POSITIVE, -f32::MIN_POSITIVE]];
        let mut buf = orig;
        protect(&mut buf);
        for (a, b) in buf.iter().zip(orig.iter()) {
            assert_eq!(a[0].to_bits(), b[0].to_bits());
            assert_eq!(a[1].to_bits(), b[1].to_bits());
        }
    }

    #[test]
    fn protect_clamps_loud_and_zeroes_non_finite() {
        let mut buf = [[1.5, -2.25], [f32::NAN, f32::INFINITY], [f32::NEG_INFINITY, 0.5]];
        protect(&mut buf);
        assert_eq!(buf[0], [1.0, -1.0]);
        assert_eq!(buf[1], [0.0, 0.0]);
        assert_eq!(buf[2], [0.0, 0.5]);
    }

    #[test]
    fn protect_handles_empty_slice() {
        let mut buf: [[f32; 2]; 0] = [];
        protect(&mut buf);
    }
}
