use board_message::{AGE_MAX, Button, Buttons, Change, Flags, KEPT, Message, Orders, TEMPO_STEP, Unreadable};

use crate::contact::{Contact, KEY, KNOB, Look};
use crate::pins::{KEYS, Use, gp};
use crate::{Angle, Click, Knob, Slider};

/// The board speaks at least this often, in microseconds.
pub const HEARTBEAT: u32 = 10_000;
/// While the wheel turns or a hand is on it, it speaks this often.
pub const WHEEL_BEAT: u32 = 1_000;
/// Without a hand on it, a wheel that moved by less than this stands still. It is the trembling of the sensor.
pub const WHEEL_STEP: u32 = 3;
/// At the start, the board only looks for this long. Then it knows what is down and where the slider is, and speaks.
pub const SETTLE: u32 = 7_000;
/// Without orders for this long, the player's program has stopped, and all lights blink.
pub const NO_ORDERS: u32 = 500_000;
/// A light that blinks is on for this long, and off for this long.
pub const BLINK: u32 = 250_000;

const HANDS: usize = KEYS.len() + 1;
const KEY_PINS: [u8; KEYS.len()] = {
    let (mut pins, mut i) = ([0; KEYS.len()], 0);
    while i < KEYS.len() {
        pins[i] = gp(Use::Key(KEYS[i]));
        i += 1;
    }
    pins
};
const HAND: u8 = gp(Use::Hand);
const A: u8 = gp(Use::BrowseA);
const B: u8 = gp(Use::BrowseB);

/// What the chip read in one look.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks {
    /// Bit 5 is 1 when GP5 is at 3.3 V.
    pub pins: u32,
    /// Both tracks of the tempo slider, 0 to 4,095.
    pub tempo: [u16; 2],
    /// The angle of the wheel, if its sensor answered.
    pub angle: Option<u16>,
}

impl Looks {
    fn high(&self, gp: u8) -> bool {
        self.pins >> gp & 1 == 1
    }

