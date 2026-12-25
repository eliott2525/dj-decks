//! A whole set in calculated time: two players, their cables, and the real parts of the mixer program, while everything of
//! [`crate::plan::What`] goes wrong. The judge sees all of it.
//!
//! What runs here is the real code wherever it doesn't ask the system: `Receiver`, `Desk`, `LiveMixer` and the mixer itself.
//! What asks the system is written again in calculated time, line for line: the cable of `engine/play/src/plug.rs`, and
//! `input.rs`, `card.rs` and `hands.rs` of `mixer/program`. Each of their threads wakes up a little late, and between two
//! lines of one thread the others may do anything. The dice decide, so the same number always gives the same set.
//!
//! The mixer looks at both players at one moment here, and a real one some microseconds apart. And one thread stops here only
//! at the places where that matters: between its clock and what it does with that.

mod cable;
pub mod chaos;
mod deck;
mod hands;
pub mod table;
mod time;
pub mod word;

pub use deck::{Hum, Sound};
pub use time::nanos;

use crate::faults::Fault;
use crate::judge::{Judge, Verdict, Wrong};
use crate::plan::{Life, Plan, What, Who};
use crate::{BLOCK, PIECE, RATE};
use cable::{Cable, Pipes, Reader, Turned};
use deck::{Comes, Piece};
use hands::{Hands, Person};
use mixer_core::Channel;
use mixer_live::{Blocks, LiveMixer, Nanos, Shared, Source, State, Watch, input};
use mixer_program::OUTS;
use mixer_program::desk::Desk;
use mixer_program::receive::Receiver;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::mpsc;
use time::{MS, Threads, Ticks, US, some};

/// How the mixer program is started: the pieces of the players, the blocks of its card, and 10 ms for a late piece.
pub const BLOCKS: Blocks = Blocks { piece: PIECE, card: BLOCK, late: 480 };

/// What happens next. The number says for which program, because one that has crashed does nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Next {
    /// The next thing from the deck of this channel.
    Deck(usize),
    Cable(usize, u64),
    /// The thread that receives a player looks at its socket.
    Reader(usize, u64),
    /// It gives the mixer what it has read.
    Gives(usize, u64),
    /// The card has a free block.
    Card(u64),
    /// Its thread has looked at the clock, and makes the block now.
    Block(u64),
    /// The thread of the hands reads, or looks whether the card has a question.
    Reads(u64),
    Asks(u64),
    /// The mixer writes into its log what is wrong.
    Says(u64),
    /// Whoever has the knobs answers this question.
    Answers(u64, u64),
    /// The knobs look for the mixer.
    Knobs(u64),
    /// A hand moves.
    Turn(usize),
    /// A failure begins or ends.
    Begins(usize),
    Ends(usize),
    Memory,
}

/// Everything that a mixer program has.
struct Mixer {
    /// The moment at which its clock was 0.
    zero: Nanos,
    /// Its sockets can be found.
    listens: bool,
    desk: Desk,
    shared: Arc<Shared>,
    receivers: [Receiver; 2],
    readers: [Reader; 2],
    hands: Hands,
    threads: Threads,
    watch: Watch,
    ticks: Ticks,
    /// The block of the card that comes next.
    number: u64,
    /// When the thread of the card looked at the clock.
    begun: Nanos,
    /// The driver said already that the card is gone.
    told: bool,
}

/// What happened, in numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub events: u64,
    pub blocks: u64,
    /// Blocks of the card that came too late.
    pub left_out: u64,
    pub pieces: u64,
    pub connections: u64,
    /// Pieces that never reached the mixer: no room in the socket, nobody there, or the thread was too late.
    pub full: u64,
    pub away: u64,
    pub no_room: u64,
    pub mixers: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Night {
    pub verdict: Verdict,
    pub counts: Counts,
}

