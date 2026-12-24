//! How loud it is, for the lights.

use crate::Wide;
use crate::math::from_db;

/// What the lights show. A volume is a factor: 1.0 is the loudest peak of one track at full volume with every control in the
/// middle, and 2.0 is twice as much (+6 dB). It jumps up at once and falls by 20 dB in 1.7 seconds, as peak meters do
/// (IEC 60268-10, type I).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Meters {
    /// Each channel after its EQ and filter, before its slider. So it also moves while the room can't hear the channel.
    pub channels: [f32; 2],
    /// The room after the main volume, before the limiter.
    pub room: f32,
    /// The headphones after their volume, before their limiter.
    pub phones: f32,
    /// What the limiter of the room does now: 1.0 is nothing, 0.5 is half the volume.
    pub room_held: f32,
    /// The same for the headphones.
    pub phones_held: f32,
    /// Frames of the two inputs that weren't there in time. They became silence.
    pub missing: u64,
}

/// One light.
#[derive(Debug, Clone)]
pub(crate) struct Peak {
    now: f64,
    fall: f64,
}

impl Peak {
    pub(crate) fn new(step_seconds: f64) -> Self {
        Self { now: 0.0, fall: from_db(-20.0 / 1.7 * step_seconds) }
    }

    pub(crate) fn step(&mut self) {
        self.now *= self.fall;
        if self.now < 1e-6 {
            self.now = 0.0;
        }
    }

    pub(crate) fn see(&mut self, sound: &[Wide]) {
        self.now = sound.iter().fold(self.now, |m, x| m.max(x[0].abs()).max(x[1].abs()));
    }

    pub(crate) fn now(&self) -> f32 {
        self.now as f32
    }
}
