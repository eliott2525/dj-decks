//! Everything that runs in the callback of the mixer's card: two players in, the mixer, the room and the headphones out.

use crate::inlet::Inlet;
use crate::level::{Level, MOST_TRIM};
use crate::view::{LOST_CARD, Seen, State, View, Watch};
use crate::{Nanos, nanos};
use mixer_core::{Control, Frame, Listen, Meters, Mixer, Move, Outputs, SILENCE};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

/// Where each player is on the mixer's own card, when both are plugged into it: left and right of A, left and right of B.
/// Counted from 1, as on the card.
pub const IN: [[usize; 2]; 2] = [[1, 2], [3, 4]];

/// Where the room and the headphones are: left and right of each. Counted from 1. [`Outputs`] holds the rules.
pub const OUT: [[usize; 2]; 2] = [[1, 2], [3, 4]];

/// The longest part of a block that is made in one go.
const PART: usize = 4096;

/// How long nothing is heard after the card is back. A control that was moved meanwhile needs 30 ms to arrive, and a slider
/// that was closed must be closed before the first sound.
const SHUT_MS: u32 = 40;

/// The controls are read once in a block. In one that is longer than this, those of [`walks`] get to their new place in equal
/// steps, one for each so many frames. Two reads would find the same place twice, because a block is made in one go.
const STRIDE: usize = 128;

/// The controls that can be heard when they make one large step for each 512 frames. All others go to their place at once, so
/// a slider doesn't close later in a long block.
fn walks(control: Control) -> bool {
    matches!(control, Control::Gain(_) | Control::Filter(_) | Control::EchoAmount | Control::ReverbAmount)
}

const CONTROLS: usize = Control::ALL.len();

/// Where the sound of a player comes from.
#[derive(Debug)]
pub enum Source {
    /// Out of two inputs of the mixer's own card, that follow each other. `first` counts from 1. One clock counts for
    /// everything then, and nothing is corrected.
    Card { first: usize },
    /// From somewhere else: another card, a network or another program. It has a clock of its own. See [`crate::input`].
    Own(Box<Inlet>),
}

impl Source {
    /// Both players on the mixer's own card, in the order of [`IN`].
    pub fn card() -> [Self; 2] {
        IN.map(|[first, _]| Source::Card { first })
    }
}

/// Numbers that one side writes and the other reads. Nobody waits for anybody.
#[derive(Debug, Default)]
struct Side {
    state: AtomicU8,
    first: AtomicU32,
    quiet: [AtomicU32; 2],
    reserve: AtomicU32,
    line: AtomicU32,
    ppm: AtomicU32,
    stops: AtomicU64,
    refused: AtomicU32,
}

/// What a window, a panel or a log may turn and see, from any thread, while the card's callback runs.
#[derive(Debug)]
pub struct Shared {
    controls: [AtomicU32; CONTROLS],
    trims: [AtomicU32; 4],
    levels: [AtomicU32; 4],
    full: [AtomicU64; 4],
    /// The two channels, the room, the headphones, and what the two limiters leave.
    meters: [AtomicU32; 6],
    sides: [Side; 2],
    outs: AtomicU32,
    blocks: AtomicU64,
    /// Frames that the card had promised and didn't bring, and for how many seconds it has been so in every block.
    short: AtomicU64,
    unfed: AtomicU32,
    gone: AtomicBool,
    /// How often the card came back.
    losses: AtomicU64,
    rate: u32,
}

fn set(to: &AtomicU32, x: f32) {
    to.store(x.to_bits(), Ordering::Relaxed);
}

fn get(from: &AtomicU32) -> f32 {
    f32::from_bits(from.load(Ordering::Relaxed))
}

impl Shared {
    fn new(rate: u32) -> Self {
        Self {
            controls: Control::ALL.map(|c| AtomicU32::new(c.range().1.to_bits())),
            trims: std::array::from_fn(|_| AtomicU32::new(1.0_f32.to_bits())),
            levels: Default::default(),
            full: Default::default(),
            meters: Default::default(),
            sides: Default::default(),
            outs: AtomicU32::new(0),
            blocks: AtomicU64::new(0),
            short: AtomicU64::new(0),
            unfed: AtomicU32::new(0),
            gone: AtomicBool::new(false),
            losses: AtomicU64::new(0),
            rate,
        }
    }

