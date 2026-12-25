//! How a volume runs after a hand.

use super::{both_through, frames};
use crate::Mix;
use mixer_core::{Frame, Move};

/// The volume of each frame, for a sound that never changes in one channel and nothing in the other. A sound that never
/// changes goes through the EQ and the filter as it is while they stand in the middle, so every step of a volume can be seen.
pub struct Volumes {
    pub room: Vec<f64>,
    pub phones: Vec<f64>,
}

pub fn volumes(mix: &mut impl Mix, moves: &[Move], channel: usize, seconds: f64) -> Volumes {
    const LEVEL: f32 = 0.25;
    let n = frames(seconds, mix.rate());
    let mut sound: [Vec<Frame>; 2] = [vec![[0.0; 2]; n], vec![[0.0; 2]; n]];
    sound[channel].fill([LEVEL; 2]);
    let heard = both_through(mix, moves, [&sound[0], &sound[1]]);
    let volume = |s: Vec<Frame>| s.iter().map(|x| f64::from(x[0]) / f64::from(LEVEL)).collect();
    Volumes { room: volume(heard.room), phones: volume(heard.phones) }
}

/// The volume of the last frame, in the room and in the headphones.
pub fn settled(mix: &mut impl Mix, moves: &[Move], channel: usize) -> (f64, f64) {
    let v = volumes(mix, moves, channel, super::SETTLED);
    (v.room.last().copied().unwrap_or(f64::NAN), v.phones.last().copied().unwrap_or(f64::NAN))
}

/// The seconds from `start` until `volumes` has done this part of the way from its first to its last number.
pub fn time_to(part: f64, volumes: &[f64], start: usize, rate: u32) -> f64 {
    let (from, to) = (volumes[start], volumes[volumes.len() - 1]);
    let i = volumes[start..].iter().position(|v| (v - from) / (to - from) >= part);
    i.map_or(f64::INFINITY, |i| i as f64 / f64::from(rate))
}
