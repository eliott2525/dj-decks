//! One evening in calculated time: the voltages of the knobs, the real rules of the board, its 64 bytes, a pretended cable, the
//! reader, the panel and the mixer behind its gate, up to the four outputs. Only the cable, the clock and the order of the two
//! threads are pretended. They do what `follow` and `main` do.

use crate::bench::Bench;
use crate::judge::control;
use crate::plan::{Failure, MS, Move, Plan, QUIET, SHUT, Touch, What};
use board_message::mixer::{KNOBS, Knob, Orders, PLACES, Reader};
use board_message::{Flags, SIZE};
use board_mixer_watch::pins::{CHANNEL, CHANNELS, EFFECT, EFFECTS};
use board_mixer_watch::{Board, CUT, GROUND_WAY, LOOK, MIDDLE_WAY, nominal};
use mixer_bench::signals::Random;
use mixer_core::{Channel, Control, Frame, SILENCE};
use mixer_live::{Blocks, LiveMixer, Nanos, Shared, Source, input};
use mixer_panel::{Marks, Panel};
use mixer_program::OUTS;
use mixer_program::desk::{Desk, Made, STOOD_STILL};
use mixer_program::knobs::{Link, Listens};
use mixer_program::known::Known;
use mixer_program::receive::Receiver;
use std::collections::VecDeque;
use std::sync::Arc;

pub const RATE: u32 = 48_000;
pub const STEP: u64 = LOOK as u64;
pub const CONTROLS: usize = Control::ALL.len();
/// So many messages wait in Linux for a program that is slow, as the kernel has it.
const LINUX: usize = 63;
/// The program looks this often for a board.
const FIND: u64 = 250 * MS;
/// Frames in one piece of a player.
const PIECE: usize = 128;
/// Frames from the move of a slider until its volume is exactly 0: 30 ms (rule 5).
pub const FOLLOWS: u64 = RATE as u64 * 30 / 1000;

/// What is wrong on purpose. Everything else stays real.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    Nothing,
    /// Blend also turns the volume of the room.
    BlendIsMain,
    /// Each press of Cue turns it twice.
    TurnsTwice,
    /// Presses that nobody could see are done when the board is back.
    OldPresses,
    /// A slider that falls walks down, from end to end in a second.
    ClosesSlowly,
    /// After a standstill the gate opens at once, with the old places.
    OldPlaces,
    /// The controls already move when the first of the messages that waited has been read.
    OldFirst,
    /// While the board is gone, a slider goes up by itself.
    OpensAlone,
    /// A closed slider is 1% open. Rule 2 of the mixer still closes that, so this shows only in the numbers.
    Ajar,
    /// A slider that is closed lets a thousandth of its channel into the room, past the mixer.
    Leaks,
    /// The headphones get the room's sound without its volume, so both sliders don't close them.
    PhonesOpen,
    /// Everything is three times as loud.
    Loud,
    /// Something that isn't a number comes out.
    Broken,
    /// One block is missing.
    Hole,
    /// The light of Cue A says the opposite.
    Light,
    /// The mixer hears of a knob only every 60 ms, and then takes the whole way at once.
    Leaps,
    /// When the board is back, every knob goes to its hand as fast as a hand can turn it, and doesn't walk.
    NoWalk,
}

/// What a channel gets while its slider is closed, in the second run of a twin test.
fn instead(kind: u64, random: &mut Random) -> Frame {
    match kind {
        0 => SILENCE,
        1 => [f32::NAN; 2],
        2 => [f32::INFINITY, f32::NEG_INFINITY],
        3 => [8.0, -8.0],
        4 => [f32::MAX, 1e-40],
        _ => [random.signed(), random.signed()],
    }
}

/// One knob under its hand.
#[derive(Debug, Clone, Copy)]
struct Hand {
    next: usize,
    from: f64,
    now: Move,
}

