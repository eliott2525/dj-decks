//! One life of the mixer program, played again from its files.
//!
//! Everything in the program that isn't calculated is in the files: which pieces came, with their moments; which of them the
//! card had noticed at each block; when it asked, and where the controls were. The rest is the real code of the program, so
//! each number that the card got has to come out again.
//!
//! What can't be done again: the card looks at a player at the very moment, some millionths of a second long, in which a new
//! stream of that player begins. The mixer then may have seen half of it. The replay counts these looks.

use super::Follow;
use super::file::Entries;
use mixer_core::{Channel, Control, Frame};
use mixer_live::{Blocks, LiveMixer, Nanos, Shared, Source, Watch, input};
use mixer_program::OUTS;
use mixer_program::desk::{Desk, Made, STOOD_STILL};
use mixer_program::receive::Receiver;
use mixer_program::tape::{BEGINS, ENDS, GONE, LOST, NOTICED, made};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

/// While the files grow, so many entries of `desk` stay unread. That is about 2 s, and all other files are ready by then:
/// each one is written by a thread of its own.
const BEHIND: u64 = 750;
/// In blocks that the mixer didn't make, nobody noticed any piece. What is older than this was certainly there.
const OLD: Nanos = 1_000_000_000;
/// So many events before a difference are told.
const JUST: usize = 6;

/// How the mixer program was started.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    pub rate: u32,
    pub blocks: Blocks,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { rate: crate::RATE, blocks: crate::evening::BLOCKS }
    }
}

/// Somebody who hears of everything in its order. All moments are on the clock of this mixer.
pub trait Ear {
    fn connects(&mut self, _: Channel, _rate: u32, _now: Nanos) {}
    fn piece(&mut self, _: Channel, _number: u64, _: &[Frame], _now: Nanos) {}
    /// The player had sent this piece, whether or not there was room for it.
    fn sent(&mut self, _: Channel, _connection: u64, _number: u64, _: &[Frame], _now: Nanos) {}
    fn ends(&mut self, _: Channel, _now: Nanos) {}
    fn card_gone(&mut self, _now: Nanos) {}
    /// Before a block is made.
    fn asks(&mut self, _now: Nanos) {}
    fn block(&mut self, _number: u64, _now: Nanos, _: Made, _: &LiveMixer, _out: &[f32]) {}
}

/// Nobody.
impl Ear for () {}

/// What happened, for somebody who looks for the reason of a difference.
#[derive(Debug, Clone, Copy)]
enum Event {
    Begins(Channel, u32),
    Ends(Channel),
    Jumps(Channel, u64, u64),
    Lost(Channel, u64),
    Turns(Control, f32),
    Block(u64, u64),
}

impl std::fmt::Display for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Begins(c, rate) => write!(f, "a connection of {c:?} began, with {rate} frames per second"),
            Event::Ends(c) => write!(f, "the connection of {c:?} ended"),
            Event::Jumps(c, from, to) => write!(f, "{c:?} went on at frame {to} in place of {from}"),
            Event::Lost(c, number) => write!(f, "there was no room for the piece of {c:?} from frame {number} on"),
            Event::Turns(control, value) => write!(f, "{control:?} was {value}"),
            Event::Block(flags, left_out) => {
                let made = made(*flags);
                let how = match made {
                    Made { stale: true, .. } => "stood still in the middle",
                    Made { first: true, .. } => "was the first that could be heard",
                    Made { open: true, .. } => "could be heard",
                    _ => "couldn't be heard",
                };
                write!(f, "this block {how}")?;
                if flags & GONE != 0 {
                    write!(f, ", and the card had been out")?;
                }
                if *left_out > 0 {
                    write!(f, ", and {left_out} before it weren't made")?;
                }
                Ok(())
            }
        }
    }
}

