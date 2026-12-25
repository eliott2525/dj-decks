//! The way from a player to the mixer: the thread that sends, the socket, and the thread that receives. The first is
//! `engine/play/src/plug.rs` in calculated time, the last `mixer/program/src/input.rs`.

use super::deck::{LOOKS, Piece};
use super::time::{MS, Threads};
use crate::dice::Dice;
use crate::{PIECE, RATE};
use mixer_core::Frame;
use mixer_live::Nanos;
use std::collections::{BTreeMap, VecDeque};

/// How often it looks for a mixer that isn't there.
const AGAIN: Nanos = 50 * MS;
/// Pieces that the ring has room for: a tenth of a second.
const RING: usize = (RATE / 10) as usize / PIECE;
/// The bytes of a piece with its head, and of the first words of a connection.
const BYTES: usize = 16 + PIECE * size_of::<Frame>();
const HELLO: usize = 16;

/// Something in a socket. Without a piece, it is the first words.
#[derive(Debug)]
struct Parcel {
    piece: Option<Piece>,
    bytes: usize,
    written: usize,
    read: usize,
}

/// A socket, from one end to the other.
#[derive(Debug)]
struct Pipe {
    parcels: VecDeque<Parcel>,
    room: usize,
    /// Bytes that nobody has read yet.
    used: usize,
    /// One end is gone. What is inside can still be read, but nothing goes in.
    closed: bool,
}

/// All sockets that are open.
#[derive(Debug)]
pub struct Pipes {
    pipes: BTreeMap<u64, Pipe>,
    next: u64,
    dice: Dice,
}

impl Pipes {
    pub fn new(seed: u64) -> Pipes {
        Pipes { pipes: BTreeMap::new(), next: 0, dice: Dice::of(seed, "pipes") }
    }

    fn open(&mut self) -> u64 {
        self.next += 1;
        // Linux counts its own memory for each piece too, so nobody knows exactly how many fit. Mostly it takes whole ones.
        let some = self.dice.between(7.0, 15.0) * BYTES as f64;
        let room = if self.dice.chance(0.8) { some as usize / BYTES * BYTES + HELLO } else { some as usize };
        self.pipes.insert(self.next, Pipe { parcels: VecDeque::new(), room, used: 0, closed: false });
        self.next
    }

    pub fn close(&mut self, pipe: u64) {
        if let Some(pipe) = self.pipes.get_mut(&pipe) {
            pipe.closed = true;
        }
    }

    /// The mixer is gone, and all of its ends with it.
    pub fn close_all(&mut self) {
        self.pipes.clear();
    }

    /// Somebody pulls the cable. Sometimes what is on its way is lost too.
    pub fn pull(&mut self, pipe: u64) {
        let lost = self.dice.chance(0.5);
        if let Some(pipe) = self.pipes.get_mut(&pipe) {
            pipe.closed = true;
            if lost {
                pipe.parcels.clear();
            }
        }
    }

    /// Whether this socket takes more. `None` when its other end is gone.
    fn write(&mut self, pipe: u64, parcel: &mut Option<Parcel>) -> Option<bool> {
        let pipe = self.pipes.get_mut(&pipe).filter(|pipe| !pipe.closed)?;
        let Some(new) = parcel else { return Some(false) };
        let some = pipe.room.saturating_sub(pipe.used).min(new.bytes - new.written);
        if some == 0 {
            return Some(false);
        }
        new.written += some;
        pipe.used += some;
        // The rest of a parcel that is inside already only adds to it.
        let whole = new.written == new.bytes;
        match pipe.parcels.back_mut().filter(|last| last.written < last.bytes) {
            Some(last) => {
                last.written = new.written;
                if whole {
                    last.piece = new.piece.take();
                }
            }
            None => {
                let piece = if whole { new.piece.take() } else { None };
                pipe.parcels.push_back(Parcel { piece, bytes: new.bytes, written: new.written, read: 0 });
            }
        }
        if whole {
            *parcel = None;
        }
        Some(true)
    }
}

/// The player's end.
#[derive(Debug)]
pub struct Cable {
    pub life: u64,
    /// When its thread wakes up next.
    pub wake: Option<Nanos>,
    pub socket: Option<u64>,
    threads: Threads,
    ring: VecDeque<Piece>,
    again: Nanos,
    out: Option<Parcel>,
}

