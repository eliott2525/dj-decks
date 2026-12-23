//! The ways to store that are tested: those of `library-store`, and some that are wrong on purpose. If the test doesn't
//! catch the wrong ones, its other answers mean nothing.

use library_store::corrections::{self, Corrections};
use library_store::{Problem, Read, Shelf, shelves};
use library_types::{Correction, Device, Library};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Keeps the corrections on the stick.
pub trait Notes: Sync {
    fn add(&self, stick: &Path, correction: &Correction) -> Result<(), Problem>;
    fn clear(&self, stick: &Path, device: Device, known: &[Correction]) -> Result<(), Problem>;
    fn read(&self, stick: &Path) -> Result<Corrections, Problem>;
}

pub struct Way {
    pub shelf: Box<dyn Shelf>,
    pub notes: Box<dyn Notes>,
}

pub const BAD: [&str; 4] = ["bad-one-copy", "bad-no-flush", "bad-rename", "bad-one-flush"];
/// The careful way to rename. We ask what it loses, and don't say in advance that it is wrong.
pub const RENAME_AND_FLUSH: &str = "rename-and-flush";

pub fn way(name: &str) -> Way {
    if let Some(shelf) = shelves().into_iter().find(|shelf| shelf.name() == name) {
        return Way { shelf, notes: Box::new(Real) };
    }
    let all = [Bad::OneCopy, Bad::NoFlush, Bad::Rename, Bad::OneFlush, Bad::RenameAndFlush];
    let bad = all.into_iter().find(|bad| bad.name() == name).unwrap_or_else(|| panic!("Unknown way: {name}"));
    Way { shelf: Box::new(bad), notes: Box::new(bad) }
}

struct Real;

impl Notes for Real {
    fn add(&self, stick: &Path, correction: &Correction) -> Result<(), Problem> {
        corrections::add(stick, correction)
    }

    fn clear(&self, stick: &Path, device: Device, known: &[Correction]) -> Result<(), Problem> {
        corrections::clear(stick, device, known)
    }

    fn read(&self, stick: &Path) -> Result<Corrections, Problem> {
        corrections::read(stick)
    }
}

/// Wrong on purpose, but for the last one.
#[derive(Clone, Copy, PartialEq)]
enum Bad {
    /// Writes over its only copy.
    OneCopy,
    /// Two copies, one after the other, but it never waits until they are on the disk.
    NoFlush,
    /// Writes a new file, flushes it, gives it the name of the old one, and flushes the folder. This is what many
    /// programs do.
    Rename,
    /// Two copies. It flushes the file, but not the folder.
    OneFlush,
    /// As `Rename`, but it flushes the file once more after the rename, before the folder. On FAT32, Linux only marks the
    /// entry of the file as changed when it renames, and a flush of the folder doesn't write it.
    RenameAndFlush,
}

/// A folder of our own on the computer. The wrong ways let `library-store` write there, and copy the finished file. So
/// they have the same content and checksums as the right one.
struct Aside(PathBuf);

