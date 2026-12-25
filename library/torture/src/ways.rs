//! The ways to store that are tested: our own, and some that are wrong on purpose. If the test doesn't catch the wrong
//! ones, its other answers mean nothing.

use decks_stick::Ready;
use decks_store::corrections::{self, Corrections};
use decks_store::{Filled, Load, Notebook, Problem, Read, Step, fill, fill_whole, music, publish, read};
use decks_types::{AudioId, Correction, Device, Library, What};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub trait Way: Sync {
    fn read(&self, top: &Path) -> Result<Read, Problem>;
    fn notes(&self, top: &Path) -> Result<Corrections, Problem>;
    fn fill(
        &self,
        stick: &Ready,
        load: &Load,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(Step),
    ) -> Result<Filled, Problem>;
    fn clear(&self, stick: &Ready, device: Device, known: &[Correction]) -> Result<(), Problem>;
    /// Whether it takes corrections off the stick at once, and not one `fill` later as N3 says.
    fn clears_early(&self) -> bool {
        false
    }
    /// All or nothing (rule S10a).
    fn is_whole(&self) -> bool {
        false
    }
    /// A player with its notebook in this folder says something about a song.
    fn correct(
        &self,
        stick: &Ready,
        book: &Path,
        library: &Library,
        id: AudioId,
        what: What,
    ) -> Result<Correction, Problem>;
}

pub const BAD: [&str; 5] = ["bad-one-copy", "bad-no-flush", "bad-rename", "bad-one-flush", "bad-music-last"];

/// One of our own ways, where nothing may be broken.
pub fn is_right(name: &str) -> bool {
    ["own", "whole"].contains(&name)
}

pub fn way(name: &str) -> Box<dyn Way> {
    match name {
        "own" => Box::new(Own { early: false, whole: false }),
        // As our program does it. `own` is the same with --in-parts.
        "whole" => Box::new(Own { early: false, whole: true }),
        // Only one damaged library shows what is wrong with it.
        "bad-early" => Box::new(Own { early: true, whole: false }),
        "bad-one-copy" => Box::new(Bad::OneCopy),
        "bad-no-flush" => Box::new(Bad::NoFlush),
        "bad-rename" => Box::new(Bad::Rename),
        "bad-one-flush" => Box::new(Bad::OneFlush),
        "bad-music-last" => Box::new(Bad::MusicLast),
        _ => panic!("Unknown way: {name}"),
    }
}

/// While another thread of this test starts a program, that program has a copy of the lock for a moment, although this
/// thread has closed the notebook already. A real player opens its notebook once.
fn open(book: &Path) -> Result<Notebook, Problem> {
    for _ in 0..200 {
        match Notebook::open(book) {
            Err(Problem::Stick(text)) if text.contains("another program is using it") => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            done => return done,
        }
    }
    Notebook::open(book)
}

/// `decks-store`, as the Mac and the player use it.
pub struct Own {
    early: bool,
    whole: bool,
}

impl Way for Own {
    fn read(&self, top: &Path) -> Result<Read, Problem> {
        read(top)
    }

    fn notes(&self, top: &Path) -> Result<Corrections, Problem> {
        corrections::read(top)
    }

    fn fill(
        &self,
        stick: &Ready,
        load: &Load,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(Step),
    ) -> Result<Filled, Problem> {
        if self.whole { fill_whole(stick, load, &[], stop, tell) } else { fill(stick, load, stop, tell) }
    }

    fn clear(&self, stick: &Ready, device: Device, known: &[Correction]) -> Result<(), Problem> {
        corrections::clear(stick, device, known)
    }

    fn clears_early(&self) -> bool {
        self.early
    }

    fn is_whole(&self) -> bool {
        self.whole
    }