impl Hand {
    fn at(&self, t: u64) -> f64 {
        let Move { at, long, to, trembles } = self.now;
        let since = t.saturating_sub(at);
        if since < long {
            return self.from + (to - self.from) * (since as f64 / long as f64);
        }
        // 9 times a second.
        let shakes = if trembles > 0.0 {
            trembles * ((since - long) as f64 * 9.0 * std::f64::consts::TAU / 1e6).sin()
        } else {
            0.0
        };
        (to + shakes).clamp(0.0, 1.0)
    }
}

struct Player {
    feed: Receiver,
    /// The number of its next frame, and when it sends it.
    frame: u64,
    due: Nanos,
    period: Nanos,
    /// Sent while the program stood still.
    waits: Vec<(u64, Vec<Frame>)>,
    /// Since when this channel gets another sound, in the second run.
    other: bool,
}

/// Changes numbers between the panel and the mixer, for a fault on purpose.
struct Fault {
    wrong: Wrong,
    /// The panel turns the controls of this mixer, that nobody hears.
    aside: LiveMixer,
    told: [f32; CONTROLS],
    slow: [f32; 2],
    turned: [bool; 2],
    unseen: [u32; 2],
    knobs: [f32; KNOBS],
    /// When the numbers of the knobs were last handed on.
    at: u64,
    done: bool,
}

pub struct World {
    pub plan: Plan,
    pub t: u64,
    pub twin: bool,
    seed: u64,
    bench: Bench,
    hands: [Hand; KNOBS],
    touch: usize,
    volts: [[f64; 8]; 3],
    /// Where each turning switch pulls its wire: its place counted from 1, or 0.
    pub switches: [u8; 2],
    turn: usize,
    spike: u64,
    /// The board has power and runs.
    pub alive: bool,
    /// Its program can be reached.
    pub wired: bool,
    /// All three converters are right.
    pub sees: bool,
    pub frozen: bool,
    pub card_gone: bool,
    boot: u16,
    cable: Random,
    order: Random,
    up: VecDeque<(u64, u64, [u8; SIZE])>,
    down: VecDeque<(u64, [u8; Orders::SIZE])>,
    linux: VecDeque<(u64, [u8; SIZE])>,
    pub open: bool,
    /// When the last message that the program has read was made, and when it read it.
    pub fresh: u64,
    pub read: u64,
    looked: u64,
    ran: u64,
    /// When the panel last moved its controls, and when it had moved them for the last block.
    ticked: u64,
    pub used: u64,
    link: Link,
    known: Arc<Known>,
    shared: Arc<Shared>,
    pub desk: Desk,
    /// Of the mixer itself, in frames.
    delay: usize,
    question: Option<Nanos>,
    next_block: Nanos,
    pub made: Made,
    pub out: Vec<f32>,
    players: [Player; 2],
    /// Since when the mixer has had each slider at 0, and how many frames it had made by then. While it stands still, a
    /// slider that falls doesn't get any further, so only frames count for the 30 ms of rule 5.
    pub shut: [Option<(u64, u64)>; 2],
    pub frames: u64,
    /// When each slider last stood open, and when a converter was last wrong. A slider that was open for a moment while the
    /// program stood still may be news that hasn't come yet, and then the 0 in the mixer is an old one.
    pub stood_open: [u64; 2],
    /// The knobs that a hand turned round or let go in this step, and where that was. It can lie between two blocks.
    pub corners: Vec<(usize, f64)>,
    unseen: u64,
    /// A slider that went up just now, although the program had already read that it is closed, and to where.
    pub rose: Option<(usize, f32)>,
    /// Reads the same messages as the program. What a board says that has just started doesn't count yet (rule R7 of the
    /// board): until then a slider stays where the board had it before.
    reader: Reader,
    fault: Option<Fault>,
    pub messages: u64,
}

pub fn slider(channel: usize) -> Knob {
    [Knob::SliderA, Knob::SliderB][channel]
}

