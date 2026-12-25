//! Compares what the players have sent with what the calculated decks play, bit by bit.
//!
//! A real player isn't started at the same billionth of a second each time, but what it plays depends on only two things that
//! the script doesn't say, and both can be seen in what it sent:
//!
//! - **How late its thread woke up for the first block.** The player adds that to the time that each press needs, so every
//!   press of its life counts the same few frames earlier. The first sound shows how many. When that was more than 1 ms, the
//!   player measures it again as soon as it woke up in time for a whole second (rule 2 of `engine/SPEC.md`), and from then
//!   on every press counts by the new number. The first press after that shows it.
//! - **Which blocks it left out**, because it was frozen or got no processor. The sound goes on where it was, and everything
//!   later is late by whole blocks. The moments at which the pieces came show it: from then on, all of them come later.
//!
//! With these two, the calculated deck has to make every number that the player has sent. Only with a hand on the wheel, a
//! third thing can happen. It says every millisecond where it is, and a block is made 1 ms after the last of these moments
//! that count in it. When the thread that reads the hand sleeps for longer than that, what the hand did since then counts
//! with the next block. Nothing shows that, so it is found by trying too.
//!
//! And a song that is loaded comes when it was read from the stick. If another one plays then, it plays on until that moment.
//! That is found by trying too, up to 2 s, and told.
//!
//! What moves a press after a hole? **When blocks were left out, the player holds every press back until four blocks in a row
//! agree about the new time, so a press right before or after a hole counts up to 15 ms after the end of the hole, and from
//! the fifth block on every press counts at its moment again.** The calculated deck does the same, so this explains itself.
//! What the moments of the pieces can't show exactly is found by trying: where a hole was when all pieces came late for
//! seconds, and which reports of a hand came before the thread woke up. What the deck then makes again in every bit is what
//! happened, and it is told. Otherwise the difference stays one.
//!
//! What nobody can find out: where blocks were left out while the cable was out, when a button was pressed then too. And with
//! 28 holes in 40 seconds, one life in 40 stays unexplained. So after three holes in five seconds a difference is only told,
//! and isn't called a fault.

use crate::deck::{Deck, Shelf, Sound, moment};
use crate::plan::{Do, Life, Plan, Song, Step, What, Who};
use crate::same::Hash;
use crate::{PIECE, RATE};
use mixer_core::{Channel, Frame, SILENCE};
use mixer_live::Nanos;
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;

/// In this time after a piece, some piece comes without a delay, even when the computer is busy or the mixer was frozen.
const WAIT: f64 = 3.0;
/// So many frames pass between a press and its first sound: the block that is made then, and 1 ms.
const DELAY: u64 = PIECE as u64 + RATE as u64 / 1000;
/// So many frames after a hole a press may count at another moment.
const HOLD: u64 = 8 * PIECE as u64;
/// How long a block lasts, in seconds.
const BLOCK: f64 = PIECE as f64 / RATE as f64;
/// Pieces that come right after they were made are late by the same, in this part of a block.
const SAME: f64 = 0.15;
/// After so many pieces it is looked at again how late they are.
const LOOK: usize = 64;
/// A press that counted at another moment is looked for in this many frames around the first difference.
const NEAR: u64 = RATE as u64 / 20;
/// To believe that a press was moved, so many pieces around it have to be the same.
const BEFORE: u64 = 8;
const AFTER: usize = 40;
/// To find out what a slow computer did, the life is played again from its beginning for each guess. After so many seconds of
/// sound in one life that was enough, and nothing more is said about it. That takes some minutes.
const ENOUGH: f64 = 8.0 * 3600.0;
/// When a computer left something out so often in the last five seconds, a difference says more about it than about the player.
const RESTLESS: usize = 3;
/// How exactly it is known when a processor stood still, and when a block was made, in seconds.
const AROUND: f64 = 0.003;
/// While other programs take all processors, a thread of the player can wait for so long that somebody else is served.
const TURNS: f64 = 0.02;
/// After a hole, a press can count so late: the player waits for four blocks, and then the next one gets it.
const HELD: f64 = 6.0 * BLOCK;
/// So many frames after its moment a song may come from the stick. That is 2 s, for a disk that others keep busy.
const LOADS: i64 = 2 * RATE as i64;
/// `three/set.py` gives a player that will crash a script that goes on for so many more seconds, so that it doesn't come to its
/// own end just before. A hand lets go 20 ms before the end of a script, so this one stays on the wheel.
const GOES_ON: f64 = 60.0;
/// So many frames, 2 ms, a thread can wake up late without anything that others see.
const AWAKE: u64 = RATE as u64 / 500;
/// When the delay of its card was off by more than 1 ms for a whole second, a player measures it again. That is rule 2 of
/// `engine/SPEC.md`. Both are frames.
const OFF: u64 = RATE as u64 / 1000;
const FOR: u64 = RATE as u64;
/// The first sound of the calculated deck is looked for this many frames after the one of the player.
const LATEST: u64 = RATE as u64 / 10;

/// What was seen from outside just when something counted too late, so that the player isn't to blame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The player had left out blocks just before.
    Hole,
    /// A processor stood still.
    Stood,
    /// Other programs had taken all processors, as the plan wanted it.
    Busy,
    /// The system says that a thread of this player had to wait for a processor.
    Waited,
    /// Another song was loaded while one played, and that one only stops when the new one is there.
    Loads,
}

/// Something that a hand did and that counted too late.
#[derive(Debug, Clone, Copy)]
pub struct Late {
    /// In seconds of the set, when it was done.
    pub at: f64,
    /// By so many frames. Below 0 it was earlier.
    pub frames: i64,
    pub why: Why,
}

/// The player has measured the delay of its card again, because its first block had woken up more than 1 ms later than all
/// blocks of this second. All three are frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Again {
    /// The first and the last piece of that second. The presses after it count by the new delay.
    pub from: u64,
    pub to: u64,
    /// In place of [`Sent::earlier`].
    pub earlier: u64,
}

