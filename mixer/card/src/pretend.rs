//! A UMC404HD that exists only in software, and a person who does what they are asked. Both work in calculated time.
//!
//! The switches do what the maker's guide says. What the guide doesn't say is guessed: how loud `PHONES` is in the middle,
//! how much is lost on the way through `MIX`, and a floor of -90 dB. **It knows nothing about a real card.**

use crate::card::{Card, Facts, Fault, Format, Volumes};
use crate::find::USB;
use crate::guard::Quiet;
use crate::mistakes::Mistake;
use crate::person::{Answer, Cables, Does, Eye, Knob, Mix, Monitor, Person, Pull, Setup, Socket, Wire};
use crate::tone::{PITCHES, wave};
use crate::{FOUR, Nanos, RATE, factor};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The loudest that the card's outputs give, and what makes its inputs full on `LINE` and on `INST`. In dBu, from the maker's
/// page (<https://www.behringer.com/en/products/0805-AAT>).
pub const GIVES: f64 = 3.0;
pub const LINE: f64 = 20.0;
pub const INST: f64 = -3.0;

/// Guesses: `PHONES` in its middle, how much of one side of a player is in the other one, and the way through the converters.
const PHONES_MIDDLE: f64 = -10.0;
const PLAYER_LEAK: f64 = -60.0;
const CONVERTERS: usize = 60;

/// Something that happens by itself, at a frame of the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// The cable of a player is out, or in.
    Out(usize),
    In(usize),
    /// MIX, in dB. Nothing gets through at the end marked PB.
    Mix(f64),
    /// The card is away for so long, in frames.
    Away(u64),
    /// It stands still for so long, in nanoseconds, and says nothing.
    Pause(Nanos),
    /// The driver reports a gap.
    Gap,
}

/// Everything about the card that a hand can change, and everything that can be wrong with it.
#[derive(Debug, Clone)]
pub struct State {
    pub monitor: Monitor,
    /// How much gets through `MIX` in dB, and minus infinity at its end.
    pub mix: f64,
    pub mono: bool,
    pub phantom: bool,
    pub inst: [bool; FOUR],
    pub pad: [f64; FOUR],
    pub gain: [f64; FOUR],
    /// The knob `PHONES`, in dB.
    pub phones: f64,
    /// Where the wave is cut, in dB. That can be before the numbers are full.
    pub cut: f64,
    pub floor: [f64; FOUR],
    /// A hum of 50 Hz with all its harmonics, each this loud in dB.
    pub hum: [f64; FOUR],
    /// `MIX` also sends the inputs to `PLAYBACK OUTPUTS A`. The guide doesn't say so, and doesn't say no.
    pub dirty: bool,
    pub wires: Vec<Wire>,
    /// Every input is one place too far, and the last one is the first.
    pub shifted: bool,
    /// Outputs 1 and 2 are changed over with 3 and 4.
    pub pairs_swapped: bool,
    pub dead: bool,
    pub one_charger: bool,
    pub volume_not_highest: bool,
    /// How many outputs it has when it comes back.
    pub outs_later: usize,
    /// Where the volume controls of Linux stand when it is back, each with the seconds from then on. Before, there are none.
    pub volumes_later: Vec<(f64, Vec<String>)>,
    pub back_at: u64,
    /// Why it can't be opened again when it is back.
    pub refuses: Option<String>,
    /// What the players play, how fast their clocks are, and whether they are on.
    pub notes: [[Option<f64>; 2]; 2],
    pub ppm: [f64; 2],
    pub on: [bool; 2],
    pub plugged: [bool; 2],
    pub away: bool,
    pub script: Vec<(u64, Act)>,
    /// The frame that the card is at.
    pub frame: u64,
    /// The largest number that ever reached the card, and the largest step from one frame to the next one.
    pub loudest: f32,
    pub step: f32,
    /// How many frames of silence it got last.
    pub silent_for: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            monitor: Monitor::B,
            mix: f64::NEG_INFINITY,
            mono: false,
            phantom: false,
            inst: [false; FOUR],
            pad: [0.0; FOUR],
            gain: [0.0; FOUR],
            phones: f64::NEG_INFINITY,
            cut: 0.0,
            floor: [-90.0; FOUR],
            hum: [f64::NEG_INFINITY; FOUR],
            dirty: false,
            wires: vec![],
            shifted: false,
            pairs_swapped: false,
            dead: false,
            one_charger: false,
            volume_not_highest: false,
            outs_later: FOUR,
            volumes_later: vec![],
            back_at: 0,
            refuses: None,
            notes: [[None; 2]; 2],
            ppm: [120.0, -300.0],
            on: [true; 2],
            plugged: [true; 2],
            away: false,
            script: vec![],
            frame: 0,
            loudest: 0.0,
            step: 0.0,
            silent_for: 0,
        }
    }
}