impl World {
    pub fn new(seed: u64, plan: Plan, twin: bool, wrong: Wrong) -> World {
        let mut start = Random::new(seed ^ 0x5eed);
        let blocks = Blocks { piece: PIECE, card: plan.block, late: 96 };
        let [(a, from_a), (b, from_b)] = [input(RATE, blocks), input(RATE, blocks)];
        let mixer = LiveMixer::new(RATE, [from_a, from_b].map(|inlet| Source::Own(Box::new(inlet))));
        let delay = mixer.delays()[0] - blocks.line(RATE);
        let shared = mixer.shared();
        let known = Arc::new(Known::default());
        let fault = (wrong != Wrong::Nothing).then(|| Fault {
            wrong,
            aside: LiveMixer::new(RATE, Source::card()),
            told: [f32::NAN; CONTROLS],
            slow: [0.0; 2],
            turned: [false; 2],
            unseen: [0; 2],
            knobs: [f32::NAN; KNOBS],
            at: 0,
            done: false,
        });
        let turned = fault.as_ref().map_or_else(|| shared.clone(), |fault| fault.aside.shared());
        let link = Link::new(Panel::new(Marks::default()), turned, Arc::clone(&known));
        let t = 5 * MS;
        let players = [a, b].map(|feed| {
            let mut feed = Receiver::new(feed);
            feed.begin(RATE).expect("the rate fits");
            // Its clock is up to 200 millionths beside the one of the card.
            let parts = 1.0 + f64::from(start.signed()) * 200e-6;
            let period = (PIECE as f64 * 1e9 / f64::from(RATE) * parts) as Nanos;
            let due = t * 1_000 + start.below(period as usize) as u64;
            Player { feed, frame: 0, due, period, waits: Vec::new(), other: false }
        });
        // The clock of the board goes round after 71 minutes. Some evenings begin just before that.
        let clock = if start.below(3) == 0 { u32::MAX - start.below(20_000_000) as u32 } else { start.bits() as u32 };
        let mut bench = Bench::new(clock);
        bench.random.0 = start.bits() | 1;
        let hands =
            plan.start.map(|from| Hand { next: 0, from, now: Move { at: 0, long: 0, to: from, trembles: 0.0 } });
        let mut world = World {
            t,
            twin,
            seed,
            bench,
            hands,
            touch: 0,
            volts: [[0.0; 8]; 3],
            switches: [1; 2],
            turn: 0,
            spike: 0,
            alive: true,
            wired: true,
            sees: true,
            frozen: false,
            card_gone: false,
            boot: start.bits() as u16,
            cable: Random::new(seed ^ 0xcab1e),
            order: Random::new(seed ^ 0x0_4de4),
            up: VecDeque::new(),
            down: VecDeque::new(),
            linux: VecDeque::new(),
            open: false,
            fresh: 0,
            read: 0,
            looked: 0,
            ran: 0,
            ticked: 0,
            used: 0,
            link,
            known,
            desk: Desk::new(mixer, t * 1_000),
            shared,
            delay,
            question: None,
            next_block: t * 1_000,
            made: Made::default(),
            out: vec![0.0; plan.block * OUTS],
            players,
            shut: [None; 2],
            frames: 0,
            stood_open: [0; 2],
            corners: Vec::new(),
            unseen: 0,
            rose: None,
            reader: Reader::new(),
            fault,
            messages: 0,
            plan,
        };
        for converter in 0..3 {
            for way in 0..8 {
                world.volts[converter][way] = world.target(converter, way);
            }
        }
        world
    }

    /// The part of its way at which the hand has this knob now.
    pub fn hand(&self, knob: Knob) -> f64 {
        self.hands[usize::from(knob.number())].at(self.t)
    }

    /// The place, from 0 to [`PLACES`], that a perfect board says for this part of the way of a knob.
    pub fn place(&self, knob: Knob, part: f64) -> f64 {
        let [low, high] = self.plan.ends[usize::from(knob.number())];
        let (end, cut) = (f64::from(PLACES), f64::from(CUT));
        let code = low + part * (end - low - high);
        ((code - cut) * end / (end - 2.0 * cut)).clamp(0.0, end)
    }