/// What came of one life.
#[derive(Debug, Clone)]
pub struct Sent {
    pub channel: Channel,
    /// Counted from 1. 0 are the pieces that came when no life of the plan can have made them.
    pub life: usize,
    /// Frames that were compared, and that were the same in every bit.
    pub frames: u64,
    pub same: u64,
    /// Every time that it left out blocks although no processor was seen standing still just then: the moment in seconds of
    /// the set, and how many frames.
    pub alone: Vec<(f64, u64)>,
    /// Every press counts so many frames earlier than on a computer that never wakes up late.
    pub earlier: u64,
    /// From when on it is another number.
    pub again: Option<Again>,
    /// Blocks that the player left out: the frame before which they are missing, and how many frames.
    pub holes: Vec<(u64, u64)>,
    /// So many times a press said that the holes before it were others than the pieces said.
    pub placed: usize,
    /// Presses that counted at another moment.
    pub moved: Vec<(Step, Late)>,
    /// Every time that a hand on the wheel was read too late, because the thread that reads it got no processor.
    pub late_hands: Vec<Late>,
    /// Pieces that never came: from which frame on, and how many frames. Only the ones with later pieces after them.
    pub lost: Vec<(u64, u64)>,
    /// When the first and the last piece came, in seconds of the set.
    pub came: Option<(f64, f64)>,
    /// When the plan wants this life to begin and to end.
    pub planned: (f64, f64),
    /// Its program was started.
    pub started: bool,
    /// Frames that came, compared or not.
    pub arrived: u64,
    pub first: Option<Other>,
    /// The beginning didn't reach the mixer, so nobody can say what the calculated deck has to do.
    pub unknown: bool,
    /// The computer was so slow that nobody can say why something is different at this second of the set. What came after it
    /// wasn't compared.
    pub gave_up: Option<f64>,
    /// So many seconds of sound were played once more to find out what the computer did.
    pub guessed: Cell<f64>,
}

impl Sent {
    fn new(channel: Channel, life: usize) -> Sent {
        Sent {
            channel,
            life,
            frames: 0,
            same: 0,
            alone: Vec::new(),
            earlier: 0,
            again: None,
            holes: Vec::new(),
            placed: 0,
            moved: Vec::new(),
            late_hands: Vec::new(),
            lost: Vec::new(),
            came: None,
            planned: (0.0, 0.0),
            started: true,
            arrived: 0,
            first: None,
            unknown: false,
            gave_up: None,
            guessed: Cell::new(0.0),
        }
    }
}

/// The first number that the calculated deck doesn't make.
#[derive(Debug, Clone, Copy)]
pub struct Other {
    /// Counted since the player started.
    pub frame: u64,
    /// When it came, in seconds of the set.
    pub at: f64,
    pub sent: Frame,
    pub calculated: Frame,
    /// The last thing that a hand did before.
    pub after: Option<Step>,
}

impl Sent {
    /// `None` when nobody can say it: the pieces that would show it never came, or the computer was too slow just then.
    pub fn right(&self) -> Option<bool> {
        let open = self.unknown || self.gave_up.is_some() || self.came.is_none();
        if self.life > 0 && open { None } else { Some(self.first.is_none() && self.life > 0) }
    }

    /// Everything that came was compared, and is right.
    pub fn is_right(&self) -> bool {
        self.right() == Some(true)
    }
}

/// All moments are seconds of the set.
enum Tells {
    Starts { life: usize, at: f64 },
    Stood(Stood),
    Stick { out: bool, at: f64 },
    Piece { connection: u64, piece: Piece },
}

/// A thread of a player may have slept in this time, for `most` seconds.
#[derive(Debug, Clone, Copy)]
struct Stood {
    from: f64,
    to: f64,
    most: f64,
    why: Why,
}

/// What happened around the players, as somebody else has seen it.
#[derive(Default)]
struct Around {
    sticks: Vec<(bool, f64)>,
    stood: Vec<Stood>,
}

struct Piece {
    number: u64,
    at: f64,
    sound: Box<[Frame]>,
}

impl Around {
    /// Whether a thread that wanted to run at `from` can have slept until `to`.
    fn stood(&self, from: f64, to: f64) -> Option<Why> {
        let (mut until, mut why) = (from, None);
        // Often it stands still again right after it went on.
        while let Some(stood) = self
            .stood
            .iter()
            .find(|stood| stood.why == Why::Stood && stood.from <= to.min(until + AROUND) && until < stood.to)
        {
            (until, why) = (stood.to, Some(Why::Stood));
        }
        // Of the others it isn't known when exactly it was, but for how long. A hand is only read every millisecond.
        for stood in &self.stood {
            let most = stood.most + 0.0015 - AROUND;
            if stood.why != Why::Stood
                && (stood.from - AROUND..=stood.to + AROUND).contains(&from)
                && (why.is_none() || until < from + most)
            {
                (until, why) = (until.max(from + most), Some(stood.why));
            }
        }
        // It may have wanted to run just after the standstill, when somebody else was served first.
        if why.is_none() && self.stood.iter().any(|stood| stood.from <= from && from <= stood.to + AROUND) {
            why = Some(Why::Stood);
        }
        why.filter(|_| to <= until + AROUND)
    }
}

/// Both players. Each one is compared on a thread of its own.
pub struct Players {
    to: [SyncSender<Tells>; 2],
    threads: Vec<JoinHandle<Vec<Sent>>>,
}

impl Players {
    pub fn new(plan: &Plan) -> Players {
        let mut threads = Vec::new();
        let to = Channel::ALL.map(|channel| {
            let (to, from) = sync_channel(1024);
            let lives = plan.lives[usize::from(channel == Channel::B)].clone();
            let songs = plan.songs.clone();
            let crashes = plan.failures.iter().filter(|failure| failure.what == What::Crash(Who::Player(channel)));
            let crashes: Vec<f64> = crashes.map(|failure| failure.at).collect();
            threads.push(std::thread::spawn(move || compare(channel, &lives, &crashes, &songs, &from)));
            to
        });
        Players { to, threads }
    }

