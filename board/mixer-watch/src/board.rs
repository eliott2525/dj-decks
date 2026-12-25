use board_message::mixer::{AGE_MAX, Choice, KEPT, KNOBS, Key, Knob, Message, Orders};
use board_message::{Change, Flags, Unreadable};
use board_watch::{Click, Contact, KEY, Look};

use crate::pins::{CHANNEL, CHANNELS, CONVERTERS, EFFECT, EFFECTS, KEYS, Use, WAYS, gp, way};
use crate::{Converters, LIMITER, Place, Round, Switch, columns, lights::light};

/// The board speaks at least this often, in microseconds.
pub const HEARTBEAT: u32 = 10_000;
/// While a knob or a slider moves, it speaks this often.
pub const MOVING_BEAT: u32 = 1_000;
/// At the start, the board only looks for this long. Then it knows where everything stands, the turning switches too, and
/// speaks.
pub const SETTLE: u32 = 30_000;
/// Without orders for this long, the mixer's program has stopped, and all lights of the buttons blink.
pub const NO_ORDERS: u32 = 500_000;
/// A light that blinks is on for this long, and off for this long.
pub const BLINK: u32 = 250_000;

const KEY_PINS: [u8; KEYS.len()] = {
    let (mut pins, mut i) = ([0; KEYS.len()], 0);
    while i < KEYS.len() {
        pins[i] = gp(Use::Key(KEYS[i]));
        i += 1;
    }
    pins
};
const A: u8 = gp(Use::TimeA);
const B: u8 = gp(Use::TimeB);

/// What the chip read in one look: all pins, and two ways of each converter. After [`Looks::TURNS`] looks it has seen all
/// ways.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks {
    /// Bit 5 is 1 when GP5 is at 3.3 V.
    pub pins: u32,
    /// Which two ways these are: 2 x `turn` and the next one. The chip counts from 0 to 3.
    pub turn: u8,
    /// What each of the converters said, from 0 to 4,095. `None`: it didn't answer.
    pub codes: [[Option<u16>; CONVERTERS]; 2],
}

impl Looks {
    pub const TURNS: u8 = 4;

    /// What the chip would read from a whole panel in this turn, for pretended hands.
    pub fn at(panel: &Round, pins: u32, turn: u8) -> Looks {
        let turn = turn % Looks::TURNS;
        let codes = core::array::from_fn(|i| core::array::from_fn(|c| panel[c][2 * usize::from(turn) + i]));
        Looks { pins, turn, codes }
    }

    fn low(&self, gp: u8) -> bool {
        self.pins >> gp & 1 == 0
    }
}

#[derive(Debug, Clone, Copy)]
struct Past {
    number: u8,
    down: bool,
    at: u32,
    /// So long ago that the clock may have gone round since.
    old: bool,
}

/// Everything the board remembers.
#[derive(Debug, Clone)]
pub struct Board {
    boot: u16,
    flags: Flags,
    started: Option<u32>,
    now: u32,
    seen: Option<Seen>,
    down: u16,
    total: u32,
    last: [Option<Past>; KEPT],
    turns: u16,
    round: Round,
    converters: Converters,
    places: [Place; KNOBS],
    effect: Switch,
    channel: Switch,
    ignored: u8,
    number: u16,
    sent: Option<Message>,
    orders: Orders,
    /// The lights that stand still until the next orders.
    steady: u64,
    ordered: u32,
    alone: bool,
}

/// Needs a first look before it can exist.
#[derive(Debug, Clone)]
struct Seen {
    contacts: [Contact; KEYS.len()],
    time: board_watch::Knob,
}

impl Board {
    /// `boot` must be another number after each start. `flags` stay as they are, except those that the board sets itself.
    pub fn new(boot: u16, flags: Flags) -> Board {
        Board {
            boot,
            flags,
            started: None,
            now: 0,
            seen: None,
            down: 0,
            total: 0,
            last: [None; KEPT],
            turns: 0,
            round: [[None; WAYS]; CONVERTERS],
            converters: Converters::default(),
            places: Default::default(),
            effect: Switch::new(EFFECTS),
            channel: Switch::new(CHANNELS),
            ignored: 0,
            number: 0,
            sent: None,
            orders: Orders::default(),
            steady: 0,
            ordered: 0,
            alone: false,
        }
    }

    /// The totals begin here and not at 0. For the tests: a total goes round only after years.
    pub fn with_total(mut self, total: u32) -> Board {
        self.total = total;
        self
    }

    /// One look at everything, every [`LOOK`](crate::LOOK) microseconds. `now` may go round.
    pub fn look(&mut self, now: u32, looks: &Looks) {
        self.now = now;
        let started = *self.started.get_or_insert_with(|| {
            self.ordered = now;
            now
        });
        self.alone |= now.wrapping_sub(self.ordered) >= NO_ORDERS;
        for past in self.last.iter_mut().flatten() {
            past.old |= now.wrapping_sub(past.at) > AGE_MAX;
        }
        self.measured(now, looks);
        let Some(seen) = &mut self.seen else {
            if now.wrapping_sub(started) >= SETTLE {
                self.begin(now, looks);
            }
            return;
        };
        match seen.time.look(looks.low(A), looks.low(B)) {
            Click::Still => {}
            Click::Forward => self.turns = self.turns.wrapping_add(1),
            Click::Back => self.turns = self.turns.wrapping_sub(1),
            Click::BadStep => self.ignored = self.ignored.wrapping_add(1),
        }
        let looked: [Look; KEYS.len()] = core::array::from_fn(|i| seen.contacts[i].look(now, looks.low(KEY_PINS[i])));
        let down: [bool; KEYS.len()] = core::array::from_fn(|i| seen.contacts[i].is_down());
        for i in 0..KEYS.len() {
            match looked[i] {
                Look::Nothing => {}
                Look::Ignored => self.ignored = self.ignored.wrapping_add(1),
                Look::Changed(at) => self.changed(KEYS[i], down[i], at),
            }
        }
    }

