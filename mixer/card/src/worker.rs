//! Makes one block after the other, and measures what comes back. Everything here runs between two blocks of the card: it
//! never panics, waits for nobody except the card, and reserves no memory.
//!
//! It knows nothing about checks. It gets an [`Order`], and twice a second it sends a [`Window`].

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing))]

use crate::card::{Card, Facts, Fault};
use crate::guard::{Guard, Refused};
use crate::measure::{Meter, PART, Sound, Table, WINDOW};
use crate::tone::{Gate, LEVEL, LONGEST, Note, PATTERN, PITCHES, pattern, wave};
use crate::{FOUR, Nanos, RATE};
use mixer_core::{Control, Frame, SILENCE};
use mixer_live::{Blocks, Feed, LiveMixer, Shared, Source, View, Watch, input};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

/// Longer than any block of any card that this program opens.
const LONGEST_BLOCK: usize = 1024;
const MOST_CHANNELS: usize = 32;

/// For so long the outputs must have been silent before a window counts as quiet, and a sound must have been steady before a
/// window counts as whole. In frames: 0.3 s and 0.15 s. Every sound is back within that time.
const CALM: u64 = 14_400;
const STEADY: u64 = 7_200;

/// From here on, an input is so loud that the sound ends at once: 1 dB below full.
const FAR_TOO_LOUD: f32 = 0.89;

/// Below this, the note of a player counts as gone: -66 dB. And after so many parts of 1.25 ms.
const GONE: f32 = 0.000_5;
const GONE_PARTS: u32 = 16;

/// After so many turns the worker ends, whatever the card does.
const MOST_STOPPING: usize = 4_000;

/// Twelve sockets are measured and written down: four outputs as the card gets them, four inputs, and four outputs of a
/// mixer that listens to the inputs. The last ones never reach the card.
pub const TRACKS: usize = 3 * FOUR;

/// What the checks may ask for. One sound at a time: a new one is ignored until the last one is over.
#[derive(Debug)]
pub enum Order {
    /// One note on one output, counted from 1, for so many frames.
    Note { output: usize, frames: u64 },
    /// Our mixer with its two quiet notes, on all four outputs.
    Mixer,
    /// The pattern on one output. `into` is filled with the four inputs from then on, frame by frame.
    Pattern { output: usize, into: Box<[f32]> },
    /// Ends every sound.
    Silence,
    /// Room for [`TRACKS`] numbers per frame. As long as there is some, everything is written down.
    Room(Vec<f32>),
}

/// What comes back.
#[derive(Debug)]
pub enum Event {
    Window(Window),
    Pattern(Box<[f32]>),
    Tracks(Vec<f32>),
    /// The card was gone and is back. It may have changed.
    Back(Facts),
}

/// Which sound plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playing {
    /// Nothing has left the program for a while, so the inputs show their floor.
    Nothing,
    /// The note is steady on this output, for the whole window and some time before.
    Note(usize),
    /// The same for the two notes of our mixer.
    Mixer,
    /// Something is just rising or falling. This window says nothing about levels.
    Changing,
}

/// Half a second.
#[derive(Debug, Clone, Copy)]
pub struct Window {
    pub now: Nanos,
    pub playing: Playing,
    /// What the live mixer says about its card and its inputs.
    pub view: View,
    pub blocks: u64,
    pub short: u64,
    /// Gaps that the driver reported: outputs, inputs.
    pub gaps: [u64; 2],
    /// The longest pause between two blocks in this window.
    pub pause: Nanos,
    pub refused: Option<Refused>,
    /// A sound ended early, because an input became far too loud.
    pub too_loud: bool,
    /// What the card got, what it brought, and what the mixer that listens would play.
    pub outs: [Sound; FOUR],
    pub ins: [Sound; FOUR],
    pub mix: [Sound; FOUR],
    /// How often a steady sound on each input came to an end.
    pub ends: [u64; FOUR],
    /// Windows that nobody fetched, and frames that weren't written down for want of room.
    pub missed: u64,
    pub unwritten: u64,
}