    fn hand(&self, i: usize) -> bool {
        KEY_PINS.get(i).map_or_else(|| self.high(HAND), |pin| !self.high(*pin))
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
    down: Buttons,
    total: u32,
    last: [Option<Past>; KEPT],
    browse: u16,
    tempo: Option<[Slider; 2]>,
    angle: Angle,
    ignored: u8,
    bad_steps: u8,
    number: u16,
    sent: Option<Message>,
    orders: Orders,
    ordered: u32,
    alone: bool,
    /// The last look felt a hand.
    felt: bool,
}

/// Needs a first look before it can exist.
#[derive(Debug, Clone)]
struct Seen {
    contacts: [Contact; HANDS],
    knob: Knob,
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
            down: Buttons::NONE,
            total: 0,
            last: [None; KEPT],
            browse: 0,
            tempo: None,
            angle: Angle::default(),
            ignored: 0,
            bad_steps: 0,
            number: 0,
            sent: None,
            orders: Orders::default(),
            ordered: 0,
            alone: false,
            felt: false,
        }
    }

    /// The totals begin here and not at 0. For the tests: a total goes round only after years.
    pub fn with_total(mut self, total: u32) -> Board {
        self.total = total;
        self
    }

    /// One look at everything, every [`LOOK`](crate::LOOK) microseconds. `now` may go round.
    pub fn look(&mut self, now: u32, looks: &Looks) {
        // Before each of its measurements, the touch chip lets go of its line for 15 µs, also while a hand is there. The
        // capacitor on the line hides that. Should a look see it all the same, the look before it counts.
        let felt = core::mem::replace(&mut self.felt, looks.high(HAND));
        let looks = &Looks { pins: looks.pins | u32::from(felt) << HAND, ..*looks };
        self.now = now;
        let started = *self.started.get_or_insert_with(|| {
            self.ordered = now;
            now
        });
        self.alone |= now.wrapping_sub(self.ordered) >= NO_ORDERS;
        self.angle.look(looks.angle);
        let tempo = self.tempo.get_or_insert_with(|| looks.tempo.map(Slider::new));
        for (track, value) in tempo.iter_mut().zip(looks.tempo) {
            track.look(value);
        }
        for past in self.last.iter_mut().flatten() {
            past.old |= now.wrapping_sub(past.at) > AGE_MAX;
        }
        // Without a wheel, nobody can have a hand on it.
        let wheel = self.angle.is_there() && self.touch_power();
        let Some(seen) = &mut self.seen else {
            if now.wrapping_sub(started) >= SETTLE {
                self.begin(now, looks);
            }
            return;
        };
        match seen.knob.look(!looks.high(A), !looks.high(B)) {
            Click::Still => {}
            Click::Forward => self.browse = self.browse.wrapping_add(1),
            Click::Back => self.browse = self.browse.wrapping_sub(1),
            Click::BadStep => self.bad_steps = self.bad_steps.wrapping_add(1),
        }
        let looked: [Look; HANDS] =
            core::array::from_fn(|i| seen.contacts[i].look(now, looks.hand(i) && (i < KEYS.len() || wheel)));
        let down: [bool; HANDS] = core::array::from_fn(|i| seen.contacts[i].is_down());
        for i in 0..HANDS {
            match looked[i] {
                Look::Nothing => {}
                Look::Ignored => self.ignored = self.ignored.wrapping_add(1),
                Look::Changed(at) => self.changed(number(i), down[i], at),
            }
        }
    }

    fn begin(&mut self, now: u32, looks: &Looks) {
        let contacts = core::array::from_fn(|i| {
            let down = looks.hand(i) && (i < KEYS.len() || self.angle.is_there());
            self.down.put(number(i), down);
            Contact::new(if number(i) == Button::Knob.number() { KNOB } else { KEY }, now, down)
        });
        let knob = Knob::new(!looks.high(A), !looks.high(B));
        self.seen = Some(Seen { contacts, knob });
    }

    fn changed(&mut self, number: u8, down: bool, at: u32) {
        self.down.put(number, down);
        self.total = self.total.wrapping_add(1);
        self.last.rotate_right(1);
        self.last[0] = Some(Past { number, down, at, old: false });
        // Two buttons in one look can have begun in the other order. The list is in the order of their times.
        let mut i = 0;
        while let [Some(newer), Some(older)] = [self.last[i], self.last.get(i + 1).copied().flatten()] {
            // Only what the player hasn't been told can still change its place.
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
        let tempo = self.tempo.as_ref()?;
        let mut flags = self.flags;
        flags.0 |= if self.angle.is_there() { Flags::WHEEL } else { 0 } | if self.alone { Flags::ALONE } else { 0 };
        let message = Message {
            flags,
            boot: self.boot,
            number: self.number,
            reply: self.orders.request,
            time: self.now,
            total: self.total,
            down: self.down,
            tempo: [tempo[0].place(), tempo[1].place()],
            browse: self.browse,
            ignored: self.ignored,
            bad_steps: self.bad_steps,
            wheel: self.angle.total(),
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
        let turned = (message.wheel.wrapping_sub(sent.wheel) as i32).unsigned_abs() >= WHEEL_STEP;
        let slid = message.tempo.iter().zip(sent.tempo).any(|(now, then)| now.abs_diff(then) >= TEMPO_STEP);
        let due = passed >= HEARTBEAT
            || passed >= WHEEL_BEAT && (turned || slid || self.down.has(Button::Hand))
            || message.total != sent.total
            || message.browse != sent.browse
            || message.reply != sent.reply
            || message.flags != sent.flags;
        due.then_some(message)
    }

    /// The cable took this message.
    pub fn sent(&mut self, message: &Message) {
        self.number = message.number.wrapping_add(1);
        self.sent = Some(*message);
    }

    /// The player said what the lights must do.
    pub fn orders(&mut self, now: u32, bytes: &[u8]) -> Result<(), Unreadable> {
        self.orders = Orders::read(bytes)?;
        (self.ordered, self.alone) = (now, false);
        Ok(())
    }

    /// The lights that are on at this moment, by the number of the button. When the player says nothing, all of them blink.
    pub fn lights(&self) -> u16 {
        let on = (self.now / BLINK).is_multiple_of(2);
        let Orders { on: steady, blink, .. } = self.orders;
        let (steady, blink) = if self.alone { (0, u16::MAX) } else { (steady, blink) };
        steady & !blink | if on { blink } else { 0 }
    }

    /// If the chip that feels the hand gets power. The player can take it away for a moment, so that it learns again.
    pub fn touch_power(&self) -> bool {
        self.alone || !self.orders.touch_off
    }

    /// How many changes so far, for the test pin.
    pub fn total(&self) -> u32 {
        self.total
    }
}

fn number(i: usize) -> u8 {
    KEYS.get(i).map_or(Button::Hand, |b| *b).number()
}