    pub fn is_shut(&self, channel: usize) -> bool {
        self.hand(slider(channel)) <= SHUT + 0.010_001
    }

    /// The voltage at one way of a converter, in codes, if its wire were fast.
    fn target(&self, converter: usize, way: usize) -> f64 {
        if way == GROUND_WAY {
            return 0.0;
        }
        if way == MIDDLE_WAY {
            return 2048.0;
        }
        for (switch, places, is) in [(0, CHANNELS, CHANNEL), (1, EFFECTS, EFFECT)] {
            if is == (converter, way) {
                return self.switches[switch].checked_sub(1).map_or(0.0, |place| nominal(place, places).into());
            }
        }
        let knob = converter * 6 + way;
        if knob >= KNOBS || way > 5 {
            return 0.0;
        }
        let [low, high] = self.plan.ends[knob];
        low + self.hands[knob].at(self.t) * (4095.0 - low - high)
    }

    /// Whether something of this kind fails now.
    fn failing(&self, is: impl Fn(What) -> bool) -> Option<&Failure> {
        self.plan.failures.iter().find(|f| f.is_on(self.t) && is(f.what))
    }

    /// One look of the board, and whatever else happens in that time. Says whether the card got a block.
    pub fn step(&mut self) -> bool {
        self.t += STEP;
        let t = self.t;
        self.hands_move();
        self.board();
        let freezes = self.failing(|w| w == What::Frozen).copied();
        let was = std::mem::replace(&mut self.frozen, freezes.is_some());
        self.card_gone = self.failing(|w| w == What::Card).is_some();
        let mut made = false;
        if let Some(failure) = freezes.filter(|_| !was) {
            // It stops in the middle of a block, and that one comes out when it goes on.
            made = self.card(failure.at + failure.long);
        }
        self.players_send();
        if self.frozen {
            return made;
        }
        if was {
            self.wakes();
        }
        // Both threads, in any order. Now and then one of them has to wait.
        let order = self.order.below(16);
        if order != 0 && order.is_multiple_of(2) {
            self.knobs();
        }
        if order != 1 {
            made |= self.card(t);
        }
        if order % 2 == 1 {
            self.knobs();
        }
        made
    }

    fn hands_move(&mut self) {
        let t = self.t;
        self.corners.clear();
        self.rose = None;
        for (i, (hand, moves)) in self.hands.iter_mut().zip(&self.plan.moves).enumerate() {
            while let Some(next) = moves.get(hand.next).filter(|m| m.at <= t) {
                hand.from = hand.at(next.at);
                self.corners.push((i, hand.from));
                (hand.now, hand.next) = (*next, hand.next + 1);
            }
            let ends = hand.now.at + hand.now.long;
            if ends <= t && ends + STEP > t {
                self.corners.push((i, hand.now.to));
            }
        }
        while let Some((_, touch)) = self.plan.touches.get(self.touch).filter(|(at, _)| *at <= t) {
            match *touch {
                Touch::Pin(pin, high) => self.bench.pin(pin, high),
                Touch::Switch { effect, place } => self.switches[usize::from(effect)] = place,
                Touch::Press(key) => {
                    let cue = usize::from(key.number());
                    let reached = self.open && self.wired && self.alive;
                    if let Some(fault) = self.fault.as_mut().filter(|_| cue < 2 && !reached) {
                        fault.unseen[cue] += 1;
                    }
                }
                Touch::Time => {}
            }
            self.touch += 1;
        }
    }