    /// The voltages count after a whole round, because only then it is known which converters are right.
    fn measured(&mut self, now: u32, looks: &Looks) {
        let turn = usize::from(looks.turn % Looks::TURNS);
        for (i, codes) in looks.codes.iter().enumerate() {
            for (converter, code) in self.round.iter_mut().zip(codes) {
                converter[2 * turn + i] = code.map(|code| code.min(4095));
            }
        }
        if turn != usize::from(Looks::TURNS) - 1 {
            return;
        }
        let right = self.converters.look(&self.round);
        let round = &self.round;
        let code = |(converter, way): (usize, usize)| round[converter][way].filter(|_| right[converter]);
        for (knob, place) in Knob::ALL.into_iter().zip(&mut self.places) {
            if let Some(code) = code(way(knob)) {
                place.look(code);
            }
        }
        for (switch, way) in [(&mut self.effect, EFFECT), (&mut self.channel, CHANNEL)] {
            if let Some(code) = code(way) {
                switch.look(now, code);
            }
        }
    }

    fn begin(&mut self, now: u32, looks: &Looks) {
        let contacts = core::array::from_fn(|i| {
            let down = looks.low(KEY_PINS[i]);
            self.down |= u16::from(down) << KEYS[i].number();
            Contact::new(KEY, now, down)
        });
        self.seen = Some(Seen { contacts, time: board_watch::Knob::new(looks.low(A), looks.low(B)) });
    }

    fn changed(&mut self, key: Key, down: bool, at: u32) {
        let number = key.number();
        self.down = self.down & !(1 << number) | u16::from(down) << number;
        self.total = self.total.wrapping_add(1);
        self.last.rotate_right(1);
        self.last[0] = Some(Past { number, down, at, old: false });
        // Two buttons in one look can have begun in the other order. The list is in the order of their times.
        let mut i = 0;
        while let [Some(newer), Some(older)] = [self.last[i], self.last.get(i + 1).copied().flatten()] {
            // Only what the mixer hasn't been told can still change its place.
            let told = self.sent.map_or(self.total, |s| self.total.wrapping_sub(s.total)) as usize <= i + 1;
            if told || older.old || newer.at.wrapping_sub(older.at) <= u32::MAX / 2 {
                break;
            }
            self.last.swap(i, i + 1);
            i += 1;
        }
    }

    /// The message for now, when there is a reason to send one. Say [`sent`](Board::sent) when the cable took it, before the
    /// next [`look`](Board::look): a change that was told may not move to another place in the list any more.
    pub fn draft(&self) -> Option<Message> {
        // It says nothing before it knows what is down.
        self.seen.as_ref()?;
        let mut flags = self.flags;
        flags.0 |=
            if self.converters.are_there() { Flags::WHEEL } else { 0 } | if self.alone { Flags::ALONE } else { 0 };
        let message = Message {
            flags,
            boot: self.boot,
            number: self.number,
            reply: self.orders.request,
            time: self.now,
            total: self.total,
            down: self.down,
            turns: self.turns,
            places: core::array::from_fn(|i| self.places[i].told()),
            ignored: self.ignored,
            choice: Choice { effect: self.effect.told(), channel: self.channel.told() },
            last: self.last.map(|past| {
                past.map(|p| Change {
                    number: p.number,
                    down: p.down,
                    age: (!p.old).then(|| self.now.wrapping_sub(p.at)),
                })
            }),
        };
        let Some(sent) = &self.sent else { return Some(message) };
        let passed = self.now.wrapping_sub(sent.time);
        let due = passed >= HEARTBEAT
            || passed >= MOVING_BEAT && message.places != sent.places
            || message.total != sent.total
            || message.turns != sent.turns
            || message.choice != sent.choice
            || message.reply != sent.reply
            || message.flags != sent.flags;
        due.then_some(message)
    }

    /// The cable took this message.
    pub fn sent(&mut self, message: &Message) {
        self.number = message.number.wrapping_add(1);
        self.sent = Some(*message);
    }

    /// The mixer said what the lights must do.
    pub fn orders(&mut self, now: u32, bytes: &[u8]) -> Result<(), Unreadable> {
        self.orders = Orders::read(bytes)?;
        self.steady = columns(self.orders.levels) | u64::from(self.orders.held > 0) << LIMITER;
        (self.ordered, self.alone) = (now, false);
        Ok(())
    }

    /// What the mixer said last, for the display. `None` when it is silent.
    pub fn told(&self) -> Option<&Orders> {
        (!self.alone).then_some(&self.orders)
    }

    /// The 64 lights that are on at this moment. When the mixer says nothing, those of the buttons blink, and all others
    /// are dark: a level from long ago would be a lie.
    pub fn lights(&self) -> u64 {
        let phase = (self.now / BLINK).is_multiple_of(2);
        let Orders { on, blink, .. } = self.orders;
        let (on, blink, mut lights) = if self.alone { (0, u16::MAX, 0) } else { (on, blink, self.steady) };
        let on = on & !blink | if phase { blink } else { 0 };
        for key in KEYS {
            if let Some(light) = light(key) {
                lights |= u64::from(on >> key.number() & 1) << light;
            }
        }
        lights
    }

    /// How many changes so far, for the test pin.
    pub fn total(&self) -> u32 {
        self.total
    }
}
