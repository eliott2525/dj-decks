//! The thread that receives one player. It may wait, because nobody waits for it.

use crate::clock::Clock;
use crate::tape::Tape;
use crate::wire;
use mixer_live::Feed;
use std::io::{ErrorKind, Read};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// What others may know about a connection, and do with it.
#[derive(Debug, Default)]
pub struct Line {
    pub connections: AtomicU64,
    /// How often pieces were missing in between.
    pub jumps: AtomicU64,
    now: Mutex<Option<UnixStream>>,
}

impl Line {
    /// As when somebody pulls the cable: the connection ends, and the player isn't asked.
    pub fn pull(&self) {
        if let Some(stream) = self.now.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn set(&self, stream: Option<UnixStream>) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = stream;
    }
}

/// One player and its way into the mixer.
pub struct Input {
    pub name: char,
    pub feed: Feed,
    /// The longest piece that the reserve was made for.
    pub longest: usize,
    pub line: Arc<Line>,
    pub clock: Clock,
    pub tape: Option<Tape>,
}

impl Input {
    /// Takes one connection after the other, for as long as the program runs.
    pub fn listen(mut self, at: &UnixListener) {
        for stream in at.incoming() {
            // Without the second handle nobody could pull it, and that is all.
            let Ok(mut stream) = stream else { continue };
            let number = self.line.connections.fetch_add(1, Ordering::Relaxed) + 1;
            self.line.set(stream.try_clone().ok());
            let why = self.receive(&mut stream, number);
            self.feed.stop();
            self.line.set(None);
            // A player that ends or crashes needs no word here: the mixer says itself that nothing comes any more.
            if why.kind() != ErrorKind::UnexpectedEof && why.kind() != ErrorKind::ConnectionReset {
                println!("Player {} was refused: {why}.", self.name);
            }
        }
    }

    /// Until the connection ends. Gives the reason.
    fn receive(&mut self, from: &mut impl Read, connection: u64) -> std::io::Error {
        let refuse = |why: String| std::io::Error::new(ErrorKind::InvalidData, why);
        let hello = match wire::hello(from) {
            Ok(hello) => hello,
            Err(why) => return why,
        };
        if hello.longest > self.longest {
            return refuse(format!(
                "its pieces have up to {} frames, and this mixer was started for {}",
                hello.longest, self.longest
            ));
        }
        if let Err(why) = self.feed.start(hello.rate) {
            // The mixer shows it as refused for as long as this connection lasts.
            println!("Player {} can't be heard: {why}.", self.name);
        }
        let (mut bytes, mut sound, mut expected) = (Vec::new(), Vec::new(), None);
        loop {
            let number = match wire::piece(from, hello.longest, &mut bytes, &mut sound) {
                Ok(number) => number,
                Err(why) => return why,
            };
            let now = self.clock.now();
            if expected.is_some_and(|expected| expected != number) {
                // Pieces are missing. What comes now doesn't follow what was there, so the old sound ends first.
                self.line.jumps.fetch_add(1, Ordering::Relaxed);
                let _ = self.feed.start(hello.rate);
            }
            expected = Some(number.wrapping_add(sound.len() as u64));
            self.feed.push(&sound, now);
            if let Some(tape) = &self.tape {
                tape.write([connection, number, sound.len() as u64, now], sound.as_flattened());
            }
        }
    }
}