    fn board(&mut self) {
        let t = self.t;
        let powered = self.failing(|w| matches!(w, What::Cable | What::Hangs)).is_none();
        if powered && !self.alive {
            // Its clock begins again, and so do its counters.
            self.boot = self.boot.wrapping_add(1 + self.cable.below(1000) as u16);
            self.bench.board = Board::new(self.boot, Flags::default());
            self.bench.now = 0;
        }
        self.alive = powered;
        let wired = self.failing(|w| matches!(w, What::Cable | What::Reach)).is_none();
        if !wired {
            self.up.clear();
            self.down.clear();
            self.linux.clear();
        }
        self.wired = wired;

        // The two ways of each converter that are read now. Their wires had four looks of time to follow.
        let follows = 1.0 - (-4.0 * f64::from(LOOK) / crate::bench::WIRE).exp();
        // 47 kΩ and 100 nF pull the wire of a turning switch down while it touches nothing.
        let falls = 1.0 - (-4.0 * f64::from(LOOK) / 4_700.0).exp();
        self.sees = true;
        for converter in 0..3 {
            let is = converter as u8;
            let silent = self.failing(|w| w == What::Converter(is)).is_some();
            let wrong = self.failing(|w| w == What::Wrong(is)).is_some();
            self.sees &= !silent && !wrong;
            self.bench.answers[converter] = !silent;
            for way in [2 * self.turn, 2 * self.turn + 1] {
                let target = self.target(converter, way);
                let volts = &mut self.volts[converter][way];
                let switch = [EFFECT, CHANNEL].contains(&(converter, way));
                *volts += (target - *volts) * if switch && target == 0.0 { falls } else { follows };
                let knob = converter * 6 + way;
                // The room's knobs rest without noise while the headphones side is measured. See `main.rs`.
                let rests = t >= self.plan.rests;
                let phones = crate::plan::PHONES_SIDE.iter().any(|k| usize::from(k.number()) == knob);
                let noise = if rests && !phones { 0.0 } else { self.plan.noise * self.bench.random.noise() };
                // Its supply is too low.
                let factor = if wrong { 0.8 } else { 1.0 };
                self.bench.volts[converter][way] = (*volts + noise) * factor;
            }
        }
        // One wrong measurement, a few times a second. The board takes the middle one of three.
        if t >= self.spike {
            let way = 2 * self.turn + self.cable.below(2);
            self.bench.volts[self.cable.below(3)][way] = f64::from(self.cable.unit()) * 4095.0;
            self.spike = t + 20 * MS + self.cable.below(400 * MS as usize) as u64;
        }
        if !self.alive {
            return;
        }
        self.turn = (self.turn + 1) % 4;
        while let Some((_, bytes)) = self.down.pop_front_if(|(at, _)| *at <= t) {
            let _ = self.bench.board.orders(self.bench.now, &bytes);
        }
        let Some(message) = self.bench.look() else { return };
        let lost = self.failing(|w| w == What::Lost).is_some() || self.cable.unit() < self.plan.lost;
        let late = 100 + self.cable.below(self.plan.late as usize) as u64;
        if self.wired && !lost {
            let at = self.up.back().map_or(0, |(at, ..)| *at).max(t + late);
            self.up.push_back((at, t, message.write()));
        }
        while let Some((_, made, bytes)) = self.up.pop_front_if(|(at, ..)| *at <= t) {
            if self.open && self.linux.len() < LINUX {
                self.linux.push_back((made, bytes));
            }
        }
    }

    /// What this player plays, whatever anybody does.
    fn plays(&self, channel: usize, frame: u64) -> Frame {
        let (note, hz) = self.plan.note;
        if self.plan.kind == crate::plan::Kind::Notes {
            let x = (frame as f64 * hz / f64::from(RATE) * std::f64::consts::TAU).sin() as f32;
            return if channel == note { [x; 2] } else { SILENCE };
        }
        let mut random = Random::new(self.seed << 34 ^ (channel as u64) << 33 ^ frame);
        [random.signed() * self.plan.level, random.signed() * self.plan.level]
    }

