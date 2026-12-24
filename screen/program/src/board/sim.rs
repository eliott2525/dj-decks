//! A pretended button board, and the recordings of one, for the robot. Only the hands are made up: they go through the real
//! rules of the board, its real messages and the real `Reader`. No USB and no Linux.
use super::Link;
use crate::clock::{MS, Nanos, SECOND};
use board_message::{Button, Orders};
use board_tapes::{Line, Stage, Tape};
use std::collections::VecDeque;

/// Steps of the wheel in one turn.
const TURN: f64 = 16_384.0;
/// The player looks this often whether nothing comes.
const QUIET: Nanos = 20 * MS;
/// A recording can last this long, in microseconds.
const LONGEST: u64 = 600_000_000;
/// The wheel changes its speed in steps this long.
const SMOOTH: u64 = 2_000;

/// A board whose cable ends here. Time passes for it as the robot says.
pub struct Sim {
    pub link: Link,
    stage: Option<Stage>,
    /// The moment that is 0 for the stage.
    start: Nanos,
    /// What arrives later, from a recording.
    tape: VecDeque<(Nanos, Line)>,
    /// The next time to say that nothing came.
    quiet: Nanos,
    /// Turns a second.
    speed: f64,
    boot: u16,
}

/// What a pretended hand does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Move {
    Plug,
    Unplug,
    /// The program of the board stands still.
    Hang,
    /// It starts again.
    Start,
    Contact(Button, bool),
    /// Clicks of the Browse knob, and how many a second.
    Browse(i32, f64),
    /// The tempo slider, from 0 to 100.
    Slide(f64),
    /// The wheel gets to this many turns a second in this many milliseconds.
    Wheel(f64, u64),
    /// The sensor of the wheel answers, or not.
    Sensor(bool),
}

impl Sim {
    pub fn new(link: Link, now: Nanos) -> Sim {
        Sim { link, stage: None, start: now, tape: VecDeque::new(), quiet: now, speed: 0.0, boot: 0x1a2b }
    }

    /// Something that a hand does now.
    pub fn does(&mut self, what: Move, now: Nanos) -> Result<(), String> {
        if !self.tape.is_empty() {
            return Err("a recording still plays".into());
        }
        if self.stage.is_none() && what != Move::Plug {
            return Err("write 'board plug' first".into());
        }
        let stage = self.stage.get_or_insert_with(|| {
            self.start = now;
            let mut stage = Stage::empty(1);
            stage.wheel(true, 0);
            stage.answers = false;
            stage
        });
        let at = ((now - self.start) / 1000).max(stage.now());
        match what {
            // The board has no power without its cable, so it starts.
            Move::Plug | Move::Start => {
                self.boot = self.boot.wrapping_add(1);
                stage.start(at, self.boot);
                if what == Move::Plug {
                    stage.plug(at);
                }
            }
            Move::Unplug => {
                stage.unplug(at);
                stage.hang(at);
            }
            Move::Hang => stage.hang(at),
            Move::Contact(button, down) => {
                if button != Button::Hand && !Stage::keys().contains(&button) {
                    return Err(format!("the board has no button '{}'", button.name()));
                }
                stage.contact(button, down, at, 0);
            }
            Move::Browse(clicks, rate) => stage.browse(clicks, at, (1e6 / rate) as u64),
            Move::Slide(to) => stage.slide([(to / 100.0 * 4095.0).round() as u16; 2], at),
            Move::Wheel(to, ms) => {
                let (from, steps) = (self.speed, (ms * 1000 / SMOOTH).max(1));
                for step in 1..=steps {
                    let speed = from + (to - from) * step as f64 / steps as f64;
                    stage.spin((speed * TURN).round() as i32, at + (step - 1) * SMOOTH);
                }
                self.speed = to;
            }
            Move::Sensor(there) => stage.wheel(there, at),
        }
        Ok(())
    }

    /// How long this takes until it is over.
    pub fn lasts(what: Move) -> Nanos {
        match what {
            Move::Browse(clicks, rate) => (f64::from(clicks.unsigned_abs()) / rate * SECOND as f64) as Nanos,
            Move::Wheel(_, ms) => ms * MS,
            _ => 0,
        }
    }

    /// A recording begins now. Says how long it is.
    pub fn tape(&mut self, tape: &Tape, now: Nanos) -> Result<Nanos, String> {
        if self.stage.is_some() || !self.tape.is_empty() {
            return Err("a pretended board is there, or a recording still plays".into());
        }
        let first = tape.lines.first().map_or(0, |(at, _)| *at);
        if tape.lines.iter().any(|(at, _)| at.checked_sub(first).is_none_or(|at| at > LONGEST)) {
            return Err("a recording is at most 10 minutes long, and its times never go back".into());
        }
        self.tape = tape.lines.iter().map(|(at, line)| (now + (at - first) * 1000, line.clone())).collect();
        self.quiet = now;
        Ok(self.tape.back().map_or(0, |(at, _)| at - now))
    }

    /// The next moment, up to `end`, at which something can arrive or must be said. Call [`Sim::hear`] then.
    pub fn next(&self, end: Nanos) -> Nanos {
        let tape = self.tape.front().map_or(end, |(at, _)| *at);
        // A pretended message arrives at a whole millisecond, and the stage knows it one look of 0.1 ms later.
        let look = |stage: &Stage| self.start + ((stage.now() + 900) / 1000 * 1000 + 100) * 1000;
        let stage = self.stage.as_ref().map_or(end, look);
        tape.min(stage).min(self.quiet).min(end)
    }

    /// `now`: the clock of the player. `until`: the moment that was asked for, when the player is a little late.
    pub fn hear(&mut self, now: Nanos, until: Nanos) {
        let mut lines: Vec<Line> = Vec::new();
        while let Some((_, line)) = self.tape.pop_front_if(|(at, _)| *at <= until) {
            lines.push(line);
        }
        if let Some(stage) = &mut self.stage {
            stage.run(until.saturating_sub(self.start) / 1000);
            lines.extend(stage.take_lines().into_iter().map(|(_, line)| line));
        }
        let came = !lines.is_empty();
        for line in lines {
            match line {
                Line::Opened => self.link.opened(now),
                Line::Message(bytes) => self.link.message(now, &bytes),
                Line::Closed => self.link.closed(now),
                Line::End => {}
            }
        }
        if came || until >= self.quiet {
            self.link.quiet(now);
            self.quiet = until + QUIET;
        }
        if let Some(bytes) = self.link.lights(now)
            && let Some(stage) = &mut self.stage
        {
            let orders = Orders::read(&bytes).expect("our own bytes");
            stage.orders(orders, stage.now());
        }
    }

    /// The lights that shine on the pretended board now, as a set of buttons.
    pub fn shines(&self) -> Option<String> {
        let (_, lights) = self.stage.as_ref()?.lights().last()?;
        Some(board_message::Buttons(u32::from(*lights)).to_string())
    }
}
