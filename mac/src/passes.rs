//! The two passes over the music, on one thread. First the tempo, the beat lines, the key and the waveform of every song.
//! Then the AI model listens to them one after the other, and gives way as soon as there is new music.
//!
//! An export needs the library for itself too. What nobody asked for gives way to it, and goes on afterwards.
use crate::library::{Look, News, listen, quick};
use decks_analyse::{Analyser, Pace};
use decks_types::AudioId;
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

/// Songs at once while something plays, so that the sound never waits.
const BESIDE_SOUND: usize = 2;

type Answer = Result<Value, String>;
type Reply = Box<dyn FnOnce(Answer) + Send>;
/// Opens the AI model.
pub type Ears = Box<dyn Fn() -> Result<Box<dyn Analyser>, String> + Send + Sync>;

/// Songs at once in the first pass while nothing plays. One core is left for the window. The runner itself limits the
/// memory.
pub fn threads() -> usize {
    thread::available_parallelism().map_or(2, |cores| (cores.get() - 1).max(2))
}

/// What the passes tell the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Of the first pass.
    Progress(Value),
    /// Something new is known about this song, and saved.
    Song(AudioId),
    /// The AI model works, or it has stopped: then with what went wrong.
    Listening { on: bool, warnings: Vec<String>, error: Option<String> },
}

/// What the passes need from the rest of the program.
pub struct Around {
    pub dir: PathBuf,
    /// `None` without the file of the AI model. Then the first pass runs alone.
    pub ears: Option<Ears>,
    /// Songs at once in the first pass while nothing plays.
    pub threads: usize,
    /// Whether a deck or the preview plays.
    pub sounding: Box<dyn Fn() -> bool + Send + Sync>,
    /// The songs on the decks and in the editor. They go first.
    pub wanted: Box<dyn Fn() -> Vec<AudioId> + Send + Sync>,
    pub tell: Box<dyn Fn(Event) + Send + Sync>,
}

#[derive(Default, PartialEq)]
enum Doing {
    #[default]
    Nothing,
    Quick,
    Listening,
}

#[derive(Default)]
struct Now {
    doing: Doing,
    /// Ends what is done now.
    stop: Arc<AtomicBool>,
    /// Nobody asked for it, so it gives way to a folder that somebody chooses. True for the AI model, and for a first
    /// pass that only finishes what was begun.
    yields: bool,
    /// The next first pass, and who waits for it.
    next: Option<(Look, Reply)>,
    /// Others who wait for the end of the first pass that runs.
    also: Vec<Reply>,
    /// The AI model may have songs left. It has its turn when nobody waits for a first pass.
    listen: bool,
    /// Ends the export that runs, or that waits until a pass has stopped for it. Until its end no pass begins.
    export: Option<Arc<AtomicBool>>,
    /// The pass that is done now was only stopped for the export, so it goes on after it.
    makes_way: bool,
    /// What went wrong in a first pass that made way or gave way. The next one tells it at its end.
    warnings: Vec<Value>,
}

struct Shared {
    around: Around,
    now: Mutex<Now>,
    change: Condvar,
}

#[derive(Clone)]
pub struct Passes(Arc<Shared>);

/// The right to export. Dropping it lets the passes go on.
pub struct Turn {
    passes: Passes,
    pub stop: Arc<AtomicBool>,
}

impl Turn {
    /// Waits until the pass that gives way has saved what it had and let the library go.
    pub fn ready(&self) {
        drop(self.passes.0.change.wait_while(self.passes.lock(), |now| now.doing != Doing::Nothing).unwrap());
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.passes.lock().export = None;
        self.passes.0.change.notify_all();
    }
}

const BUSY: &str = "Decks is still preparing or exporting. Wait or cancel it first.";

impl Passes {
    pub fn start(around: Around) -> Self {
        let passes = Self(Arc::new(Shared { around, now: Mutex::default(), change: Condvar::new() }));
        let worker = passes.clone();
        thread::spawn(move || worker.work());
        passes
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.0.now.lock().unwrap()
    }

