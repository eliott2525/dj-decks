//! Says whether a stick is right at one moment.

use crate::day::{Attempt, Day};
use crate::ways::Way;
use decks_store::{Problem, Read, corrections::Corrections, music, wave};
use decks_types::{AudioId, Correction, Field, Library, Stamp, settle};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// From the best to the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// Everything that was promised is there.
    Right,
    /// The library from before, while a new one was being written, and it says so. That is allowed.
    Older,
    /// Nothing is lost, but there is an error or a warning.
    Shown,
    /// A rule is broken.
    Broken,
}

pub const CLASSES: [Class; 4] = [Class::Right, Class::Older, Class::Shown, Class::Broken];

/// The library that can be there in place of the last one.
#[derive(Clone, Copy)]
pub enum New<'a> {
    No,
    This(&'a Library),
    /// One that was being written when an error came, so nobody has seen it.
    Unknown,
}

pub struct Expect<'a> {
    /// The last library for which `publish` said `Ok`.
    pub last: Option<&'a Library>,
    pub new: New<'a>,
    /// Corrections that were promised.
    pub must: &'a [Correction],
    pub trying: Option<Attempt>,
}

#[derive(Debug, Clone)]
pub struct Seen {
    /// The library, the songs that it names, and the corrections: S6 and S8, S10, and N1 to N3.
    pub library: (Class, String),
    pub music: (Class, String),
    pub corrections: (Class, String),
    /// What was read.
    pub read: Option<Library>,
    pub notes: Vec<Correction>,
}

impl Seen {
    pub fn all(&self) -> [(&'static str, &(Class, String)); 3] {
        [("library", &self.library), ("music", &self.music), ("corrections", &self.corrections)]
    }

    pub fn worst(&self) -> Class {
        self.library.0.max(self.music.0).max(self.corrections.0)
    }

    pub fn only(class: Class, text: String) -> Seen {
        let good = (Class::Right, String::new());
        Seen { library: (class, text), music: good.clone(), corrections: good, read: None, notes: Vec::new() }
    }
}

/// It loses nothing, but our own way may not do it: `older` is only true when there was a newer one (S8).
pub const FALSE_ALARM: &str = "says that a newer one is lost, but this is the newest";

/// The text of a panic.
pub fn panic_text(cause: &(dyn Any + Send)) -> String {
    let text = cause.downcast_ref::<String>().cloned();
    text.or(cause.downcast_ref::<&str>().map(|text| (*text).to_owned())).unwrap_or_default()
}

fn library(expect: &Expect, now: &Result<Read, Problem>) -> (Class, String) {
    let being_written = !matches!(expect.new, New::No);
    let read = match now {
        Ok(read) => read,
        Err(Problem::Nothing) if expect.last.is_none() => return (Class::Right, String::new()),
        Err(problem) if expect.last.is_none() && being_written => {
            return (Class::Shown, format!("an error before the first library is there: {problem:?}"));
        }
        Err(problem) => return (Class::Broken, format!("no library: {problem:?}")),
    };
    let is_last = expect.last == Some(&read.library);
    let number = expect.last.map_or(0, |last| last.number);
    let is_new = match expect.new {
        New::No => false,
        New::This(new) => *new == read.library,
        New::Unknown => read.library.number > number,
    };
    match (is_last || is_new, read.older) {
        (true, false) => (Class::Right, String::new()),
        (true, true) if is_last && being_written => (Class::Older, String::new()),
        (true, true) => (Class::Shown, FALSE_ALARM.into()),
        (false, _) if read.library.number >= number => (Class::Broken, "a library that was never published".into()),
        (false, true) => (Class::Broken, "an older library than promised, and it says so".into()),
        (false, false) => (Class::Broken, "an older library than promised, without a word".into()),
    }
}

/// S10 and S11: each song has its whole music file, with the right length and checksum, and its waveform.
pub fn music_of(day: &Day, top: &Path, library: &Library) -> (Class, String) {
    for song in &library.songs {
        let Some(number) = day.number(song.id) else { return (Class::Broken, "a song that nobody has".into()) };
        let right = day.sound(number);
        let sum = blake3::hash(&right);
        if song.size != right.len() as u64 || song.sum != sum.as_bytes()[..16] {
            return (Class::Broken, "the library has a wrong length or checksum of a song".into());
        }
        match std::fs::read(music(top, song)) {
            Ok(bytes) if bytes == right => {}
            Ok(bytes) if bytes.len() == right.len() => return (Class::Broken, "the music of a song is wrong".into()),
            Ok(_) => return (Class::Broken, "the music of a song isn't whole".into()),
            Err(err) => return (Class::Broken, format!("the music of a song can't be read: {err}")),
        }
        let drawings = [1, 2].map(|drawing| day.wave(number, drawing));
        match wave(top, song.id) {
            // While the waveforms are drawn again, the old one or the new one is right.
            Ok(wave) if drawings.contains(&wave) => {}
            Ok(None) => return (Class::Broken, "the waveform of a song is missing".into()),
            Ok(Some(_)) => return (Class::Broken, "the waveform of a song is wrong".into()),
            Err(problem) => return (Class::Broken, format!("the waveform of a song can't be read: {problem:?}")),
        }
    }
    (Class::Right, String::new())
}

type Shown = BTreeMap<(AudioId, Field), BTreeSet<Stamp>>;

/// What counts for each song: the stamps of the corrections that nobody replaces.
fn counts<'a>(all: impl IntoIterator<Item = &'a Correction>) -> Shown {
    let settled = settle(all).into_iter();
    settled.map(|(field, heads)| (field, heads.all().iter().map(|one| one.stamp).collect())).collect()
}

