use std::collections::BTreeMap;

use board_message::{Button, Flags, Orders, SIZE};
use board_watch::pins::{KEYS, Use, gp};
use board_watch::{Board, LOOK, Looks, TURN};

use crate::tape::{Line, Tape};

/// Numbers that look random, and are the same each time.
#[derive(Debug, Clone)]
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ x >> 31
    }

    /// From `low` to `high`, both included.
    pub fn from(&mut self, low: u64, high: u64) -> u64 {
        low + self.roll() % (high - low + 1)
    }
}

/// What the pretended finger did: the button, down or up, and when, in microseconds.
pub type Truth = (Button, bool, u64);

#[derive(Debug, Clone, Copy)]
enum Move {
    Pin(u8, bool),
    Slide([u16; 2]),
    /// Steps per second.
    Spin(i32),
    Sensor(bool),
    Unplug,
    Plug,
    Start(u16),
    Hang,
    Lose(bool),
    Orders([u8; Orders::SIZE]),
}

/// A pretended board with pretended contacts, a pretended cable, and a player that writes down what arrives. All times are
/// microseconds since the beginning, on the clock of the player.
pub struct Stage {
    dice: Dice,
    now: u64,
    moves: BTreeMap<u64, Vec<Move>>,
    truth: Vec<Truth>,
    pins: u32,
    tempo: [u16; 2],
    noise: u16,
    sensor: bool,
    spin: i32,
    /// In thousandths of a step.
    angle: i64,
    board: Option<Board>,
    first_total: u32,
    /// The board's clock when the player's shows 0.
    clock: u32,
    plugged: bool,
    losing: bool,
    /// The one message that waits in the board until the player asks for it.
    loaded: Option<[u8; SIZE]>,
    lines: Vec<(u64, Line)>,
    lights: Vec<(u64, u16)>,
    /// The player says something to the board every 100 ms.
    pub answers: bool,
}

impl Stage {
    /// A board that is plugged in and started at 0, with all buttons up.
    pub fn new(seed: u64) -> Stage {
        let mut stage = Stage::empty(seed);
        stage.start(0, 0x1a2b);
        stage.plug(0);
        stage
    }

    /// No board yet: see [`start`](Stage::start) and [`plug`](Stage::plug).
    pub fn empty(seed: u64) -> Stage {
        // All pins at 3.3 V, except the hand.
        let pins = !(1 << gp(Use::Hand));
        Stage {
            dice: Dice(seed),
            now: 0,
            moves: BTreeMap::new(),
            truth: Vec::new(),
            pins,
            tempo: [2048; 2],
            noise: 2,
            sensor: false,
            spin: 0,
            angle: 0,
            board: None,
            first_total: 0,
            clock: 0,
            plugged: false,
            losing: false,
            loaded: None,
            lines: Vec::new(),
            lights: Vec::new(),
            answers: true,
        }
    }

    /// What the board's clock and its count of changes show at the beginning. For the places where they go round.
    pub fn begin_at(&mut self, clock: u32, total: u32) {
        (self.clock, self.first_total) = (clock, total);
    }

    fn plan(&mut self, at: u64, what: Move) {
        assert!(at >= self.now, "that moment is over");
        self.moves.entry(at).or_default().push(what);
    }

    /// A contact closes or opens at `at`, and trembles for `tremble` before it holds.
    pub fn contact(&mut self, button: Button, down: bool, at: u64, tremble: u64) {
        let pin = if button == Button::Hand { gp(Use::Hand) } else { gp(Use::Key(button)) };
        let high = (button == Button::Hand) == down;
        self.truth.push((button, down, at));
        self.plan(at, Move::Pin(pin, high));
        let (mut t, mut now) = (at, high);
        loop {
            t += self.dice.from(40, 900);
            if t >= at + tremble {
                break;
            }
            now = !now;
            self.plan(t, Move::Pin(pin, now));
        }
        if now != high {
            self.plan(at + tremble, Move::Pin(pin, high));
        }
    }

    pub fn press(&mut self, button: Button, at: u64, held: u64) {
        self.contact(button, true, at, 0);
        self.contact(button, false, at + held, 0);
    }

    /// `clicks` of the Browse knob, more than 0 for clockwise, one each `each` microseconds.
    pub fn browse(&mut self, clicks: i32, at: u64, each: u64) {
        let (first, second) = (gp(Use::BrowseA), gp(Use::BrowseB));
        let (first, second) = if clicks > 0 { (first, second) } else { (second, first) };
        for i in 0..u64::from(clicks.unsigned_abs()) {
            let t = at + i * each;
            for (part, pin, high) in [(0, first, false), (1, second, false), (2, first, true), (3, second, true)] {
                self.plan(t + part * each / 4, Move::Pin(pin, high));
            }
        }
    }

    /// The tempo slider goes to this place, 0 to 4,095, both tracks together or not.
    pub fn slide(&mut self, to: [u16; 2], at: u64) {
        self.plan(at, Move::Slide(to));
    }

    pub fn wheel(&mut self, there: bool, at: u64) {
        self.plan(at, Move::Sensor(there));
    }