    fn correct(
        &self,
        stick: &Ready,
        book: &Path,
        library: &Library,
        id: AudioId,
        what: What,
    ) -> Result<Correction, Problem> {
        open(book)?.correct(stick, library, &[], id, what, 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Bad {
    /// Writes over the only file.
    OneCopy,
    /// Two copies in turn, and never a flush.
    NoFlush,
    /// Writes a new file, flushes it, gives it the name of the old one, and flushes the folder.
    Rename,
    /// Two copies in turn. It flushes the file, but not the folder.
    OneFlush,
    /// Our own libraries and corrections. But the library comes before the music that it names.
    MusicLast,
}

/// A folder of our own on the computer. The wrong ways let `decks-store` write there, and copy the finished file. So
/// they have the same content and checksums as the right one.
struct Aside(PathBuf);

impl Aside {
    fn new() -> Aside {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!("decks-torture-aside-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("DECKS")).unwrap();
        Aside(folder)
    }

    fn ready(&self) -> Ready {
        Ready::test_folder(&self.0).unwrap()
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

fn stick_problem(problem: decks_stick::Problem) -> Problem {
    Problem::Stick(problem.0)
}

impl Bad {
    fn put(self, folder: &Path, name: &str, turn: u64, content: &[u8]) -> io::Result<()> {
        let path = folder.join(match self {
            Bad::NoFlush | Bad::OneFlush => format!("{name}.{}", ["A", "B"][turn as usize % 2]),
            _ => format!("{name}.A"),
        });
        let first = if self == Bad::Rename { folder.join(format!("{name}.NEW")) } else { path.clone() };
        let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(&first)?;
        file.write_all(content)?;
        file.set_len(content.len() as u64)?;
        if self != Bad::NoFlush {
            file.sync_all()?;
        }
        if self == Bad::Rename {
            fs::rename(&first, &path)?;
        }
        if matches!(self, Bad::OneCopy | Bad::Rename) {
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    }

    fn publish(self, stick: &Ready, library: &Library) -> Result<(), Problem> {
        if self == Bad::MusicLast {
            return publish(stick, library);
        }
        let aside = Aside::new();
        publish(&aside.ready(), library)?;
        let content = fs::read(aside.file("LIBRARY.1")).map_err(problem)?;
        self.put(&stick.top().join("DECKS"), "LIB", library.number, &content).map_err(problem)
    }

    /// The corrections of one device, in a folder of our own.
    fn aside(self, top: &Path, device: &str) -> Result<Aside, Problem> {
        let aside = Aside::new();
        for (end, own) in [("A", "C1"), ("B", "C2")] {
            match fs::read(top.join("DECKS").join(format!("{device}.{end}"))) {
                Ok(content) => fs::write(aside.file(&format!("{device}.{own}")), content).map_err(problem)?,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(problem(err)),
            }
        }
        Ok(aside)
    }

    fn change<T>(
        self,
        stick: &Ready,
        device: Device,
        work: impl FnOnce(&Ready) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let name = format!("{:08X}", device.0);
        let aside = self.aside(stick.top(), &name)?;
        let ends = ["C1", "C2", "C3"].map(|end| aside.file(&format!("{name}.{end}")));
        let contents = || ends.each_ref().map(|path| fs::read(path).unwrap_or_default());
        let before = contents();
        let done = work(&aside.ready())?;
        // The turn is in the bytes from 12 to 19. The very first change also writes an empty file, with turn 0.
        let turn = |one: &[u8]| one.get(12..20).map_or(0, |turn| u64::from_le_bytes(turn.try_into().unwrap()));
        let files = contents();
        let Some(new) = files.iter().filter(|one| !before.contains(one)).max_by_key(|one| turn(one)) else {
            return Ok(done);
        };
        self.put(&stick.top().join("DECKS"), &name, turn(new), new).map_err(problem)?;
        Ok(done)
    }
}

impl Way for Bad {
    fn read(&self, top: &Path) -> Result<Read, Problem> {
        if *self == Bad::MusicLast {
            return read(top);
        }
        let mut best: Result<Read, Problem> = Err(Problem::Nothing);
        for end in ["A", "B"] {
            let content = match fs::read(top.join("DECKS").join(format!("LIB.{end}"))) {
                Ok(content) => content,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(problem(err)),
            };
            let aside = Aside::new();
            fs::write(aside.file("LIBRARY.1"), content).map_err(problem)?;
            match (read(&aside.0), &best) {
                (Ok(new), Ok(old)) if new.library.number < old.library.number => {}
                (Ok(new), _) => best = Ok(Read { older: false, ..new }),
                (Err(err), Err(_)) => best = Err(err),
                (Err(_), Ok(_)) => {}
            }
        }
        best
    }

    fn notes(&self, top: &Path) -> Result<Corrections, Problem> {
        if *self == Bad::MusicLast {
            return corrections::read(top);
        }
        let mut all = Corrections::default();
        for player in 0..crate::day::PLAYERS {
            let device = format!("{:08X}", crate::day::device(player).0);
            let one = corrections::read(&self.aside(top, &device)?.0)?;
            all.all.extend(one.all);
            all.damaged += one.damaged;
        }
        Ok(all)
    }

    /// The music goes the good way, so what is found is about the library and the corrections. Only `MusicLast` writes
    /// the library first.
    fn fill(
        &self,
        stick: &Ready,
        load: &Load,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(Step),
    ) -> Result<Filled, Problem> {
        /// So much music fits in this simple `fill`.
        const ROOM: u64 = 5 << 20;
        stick.make_folder("").map_err(stick_problem)?;
        let before = self.read(stick.top()).map(|read| read.library).unwrap_or_default();
        let mut library = load.library.clone();
        (library.stick, library.number) = (1, before.number.max(load.last) + 1);
        library.playlists.clear();
        let mut used = 0;
        for (song, file) in library.songs.iter_mut().zip(&load.files) {
            let bytes = fs::read(file).map_err(problem)?;
            song.place = format!("DECKS/MUSIC/{}.mp3", song.id);
            song.size = bytes.len() as u64;
            song.sum.copy_from_slice(&blake3::hash(&bytes).as_bytes()[..16]);
        }
        library.songs.retain(|song| {
            used += song.size;
            used <= ROOM
        });
        let early = *self == Bad::MusicLast;
        if early {
            tell(Step::Publishing);
            self.publish(stick, &library)?;
        }
        for (number, song) in library.songs.iter().enumerate() {
            tell(Step::Copying { title: &song.title, number: number + 1, of: 0, bytes: 0, of_bytes: 0 });
            let id = song.id.to_string();
            let folder = format!("WAVES/{}", id[..2].to_ascii_uppercase());
            ["MUSIC", &folder].iter().try_for_each(|folder| stick.make_folder(folder)).map_err(stick_problem)?;
            let from = &load.files[load.library.songs.iter().position(|one| one.id == song.id).unwrap()];
            let bytes = fs::read(from).map_err(problem)?;
            if fs::read(music(stick.top(), song)).ok().as_ref() != Some(&bytes) {
                let place = song.place.trim_start_matches("DECKS/");
                stick.copy_in(place, &mut &bytes[..], &mut |_| true).map_err(stick_problem)?;
            }
            // Only the first drawing: how a waveform is replaced isn't asked here.
            let place = format!("{folder}/{id}.WVF");
            if let Some(wave) = (load.wave)(song.id).filter(|_| !stick.top().join("DECKS").join(&place).exists()) {
                stick.copy_in(&place, &mut &wave[..], &mut |_| true).map_err(stick_problem)?;
            }
            ["MUSIC", &folder].iter().try_for_each(|folder| stick.flush(folder)).map_err(stick_problem)?;
        }
        if !early {
            tell(Step::Publishing);
            self.publish(stick, &library)?;
        }
        tell(Step::Removing { done: 0, of: 0 });
        // The music of two libraries stays, so the disk isn't full.
        for file in fs::read_dir(stick.top().join("DECKS/MUSIC")).map_err(problem)? {
            let name = file.map_err(problem)?.file_name().to_string_lossy().into_owned();
            let named = library.songs.iter().chain(&before.songs).any(|song| song.place.ends_with(&name));
            if !named {
                stick.remove(&format!("MUSIC/{name}")).map_err(stick_problem)?;
            }
        }
        Ok(Filled { library, stopped: stop.load(Ordering::Relaxed), ..Filled::default() })
    }

    fn clear(&self, stick: &Ready, device: Device, known: &[Correction]) -> Result<(), Problem> {
        if *self == Bad::MusicLast {
            return corrections::clear(stick, device, known);
        }
        self.change(stick, device, |aside| corrections::clear(aside, device, known))
    }

    fn correct(
        &self,
        stick: &Ready,
        book: &Path,
        library: &Library,
        id: AudioId,
        what: What,
    ) -> Result<Correction, Problem> {
        let mut book = open(book)?;
        if *self == Bad::MusicLast {
            return book.correct(stick, library, &[], id, what, 1);
        }
        let others = self.notes(stick.top())?.all;
        self.change(stick, book.device(), |aside| book.correct(aside, library, &others, id, what, 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{Day, Story, World};
    use crate::judge::{Class, Expect, New, look};

    /// Without a power cut, the wrong ways are right too. So what the cuts find is only about the cuts.
    #[test]
    fn every_way_is_right_without_a_cut() {
        for name in ["own", "whole", "bad-early"].iter().chain(&BAD) {
            let (way, folder) = (way(name), Aside::new());
            fs::remove_dir(folder.0.join("DECKS")).unwrap();
            let (stick, music) = (folder.0.join("stick"), folder.0.join("music"));
            fs::create_dir(&stick).unwrap();
            let day = Day::new(1, &music);
            let mut story = Story::new(&day, &*way, World::new(), &folder.0.join("books"));
            for step in &day.steps {
                story.step(&Ready::test_folder(&stick).unwrap()).unwrap_or_else(|text| panic!("{name}: {text}"));
                let last = story.now.library.map(|at| &story.libraries[at]);
                let expect = Expect { last, new: New::No, must: &story.now.must, trying: None, unfinished: false };
                let seen = look(&day, &*way, &stick, &expect);
                assert_eq!(seen.worst(), Class::Right, "{name}, {step:?}, {:?}", seen.all());
            }
            assert_eq!(story.now.must.len(), 10);
        }
    }
}
