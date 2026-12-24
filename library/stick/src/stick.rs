//! The sticks that are there, and the repair. What is different on a Mac and on Linux is in `mac.rs` and `linux.rs`.

use crate::run::{Here, Run};
use crate::{Problem, Ready};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How the files are kept on a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Format {
    Fat32,
    Exfat,
    /// One that we never write on, with its name.
    Other(String),
}

impl std::fmt::Display for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Format::Fat32 => "FAT32",
            Format::Exfat => "exFAT",
            Format::Other(name) => name,
        })
    }
}

/// What the owner sees of a stick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// Its top folder. It can be another one after each time that the stick is mounted.
    pub folder: PathBuf,
    pub name: String,
    pub format: Format,
    /// The room for everything, and what is free, in bytes.
    pub size: u64,
    pub free: u64,
    /// The one partition that is meant, like `/dev/disk4s1` or `/dev/sda1`.
    pub device: String,
    /// It is open for reading only now.
    pub read_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A USB stick, a card or an outside disk.
    Outside,
    /// A file that looks like a disk. Only a test uses one.
    Image,
    /// A disk of the computer itself.
    Inside,
}

/// A disk that is mounted now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub about: About,
    pub kind: Kind,
    /// The whole disk that the partition is on.
    pub whole: String,
    /// The number that was given to this file system when it was made. Empty when the system doesn't say it.
    pub volume: String,
    /// The number that Linux gives a disk each time that it is put in. Empty on a Mac.
    pub turn: String,
    /// The disk itself can't be written, whoever asks: a card with its lock switch on.
    pub locked: bool,
    /// Whose files they are, as Linux was told when it was mounted. It stays like that. Empty on a Mac.
    pub keep: Vec<String>,
}

/// What a system can do with disks.
pub(crate) trait System: Debug + Send + Sync {
    /// All that are mounted, and that have a kind other than `Inside`.
    fn all(&self) -> Result<Vec<Found>, Problem>;
    /// The disk that has this top folder. `None` when nothing is mounted exactly there. The folder has no links in it.
    fn at(&self, folder: &Path) -> Result<Option<Found>, Problem>;
    /// The same partition, as it is mounted now. `None` when it isn't.
    fn now(&self, found: &Found) -> Result<Option<Found>, Problem>;
    /// Whether this folder is on a disk of the network.
    fn network(&self, folder: &Path) -> bool;
    /// Only this partition. It is fine when it isn't mounted.
    fn unmount(&self, found: &Found) -> Result<(), Problem>;
    /// Only this partition, and only while it isn't mounted. `Ok` means that no error is left.
    fn repair(&self, found: &Found) -> Result<(), Problem>;
    fn mount(&self, found: &Found) -> Result<(), Problem>;
    /// All partitions of the disk.
    fn eject(&self, found: &Found) -> Result<(), Problem>;
}

fn this_system() -> Arc<dyn System> {
    let run: Arc<dyn Run> = Arc::new(Here);
    if cfg!(target_os = "macos") { Arc::new(crate::mac::Mac(run)) } else { Arc::new(crate::linux::Linux(run)) }
}

/// Bytes that are free for files, for whoever asks.
pub(crate) fn free(folder: &Path) -> std::io::Result<u64> {
    let room = rustix::fs::statvfs(folder)?;
    Ok(room.f_bavail * room.f_frsize)
}

/// A stick, a card or an outside disk that is mounted now. Nothing can be written before [`Stick::make_ready`].
#[derive(Debug, Clone)]
pub struct Stick {
    found: Found,
    /// The owner said that a disk image is fine.
    test: bool,
    system: Arc<dyn System>,
}

impl Stick {
    /// Every stick, card or outside disk that is mounted now, also those that we can't use. See [`Stick::why_not`].
    pub fn all() -> Result<Vec<Stick>, Problem> {
        Stick::all_of(this_system())
    }

    /// The stick whose top folder this is, or a clear reason why we can't write there (rule S2).
    pub fn at(folder: &Path) -> Result<Stick, Problem> {
        Stick::at_of(this_system(), folder, false)
    }