pub type Table = Arc<Mutex<State>>;

fn open(table: &Table) -> MutexGuard<'_, State> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every level of [`State`] as a factor, for one block.
struct Factors {
    input: [f64; FOUR],
    cut: f64,
    mix: f64,
    phones: f64,
    floor: [f64; FOUR],
    hum: [f64; FOUR],
    notes: [[f64; 2]; 2],
    pitch: [f64; 2],
    wires: Vec<Wire>,
}

impl Factors {
    fn new(s: &State) -> Self {
        let notes = std::array::from_fn(|p| {
            let side = |k: usize| if s.on[p] && s.plugged[p] { s.notes[p][k].map_or(0.0, factor) } else { 0.0 };
            // A real source always lets a little of one side into the other.
            [side(0) + side(1) * factor(PLAYER_LEAK), side(1) + side(0) * factor(PLAYER_LEAK)]
        });
        Self {
            input: std::array::from_fn(|i| factor(s.gain[i] - s.pad[i] - if s.inst[i] { INST } else { LINE })),
            cut: factor(s.cut.min(0.0)),
            mix: factor(s.mix),
            phones: factor(s.phones),
            // An even noise from -1 to 1 is as loud as a wave of 0.816.
            floor: s.floor.map(|x| factor(x) / (2.0_f64 / 3.0).sqrt()),
            hum: std::array::from_fn(|i| {
                // A cable that hangs in the air hums.
                let open =
                    !s.plugged[i / 2] && s.wires.iter().any(|w| w.1 == i + 1 && matches!(w.0, Socket::Player(..)));
                factor(if open { -70.0 } else { s.hum[i] })
            }),
            notes,
            pitch: std::array::from_fn(|p| PITCHES[p] * (1.0 + s.ppm[p] * 1e-6)),
            wires: s.wires.clone(),
        }
    }
}

pub struct PretendCard {
    table: Table,
    facts: Facts,
    /// Frames that wait in the card, and then on the way through its converters.
    queue: VecDeque<[f32; FOUR]>,
    /// The inputs one frame ago: what goes through `MIX`.
    before: [f64; FOUR],
    last: [f32; FOUR],
    gaps: u64,
    extra: Nanos,
    noise: u32,
}

impl PretendCard {
    pub fn new(block: usize, blocks: usize) -> (Self, Table) {
        let table = Table::default();
        let facts = Facts {
            name: "A pretended UMC404HD".into(),
            usb: USB.into(),
            ins: FOUR,
            outs: FOUR,
            block,
            blocks,
            format: Format::S32,
            other: true,
        };
        let mut it = Self {
            table: table.clone(),
            facts,
            queue: VecDeque::new(),
            before: [0.0; FOUR],
            last: [0.0; FOUR],
            gaps: 0,
            extra: 0,
            noise: 1,
        };
        it.fill_queue();
        (it, table)
    }

    fn fill_queue(&mut self) {
        self.queue.clear();
        self.queue.resize(self.facts.buffer() + CONVERTERS, [0.0; FOUR]);
    }

    fn noise(&mut self) -> f64 {
        // xorshift: every bit looks like chance, also the low ones.
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        f64::from(self.noise) / 2_147_483_648.0 - 1.0
    }

    fn frame(&mut self, s: &State, f: &Factors, frame: u64) -> [f64; FOUR] {
        let mut out = self.queue.pop_front().unwrap_or_default().map(f64::from);
        if s.pairs_swapped {
            out.swap(0, 2);
            out.swap(1, 3);
        }
        let gives = factor(GIVES);
        let played = out.map(|x| x * gives);
        let through = self.before.map(|x| x * gives * f.mix);
        let direct = |side: usize| if s.mono { through.iter().sum() } else { through[side] + through[side + 2] };
        let volts = |socket: Socket| match socket {
            Socket::Out(n @ 1..=2) if s.dirty => played[n - 1] + direct(n - 1),
            Socket::Out(n) => played[n - 1],
            // The guide says that MIX works on these sockets.
            Socket::Main(side) => played[side] + direct(side),
            Socket::Phones(side) => {
                let sound = match s.monitor {
                    Monitor::B => played[2 + side],
                    Monitor::A => played[side] + direct(side),
                };
                sound * f.phones
            }
            Socket::Player(p, side) => f.notes[p][side] * wave(f.pitch[p], frame),
        };
        let mut inputs = [0.0; FOUR];
        for (socket, input) in &f.wires {
            inputs[input - 1] += volts(*socket);
        }
        let mut hum = 0.0;
        if f.hum.iter().any(|x| *x > 0.0) {
            hum = (1..=30).map(|k| wave(50.0 * f64::from(k), frame)).sum();
        }
        for i in 0..FOUR {
            let x = inputs[i] * f.input[i] + self.noise() * f.floor[i] + hum * f.hum[i];
            inputs[i] = x.clamp(-f.cut, f.cut);
        }
        self.before = inputs;
        if s.shifted {
            inputs.rotate_right(1);
        }
        inputs
    }
}

