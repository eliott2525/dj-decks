use std::f64::consts::TAU;

/// The volume while a sound starts, for each of the `frames` frames that the start lasts. The frame after them is at 1.
/// A stop is the same curve upside down: 1 minus it, and 0 after it.
///
/// It is the running sum of a Blackman-Harris window. A volume that changes without a corner adds no high sound to the
/// music, so nothing clicks: over 2 ms, a full-volume low note gets less than -110 dB above 3 kHz.
pub fn rise(frames: usize) -> Box<[f32]> {
    let steps = frames + 1;
    let leaf = |i: usize| {
        let turn = TAU * (i as f64 + 0.5) / steps as f64;
        0.35875 - 0.48829 * turn.cos() + 0.14128 * (2.0 * turn).cos() - 0.01168 * (3.0 * turn).cos()
    };
    let total: f64 = (0..steps).map(leaf).sum();
    let mut sum = 0.0;
    (0..frames)
        .map(|i| {
            sum += leaf(i);
            (sum / total) as f32
        })
        .collect()
}

/// Ends at the jump so the first kick stays whole. See notes/02-loop-blend.md.
pub const LOOP_MS: f64 = 40.0;

/// Old and new lap volumes. They add up to one so identical bars keep their level.
/// The slope and its rate of change are zero at both ends, even for a short loop.
/// The first frame after the blend has only the new lap.
pub fn blend(frames: usize) -> Box<[[f32; 2]]> {
    (0..frames)
        .map(|i| {
            let t = i as f64 / frames as f64;
            let new = t * t * t * (10.0 + t * (6.0 * t - 15.0));
            [(1.0 - new) as f32, new as f32]
        })
        .collect()
}