    /// The same, but a disk image is also fine, because the owner said that this is a test. A disk inside the computer
    /// never is.
    pub fn test_image(folder: &Path) -> Result<Stick, Problem> {
        Stick::at_of(this_system(), folder, true)
    }

    pub(crate) fn all_of(system: Arc<dyn System>) -> Result<Vec<Stick>, Problem> {
        let found = system.all()?.into_iter().filter(|found| found.kind == Kind::Outside);
        Ok(found.map(|found| Stick { found, test: false, system: system.clone() }).collect())
    }

    pub(crate) fn at_of(system: Arc<dyn System>, folder: &Path, test: bool) -> Result<Stick, Problem> {
        let shown = folder.display();
        let top = folder.canonicalize().map_err(|err| {
            Problem(format!("{shown} can't be opened: {err}. Is the stick in, and is this its folder?"))
        })?;
        let Some(found) = system.at(&top)? else {
            let around = system.all()?.into_iter().find(|found| top.starts_with(&found.about.folder));
            return Err(Problem(match around {
                Some(found) => format!(
                    "{shown} is a folder on the stick \"{}\". Give the top folder of the stick: {}",
                    found.about.name,
                    found.about.folder.display()
                ),
                None if system.network(&top) => format!(
                    "{shown} is on a disk of the network. We only write on a USB stick, a card or an outside disk that \
                     is connected to this computer."
                ),
                None => format!(
                    "{shown} isn't the top folder of a stick. We only write on a USB stick, a card or an outside disk."
                ),
            }));
        };
        let stick = Stick { found, test, system };
        stick.why_not().map_or(Ok(stick), Err)
    }

    pub fn about(&self) -> &About {
        &self.found.about
    }

    /// Why we never write on this one, or `None` when we can. The text says what to do.
    pub fn why_not(&self) -> Option<Problem> {
        let About { name, format, folder, .. } = &self.found.about;
        let text = match (self.found.kind, format) {
            (Kind::Inside, _) => format!(
                "{} is a disk of this computer itself. We only write on a USB stick, a card or an outside disk.",
                folder.display()
            ),
            (Kind::Image, _) if !self.test => {
                format!("\"{name}\" is a disk image, which is a file and no stick. Put in a USB stick or a card.")
            }
            (_, Format::Other(other)) => format!(
                "\"{name}\" uses {other}. The player can only use FAT32 and exFAT. Take another stick or card that has \
                 one of these. Nothing on this one was changed."
            ),
            _ if self.found.locked => format!(
                "\"{name}\" can't be written, because it is locked. A card, and its adapter, can have a small switch on \
                 the side. Take it out, move the switch away from LOCK, and put it in again."
            ),
            _ => return None,
        };
        Some(Problem(text))
    }

    /// Takes the stick off, repairs it, mounts it again, and looks whether it is the same one (rule S4). It takes some
    /// seconds, and longer on a large stick with many files. When it fails, nothing may be written, and the stick is
    /// mounted again if that is possible.
    pub fn make_ready(self) -> Result<Ready, Problem> {
        let stick = self.off_and_on(true)?;
        Ready::repaired(stick)
    }

    /// Takes it off and mounts it again without a repair, for someone who only reads: then what is read comes from the
    /// stick, and not from the memory of the computer (rule S7).
    pub fn again(self) -> Result<Stick, Problem> {
        self.off_and_on(false)
    }

    /// Takes it off, so that it can be pulled out.
    pub fn eject(self) -> Result<(), Problem> {
        self.system.eject(&self.found)
    }

    /// Whether it is still mounted at the same folder.
    pub(crate) fn is_here(&self) -> Result<(), Problem> {
        match self.system.now(&self.found)? {
            Some(now) if now.about.folder == self.found.about.folder => self.is_same(Some(now)),
            _ => Err(self.gone()),
        }
    }

