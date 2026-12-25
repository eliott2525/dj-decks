//! A real wheel, from its steps to a hand on the record or a nudge (rules B3 to B7 of `../SPEC.md`).
use crate::{Does, Edge, Feel, Micros, Top};
use std::collections::VecDeque;

/// Steps are remembered this many times. At one a millisecond, it is more than [`Feel::over`] ever needs.
const KEPT: usize = 1024;
/// A wheel that turns says so each millisecond. When it says nothing for longer than this, and other messages come, it
/// stands still. Before that, its next message may only be late.
const LATE: Micros = 5_000;

/// Who moves the wheel now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    /// Nobody holds its top. When it turns, that is the edge: a nudge.
    Edge,
    /// A hand is on top. It came down when the wheel stood at `from`.
    Hand { from: f64 },
    /// The hand threw it and is gone. The record turns on with the wheel, until that is as slow as the deck.
    Throw { from: f64, forwards: bool },
    /// The record is with the deck again, and the wheel only runs out. That is no nudge. `slowest`: its slowest speed so
    /// far. `None`: the wheel was away, and nobody knows yet how it turns.
    Nobody { slowest: Option<f64> },
}

#[derive(Debug)]
pub(crate) struct Jog {
    by: By,
    /// Where the wheel stood, and when. The newest is last.
    seen: VecDeque<(Micros, f64)>,
    /// Where it was said to stand the last time.
    said: f64,
    /// Where it stands without the trembling of the sensor. It only moves when the wheel leaves [`Feel::still`].
    place: f64,
}

impl Jog {
    pub fn new() -> Jog {
        Jog { by: By::Edge, seen: VecDeque::new(), said: 0.0, place: 0.0 }
    }

    /// The speed over the last [`Feel::over`], for a wheel that said everything up to the moment `known`. `None`: it
    /// hasn't been watched for that long.
    fn speed(&self, feel: &Feel, known: Micros) -> Option<f64> {
        let (last, to) = *self.seen.back()?;
        let until = if known > last + LATE { known } else { last };
        let from = until.checked_sub(feel.over())?;
        let before = self.seen.iter().rposition(|(at, _)| *at <= from)?;
        let (at, place) = self.seen[before];
        // When messages were lost, it turned evenly meanwhile, as far as anybody can know.
        let then = match self.seen.get(before + 1) {
            Some((next, there)) => place + (there - place) * (from - at) as f64 / (next - at) as f64,
            None => place,
        };
        Some(feel.speed(to - then, feel.over()))
    }

    fn see(&mut self, at: Micros) {
        while self.seen.len() >= KEPT {
            self.seen.pop_front();
        }
        match self.seen.back_mut() {
            // Two places at one moment: the last one counts.
            Some((last, place)) if at <= *last => *place = self.said,
            _ => self.seen.push_back((at, self.said)),
        }
    }

    /// The board says that the wheel stands at this step now.
    pub fn turned(&mut self, feel: &Feel, place: i64, at: Micros, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        self.said = place as f64;
        self.see(at);
        let was = self.place;
        self.place = was.clamp(self.said - feel.still, self.said + feel.still);
        let moved = self.place - was;
        match self.by {
            By::Edge if moved != 0.0 => {
                // On a CDJ too, one turn moves a paused track as far as a record: 1.8 seconds.
                out.push(Does::Nudge(Edge { plays: feel.at_the_edge(moved), stands: feel.on_top(moved) }));
            }
            By::Hand { from } if moved != 0.0 => out.push(self.top(feel, from, Top::Holds)),
            By::Throw { from, .. } if moved != 0.0 => out.push(self.top(feel, from, Top::Throws)),
            _ => {}
        }
        self.tick(feel, at, deck, out);
    }

    fn top(&self, feel: &Feel, from: f64, top: Top) -> Does {
        Does::Hand { gone: feel.on_top(self.place - from), top }
    }

    /// A hand comes down on top. When it stops a throw, that touch ends here.
    pub fn down(&mut self, out: &mut Vec<Does>) {
        self.by = By::Hand { from: self.place };
        out.push(Does::Hand { gone: 0.0, top: Top::Down });
    }

    /// The hand is gone. `known`: a finger let go, and the wheel can still tell how it turns.
    pub fn up(&mut self, feel: &Feel, now: Micros, known: bool, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        let By::Hand { from } = self.by else { return };
        let speed = self.speed(feel, now).unwrap_or(0.0);
        let deck = deck();
        if known && speed.abs() >= feel.push && (speed - deck).abs() >= feel.push {
            self.by = By::Throw { from, forwards: speed > deck };
            out.push(self.top(feel, from, Top::Throws));
        } else {
            self.release(feel, from, speed, out);
        }
    }

    fn release(&mut self, feel: &Feel, from: f64, speed: f64, out: &mut Vec<Does>) {
        out.push(self.top(feel, from, Top::Up));
        self.by = if speed.abs() > feel.rest { By::Nobody { slowest: Some(speed) } } else { By::Edge };
    }

    /// What time alone changes: a wheel that stands still says nothing. `known`: the moment of the last message.
    pub fn tick(&mut self, feel: &Feel, known: Micros, deck: impl Fn() -> f64, out: &mut Vec<Does>) {
        if self.seen.is_empty() {
            self.see(known);
        }
        let Some(speed) = self.speed(feel, known) else { return };
        match self.by {
            By::Edge | By::Hand { .. } => {}
            By::Throw { from, forwards } => {
                let over = if forwards { speed <= deck().max(feel.rest) } else { speed >= -feel.rest };
                if over {
                    self.release(feel, from, speed, out);
                }
            }
            By::Nobody { slowest } => {
                let slowest = slowest.unwrap_or(speed);
                // Slow enough, turned round, or faster than it was: somebody pushes it.
                let pushed = speed * slowest < 0.0 || speed.abs() > slowest.abs() + feel.rest;
                self.by = if speed.abs() <= feel.rest || pushed {
                    By::Edge
                } else {
                    By::Nobody { slowest: Some(if speed.abs() < slowest.abs() { speed } else { slowest }) }
                };
            }
        }
    }

    pub fn has_hand(&self) -> bool {
        matches!(self.by, By::Hand { .. })
    }

    /// Nothing more comes from the wheel. A hand and a throw end here.
    pub fn lost(&mut self, feel: &Feel, out: &mut Vec<Does>) {
        if let By::Hand { from } | By::Throw { from, .. } = self.by {
            self.release(feel, from, 0.0, out);
        }
        // The steps go on from the same place when the wheel is back. It can still turn from a throw then.
        self.by = By::Nobody { slowest: None };
        self.seen.clear();
    }
}