    /// Whether this channel may get another sound now: its slider has been closed for so long that nothing of it is left when
    /// the piece arrives in the mixer, and no hand is about to open it.
    fn gets_another(&self, channel: usize) -> bool {
        // A piece can't be heard before it has gone through the reserve. The last frame of a block is read a block earlier.
        let line = self.desk.mixer.delays()[channel] - self.delay;
        let reserve = (line - PIECE - self.plan.block - 24) as u64;
        let shut = self.shut[channel].is_some_and(|(_, since)| self.frames - since + reserve >= FOLLOWS + 96);
        // The panel may have opened it already, and the next block takes that number.
        let shut = shut && self.shared.at(Control::Slider(Channel::ALL[channel])) == 0.0;
        (shut && self.has_read_shut(channel) || self.players[channel].other)
            && self.stood_open[channel] < self.t
            && !self.is_quiet(channel)
    }

    /// Whether the newest message that the program has read was made when this slider had been closed for a while.
    fn has_read_shut(&self, channel: usize) -> bool {
        self.fresh > (self.stood_open[channel] + 10 * MS).max(self.unseen + 30 * MS)
    }

    fn is_quiet(&self, channel: usize) -> bool {
        self.plan.quiet[channel].iter().any(|quiet| quiet.contains(&self.t))
    }

    fn players_send(&mut self) {
        let now = self.t * 1_000;
        if !self.sees {
            self.unseen = self.t;
        }
        for channel in 0..2 {
            let opens = self.hands[usize::from(slider(channel).number())].now.to > SHUT;
            if opens || !self.is_shut(channel) {
                self.stood_open[channel] = self.t;
            }
            let other = self.gets_another(channel);
            self.players[channel].other = other;
            while self.players[channel].due <= now {
                let first = self.players[channel].frame;
                let quiet = self.is_quiet(channel);
                let mut random = Random::new(!first ^ channel as u64);
                let kind = random.bits() % 9;

                let sound: Vec<Frame> = (0..PIECE as u64)
                    .map(|i| match (quiet, other && self.twin) {
                        (true, _) => SILENCE,
                        (_, true) => instead(kind, &mut random),
                        _ => self.plays(channel, first + i),
                    })
                    .collect();
                let player = &mut self.players[channel];
                (player.frame, player.due) = (first + PIECE as u64, player.due + player.period);
                if self.frozen {
                    player.waits.push((first, sound));
                } else {
                    player.feed.piece(first, &sound, now);
                }
            }
        }
    }

    /// The program goes on. What the players sent meanwhile is still there if it wasn't much.
    fn wakes(&mut self) {
        for player in &mut self.players {
            let waits = std::mem::take(&mut player.waits);
            if waits.len() < 48 {
                for (first, sound) in waits {
                    player.feed.piece(first, &sound, self.t * 1_000);
                }
            }
        }
    }

    /// The thread of the knobs, when it wakes up.
    fn knobs(&mut self) {
        let (t, now) = (self.t, self.t * 1_000);
        let waited = t - self.ran >= u64::from(self.link.may_wait()) * MS;
        if self.linux.is_empty() && !waited && (!self.open || self.wired) {
            return;
        }
        self.ran = t;
        let had = Channel::ALL.map(|channel| self.shared.at(Control::Slider(channel)));
        if !self.open {
            if t - self.looked >= FIND {
                self.looked = t;
                if self.wired && self.alive {
                    // Linux keeps messages only for whoever has the board open.
                    self.linux.clear();
                    self.open = true;
                    self.link.opened(now);
                    self.reader.opened(t, &mut |_| {});
                    return;
                }
            }
            self.link.quiet(now);
            self.ticked = t;
        } else if !self.wired {
            // The controls don't move in here. They do right after it, in the next round.
            self.open = false;
            self.link.closed(now);
            self.reader.closed(t, &mut |_| {});
        } else {
            while let Some((made, bytes)) = self.linux.pop_front() {
                self.link.message(now, &bytes);
                self.reader.take(t, &bytes, &mut |_| {});
                if self.read != t && self.fault.as_ref().is_some_and(|f| f.wrong == Wrong::OldFirst) {
                    self.link.quiet(now);
                }
                (self.fresh, self.read) = (made, t);
                self.messages += 1;
            }
            self.link.quiet(now);
            self.ticked = t;
            if let Some(mut orders) = self.link.orders(now)
                && self.failing(|w| w == What::Lost).is_none()
                && self.cable.unit() >= self.plan.lost
            {
                orders.on ^= u16::from(self.fault.as_ref().is_some_and(|f| f.wrong == Wrong::Light));
                self.down.push_back((t + MS, orders.write()));
            }
        }
        while self.link.says().is_some() {}
        self.spoil();
        let now = Channel::ALL.map(|channel| self.shared.at(Control::Slider(channel)));
        self.reader.quiet(t, &mut |_| {});
        let counts = self.reader.is_here();
        self.rose = (0..2).find(|&i| counts && now[i] > had[i] && self.has_read_shut(i)).map(|i| (i, now[i]));
    }