struct Evening<'a> {
    plan: &'a Plan,
    seed: u64,
    fault: Option<Fault>,
    now: Nanos,
    next: BinaryHeap<Reverse<(Nanos, u64, Next)>>,
    /// Decides which one of two things at the same moment is first.
    order: crate::dice::Dice,
    decks: [mpsc::Receiver<(Nanos, Comes)>; 2],
    coming: [Option<Comes>; 2],
    /// How much later a deck is that waits for the mixer. Only a planted fault does that.
    waited: [Nanos; 2],
    cables: [Option<Cable>; 2],
    /// How many lives of players and of mixers there were.
    lives: u64,
    pipes: Pipes,
    mixer: Option<Mixer>,
    mixer_life: u64,
    person: Person,
    /// How many failures that last now take this away.
    cable_out: [u32; 2],
    card_out: u32,
    card_stalls: u32,
    hands_out: u32,
    mixer_dead: u32,
    judge: Judge,
    counts: Counts,
    out: Vec<f32>,
    /// What a planted fault keeps.
    wrong: Option<Wrong>,
    wrong_moments: [Option<Wrong>; 2],
    held: [Option<Piece>; 2],
    first: [Option<Piece>; 2],
    glued: [u64; 2],
    kept: Vec<Vec<u8>>,
}

