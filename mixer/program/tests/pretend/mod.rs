//! A pretended board of the mixer's knobs. It is made by hand and is no more than a list of numbers: it has no contacts and no
//! trembling. The real rules of the board, `board/mixer-watch`, can take its place behind the same few calls.
#![allow(dead_code, reason = "each test uses a part of it")]

use board_message::mixer::{Choice, KEPT, KNOBS, Key, Knob, Message};
use board_message::{Change, Flags, SIZE};
use mixer_live::Nanos;

pub const MS: Nanos = 1_000_000;

pub struct Board {
    /// The moment of its start.
    start: Nanos,
    message: Message,
    /// Its button, down or up, and when on its own clock.
    made: Vec<(Key, bool, u32)>,
    changed: bool,
    said: Option<Nanos>,
    /// It hangs: it is plugged in and says nothing.
    pub hangs: bool,
}

impl Board {
    pub fn new(now: Nanos, boot: u16) -> Board {
        let mut places = [2_048; KNOBS];
        for (knob, place) in [(Knob::SliderA, 4_095), (Knob::SliderB, 0), (Knob::Main, 2_900), (Knob::Phones, 2_900)] {
            places[usize::from(knob.number())] = place;
        }
        let message = Message {
            flags: Flags(Flags::SIMULATED | Flags::WHEEL),
            boot,
            number: 0,
            reply: 0,
            time: 0,
            total: 0,
            down: 0,
            turns: 0,
            places,
            ignored: 0,
            choice: Choice { effect: 1, channel: 1 },
            last: [None; KEPT],
        };
        Board { start: now, message, made: Vec::new(), changed: true, said: None, hangs: false }
    }

    /// Starts again, as after its cable was out. The knobs stand where they stood.
    pub fn starts(&mut self, now: Nanos) {
        let places = self.message.places;
        let boot = self.message.boot.wrapping_add(1);
        *self = Board::new(now, boot);
        self.message.places = places;
    }

    fn time(&self, now: Nanos) -> u32 {
        (now.saturating_sub(self.start) / 1000) as u32
    }

    pub fn key(&mut self, key: Key, down: bool, now: Nanos) {
        self.message.total += 1;
        self.message.down = self.message.down & !(1 << key.number()) | u16::from(down) << key.number();
        self.made.push((key, down, self.time(now)));
        self.changed = true;
    }

    pub fn tap(&mut self, key: Key, now: Nanos) {
        self.key(key, true, now);
        self.key(key, false, now);
    }

    pub fn turn(&mut self, knob: Knob, place: u16) {
        self.message.places[usize::from(knob.number())] = place;
        self.changed = true;
    }

    pub fn place(&self, knob: Knob) -> u16 {
        self.message.places[usize::from(knob.number())]
    }

    pub fn converter(&mut self, answers: bool) {
        self.message.flags = Flags(Flags::SIMULATED | if answers { Flags::WHEEL } else { 0 });
        self.changed = true;
    }

    pub fn has_converter(&self) -> bool {
        self.message.flags.has(Flags::WHEEL)
    }

    pub fn reply(&mut self, request: u16) {
        self.changed |= self.message.reply != request;
        self.message.reply = request;
    }

    /// As the real one: a message at each change, and at least every 10 ms.
    pub fn says(&mut self, now: Nanos) -> Option<[u8; SIZE]> {
        if self.hangs || !self.changed && self.said.is_some_and(|said| now < said + 10 * MS) {
            return None;
        }
        (self.changed, self.said) = (false, Some(now));
        self.message.time = self.time(now);
        self.message.number = self.message.number.wrapping_add(1);
        for (place, (key, down, at)) in self.message.last.iter_mut().zip(self.made.iter().rev()) {
            *place =
                Some(Change { number: key.number(), down: *down, age: Some(self.message.time.saturating_sub(*at)) });
        }
        Some(self.message.write())
    }
}

/// Numbers that look random, and are the same in every run.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }

    /// From `low` to `high`, with both.
    pub fn from(&mut self, low: u64, high: u64) -> u64 {
        low + self.roll() % (high - low + 1)
    }

    pub fn one_in(&mut self, many: u64) -> bool {
        self.from(1, many) == 1
    }
}