#[derive(Debug)]
struct Catch {
    output: usize,
    into: Box<[f32]>,
    /// Frames of the pattern that were played, and frames that were caught. It catches from the block after the first one.
    played: usize,
    caught: usize,
}

/// Counts how often a steady sound ends.
#[derive(Debug, Clone, Copy, Default)]
struct Ends {
    loud: u32,
    quiet: u32,
    count: u64,
}

impl Ends {
    fn part(&mut self, peak: f32) {
        if peak >= GONE {
            (self.loud, self.quiet) = (self.loud.saturating_add(1), 0);
        } else {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet == GONE_PARTS {
                self.count += u64::from(self.loud >= GONE_PARTS);
                self.loud = 0;
            }
        }
    }
}

/// Our mixer with two players that are only notes. It never hears the inputs, so nothing can go round.
struct Proof {
    mixer: LiveMixer,
    feeds: [Feed; 2],
    sounds: [Vec<Frame>; 2],
    out: Vec<f32>,
    gate: Gate,
    at: u64,
}

/// How loud each player of [`Proof`] is. The mixer halves it, and both together stay below the limit.
pub const PLAYER_LEVEL: f64 = LEVEL * 0.9;

pub struct Worker {
    card: Box<dyn Card>,
    facts: Facts,
    guard: Guard,
    note: Option<(usize, Note)>,
    proof: Proof,
    /// It has the inputs of the card, and shows what a mixer would show. It is never heard.
    listen: LiveMixer,
    shared: Arc<Shared>,
    watch: Watch,
    pattern: Vec<f32>,
    catch: Option<Catch>,
    room: Vec<Vec<f32>>,
    track: Option<Vec<f32>>,
    /// What didn't fit into the queue yet.
    late: [Option<Event>; 3],
    orders: Receiver<Order>,
    events: SyncSender<Event>,
    stop: Arc<AtomicBool>,

    input: Vec<f32>,
    out: Vec<f32>,
    mix: Vec<f32>,
    table: Table,
    meters: [Meter; TRACKS],
    ends: [Ends; FOUR],
    at: usize,
    silent_for: u64,
    steady_for: u64,
    last: Option<Nanos>,
    pause: Nanos,
    window_began: Nanos,
    gone: bool,
    stopping: usize,
    too_loud: bool,
    missed: u64,
    unwritten: u64,
}

/// What the checks hold: the way to the worker and back.
pub struct Link {
    pub orders: SyncSender<Order>,
    pub events: Receiver<Event>,
    /// The mixer that listens, and our mixer with its two notes. Their controls may be turned at any time.
    pub listen: Arc<Shared>,
    pub proof: Arc<Shared>,
    pub facts: Facts,
    /// When it is true, every sound falls and the worker ends.
    pub stop: Arc<AtomicBool>,
}

/// The first four numbers of a frame.
fn four(frame: &[f32]) -> [f32; FOUR] {
    std::array::from_fn(|i| frame.get(i).copied().unwrap_or(0.0))
}

impl Worker {
    /// `stop` may be set by anybody, also from a signal.
    pub fn new(card: Box<dyn Card>, stop: Arc<AtomicBool>) -> (Self, Link) {
        let facts = card.facts().clone();
        let (orders, orders_in) = sync_channel(64);
        let (events_out, events) = sync_channel(64);
        let listen = LiveMixer::new(RATE, Source::card());
        let blocks = Blocks { piece: facts.block, card: facts.block, ..Blocks::default() };
        let [(a, one), (b, two)] = [input(RATE, blocks), input(RATE, blocks)];
        let mixer = LiveMixer::new(RATE, [one, two].map(|x| Source::Own(Box::new(x))));
        let (shared, proof) = (listen.shared(), mixer.shared());
        for it in [&shared, &proof] {
            it.turn(Control::Main, 1.0);
            it.turn(Control::Phones, 1.0);
        }
        let size = LONGEST_BLOCK * MOST_CHANNELS;
        let ends =
            Link { orders, events, listen: shared.clone(), proof, facts: facts.clone(), stop: stop.clone() };
        let it = Self {
            window_began: card.now(),
            card,
            facts,
            guard: Guard::new(),
            note: None,
            proof: Proof {
                mixer,
                feeds: [a, b],
                sounds: [vec![SILENCE; LONGEST_BLOCK], vec![SILENCE; LONGEST_BLOCK]],
                out: vec![0.0; LONGEST_BLOCK * FOUR],
                gate: Gate::default(),
                at: 0,
            },
            listen,
            shared,
            watch: Watch::default(),
            pattern: pattern(),
            catch: None,
            room: Vec::with_capacity(64),
            track: None,
            late: [None, None, None],
            orders: orders_in,
            events: events_out,
            stop,
            input: vec![0.0; size],
            out: vec![0.0; size],
            mix: vec![0.0; size],
            table: Table::new(),
            meters: [Meter::default(); TRACKS],
            ends: [Ends::default(); FOUR],
            at: 0,
            silent_for: 0,
            steady_for: 0,
            last: None,
            pause: 0,
            gone: false,
            stopping: 0,
            too_loud: false,
            missed: 0,
            unwritten: 0,
        };
        (it, ends)
    }

