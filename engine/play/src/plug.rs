//! The way to the mixer, which is a program of its own. Only sound goes through it, and only in one direction.
//!
//! The thread of the sound puts each block into a ring and goes on. Another thread takes it out and offers it to the
//! system, which refuses what has no room. So nothing that the mixer does, or doesn't do, can hold the deck up: what the
//! mixer doesn't take is thrown away, and the track runs on.
//!
//! What goes over the way is in `mixer/program/src/wire.rs`, which reads it.

use crate::os::{self, Socket};
use deck_core::{Frame, SILENCE};
use deck_live::Nanos;
use rtrb::{Consumer, Producer, RingBuffer};
use serde_json::{Value, json};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// Each connection begins with this, then the rate and the longest block, as two numbers of 32 bits.
const HELLO: &[u8; 8] = b"DECKS 1\n";
/// How often it looks for a mixer that isn't there.
const AGAIN: Nanos = 50_000_000;
/// How often it looks for a new block. The thread of the sound doesn't wake it, because that would ask the system.
const TURN: Duration = Duration::from_millis(1);

/// One block in the ring: the number of its first frame, counted since the player started, and how many it has.
#[derive(Debug, Clone, Copy)]
struct Block {
    number: u64,
    count: usize,
}

/// How many blocks went where.
#[derive(Debug, Default)]
struct Counts {
    connections: AtomicU64,
    sent: AtomicU64,
    /// The mixer was there and didn't read, so there was no room.
    full: AtomicU64,
    /// No mixer was there, or it went away in the middle of the block.
    away: AtomicU64,
    /// The thread that sends was too late.
    no_room: AtomicU64,
}

impl Counts {
    fn add(count: &AtomicU64) {
        count.fetch_add(1, Ordering::Relaxed);
    }
}

/// The end that the thread of the sound holds.
#[derive(Debug)]
pub struct Plug {
    frames: Producer<Frame>,
    blocks: Producer<Block>,
    made: u64,
    counts: Arc<Counts>,
}

impl Plug {
    /// Takes a block that was just made. It never waits, reserves no memory and asks the system nothing.
    pub fn give(&mut self, sound: &[Frame]) {
        let block = Block { number: self.made, count: sound.len() };
        self.made += sound.len() as u64;
        // Whole blocks only. The other end never finds a block without all of its frames.
        if self.frames.slots() < sound.len() || self.blocks.slots() == 0 {
            Counts::add(&self.counts.no_room);
            return;
        }
        let _ = self.frames.push_partial_slice(sound);
        let _ = self.blocks.push(block);
    }
}

/// The other end of the ring, and the connection to the mixer when there is one.
struct Sender {
    frames: Consumer<Frame>,
    blocks: Consumer<Block>,
    counts: Arc<Counts>,
    to: PathBuf,
    rate: u32,
    longest: u32,
    socket: Option<Socket>,
    /// When it looks for the mixer again.
    again: Nanos,
    /// What goes out now, and how much of it the system has taken.
    bytes: Vec<u8>,
    taken: usize,
    /// Those bytes are a block, and not the first words of a connection.
    is_block: bool,
    sound: Vec<Frame>,
}

impl Sender {
    /// Sends what it can, and never waits for the mixer.
    fn turn(&mut self, now: Nanos) {
        if self.socket.is_none() && now >= self.again {
            self.again = now + AGAIN;
            self.connect();
        }
        self.push();
        while let Ok(block) = self.blocks.pop() {
            let (sound, _) = self.frames.pop_partial_slice(&mut self.sound[..block.count]);
            if self.socket.is_none() {
                Counts::add(&self.counts.away);
            } else if self.taken < self.bytes.len() {
                // The one before isn't out yet. A block is only begun when it can follow a whole one.
                Counts::add(&self.counts.full);
            } else {
                self.bytes.clear();
                self.bytes.extend_from_slice(&block.number.to_le_bytes());
                self.bytes.extend_from_slice(&(sound.len() as u64).to_le_bytes());
                for sample in sound.as_flattened() {
                    self.bytes.extend_from_slice(&sample.to_le_bytes());
                }
                (self.taken, self.is_block) = (0, true);
                self.push();
            }
        }
    }

    fn connect(&mut self) {
        // Room for about 40 ms, and for four blocks at least. A mixer that was frozen then finds little old sound.
        let frames = (self.rate / 25).max(self.longest * 4);
        let Ok(socket) = os::connect(&self.to, frames as usize * size_of::<Frame>()) else { return };
        self.socket = Some(socket);
        Counts::add(&self.counts.connections);
        self.bytes.clear();
        self.bytes.extend_from_slice(HELLO);
        self.bytes.extend_from_slice(&self.rate.to_le_bytes());
        self.bytes.extend_from_slice(&self.longest.to_le_bytes());
        (self.taken, self.is_block) = (0, false);
    }