    fn tell(&self, channel: Channel, tells: Tells) {
        // The thread only ends early when it panics, and `finish` says that.
        let _ = self.to[usize::from(channel == Channel::B)].send(tells);
    }

    /// A program of this player was started. `life` counts from 1.
    pub fn starts(&self, channel: Channel, life: usize, at: f64) {
        self.tell(channel, Tells::Starts { life, at });
    }

    pub fn stick(&self, channel: Channel, out: bool, at: f64) {
        self.tell(channel, Tells::Stick { out, at });
    }

    /// A processor did nothing for a program that wanted to run. It may be told up to 3 s of the set late.
    pub fn stood(&self, from: f64, to: f64) {
        let stood = Stood { from, to, most: f64::INFINITY, why: Why::Stood };
        Channel::ALL.into_iter().for_each(|channel| self.tell(channel, Tells::Stood(stood)));
    }

    /// Other programs take all processors from now on. When it is over, it is told again with its end.
    pub fn busy(&self, from: f64, to: f64) {
        let stood = Stood { from, to, most: TURNS, why: Why::Busy };
        Channel::ALL.into_iter().for_each(|channel| self.tell(channel, Tells::Stood(stood)));
    }

    /// Somewhere in this time, a thread of this player wanted to run and got no processor for `most` seconds.
    pub fn waited(&self, channel: Channel, from: f64, to: f64, most: f64) {
        self.tell(channel, Tells::Stood(Stood { from, to, most, why: Why::Waited }));
    }

    pub fn piece(&self, channel: Channel, connection: u64, number: u64, sound: &[Frame], at: f64) {
        self.tell(channel, Tells::Piece { connection, piece: Piece { number, at, sound: sound.into() } });
    }

    pub fn finish(self) -> Result<Vec<Sent>, String> {
        drop(self.to);
        let mut all = Vec::new();
        for thread in self.threads {
            all.extend(thread.join().map_err(|_| "the comparison with the calculated decks has crashed")?);
        }
        Ok(all)
    }
}

/// So late a piece came after its last frame was over in the time of the deck.
fn lag(piece: &Piece) -> f64 {
    piece.at - (piece.number + piece.sound.len() as u64) as f64 / f64::from(RATE)
}

/// One life while it is compared.
struct Comparing {
    /// With the presses at the moments at which they counted.
    life: Life,
    shelf: Arc<Shelf>,
    deck: Option<Deck>,
    /// The number of its next piece.
    next: u64,
    /// How late a piece comes at least, when nothing was left out. So this is also the moment at which the deck began to run.
    least: f64,
    /// Pieces for which the thread woke up late, and by how many nanoseconds. A press that was made between the beginning of a
    /// hole and that moment still counts by the time from before the hole.
    late: BTreeMap<u64, Nanos>,
    /// Pieces for which the thread of the hands slept, and since when.
    slept: BTreeMap<u64, Nanos>,
    /// Blocks were left out just before the first sound. So its press may have counted at another moment, and only the next
    /// press shows how much earlier all of them count.
    doubt: bool,
    /// The piece that should come next.
    seen: u64,
    /// Of every piece that came and was the same. A guess has to make all of them again, and not only what comes next.
    came: Hash,
    /// Pieces until that is looked at again.
    look: usize,
    sent: Sent,
}

fn compare(channel: Channel, lives: &[Life], crashes: &[f64], songs: &[Song], from: &Receiver<Tells>) -> Vec<Sent> {
    let mut starts: Vec<(usize, f64)> = Vec::new();
    let mut around = Around::default();
    let mut waiting: VecDeque<Piece> = VecDeque::new();
    let mut now: Option<Comparing> = None;
    let (mut connection_now, mut expected) = (None, 0);
    let (mut done, mut nobody) = (Vec::new(), 0);
    for tells in from {
        let (connection, piece) = match tells {
            Tells::Starts { life, at } => {
                starts.push((life, at));
                continue;
            }
            Tells::Stick { out, at } => {
                around.sticks.push((out, at));
                continue;
            }
            Tells::Stood(stood) => {
                // The end of something that was told before.
                around.stood.retain(|old| !(old.why == Why::Busy && old.from == stood.from));
                around.stood.push(stood);
                continue;
            }
            Tells::Piece { connection, piece } => (connection, piece),
        };
        if connection_now != Some(connection) || piece.number < expected {
            // The newest life that can have made this piece by now. What an older one had sent may be read late.
            let made = piece.number as f64 / f64::from(RATE);
            let life = starts.iter().rev().find(|(_, at)| at + made <= piece.at).map(|(life, _)| *life);
            if life != now.as_ref().map(|now| now.sent.life) || piece.number < expected {
                if let Some(mut old) = now.take() {
                    old.ends(&mut waiting, &around);
                    done.push(old.sent);
                }
                now = life.and_then(|life| Some((life, lives.get(life.checked_sub(1)?)?))).map(|(number, life)| {
                    let sent = Sent { planned: (life.at, life.until), ..Sent::new(channel, number) };
                    let shelf = Shelf::new(songs);
                    let mut life = life.clone();
                    if crashes.iter().any(|at| (at - life.until).abs() < 1.0) {
                        life.until += GOES_ON;
                    }
                    Comparing {
                        life,
                        shelf,
                        deck: None,
                        next: 0,
                        least: f64::INFINITY,
                        late: BTreeMap::new(),
                        slept: BTreeMap::new(),
                        doubt: false,
                        seen: 0,
                        came: Hash::default(),

                        look: 0,
                        sent,
                    }
                });
            }
        }
        connection_now = Some(connection);
        expected = piece.number + piece.sound.len() as u64;
        waiting.push_back(piece);
        if let Some(now) = &mut now {
            now.go_on(&mut waiting, &around, false);
        } else {
            nobody += waiting.drain(..).map(|piece| piece.sound.len() as u64).sum::<u64>();
        }
    }
    if nobody > 0 {
        done.push(Sent { frames: nobody, ..Sent::new(channel, 0) });
    }
    if let Some(mut last) = now {
        last.ends(&mut waiting, &around);
        done.push(last.sent);
    }
    // Nobody can say anything about a life of which nothing came, so it is told.
    for (life, number) in lives.iter().zip(1..) {
        if !done.iter().any(|sent| sent.life == number) {
            let started = starts.iter().any(|(life, _)| *life == number);
            done.push(Sent { planned: (life.at, life.until), started, ..Sent::new(channel, number) });
        }
    }
    done
}