    /// One block. False when it has ended: the last sound has fallen, and the card has played it.
    pub fn step(&mut self) -> bool {
        self.fetch_orders();
        let stopping = self.stop.load(Ordering::Acquire);
        if stopping {
            self.silence();
            self.stopping += 1;
            // The second half is for a card that only reports gaps.
            if self.gone
                || self.silent_for > (self.facts.buffer() + self.facts.block) as u64
                || self.stopping > MOST_STOPPING
            {
                return false;
            }
        }
        if self.gone {
            self.look_for_it();
            return true;
        }
        let (block, ins, outs) = (self.facts.block, self.facts.ins, self.facts.outs);
        let came = match self.card.read(self.input.get_mut(..block * ins).unwrap_or_default()) {
            Ok(came) => came,
            Err(fault) => {
                self.lost(fault);
                return true;
            }
        };
        let now = self.card.now();
        if let Some(last) = self.last.replace(now) {
            self.pause = self.pause.max(now.saturating_sub(last));
        }
        self.catch_inputs(came);
        self.render(now);
        self.listen.fill(
            self.input.get(..came * ins).unwrap_or_default(),
            ins,
            self.mix.get_mut(..block * outs).unwrap_or_default(),
            outs,
            now,
        );
        let out = self.guard.pass(self.out.get_mut(..block * outs).unwrap_or_default(), outs);
        if let Err(fault) = self.card.write(out) {
            self.lost(fault);
            return true;
        }
        self.measure(came, now);
        true
    }

    fn fetch_orders(&mut self) {
        while let Ok(order) = self.orders.try_recv() {
            // One sound at a time, and none while the card is away. What comes too early is dropped, so nothing ever starts
            // later than it was asked for.
            let free = !self.gone
                && self.note.is_none()
                && self.catch.is_none()
                && self.proof.gate.is_closed()
                && !self.stop.load(Ordering::Acquire);
            match order {
                Order::Note { output: output @ 1..=FOUR, frames } if free => {
                    self.guard.open(std::array::from_fn(|i| i + 1 == output));
                    self.note = Some((output, Note::new(frames)));
                }
                Order::Mixer if free => {
                    self.guard.open([true; FOUR]);
                    self.proof.at = 0;
                    self.proof.gate.open();
                    for feed in &mut self.proof.feeds {
                        // The same rate on both sides, so it can't be refused.
                        let _ = feed.start(RATE);
                    }
                }
                Order::Pattern { output: output @ 1..=FOUR, into } if free => {
                    self.guard.open(std::array::from_fn(|i| i + 1 == output));
                    self.catch = Some(Catch { output, into, played: 0, caught: 0 });
                }
                Order::Silence => self.silence(),
                Order::Room(room) => {
                    if self.track.is_none() {
                        self.track = Some(room);
                    } else if self.room.len() < self.room.capacity() {
                        self.room.push(room);
                    }
                }
                Order::Note { .. } | Order::Mixer | Order::Pattern { .. } => (),
            }
        }
        let [a, b, c] = &mut self.late;
        for late in [a, b, c] {
            if let Some(event) = late.take()
                && let Err(TrySendError::Full(event)) = self.events.try_send(event)
            {
                *late = Some(event);
            }
        }
    }

