//! Compares what the players have sent with what the calculated decks play, bit by bit.
//!
//! A real player isn't started at the same billionth of a second each time, but what it plays depends on only two things that
//! the script doesn't say, and both can be seen in what it sent:
//!
//! - **How late its thread woke up for the first block.** The player adds that to the time that each press needs, so every
//!   press of its life counts the same few frames earlier. The first sound shows how many.
//! - **Which blocks it left out**, because it was frozen or got no processor. The sound goes on where it was, and everything
//!   later is late by whole blocks. The moments at which the pieces came show it: from then on, all of them come later.
//!
//! With these two, the calculated deck has to make every number that the player has sent. Only with a hand on the wheel, a
//! third thing can happen. It says every millisecond where it is, and a block is made 1 ms after the last of these moments
//! that count in it. When the thread that reads the hand sleeps for longer than that, what the hand did since then counts
//! with the next block. Nothing shows that, so it is found by trying too.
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
use crate::plan::{Do, Life, Plan, Song, Step};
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
/// The first sound of the calculated deck is looked for this many frames after the one of the player.
const LATEST: u64 = RATE as u64 / 10;

/// What came of one life.
#[derive(Debug, Clone)]
pub struct Sent {
    pub channel: Channel,
    /// Counted from 1. 0 are the pieces that came when no life of the plan can have made them.
    pub life: usize,
    /// Frames that were compared, and that were the same in every bit.
    pub frames: u64,
    pub same: u64,
    /// Every press counts so many frames earlier than on a computer that never wakes up late.
    pub earlier: u64,
    /// Blocks that the player left out: the frame before which they are missing, and how many frames.
    pub holes: Vec<(u64, u64)>,
    /// So many times a press said that the holes before it were others than the pieces said.
    pub placed: usize,
    /// Presses that counted at another moment: which one, and how many frames later. Below 0 it was earlier.
    pub moved: Vec<(Step, i64)>,
    /// So many times a hand on the wheel was read too late, because the thread that reads it got no processor.
    pub late_hands: usize,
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
            earlier: 0,
            holes: Vec::new(),
            placed: 0,
            moved: Vec::new(),
            late_hands: 0,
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
    pub fn is_right(&self) -> bool {
        (self.first.is_none() || self.gave_up.is_some()) && self.life > 0
    }
}

/// All moments are seconds of the set.
enum Tells {
    Starts { life: usize, at: f64 },
    Stick { out: bool, at: f64 },
    Piece { connection: u64, piece: Piece },
}

struct Piece {
    number: u64,
    at: f64,
    sound: Box<[Frame]>,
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
            threads.push(std::thread::spawn(move || compare(channel, &lives, &songs, &from)));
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
    /// The pieces that didn't reach the mixer: from this frame to before that one.
    lost: Vec<(u64, u64)>,
    /// Of every piece that came and was the same. A guess has to make all of them again, and not only what comes next.
    came: Hash,
    /// Pieces until that is looked at again.
    look: usize,
    sent: Sent,
}

fn compare(channel: Channel, lives: &[Life], songs: &[Song], from: &Receiver<Tells>) -> Vec<Sent> {
    let mut starts: Vec<(usize, f64)> = Vec::new();
    let mut sticks: Vec<(bool, f64)> = Vec::new();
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
                sticks.push((out, at));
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
                    old.go_on(&mut waiting, &sticks, true);
                    done.push(old.sent);
                }
                now = life.and_then(|life| Some((life, lives.get(life.checked_sub(1)?)?))).map(|(number, life)| {
                    let sent = Sent { unknown: piece.number > 0, ..Sent::new(channel, number) };
                    let shelf = Shelf::new(songs);
                    Comparing {
                        life: life.clone(),
                        shelf,
                        deck: None,
                        next: 0,
                        least: f64::INFINITY,
                        late: BTreeMap::new(),
                        slept: BTreeMap::new(),
                        doubt: false,
                        seen: 0,
                        lost: Vec::new(),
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
            now.go_on(&mut waiting, &sticks, false);
        } else {
            nobody += waiting.drain(..).map(|piece| piece.sound.len() as u64).sum::<u64>();
        }
    }
    if nobody > 0 {
        done.push(Sent { frames: nobody, ..Sent::new(channel, 0) });
    }
    if let Some(mut last) = now {
        last.go_on(&mut waiting, &sticks, true);
        done.push(last.sent);
    }
    done
}

impl Comparing {
    /// Compares the pieces for which it is known what came after them.
    fn go_on(&mut self, waiting: &mut VecDeque<Piece>, sticks: &[(bool, f64)], all: bool) {
        while let (Some(first), Some(last)) = (waiting.front(), waiting.back())
            && (all || last.at >= first.at + WAIT)
        {
            let least = waiting.iter().map(lag).fold(f64::INFINITY, f64::min);
            if let Some(piece) = waiting.pop_front() {
                self.piece(&piece, least, waiting, sticks);
            }
        }
    }