impl Comparing {
    /// Compares the pieces for which it is known what came after them.
    fn go_on(&mut self, waiting: &mut VecDeque<Piece>, around: &Around, all: bool) {
        while let (Some(first), Some(last)) = (waiting.front(), waiting.back())
            && (all || last.at >= first.at + WAIT)
        {
            let least = waiting.iter().map(lag).fold(f64::INFINITY, f64::min);
            if let Some(piece) = waiting.pop_front() {
                self.piece(&piece, least, waiting, around);
            }
        }
    }

    /// Frames of time that the player had left out before this frame.
    fn gone(&self, number: u64) -> u64 {
        self.sent.holes.iter().take_while(|(at, _)| *at <= number).map(|(_, count)| count).sum()
    }

    /// When the block with this frame was made, or would have been, in seconds of the set.
    fn when(&self, number: u64) -> f64 {
        self.least + BLOCK + (number + self.gone(number)) as f64 / f64::from(RATE)
    }

    /// Why something counted too late that a hand did at `from`, and that the player had by `to` at last. Without anything
    /// that somebody else has seen just then, it is a fault of the player.
    fn why(&self, from: f64, to: f64, around: &Around) -> Option<Why> {
        // While the player isn't sure about the time after a hole, it holds presses back. What comes right before the hole
        // counts after it too.
        let mut until = from;
        for (at, count) in &self.sent.holes {
            let ends = self.when(*at);
            if ends - *count as f64 / f64::from(RATE) - 2.0 * BLOCK - AROUND <= until && from <= ends + HELD {
                until = until.max(ends + HELD);
            }
        }
        if until > from && to <= until { Some(Why::Hole) } else { around.stood(from, to) }
    }

    /// Blocks were left out while nothing reached the mixer, so the pieces can't show where. But when a processor stood still
    /// for at least one block in that time, they are missing there. Gives how many of them have a place now.
    fn while_lost(&mut self, blocks: u64, number: u64, around: &Around) -> u64 {
        let Some((from, _)) = self.sent.lost.last().copied().filter(|(from, count)| from + count == number) else {
            return 0;
        };
        let mut stood: Vec<&Stood> = around.stood.iter().filter(|stood| stood.why == Why::Stood).collect();
        stood.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut placed = 0;
        for stood in stood {
            // The first block that was due while it stood still.
            let after = (stood.from - AROUND / 10.0 - self.when(from)) / BLOCK;
            let done = self.gone(number) - self.gone(from);
            let at = from as i64 + after.ceil() as i64 * PIECE as i64 - done as i64;
            if after < 0.0 || at >= number as i64 {
                continue;
            }
            let at = at.max(from as i64) as u64;
            let count = (((stood.to - self.when(at)) / BLOCK).floor().max(0.0) as u64).min(blocks - placed);
            if count > 0 {
                self.sent.holes.push((at, count * PIECE as u64));
                placed += count;
            }
        }
        placed
    }

    fn is_lost(&self, number: u64) -> bool {
        self.sent.lost.iter().any(|(from, count)| (*from..from + count).contains(&number))
    }

    /// How many blocks after its moment this piece came.
    fn is_late(&self, piece: &Piece) -> f64 {
        (lag(piece) - self.least) / BLOCK - (self.gone(piece.number) / PIECE as u64) as f64
    }

    /// How late the thread of the sound usually wakes up for a block, in nanoseconds.
    fn wakes(&self, number: u64) -> Nanos {
        // The delay is counted in whole frames, and 48 of them can be a little more than 1 ms or a little less. The player has
        // measured it again, so it was more.
        const PART: Nanos = 400_000_000 / RATE as Nanos;
        match self.sent.again {
            None => moment(self.sent.earlier),
            Some(again) if number < again.from => moment(self.sent.earlier) + PART,
            Some(again) => moment(again.earlier).saturating_sub(PART),
        }
    }

    /// The calculated deck makes its piece with this number.
    fn step(&self, deck: &mut Deck, number: u64, around: &Around, out: &mut [Frame]) {
        let time = moment(number + self.gone(number));
        let at = self.least + time as f64 / 1e9;
        deck.stick_is_out(around.sticks.iter().rev().find(|(_, since)| *since <= at).is_some_and(|(out, _)| *out));
        let usual = self.wakes(number);
        // In the second in which the player has measured its delay again, no block was begun late. So its piece was sent late.
        let in_time = self.sent.again.is_some_and(|again| (again.from..=again.to).contains(&number));
        let now = time + self.late.get(&number).copied().filter(|_| !in_time).unwrap_or(usual);
        // A piece that came late says that its block was begun late, or only that it was sent late. Both sound the same, but
        // not when the hand slept in the next block: what this block then didn't get can't have been read before it.
        let mut read = self.slept.get(&number).copied();
        for (_, since) in self.slept.range(number + 1..=number + 2 * PIECE as u64) {
            read = Some(read.unwrap_or(now).min((*since).max(time + usual)));
        }
        if let Some(since) = read.filter(|since| *since < now) {
            deck.hands_until(since);
        }
        deck.piece(now, out);
    }