impl Card for PretendCard {
    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        let table = self.table.clone();
        let mut s = open(&table);
        if s.dead || s.away {
            self.extra += 100_000_000;
            return Err(Fault::Gone);
        }
        let now = s.frame;
        while let Some(at) = s.script.iter().position(|(at, _)| *at <= now) {
            match s.script.remove(at).1 {
                Act::Out(p) => s.plugged[p] = false,
                Act::In(p) => s.plugged[p] = true,
                Act::Mix(x) => s.mix = x,
                Act::Pause(long) => self.extra += long,
                Act::Gap => {
                    self.gaps += 1;
                    self.fill_queue();
                    return Err(Fault::Gap);
                }
                Act::Away(long) => {
                    self.extra += long * 1_000_000_000 / u64::from(RATE);
                    return Err(Fault::Gone);
                }
            }
        }
        let factors = Factors::new(&s);
        for (i, to) in input.chunks_exact_mut(self.facts.ins).enumerate() {
            let sound = self.frame(&s, &factors, now + i as u64);
            to.iter_mut().zip(sound).for_each(|(to, x)| *to = x as f32);
        }
        s.frame += self.facts.block as u64;
        Ok(self.facts.block)
    }

    fn write(&mut self, out: Quiet<'_>) -> Result<(), Fault> {
        let table = self.table.clone();
        let mut s = open(&table);
        if s.away {
            return Err(Fault::Gone);
        }
        for frame in out.numbers().chunks_exact(self.facts.outs) {
            let frame = std::array::from_fn(|i| frame.get(i).copied().unwrap_or(0.0));
            for (x, last) in frame.iter().zip(self.last) {
                // Something that isn't a number is worse than any level.
                let loud = if x.is_finite() { x.abs() } else { f32::INFINITY };
                s.loudest = s.loudest.max(loud);
                s.step = s.step.max((x - last).abs());
            }
            s.silent_for = if frame == [0.0; FOUR] { s.silent_for + 1 } else { 0 };
            self.last = frame;
            self.queue.push_back(frame);
        }
        Ok(())
    }

    fn again(&mut self) -> Result<(), String> {
        self.extra += 100_000_000;
        let table = self.table.clone();
        let mut s = open(&table);
        if s.dead || s.away {
            return Err("It isn't plugged in".into());
        }
        if let Some(why) = &s.refuses {
            return Err(why.clone());
        }
        s.back_at = s.frame;
        self.facts.outs = s.outs_later;
        self.last = [0.0; FOUR];
        self.before = [0.0; FOUR];
        self.fill_queue();
        Ok(())
    }

    fn gaps(&self) -> u64 {
        self.gaps
    }

    fn volumes(&self) -> Volumes {
        let table = self.table.clone();
        Box::new(move || {
            let s = open(&table);
            let gone = (s.frame - s.back_at) as f64 / f64::from(RATE);
            let now = s.volumes_later.iter().rfind(|(at, _)| s.back_at > 0 && *at <= gone);
            now.map(|x| x.1.clone()).unwrap_or_default()
        })
    }

    fn now(&self) -> Nanos {
        open(&self.table).frame * 1_000_000_000 / u64::from(RATE) + self.extra
    }
}

/// Does everything as asked, and makes one [`Mistake`] all the time.
pub struct PretendPerson {
    table: Table,
    mistake: Option<Mistake>,
    /// Whether they really look when they are asked what they see. Otherwise they say what they expect.
    pub looks: bool,
    /// Whether there are players.
    pub players: bool,
    pending: Option<String>,
    /// The frame at which the answer comes.
    until: u64,
    /// Where they think that MIX stands. They only touch it when they are told.
    mix: Option<Mix>,
    /// Whether they turn MIX when they are asked to turn it while a note plays.
    pub turns: bool,
    /// Prints both sides of the talk.
    pub talks: bool,
    pub asked: Vec<Does>,
}

impl PretendPerson {
    pub fn new(table: Table, mistake: Option<Mistake>) -> Self {
        let it = Self {
            table,
            mistake,
            looks: true,
            players: true,
            pending: None,
            until: 0,
            mix: None,
            turns: true,
            talks: false,
            asked: vec![],
        };
        let mut state = open(&it.table);
        it.err(&mut state);
        drop(state);
        it
    }