/// The first number that didn't come out again.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub block: u64,
    /// When the card asked for this block, on the clock of the mixer.
    pub now: Nanos,
    pub frame: usize,
    /// From 1 to 4.
    pub output: usize,
    pub kept: f32,
    pub made: f32,
    /// What came before it.
    pub just: Vec<String>,
}

/// A place where the files don't fit together.
#[derive(Debug, Clone, PartialEq)]
pub struct Odd {
    pub block: u64,
    pub now: Nanos,
    pub why: String,
    pub just: Vec<String>,
}

/// What came out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub blocks: u64,
    /// Blocks in which the mixer could be heard.
    pub open: u64,
    pub frames: u64,
    /// Blocks in which some number is different.
    pub different: u64,
    pub first: Option<Difference>,
    /// Places where the files don't fit together.
    pub odd: u64,
    pub first_odd: Option<Odd>,
    /// The file `out` isn't there, so nothing could be compared with what the card got.
    pub without_out: bool,
    /// Blocks at the end that nobody can play again, because a program that crashes doesn't write everything.
    pub cut: u64,
    pub pieces: [u64; 2],
    /// So long after the last block pieces still came. Then the card had stopped asking.
    pub rest: Nanos,
    /// The clock of the mixer at the last block.
    pub until: Nanos,
}

impl Report {
    /// Every number came out again. `rate` and `block` are those of the mixer.
    pub fn is_right(&self, setup: Setup) -> bool {
        let cut = self.cut * setup.blocks.card as u64;
        self.blocks > 0 && self.different == 0 && self.odd == 0 && cut < u64::from(setup.rate)
    }
}

/// One player, as its file and the mixer have it.
struct Player {
    name: Channel,
    file: Entries,
    receiver: Receiver,
    rate: u32,
    connected: bool,
    /// Frames that went into the reserve, and the first one of the newest stream: what the mixer notices.
    written: u64,
    start: u64,
    expected: Option<u64>,
    /// The next piece finds no room.
    no_room: bool,
    sound: Vec<Frame>,
    last: Option<[u64; 4]>,
    pieces: u64,
}

/// How far the pieces of a player are given to the mixer.
#[derive(Clone, Copy)]
enum Until {
    /// Until the mixer has what it had noticed.
    Noticed { seen: u64, start: u64, now: Nanos },
    /// Everything that was there at this moment.
    Moment(Nanos),
}

#[derive(PartialEq)]
enum Fed {
    Done,
    /// The file ends before what the mixer had noticed.
    Short,
}

type Just = VecDeque<(Nanos, Event)>;

fn remember(just: &mut Just, now: Nanos, event: Event) {
    if just.len() == JUST {
        just.pop_front();
    }
    just.push_back((now, event));
}