    /// Moves a control. Only the newest place counts, so a fast hand never fills a queue.
    pub fn turn(&self, control: Control, value: f32) {
        if let Some((to, _)) = self.controls.iter().zip(Control::ALL).find(|(_, c)| *c == control) {
            set(to, value);
        }
    }

    /// Where the last [`turn`](Shared::turn) has put a control, whoever that was.
    pub fn at(&self, control: Control) -> f32 {
        self.controls.iter().zip(Control::ALL).find(|(_, c)| *c == control).map_or(0.0, |(at, _)| get(at))
    }

    /// The factor of one input, counted from 1: from 0 to [`MOST_TRIM`]. It makes left and right of one player equally loud.
    /// Something that isn't a number is ignored.
    pub fn trim(&self, input: usize, factor: f32) {
        if let Some(to) = input.checked_sub(1).and_then(|i| self.trims.get(i)).filter(|_| factor.is_finite()) {
            set(to, factor.clamp(0.0, MOST_TRIM));
        }
    }

    /// The driver says that the mixer's card is gone. The next block means that it is back.
    pub fn card_gone(&self) {
        self.gone.store(true, Ordering::Release);
    }

    /// The channels before their sliders, the room and the headphones before their limiters, and what these leave.
    pub fn meters(&self) -> [f32; 6] {
        self.meters.each_ref().map(get)
    }

    /// Blocks that were made since the start.
    pub fn blocks(&self) -> u64 {
        self.blocks.load(Ordering::Acquire)
    }

    /// Frames that the card asked for without bringing the same number of them.
    pub fn short(&self) -> u64 {
        self.short.load(Ordering::Relaxed)
    }

    /// Everything as it is now. `watch` stays with whoever looks, and `now` is on the same clock as the card's callback.
    pub fn look(&self, watch: &mut Watch, now: Nanos) -> View {
        let card = watch.card(self.blocks(), self.gone.load(Ordering::Acquire), now);
        let running = card == crate::Card::Running;
        let players = self.sides.each_ref().map(|s| Seen {
            state: State::ALL
                .get(s.state.load(Ordering::Relaxed) as usize)
                .copied()
                .filter(|_| running)
                .unwrap_or(State::Unknown),
            first: s.first.load(Ordering::Relaxed),
            quiet: s.quiet.each_ref().map(get),
            reserve: get(&s.reserve),
            line: s.line.load(Ordering::Relaxed),
            ppm: get(&s.ppm),
            stops: s.stops.load(Ordering::Relaxed),
            refused: s.refused.load(Ordering::Relaxed),
        });
        View {
            card,
            rate: self.rate,
            losses: self.losses.load(Ordering::Relaxed),
            unfed: get(&self.unfed),
            outs: self.outs.load(Ordering::Relaxed),
            players,
            levels: running.then(|| self.levels.each_ref().map(get)),
            full: self.full.each_ref().map(|x| x.load(Ordering::Relaxed)),
        }
    }

    fn show(&self, m: Meters) {
        let [a, b] = m.channels;
        for (to, x) in self.meters.iter().zip([a, b, m.room, m.phones, m.room_held, m.phones_held]) {
            set(to, x);
        }
    }
}

/// One player on its way to its channel.
#[derive(Debug)]
struct Way {
    from: Source,
    levels: [Level; 2],
    sound: Vec<Frame>,
}

/// The mixer with two live players. It belongs to the callback of the mixer's card. After it was made, nothing in it reserves
/// memory, waits, or asks the system.
#[derive(Debug)]
pub struct LiveMixer {
    rate: u32,
    ways: [Way; 2],
    mixer: Mixer,
    outputs: Outputs,
    /// The controls as the mixer knows them. Not a number until it was told.
    told: [u32; CONTROLS],
    room: Vec<Frame>,
    phones: Vec<Frame>,
    last: Option<Nanos>,
    /// Frames for which the outputs stay closed.
    shut: usize,
    /// Frames since the card last brought as many as it asked for.
    unfed: u64,
    shared: Arc<Shared>,
}

