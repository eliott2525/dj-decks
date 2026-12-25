//! What all threads share: the news that waits to be taken, and which source and which track still count. Its lock is
//! never held while something is read, so nobody ever waits for a stick here.

use crate::{Step, Ticket, Told};
use deck_catalogue::News;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Other reading waits this long at most for the track that was chosen last.
const FIRST: Duration = Duration::from_secs(2);

#[derive(Default)]
struct State {
    told: Vec<Told>,
    source: u64,
    /// The song that was chosen last, and the last one that could be opened.
    newest: Ticket,
    opened: Ticket,
    /// Since when the newest one is being read.
    reading: Option<Instant>,
}

pub struct Shared {
    state: Mutex<State>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub fn new(wake: Box<dyn Fn() + Send + Sync>) -> Shared {
        Shared { state: Mutex::default(), wake }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn take(&self) -> Vec<Told> {
        std::mem::take(&mut self.state().told)
    }

    pub fn is_empty(&self) -> bool {
        self.state().told.is_empty()
    }

    /// From now on, only this source is told about.
    pub fn another_source(&self, source: u64, news: [News; 2]) {
        let mut state = self.state();
        state.source = source;
        state.told.retain(|told| matches!(told, Told::Load { .. }));
        state.told.extend(news.map(Told::News));
        drop(state);
        (self.wake)();
    }

    /// `false` when nobody wants to hear about this source any more.
    pub fn news(&self, source: u64, news: News) -> bool {
        let mut state = self.state();
        if state.source != source {
            return false;
        }
        state.told.push(Told::News(news));
        drop(state);
        (self.wake)();
        true
    }

    pub fn want(&self, ticket: Ticket) {
        let mut state = self.state();
        state.newest = ticket;
        state.reading = Some(Instant::now());
    }

    /// The newest choice counts. The track before it goes on until the newest one can be on the deck, because it is
    /// still there, and stays there when the newest one can't be played.
    pub fn wanted(&self, ticket: Ticket) -> bool {
        let state = self.state();
        state.opened == ticket || state.newest == ticket
    }

    /// Another one was chosen after this one.
    pub fn is_followed(&self, ticket: Ticket) -> bool {
        self.state().newest != ticket
    }

    /// `false` when this track isn't wanted any more.
    pub fn step(&self, ticket: Ticket, step: Step) -> bool {
        let mut state = self.state();
        let begins = matches!(step, Step::Open(_) | Step::Refused { .. });
        if state.newest != ticket && (begins || state.opened != ticket) {
            return false;
        }
        if matches!(step, Step::Refused { .. }) {
            state.reading = None;
        }
        if matches!(step, Step::Open(_)) {
            state.opened = ticket;
        }
        state.told.push(Told::Load { ticket, step });
        drop(state);
        (self.wake)();
        true
    }

    pub fn refuse(&self, ticket: Ticket, why: String) {
        self.step(ticket, Step::Refused { why });
    }

    /// Nothing more of this track's file is read.
    pub fn was_read(&self, ticket: Ticket) {
        let mut state = self.state();
        if state.newest == ticket {
            state.reading = None;
        }
    }

    /// A stick reads one thing after the other. So the covers and small waveforms of the lists, and the tags of a folder,
    /// wait while a track is being read.
    pub fn track_first(&self) {
        while self.state().reading.is_some_and(|since| since.elapsed() < FIRST) {
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    pub fn end(&self) {
        let mut state = self.state();
        *state = State { source: u64::MAX, newest: Ticket::MAX, opened: Ticket::MAX, ..State::default() };
    }
}

/// Starts a thread. When the computer has no more of them, the work isn't done.
pub fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().name(name.into()).spawn(work).is_ok()
}

/// A mistake in the code that reads a file must cost no more than this file (rule P5).
pub fn guarded<T>(work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
}