impl Player {
    fn feed(&mut self, until: Until, just: &mut Just, ear: &mut impl Ear) -> Result<Fed, String> {
        loop {
            // Whether something is missing that the mixer had noticed.
            let begins = match until {
                Until::Noticed { start, .. } => start == self.written && self.start != self.written,
                Until::Moment(_) => false,
            };
            let needs = begins || matches!(until, Until::Noticed { seen, .. } if seen > self.written);
            let Some(head) = self.file.peek()? else {
                return Ok(if needs { Fed::Short } else { Fed::Done });
            };
            let [connection, number, count, now] = head;
            // The mixer can't have noticed the difference: a new stream begins where one had just begun.
            let hidden = self.start == self.written;
            let was_there = |hidden: bool| match until {
                Until::Noticed { now: block, .. } => needs || hidden && now <= block,
                Until::Moment(moment) => now <= moment,
            };
            if count == 0 {
                if !was_there(hidden || number == ENDS) {
                    return Ok(Fed::Done);
                }
                match number {
                    ENDS => {
                        self.receiver.end();
                        self.connected = false;
                        ear.ends(self.name, now);
                        remember(just, now, Event::Ends(self.name));
                    }
                    LOST => self.no_room = true,
                    BEGINS.. => {
                        self.rate = (number - BEGINS) as u32;
                        self.begin();
                        ear.connects(self.name, self.rate, now);
                        remember(just, now, Event::Begins(self.name, self.rate));
                    }
                    _ => return Err(format!("the file of {:?} has an entry {number} without a sound", self.name)),
                }
                self.file.next(count)?;
                continue;
            }
            let lost = self.no_room || !self.connected;
            let jump = self.expected.filter(|expected| *expected != number);
            let fits = match until {
                Until::Noticed { seen, .. } if !lost => self.written + count <= seen,
                _ => was_there(hidden),
            };
            if !fits {
                if begins && !lost && jump.is_some() {
                    // The mixer looked between the two halves of this piece.
                    self.begin();
                    continue;
                }
                return Ok(Fed::Done);
            }
            self.sound.clear();
            let frame = |bytes: &[u8; 8]| {
                let [a, b, c, d, e, f, g, h] = *bytes;
                [f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h])]
            };
            self.sound.extend(self.file.body(count).as_chunks::<8>().0.iter().map(frame));
            self.pieces += 1;
            ear.sent(self.name, connection, number, &self.sound, now);
            if let Some(expected) = jump {
                remember(just, now, Event::Jumps(self.name, expected, number));
            }
            if lost {
                remember(just, now, Event::Lost(self.name, number));
                if self.connected {
                    // Here there would be room, because the replay reads and writes one after the other.
                    self.begin();
                    ear.connects(self.name, self.rate, now);
                } else {
                    self.receiver.piece(number, &self.sound, now);
                    self.start = self.written;
                    ear.piece(self.name, number, &self.sound, now);
                }
                self.no_room = false;
            } else {
                let before = self.receiver.lost();
                if self.receiver.piece(number, &self.sound, now) {
                    self.start = self.written;
                }
                if self.receiver.lost() == before {
                    self.written += count;
                } else {
                    // The mixer had room. This will be told as something that doesn't fit.
                    self.start = self.written;
                }
                ear.piece(self.name, number, &self.sound, now);
            }
            self.expected = Some(number.wrapping_add(count));
            self.last = Some(head);
            self.file.next(count)?;
        }
    }

    /// A new stream begins at the end of what is there.
    fn begin(&mut self) {
        self.connected = self.receiver.begin(self.rate).is_ok();
        self.expected = None;
        if self.connected {
            self.start = self.written;
        }
    }

    fn just(&self, reserve: f64) -> Option<String> {
        let [connection, number, count, now] = self.last?;
        let place = (number + count).saturating_sub(reserve as u64);
        Some(format!(
            "{:9.3} s: the last piece of {:?}, from its frame {number} on, connection {connection}. {:?} was at about frame {place}",
            now as f64 / 1e9,
            self.name,
            self.name
        ))
    }
}

/// What [`Life::step`] has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Block,
    /// The next block isn't written yet.
    NotYet,
    /// There is no more.
    End,
}

pub struct Life {
    setup: Setup,
    players: [Player; 2],
    /// The recordings that `three/set.py --tapes` keeps don't have it, because it is the largest file.
    out: Option<Entries>,
    desk: Entries,
    turns: Entries,
    /// Made at the first block, because it has to know when the program started.
    mixer: Desk,
    shared: Arc<Shared>,
    watch: Watch,
    sound: Vec<f32>,
    just: Just,
    last: Option<u64>,
    gone: bool,
    pub report: Report,
}

