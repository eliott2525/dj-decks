//! The thread that receives one player. It may wait, because nobody waits for it.

use crate::clock::Clock;
use crate::say;
use mixer_program::receive::Receiver;
use mixer_program::tape::{BEGINS, ENDS, LOST, Tape};
use mixer_program::wire;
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
    pub receiver: Receiver,
    /// Frames that the reserve had no room for.
    pub lost: Arc<AtomicU64>,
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
            self.keep(number, ENDS);
            self.receiver.end();
            self.line.set(None);
            // A player that ends or crashes needs no word here: the mixer says itself that nothing comes any more.
            if why.kind() != ErrorKind::UnexpectedEof && why.kind() != ErrorKind::ConnectionReset {
                say(&format!("Player {} was refused: {why}.", self.name));
            }
        }
    }

    /// Something that a recorded evening needs besides the pieces.
    fn keep(&self, connection: u64, what: u64) {
        if let Some(tape) = &self.tape {
            tape.numbers([connection, what, 0, self.clock.now()], &[]);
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
        self.keep(connection, BEGINS + u64::from(hello.rate));
        if let Err(why) = self.receiver.begin(hello.rate) {
            // The mixer shows it as refused for as long as this connection lasts.
            say(&format!("Player {} can't be heard: {why}.", self.name));
        }
        let (mut bytes, mut sound) = (Vec::new(), Vec::new());
        loop {
            let number = match wire::piece(from, hello.longest, &mut bytes, &mut sound) {
                Ok(number) => number,
                Err(why) => return why,
            };
            let now = self.clock.now();
            if self.receiver.piece(number, &sound, now) {
                self.line.jumps.fetch_add(1, Ordering::Relaxed);
            }
            let lost = self.receiver.lost();
            if self.lost.swap(lost, Ordering::Relaxed) != lost {
                self.keep(connection, LOST);
            }
            if let Some(tape) = &self.tape {
                tape.write([connection, number, sound.len() as u64, now], sound.as_flattened());
            }
        }
    }
}
