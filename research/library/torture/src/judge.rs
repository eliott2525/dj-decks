//! Says whether a stick is right at one moment.

use crate::ways::Way;
use crate::work::Expect;
use library_store::corrections::Corrections;
use library_store::{Problem, Read};
use library_types::{Correction, Library};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// From the best to the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// The last one that was promised, or the one that was being written.
    Right,
    /// The library from before, while a new one was being written, and it says so. Or a correction is gone that was never
    /// promised. Both are allowed (rules 28 and 31).
    Older,
    /// Nothing is lost, but there is an error or a warning.
    Shown,
    /// A rule is broken.
    Broken,
}

pub const CLASSES: [Class; 4] = [Class::Right, Class::Older, Class::Shown, Class::Broken];

#[derive(Debug, Clone)]
pub struct Seen {
    pub library: (Class, String),
    pub corrections: (Class, String),
    /// What was read, when something was.
    pub which: Option<usize>,
    pub all: Vec<Correction>,
}

impl Seen {
    pub fn worst(&self) -> Class {
        self.library.0.max(self.corrections.0)
    }
}

/// The words for three things that lose nothing, but that our own way may not do (rules 28 and 29).
pub const FALSE_ALARM: &str = "says that a newer one is lost, but this is the newest";
pub const WRITES: &str = "reading has written";
pub const ONLY_OPEN: &str = "only when the stick can be written to";

/// The text of a panic.
pub fn panic_text(cause: &(dyn Any + Send)) -> String {
    let text = cause.downcast_ref::<String>().cloned();
    text.or(cause.downcast_ref::<&str>().map(|text| (*text).to_owned())).unwrap_or_default()
}

/// Which of these libraries it is.
pub fn which(library: &Library, all: &[Library]) -> Option<usize> {
    all.iter().position(|one| one.number == library.number && one == library)
}

pub fn library(expect: &Expect, now: &Result<Read, Problem>, all: &[Library]) -> (Class, String) {
    let first = expect.last.is_none() || expect.leaving;
    match now {
        Ok(read) => {
            let Some(at) = which(&read.library, all) else {
                return (Class::Broken, "a library that was never published".into());
            };
            if expect.leaving {
                return (Class::Right, String::new());
            }
            let (is_last, is_new) = (expect.last == Some(at), expect.new == Some(at));
            match (is_last || is_new, read.older) {
                (true, false) => (Class::Right, String::new()),
                (true, true) if is_last && expect.new.is_some() => (Class::Older, String::new()),
                (true, true) => (Class::Shown, FALSE_ALARM.into()),
                (false, true) => (Class::Broken, "an older library than promised, and it says so".into()),
                (false, false) => (Class::Broken, "a wrong older library, without a word".into()),
            }
        }
        Err(Problem::Nothing) if first => (Class::Right, String::new()),
        Err(problem) if first && (expect.new.is_some() || expect.leaving) => {
            (Class::Shown, format!("an error before the first library is there: {problem:?}"))
        }
        Err(problem) => (Class::Broken, format!("no library: {problem:?}")),
    }
}

pub fn corrections(expect: &Expect, now: &Result<Corrections, Problem>) -> (Class, String) {
    let now = match now {
        Ok(now) => now,
        Err(problem) => {
            let class = if expect.must.is_empty() && expect.later.is_empty() { Class::Shown } else { Class::Broken };
            return (class, format!("no corrections: {problem:?}"));
        }
    };
    let lost = |promised: &[Correction]| promised.iter().any(|c| !now.all.contains(c));
    let all = [&expect.must, &expect.may, &expect.later, &expect.seen];
    if now.all.iter().any(|c| all.iter().all(|list| !list.contains(c))) {
        return (Class::Broken, "corrections that shouldn't be there".into());
    }
    let what = if lost(&expect.must) {
        "promised corrections are lost"
    } else if lost(&expect.later) {
        "corrections promised after the cut are lost"
    } else if now.damaged > 0 {
        return (Class::Shown, "counts damaged corrections, but no promised one is lost".into());
    } else if lost(&expect.seen) {
        return (Class::Older, "a correction that was never promised is gone".into());
    } else {
        return (Class::Right, String::new());
    };
    (Class::Broken, format!("{what}, {}", if now.damaged > 0 { "and it says so" } else { "without a word" }))
}

/// Reads all of it, and never panics itself.
pub fn look(way: &Way, stick: &Path, expect: &Expect, all: &[Library]) -> Seen {
    let read = catch_unwind(AssertUnwindSafe(|| (way.shelf.read(stick), way.notes.read(stick))));
    match read {
        Ok((now, notes)) => Seen {
            library: library(expect, &now, all),
            corrections: corrections(expect, &notes),
            which: now.ok().and_then(|read| which(&read.library, all)),
            all: notes.map(|notes| notes.all).unwrap_or_default(),
        },
        Err(cause) => {
            let text = format!("panic: {}", panic_text(&*cause));
            let bad = (Class::Broken, text);
            Seen { library: bad.clone(), corrections: bad, which: None, all: Vec::new() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::{Known, Series};

    #[test]
    fn the_judge_knows_what_was_promised() {
        let series = Series::usual(1, 30);
        let all = &series.libraries;
        // Step 6 publishes the second library, and five corrections came before it.
        let expect = series.expect(&Known::default(), 0, 6, true);
        assert_eq!((expect.last, expect.new, expect.must.len()), (Some(0), Some(1), 5));
        let read = |at: usize, older| Ok(Read { library: all[at].clone(), older });
        for (at, older, wanted) in [
            (0, false, Class::Right),
            (1, false, Class::Right),
            (0, true, Class::Older),
            (1, true, Class::Shown),
            (2, false, Class::Broken),
        ] {
            assert_eq!(library(&expect, &read(at, older), all).0, wanted);
        }
        assert_eq!(library(&expect, &Err(Problem::Nothing), all).0, Class::Broken);
        let mut wrong = all[0].clone();
        wrong.songs[3].seconds += 1.0;
        assert_eq!(library(&expect, &Ok(Read { library: wrong, older: false }), all).0, Class::Broken);

        let notes = |all: &[Correction], damaged| Ok(Corrections { all: all.to_vec(), damaged });
        assert_eq!(corrections(&expect, &notes(&expect.must, 0)).0, Class::Right);
        assert_eq!(corrections(&expect, &notes(&expect.must, 1)).0, Class::Shown);
        assert_eq!(corrections(&expect, &notes(&expect.must[1..], 1)).0, Class::Broken);
        let mut strange = expect.must.clone();
        strange[0].count += 100;
        assert_eq!(corrections(&expect, &notes(&strange, 0)).0, Class::Broken);
        // One that was seen but never promised may go away. One that was promised after the cut may not.
        let (gone, rest) = expect.must.split_first().unwrap();
        let seen = Expect { must: rest.to_vec(), seen: vec![*gone], ..Expect::default() };
        assert_eq!(corrections(&seen, &notes(rest, 0)).0, Class::Older);
        let later = Expect { must: rest.to_vec(), later: vec![*gone], ..Expect::default() };
        assert_eq!(corrections(&later, &notes(rest, 0)).0, Class::Broken);
        // After the three clears, the first four may be gone.
        let expect = series.expect(&Known::default(), 0, 10, false);
        assert_eq!((expect.must.len(), expect.may.len()), (1, 4));
        assert_eq!(corrections(&expect, &notes(&expect.must, 0)).0, Class::Right);
    }
}