    /// Frames of time that the player had left out before this frame.
    fn gone(&self, number: u64) -> u64 {
        self.sent.holes.iter().take_while(|(at, _)| *at <= number).map(|(_, count)| count).sum()
    }

    /// How many blocks after its moment this piece came.
    fn is_late(&self, piece: &Piece) -> f64 {
        (lag(piece) - self.least) / BLOCK - (self.gone(piece.number) / PIECE as u64) as f64
    }

    /// The calculated deck makes its piece with this number.
    fn step(&self, deck: &mut Deck, number: u64, sticks: &[(bool, f64)], out: &mut [Frame]) {
        let time = moment(number + self.gone(number));
        let at = self.least + time as f64 / 1e9;
        deck.stick_is_out(sticks.iter().rev().find(|(_, since)| *since <= at).is_some_and(|(out, _)| *out));
        if let Some(since) = self.slept.get(&number) {
            deck.hands_until(*since);
        }
        deck.piece(time + self.late.get(&number).copied().unwrap_or(moment(self.sent.earlier)), out);
    }

    /// One piece. `least` is how late this one or one of the next came, at least.
    fn piece(&mut self, piece: &Piece, least: f64, next: &VecDeque<Piece>, sticks: &[(bool, f64)]) {
        if self.sent.unknown || self.sent.first.is_some() {
            return;
        }
        if self.seen < piece.number {
            self.lost.push((self.seen, piece.number));
        }
        self.seen = piece.number + PIECE as u64;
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
            if !self.again(piece.number, sticks) {
                // A press has shown that it was one. Then a piece comes earlier now.
                self.sent.holes = holes;
                self.least += missing(self) * BLOCK;
            }
        }
        // Blocks are left out as a whole. What is less than that is only late.
        let blocks = (missing(self) + SAME).floor();
        if blocks >= 1.0 {
            self.sent.holes.push((piece.number, blocks as u64 * PIECE as u64));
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
                Some(at) => self.begin(piece, at, sticks),
            },
        };
        let Some(mut deck) = deck else { return };
        let mut ours = [SILENCE; PIECE];
        // What didn't reach the mixer was played too.
        while self.next <= piece.number {
            self.step(&mut deck, self.next, sticks, &mut ours);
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
            Some(at) => match self.find_moved(piece, at, next, sticks) {
                Some(deck) => {
                    self.deck = Some(deck);
                    self.came.sound(&piece.sound);
                    self.sent.same += piece.sound.len() as u64;
                }
                None => {
                    self.differs(piece, at, ours[at]);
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
    fn again(&mut self, number: u64, sticks: &[(bool, f64)]) -> bool {
        if self.deck.is_some() {
            let Some((_, deck)) = self.play(&self.life, number, number, number, sticks) else { return false };
            self.deck = Some(deck);
            self.next = number;
        }
        true
    }

    /// Plays this life from its beginning, and gives the sound from one piece to before another, and the deck after it. `None`
    /// when a piece before `now` isn't the same as the one that came.
    fn play(&self, life: &Life, from: u64, now: u64, to: u64, sticks: &[(bool, f64)]) -> Option<(Vec<Frame>, Deck)> {
        self.sent.guessed.set(self.sent.guessed.get() + to as f64 / f64::from(RATE));
        let mut deck = Deck::new(life, self.shelf.clone());
        let (mut sound, mut came) = (Vec::new(), Hash::default());
        let mut piece = [SILENCE; PIECE];
        for number in (0..to).step_by(PIECE) {
            self.step(&mut deck, number, sticks, &mut piece);
            if number < now && !self.lost.iter().any(|(from, to)| (from..to).contains(&&number)) {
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
    fn find_moved(&mut self, piece: &Piece, at: usize, next: &VecDeque<Piece>, sticks: &[(bool, f64)]) -> Option<Deck> {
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
        let (begins, less) = (self.life.at, self.gone(frame) + self.sent.earlier);
        let counts = |step: &Step| (((step.at - begins) * f64::from(RATE)) as u64 + DELAY).saturating_sub(less);
        let mut near: Vec<usize> = (0..self.life.steps.len()).collect();
        near.sort_by_key(|i| counts(&self.life.steps[*i]).abs_diff(frame));
        near.retain(|i| counts(&self.life.steps[*i]).abs_diff(frame) < NEAR);
        let now = piece.number;
        let (with, _) = self.play(&self.life, from, now, to, sticks)?;
        let before = &with[..(piece.number - from) as usize];
        let came = [before, &came].concat();
        let differ = |a: &[Frame], b: &[Frame]| {
            a.iter().zip(b).position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)).map(|at| at as i64)
        };
        // Whether the player would have made all that came, with what is known about it now.
        let explains = |now_known: &Self, life: &Life| {
            now_known.play(life, from, now, to, sticks).is_some_and(|(sound, _)| differ(&sound, &came).is_none())
        };
        // The deck that has just made this piece.
        let after = |now_known: &Self| Some(now_known.play(&now_known.life, now, now, now + PIECE as u64, sticks)?.1);
        // The thread that reads the hands got no processor for more than 1 ms, just before a block was made. What the hand did
        // since then comes with the next block. A hand on the wheel says every 48 frames where it is, so one guess between two of these moments
        // is enough. The block before is tried too, because its sound can be the same by chance. A thread that slept for many
        // blocks is found block by block: the best guess is the one after which the most is right, and what is different later
        // has to be explained then.
        let seconds = begins + (frame + less) as f64 / f64::from(RATE);
        let moves = self.life.steps.iter().any(|step| match step.what {
            Do::Scratch(lasts, ..) | Do::Edge(lasts, ..) => (step.at..step.at + lasts + 0.05).contains(&seconds),
            _ => false,
        });
        let mut best = (now - from + PIECE as u64 - 1, None);
        let last = now.saturating_sub(PIECE as u64);
        for (number, blocks) in [(now, 1), (last, 1), (last, 2)] {
            let still = self.slept.get(&number.saturating_sub(PIECE as u64)).copied();
            let begins = number + self.gone(number);
            for since in still.into_iter().chain((0..8).map(|n| moment((begins + 24).saturating_sub(48 * n)))) {
                if !moves || !self.may_guess() {
                    break;
                }
                let before = self.slept.clone();
                self.slept.extend((0..blocks).map(|n| (number + n * PIECE as u64, since)));
                if let Some((sound, _)) = self.play(&self.life, from, now, to, sticks) {
                    let right = differ(&sound, &came).map_or(u64::MAX, |at| at as u64);
                    if right > best.0 {
                        best = (right, Some(self.slept.clone()));
                    }
                }
                self.slept = before;
            }
        }
        if let (_, Some(slept)) = best {
            self.slept = slept;
            self.sent.late_hands += 1;
            return after(self);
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
                let other = late.unwrap_or(moment(self.sent.earlier)).saturating_add_signed(tenths * 100_000);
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
            let mut life = self.life.clone();
            let step = life.steps.remove(i);
            let Some((without, _)) = self.play(&life, from, now, to, sticks) else { continue };
            let (Some(planned), Some(really)) = (differ(&with, &without), differ(&came, &without)) else { continue };
            // The player had left out fewer or more blocks by then than it seemed: a slow computer can bring all pieces late for
            // seconds. Then every press after it is moved by whole blocks too.
            let later = really - planned;
            let blocks = later / PIECE as i64;
            if later % PIECE as i64 == 0 && blocks != 0 {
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
            let hole = self
                .sent
                .holes
                .iter()
                .any(|(at, _)| (counted.saturating_sub(HOLD)..=counted + PIECE as u64).contains(at));
            if !hole && (later < 0 || (counted + 2) % PIECE as u64 > 4) {
                continue;
            }
            for more in [0, 1, -1, 2, -2] {
                let later = later + more;
                let mut life = self.life.clone();
                life.steps[i].at += later as f64 / f64::from(RATE);
                if explains(self, &life) {
                    self.life = life;
                    self.sent.moved.push((step, later));
                    return after(self);
                }
            }
        }
        None
    }

    fn differs(&mut self, piece: &Piece, at: usize, calculated: Frame) {
        let frame = piece.number + at as u64;
        let since = frame.saturating_sub(5 * u64::from(RATE));
        let restless = self.sent.holes.iter().rev().take_while(|(at, _)| *at >= since).count() >= RESTLESS;
        self.sent.gave_up = (restless || !self.may_guess()).then_some(piece.at);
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
    fn begin(&mut self, piece: &Piece, at: usize, sticks: &[(bool, f64)]) -> Option<Deck> {
        let sounds = piece.number + at as u64;
        let mut deck = Deck::new(&self.life, self.shelf.clone());
        let mut ours = [SILENCE; PIECE];
        let mut number = 0;
        let first = loop {
            self.step(&mut deck, number, sticks, &mut ours);
            if let Some(at) = ours.iter().position(|frame| *frame != SILENCE) {
                break Some(number + at as u64);
            }
            number += PIECE as u64;
            if number > sounds + LATEST {
                break None;
            }
        };
        // No thread wakes up too early, so the player is never the later one.
        let Some(earlier) = first.and_then(|first| first.checked_sub(sounds)) else {
            self.differs(piece, at, SILENCE);
            return None;
        };
        self.sent.earlier = earlier;
        self.doubt = self.sent.holes.iter().any(|(at, _)| (*at..*at + HOLD).contains(&sounds));
        let mut deck = Deck::new(&self.life, self.shelf.clone());
        while self.next < piece.number {
            self.step(&mut deck, self.next, sticks, &mut ours);
            self.next += PIECE as u64;
        }
        Some(deck)
    }
}