    /// One piece. `least` is how late this one or one of the next came, at least.
    fn piece(&mut self, piece: &Piece, least: f64, next: &VecDeque<Piece>, around: &Around) {
        self.sent.arrived += piece.sound.len() as u64;
        self.sent.came = Some((self.sent.came.map_or(piece.at, |(first, _)| first), piece.at));
        if self.seen < piece.number {
            self.sent.lost.push((self.seen, piece.number - self.seen));
        }
        self.seen = piece.number + PIECE as u64;
        if self.sent.unknown || self.sent.first.is_some() {
            return;
        }
        if self.look == 0 {
            self.look = LOOK;
            self.usual(least, next);
        }
        self.look -= 1;
        let missing = |now: &Self| (least - now.least) / BLOCK - (now.gone(piece.number) / PIECE as u64) as f64;
        while missing(self) < -0.5 && !self.sent.holes.is_empty() {
            // Many pieces came late one after the other, and that looked like a hole.
            let holes = self.sent.holes.clone();
            self.fewer(1);
            if !self.again(piece.number, around) {
                // A press has shown that it was one. Then a piece comes earlier now.
                self.sent.holes = holes;
                self.least += missing(self) * BLOCK;
            }
        }
        // Blocks are left out as a whole. What is less than that is only late.
        let blocks = (missing(self) + SAME).floor();
        if blocks >= 1.0 {
            let placed = self.while_lost(blocks as u64, piece.number, around);
            let rest = blocks as u64 - placed;
            if rest > 0 {
                self.sent.holes.push((piece.number, rest * PIECE as u64));
            }
            let (from, to) = (self.when(piece.number) - blocks * BLOCK, self.when(piece.number));
            if rest > 0 && around.stood(from, to).is_none() {
                self.sent.alone.push((to, blocks as u64 * PIECE as u64));
            }
        }
        let late = self.is_late(piece);
        if late > SAME && piece.number > 0 {
            self.late.insert(piece.number, (late.min(0.99) * BLOCK * 1e9) as Nanos);
        }
        let deck = match self.deck.take() {
            Some(deck) => Some(deck),
            None => match piece.sound.iter().position(|frame| *frame != SILENCE) {
                // Nothing was heard so far.
                None => {
                    self.came.sound(&piece.sound);
                    self.sent.frames += piece.sound.len() as u64;
                    self.sent.same += piece.sound.len() as u64;
                    return;
                }
                Some(at) => self.begin(piece, at, next, around),
            },
        };
        let Some(mut deck) = deck else { return };
        let mut ours = [SILENCE; PIECE];
        // What didn't reach the mixer was played too.
        while self.next <= piece.number {
            self.step(&mut deck, self.next, around, &mut ours);
            self.next += PIECE as u64;
        }
        self.deck = Some(deck);
        self.sent.frames += piece.sound.len() as u64;
        let bits = |frame: &Frame| frame.map(f32::to_bits);
        match ours.iter().zip(&piece.sound).position(|(ours, theirs)| bits(ours) != bits(theirs)) {
            None => {
                self.came.sound(&piece.sound);
                self.sent.same += piece.sound.len() as u64;
            }
            Some(at) => match self.find_moved(piece, at, next, around) {
                Some(deck) => {
                    self.deck = Some(deck);
                    self.came.sound(&piece.sound);
                    self.sent.same += piece.sound.len() as u64;
                }
                None => {
                    self.differs(piece, at, ours[at], around);
                }
            },
        }
    }

    /// Most pieces come right after they were made, so in parts of a block they are all late by the same. That says how late
    /// a piece is when nothing was left out, also when a slow computer has moved all of them by some blocks.
    fn usual(&mut self, least: f64, next: &VecDeque<Piece>) {
        let part = |late: f64, from: f64| (late / BLOCK - from).rem_euclid(1.0);
        let late: Vec<f64> = next.iter().map(lag).collect();
        let most = (0..50)
            .map(|at| f64::from(at) / 50.0)
            .max_by_key(|from| late.iter().filter(|late| part(**late, *from) < SAME).count());
        let Some(from) = most.filter(|_| late.len() > LOOK) else {
            self.least = self.least.min(least);
            return;
        };
        if self.least.is_infinite() {
            self.least = ((least / BLOCK - from + SAME).floor() + from) * BLOCK;
        } else {
            let more = part(from * BLOCK, self.least / BLOCK);
            self.least += if more > 0.5 { more - 1.0 } else { more } * BLOCK;
        }
    }

    fn may_guess(&self) -> bool {
        self.sent.guessed.get() < ENOUGH
    }

    /// So many blocks less were left out, counted from the newest ones.
    fn fewer(&mut self, blocks: u64) {
        let mut frames = blocks * PIECE as u64;
        while frames > 0
            && let Some((_, count)) = self.sent.holes.last_mut()
        {
            let less = frames.min(*count);
            *count -= less;
            frames -= less;
            if *count == 0 {
                self.sent.holes.pop();
            }
        }
    }

    /// The deck as it is before this piece, now that something else is known about what it did before. Not when it would have
    /// made something else than what came then.
    fn again(&mut self, number: u64, around: &Around) -> bool {
        if self.deck.is_some() {
            let Some((_, deck)) = self.play(&self.life, number, number, number, around) else { return false };
            self.deck = Some(deck);
            self.next = number;
        }
        true
    }

    /// Plays this life from its beginning, and gives the sound from one piece to before another, and the deck after it. `None`
    /// when a piece before `now` isn't the same as the one that came.
    fn play(&self, life: &Life, from: u64, now: u64, to: u64, around: &Around) -> Option<(Vec<Frame>, Deck)> {
        self.sent.guessed.set(self.sent.guessed.get() + to as f64 / f64::from(RATE));
        let mut deck = Deck::new(life, self.shelf.clone());
        let (mut sound, mut came) = (Vec::new(), Hash::default());
        let mut piece = [SILENCE; PIECE];
        for number in (0..to).step_by(PIECE) {
            self.step(&mut deck, number, around, &mut piece);
            if number < now && !self.is_lost(number) {
                came.sound(&piece);
            }
            if number >= from {
                sound.extend_from_slice(&piece);
            }
        }
        (came == self.came).then_some((sound, deck))
    }