    /// The card asks for a block. It gets it at `after`, which is later when the program stops in the middle.
    fn card(&mut self, after: u64) -> bool {
        if let Some(woke) = self.question.take() {
            self.known.ask(woke);
            if self.fault.as_ref().is_some_and(|f| f.wrong == Wrong::OldPlaces) && self.known.has_board() {
                self.known.set_by_board(woke + 1);
            }
        }
        let now = self.t * 1_000;
        if self.card_gone || now < self.next_block && after == self.t {
            return false;
        }
        // As a real card: what it had no time for is left out.
        let period = self.plan.block as u64 * 1_000_000_000 / u64::from(RATE);
        self.next_block = (self.next_block + period).max(now.saturating_sub(period));
        self.used = self.ticked;
        self.made = self.desk.block(&mut self.out, now, self.known.at(), || after * 1_000);
        self.question = self.desk.asks();
        for (channel, name) in Channel::ALL.into_iter().enumerate() {
            // While the gate is closed the mixer doesn't run, and what it had at 0 stays there.
            if self.made.open {
                let closed = self.at(Control::Slider(name)) == 0.0;
                self.shut[channel] = closed.then(|| self.shut[channel].unwrap_or((self.t, self.frames)));
            }
        }
        if self.made.open {
            self.frames += self.plan.block as u64;
        }
        self.spoil_sound();
        true
    }

    /// The number that the mixer had for this control in the last block.
    pub fn at(&self, control: Control) -> f32 {
        self.desk.mixer.told().find(|(one, _)| *one == control).map_or(f32::NAN, |(_, value)| value)
    }

    /// What the board shows of the buttons. `None`: it hears nothing from the program.
    pub fn lights(&self) -> Option<u16> {
        self.bench.board.told().map(|orders| orders.on)
    }

