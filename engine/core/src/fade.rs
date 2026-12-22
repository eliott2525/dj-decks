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

/// How long the blend at the jump of a loop lasts, in milliseconds.
pub const LOOP_MS: f64 = 10.0;

/// The volumes of the old lap and of the new one, for each of the `frames` frames of a blend. After them, the old one is
/// at 0 and the new one at 1.
pub fn blend(frames: usize) -> Box<[[f32; 2]]> {
    rise(frames).iter().map(|new| [1.0 - new, *new]).collect()
}