    /// The wheel turns with this many steps a second from now on.
    pub fn spin(&mut self, speed: i32, at: u64) {
        self.plan(at, Move::Spin(speed));
    }

    pub fn unplug(&mut self, at: u64) {
        self.plan(at, Move::Unplug);
    }

    pub fn plug(&mut self, at: u64) {
        self.plan(at, Move::Plug);
    }

    /// The board gets power, or starts again.
    pub fn start(&mut self, at: u64, boot: u16) {
        self.plan(at, Move::Start(boot));
    }

    /// The program of the board stands still, until the next start.
    pub fn hang(&mut self, at: u64) {
        self.plan(at, Move::Hang);
    }

    /// What the board says in this time never reaches the player.
    pub fn lose(&mut self, from: u64, to: u64) {
        self.plan(from, Move::Lose(true));
        self.plan(to, Move::Lose(false));
    }

    pub fn orders(&mut self, orders: Orders, at: u64) {
        self.plan(at, Move::Orders(orders.write()));
    }

    pub fn run(&mut self, until: u64) {
        while self.now < until {
            let mut due = self.moves.split_off(&(self.now + 1));
            std::mem::swap(&mut due, &mut self.moves);
            for (at, what) in due.into_iter().flat_map(|(at, all)| all.into_iter().map(move |w| (at, w))) {
                self.make(at, what);
            }
            self.look();
            self.cable();
            self.now += u64::from(LOOK);
        }
    }

    fn make(&mut self, at: u64, what: Move) {
        match what {
            Move::Pin(pin, high) => self.pins = self.pins & !(1 << pin) | u32::from(high) << pin,
            Move::Slide(to) => self.tempo = to,
            Move::Spin(speed) => self.spin = speed,
            Move::Sensor(there) => self.sensor = there,
            Move::Unplug => {
                (self.plugged, self.loaded) = (false, None);
                self.lines.push((at, Line::Closed));
            }
            Move::Plug => {
                self.plugged = true;
                self.lines.push((at, Line::Opened));
            }
            Move::Start(boot) => {
                self.loaded = None;
                let board = Board::new(boot, Flags(Flags::SIMULATED));
                self.board = Some(board.with_total(self.first_total));
            }
            Move::Hang => self.board = None,
            Move::Lose(yes) => self.losing = yes,
            Move::Orders(bytes) => self.obey(&bytes),
        }
    }

    fn obey(&mut self, bytes: &[u8]) {
        let now = self.board_now();
        if let Some(board) = self.board.as_mut().filter(|_| self.plugged) {
            board.orders(now, bytes).expect("orders that the player made itself");
        }
    }

    fn board_now(&self) -> u32 {
        self.clock.wrapping_add(self.now as u32)
    }

    fn look(&mut self) {
        let now = self.board_now();
        self.angle += i64::from(self.spin) * i64::from(LOOK) / 1000;
        let trembles = self.dice.from(0, 8) as i64 - 4;
        let steps = (self.angle / 1000 + trembles).rem_euclid(i64::from(TURN)) as u16;
        let angle = self.sensor.then_some(steps);
        let noise = self.noise;
        let tempo = self.tempo.map(|t| {
            let wrong = self.dice.from(0, 2 * u64::from(noise)) as u16;
            (t + wrong).saturating_sub(noise).min(4095)
        });
        if self.answers && self.now.is_multiple_of(100_000) {
            self.obey(&Orders::default().write());
        }
        let Some(board) = &mut self.board else { return };
        board.look(now, &Looks { pins: self.pins, tempo, angle });
        let lights = board.lights();
        if self.lights.last().is_none_or(|(_, last)| *last != lights) {
            self.lights.push((self.now, lights));
        }
    }

    /// The board can put one message ready. Every millisecond the player asks for it.
    fn cable(&mut self) {
        if !self.plugged {
            return;
        }
        if self.now.is_multiple_of(1000)
            && let Some(bytes) = self.loaded.take()
            && !self.losing
        {
            self.lines.push((self.now, Line::Message(bytes)));
        }
        if let Some(board) = &mut self.board
            && self.loaded.is_none()
            && let Some(message) = board.draft()
        {
            board.sent(&message);
            self.loaded = Some(message.write());
        }
    }

    pub fn now(&self) -> u64 {
        self.now
    }

    pub fn dice(&mut self) -> &mut Dice {
        &mut self.dice
    }

    /// What the fingers really did, in the order of time.
    pub fn truth(&self) -> Vec<Truth> {
        let mut truth = self.truth.clone();
        truth.sort_by_key(|(.., at)| *at);
        truth
    }

    /// When the lights changed, and which are on since then.
    pub fn lights(&self) -> &[(u64, u16)] {
        &self.lights
    }

    /// Everything that arrived since the last time.
    pub fn take_lines(&mut self) -> Vec<(u64, Line)> {
        std::mem::take(&mut self.lines)
    }

    pub fn finish(mut self, title: &str, about: &str) -> Tape {
        self.lines.push((self.now, Line::End));
        Tape { title: title.into(), about: about.into(), simulated: true, lines: self.lines }
    }

    /// Buttons with a switch of their own.
    pub fn keys() -> [Button; KEYS.len()] {
        KEYS
    }
}
