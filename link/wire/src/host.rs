//! The player with the stick. It answers on a thread of its own, so a slow guest or a dead line holds up nothing else.

use crate::words::{self, Answer, Ask, Here, LONGEST_ASK, No, PIECE, VERSION, What, Which};
use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// What a host lends. All of it only reads.
///
/// Each call says for which stick it is meant. When another one is in, the answer is [`No::OtherStick`], and never the
/// bytes of that one.
///
/// None of them may take as long as [`PATIENCE`](crate::PATIENCE), or the guest thinks that the line is dead. What takes
/// longer is done on another thread, and the answer is [`No::Reading`] or `None` until then.
pub trait Shelf: Send + Sync + 'static {
    /// The stick that is in now, or `None` without one.
    fn here(&self) -> Result<Option<Here>, No>;
    /// The files of the library, with their lengths.
    fn files(&self, which: Which) -> Result<Vec<(String, u64)>, No>;
    fn length(&self, which: Which, what: &What) -> Result<u64, No>;
    /// `count` is at most [`PIECE`]. Fewer bytes only at the end of the file.
    fn read(&self, which: Which, what: &What, place: u64, count: usize) -> Result<Vec<u8>, No>;
    /// Whether the music is the file that the Mac wrote, or `None` as long as nobody knows.
    fn check(&self, which: Which, song: [u8; 16]) -> Result<Option<bool>, No>;
}

pub struct Host<S> {
    shelf: Arc<S>,
    line: Mutex<Option<UnixStream>>,
    /// Questions that were answered, on all lines.
    answered: Arc<AtomicU64>,
}

impl<S: Shelf> Host<S> {
    pub fn new(shelf: Arc<S>) -> Host<S> {
        Host { shelf, line: Mutex::default(), answered: Arc::default() }
    }

    /// Answers on this line from now on. The one before it ends, also when it hangs.
    pub fn plug(&self, line: UnixStream) -> io::Result<()> {
        let own = line.try_clone()?;
        let (shelf, answered) = (self.shelf.clone(), self.answered.clone());
        std::thread::Builder::new().name("deck-wire-host".into()).spawn(move || serve(line, &*shelf, &answered))?;
        let mut now = self.line.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = now.replace(own) {
            // It fails when the other side has closed it already.
            let _ = old.shutdown(Shutdown::Both);
        }
        Ok(())
    }

    pub fn answered(&self) -> u64 {
        self.answered.load(Relaxed)
    }
}

impl<S> Drop for Host<S> {
    fn drop(&mut self) {
        if let Some(line) = self.line.get_mut().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = line.shutdown(Shutdown::Both);
        }
    }
}

/// Answers until the line ends. A message that is too long ends it too: nobody knows where the next one would begin.
fn serve(mut line: UnixStream, shelf: &impl Shelf, answered: &AtomicU64) {
    while let Ok(message) = words::receive_whole(&mut line, LONGEST_ASK) {
        let answer = match Ask::from_bytes(&message) {
            Some(ask) => answer(shelf, ask).unwrap_or_else(Answer::No),
            None => Answer::No(No::Strange),
        };
        if words::send(&mut line, &answer.to_bytes()).is_err() {
            break;
        }
        answered.fetch_add(1, Relaxed);
    }
    // The host holds this line a second time, so it isn't closed by forgetting it here. The guest must hear it at once.
    let _ = line.shutdown(Shutdown::Both);
}

fn answer(shelf: &impl Shelf, ask: Ask) -> Result<Answer, No> {
    Ok(match ask {
        Ask::Look { version } if version != VERSION => return Err(No::Version),
        Ask::Look { .. } => Answer::Here(shelf.here()?),
        Ask::Files(which) => Answer::Files(shelf.files(which)?),
        Ask::Length(which, what) => Answer::Length(shelf.length(which, &what)?),
        Ask::Read { count, .. } if count as usize > PIECE => return Err(No::Strange),
        Ask::Read { which, what, place, count } => Answer::Bytes(shelf.read(which, &what, place, count as usize)?),
        Ask::Check(which, song) => Answer::Checked(shelf.check(which, song)?),
    })
}
