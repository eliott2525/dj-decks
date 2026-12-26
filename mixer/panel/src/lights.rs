//! What the lights show.

use board_message::mixer::Level;

/// A volume as half decibels above -60 dB: 120 is 0 dB, one track at full volume (rule 82).
pub(crate) fn level(volume: f32) -> Level {
    Level(half_db(volume).map_or(0, |half| (half + 120.0).round() as u8))
}

/// What a limiter leaves, as half decibels that it takes away.
pub(crate) fn held(left: f32) -> u8 {
    half_db(left).map_or(0, |half| (-half).round() as u8)
}

/// Half decibels of a factor. Something that isn't a number, or 0, has none. Turning it into a byte cuts both ends off.
fn half_db(factor: f32) -> Option<f32> {
    (factor > 0.0 && factor.is_finite()).then(|| 40.0 * factor.log10())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_at_full_volume_is_120() {
        let all = [0.0, 1e-9, 0.001, 0.5, 1.0, 1.995_262, 1e9, f32::NAN, f32::INFINITY, -1.0].map(|x| level(x).0);
        assert_eq!(all, [0, 0, 0, 108, 120, 132, 255, 0, 0, 0]);
        // The limiter never makes louder. Its light would be dark then.
        assert_eq!([1.0, 0.5, 0.891_250_9, 1e-9, 0.0, 2.0].map(held), [0, 12, 2, 255, 0, 0]);
    }
}
