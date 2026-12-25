//! Faults inside a mixer, put there on purpose. The mixer that is tested gets one, and the copies of the judge get the same,
//! because a judge only sees the mixer that there is.

use crate::RATE;
use mixer_core::Frame;
use mixer_live::Nanos;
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
    /// Everything comes out so many times as loud, behind the limiter.
    Louder(f32),
    /// Every minute the mixer puts one frame more between a player and itself.
    DelayGrows,
    /// The mixer believes that every player has the clock of its card, and looks at no moment.
    NotCorrected,
    /// A player that was away for longer than 0.3 s isn't let in again.
    StaysAway,
    /// Such a player is only let in 0.9 s after its first piece.
    ComesLate,
    /// Each player that comes begins 4 ms too early in its reserve. The clocks correct that in ten seconds.
    BeginsWrong,
    /// One output is dead.
    Dead(usize),
    /// Left and right are changed over.
    Sides,
    /// A block of silence in the room every ten seconds.
    Clicks,
}

#[derive(Debug, Clone)]
pub struct Wrong {
    way: Way,
    late: Vec<Frame>,
    at: usize,
    /// When the last piece came, and whether the player was away.
    last: Option<(Nanos, bool)>,
    /// Until then it isn't let in.
    until: Nanos,
    /// The first moment, and the frames since then.
    since: Option<(Nanos, u64)>,
}

impl Wrong {
    pub fn new(way: Way) -> Wrong {
        let late = if let Way::Late(_, frames) = way { vec![[0.0; 2]; frames] } else { Vec::new() };
        Wrong { way, late, at: 0, last: None, until: 0, since: None }
    }

    /// Changes what a mixer has made of `sound`.
    pub fn spoil(&mut self, sound: [&[Frame]; 2], out: &mut [f32]) {
        let [a, b] = sound;
        if self.way == Way::Clicks {
            self.at += 1;
            if self.at.is_multiple_of(3_750) {
                out.as_chunks_mut::<OUTS>().0.iter_mut().for_each(|out| out[..2].fill(0.0));
            }
        }
        for ((out, a), b) in out.as_chunks_mut::<OUTS>().0.iter_mut().zip(a).zip(b) {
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
                Way::Dead(output) => out[output] = 0.0,
                Way::Sides => out.swap(0, 1),
                Way::Louder(loud) => out.iter_mut().for_each(|x| *x *= loud),
                Way::DelayGrows
                | Way::NotCorrected
                | Way::StaysAway
                | Way::ComesLate
                | Way::BeginsWrong
                | Way::Clicks => (),
            }
        }
    }

    /// The moment that the mixer believes in, for a piece that came at `now`.
    pub fn moment(&mut self, now: Nanos, frames: usize) -> Nanos {
        match self.way {
            // It counts the pieces as older than they are, and waits less. Or as newer, and waits longer.
            Way::DelayGrows => now + (now as f64 / 60e9 * 1e9 / f64::from(RATE)) as Nanos,
            Way::NotCorrected => {
                let (first, count) = self.since.unwrap_or((now, 0));
                self.since = Some((first, count + frames as u64));
                first + count * 1_000_000_000 / u64::from(RATE)
            }
            Way::StaysAway => {
                let away = self.last.is_some_and(|(last, away)| away || now.saturating_sub(last) > 300_000_000);
                self.last = Some((now, away));
                // Pieces that seem to be a second old say nothing about where the player is now, so nothing begins.
                if away { now.saturating_sub(1_000_000_000) } else { now }
            }
            Way::ComesLate => {
                if self.last.is_some_and(|(last, _)| now.saturating_sub(last) > 300_000_000) {
                    self.until = now + 900_000_000;
                }
                self.last = Some((now, false));
                if now < self.until { now.saturating_sub(1_000_000_000) } else { now }
            }
            Way::BeginsWrong => {
                // For the first 0.2 s its pieces seem to be older than they are.
                if self.last.is_none_or(|(last, _)| now.saturating_sub(last) > 100_000_000) {
                    self.until = now + 200_000_000;
                }
                self.last = Some((now, false));
                if now < self.until { now.saturating_sub(4_000_000) } else { now }
            }
            _ => now,
        }
    }
}