    /// Offers the system what isn't out yet.
    fn push(&mut self) {
        while self.taken < self.bytes.len() {
            let Some(socket) = &mut self.socket else { return };
            match socket.write(&self.bytes[self.taken..]) {
                Ok(count @ 1..) => self.taken += count,
                Err(err) if err.kind() == ErrorKind::WouldBlock => return,
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                // The mixer is gone. The rest of this block goes nowhere: the next connection begins with a whole one.
                Ok(0) | Err(_) => {
                    if self.is_block {
                        Counts::add(&self.counts.away);
                    }
                    self.bytes.clear();
                    (self.socket, self.taken, self.is_block) = (None, 0, false);
                    return;
                }
            }
        }
        if std::mem::take(&mut self.is_block) {
            Counts::add(&self.counts.sent);
        }
    }
}

/// The thread that sends.
pub struct Cable {
    thread: JoinHandle<()>,
    over: Arc<AtomicBool>,
    counts: Arc<Counts>,
}

/// Both ends of the way to the mixer that listens at `to`. It needs no mixer to start. `longest` is the longest block.
fn ends(to: &Path, rate: u32, longest: u32) -> (Plug, Sender) {
    // A tenth of a second for a thread that comes late.
    let room = (rate / 10).max(longest * 4) as usize;
    let (frames_in, frames) = RingBuffer::new(room);
    // Blocks can be shorter, but no card makes them that short.
    let (blocks_in, blocks) = RingBuffer::new(room / longest as usize * 4);
    let counts = Arc::new(Counts::default());
    let plug = Plug { frames: frames_in, blocks: blocks_in, made: 0, counts: Arc::clone(&counts) };
    let sender = Sender {
        frames,
        blocks,
        counts,
        to: to.to_path_buf(),
        rate,
        longest,
        socket: None,
        again: 0,
        bytes: Vec::new(),
        taken: 0,
        is_block: false,
        sound: vec![SILENCE; longest as usize],
    };
    (plug, sender)
}

impl Cable {
    /// `priority` is the one of the sound. This thread asks for the next one below.
    pub fn start(to: &Path, rate: u32, longest: u32, priority: u32) -> (Plug, Cable) {
        let (plug, mut sender) = ends(to, rate, longest);
        let (counts, over) = (Arc::clone(&sender.counts), Arc::new(AtomicBool::new(false)));
        let done = Arc::clone(&over);
        let thread = std::thread::spawn(move || {
            if priority > 1 {
                os::ask_priority(priority - 1);
            }
            loop {
                let last = done.load(Ordering::Acquire);
                sender.turn(os::now());
                if last {
                    return;
                }
                std::thread::sleep(TURN);
            }
        });
        (plug, Cable { thread, over, counts })
    }