impl Life {
    /// `None` when the files aren't there yet. With `give`, what was read is given back to the disk.
    pub fn open(folder: &Path, setup: Setup, follow: Follow) -> Result<Option<Life>, String> {
        let give = follow == Follow::AndGive;
        let file = |name: &str, width| Entries::open(&folder.join(name), width, give);
        let (a, b) = (file("a", 8)?, file("b", 8)?);
        let (out, desk, turns) = (file("out", 4 * OUTS)?, file("desk", 8)?, file("turns", 0)?);
        let (Some(a), Some(b), Some(desk), Some(turns)) = (a, b, desk, turns) else {
            return Ok(None);
        };
        // While the program still starts, the file may only not be there yet.
        if out.is_none() && follow != Follow::No {
            return Ok(None);
        }
        let report = Report { without_out: out.is_none(), ..Report::default() };
        let mut sources = Vec::new();
        let players = [(Channel::A, a), (Channel::B, b)].map(|(name, file)| {
            let (feed, inlet) = input(setup.rate, setup.blocks);
            sources.push(Source::Own(Box::new(inlet)));
            Player {
                name,
                file,
                receiver: Receiver::new(feed),
                rate: 0,
                connected: false,
                written: 0,
                start: 0,
                expected: None,
                no_room: false,
                sound: Vec::new(),
                last: None,
                pieces: 0,
            }
        });
        let sources: [Source; 2] = sources.try_into().map_err(|_| "a mixer has two players")?;
        let mixer = LiveMixer::new(setup.rate, sources);
        let shared = mixer.shared();
        Ok(Some(Life {
            setup,
            players,
            out,
            desk,
            turns,
            mixer: Desk::new(mixer, 0),
            shared,
            watch: Watch::default(),
            sound: Vec::new(),
            just: Just::new(),
            last: None,
            gone: false,
            report,
        }))
    }

    /// Plays the next block again. `over` says that the program has ended, so the files don't grow any more. After
    /// [`Step::NotYet`] it can be called again, and goes on where it was.
    pub fn step(&mut self, over: bool, ear: &mut impl Ear) -> Result<Step, String> {
        let Some([number, now, count, flags]) = self.desk.peek()? else {
            return self.stops(if over { Step::End } else { Step::NotYet });
        };
        if count != NOTICED as u64 {
            return Err(format!("the file 'desk' has an entry of {count} numbers at block {number}"));
        }
        if !over && self.desk.ahead()? < BEHIND * 96 {
            return Ok(Step::NotYet);
        }
        // A crash cuts the files at different places.
        let short = if over { Step::End } else { Step::NotYet };
        let mut noticed = [0; NOTICED];
        for (to, bytes) in noticed.iter_mut().zip(self.desk.body(count).as_chunks::<8>().0) {
            *to = u64::from_le_bytes(*bytes);
        }
        let was = made(flags);

        while let Some([block, place, nothing, bits]) = self.turns.peek()? {
            if block > number {
                break;
            }
            let control = Control::ALL.get(place as usize).ok_or(format!("block {block} turns control {place}"))?;
            let value = f32::from_bits(bits as u32);
            if block < number {
                self.odd(number, now, format!("{control:?} was turned for block {block}, which isn't in 'desk'"));
            }
            self.shared.turn(*control, value);
            if !was.first {
                // Otherwise all of them come at once, and nothing else could be seen.
                remember(&mut self.just, now, Event::Turns(*control, value));
            }
            self.turns.next(nothing)?;
        }
        for (i, player) in self.players.iter_mut().enumerate() {
            let until = if was.open {
                Until::Noticed { seen: noticed[2 * i], start: noticed[2 * i + 1], now }
            } else {
                Until::Moment(now.saturating_sub(OLD))
            };
            if player.feed(until, &mut self.just, ear)? == Fed::Short {
                return self.stops(short);
            }
        }
        let (out_number, frames, open) = match &mut self.out {
            Some(out) => match out.peek()? {
                Some([number, _, frames, open]) => (number, frames, open),
                None => return self.stops(short),
            },
            None => (number, self.setup.blocks.card as u64, u64::from(was.open)),
        };

        // From here on nothing is missing, so the block is made.
        if was.open {
            for i in 0..2 {
                let (has, had) =
                    ([self.players[i].written, self.players[i].start], [noticed[2 * i], noticed[2 * i + 1]]);
                if has != had {
                    let why = format!(
                        "the mixer had noticed {} frames of {:?} and a stream from {} on, and its file has {} and {}",
                        had[0], self.players[i].name, had[1], has[0], has[1]
                    );
                    self.odd(number, now, why);
                }
            }
        }
        let left_out = self.last.map_or(0, |last| number.saturating_sub(last + 1));
        if !was.open || was.first || was.stale || flags & GONE != 0 || left_out > 0 {
            remember(&mut self.just, now, Event::Block(flags, left_out));
        }
        if flags & GONE != 0 {
            self.shared.card_gone();
            if !self.gone {
                ear.card_gone(now);
            }
        }
        self.gone = flags & GONE != 0 && !was.open;
        self.sound.resize(frames as usize * OUTS, 0.0);
        ear.asks(now);
        let known = if was.first { Nanos::MAX } else { 0 };
        let after = if was.stale { now + STOOD_STILL + 1 } else { now };
        let is = self.mixer.block(&mut self.sound, now, known, || after);
        if is != was || out_number != number || (open == 1) != was.open {
            self.odd(number, now, format!("the block was {was:?} (number {out_number} in 'out'), and is {is:?}"));
        }
        ear.block(number, now, is, &self.mixer.mixer, &self.sound);

        let report = &mut self.report;
        report.blocks += 1;
        report.open += u64::from(was.open);
        report.frames += frames;
        report.until = now;
        report.pieces = self.players.each_ref().map(|player| player.pieces);
        let kept = self.out.as_ref().map_or(&[][..], |out| out.body(frames)).as_chunks::<4>().0;
        if let Some(place) = kept.iter().zip(&self.sound).position(|(kept, made)| *kept != made.to_le_bytes()) {
            report.different += 1;
            if report.first.is_none() {
                let (kept, made) = (f32::from_le_bytes(kept[place]), self.sound[place]);
                let (frame, output) = (place / OUTS, place % OUTS + 1);
                let just = self.just(now);
                self.report.first = Some(Difference { block: number, now, frame, output, kept, made, just });
                for file in self.out.iter_mut().chain([&mut self.desk, &mut self.turns]) {
                    file.hold();
                }
                self.players.iter_mut().for_each(|player| player.file.hold());
            }
        }
        self.last = Some(number);
        if let Some(out) = &mut self.out {
            out.next(frames)?;
        }
        self.desk.next(count)?;
        Ok(Step::Block)
    }