    /// Something is different at a frame of this piece. Looks for a hole that is in the wrong place, or for a press that
    /// counted at another moment. Gives a deck that has just made this piece.
    fn find_moved(&mut self, piece: &Piece, at: usize, next: &VecDeque<Piece>, around: &Around) -> Option<Deck> {
        let frame = piece.number + at as u64;
        // What came, as far as nothing is missing in it and nothing else happened to the computer. What was before this piece
        // was the same as in the calculated deck.
        let mut came = piece.sound.to_vec();
        for piece in next.iter().take(AFTER).scan(piece.number, |last, piece| {
            *last += PIECE as u64;
            (*last == piece.number && self.is_late(piece) < SAME).then_some(piece)
        }) {
            came.extend_from_slice(&piece.sound);
        }
        let (from, to) = (piece.number.saturating_sub(BEFORE * PIECE as u64), piece.number + came.len() as u64);
        let earlier = self.sent.again.map_or(self.sent.earlier, |again| again.earlier);
        let (begins, less) = (self.life.at, self.gone(frame) + earlier);
        let counts = |step: &Step| (((step.at - begins) * f64::from(RATE)) as u64 + DELAY).saturating_sub(less);
        let mut near: Vec<usize> = (0..self.life.steps.len()).collect();
        near.sort_by_key(|i| counts(&self.life.steps[*i]).abs_diff(frame));
        near.retain(|i| counts(&self.life.steps[*i]).abs_diff(frame) < NEAR);
        let now = piece.number;
        let (with, _) = self.play(&self.life, from, now, to, around)?;
        let before = &with[..(piece.number - from) as usize];
        let came = [before, &came].concat();
        let differ = |a: &[Frame], b: &[Frame]| {
            a.iter().zip(b).position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)).map(|at| at as i64)
        };
        // Whether the player would have made all that came, with what is known about it now.
        let explains = |now_known: &Self, life: &Life| {
            now_known.play(life, from, now, to, around).is_some_and(|(sound, _)| differ(&sound, &came).is_none())
        };
        // The deck that has just made this piece.
        let after = |now_known: &Self| Some(now_known.play(&now_known.life, now, now, now + PIECE as u64, around)?.1);
        // The thread that reads the hands got no processor for more than 1 ms, just before a block was made. What the hand did
        // since then comes with the next block. A hand on the wheel says every 48 frames where it is, so one guess between two of these moments
        // is enough. The block before is tried too, because its sound can be the same by chance, and after the
        // edge the one before that: with key lock, half of what it did is heard only two blocks later. A thread that slept for many
        // blocks is found block by block: the best guess is the one after which the most is right, and what is different later
        // has to be explained then.
        let seconds = begins + (frame + less) as f64 / f64::from(RATE);
        let lasts = |step: &Step, lasts: f64| (step.at..step.at + lasts + 0.05).contains(&seconds);
        let edge = self.life.steps.iter().any(|step| matches!(step.what, Do::Edge(long, ..) if lasts(step, long)));
        let moves =
            edge || self.life.steps.iter().any(|step| matches!(step.what, Do::Scratch(long, ..) if lasts(step, long)));
        let mut best = (now - from + PIECE as u64 - 1, None);
        for (back, blocks) in [(0, 1), (1, 1), (1, 2), (2, 1), (2, 2), (2, 3)] {
            if back == 2 && (best.1.is_some() || !edge) {
                break;
            }
            let number = now.saturating_sub(back * PIECE as u64);
            let still = self.slept.get(&number.saturating_sub(PIECE as u64)).copied();
            let begins = number + self.gone(number);
            for since in still.into_iter().chain((0..8).map(|n| moment((begins + 24).saturating_sub(48 * n)))) {
                // The reason has to last until the last of these blocks was made, and not only the first.
                let made = self.when(number + (blocks - 1) * PIECE as u64);
                let done = self.when(number) - (moment(begins).saturating_sub(since)) as f64 / 1e9;
                let Some(why) = self.why(done, made, around).filter(|_| moves) else { continue };
                if !self.may_guess() {
                    break;
                }
                let before = self.slept.clone();
                self.slept.extend((0..blocks).map(|n| (number + n * PIECE as u64, since)));
                if let Some((sound, _)) = self.play(&self.life, from, now, to, around) {
                    let right = differ(&sound, &came).map_or(u64::MAX, |at| at as u64);
                    if right > best.0 {
                        let frames = ((made - done) * f64::from(RATE)) as i64;
                        best = (right, Some((self.slept.clone(), Late { at: done, frames, why })));
                    }
                }
                self.slept = before;
            }
        }
        if let (_, Some((slept, late))) = best {
            self.slept = slept;
            self.sent.late_hands.push(late);
            return after(self);
        }
        // A song that is loaded comes when it was read, and until then the old one plays on. So the moment is where what came
        // stops being the old song. Late pieces and holes in between change nothing of its sound.
        // This is looked at before the holes, because it needs few tries. In a life of an hour the holes can use all of them up.
        let mut long = [before, &piece.sound].concat();
        for (next, number) in next.iter().zip((1..).map(|n| now + n * PIECE as u64)) {
            if next.number != number || long.len() as i64 > LOADS + NEAR as i64 {
                break;
            }
            long.extend_from_slice(&next.sound);
        }
        for i in near.iter().copied().filter(|i| matches!(self.life.steps[*i].what, Do::Load(_))) {
            let mut life = self.life.clone();
            let step = life.steps.remove(i);
            let Some((without, _)) = self.play(&life, from, now, from + long.len() as u64, around) else { continue };
            let Some(planned) = differ(&with, &without) else { continue };
            // It may also have ended before the song came.
            let later = differ(&long, &without).unwrap_or(long.len() as i64) - planned;
            // When there was a hole in between, only the second look finds the exact frame.
            let known = self.sent.moved.iter().position(|(moved, late)| {
                moved.what == step.what
                    && (moved.at + late.frames as f64 / f64::from(RATE) - step.at).abs() < 0.5 / f64::from(RATE)
            });
            let before = known.map_or(0, |known| self.sent.moved[known].1.frames);
            for later in [0, 1, -1, 2, -2].map(|more| later + more) {
                if !(1..=LOADS).contains(&(before + later)) || !self.may_guess() {
                    continue;
                }
                let mut life = self.life.clone();
                life.steps[i].at += later as f64 / f64::from(RATE);
                // Other presses may come before it now.
                life.steps.sort_by(|a, b| a.at.total_cmp(&b.at));
                if explains(self, &life) {
                    self.life = life;
                    match known {
                        Some(known) => self.sent.moved[known].1.frames += later,
                        None => self.sent.moved.push((step, Late { at: step.at, frames: later, why: Why::Loads })),
                    }
                    return after(self);
                }
            }
        }
        // By how many frames a press counted later than it should. Without it, both would sound the same until then.
        let later = |now_known: &Self, i: usize| {
            let mut life = now_known.life.clone();
            life.steps.remove(i);
            let (without, _) = now_known.play(&life, from, now, to, around)?;
            Some(differ(&came, &without)? - differ(&with, &without)?)
        };
        // The player may have measured the delay of its card again. The calculated deck does it by the same rule, and only when
        // it is told that all blocks of the second before this press woke up in time. So this can't explain any other number of
        // frames, and nothing in a life whose first block came in time. It happens once, and every press after it has to fit.
        let measures = self.sent.earlier >= OFF && self.sent.again.is_none();
        let is_load = |i: &usize| matches!(self.life.steps[*i].what, Do::Load(_));
        let presses: Vec<usize> = near.iter().copied().filter(|i| measures && !is_load(i)).take(3).collect();
        for i in presses {
            if !self.may_guess() {
                return None;
            }
            let Some(later) = later(self, i).and_then(|later| u64::try_from(later).ok()).filter(|l| *l >= OFF) else {
                continue;
            };
            let pressed = ((self.life.steps[i].at - begins) * f64::from(RATE)) as u64;
            let again =
                self.sent.earlier.checked_sub(later).and_then(|earlier| self.second_before(pressed, now, earlier));
            if again.is_none() {
                continue;
            }
            self.sent.again = again;
            if explains(self, &self.life) {
                self.doubt = false;
                return after(self);
            }
            self.sent.again = None;
        }
        // A hand on the wheel says every millisecond where it is. When blocks were left out, it matters between which two of
        // these moments the thread woke up then, and for the block before. Nobody sees that to the tenth of a millisecond.
        // It may be heard much later, when the hand did something while the deck was silent.
        let holes: Vec<u64> = self.sent.holes.iter().rev().take(2).map(|(at, _)| *at).collect();
        for number in holes.into_iter().flat_map(|hole| [hole, hole.saturating_sub(PIECE as u64)]) {
            let late = self.late.get(&number).copied();
            for tenths in [-1, 1, -2, 2, -3, 3, -5, 5] {
                if !self.may_guess() {
                    return None;
                }
                let other = late.unwrap_or(self.wakes(number)).saturating_add_signed(tenths * 100_000);
                self.late.insert(number, other.min((0.99 * BLOCK * 1e9) as Nanos));
                if explains(self, &self.life) {
                    return after(self);
                }
            }
            match late {
                Some(late) => self.late.insert(number, late),
                None => self.late.remove(&number),
            };
        }
        for i in near.into_iter().take(3) {
            if !self.may_guess() {
                return None;
            }
            let Some(later) = later(self, i) else { continue };
            let step = self.life.steps[i];
            // The player had left out fewer or more blocks by then than it seemed: a slow computer can bring all pieces late for
            // seconds. Then every press after it is moved by whole blocks too.
            let blocks = later / PIECE as i64;
            let pressed = self.when(0) + step.at - self.life.at;
            let counted_at = pressed + later as f64 / f64::from(RATE);
            let slow = self.sent.holes.last().is_some_and(|(at, _)| self.when(*at) + WAIT >= pressed);
            if later % PIECE as i64 == 0 && blocks != 0 && slow {
                let holes = self.sent.holes.clone();
                if blocks > 0 {
                    self.fewer(blocks as u64);
                } else {
                    self.sent.holes.push((from, later.unsigned_abs()));
                }
                if explains(self, &self.life) {
                    self.sent.placed += 1;
                    return after(self);
                }
                self.sent.holes = holes;
            }
            if self.doubt && later.unsigned_abs() < PIECE as u64 {
                self.doubt = false;
                let earlier = self.sent.earlier;
                self.sent.earlier = earlier.saturating_add_signed(-later);
                if explains(self, &self.life) {
                    return after(self);
                }
                self.sent.earlier = earlier;
            }
            // Only two things can move a press alone. Blocks were left out just before it: then the player holds presses back
            // until four blocks agree about the new time. Or its hand was brought so late that the block was already made: then
            // it counts at the beginning of the next one.
            let counted = counts(&step).saturating_add_signed(later);
            // A press that comes late counts from the beginning of the next block on.
            let (from, to) = (pressed.min(counted_at), pressed.max(counted_at) - BLOCK);
            let why = self.why(from, to.max(from), around);
            let Some(why) = why else { continue };
            if why != Why::Hole && (later < 0 || (counted + 2) % PIECE as u64 > 4) {
                continue;
            }
            for more in [0, 1, -1, 2, -2] {
                let later = later + more;
                let mut life = self.life.clone();
                life.steps[i].at += later as f64 / f64::from(RATE);
                if explains(self, &life) {
                    self.life = life;
                    self.sent.moved.push((step, Late { at: step.at, frames: later, why }));
                    return after(self);
                }
            }
        }
        None
    }

    /// The second just before something that was pressed at this frame of time, up to the piece `now` at most, as the one in
    /// which the player has measured its delay again. `None` when it hadn't lived for so long yet.
    fn second_before(&self, pressed: u64, now: u64, earlier: u64) -> Option<Again> {
        const PIECES: u64 = PIECE as u64;
        let time = |number: u64| number + self.gone(number);
        let before = |from: u64, until: u64| (0..=from / PIECES).rev().map(|n| n * PIECES).find(|n| time(*n) <= until);
        let to = before(now, pressed.checked_sub(PIECES)?)?;
        let from = before(to, time(to).checked_sub(FOR)?)?;
        Some(Again { from, to, earlier })
    }

    fn differs(&mut self, piece: &Piece, at: usize, calculated: Frame, around: &Around) {
        let frame = piece.number + at as u64;
        let since = frame.saturating_sub(5 * u64::from(RATE));
        // Only holes that the computer has made say something about it. The player can leave out blocks by itself too.
        let holes = self.sent.holes.iter().rev().take_while(|(at, _)| *at >= since);
        let stood = |(at, count): &&(u64, u64)| {
            let to = self.when(*at);
            around.stood(to - *count as f64 / f64::from(RATE), to).is_some()
        };
        let restless = holes.filter(stood).count() >= RESTLESS;
        // And when all tries are used up, only something that was seen at this very moment is an excuse.
        let now = self.when(piece.number);
        let seen = |blocks| self.why(now - blocks * BLOCK, now - blocks * BLOCK, around).is_some();
        let tired = !self.may_guess() && [0.0, 1.0, 2.0].into_iter().any(seen);
        self.sent.gave_up = (restless || tired).then_some(piece.at);
        let seconds = self.life.at + (frame + self.gone(frame)) as f64 / f64::from(RATE);
        self.sent.first = Some(Other {
            frame,
            at: piece.at,
            sent: piece.sound[at],
            calculated,
            after: self.life.steps.iter().rev().find(|step| step.at <= seconds).copied(),
        });
    }

    /// The first sound came, `at` frames after the beginning of this piece. Finds out by how much every press counts earlier,
    /// and gives a deck that is as far as the player was before this piece.
    fn begin(&mut self, piece: &Piece, at: usize, next: &VecDeque<Piece>, around: &Around) -> Option<Deck> {
        let sounds = piece.number + at as u64;
        let first = self.sounds(0, sounds + LATEST, around);
        // When its beginning is missing, its first sound may have been in there.
        if first.is_some_and(|(first, _)| first < sounds && self.is_lost(first)) {
            self.sent.unknown = !self.tries(piece, next, around);
        } else {
            // No thread wakes up too early, so the player is never the later one. And whole blocks are left out.
            let earlier = first.and_then(|(first, _)| first.checked_sub(sounds)).filter(|earlier| {
                let to = self.when(0) + *earlier as f64 / f64::from(RATE);
                *earlier <= AWAKE || *earlier < PIECE as u64 && around.stood(self.when(0), to).is_some()
            });
            let Some(earlier) = earlier else {
                self.differs(piece, at, SILENCE, around);
                return None;
            };
            self.sent.earlier = earlier;
            self.doubt = self.sent.holes.iter().any(|(at, _)| (*at..*at + HOLD).contains(&sounds));
        }
        if self.sent.unknown {
            return None;
        }
        let mut deck = Deck::new(&self.life, self.shelf.clone());
        let mut ours = [SILENCE; PIECE];
        while self.next < piece.number {
            self.step(&mut deck, self.next, around, &mut ours);
            self.next += PIECE as u64;
        }
        Some(deck)
    }

    /// The first sound that the calculated deck makes in this part, and at which frame.
    fn sounds(&self, from: u64, to: u64, around: &Around) -> Option<(u64, Frame)> {
        let mut deck = Deck::new(&self.life, self.shelf.clone());
        let mut ours = [SILENCE; PIECE];
        (0..to).step_by(PIECE).find_map(|number| {
            self.step(&mut deck, number, around, &mut ours);
            let at = ours.iter().position(|frame| *frame != SILENCE).filter(|_| number >= from)?;
            Some((number + at as u64, ours[at]))
        })
    }

    /// Nobody has seen how late the first block woke up, but it was less than a block. So each number of frames is tried, until
    /// what came is what the calculated deck plays.
    fn tries(&mut self, piece: &Piece, next: &VecDeque<Piece>, around: &Around) -> bool {
        let mut came = piece.sound.to_vec();
        let mut last = piece.number;
        for piece in next.iter().take(AFTER) {
            last += PIECE as u64;
            if last != piece.number || self.is_late(piece) >= SAME {
                break;
            }
            came.extend_from_slice(&piece.sound);
        }
        let to = piece.number + came.len() as u64;
        (0..PIECE as u64).any(|earlier| {
            self.sent.earlier = earlier;
            self.may_guess()
                && self.play(&self.life, piece.number, piece.number, to, around).is_some_and(|(sound, _)| {
                    sound.iter().zip(&came).all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
                })
        })
    }

    /// Nothing comes any more. When nothing was ever heard, the calculated deck has to be silent too.
    fn ends(&mut self, waiting: &mut VecDeque<Piece>, around: &Around) {
        self.go_on(waiting, around, true);
        let Some((_, at)) = self.sent.came else { return };
        if self.deck.is_some() || self.sent.first.is_some() || self.sent.unknown {
            return;
        }
        let mut from = 0;
        while let Some((frame, calculated)) = self.sounds(from, self.seen, around) {
            if !self.is_lost(frame) {
                self.sent.same = self.sent.same.min(frame);
                let at = at - (self.seen - frame) as f64 / f64::from(RATE);
                let after = self.life.steps.iter().rev().find(|step| step.at <= at).copied();
                self.sent.first = Some(Other { frame, at, sent: SILENCE, calculated, after });
                return;
            }
            from = frame - frame % PIECE as u64 + PIECE as u64;
        }
    }
}
