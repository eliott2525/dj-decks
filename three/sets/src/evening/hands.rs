//! The knobs, and the thread of the mixer that hears of them: `mixer/program/src/hands.rs` in calculated time.

use super::time::{MS, US, some};
use super::{Evening, Next};
use crate::dice::Dice;
use mixer_core::Control;
use mixer_live::Nanos;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy)]
enum Line {
    Turn(Control, f32),
    /// The answer to this question.
    Ready(u64),
}

/// The thread in the mixer.
#[derive(Debug, Default)]
pub struct Hands {
    /// The last moment for which the controls have said where they are, on the clock of the mixer.
    pub known: Nanos,
    /// The controls have to be known after this moment.
    pub asked_by_card: Nanos,
    /// The last question of this connection: its number, and when it was asked.
    question: (u64, Option<Nanos>),
    lines: VecDeque<Line>,
    reads: bool,
    looks: bool,
}

/// Whoever moves the knobs.
#[derive(Debug)]
pub struct Person {
    dice: Dice,
    pub connected: bool,
    /// Where each control is that was ever moved.
    places: Vec<(Control, f32)>,
}

impl Person {
    pub fn new(seed: u64) -> Person {
        Person { dice: Dice::of(seed, "person"), connected: false, places: Vec::new() }
    }

    pub fn dice(&mut self) -> &mut Dice {
        &mut self.dice
    }
}

impl Evening<'_> {
    pub(super) fn turn(&mut self, i: usize) {
        let turn = self.plan.turns[i];
        self.judge.turn(turn.control, turn.value, self.now);
        match self.person.places.iter_mut().find(|(control, _)| *control == turn.control) {
            Some((_, value)) => *value = turn.value,
            None => self.person.places.push((turn.control, turn.value)),
        }
        if self.person.connected {
            self.send([Line::Turn(turn.control, turn.value)]);
        }
        if let Some(next) = self.plan.turns.get(i + 1) {
            self.at(super::nanos(next.at), Next::Turn(i + 1));
        }
    }

    /// A line goes to the mixer.
    fn send(&mut self, lines: impl IntoIterator<Item = Line>) {
        let Some(mixer) = &mut self.mixer else { return };
        mixer.hands.lines.extend(lines);
        if !mixer.hands.reads {
            mixer.hands.reads = true;
            let when = mixer.threads.wakes(self.now + 20 * US);
            self.at(when, Next::Reads(self.mixer_life));
        }
    }

    pub(super) fn hands_read(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        // Between two lines the card may look.
        let some = 1 + mixer.threads.dice().below(12);
        for _ in 0..some {
            match mixer.hands.lines.pop_front() {
                Some(Line::Turn(control, value)) => mixer.shared.turn(control, value),
                Some(Line::Ready(number)) => {
                    if let (true, Some(asked)) = (number == mixer.hands.question.0, mixer.hands.question.1) {
                        mixer.hands.known = asked;
                    }
                }
                None => break,
            }
        }
        mixer.hands.reads = !mixer.hands.lines.is_empty();
        if mixer.hands.reads {
            let when = mixer.threads.works(self.now, 5 * US);
            self.at(when, Next::Reads(life));
        }
    }

    /// The thread wakes up every 2 ms at least, and sees whether the card has a question.
    pub(super) fn look_for_questions(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        if !mixer.hands.looks {
            mixer.hands.looks = true;
            let after = mixer.threads.dice().between(0.0, 2.0 * MS as f64) as Nanos;
            let when = mixer.threads.wakes(self.now + after);
            self.at(when, Next::Asks(life));
        }
    }

    pub(super) fn hands_ask(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        mixer.hands.looks = false;
        if !self.person.connected {
            return;
        }
        let hands = &mut mixer.hands;
        if hands.question.1.is_none_or(|moment| moment <= hands.asked_by_card) {
            hands.question = (hands.question.0 + 1, Some(self.now - mixer.zero));
            let number = hands.question.0;
            let answers = self.now + some(&mut self.person.dice, 0.2, 15.0, MS);
            self.at(answers, Next::Answers(life, number));
        }
    }

    pub(super) fn person_answers(&mut self, number: u64) {
        if self.person.connected {
            let turns = self.person.places.iter().map(|(control, value)| Line::Turn(*control, *value));
            let lines: Vec<Line> = turns.chain([Line::Ready(number)]).collect();
            self.send(lines);
        }
    }

    /// The knobs find the mixer, and it asks them at once.
    pub(super) fn knobs(&mut self) {
        if self.hands_out > 0 || self.person.connected {
            return;
        }
        if let Some(mixer) = &mut self.mixer {
            self.person.connected = true;
            mixer.hands.question.1 = None;
            self.look_for_questions();
        }
    }
}
