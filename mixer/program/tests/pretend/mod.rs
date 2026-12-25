//! A pretended board of the mixer's knobs. Made by hand, it is no more than a list of numbers: it has no contacts and no
//! trembling. Behind [`Board::real`] are the real rules of the board, `board/mixer-watch`, with voltages that tremble.
#![allow(dead_code, reason = "each test uses a part of it")]

use board_message::mixer::{Choice, KEPT, KNOBS, Key, Knob, Message, Orders, PLACES};
use board_message::{Change, Flags, SIZE};
use board_mixer_watch::pins::{CHANNEL, EFFECT, Use, gp, way};
use board_mixer_watch::{GROUND_WAY, LOOK, Looks, nominal};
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
    real: Option<Real>,
}

/// The rules that run on the chip, and what its converters and pins see.
struct Real {
    board: board_mixer_watch::Board,
    /// The voltage at each way of each converter, in its own codes.
    volts: [[u16; 8]; 3],
    pins: u32,
    turn: u8,
    /// The next look and the next moment in which USB takes a message, on the board's clock.
    look: u32,
    usb: u32,
    dice: Dice,
}

impl Real {
    fn new(boot: u16) -> Real {
        let mut volts = [[2048; 8]; 3];
        volts.iter_mut().for_each(|ways| ways[GROUND_WAY] = 0);
        volts[EFFECT.0][EFFECT.1] = nominal(0, 6);
        volts[CHANNEL.0][CHANNEL.1] = nominal(0, 3);
        let board = board_mixer_watch::Board::new(boot, Flags(Flags::SIMULATED));
        Real { board, volts, pins: u32::MAX, turn: 0, look: 0, usb: 0, dice: Dice(boot.into()) }
    }

    fn says(&mut self, now: u32, hands: &Message, hangs: bool) -> Option<Message> {
        for (knob, place) in Knob::ALL.into_iter().zip(hands.places) {
            // A real knob stops a little before each end of its track: 30 codes. The board cuts off 61.
            let (converter, way) = way(knob);
            self.volts[converter][way] = match place {
                0 => 30,
                PLACES => 4_065,
                place => 61 + (u32::from(place) * 3_973 / u32::from(PLACES)) as u16,
            };
        }
        let answers = hands.flags.has(Flags::WHEEL);
        while self.look <= now {
            let codes = [0, 1].map(|i| {
                [0, 1, 2].map(|converter: usize| {
                    let volts: u16 = self.volts[converter][2 * usize::from(self.turn) + i];
                    let noise = self.dice.from(0, 2) as u16;
                    answers.then(|| (volts + noise).saturating_sub(1).min(4_095))
                })
            });
            self.board.look(self.look, &Looks { pins: self.pins, turn: self.turn, codes });
            self.turn = (self.turn + 1) % Looks::TURNS;
            self.look += LOOK;
        }
        if hangs || now < self.usb {
            return None;
        }
        let message = self.board.draft()?;
        self.board.sent(&message);
        self.usb = now + 1000;
        Some(message)
    }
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
        Board { start: now, message, made: Vec::new(), changed: true, said: None, hangs: false, real: None }
    }

    /// The same with the real rules.
    pub fn real(now: Nanos, boot: u16) -> Board {
        Board { real: Some(Real::new(boot)), ..Board::new(now, boot) }
    }

    /// The knobs of this board tremble, and its buttons need some milliseconds.
    pub fn is_real(&self) -> bool {
        self.real.is_some()
    }

    /// Starts again, as after its cable was out. The knobs stand where they stood.
    pub fn starts(&mut self, now: Nanos) {
        let places = self.message.places;
        let boot = self.message.boot.wrapping_add(1);
        *self = if self.is_real() { Board::real(now, boot) } else { Board::new(now, boot) };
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
        if let Some(real) = &mut self.real {
            let pin = 1 << gp(Use::Key(key));
            real.pins = if down { real.pins & !pin } else { real.pins | pin };
        }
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

    /// The mixer says what the lights should do, and wants its number back.
    pub fn ordered(&mut self, orders: &Orders, now: Nanos) {
        self.changed |= self.message.reply != orders.request;
        self.message.reply = orders.request;
        let now = self.time(now);
        if let Some(real) = &mut self.real {
            real.board.orders(now, &orders.write()).expect("orders that the board can read");
        }
    }

    /// As the real one: a message at each change, and at least every 10 ms.
    pub fn says(&mut self, now: Nanos) -> Option<[u8; SIZE]> {
        let time = self.time(now);
        if let Some(real) = &mut self.real {
            return real.says(time, &self.message, self.hangs).map(|message| message.write());
        }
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