    fn err(&self, state: &mut State) {
        if let Some(mistake) = &self.mistake {
            (mistake.does)(state);
        }
    }

    fn sees(&self, eye: Eye) -> &'static str {
        let s = open(&self.table);
        let looks = self.looks;
        let none = |wrong: bool| if looks && wrong { "1" } else { "0" };
        match eye {
            Eye::Phantom => {
                if looks && s.phantom {
                    "on"
                } else {
                    "off"
                }
            }
            Eye::PhantomLamp => {
                if looks && s.phantom {
                    "lit"
                } else {
                    "dark"
                }
            }
            Eye::Line => none(s.inst.contains(&true)),
            Eye::Pad => none(s.pad.iter().any(|x| *x > 0.0)),
            Eye::Gain => none(s.gain.iter().any(|x| *x > 0.0)),
            Eye::Mono => {
                if looks && s.mono {
                    "pressed"
                } else {
                    "not"
                }
            }
            Eye::Mix => {
                if looks && s.mix.is_finite() {
                    "between"
                } else {
                    "pb"
                }
            }
            Eye::Monitor => {
                if looks && s.monitor == Monitor::A {
                    "a"
                } else {
                    "b"
                }
            }
            Eye::Phones => {
                if looks && s.phones.is_finite() {
                    "higher"
                } else {
                    "lowest"
                }
            }
            Eye::Chargers => {
                if looks && s.one_charger {
                    "shared"
                } else {
                    "own"
                }
            }
            Eye::SourceVolume => {
                if looks && s.volume_not_highest {
                    "lower"
                } else {
                    "highest"
                }
            }
        }
    }
}

impl Person for PretendPerson {
    fn say(&mut self, text: &str) {
        if self.talks {
            println!("{text}");
        }
    }

    fn ask(&mut self, text: &str, does: &Does) {
        let second = u64::from(RATE);
        let mut line = String::new();
        let mut long = second / 2;
        let table = self.table.clone();
        let mut s = open(&table);
        let now = s.frame;
        match *does {
            Does::Safe => line = "silent".into(),
            Does::Look(eye) => {
                drop(s);
                line = self.sees(eye).into();
                s = open(&table);
            }
            Does::HasPlayer(_) => line = if self.players { "yes" } else { "no" }.into(),
            Does::Start => (),
            Does::Set(Setup { cables, monitor, mix, phones }) => {
                s.wires = cables.wires();
                s.monitor = monitor;
                if self.mix.replace(mix) != Some(mix) {
                    s.mix = if mix == Mix::Playback { f64::NEG_INFINITY } else { 0.0 };
                }
                s.phones = if phones == Knob::Lowest { f64::NEG_INFINITY } else { PHONES_MIDDLE };
                if cables == Cables::None {
                    s.notes = [[None; 2]; 2];
                }
                self.err(&mut s);
            }
            Does::Notes(notes) => s.notes = notes,
            Does::TurnMix { again } => {
                self.mix = Some(Mix::Input);
                // Four seconds for each way, in steps of 15 dB.
                let way = |i: u32| if i == 0 { f64::NEG_INFINITY } else { 15.0 * f64::from(i) - 60.0 };
                let steps: Vec<u32> = if again { (0..=4).rev().chain(1..=4).collect() } else { (1..=4).collect() };
                for (i, step) in steps.iter().enumerate().filter(|_| self.turns) {
                    s.script.push((now + second * (i as u64 + 1), Act::Mix(way(*step))));
                }
                long = second * (steps.len() as u64 + 3);
            }
            Does::PullPlayer(p, times) => {
                for i in 0..times as u64 {
                    s.script.push((now + second * (4 * i + 1), Act::Out(p)));
                    s.script.push((now + second * (4 * i + 3), Act::In(p)));
                }
                long = second * (4 * times as u64 + 1);
            }
            Does::SwitchOff(p) => s.on[p] = false,
            Does::SwitchOn(p) => s.on[p] = true,
            // The card has a supply of its own, so without USB or without the supply it is gone.
            Does::PullOut(Pull::Usb | Pull::Supply | Pull::Both) => {
                s.away = true;
                long = 0;
            }
            Does::PutBack(_) => {
                s.away = false;
                long = 0;
            }
        }
        drop(s);
        if self.talks {
            println!("{text}\n> {line}");
        }
        self.asked.push(*does);
        self.pending = Some(line);
        self.until = now + long;
    }

    fn answer(&mut self) -> Option<Answer> {
        if open(&self.table).frame < self.until {
            return None;
        }
        self.pending.take().map(Answer::Line)
    }
}