/// Two inputs of an interleaved block, from its frame `done` on. Says how many frames weren't there, or `None` when the card
/// has no such inputs. It never takes other ones in their place.
fn take(input: &[f32], ins: usize, first: usize, done: usize, sound: &mut [Frame]) -> Option<usize> {
    let left = first.checked_sub(1).filter(|left| left + 2 <= ins);
    let mut came = 0;
    if let Some(left) = left {
        for (to, frame) in sound.iter_mut().zip(input.chunks_exact(ins).skip(done)) {
            if let Some(&[l, r]) = frame.get(left..left + 2) {
                *to = [l, r];
            }
            came += 1;
        }
    }
    for to in sound.iter_mut().skip(came) {
        *to = SILENCE;
    }
    left.map(|_| sound.len() - came)
}

impl LiveMixer {
    /// A silent mixer for a card of this rate, with the sounds of player A and player B. All memory is reserved here.
    pub fn new(rate: u32, from: [Source; 2]) -> Self {
        let way = |from| Way { from, levels: [Level::new(rate), Level::new(rate)], sound: vec![SILENCE; PART] };
        Self {
            rate,
            ways: from.map(way),
            mixer: Mixer::new(rate),
            outputs: Outputs::new(rate),
            told: [f32::NAN.to_bits(); CONTROLS],
            room: vec![SILENCE; PART],
            phones: vec![SILENCE; PART],
            last: None,
            shut: 0,
            unfed: 0,
            shared: Arc::new(Shared::new(rate)),
        }
    }

    pub fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    /// How many frames after its arrival a sound of each player leaves this program: its reserve and the mixer's limiter.
    /// The block that the card itself needs to bring a sound and to take one isn't in it.
    pub fn delays(&self) -> [usize; 2] {
        self.ways.each_ref().map(|w| {
            self.mixer.delay()
                + match &w.from {
                    Source::Card { .. } => 0,
                    Source::Own(inlet) => inlet.line(),
                }
        })
    }

    /// What went into the two channels in the last block, before the mixer. Only right for blocks of up to 4,096 frames.
    pub fn channels(&self) -> [&[Frame]; 2] {
        self.ways.each_ref().map(|w| w.sound.as_slice())
    }

    /// Where the last block found each control. It isn't a number before the first block.
    pub fn told(&self) -> impl Iterator<Item = (Control, f32)> {
        Control::ALL.into_iter().zip(self.told.map(f32::from_bits))
    }

    /// What the last block had noticed of each player: see [`Inlet::noticed`]. Zeros for one on the mixer's own card.
    pub fn noticed(&self) -> [[u64; 2]; 2] {
        self.ways.each_ref().map(|w| match &w.from {
            Source::Card { .. } => [0; 2],
            Source::Own(inlet) => inlet.noticed(),
        })
    }

    /// The card brings `input`, with `ins` numbers for each frame, and asks for `out`, with `outs` for each. A card that only
    /// plays brings nothing. `now` is the moment of this call, on the clock that every [`crate::Feed`] uses too.
    pub fn fill(&mut self, input: &[f32], ins: usize, out: &mut [f32], outs: usize, now: Nanos) {
        let frames = out.len().checked_div(outs).unwrap_or(0);
        if frames == 0 {
            out.fill(0.0);
            return;
        }
        let shared = self.shared.clone();
        let away = self.last.is_some_and(|last| now.saturating_sub(last) > LOST_CARD);
        if shared.gone.swap(false, Ordering::AcqRel) || away {
            self.back();
        }
        self.last = Some(now);
        self.turn(shared.controls.each_ref().map(|new| new.load(Ordering::Relaxed)), frames);
        let trims = shared.trims.each_ref().map(get);
        let mut done = 0;
        for out in out.chunks_mut(PART * outs) {
            let n = out.len() / outs;
            let [a, b, c, d] = trims;
            let mut missing = 0;
            for ((way, trims), side) in self.ways.iter_mut().zip([[a, b], [c, d]]).zip(&shared.sides) {
                let now = now + nanos(done, self.rate);
                let short = way.fetch(input, ins, done, n, trims, now);
                missing = missing.max(short.unwrap_or(0));
                way.show(side, short.is_some(), now, self.rate);
            }
            shared.short.fetch_add(missing as u64, Ordering::Relaxed);
            self.unfed = if missing > 0 { self.unfed.saturating_add(n as u64) } else { 0 };
            let [a, b] = self.ways.each_ref().map(|w| w.sound.get(..n).unwrap_or_default());
            let (room, phones) =
                (self.room.get_mut(..n).unwrap_or_default(), self.phones.get_mut(..n).unwrap_or_default());
            self.mixer.render([a, b], room, phones);
            let listen = (self.shut == 0).then_some(Listen::Separate);
            self.outputs.write(listen, room, phones, out, outs);
            self.shut = self.shut.saturating_sub(n);
            done += n;
        }
        let [a, b] = &self.ways;
        let inputs = a.levels.iter().chain(&b.levels);
        for ((level, now), full) in inputs.zip(&shared.levels).zip(&shared.full) {
            set(now, level.now());
            full.store(level.full(), Ordering::Relaxed);
        }
        shared.show(self.mixer.meters());
        set(&shared.unfed, self.unfed as f32 / self.rate.max(1) as f32);
        shared.outs.store(outs as u32, Ordering::Relaxed);
        shared.blocks.fetch_add(1, Ordering::Release);
    }

