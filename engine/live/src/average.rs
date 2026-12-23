//! How far the deck has followed the hand (rules 56 and 57 of `engine/SPEC.md`).
//!
//! The deck says at which place of the track it is, but it follows the hand 24 ms later. This does the same sum over the
//! same reports. So the difference between the two says where the hand itself is in the track, and the disc knows how
//! far it is from the start and from the end (rule 70a).

use deck_core::{Hand, REST_MS, Wheel};
use std::collections::VecDeque;

/// Reports that are kept. A mouse sends at most one each millisecond, and it takes 31 ms plus the delay of the presses
/// until the deck has followed one.
const ROOM: usize = 512;

/// The path of the touch that is on.
#[derive(Debug)]
pub(crate) struct Average {
    /// In output frames.
    gap: f64,
    smooth: f64,
    rest: f64,
    touch: Option<u64>,
    /// `(frame, total way)` of each report, in rising order of time.
    points: VecDeque<(f64, f64)>,
    /// Before this frame, the deck can still follow the touch before, and its own speed can still change (rule 59).
    known_from: f64,
}

impl Average {
    /// All memory is reserved here.
    pub(crate) fn new(rate: u32, wheel: Wheel) -> Average {
        let mut new = Average {
            gap: 0.0,
            smooth: 0.0,
            rest: 0.0,
            touch: None,
            points: VecDeque::with_capacity(ROOM),
            known_from: 0.0,
        };
        new.set(rate, wheel);
        new
    }

    /// Another card or wheel. It forgets the touch, so it says nothing until the next one.
    pub(crate) fn set(&mut self, rate: u32, wheel: Wheel) {
        let frames = |ms: f64| ms * f64::from(rate) / 1000.0;
        (self.gap, self.smooth) = (frames(wheel.gap), frames(wheel.smooth));
        self.rest = frames(wheel.smooth.max(REST_MS));
        self.forget();
    }

    pub(crate) fn forget(&mut self) {
        self.touch = None;
        self.points.clear();
    }

    /// The deck took this report at the frame `now`. Gives back whether a new touch began.
    pub(crate) fn add(&mut self, hand: Hand, now: u64) -> bool {
        if !hand.on {
            self.forget();
            return false;
        }
        let at = hand.at.max(now) as f64;
        let new = self.touch != Some(hand.touch);
        if new {
            self.forget();
            self.touch = Some(hand.touch);
            self.known_from = at + self.gap + self.rest;
        }
        match self.points.back_mut() {
            // Of several at the same frame, the last one counts.
            Some(last) if at <= last.0 => last.1 = hand.gone,
            _ => {
                if self.points.len() == ROOM {
                    self.points.pop_front();
                }
                self.points.push_back((at, hand.gone));
            }
        }
        new
    }

    /// The way that the deck has followed at the frame `now`. `None` if that isn't known.
    pub(crate) fn at(&self, now: u64) -> Option<f64> {
        let now = now as f64;
        let end = now - self.gap;
        let start = end - self.smooth;
        if self.touch.is_none() || now < self.known_from || self.points.front()?.0 > start {
            return None;
        }
        let mut place = None;
        let mut behind = 0.0;
        for i in (0..self.points.len()).rev() {
            let &(t, y) = self.points.get(i)?;
            if t <= end && place.is_none() {
                place = Some(y);
            }
            if t <= start {
                break;
            }
            // A straight line that takes at most `gap`. Before it, the hand was still.
            let &(before, from) = self.points.get(i.checked_sub(1)?)?;
            let begins = before.max(t - self.gap);
            if begins >= end {
                continue;
            }
            let speed = (y - from) / (t - begins);
            let until = t.min(end);
            if place.is_none() {
                place = Some(from + speed * (until - begins));
            }
            if self.smooth > 0.0 {
                let part = |t: f64| sum_of_soft(((t - start) / self.smooth).clamp(0.0, 1.0));
                behind += speed * self.smooth * (part(until) - part(begins));
            }
        }
        place.map(|place| place - behind)
    }
}

/// The integral of `deck_core::soft` from 0 to `x`.
fn sum_of_soft(x: f64) -> f64 {
    x * x * x * x * (2.5 + x * (x - 3.0))
}
