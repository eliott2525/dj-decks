//! The player without a stick. Several of its threads can ask at once: they get their turn in the order in which they
//! came, so a long song never keeps the small questions out.

use crate::words::{self, Answer, Ask, Here, LONGEST_ANSWER, No, PIECE, VERSION, What, Which};
use std::io::{self, ErrorKind, Read};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A line on which nothing comes for this long is lost. The screen gives a stick the same time.
pub const PATIENCE: Duration = Duration::from_secs(1);
/// And one that needs longer than this for a whole answer is too slow for music: 256 KB are less than 2 seconds of a WAV.
pub const WHOLE: Duration = Duration::from_secs(5);

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// No line, or it was lost just now. With a new one, the same question can be asked again.
    Line(String),
    /// The other player has answered, and says no. Asking again doesn't help.
    No(No),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Line(why) => write!(f, "the other player can't be reached: {why}"),
            Problem::No(no) => no.fmt(f),
        }
    }
}

impl std::error::Error for Problem {}

#[derive(Default)]
struct State {
    line: Option<UnixStream>,
    /// How many lines there were so far.
    plugs: u64,
    /// The next number for somebody who asks, and the one whose turn it is.
    next: u64,
    now: u64,
}

#[derive(Default)]
pub struct Guest {
    state: Mutex<State>,
    changed: Condvar,
}

/// The turn of one thread. It ends with this, also when something breaks in it.
struct Turn<'a>(&'a Guest);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.state().now += 1;
        self.0.changed.notify_all();
    }
}

impl Guest {
    pub fn new() -> Guest {
        Guest::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Uses this line from now on. It never waits for a question that hangs on the old one.
    pub fn plug(&self, line: UnixStream) -> io::Result<()> {
        line.set_read_timeout(Some(PATIENCE))?;
        line.set_write_timeout(Some(PATIENCE))?;
        let mut state = self.state();
        if let Some(old) = state.line.replace(line) {
            // Whoever still waits for an answer on it hears at once that none comes. It fails when it is closed already.
            let _ = old.shutdown(Shutdown::Both);
        }
        state.plugs += 1;
        drop(state);
        self.changed.notify_all();
        Ok(())
    }

    /// How many lines there were so far. See [`Guest::wait`].
    pub fn plugs(&self) -> u64 {
        self.state().plugs
    }

    /// Waits at most this long for another line than the one with this number, and gives the number of the present one.
    pub fn wait(&self, before: u64, most: Duration) -> u64 {
        let state = self.state();
        let same = |state: &mut State| state.plugs == before;
        self.changed.wait_timeout_while(state, most, same).unwrap_or_else(PoisonError::into_inner).0.plugs
    }

    fn ask(&self, ask: &Ask) -> Result<Answer, Problem> {
        let mut state = self.state();
        let number = state.next;
        state.next += 1;
        while state.now != number {
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        let turn = Turn(self);
        let (line, plugs) = (state.line.as_ref().map(UnixStream::try_clone), state.plugs);
        // Nobody else may wait for the answer, and `plug` least of all.
        drop(state);
        let mut line = match line {
            None => return Err(Problem::Line("no cable is in".into())),
            Some(line) => line.map_err(|err| Problem::Line(err.to_string()))?,
        };
        let answer = exchange(&mut line, ask).map_err(|err| {
            let mut state = self.state();
            if state.plugs == plugs {
                state.line = None;
            }
            Problem::Line(match err.kind() {
                ErrorKind::WouldBlock | ErrorKind::TimedOut => "it doesn't answer".into(),
                ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset => {
                    "the connection was closed".into()
                }
                _ => err.to_string(),
            })
        })?;
        drop(turn);
        match answer {
            Answer::No(no) => Err(Problem::No(no)),
            answer => Ok(answer),
        }
    }

    /// The stick that is in the other player. `None` when none is in.
    pub fn look(&self) -> Result<Option<Here>, Problem> {
        match self.ask(&Ask::Look { version: VERSION })? {
            Answer::Here(here) => Ok(here),
            _ => Err(strange()),
        }
    }

    pub fn files(&self, which: Which) -> Result<Vec<(String, u64)>, Problem> {
        match self.ask(&Ask::Files(which))? {
            Answer::Files(files) => Ok(files),
            _ => Err(strange()),
        }
    }

    pub fn length(&self, which: Which, what: &What) -> Result<u64, Problem> {
        match self.ask(&Ask::Length(which, what.clone()))? {
            Answer::Length(length) => Ok(length),
            _ => Err(strange()),
        }
    }

    /// Reads from this place on, at most [`PIECE`] bytes, and says how many. 0 is the end of the file.
    pub fn read(&self, which: Which, what: &What, place: u64, to: &mut [u8]) -> Result<usize, Problem> {
        let count = to.len().min(PIECE);
        match self.ask(&Ask::Read { which, what: what.clone(), place, count: count as u32 })? {
            Answer::Bytes(bytes) if bytes.len() <= count => {
                to[..bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len())
            }
            _ => Err(strange()),
        }
    }

    /// All of a small file. One with more than `most` bytes is refused.
    pub fn whole(&self, which: Which, what: &What, most: u64) -> Result<Vec<u8>, Problem> {
        let length = self.length(which, what)?;
        if length > most {
            return Err(Problem::No(No::Unreadable("it is too long".into())));
        }
        let mut all = vec![0; length as usize];
        let mut at = 0;
        while at < all.len() {
            match self.read(which, what, at as u64, &mut all[at..])? {
                0 => return Err(Problem::No(No::Unreadable("it became shorter".into()))),
                more => at += more,
            }
        }
        Ok(all)
    }

    /// Whether the music of this song is the file that the Mac wrote. `None`: ask again in a moment.
    pub fn check(&self, which: Which, song: [u8; 16]) -> Result<Option<bool>, Problem> {
        match self.ask(&Ask::Check(which, song))? {
            Answer::Checked(same) => Ok(same),
            _ => Err(strange()),
        }
    }
}

/// An answer to another question.
fn strange() -> Problem {
    Problem::No(No::Strange)
}

fn exchange(line: &mut UnixStream, ask: &Ask) -> io::Result<Answer> {
    words::send(line, &ask.to_bytes())?;
    let end = Instant::now() + WHOLE;
    let answer = words::receive(LONGEST_ANSWER, |to| fill(line, to, end))?;
    Answer::from_bytes(&answer).ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "it said something strange"))
}

/// Like `read_exact`, but not longer than until `end`, however little comes at a time.
fn fill(line: &mut UnixStream, to: &mut [u8], end: Instant) -> io::Result<()> {
    let mut at = 0;
    while at < to.len() {
        match line.read(&mut to[at..]) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(more) => at += more,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
        if at < to.len() && Instant::now() >= end {
            return Err(ErrorKind::TimedOut.into());
        }
    }
    Ok(())
}
