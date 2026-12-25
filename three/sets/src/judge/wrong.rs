//! Faults inside a mixer, put there on purpose. The mixer that is tested gets one, and the copies of the judge get the same,
//! because a judge only sees the mixer that there is.

use mixer_core::Frame;
use mixer_program::OUTS;

/// Which way a mixer has that it must not have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Both players go into the room before their sliders, this loud.
    PastTheSlider(f32),
    /// The same, so many frames late.
    Late(f32, usize),
    /// The headphones go into the room, this loud.
    EarsIntoRoom(f32),
    /// Both players go into the headphones before their Cue, this loud.
    PastCue(f32),
}

#[derive(Debug, Clone)]
pub struct Wrong {
    way: Way,
    late: Vec<Frame>,
    at: usize,
}

impl Wrong {
    pub fn new(way: Way) -> Wrong {
        let late = if let Way::Late(_, frames) = way { vec![[0.0; 2]; frames] } else { Vec::new() };
        Wrong { way, late, at: 0 }
    }

    /// Changes what a mixer has made of `sound`.
    pub fn spoil(&mut self, sound: [&[Frame]; 2], out: &mut [f32]) {
        let [a, b] = sound;
        for ((out, a), b) in out.chunks_exact_mut(OUTS).zip(a).zip(b) {
            // The twins get numbers that aren't numbers too, and a mixer makes silence out of them.
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let both = [clean(a[0]) + clean(b[0]), clean(a[1]) + clean(b[1])];
            match self.way {
                Way::PastTheSlider(loud) => (0..2).for_each(|i| out[i] += both[i] * loud),
                Way::Late(loud, _) => {
                    let old = std::mem::replace(&mut self.late[self.at], both);
                    self.at = (self.at + 1) % self.late.len();
                    (0..2).for_each(|i| out[i] += old[i] * loud);
                }
                Way::EarsIntoRoom(loud) => (0..2).for_each(|i| out[i] += out[i + 2] * loud),
                Way::PastCue(loud) => (0..2).for_each(|i| out[i + 2] += both[i] * loud),
            }
        }
    }
}