/// Plays the whole plan. `sounds` makes the deck of each life, for player A and for player B. `quick` is for one set on four
/// processors.
pub fn play<S: Sound>(
    plan: &Plan,
    seed: u64,
    fault: Option<Fault>,
    quick: bool,
    sounds: [impl Fn(&Life) -> S + Send + 'static; 2],
) -> Night {
    let [a, b] = sounds;
    let decks = [deck::play(plan, Channel::A, seed, a), deck::play(plan, Channel::B, seed, b)];
    let wrong = fault.and_then(Fault::inside).map(Wrong::new);
    let mut judge = Judge::with(RATE, BLOCKS, wrong.clone(), quick);
    for failure in &plan.failures {
        judge.failure(failure);
    }
    // Two songs are on the decks, and two more may be on their way.
    let longest = plan.songs.iter().map(|song| song.seconds).fold(0.0, f64::max);
    judge.memory_may_move(10_000_000 + 4 * (longest * f64::from(RATE)) as u64 * 8);
    judge.plays_until(nanos(plan.seconds));
    for (channel, from, to) in deck::plays(plan) {
        judge.plays(channel, nanos(from), nanos(to));
    }
    let mut evening = Evening {
        plan,
        seed,
        fault,
        now: 0,
        next: BinaryHeap::new(),
        order: crate::dice::Dice::of(seed, "order"),
        decks,
        coming: [None, None],
        waited: [0; 2],
        cables: [None, None],
        lives: 0,
        pipes: Pipes::new(seed),
        mixer: None,
        mixer_life: 0,
        person: Person::new(seed),
        cable_out: [0; 2],
        card_out: 0,
        card_stalls: 0,
        hands_out: 0,
        mixer_dead: 0,
        judge,
        counts: Counts::default(),
        out: vec![0.0; BLOCK * OUTS],
        wrong,
        wrong_moments: [None, None],
        held: [None, None],
        first: [None, None],
        glued: [0; 2],
        kept: Vec::new(),
    };
    evening.run();
    let Evening { judge, counts, .. } = evening;
    Night { verdict: judge.finish(), counts }
}

impl Evening<'_> {
    fn at(&mut self, when: Nanos, next: Next) {
        let order = self.order.number();
        self.next.push(Reverse((when.max(self.now), order, next)));
    }

    fn run(&mut self) {
        for c in 0..2 {
            self.fetch(c);
        }
        for (i, failure) in self.plan.failures.iter().enumerate() {
            self.at(nanos(failure.at), Next::Begins(i));
            self.at(nanos(failure.at + failure.lasts), Next::Ends(i));
        }
        if let Some(first) = self.plan.turns.first() {
            self.at(nanos(first.at), Next::Turn(0));
        }
        self.at(0, Next::Memory);
        self.start_mixer();
        let end = nanos(self.plan.seconds);
        while let Some(Reverse((now, _, next))) = self.next.pop() {
            if now >= end {
                break;
            }
            self.now = now;
            self.counts.events += 1;
            self.step(next);
        }
        self.judge.mixer_ends(end);
    }

    fn step(&mut self, next: Next) {
        match next {
            Next::Deck(c) => self.deck(c),
            Next::Cable(c, life) => self.cable(c, life),
            Next::Reader(c, life) if life == self.mixer_life => self.reads(c),
            Next::Gives(c, life) if life == self.mixer_life => self.gives(c),
            Next::Card(life) if life == self.mixer_life => self.card(),
            Next::Block(life) if life == self.mixer_life => self.block(),
            Next::Reads(life) if life == self.mixer_life => self.hands_read(),
            Next::Asks(life) if life == self.mixer_life => self.hands_ask(),
            Next::Says(life) if life == self.mixer_life => self.says(),
            Next::Answers(life, number) if life == self.mixer_life => self.person_answers(number),
            Next::Knobs(life) if life == self.mixer_life => self.knobs(),
            Next::Turn(i) => self.turn(i),
            Next::Begins(i) => self.begins(self.plan.failures[i].what),
            Next::Ends(i) => self.ends(self.plan.failures[i].what),
            Next::Memory => {
                if let Some(bytes) = resident() {
                    self.judge.memory(self.now, bytes);
                }
                self.at(self.now + 5_000 * MS, Next::Memory);
            }
            // Of a program that is gone.
            _ => (),
        }
    }

    // The players.

    fn fetch(&mut self, c: usize) {
        if let Ok((when, comes)) = self.decks[c].recv() {
            self.coming[c] = Some(comes);
            self.at(when + self.waited[c], Next::Deck(c));
        }
    }

    fn deck(&mut self, c: usize) {
        match self.coming[c].take() {
            Some(Comes::Starts) => {
                self.lives += 1;
                self.judge.player_starts(Channel::ALL[c], self.now);
                let threads = Threads::new(self.plan, Who::Player(Channel::ALL[c]), self.seed ^ self.lives);
                self.cables[c] = Some(Cable::new(self.lives, threads));
                self.waited[c] = 0;
                self.held[c] = None;
                self.at(self.now, Next::Cable(c, self.lives));
                if let Some(cable) = &mut self.cables[c] {
                    cable.wake = Some(self.now);
                }
            }
            Some(Comes::Ends) => {
                // Linux closes its socket. What the mixer hasn't read yet can still be read.
                let cable = self.cables[c].take();
                if let Some(pipe) = cable.and_then(|cable| cable.socket) {
                    self.pipes.close(pipe);
                    self.wake_reader(c);
                }
            }
            Some(Comes::Piece(mut piece)) => {
                if self.fault == Some(Fault::Mute) && c == 1 {
                    piece = Piece::new(piece.number, vec![[0.0; 2]; PIECE].into_boxed_slice());
                }
                if self.fault == Some(Fault::WaitsForMixer) && self.cables[c].as_ref().is_some_and(Cable::is_stuck) {
                    // It would only go on when there is room again.
                    let more = 5 * MS;
                    self.waited[c] += more;
                    self.coming[c] = Some(Comes::Piece(piece));
                    self.at(self.now + more, Next::Deck(c));
                    return;
                }
                self.give(c, piece);
            }
            None => (),
        }
        self.fetch(c);
    }

    fn give(&mut self, c: usize, piece: Piece) {
        self.counts.pieces += 1;
        let k = piece.number / PIECE as u64;
        match self.fault {
            Some(Fault::LostPiece) if k % 10_000 == 5_000 => return,
            Some(Fault::Swapped) if k == 5_000 => {
                self.held[c] = Some(piece);
                return;
            }
            _ => (),
        }
        let Some(cable) = &mut self.cables[c] else { return };
        if !cable.give(piece) {
            self.counts.no_room += 1;
        }
        if let Some(held) = self.held[c].take() {
            cable.give(held);
        }
        if let Some((when, life)) = cable.looks_soon(self.now) {
            self.at(when, Next::Cable(c, life));
        }
    }

    fn cable(&mut self, c: usize, life: u64) {
        let never = self.fault == Some(Fault::NeverConnects) && c == 1;
        let open = !never && self.cable_out[c] == 0 && self.mixer.as_ref().is_some_and(|mixer| mixer.listens);
        let Some(cable) = self.cables[c].as_mut().filter(|cable| cable.life == life && cable.wake == Some(self.now))
        else {
            return;
        };
        let Turned { connected, wrote, full, away, again } = cable.turn(self.now, open, &mut self.pipes);
        self.counts.full += full;
        self.counts.away += away;
        if let Some(when) = again {
            self.at(when, Next::Cable(c, life));
        }
        if let Some(pipe) = connected {
            self.counts.connections += 1;
            if let Some(mixer) = &mut self.mixer {
                mixer.readers[c].waiting.push_back(pipe);
            }
        }
        if wrote || connected.is_some() {
            self.wake_reader(c);
        }
    }

    // The mixer.

    fn start_mixer(&mut self) {
        if self.mixer.is_some() || self.mixer_dead > 0 {
            return;
        }
        self.mixer_life += 1;
        self.counts.mixers += 1;
        let life = self.mixer_life;
        let mut threads = Threads::new(self.plan, Who::Mixer, self.seed ^ life << 32);
        // Linux needs some milliseconds until the first line of it runs.
        let starts = self.now + some(threads.dice(), 0.5, 5.0, MS);
        let zero = threads.wakes(starts);
        let [(a, one), (b, two)] = [input(RATE, BLOCKS), input(RATE, BLOCKS)];
        let mixer = LiveMixer::new(RATE, [one, two].map(|inlet| Source::Own(Box::new(inlet))));
        let opens = threads.works(zero, 3 * MS);
        let shared = mixer.shared();
        self.judge.mixer_starts(zero);
        self.wrong_moments = [0, 1].map(|_| self.fault.and_then(Fault::inside).map(Wrong::new));
        if let Some(wrong) = &mut self.wrong {
            *wrong = self.fault.and_then(Fault::inside).map(Wrong::new).unwrap_or_else(|| wrong.clone());
        }
        self.mixer = Some(Mixer {
            zero,
            listens: false,
            desk: Desk::new(mixer, opens - zero),
            shared,
            receivers: [a, b].map(Receiver::new),
            readers: Default::default(),
            hands: Hands::default(),
            ticks: Ticks::new(&self.plan.drifts[2], opens, BLOCK, RATE),
            threads,
            watch: Watch::default(),
            number: 0,
            begun: 0,
            told: false,
        });
        self.at(opens, Next::Card(life));
        self.at(opens + 50 * MS, Next::Says(life));
        // Whoever has the knobs looks for it as often as the players do.
        let knobs = opens + some(self.person.dice(), 1.0, 50.0, MS);
        self.at(knobs, Next::Knobs(life));
    }

    fn end_mixer(&mut self) {
        if self.mixer.take().is_some() {
            self.pipes.close_all();
            self.person.connected = false;
            self.judge.mixer_ends(self.now);
        }
    }

    fn wake_reader(&mut self, c: usize) {
        let Some(mixer) = &mut self.mixer else { return };
        if !mixer.readers[c].awake {
            mixer.readers[c].awake = true;
            let when = mixer.threads.wakes(self.now);
            self.at(when, Next::Reader(c, self.mixer_life));
        }
    }

    fn reads(&mut self, c: usize) {
        let (life, name) = (self.mixer_life, Channel::ALL[c]);
        let Some(mixer) = &mut self.mixer else { return };
        // From here on it can be found.
        let reader = &mut mixer.readers[c];
        match reader.read(&mut self.pipes) {
            cable::Read::Nothing => reader.awake = false,
            cable::Read::Hello => {
                let _ = mixer.receivers[c].begin(RATE);
                self.judge.connects(name, RATE, self.now);
                let when = mixer.threads.works(self.now, 5 * US);
                self.at(when, Next::Reader(c, life));
            }
            cable::Read::Piece(mut piece) => {
                if self.fault == Some(Fault::CableChanges) && piece.number / PIECE as u64 == 5_000 {
                    piece.sound[100][1] += 1e-3;
                }
                reader.has = Some((piece, self.now));
                // Between the clock and the reserve.
                let long = some(mixer.threads.dice(), 1.0, 12.0, US);
                let when = mixer.threads.works(self.now, long);
                self.at(when, Next::Gives(c, life));
            }
            cable::Read::End => {
                mixer.receivers[c].end();
                self.judge.ends(name, self.now);
                let when = mixer.threads.works(self.now, 20 * US);
                self.at(when, Next::Reader(c, life));
            }
        }
    }

    fn gives(&mut self, c: usize) {
        let (life, name) = (self.mixer_life, Channel::ALL[c]);
        let Some(mixer) = &mut self.mixer else { return };
        let Some((piece, moment)) = mixer.readers[c].has.take() else { return };
        let mine = moment - mixer.zero;
        let mut told = mine;
        if let Some(wrong) = &mut self.wrong_moments[c] {
            told = wrong.moment(told, piece.sound.len());
        }
        let k = piece.number / PIECE as u64;
        let mixer_gets = |number, sound: &[_], receiver: &mut Receiver| receiver.piece(number, sound, told);
        match self.fault {
            // The mixer changes two pieces over and doesn't notice.
            Some(Fault::SwappedInside) if k == 5_000 => self.first[c] = Some(piece.clone()),
            Some(Fault::SwappedInside) if k == 5_001 => {
                let old = self.first[c].take().unwrap_or_else(|| piece.clone());
                mixer_gets(old.number, &piece.sound, &mut mixer.receivers[c]);
                mixer_gets(piece.number, &old.sound, &mut mixer.receivers[c]);
            }
            Some(Fault::OldSound) => {
                // It gives the pieces its own numbers, so none is ever missing.
                mixer_gets(self.glued[c], &piece.sound, &mut mixer.receivers[c]);
                self.glued[c] += PIECE as u64;
            }
            _ => {
                mixer_gets(piece.number, &piece.sound, &mut mixer.receivers[c]);
            }
        }
        self.judge.made(name, piece.number, piece.is_as_made(), moment);
        self.judge.piece(name, piece.number, &piece.sound, moment);
        let when = mixer.threads.works(self.now, 3 * US);
        self.at(when, Next::Reader(c, life));
    }

    /// The thread of the card wakes up, as in `mixer/program/src/card.rs`.
    fn card(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        mixer.listens = true;
        while self.now >= mixer.ticks.end() {
            mixer.number += 1;
            mixer.ticks.next();
            self.counts.left_out += 1;
        }
        if self.card_out + self.card_stalls > 0 {
            if self.card_out > 0 && !mixer.told {
                mixer.shared.card_gone();
                self.judge.card_gone(self.now);
            }
            mixer.told = self.card_out > 0;
            mixer.number += 1;
            mixer.ticks.next();
            let when = mixer.threads.wakes(mixer.ticks.now());
            if self.fault != Some(Fault::StopsAfterCard) {
                self.at(when, Next::Card(life));
            }
            return;
        }
        mixer.told = false;
        mixer.begun = self.now;
        let long = some(mixer.threads.dice(), 1.0, 10.0, US);
        let when = mixer.threads.works(self.now, long);
        self.at(when, Next::Block(life));
    }

    fn block(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        let long = some(mixer.threads.dice(), 30.0, 300.0, US);
        let after = mixer.threads.works(self.now, long);
        let mine = mixer.begun - mixer.zero;
        let known = if self.fault == Some(Fault::OpensWithoutAsking) { Nanos::MAX } else { mixer.hands.known };
        let made = mixer.desk.block(&mut self.out, mine, known, || after - mixer.zero);
        if made.open {
            let sound = mixer.desk.mixer.channels().map(|sound| &sound[..BLOCK]);
            if let Some(wrong) = self.wrong.as_mut().filter(|_| !made.stale) {
                wrong.spoil(sound, &mut self.out);
            }
        }
        self.counts.blocks += 1;
        // Faults behind the mixer: once, some time after the beginning.
        match (self.fault, self.counts.blocks) {
            (Some(Fault::OneBit), 20_000) => self.out[77] = f32::from_bits(self.out[77].to_bits() ^ 1),
            (Some(Fault::Gap), 20_000) => self.out.fill(0.0),
            (Some(Fault::Gap), 20_001) => self.out[..16 * OUTS].fill(0.0),
            (Some(Fault::MemoryGrows), _) => self.kept.push(vec![1; 1000]),
            _ => (),
        }
        self.judge.block(mixer.number, mixer.begun, made, &mixer.desk.mixer, &self.out);
        mixer.number += 1;
        mixer.ticks.next();
        let asks = mixer.desk.asks();
        let when = mixer.threads.wakes(mixer.ticks.now().max(after));
        if !(self.fault == Some(Fault::Stops) && self.counts.blocks == 12_000) {
            self.at(when, Next::Card(life));
        }
        if let Some(woke) = asks {
            let mixer = self.mixer.as_mut().expect("it has just made a block");
            mixer.hands.asked_by_card = woke;
            self.look_for_questions();
        }
    }

    fn says(&mut self) {
        let life = self.mixer_life;
        let Some(mixer) = &mut self.mixer else { return };
        let mut view = mixer.shared.look(&mut mixer.watch, self.now - mixer.zero);
        if self.fault == Some(Fault::SaysNothing) {
            view.players.iter_mut().for_each(|player| player.state = State::Playing);
        }
        self.judge.says(self.now, &view);
        let when = mixer.threads.wakes(self.now + 50 * MS);
        self.at(when, Next::Says(life));
    }

    // What goes wrong. The players that crash or freeze are in the lives and in the moments of the decks.

    fn begins(&mut self, what: What) {
        match what {
            What::Cable(c) => {
                let c = usize::from(c == Channel::B);
                self.cable_out[c] += 1;
                if let Some(pipe) = self.cables[c].as_ref().and_then(|cable| cable.socket) {
                    self.pipes.pull(pipe);
                    self.wake_reader(c);
                }
            }
            What::Card => self.card_out += 1,
            What::CardStalls => self.card_stalls += 1,
            What::Hands => {
                self.hands_out += 1;
                self.person.connected = false;
            }
            What::Crash(Who::Mixer) => {
                self.mixer_dead += 1;
                self.end_mixer();
            }
            What::Crash(_) | What::Freeze(_) | What::Stick(_) | What::Disk | What::Busy => (),
        }
    }

    fn ends(&mut self, what: What) {
        match what {
            What::Cable(c) => self.cable_out[usize::from(c == Channel::B)] -= 1,
            What::Card => self.card_out -= 1,
            What::CardStalls => self.card_stalls -= 1,
            What::Hands => {
                self.hands_out -= 1;
                if self.mixer.is_some() {
                    let when = self.now + some(self.person.dice(), 0.0, 50.0, MS);
                    self.at(when, Next::Knobs(self.mixer_life));
                }
            }
            What::Crash(Who::Mixer) => {
                self.mixer_dead -= 1;
                self.start_mixer();
            }
            What::Crash(_) | What::Freeze(_) | What::Stick(_) | What::Disk | What::Busy => (),
        }
    }
}

/// How much memory this program has now, where Linux says it.
fn resident() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/statm").ok()?;
    Some(text.split_whitespace().nth(1)?.parse::<u64>().ok()? * 4096)
}