    fn silence(&mut self) {
        if let Some((_, note)) = &mut self.note {
            note.gate.close();
        }
        self.proof.gate.close();
    }

    /// Nothing that was playing goes on after a gap or after the card was away.
    fn lost(&mut self, fault: Fault) {
        self.note = None;
        self.proof.gate.cut();
        self.guard.open([false; FOUR]);
        self.out.fill(0.0);
        self.steady_for = 0;
        if let Some(catch) = &mut self.catch {
            // What was caught has a hole in it.
            catch.into.fill(0.0);
            (catch.played, catch.caught) = (PATTERN, catch.into.len() / FOUR);
        }
        self.finish_catch();
        if fault == Fault::Gone {
            self.gone = true;
            self.last = None;
            self.shared.card_gone();
            self.meters = [Meter::default(); TRACKS];
            self.at = 0;
            self.send_window(self.card.now());
        }
    }

    fn look_for_it(&mut self) {
        if self.card.again() {
            self.facts.clone_from(self.card.facts());
            self.gone = false;
            self.silent_for = 0;
            self.keep(0, Event::Back(self.facts.clone()));
        }
        let now = self.card.now();
        if now.saturating_sub(self.window_began) >= 500_000_000 {
            self.send_window(now);
        }
    }

    /// Fills `out`. Whatever happens here, [`Guard`] comes after it.
    fn render(&mut self, now: Nanos) {
        let (block, outs) = (self.facts.block, self.facts.outs);
        let out = self.out.get_mut(..block * outs).unwrap_or_default();
        out.fill(0.0);
        if let Some((output, note)) = &mut self.note {
            for frame in out.chunks_exact_mut(outs.max(1)) {
                let x = note.next();
                if let Some(to) = frame.get_mut(*output - 1) {
                    *to = x;
                }
            }
            if note.is_over() {
                self.note = None;
            }
        }
        if let Some(catch) = &mut self.catch {
            for (frame, x) in out.chunks_exact_mut(outs.max(1)).zip(self.pattern.iter().skip(catch.played)) {
                if let Some(to) = frame.get_mut(catch.output - 1) {
                    *to = *x;
                }
            }
            catch.played += block;
        }
        self.proof.render(out, block, outs, now);
    }

    fn catch_inputs(&mut self, came: usize) {
        let ins = self.facts.ins;
        if let Some(catch) = self.catch.as_mut().filter(|c| c.played > 0) {
            let frames = catch.into.chunks_exact_mut(FOUR).skip(catch.caught);
            for (to, from) in frames.zip(self.input.chunks_exact(ins.max(1)).take(came)) {
                to.copy_from_slice(&four(from));
            }
            catch.caught += came;
        }
        self.finish_catch();
    }

    fn finish_catch(&mut self) {
        if let Some(catch) = self.catch.take_if(|c| c.caught >= c.into.len() / FOUR && c.played >= PATTERN) {
            self.keep(1, Event::Pattern(catch.into));
        }
    }

    fn keep(&mut self, place: usize, event: Event) {
        if let Err(TrySendError::Full(event)) = self.events.try_send(event)
            && let Some(late) = self.late.get_mut(place)
        {
            *late = Some(event);
        }
    }