    /// Hands the numbers of the panel on, with the fault in them.
    fn spoil(&mut self) {
        let (now, reached) = (self.t, self.open && self.wired && self.sees && self.alive);
        let hands =
            Knob::ALL.map(|knob| Marks::default().value(knob, self.place(knob, self.hand(knob)).round() as u16) as f32);
        let Some(fault) = &mut self.fault else { return };
        fault.aside.fill(&[], 0, &mut [0.0; 2], 2, now * 1_000);
        let mut new: Vec<(Control, f32)> = fault.aside.told().collect();
        let of =
            |new: &[(Control, f32)], wanted| new.iter().position(|(c, _)| *c == wanted).expect("each control is there");
        for (i, channel) in Channel::ALL.into_iter().enumerate() {
            let (slider, cue) = (of(&new, Control::Slider(channel)), of(&new, Control::Cue(channel)));
            let value = new[slider].1;
            match fault.wrong {
                Wrong::ClosesSlowly => {
                    // This runs at least every 10 ms.
                    fault.slow[i] = value.max(fault.slow[i] - 0.002);
                    new[slider].1 = fault.slow[i];
                }
                Wrong::OpensAlone => {
                    fault.slow[i] = if reached { 0.0 } else { (fault.slow[i] + 0.002).min(1.0) };
                    new[slider].1 = value.max(fault.slow[i]);
                }
                Wrong::Ajar => new[slider].1 = value.max(0.009),
                Wrong::TurnsTwice => {
                    if !fault.told[cue].is_nan() && fault.told[cue] != new[cue].1 {
                        fault.turned[i] ^= true;
                    }
                }
                Wrong::OldPresses if reached => {
                    fault.turned[i] ^= std::mem::take(&mut fault.unseen[i]) % 2 == 1;
                }
                _ => {}
            }
            fault.told[cue] = new[cue].1;
            if fault.turned[i] {
                new[cue].1 = 1.0 - new[cue].1;
            }
        }
        let since = now - fault.at;
        if fault.wrong == Wrong::NoWalk || fault.wrong == Wrong::Leaps && since >= 60 * MS {
            fault.at = now;
        }
        for (i, knob) in Knob::ALL.into_iter().enumerate() {
            let (is, at) = (control(knob), of(&new, control(knob)));
            let (low, _, high) = is.range();
            let had = &mut fault.knobs[i];
            match fault.wrong {
                Wrong::Leaps if since >= 60 * MS || had.is_nan() => *had = new[at].1,
                Wrong::NoWalk if had.is_nan() => *had = new[at].1,
                Wrong::NoWalk if reached => {
                    let most = (high - low) * since.min(5 * MS) as f32 / (50 * MS) as f32;
                    *had += (hands[i] - *had).clamp(-most, most);
                }
                Wrong::Leaps | Wrong::NoWalk => {}
                _ => continue,
            }
            new[at].1 = *had;
        }
        if fault.wrong == Wrong::BlendIsMain {
            let (blend, main) = (of(&new, Control::Blend), of(&new, Control::Main));
            new[main].1 *= 1.0 - new[blend].1 / 2.0;
        }
        for (control, value) in new {
            self.shared.turn(control, value);
        }
    }

    fn spoil_sound(&mut self) {
        let open = self.made.open && !self.made.stale;
        let shut = self.shut.map(|since| since.is_some_and(|(_, since)| self.frames - since > 2 * FOLLOWS));
        let Some(fault) = self.fault.as_mut().filter(|_| open) else { return };
        let channels = self.desk.mixer.channels();
        for (i, out) in self.out.as_chunks_mut::<OUTS>().0.iter_mut().enumerate() {
            match fault.wrong {
                Wrong::Broken if i == 7 => out[3] = f32::NAN,
                Wrong::Loud => out.iter_mut().for_each(|x| *x *= 3.0),
                Wrong::Leaks => {
                    for (channel, _) in channels.iter().zip(shut).filter(|(_, shut)| *shut) {
                        let x = channel[i][0];
                        out[0] += if x.is_finite() { x.clamp(-1.0, 1.0) / 1e3 } else { 0.0 };
                    }
                }
                Wrong::PhonesOpen => out[2] += channels[0][i][0].clamp(-1.0, 1.0) / 1e3,
                Wrong::Hole if self.t > 8_000 * MS && !fault.done => out.fill(0.0),
                _ => {}
            }
        }
        fault.done |= fault.wrong == Wrong::Hole && self.t > 8_000 * MS;
    }

    /// The program stood still for so long that the gate has to close.
    pub fn stops_long(&self) -> bool {
        self.failing(What::stops).is_some_and(|f| f.long * 1_000 > STOOD_STILL + 10_000_000)
    }

    /// For so long both runs send silence before a slider opens.
    pub fn quiet_frames() -> u64 {
        // The gate, a reserve that fills again and a late piece take a part of it.
        (QUIET - 300 * MS) * u64::from(RATE) / 1_000_000
    }
}