    /// One of the files has no more. At the end, the blocks that are left are counted.
    fn stops(&mut self, how: Step) -> Result<Step, String> {
        if how == Step::End {
            self.report.cut = self.desk.ahead()? / 96;
            // A block that only 'out' has can't be played again either.
            let mut only = 0;
            if let Some(out) = &mut self.out {
                while let Some([_, _, frames, _]) = out.peek()? {
                    out.next(frames)?;
                    only += 1;
                }
            }
            self.report.cut = self.report.cut.max(only);
            let mut last = self.report.until;
            for player in &mut self.players {
                while let Some([_, _, count, now]) = player.file.peek()? {
                    last = last.max(now);
                    player.file.next(count)?;
                }
            }
            self.report.rest = last - self.report.until;
        }
        Ok(how)
    }

    fn odd(&mut self, block: u64, now: Nanos, why: String) {
        self.report.odd += 1;
        if self.report.first_odd.is_none() {
            self.report.first_odd = Some(Odd { block, now, why, just: self.just(now) });
        }
    }

    /// What came before this moment, the newest at last.
    fn just(&mut self, now: Nanos) -> Vec<String> {
        let view = self.shared.look(&mut self.watch, now);
        let events = self.just.iter().map(|(now, event)| format!("{:9.3} s: {event}", *now as f64 / 1e9));
        let pieces = self.players.iter().zip(view.players);
        events.chain(pieces.filter_map(|(player, seen)| player.just(seen.reserve.into()))).collect()
    }

    pub fn setup(&self) -> Setup {
        self.setup
    }
}