    fn measure(&mut self, came: usize, now: Nanos) {
        let (block, ins, outs) = (self.facts.block, self.facts.ins.max(1), self.facts.outs.max(1));
        let steady = match &self.note {
            Some((_, note)) => note.gate.is_open(),
            None => self.proof.gate.is_open(),
        };
        for i in 0..block {
            let part = |from: &[f32], width: usize| four(from.get(i * width..(i + 1) * width).unwrap_or_default());
            let [o, m] = [part(&self.out, outs), part(&self.mix, outs)];
            let n = if i < came { part(&self.input, ins) } else { [0.0; FOUR] };
            let mut all = [0.0; TRACKS];
            for (to, from) in all.iter_mut().zip(o.iter().chain(&n).chain(&m)) {
                *to = *from;
            }
            self.silent_for = if o == [0.0; FOUR] { self.silent_for + 1 } else { 0 };
            self.steady_for = if steady { self.steady_for + 1 } else { 0 };
            if n.iter().any(|x| x.abs() >= FAR_TOO_LOUD) && self.silent_for < CALM {
                self.too_loud = true;
                if let Some((_, note)) = &mut self.note {
                    note.gate.close_quickly();
                }
                self.proof.gate.close_quickly();
            }
            for (meter, x) in self.meters.iter_mut().zip(all) {
                meter.take(&self.table, self.at, x);
            }
            self.write_down(&all);
            self.at += 1;
            if self.at % PART == 0 {
                for (k, meter) in self.meters.iter_mut().enumerate() {
                    let peak = meter.part();
                    if let Some(ends) = k.checked_sub(FOUR).and_then(|k| self.ends.get_mut(k)) {
                        ends.part(peak);
                    }
                }
            }
            if self.at == WINDOW {
                self.at = 0;
                self.send_window(now);
            }
        }
    }

    fn write_down(&mut self, all: &[f32; TRACKS]) {
        let Some(track) = &mut self.track else {
            self.unwritten += 1;
            return;
        };
        track.extend_from_slice(all);
        if track.len() + TRACKS > track.capacity()
            && let Some(full) = std::mem::replace(&mut self.track, self.room.pop())
        {
            self.keep(2, Event::Tracks(full));
        }
    }

    fn send_window(&mut self, now: Nanos) {
        let mut sounds = [Sound::default(); TRACKS];
        for (sound, meter) in sounds.iter_mut().zip(&mut self.meters) {
            *sound = meter.end();
        }
        let part = |from: usize| std::array::from_fn(|i| sounds.get(from + i).copied().unwrap_or_default());
        let long = WINDOW as u64;
        let playing = if self.silent_for >= long + CALM {
            Playing::Nothing
        } else if self.steady_for >= long + STEADY {
            self.note.as_ref().map_or(Playing::Mixer, |(output, _)| Playing::Note(*output))
        } else {
            Playing::Changing
        };
        let window = Window {
            now,
            playing,
            view: self.shared.look(&mut self.watch, now),
            blocks: self.shared.blocks(),
            short: self.shared.short(),
            gaps: self.card.gaps(),
            pause: std::mem::take(&mut self.pause),
            refused: self.guard.refused(),
            too_loud: std::mem::take(&mut self.too_loud),
            outs: part(0),
            ins: part(FOUR),
            mix: part(2 * FOUR),
            ends: self.ends.map(|e| e.count),
            missed: self.missed,
            unwritten: self.unwritten,
        };
        self.window_began = now;
        if self.events.try_send(Event::Window(window)).is_err() {
            self.missed += 1;
        }
    }
}

impl Proof {
    fn render(&mut self, out: &mut [f32], block: usize, outs: usize, now: Nanos) {
        if self.gate.is_closed() {
            return;
        }
        for ((feed, sound), pitch) in self.feeds.iter_mut().zip(&mut self.sounds).zip(PITCHES) {
            let sound = sound.get_mut(..block).unwrap_or_default();
            for (i, x) in sound.iter_mut().enumerate() {
                *x = [(wave(pitch, self.at + i as u64) * PLAYER_LEVEL) as f32; 2];
            }
            feed.push(sound, now);
        }
        self.at += block as u64;
        if self.at >= LONGEST {
            self.gate.close();
        }
        let mine = self.out.get_mut(..block * FOUR).unwrap_or_default();
        self.mixer.fill(&[], 0, mine, FOUR, now);
        for (to, from) in out.chunks_exact_mut(outs.max(1)).zip(mine.chunks_exact(FOUR)) {
            let gate = self.gate.next() as f32;
            for (to, x) in to.iter_mut().zip(from) {
                *to += x * gate;
            }
        }
        if self.gate.is_closed() {
            self.feeds.iter_mut().for_each(Feed::stop);
        }
    }
}
