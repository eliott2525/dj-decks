//! A pretended panel: hands, wires with noise, converters, and the board behind them.
#![allow(dead_code, reason = "each test uses a part of it")]
use board_message::Flags;
use board_message::mixer::{Key, Knob, Message, Orders};
use board_mixer_watch::pins::{CHANNEL, EFFECT, Use, WAYS, gp, way};
use board_mixer_watch::*;

/// Resistance of a knob in its middle times the capacitor at the converter, in microseconds: 2.5 kΩ and 100 nF.
pub const WIRE: f64 = 250.0;

/// The capacitor beside each wiper, and the one inside the converter that takes a bit of its voltage along to the next way
/// (MCP3208 data sheet p. 4), in farads. The resistor from each wiper to ground, in ohms.
pub const HOLDS: f64 = 100e-9;
pub const TAKES: f64 = 20e-12;
pub const DOWN: f64 = 220e3;

/// Always the same numbers after the same start.
pub struct Random(pub u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Below 1, and never 0.
    pub fn part(&mut self) -> f64 {
        ((self.next() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }

    /// Real noise, with its rare large values: half of its square is spread as a logarithm.
    pub fn noise(&mut self) -> f64 {
        (-2.0 * self.part().ln()).sqrt() * (std::f64::consts::TAU * self.part()).cos()
    }
}

pub struct Bench {
    pub board: Board,
    pub now: u32,
    pub pins: u32,
    /// The voltage at each way of each converter, in codes. `None`: this converter doesn't answer.
    pub volts: [[f64; 8]; 3],
    pub answers: [bool; 3],
    /// The noise of one measurement, in codes. 0.5 is what the data sheet says.
    pub noise: f64,
    pub random: Random,
    /// The wire from this knob to the converter is broken. Its voltage in `volts` is then what the capacitor holds.
    pub loose: Option<Knob>,
    /// The resistor from this wiper to ground, in ohms.
    pub down: f64,
    turn: u8,
}

impl Bench {
    /// Nothing is pressed, all knobs are in the middle, the effect is the echo, for channel A.
    pub fn new(now: u32) -> Bench {
        let mut volts = [[2048.0; 8]; 3];
        (volts[0][GROUND_WAY], volts[1][GROUND_WAY], volts[2][GROUND_WAY]) = (0.0, 0.0, 0.0);
        let mut bench = Bench {
            board: Board::new(7, Flags::default()),
            now,
            pins: u32::MAX,
            volts,
            answers: [true; 3],
            noise: 0.0,
            random: Random(0x9e37_79b9_7f4a_7c15),
            loose: None,
            down: DOWN,
            turn: 0,
        };
        bench.switches(1, 1);
        bench
    }

    pub fn switches(&mut self, effect: u8, channel: u8) {
        self.volts[EFFECT.0][EFFECT.1] = nominal(effect - 1, 6).into();
        self.volts[CHANNEL.0][CHANNEL.1] = nominal(channel - 1, 3).into();
    }

    pub fn volt(&mut self, knob: Knob) -> &mut f64 {
        let (converter, way) = way(knob);
        &mut self.volts[converter][way]
    }

    pub fn pin(&mut self, is: Use, high: bool) {
        let bit = 1 << gp(is);
        self.pins = if high { self.pins | bit } else { self.pins & !bit };
    }

    pub fn press(&mut self, key: Key, down: bool) {
        self.pin(Use::Key(key), !down);
    }

    /// One look. Gives the message that went out, if there was a reason for one.
    pub fn look(&mut self) -> Option<Message> {
        self.now = self.now.wrapping_add(LOOK);
        if let Some(knob) = self.loose
            && way(knob).1 / 2 == usize::from(self.turn)
        {
            // What the resistor took since the last measurement. Then the converter comes with the voltage of the way before.
            let (converter, way) = way(knob);
            let before = self.volts[converter][(way + WAYS - 1) % WAYS];
            let held = &mut self.volts[converter][way];
            *held *= (-f64::from(LOOK) * 1e-6 * f64::from(Looks::TURNS) / (self.down * HOLDS)).exp();
            *held += (before - *held) * TAKES / HOLDS;
        }
        let mut codes = [[None; 3]; 2];
        for (i, codes) in codes.iter_mut().enumerate() {
            for (converter, code) in codes.iter_mut().enumerate() {
                let volts = self.volts[converter][2 * usize::from(self.turn) + i];
                let noise = if self.noise > 0.0 { self.noise * self.random.noise() } else { 0.0 };
                *code = self.answers[converter].then(|| (volts + noise).round().clamp(0.0, 4095.0) as u16);
            }
        }
        self.board.look(self.now, &Looks { pins: self.pins, turn: self.turn, codes });
        self.turn = (self.turn + 1) % Looks::TURNS;
        let message = self.board.draft()?;
        self.board.sent(&message);
        Some(message)
    }

    /// Looks for this long, and gives all messages with their moment.
    pub fn run(&mut self, micros: u32) -> Vec<(u32, Message)> {
        (0..micros / LOOK).filter_map(|_| self.look().map(|message| (self.now, message))).collect()
    }

    pub fn orders(&mut self, orders: Orders) {
        self.board.orders(self.now, &orders.write()).unwrap();
    }
}
