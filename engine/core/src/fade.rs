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

/// How long the blend at the jump of a loop lasts, in milliseconds, as long as nobody sets another length. It ends at the
/// jump, so the first kick stays whole. The owner chose it by ear, in two blind tests: `engine/notes/02-loop-blend.md`.
pub const LOOP_MS: f64 = 10.0;

/// The longest blend, in milliseconds, that [`Deck::set_loop_blend`](crate::Deck::set_loop_blend) takes.
pub const LOOP_LONG_MS: f64 = 40.0;

/// The shortest blend, in milliseconds: for a jump that is already near when the loop is turned on (rule 31), and for
/// [`Deck::set_loop_blend`](crate::Deck::set_loop_blend).
pub const LOOP_SHORT_MS: f64 = 5.0;

/// The volumes of the old lap and of the new one at frame `i` of a blend that lasts `frames`. They add up to 1, so two
/// identical bars keep their level. From frame `frames` on, only the new lap sounds.
///
/// The slope and its rate of change are 0 at both ends, so nothing clicks, not even in a short loop.
#[inline]
pub fn blend_at(i: usize, frames: usize) -> [f32; 2] {
    if i >= frames {
        return [0.0, 1.0];
    }
    let t = i as f64 / frames as f64;
    let new = t * t * t * (10.0 + t * (6.0 * t - 15.0));
    [(1.0 - new) as f32, new as f32]
}

/// All the volumes of a blend, for code that may reserve memory.
pub fn blend(frames: usize) -> Box<[[f32; 2]]> {
    (0..frames).map(|i| blend_at(i, frames)).collect()
}
