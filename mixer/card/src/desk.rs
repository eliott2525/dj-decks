//! The two ways to run a [`Worker`]: in calculated time, or in a thread of its own next to a real card.

use crate::card::Card;
use crate::worker::{Event, Link, Worker};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::thread::JoinHandle;
use std::time::Duration;

#[allow(clippy::large_enum_variant)]
pub enum Next {
    Event(Event),
    /// Nothing has come within the patience.
    Nothing,
    /// The worker has ended.
    Ended,
}

/// When it goes, also because of a panic, every sound falls first, and the card gets silence.
pub trait Desk {
    fn link(&self) -> &Link;
    fn next(&mut self, patience: Duration) -> Next;
}

/// Everything in one thread. Time passes only while somebody waits for an event.
pub struct Calculated {
    link: Link,
    worker: Worker,
}

impl Calculated {
    pub fn new(card: Box<dyn Card>, stop: Arc<AtomicBool>) -> Self {
        let (worker, link) = Worker::new(card, stop);
        Self { link, worker }
    }
}

impl Desk for Calculated {
    fn link(&self) -> &Link {
        &self.link
    }

    fn next(&mut self, _: Duration) -> Next {
        loop {
            if let Ok(event) = self.link.events.try_recv() {
                return Next::Event(event);
            }
            if !self.worker.step() {
                return Next::Ended;
            }
        }
    }
}

impl Drop for Calculated {
    fn drop(&mut self) {
        self.link.stop.store(true, Ordering::Release);
        while self.worker.step() {}
    }
}

/// The worker has a thread of its own, and waits only for the card.
pub struct Threaded {
    link: Link,
    thread: Option<JoinHandle<()>>,
}

impl Threaded {
    /// `first` runs in the new thread, before the first block. There it can ask the system to be served first.
    pub fn new(card: Box<dyn Card>, stop: Arc<AtomicBool>, first: fn()) -> std::io::Result<Self> {
        let (mut worker, link) = Worker::new(card, stop);
        let run = move || {
            first();
            while worker.step() {}
        };
        let thread = std::thread::Builder::new().name("card".into()).spawn(run)?;
        Ok(Self { link, thread: Some(thread) })
    }
}

impl Desk for Threaded {
    fn link(&self) -> &Link {
        &self.link
    }

    fn next(&mut self, patience: Duration) -> Next {
        match self.link.events.recv_timeout(patience) {
            Ok(event) => Next::Event(event),
            Err(RecvTimeoutError::Timeout) => Next::Nothing,
            Err(RecvTimeoutError::Disconnected) => Next::Ended,
        }
    }
}

impl Drop for Threaded {
    fn drop(&mut self) {
        self.link.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            // When it has panicked, the card is closed already.
            let _ = thread.join();
        }
    }
}
