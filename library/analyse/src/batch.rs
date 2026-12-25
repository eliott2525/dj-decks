//! Runs the missing analyses on many songs at once.
//!
//! Each worker thread takes one song, unpacks it once, and runs every missing analyser on it. Only the thread that
//! called [`run`] talks to the caller, so whoever saves the answers needs no locks.

use crate::load::{Loaded, Unpack, load, unpack};
use crate::{Analyser, Job, News, Pace};
use decks_types::AudioId;
use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Unpacked sound that may be in memory at the same time, in bytes. Seven songs of 6 minutes fit. A mix of 2 hours is
/// larger than this, so it waits until it is alone.
const MEMORY: u64 = 1 << 30;
/// Bytes for each frame of unpacked sound.
const FRAME: f64 = 8.0;
/// Most files have this many frames per second, or fewer. The others say so when they are opened.
const USUAL: f64 = 48_000.0;
/// How often somebody who waits looks whether it is over.
const LOOK: Duration = Duration::from_millis(20);

/// Works on these songs, `threads` at once, and tells everything on the thread that called it. It returns soon after
/// `stop` becomes true, or when `tell` gives an error: then it gives that error.
///
/// Songs begin in the order of the list. For each one that has [`News::Begun`], [`News::Ended`] comes last, also after
/// [`News::NotNow`]: then it is `true`. Only an error of `tell` ends everything without it.
pub fn run<E>(
    jobs: &[Job],
    analysers: &[&dyn Analyser],
    threads: usize,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News) -> Result<(), E>,
) -> Result<(), E> {
    let steady = Pace { songs: &|| usize::MAX, first: &Vec::new };
    run_at(jobs, analysers, threads, &steady, stop, tell)
}

/// The same at a pace that can change on the way (rule A12). There are never more than `threads` songs at once.
pub fn run_at<E>(
    jobs: &[Job],
    analysers: &[&dyn Analyser],
    threads: usize,
    pace: &Pace,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News) -> Result<(), E>,
) -> Result<(), E> {
    run_with(&unpack, jobs, analysers, threads, pace, stop, tell)
}

/// The same with another way to unpack, for the tests.
pub(crate) fn run_with<E>(
    unpack: &Unpack,
    jobs: &[Job],
    analysers: &[&dyn Analyser],
    threads: usize,
    pace: &Pace,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News) -> Result<(), E>,
) -> Result<(), E> {
    let over = AtomicBool::new(false);
    let halt = Halt { stop, over: &over };
    let gate = Gate::new(jobs.len(), pace);
    std::thread::scope(|scope| {
        // Whatever ends this block, also a panic of the caller, ends the workers.
        let _end = SetAtEnd(&over);
        let threads = threads.max(1).min(jobs.len());
        let (send, news) = sync_channel(threads);
        for _ in 0..threads {
            let (send, gate, halt) = (send.clone(), &gate, &halt);
            scope.spawn(move || {
                while let Some((job, place)) = gate.next(jobs, halt) {
                    // Nobody listens any more when saving has failed.
                    if work(job, place, unpack, analysers, halt, &send).is_none() {
                        return;
                    }
                }
            });
        }
        drop(send);
        loop {
            match news.recv_timeout(LOOK) {
                Ok(Message { news, heard }) => {
                    tell(news)?;
                    // The worker always waits for this.
                    heard.map(|heard| heard.send(()));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            // An analyser in the middle of its work only looks at `over`.
            halt.now();
        }
    })
}

struct Message {
    news: News,
    /// The worker goes on when it gets this.
    heard: Option<SyncSender<()>>,
}

struct SetAtEnd<'a>(&'a AtomicBool);

impl Drop for SetAtEnd<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Whether to stop: because somebody outside wants it, or because nobody listens any more.
pub(crate) struct Halt<'a> {
    pub stop: &'a AtomicBool,
    /// Becomes true soon after `stop`, and when an error ends the run.
    pub over: &'a AtomicBool,
}