    /// Asks for a first pass, and then for the AI model. What nobody asked for gives way. `reply` hears the end of the
    /// first pass.
    pub fn begin(&self, look: Look, reply: Reply) {
        let mut now = self.lock();
        let only_goes_on = matches!(look, Look::Nowhere);
        if !only_goes_on && now.export.is_some() {
            drop(now);
            return reply(Err(BUSY.into()));
        }
        let going = now.doing != Doing::Nothing && !now.stop.load(Ordering::Acquire);
        if !only_goes_on && matches!(now.next, Some((Look::Nowhere, _))) {
            // The new one finishes that too, so whoever waits for it hears the end of this one.
            let (_, reply) = now.next.take().expect("it is there");
            now.also.push(reply);
        }
        if now.next.is_some() || going && now.doing == Doing::Quick && (only_goes_on || !now.yields) {
            if only_goes_on {
                now.also.push(reply);
                return;
            }
            drop(now);
            return reply(Err(BUSY.into()));
        }
        if only_goes_on && going {
            // A page that has just started doesn't know it yet.
            (self.0.around.tell)(Event::Listening { on: true, warnings: Vec::new(), error: None });
            drop(now);
            return reply(Ok(json!({"stopped": false, "warnings": []})));
        }
        now.stop.store(true, Ordering::Release);
        now.next = Some((look, reply));
        self.0.change.notify_all();
    }