/// What the player shows, from the library and the files of all players together, must be what was promised.
pub fn corrections(
    must: &[Correction],
    trying: Option<Attempt>,
    library: Option<&Library>,
    now: &Result<Corrections, Problem>,
) -> (Class, String) {
    let now = match now {
        Ok(now) => now,
        Err(problem) => {
            let class = if must.is_empty() { Class::Shown } else { Class::Broken };
            return (class, format!("no corrections: {problem:?}"));
        }
    };
    let new = now.all.iter().find(|one| trying.is_some_and(|trying| trying.is(one)) && !must.contains(one));
    let all: Vec<&Correction> = library.iter().flat_map(|library| &library.corrections).chain(&now.all).collect();
    if all.iter().any(|one| !must.contains(one) && Some(*one) != new) {
        return (Class::Broken, "a correction that nobody made".into());
    }
    let (right, seen) = (counts(must.iter().chain(new)), counts(all));
    if right != seen {
        let told = if now.damaged > 0 { "and it says so" } else { "without a word" };
        let lost = right.iter().any(|(field, stamps)| seen.get(field).is_none_or(|seen| !seen.is_superset(stamps)));
        let what = if lost { "promised corrections are lost" } else { "old corrections count again" };
        return (Class::Broken, format!("{what}, {told}"));
    }
    if now.damaged > 0 {
        return (Class::Shown, "counts damaged corrections, but no promised one is lost".into());
    }
    (Class::Right, String::new())
}

/// Reads all of it, and never panics itself.
pub fn look(day: &Day, way: &dyn Way, top: &Path, expect: &Expect) -> Seen {
    let seen = catch_unwind(AssertUnwindSafe(|| {
        let (read, notes) = (way.read(top), way.notes(top));
        let library = library(expect, &read);
        let read = read.ok().map(|read| read.library);
        Seen {
            library,
            music: read.as_ref().map_or((Class::Right, String::new()), |read| music_of(day, top, read)),
            corrections: corrections(expect.must, expect.trying, read.as_ref(), &notes),
            read,
            notes: notes.map(|notes| notes.all).unwrap_or_default(),
        }
    }));
    seen.unwrap_or_else(|cause| Seen::only(Class::Broken, format!("panic: {}", panic_text(&*cause))))
}
