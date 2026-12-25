//! When things really happen. Every thread wakes up a little late, sometimes a lot, and a program that is frozen doesn't run
//! at all.

use crate::dice::Dice;
use crate::plan::{Drift, Failure, Plan, What, Who};
use mixer_core::Channel;
use mixer_live::Nanos;

pub const US: Nanos = 1_000;
pub const MS: Nanos = 1_000_000;

pub fn nanos(seconds: f64) -> Nanos {
    (seconds * 1e9) as Nanos
}

/// Between so many of these.
pub fn some(dice: &mut Dice, low: f64, high: f64, unit: Nanos) -> Nanos {
    (dice.between(low, high) * unit as f64) as Nanos
}

/// The threads of one program: how late they come, and when they don't run.
#[derive(Debug, Clone)]
pub struct Threads {
    dice: Dice,
    frozen: Vec<(Nanos, Nanos)>,
    busy: Vec<(Nanos, Nanos)>,
    /// Entries of the two lists that are over.
    done: [usize; 2],
}

impl Threads {
    pub fn new(plan: &Plan, who: Who, seed: u64) -> Threads {
        let spans = |is: &dyn Fn(What) -> bool| {
            let these = plan.failures.iter().filter(|failure| is(failure.what));
            let mut spans: Vec<_> = these.map(|f: &Failure| (nanos(f.at), nanos(f.at + f.lasts))).collect();
            spans.sort_unstable();
            spans
        };
        let name = match who {
            Who::Player(Channel::A) => "threads of A",
            Who::Player(Channel::B) => "threads of B",
            Who::Mixer => "threads of the mixer",
        };
        Threads {
            dice: Dice::of(seed, name),
            frozen: spans(&|what| what == What::Freeze(who)),
            busy: spans(&|what| what == What::Busy),
            done: [0; 2],
        }
    }

    pub fn dice(&mut self) -> &mut Dice {
        &mut self.dice
    }

    fn is_busy(&mut self, now: Nanos) -> bool {
        // The threads of one program ask for moments that go on, apart from some milliseconds.
        let over = now.saturating_sub(1_000 * MS);
        while self.busy.get(self.done[0]).is_some_and(|(_, to)| *to < over) {
            self.done[0] += 1;
        }
        self.busy[self.done[0]..].iter().take_while(|(from, _)| *from <= now).any(|(_, to)| now < *to)
    }

    /// When a thread runs that has something to do from `now` on.
    pub fn wakes(&mut self, now: Nanos) -> Nanos {
        let late = if self.is_busy(now) && self.dice.chance(0.3) {
            // Half of them wait less than 6 ms, and the worst ones 50.
            let far = self.dice.unit();
            (far * far * far * 50.0 * MS as f64) as Nanos
        } else if self.dice.chance(0.001) {
            (self.dice.unit() * 1.5 * MS as f64) as Nanos
        } else {
            0
        };
        let small = (self.dice.between(3.0, 80.0) * US as f64) as Nanos;
        self.not_frozen(now + small + late)
    }

    /// When a thread that runs has done something that needs this long. The processor can be taken away in the middle.
    pub fn works(&mut self, now: Nanos, long: Nanos) -> Nanos {
        let late = if self.is_busy(now) && self.dice.chance(0.02) {
            (self.dice.unit() * 50.0 * MS as f64) as Nanos
        } else {
            0
        };
        self.not_frozen(now + long + late)
    }

    fn not_frozen(&mut self, mut now: Nanos) -> Nanos {
        let over = now.saturating_sub(1_000 * MS);
        while self.frozen.get(self.done[1]).is_some_and(|(_, to)| *to < over) {
            self.done[1] += 1;
        }
        for (from, to) in &self.frozen[self.done[1]..] {
            if *from > now {
                break;
            }
            if now < *to {
                // All threads go on at the same moment, and nobody knows which one is the first.
                now = to + (self.dice.unit() * self.dice.unit() * 3.0 * MS as f64) as Nanos;
            }
        }
        now
    }
}

/// A clock that isn't the one of the computer. It counts blocks.
#[derive(Debug, Clone)]
pub struct Ticks {
    drift: Drift,
    step: usize,
    /// How long a block would last on the clock of the computer.
    block: f64,
    moment: f64,
}

impl Ticks {
    pub fn new(drift: &Drift, start: Nanos, frames: usize, rate: u32) -> Ticks {
        let block = frames as f64 * 1e9 / f64::from(rate);
        Ticks { drift: drift.clone(), step: 0, block, moment: start as f64 }
    }

    /// The beginning of this block.
    pub fn now(&self) -> Nanos {
        self.moment as Nanos
    }

    fn long(&mut self) -> f64 {
        while self.drift.get(self.step + 1).is_some_and(|(since, _)| since * 1e9 <= self.moment) {
            self.step += 1;
        }
        let ppm =
            self.drift.get(self.step).filter(|(since, _)| since * 1e9 <= self.moment).map_or(0.0, |(_, ppm)| *ppm);
        self.block / (1.0 + ppm * 1e-6)
    }

    pub fn end(&mut self) -> Nanos {
        (self.moment + self.long()) as Nanos
    }

    pub fn next(&mut self) {
        self.moment += self.long();
    }
}