    /// Asks for the library for an export. What somebody asked for is finished first, so this refuses at once then.
    pub fn export(&self) -> Result<Turn, String> {
        let mut now = self.lock();
        let asked = matches!(&now.next, Some((look, _)) if !matches!(look, Look::Nowhere));
        if asked || now.export.is_some() || now.doing == Doing::Quick && !now.yields {
            return Err(BUSY.into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        now.export = Some(stop.clone());
        // One that was stopped before, by the owner, stays stopped. One that still ends for an earlier export goes on.
        now.makes_way = now.doing != Doing::Nothing && (now.makes_way || !now.stop.swap(true, Ordering::AcqRel));
        Ok(Turn { passes: self.clone(), stop })
    }

    /// Stops what the owner sees running: the export, or else both passes. What is finished is saved.
    pub fn cancel(&self) {
        if !self.cancel_export() {
            self.cancel_all();
        }
    }

    /// Stops the export alone. False without one: it has just ended, or hasn't begun yet.
    pub fn cancel_export(&self) -> bool {
        let now = self.lock();
        now.export.as_ref().inspect(|export| export.store(true, Ordering::Release)).is_some()
    }

    /// Stops the export and both passes.
    pub fn cancel_all(&self) {
        let mut now = self.lock();
        if let Some(export) = &now.export {
            export.store(true, Ordering::Release);
        }
        now.stop.store(true, Ordering::Release);
        now.makes_way = false;
        now.listen = false;
        let waiting = now.next.take().map(|(_, reply)| reply).into_iter().chain(std::mem::take(&mut now.also));
        let waiting: Vec<Reply> = waiting.collect();
        // When nobody waits, the pass that is done now tells them at its end.
        let told = if waiting.is_empty() { Vec::new() } else { std::mem::take(&mut now.warnings) };
        let stopped = json!({"stopped": true, "warnings": told});
        drop(now);
        for reply in waiting {
            reply(Ok(stopped.clone()));
        }
    }

    /// Stops everything and waits until nothing is in progress.
    pub fn finish(&self) {
        self.cancel_all();
        let busy = |now: &mut Now| now.doing != Doing::Nothing || now.export.is_some();
        drop(self.0.change.wait_while(self.lock(), busy).unwrap());
    }

    fn work(&self) {
        loop {
            let nothing = |now: &mut Now| now.export.is_some() || now.next.is_none() && !now.listen;
            let mut now = self.0.change.wait_while(self.lock(), nothing).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            now.stop = stop.clone();
            let next = now.next.take();
            now.doing = if next.is_some() { Doing::Quick } else { Doing::Listening };
            now.yields = next.as_ref().is_none_or(|(look, _)| matches!(look, Look::Nowhere));
            drop(now);
            match next {
                Some((look, reply)) => self.quick(look, reply, &stop),
                None => self.listen(&stop),
            }
        }
    }

    fn quick(&self, look: Look, reply: Reply, stop: &AtomicBool) {
        let Around { dir, ears, threads, sounding, wanted, tell } = &self.0.around;
        let pace =
            Pace { songs: &|| if sounding() { BESIDE_SOUND.min(*threads) } else { *threads }, first: &|| wanted() };
        let mut news = |news| match news {
            News::Progress(progress) => tell(Event::Progress(progress)),
            News::Song(id) => tell(Event::Song(id)),
            News::Listening => {}
        };
        let work = || quick(dir, ears.is_some(), look, *threads, &pace, stop, &mut news);
        let result = catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("Preparation stopped unexpectedly. Resume to try again.".into()));
        self.ended(result, reply, stop);
    }

    /// In one step with the end of the first pass, so that a cancel, a new folder or an export never falls between the two
    /// passes.
    fn ended(&self, mut result: Answer, reply: Reply, stop: &AtomicBool) {
        let mut now = self.lock();
        now.doing = Doing::Nothing;
        // An export can also come when the pass has just done its last song. Then this one is at its end, and only the
        // model waits for the export.
        let made_way = std::mem::take(&mut now.makes_way);
        let goes_on = made_way && result.as_ref().is_ok_and(|result| result["stopped"] == true);
        let gave_way = now.next.is_some();
        if let Some(told) = result.as_mut().ok().and_then(|result| result["warnings"].as_array_mut()) {
            now.warnings.append(told);
            if !goes_on && !gave_way {
                *told = std::mem::take(&mut now.warnings);
            }
        }
        if goes_on {
            // Nobody hears of an end that isn't there. It does the rest after the export.
            match now.next {
                Some(_) => now.also.push(reply),
                None => now.next = Some((Look::Nowhere, reply)),
            }
            self.0.change.notify_all();
            return;
        }
        // A folder that can't be read is no reason for the model to stay away, when it gave way for it.
        now.listen = self.0.around.ears.is_some()
            && (result.is_ok() || now.listen)
            && (gave_way || made_way || !stop.load(Ordering::Acquire));
        let also = if gave_way { Vec::new() } else { std::mem::take(&mut now.also) };
        self.0.change.notify_all();
        drop(now);
        for reply in also {
            reply(result.clone());
        }
        reply(result);
    }

    fn listen(&self, stop: &AtomicBool) {
        let Around { dir, ears, wanted, tell, .. } = &self.0.around;
        let mut on = false;
        let mut news = |news| match news {
            News::Listening => {
                on = true;
                tell(Event::Listening { on, warnings: Vec::new(), error: None });
            }
            News::Song(id) => tell(Event::Song(id)),
            News::Progress(_) => {}
        };
        let ears = ears.as_ref().expect("the first pass has looked");
        let work = || listen(dir, ears, &|| wanted(), stop, &mut news);
        let result = catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("The search for first beats stopped unexpectedly.".into()));
        let mut now = self.lock();
        now.doing = Doing::Nothing;
        // When somebody waits, it only gave way.
        now.listen &= now.next.is_some() | std::mem::take(&mut now.makes_way);
        // Before anybody hears that nothing is in progress, and never after the news of the next pass.
        if on || result.is_err() {
            let (warnings, error) = result.map_or_else(|why| (Vec::new(), Some(why)), |warnings| (warnings, None));
            tell(Event::Listening { on: false, warnings, error });
        }
        self.0.change.notify_all();
        drop(now);
    }
}

#[cfg(test)]
#[path = "passes_tests.rs"]
mod tests;