/// What one round of the thread did.
#[derive(Debug, Default)]
pub struct Turned {
    pub connected: Option<u64>,
    pub wrote: bool,
    pub full: u64,
    pub away: u64,
    pub again: Option<Nanos>,
}

impl Cable {
    pub fn new(life: u64, threads: Threads) -> Cable {
        Cable { life, wake: None, socket: None, threads, ring: VecDeque::new(), again: 0, out: None }
    }

    /// The thread of the sound puts a piece into the ring. Says whether there was room.
    pub fn give(&mut self, piece: Piece) -> bool {
        let room = self.ring.len() < RING;
        if room {
            self.ring.push_back(piece);
        }
        room
    }

    /// A piece that was begun isn't out yet.
    pub fn is_stuck(&self) -> bool {
        self.out.is_some()
    }

    /// The thread looks once a millisecond. Nothing happens in most of its rounds, and those are left out here.
    pub fn looks_soon(&mut self, now: Nanos) -> Option<(Nanos, u64)> {
        let part = self.threads.dice().unit();
        let when = self.threads.wakes(now + (LOOKS as f64 * part) as Nanos);
        self.plan(when).map(|when| (when, self.life))
    }

    fn plan(&mut self, when: Nanos) -> Option<Nanos> {
        let sooner = self.wake.is_none_or(|wake| when < wake);
        if sooner {
            self.wake = Some(when);
        }
        sooner.then_some(when)
    }

    /// `Sender::turn`. `open` says whether a mixer can be found.
    pub fn turn(&mut self, now: Nanos, open: bool, pipes: &mut Pipes) -> Turned {
        let mut did = Turned::default();
        self.wake = None;
        if self.socket.is_none() && now >= self.again {
            self.again = now + AGAIN;
            if open {
                self.socket = Some(pipes.open());
                did.connected = self.socket;
                self.out = Some(Parcel { piece: None, bytes: HELLO, written: 0, read: 0 });
            }
        }
        self.push(pipes, &mut did);
        while let Some(piece) = self.ring.pop_front() {
            if self.socket.is_none() {
                did.away += 1;
            } else if self.out.is_some() {
                did.full += 1;
            } else {
                self.out = Some(Parcel { piece: Some(piece), bytes: BYTES, written: 0, read: 0 });
                self.push(pipes, &mut did);
            }
        }
        if self.socket.is_none() || self.out.is_some() {
            let next = if self.socket.is_none() { self.again.max(now + LOOKS) } else { now + LOOKS };
            let when = self.threads.wakes(next);
            did.again = self.plan(when);
        }
        did
    }

    fn push(&mut self, pipes: &mut Pipes, did: &mut Turned) {
        let Some(socket) = self.socket.filter(|_| self.out.is_some()) else { return };
        match pipes.write(socket, &mut self.out) {
            Some(some) => did.wrote |= some,
            None => {
                did.away += u64::from(self.out.as_ref().is_some_and(|out| out.bytes == BYTES));
                (self.socket, self.out) = (None, None);
            }
        }
    }
}

/// The mixer's end.
#[derive(Debug, Default)]
pub struct Reader {
    /// Connections in their order. It reads the first one until its end.
    pub waiting: VecDeque<u64>,
    /// Its thread is about to look.
    pub awake: bool,
    /// What it has read and not given to the mixer yet, and when it was there.
    pub has: Option<(Piece, Nanos)>,
}

#[derive(Debug)]
pub enum Read {
    /// It has to wait.
    Nothing,
    Hello,
    Piece(Piece),
    End,
}

impl Reader {
    pub fn read(&mut self, pipes: &mut Pipes) -> Read {
        let Some(id) = self.waiting.front().copied() else { return Read::Nothing };
        let Some(pipe) = pipes.pipes.get_mut(&id) else {
            self.waiting.pop_front();
            return Read::End;
        };
        if let Some(first) = pipe.parcels.front_mut() {
            pipe.used -= first.written - first.read;
            first.read = first.written;
            if first.read == first.bytes {
                let parcel = pipe.parcels.pop_front();
                return parcel.and_then(|parcel| parcel.piece).map_or(Read::Hello, Read::Piece);
            }
        }
        if pipe.closed {
            pipes.pipes.remove(&id);
            self.waiting.pop_front();
            return Read::End;
        }
        Read::Nothing
    }
}