    /// Tells the mixer which controls stand somewhere else, for a block of so many frames.
    fn turn(&mut self, news: [u32; CONTROLS], frames: usize) {
        // Behind closed outputs, every control has to arrive as soon as it can (rule 114).
        let steps = if self.shut > 0 { 1 } else { frames.min(PART).div_ceil(STRIDE) };
        let begin = self.mixer.frame();
        // The mixer takes its moves in the order of their moments.
        for step in 1..=steps {
            for ((control, told), new) in Control::ALL.into_iter().zip(&mut self.told).zip(news) {
                if new == *told {
                    continue;
                }
                let (old, to) = (f32::from_bits(*told), f32::from_bits(new));
                // The first block knows no old place.
                let last = !walks(control) || !(to - old).is_finite() || step == steps;
                let value = if last { to } else { old + (to - old) * step as f32 / steps as f32 };
                let at = begin + ((step - 1) * STRIDE) as u64;
                if self.mixer.turn(Move { control, value, at }).is_ok() && last {
                    *told = new;
                }
            }
        }
    }

    /// The card was away and is back. What was on its way then is old, so it goes nowhere. The outputs stay closed until every
    /// control is where it is now, and then the sound rises.
    fn back(&mut self) {
        self.outputs.close();
        self.shut = (self.rate * SHUT_MS / 1000) as usize;
        if self.last.is_some() {
            self.shared.losses.fetch_add(1, Ordering::Relaxed);
        }
        for way in &mut self.ways {
            way.levels.iter_mut().for_each(Level::rest);
            if let Source::Own(inlet) = &mut way.from {
                inlet.rest();
            }
        }
    }
}

impl Way {
    /// Gets the next frames, with their levels. `None` when the card has no such inputs, or how many frames it left out.
    fn fetch(
        &mut self,
        input: &[f32],
        ins: usize,
        done: usize,
        frames: usize,
        trims: [f32; 2],
        now: Nanos,
    ) -> Option<usize> {
        let sound = self.sound.get_mut(..frames).unwrap_or_default();
        let short = match &mut self.from {
            Source::Card { first } => take(input, ins, *first, done, sound),
            Source::Own(inlet) => {
                inlet.read(sound, now);
                Some(0)
            }
        };
        let [left, right] = &mut self.levels;
        for x in sound {
            *x = [left.pass(x[0], trims[0]), right.pass(x[1], trims[1])];
        }
        short
    }

    fn show(&self, side: &Side, there: bool, now: Nanos, rate: u32) {
        let state = match &self.from {
            Source::Own(inlet) => {
                set(&side.reserve, inlet.reserve() as f32);
                side.line.store(inlet.line() as u32, Ordering::Relaxed);
                set(&side.ppm, (inlet.pace() * 1e6) as f32);
                side.stops.store(inlet.stops(), Ordering::Relaxed);
                side.refused.store(inlet.refused(), Ordering::Relaxed);
                inlet.state(now)
            }
            Source::Card { first } => {
                side.first.store(*first as u32, Ordering::Relaxed);
                if there { State::Playing } else { State::NoInput }
            }
        };
        for (to, level) in side.quiet.iter().zip(&self.levels) {
            set(to, level.quiet() as f32 / rate.max(1) as f32);
        }
        side.state.store(state as u8, Ordering::Relaxed);
    }
}