impl Halt<'_> {
    pub fn now(&self) -> bool {
        if self.stop.load(Ordering::Relaxed) {
            self.over.store(true, Ordering::Relaxed);
        }
        self.over.load(Ordering::Relaxed)
    }
}

/// Works on one song. `None` when nobody listens any more.
fn work(
    job: &Job,
    mut place: Place,
    unpack: &Unpack,
    analysers: &[&dyn Analyser],
    halt: &Halt,
    news: &SyncSender<Message>,
) -> Option<()> {
    let tell = |news_: News| news.send(Message { news: news_, heard: None }).ok();
    let (heard, answered) = sync_channel(1);
    news.send(Message { news: News::Begun(job.id), heard: Some(heard) }).ok()?;
    answered.recv().ok()?;
    let finished = song(job, &mut place, unpack, analysers, halt, &tell)?;
    // First the end, and then the place. So nobody hears that the next song begins before this one has ended, and a song
    // that wants to be alone is so in the books of the caller too.
    tell(News::Ended(job.id, finished))?;
    drop(place);
    Some(())
}

/// Unpacks a song and runs what is missing. False when it was stopped.
fn song(
    job: &Job,
    place: &mut Place,
    unpack: &Unpack,
    analysers: &[&dyn Analyser],
    halt: &Halt,
    tell: &dyn Fn(News) -> Option<()>,
) -> Option<bool> {
    if halt.now() {
        return Some(false);
    }
    let track = match load(job, unpack, place, halt) {
        Loaded::Track(track, damage) => {
            tell(News::Unpacked(job.id, damage))?;
            track
        }
        Loaded::Broken(why) => {
            for &which in &job.missing {
                tell(News::Answer(job.id, which, Err(why.clone())))?;
            }
            return Some(true);
        }
        Loaded::NotNow(why) => {
            tell(News::NotNow(job.id, why))?;
            return Some(true);
        }
        Loaded::Stopped => return Some(false),
    };
    for &which in &job.missing {
        if !place.rest(halt) {
            return Some(false);
        }
        let result = catch_unwind(AssertUnwindSafe(|| analysers[which].run(&track, halt.over)))
            .unwrap_or_else(|panic| Err(format!("The analysis broke off: {}.", said(panic.as_ref()))));
        let result = match result {
            Ok(None) if halt.now() => return Some(false),
            Ok(None) => Err("The analysis gave no answer.".into()),
            Ok(Some(crate::Answer::Grid { grid: Some(grid), .. })) if !grid.possible() => {
                Err("The analysis found an impossible tempo.".into())
            }
            Ok(Some(answer)) => Ok(answer),
            Err(why) => Err(why),
        };
        tell(News::Answer(job.id, which, result))?;
    }
    Some(true)
}

/// The text of a panic.
fn said(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().cloned();
    text.or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string())).unwrap_or("no reason given".into())
}

/// The memory that a song needs.
pub(crate) fn bytes(seconds: f64, rate: f64) -> u64 {
    // What is too large is too large. So the sum of two never overflows.
    ((seconds * rate * FRAME) as u64).min(MEMORY + 1)
}

/// Lets the songs in, one after the other.
struct Gate<'a> {
    pace: &'a Pace<'a>,
    state: Mutex<State>,
    change: Condvar,
}

#[derive(Default)]
struct State {
    /// The places in the list of the songs that haven't begun, in their order.
    left: VecDeque<usize>,
    /// How many are inside, and whether one of them wants to be alone.
    songs: usize,
    alone: bool,
    /// How many of those inside wait between two analyses, because fewer may be worked on now.
    resting: usize,
    /// The bytes of all songs that are inside.
    memory: u64,
}

impl State {
    /// A song that is too large for the limit fits when no other has memory.
    fn fits(&self, bytes: u64) -> bool {
        self.memory == 0 || self.memory + bytes <= MEMORY
    }