    pub(crate) fn off_and_on(self, repair: bool) -> Result<Stick, Problem> {
        // Some time may have gone by since we found it.
        self.is_same(self.system.now(&self.found)?)?;
        if repair {
            self.why_not().map_or(Ok(()), Err)?;
        }
        let worked = self.take_off(repair);
        // Whatever happened, the owner should see his stick again.
        let back = self.system.mount(&self.found);
        let now = match (worked, back) {
            (Err(problem), Ok(())) => return Err(problem),
            (Err(problem), Err(_)) => {
                return Err(Problem(format!(
                    "{problem} Then it couldn't be opened again. Take it out and put it in again."
                )));
            }
            (Ok(()), Err(problem)) => return Err(problem),
            (Ok(()), Ok(())) => self.system.now(&self.found)?,
        };
        self.is_same(now.clone())?;
        let Some(found) = now else { return Err(self.gone()) };
        if repair && found.about.read_only {
            return Err(Problem(format!(
                "\"{}\" can only be read after the repair. Take it out and put it in again. If that doesn't help, use \
                 another stick.",
                found.about.name
            )));
        }
        Ok(Stick { found, ..self })
    }

    fn take_off(&self, repair: bool) -> Result<(), Problem> {
        for _ in 0..3 {
            self.system.unmount(&self.found)?;
            if !repair {
                return Ok(());
            }
            self.system.repair(&self.found)?;
            // Another program may have mounted it in the meantime. A repair of a disk in use does harm, so do it again.
            if self.system.now(&self.found)?.is_none() {
                return Ok(());
            }
        }
        Err(Problem(format!(
            "Another program opens \"{}\" again and again while we repair it. Close the programs that look after sticks, \
             and try again.",
            self.about().name
        )))
    }

    /// Whether this is still the disk that we found, and not another one that has its name or its place now.
    fn is_same(&self, now: Option<Found>) -> Result<(), Problem> {
        let Some(now) = now else { return Err(self.gone()) };
        let same = |old: &str, new: &str| old == new || old.is_empty() || new.is_empty();
        let (old, new) = (&self.found, &now);
        if old.about.device == new.about.device
            && old.kind == new.kind
            && old.about.format == new.about.format
            && old.about.size == new.about.size
            && same(&old.volume, &new.volume)
            && same(&old.turn, &new.turn)
        {
            return Ok(());
        }
        Err(Problem(format!(
            "There is another stick now where \"{}\" was. Nothing was written on it. Look which stick is in, and try again.",
            self.about().name
        )))
    }

    fn gone(&self) -> Problem {
        Problem(format!("\"{}\" isn't there any more. Put it in again, and try again.", self.about().name))
    }
}

/// The text for a program that isn't installed, or that can't be started.
pub(crate) fn cant_start(program: &str, err: &std::io::Error) -> Problem {
    Problem(match (err.kind(), program) {
        (std::io::ErrorKind::NotFound, "fsck.exfat") => "The program that repairs exFAT is missing. Install it with \
            `sudo apt install exfatprogs`, and try again. Nothing was written."
            .into(),
        (std::io::ErrorKind::NotFound, "fsck.fat") => "The program that repairs FAT32 is missing. Install it with \
            `sudo apt install dosfstools`, and try again. Nothing was written."
            .into(),
        _ => format!("The program {program} of this computer can't be started: {err}."),
    })
}

/// Another program holds the stick.
pub(crate) fn in_use(name: &str, by: Option<&str>) -> Problem {
    let who = by.map_or("Another program".to_owned(), |by| format!("The program {by}"));
    Problem(format!(
        "{who} still uses \"{name}\", so it can't be taken off. Close its files, windows and terminals, and try again. \
         Nothing was written."
    ))
}

/// The repair ended, and something is still wrong.
pub(crate) fn not_repaired(name: &str, said: &str) -> Problem {
    Problem(format!(
        "\"{name}\" has errors that couldn't all be repaired, so nothing was written. You can still read it: copy what \
         you need from it, and use another stick. The repair program said: {said}."
    ))
}

/// This user may not repair it. The command gives him the right until the stick is pulled out.
pub(crate) fn no_right(name: &str, devices: &str) -> Problem {
    Problem(format!(
        "You don't have the right to repair \"{name}\", so nothing was written. Type this in a terminal, and then try \
         again:\nsudo chown \"$(id -un)\" {devices}\nIt holds until you take the stick out."
    ))
}