    /// Ends the connection. Says how many blocks the mixer got, and why it didn't get the others.
    pub fn finish(self) -> Value {
        self.over.store(true, Ordering::Release);
        let _ = self.thread.join();
        let of = |count: &AtomicU64| count.load(Ordering::Relaxed);
        let c = &self.counts;
        json!({
            "connections": of(&c.connections), "sent": of(&c.sent), "full": of(&c.full), "away": of(&c.away),
            "no_room": of(&c.no_room),
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::{UnixListener, UnixStream};

    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    const BYTES: usize = 16 + BLOCK * 8;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Place {
            let folder = std::env::temp_dir().join(format!("plug-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir(&folder).unwrap();
            Place(folder)
        }

        fn socket(&self) -> PathBuf {
            self.0.join("a")
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Block `k`, whose frames say their own number.
    fn block(k: u64) -> Vec<Frame> {
        (0..BLOCK as u64).map(|i| [(k * BLOCK as u64 + i) as f32, k as f32]).collect()
    }

    fn hello(stream: &mut UnixStream) {
        let mut bytes = [0; 16];
        stream.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes[..8], HELLO);
        assert_eq!(bytes[8..12], RATE.to_le_bytes());
        assert_eq!(bytes[12..], (BLOCK as u32).to_le_bytes());
    }

    /// The number of a block, when all of its frames are right.
    fn number(bytes: &[u8]) -> u64 {
        let first = u64::from_le_bytes(bytes[..8].try_into().unwrap());
        assert_eq!(bytes[8..16], (BLOCK as u64).to_le_bytes());
        let k = first / BLOCK as u64;
        let right: Vec<u8> = block(k).as_flattened().iter().flat_map(|x| x.to_le_bytes()).collect();
        assert!(first.is_multiple_of(BLOCK as u64) && bytes[16..] == right, "block {k} is damaged");
        k
    }

    #[test]
    fn every_block_arrives_once_and_in_order() {
        let place = Place::new("order");
        let listener = UnixListener::bind(place.socket()).unwrap();
        let (mut plug, mut sender) = ends(&place.socket(), RATE, BLOCK as u32);
        sender.turn(0);
        let (mut mixer, _) = listener.accept().unwrap();
        hello(&mut mixer);
        for k in 0..500 {
            plug.give(&block(k));
            sender.turn(0);
            let mut bytes = vec![0; BYTES];
            mixer.read_exact(&mut bytes).unwrap();
            assert_eq!(number(&bytes), k);
        }
        assert_eq!(sender.counts.sent.load(Ordering::Relaxed), 500);
    }

    #[test]
    fn a_mixer_that_never_reads_holds_nothing_up_and_gets_only_whole_blocks() {
        let place = Place::new("frozen");
        let listener = UnixListener::bind(place.socket()).unwrap();
        let (mut plug, mut sender) = ends(&place.socket(), RATE, BLOCK as u32);
        // Nobody even accepts the connection, as with a mixer that is frozen.
        let begun = os::now();
        for k in 0..2000 {
            plug.give(&block(k));
            sender.turn(0);
        }
        assert!(os::now() - begun < 2_000_000_000, "it waited");
        let counts = &sender.counts;
        let (sent, full) = (counts.sent.load(Ordering::Relaxed), counts.full.load(Ordering::Relaxed));
        assert_eq!((counts.away.load(Ordering::Relaxed), counts.no_room.load(Ordering::Relaxed)), (0, 0));
        // One can be on its way: taken, and not all out.
        assert!((1999..=2000).contains(&(sent + full)), "{sent} sent, {full} without room");
        assert!((4..=40).contains(&sent), "the pipe held {sent} blocks");

        // It reads again. What it finds are whole blocks, first the old ones and then the new ones.
        let (mut mixer, _) = listener.accept().unwrap();
        hello(&mut mixer);
        mixer.set_nonblocking(true).unwrap();
        let (mut bytes, mut some) = (Vec::new(), [0; 65_536]);
        for k in 2000..2100 {
            while let Ok(count @ 1..) = mixer.read(&mut some) {
                bytes.extend_from_slice(&some[..count]);
            }
            sender.turn(0);
            plug.give(&block(k));
            sender.turn(0);
        }
        while let Ok(count @ 1..) = mixer.read(&mut some) {
            bytes.extend_from_slice(&some[..count]);
        }
        let numbers: Vec<u64> = bytes.as_chunks::<BYTES>().0.iter().map(|one| number(one)).collect();
        assert_eq!(bytes.len() % BYTES, 0);
        assert!(numbers.is_sorted_by(|a, b| a < b), "{numbers:?}");
        assert!(numbers.ends_with(&(2001..2100).collect::<Vec<_>>()), "{numbers:?}");
    }

    #[test]
    fn a_mixer_that_goes_away_and_comes_back_gets_the_newest_block_first() {
        let place = Place::new("back");
        let (mut plug, mut sender) = ends(&place.socket(), RATE, BLOCK as u32);
        // There is no mixer yet.
        for k in 0..10 {
            plug.give(&block(k));
            sender.turn(0);
        }
        for round in 1..=3_u64 {
            let _ = std::fs::remove_file(place.socket());
            let listener = UnixListener::bind(place.socket()).unwrap();
            // Not before it is time to look again.
            sender.turn(sender.again - 1);
            assert!(sender.socket.is_none());
            sender.turn(sender.again);
            let (mut mixer, _) = listener.accept().unwrap();
            hello(&mut mixer);
            for k in 0..5 {
                plug.give(&block(round * 100 + k));
                sender.turn(0);
            }
            let mut bytes = vec![0; BYTES * 5];
            mixer.read_exact(&mut bytes).unwrap();
            // The numbers go on counting while nobody is there.
            let first = u64::from_le_bytes(bytes[..8].try_into().unwrap());
            assert_eq!(first, (10 + (round - 1) * 15) * BLOCK as u64);
            drop((mixer, listener));
            for k in 0..10 {
                plug.give(&block(k));
                sender.turn(0);
            }
            assert!(sender.socket.is_none(), "it noticed");
        }
        let counts = &sender.counts;
        assert_eq!(counts.connections.load(Ordering::Relaxed), 3);
        assert_eq!((counts.sent.load(Ordering::Relaxed), counts.away.load(Ordering::Relaxed)), (15, 40));
    }

    #[test]
    fn a_thread_that_comes_late_leaves_out_whole_blocks() {
        let place = Place::new("late");
        let (mut plug, mut sender) = ends(&place.socket(), RATE, BLOCK as u32);
        for k in 0..100 {
            plug.give(&block(k));
        }
        // There is room for a tenth of a second.
        assert_eq!(plug.counts.no_room.load(Ordering::Relaxed), 100 - 18);
        sender.turn(0);
        assert_eq!(sender.counts.away.load(Ordering::Relaxed), 18);
        assert_eq!(sender.frames.slots(), 0);
    }

    #[test]
    fn it_ends_soon_also_when_the_mixer_is_frozen() {
        let place = Place::new("end");
        let _listener = UnixListener::bind(place.socket()).unwrap();
        let (mut plug, cable) = Cable::start(&place.socket(), RATE, BLOCK as u32, 0);
        for k in 0..100 {
            plug.give(&block(k));
            std::thread::sleep(Duration::from_millis(1));
        }
        let begun = os::now();
        let counts = cable.finish();
        assert!(os::now() - begun < 1_000_000_000);
        assert_eq!(counts["connections"], 1);
        assert!(counts["full"].as_u64() > Some(20), "{counts}");
    }
}
