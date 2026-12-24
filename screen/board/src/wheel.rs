//! A real wheel, from its steps to a hand on the record or a nudge (rules B3 to B7 of `../SPEC.md`).
use crate::{Does, Feel, Micros};
use std::collections::VecDeque;

/// Steps are remembered this many times. At one a millisecond, it is more than [`Feel::over`] ever needs.
const KEPT: usize = 1024;

/// Who moves the wheel now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    /// Nobody holds its top. When it turns, that is the edge: a nudge.
    Edge,
    /// A hand is on top. It came down when the wheel stood at `from`.
    Hand { from: f64 },
    /// The hand threw it and is gone. The record turns on with the wheel, until that is as slow as the deck.
    Throw { from: f64, forwards: bool },
    /// The record is with the deck again, and the wheel only runs out. That is no nudge. `speed`: its slowest so far.
    Nobody { speed: f64 },
}

#[derive(Debug)]
pub(crate) struct Jog {
    by: By,
    /// Where the wheel stood, and when. The newest is last.
    seen: VecDeque<(Micros, f64)>,
    /// Where it stands without the trembling of the sensor. It only moves when the wheel leaves [`Feel::still`].
    place: f64,
}

impl Jog {
    pub fn new() -> Jog {
        Jog { by: By::Edge, seen: VecDeque::new(), place: 0.0 }
    }

    /// The speed at this moment, over the last [`Feel::over`].
    fn speed(&self, feel: &Feel, now: Micros) -> f64 {
        let Some((last, to)) = self.seen.back() else { return 0.0 };
        let from = now.max(*last).saturating_sub(feel.over());
        // Where it stood then. Between two reports it stands still: a wheel that turns says so each millisecond.
        let then = self.seen.iter().rev().find(|(at, _)| *at <= from).or(self.seen.front());
        then.map_or(0.0, |(_, then)| feel.speed(to - then, feel.over()))
    }

    /// The board says that the wheel stands at this step now.
    pub fn turned(&mut self, feel: &Feel, place: i64, at: Micros, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        let to = place as f64;
        while self.seen.len() >= KEPT {
            self.seen.pop_front();
        }
        self.seen.push_back((at, to));
        let was = self.place;
        self.place = was.clamp(to - feel.still, to + feel.still);
        let moved = self.place - was;
        match self.by {
            By::Edge if moved != 0.0 => out.push(Does::Nudge(feel.at_the_edge(moved))),
            By::Hand { from } | By::Throw { from, .. } if moved != 0.0 => {
                out.push(Does::Hand { gone: feel.on_top(self.place - from), first: false, on: true });
            }
            _ => {}
        }
        self.tick(feel, at, deck, out);
    }

    /// A hand comes down on top. When it stops a throw, that touch ends here.
    pub fn down(&mut self, out: &mut Vec<Does>) {
        self.by = By::Hand { from: self.place };
        out.push(Does::Hand { gone: 0.0, first: true, on: true });
    }

    /// The hand is gone. `known`: a finger let go, and the wheel can still tell how it turns.
    pub fn up(&mut self, feel: &Feel, now: Micros, known: bool, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        let By::Hand { from } = self.by else { return };
        let speed = self.speed(feel, now);
        let deck = deck();
        if known && speed.abs() >= feel.push && (speed - deck).abs() >= feel.push {
            self.by = By::Throw { from, forwards: speed > deck };
        } else {
            self.release(feel, from, speed, out);
        }
    }

    fn release(&mut self, feel: &Feel, from: f64, speed: f64, out: &mut Vec<Does>) {
        out.push(Does::Hand { gone: feel.on_top(self.place - from), first: false, on: false });
        self.by = if speed.abs() > feel.rest { By::Nobody { speed } } else { By::Edge };
    }

    /// What time alone changes: a wheel that stands still says nothing.
    pub fn tick(&mut self, feel: &Feel, now: Micros, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        match self.by {
            By::Edge | By::Hand { .. } => {}
            By::Throw { from, forwards } => {
                let speed = self.speed(feel, now);
                let over = if forwards { speed <= deck().max(feel.rest) } else { speed >= -feel.rest };
                if over {
                    self.release(feel, from, speed, out);
                }
            }
            By::Nobody { speed: slowest } => {
                let speed = self.speed(feel, now);
                // Slow enough, turned round, or faster than it was: somebody pushes it.
                let pushed = speed * slowest < 0.0 || speed.abs() > slowest.abs() + feel.rest;
                self.by = if speed.abs() <= feel.rest || pushed {
                    By::Edge
                } else {
                    By::Nobody { speed: if speed.abs() < slowest.abs() { speed } else { slowest } }
                };
            }
        }
    }

    /// Nothing more comes from the wheel. A hand and a throw end here.
    pub fn lost(&mut self, feel: &Feel, out: &mut Vec<Does>) {
        if let By::Hand { from } | By::Throw { from, .. } = self.by {
            self.release(feel, from, 0.0, out);
        }
        // The steps go on from the same place when the wheel is back.
        self.by = By::Edge;
        self.seen.clear();
    }
}
