//! What is done to the stick: a fixed series of steps, and what must be true after each part of it.

use crate::ways::Way;
use library_store::Problem;
use library_store::made_up;
use library_types::{AudioId, Correction, Device, Field, Grid, Key, Library, What, settle};
use std::fmt;
use std::path::Path;

pub enum Step {
    /// The place in [`Series::libraries`].
    Publish(usize),
    Add(Correction),
    Clear(Device, Vec<Correction>),
    /// The stick is taken out in the right way, and put in again.
    Again,
    /// The owner deletes the folder `DECKS` on a computer. The old bytes stay on the disk, in places that count as free.
    Delete,
}

impl fmt::Debug for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Publish(at) => write!(f, "publish {at}"),
            Step::Add(new) => write!(f, "add {} of device {}", new.count, new.by.0),
            Step::Clear(device, known) => write!(f, "clear device {}, {} known", device.0, known.len()),
            Step::Again => write!(f, "out and in"),
            Step::Delete => write!(f, "delete the folder"),
        }
    }
}

pub struct Series {
    pub libraries: Vec<Library>,
    pub steps: Vec<Step>,
}

/// What was on the stick before the first step that counts.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub library: Option<usize>,
    pub must: Vec<Correction>,
    pub may: Vec<Correction>,
}

/// What must be true at one moment.
#[derive(Debug, Clone, Default)]
pub struct Expect {
    /// The last library for which `publish` said `Ok`.
    pub last: Option<usize>,
    /// The one that is being published.
    pub new: Option<usize>,
    /// The folder is being deleted: then no library at all is right too.
    pub leaving: bool,
    /// These corrections were promised, and the Mac doesn't have them.
    pub must: Vec<Correction>,
    /// These may be there or not: one that is being added, or those that the Mac has.
    pub may: Vec<Correction>,
    /// These were promised after a power cut, when the stick was used again.
    pub later: Vec<Correction>,
    /// These were never promised, but they could be read after the power cut.
    pub seen: Vec<Correction>,
}

/// A correction that isn't like any other. `count` must be another one each time for the same device.
pub fn correction(count: u64, device: u32) -> Correction {
    let what = match count % 4 {
        0 => What::Key(Some(Key::new(count as u8, count.is_multiple_of(8)))),
        1 => What::Grid(None),
        2 => What::Found(Field::Key),
        _ => What::Grid(Some(Grid { bpm: 90.0 + count as f64, first: 0.125, bar: true })),
    };
    let mut id = [device as u8; 16];
    id[..8].copy_from_slice(&count.to_le_bytes());
    Correction { id: AudioId(id), what, count, by: Device(device) }
}

impl Series {
    /// Three players and a Mac: the library grows a lot, shrinks a lot, and corrections come and go.
    pub fn usual(seed: u64, songs: usize) -> Series {
        let mut libraries = vec![made_up::library(seed, songs)];
        for size in [0, songs * 2, songs / 3, 0, 0] {
            let before = &libraries[libraries.len() - 1];
            let mut next = made_up::next_day(before, seed);
            if size > 0 {
                next = Library { number: next.number, ..made_up::library(seed + size as u64, size) };
            }
            libraries.push(next);
        }
        let said: Vec<Correction> = (1..=12).map(|count| correction(count, 1 + count as u32 % 3)).collect();
        let of = |device: u32, end: usize| said[..end].iter().filter(|c| c.by.0 == device).copied().collect::<Vec<_>>();
        let mut steps = vec![Step::Publish(0)];
        steps.extend(said[..5].iter().map(|c| Step::Add(*c)));
        // The Mac knows only the first four.
        steps.push(Step::Publish(1));
        steps.extend((1..=3).map(|device| Step::Clear(Device(device), of(device, 4))));
        steps.extend(said[5..8].iter().map(|c| Step::Add(*c)));
        steps.extend([Step::Again, Step::Publish(2), Step::Add(said[8]), Step::Publish(3)]);
        steps.extend((1..=3).map(|device| Step::Clear(Device(device), of(device, 9))));
        steps.push(Step::Again);
        steps.extend(said[9..].iter().map(|c| Step::Add(*c)));
        steps.extend([Step::Publish(4), Step::Publish(5)]);
        // Each library has what the Mac knew then.
        for (at, known) in [(1, 4), (2, 4), (3, 9), (4, 9), (5, 9)] {
            let all = libraries[at].corrections.iter().chain(&said[..known]).copied();
            libraries[at].corrections = settle(all).into_values().collect();
        }
        Series { libraries, steps }
    }

    /// The owner deletes the folder and begins again, with libraries of the same length. The new files can get the
    /// places of the old ones, where complete old copies still are.
    pub fn new_life(seed: u64, songs: usize) -> Series {
        let first = made_up::library(seed, songs);
        let libraries = (0..7)
            .map(|at| {
                let mut library = first.clone();
                library.number += at as u64;
                library.songs.rotate_left(at);
                library
            })
            .collect();
        let add = |count| Step::Add(correction(count, 1));
        let mut steps = vec![];
        steps.extend((0..4).map(Step::Publish));
        steps.extend((1..=4).map(add));
        steps.extend([Step::Delete, Step::Again]);
        steps.extend([Step::Publish(4), add(11), add(12), Step::Publish(5), add(13), Step::Again, Step::Publish(6)]);
        Series { libraries, steps }
    }

    /// Does one step. [`Step::Again`] is for the caller, because it needs the disk.
    pub fn take(&self, way: &Way, step: &Step, stick: &Path) -> Result<(), Problem> {
        match step {
            Step::Publish(at) => way.shelf.publish(stick, &self.libraries[*at]),
            Step::Add(new) => way.notes.add(stick, new),
            Step::Clear(device, known) => way.notes.clear(stick, *device, known),
            Step::Again => Ok(()),
            Step::Delete => {
                let gone = std::fs::remove_dir_all(stick.join("DECKS"));
                gone.map_err(|err| Problem::Stick(err.to_string()))
            }
        }
    }

    /// What must be true when the steps from `first` up to, but without, `done` said `Ok`, and `doing` means that the one
    /// after them has begun.
    pub fn expect(&self, start: &Known, first: usize, done: usize, doing: bool) -> Expect {
        let mut now =
            Expect { last: start.library, must: start.must.clone(), may: start.may.clone(), ..Expect::default() };
        for step in &self.steps[first..done] {
            match step {
                Step::Publish(at) => {
                    if now.leaving {
                        // Its flushes also make the delete safe. From here on, nothing from before may come back.
                        now = Expect::default();
                    }
                    now.last = Some(*at);
                }
                Step::Add(new) => now.must.push(*new),
                Step::Clear(_, known) => now.let_go(known),
                // Linux doesn't flush when it unmounts these two. So a delete isn't safe yet.
                Step::Again => {}
                Step::Delete => now.leave(),
            }
        }
        match self.steps.get(done).filter(|_| doing) {
            Some(Step::Publish(at)) => now.new = Some(*at),
            Some(Step::Add(new)) => now.may.push(*new),
            Some(Step::Clear(_, known)) => now.let_go(known),
            Some(Step::Delete) => now.leave(),
            Some(Step::Again) | None => {}
        }
        now
    }
}

impl Expect {
    /// From here on, all of it may be gone or not.
    fn leave(&mut self) {
        self.leaving = true;
        self.may.append(&mut self.must);
    }

    /// The Mac has these. They may still be there: rule 24 makes seeing one twice harmless.
    fn let_go(&mut self, known: &[Correction]) {
        self.must.retain(|c| !known.contains(c));
        self.may.extend(known);
    }
}