    /// The place in `left` of the song that comes next: one of `first`, or else the oldest one. A song that wants to be
    /// alone may have ended the program, so it never comes before its turn (rule A4).
    fn next(&self, jobs: &[Job], first: &[AudioId]) -> usize {
        let place = |id| self.left.iter().position(|at| jobs[*at].id == id && !jobs[*at].alone);
        first.iter().find_map(|id| place(*id)).unwrap_or(0)
    }
}

impl<'g> Gate<'g> {
    fn new(jobs: usize, pace: &'g Pace<'g>) -> Self {
        let state = State { left: (0..jobs).collect(), ..State::default() };
        Gate { pace, state: Mutex::new(state), change: Condvar::new() }
    }

    /// How many songs may be worked on now.
    fn most(&self) -> usize {
        (self.pace.songs)().max(1)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until `ready` says yes. `None` when it is over.
    fn wait(&self, halt: &Halt, mut ready: impl FnMut(&State) -> bool) -> Option<MutexGuard<'_, State>> {
        let mut state = self.lock();
        while !halt.now() {
            if ready(&state) {
                return Some(state);
            }
            state = self.change.wait_timeout(state, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
        None
    }

    /// The next song, as soon as there is room for it. `None` when there is no more, or when it is over.
    fn next<'a>(&self, jobs: &'a [Job], halt: &Halt) -> Option<(&'a Job, Place<'_>)> {
        let room = |job: &Job| bytes(job.seconds, USUAL);
        let mut next = 0;
        let mut state = self.wait(halt, |state| {
            if state.left.is_empty() {
                return true;
            }
            // Those that rest have their sound in memory already, so they go on before another one begins.
            if state.resting > 0 || state.songs >= self.most() {
                return false;
            }
            next = state.next(jobs, &(self.pace.first)());
            let job = &jobs[state.left[next]];
            if job.alone { state.songs == 0 } else { !state.alone && state.fits(room(job)) }
        })?;
        let job = &jobs[state.left.remove(next)?];
        let bytes = room(job);
        state.songs += 1;
        state.alone = job.alone;
        state.memory += bytes;
        Some((job, Place { gate: self, bytes }))
    }
}

/// A song that is inside, and its memory. Dropping it lets the next one in.
pub(crate) struct Place<'a> {
    gate: &'a Gate<'a>,
    bytes: u64,
}

impl Place<'_> {
    /// Between two analyses: waits while more songs are worked on than may be now. False when it is over.
    fn rest(&self, halt: &Halt) -> bool {
        let mut state = self.gate.lock();
        if state.songs - state.resting <= self.gate.most() {
            return !halt.now();
        }
        state.resting += 1;
        drop(state);
        self.gate.change.notify_all();
        let ready = self.gate.wait(halt, |state| state.songs - state.resting < self.gate.most());
        let go_on = ready.is_some();
        ready.unwrap_or_else(|| self.gate.lock()).resting -= 1;
        go_on
    }

    /// Makes sure that the song has this much memory. False when others have it now.
    pub fn has(&mut self, bytes: u64) -> bool {
        let mut state = self.gate.lock();
        state.memory -= self.bytes;
        if bytes > self.bytes && state.fits(bytes) {
            self.bytes = bytes;
        }
        state.memory += self.bytes;
        bytes <= self.bytes
    }

    /// Gives its memory back, and waits until there is this much. False when it is over.
    pub fn wait_for(&mut self, bytes: u64, halt: &Halt) -> bool {
        self.gate.lock().memory -= std::mem::take(&mut self.bytes);
        self.gate.change.notify_all();
        let Some(mut state) = self.gate.wait(halt, |state| state.fits(bytes)) else { return false };
        state.memory += bytes;
        self.bytes = bytes;
        true
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut state = self.gate.lock();
        state.memory -= self.bytes;
        state.songs -= 1;
        // Nobody else is inside with one that wants to be alone, so this was the one.
        state.alone = false;
        drop(state);
        self.gate.change.notify_all();
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