impl Aside {
    fn new() -> Aside {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!("library-torture-aside-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("DECKS")).unwrap();
        Aside(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join("DECKS").join(name)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn problem(err: io::Error) -> Problem {
    Problem::Stick(err.to_string())
}

impl Bad {
    fn renames(self) -> bool {
        matches!(self, Bad::Rename | Bad::RenameAndFlush)
    }

    fn put(self, folder: &Path, name: &str, turn: u64, content: &[u8]) -> io::Result<()> {
        if !folder.exists() {
            fs::create_dir(folder)?;
            if (self == Bad::OneCopy || self.renames())
                && let Some(stick) = folder.parent()
            {
                File::open(stick)?.sync_all()?;
            }
        }
        let path = folder.join(match self {
            Bad::OneCopy | Bad::Rename | Bad::RenameAndFlush => format!("{name}.A"),
            Bad::NoFlush | Bad::OneFlush => format!("{name}.{}", ["A", "B"][turn as usize % 2]),
        });
        let first = if self.renames() { folder.join(format!("{name}.NEW")) } else { path.clone() };
        let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(&first)?;
        file.write_all(content)?;
        file.set_len(content.len() as u64)?;
        if self != Bad::NoFlush {
            file.sync_all()?;
        }
        if self.renames() {
            fs::rename(&first, &path)?;
        }
        if self == Bad::RenameAndFlush {
            file.sync_all()?;
        }
        if self == Bad::OneCopy || self.renames() {
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    }
}

impl Shelf for Bad {
    fn name(&self) -> &'static str {
        BAD.get(*self as usize).unwrap_or(&RENAME_AND_FLUSH)
    }

    fn publish(&self, stick: &Path, library: &Library) -> Result<(), Problem> {
        let aside = Aside::new();
        shelves()[0].publish(&aside.0, library)?;
        let content = fs::read(aside.file("LIBRARY.1")).map_err(problem)?;
        self.put(&stick.join("DECKS"), "LIB", library.number, &content).map_err(problem)
    }

    fn read(&self, stick: &Path) -> Result<Read, Problem> {
        let mut best: Result<Read, Problem> = Err(Problem::Nothing);
        for end in ["A", "B"] {
            let content = match fs::read(stick.join("DECKS").join(format!("LIB.{end}"))) {
                Ok(content) => content,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(problem(err)),
            };
            let aside = Aside::new();
            fs::write(aside.file("LIBRARY.1"), content).map_err(problem)?;
            match (shelves()[0].read(&aside.0), &best) {
                (Ok(new), Ok(old)) if new.library.number < old.library.number => {}
                (Ok(new), _) => best = Ok(Read { older: false, ..new }),
                (Err(err), Err(_)) => best = Err(err),
                (Err(_), Ok(_)) => {}
            }
        }
        best
    }
}

/// The names of the corrections of all devices, without the ending.
fn devices(folder: &Path) -> Result<Vec<String>, Problem> {
    let files = match fs::read_dir(folder) {
        Ok(files) => files,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(problem(err)),
    };
    let mut names = Vec::new();
    for file in files {
        let name = file.map_err(problem)?.file_name().to_string_lossy().into_owned();
        if let Some(name) = name.strip_suffix(".A").or(name.strip_suffix(".B")).filter(|name| name.len() == 8) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

impl Bad {
    /// The corrections of one device, in a folder of our own.
    fn aside(self, stick: &Path, device: &str) -> Result<Aside, Problem> {
        let aside = Aside::new();
        for (end, own) in [("A", "C1"), ("B", "C2")] {
            match fs::read(stick.join("DECKS").join(format!("{device}.{end}"))) {
                Ok(content) => fs::write(aside.file(&format!("{device}.{own}")), content).map_err(problem)?,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(problem(err)),
            }
        }
        Ok(aside)
    }

    fn change(
        self,
        stick: &Path,
        device: Device,
        work: impl Fn(&Path) -> Result<(), Problem>,
        turn: u64,
    ) -> Result<(), Problem> {
        let name = format!("{:08X}", device.0);
        let aside = self.aside(stick, &name)?;
        work(&aside.0)?;
        // A change writes two of the three files of `library-store`, so the new content is there twice.
        let files = ["C1", "C2", "C3"].map(|end| fs::read(aside.file(&format!("{name}.{end}"))).unwrap_or_default());
        let twice = |content: &&Vec<u8>| files.iter().filter(|other| other == content).count() >= 2;
        let Some(new) = files.iter().filter(|content| !content.is_empty()).find(twice) else { return Ok(()) };
        self.put(&stick.join("DECKS"), &name, turn, new).map_err(problem)
    }
}

impl Notes for Bad {
    fn add(&self, stick: &Path, correction: &Correction) -> Result<(), Problem> {
        self.change(stick, correction.by, |aside| corrections::add(aside, correction), correction.count / 3)
    }

    fn clear(&self, stick: &Path, device: Device, known: &[Correction]) -> Result<(), Problem> {
        self.change(stick, device, |aside| corrections::clear(aside, device, known), known.len() as u64)
    }

    fn read(&self, stick: &Path) -> Result<Corrections, Problem> {
        let mut all = Corrections::default();
        for device in devices(&stick.join("DECKS"))? {
            let one = corrections::read(&self.aside(stick, &device)?.0)?;
            all.all.extend(one.all);
            all.damaged += one.damaged;
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::judge::{Class, look};
    use crate::work::{Known, Series};

    /// Without a power cut, the wrong ways are right too. So what the cuts find is only about the cuts.
    #[test]
    fn every_way_is_right_without_a_cut() {
        for series in [Series::usual(1, 60), Series::new_life(1, 60)] {
            for name in shelves().iter().map(|shelf| shelf.name()).chain(BAD).chain([RENAME_AND_FLUSH]) {
                let (way, stick) = (way(name), Aside::new());
                fs::remove_dir(stick.0.join("DECKS")).unwrap();
                for (at, step) in series.steps.iter().enumerate() {
                    series.take(&way, step, &stick.0).unwrap();
                    let expect = series.expect(&Known::default(), 0, at + 1, false);
                    let seen = look(&way, &stick.0, &expect, &series.libraries);
                    assert_eq!(seen.worst(), Class::Right, "{name}, {at}: {step:?}, {seen:?}");
                }
            }
        }
    }
}
