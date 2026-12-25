//! The files that the tool writes. Nothing is ever written over what it reads, or onto the stick of the Mac.

use crate::os;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What a run reads, so nothing may replace it.
pub struct Taken {
    files: Vec<PathBuf>,
    /// The folder of the Mac on a stick, or the whole stick. Nothing may be written there.
    folder: Option<PathBuf>,
}

impl Taken {
    pub fn new(mut files: Vec<PathBuf>, folder: Option<PathBuf>) -> Taken {
        // The text can go to a file too.
        files.extend(["/dev/stdout", "/dev/stderr"].map(PathBuf::from).into_iter().filter(|path| path.is_file()));
        Taken { files, folder }
    }

    /// Opens a file for what we write, before anybody waits for a run. `name` is its option. It stays open, because who
    /// reads a pipe stops when it closes. What is in the file stays there until there is something new.
    pub fn open(&mut self, name: &str, path: &Path) -> Result<File, String> {
        let full = |path: &Path| path.canonicalize().or_else(|_| std::path::absolute(path)).ok();
        // One file can have two names.
        let same =
            |a: &Path, b: &Path| full(a) == full(b) || os::file_id(a).is_some_and(|id| os::file_id(b) == Some(id));
        if self.files.iter().any(|other| same(other, path)) {
            return Err(format!("'{name}' would write over '{}', which this run also uses", path.display()));
        }
        if let Some(folder) = self.folder.as_ref().filter(|folder| is_inside(path, folder)) {
            let place = if folder.ends_with(decks_stick::FOLDER) { "into the folder DECKS of" } else { "onto" };
            return Err(format!("'{name}' would write {place} the stick, which belongs to the Mac"));
        }
        // One of them can be in that folder.
        if self.folder.is_some() && os::has_several_names(path) {
            return Err(format!(
                "'{name}' needs a file with one name, and '{}' has several (hard links)",
                path.display()
            ));
        }
        let pipe = os::is_pipe(path);
        if pipe && name == "--save" {
            return Err(format!("'--save' needs an ordinary file, and '{}' is a pipe", path.display()));
        }
        self.files.push(path.to_path_buf());
        os::open_to_write(path).map_err(|err| {
            let why = if pipe { ", so perhaps nobody reads this pipe" } else { "" };
            format!("can't write '{}': {err}{why}", path.display())
        })
    }
}

/// Replaces what is in the file.
pub fn write_report(file: &mut File, text: &str) -> std::io::Result<()> {
    // Only an ordinary file has a length.
    if file.metadata()?.is_file() {
        file.set_len(0)?;
    }
    file.write_all(text.as_bytes())
}

/// Whether this file is in this folder or below it, or would be. Asks for the numbers of the folders, because one folder
/// can have several names, and FAT32 doesn't care about large and small letters.
fn is_inside(file: &Path, folder: &Path) -> bool {
    let wanted = os::folder_id(folder);
    let is_it = |above: &Path| os::folder_id(above) == wanted;
    wanted.is_some() && real_folder(file).is_some_and(|real| real.ancestors().any(is_it))
}

/// The folder in which a file is, or in which opening it to write would make it. A link can lead to a file that isn't
/// there yet, so this follows links one by one. `None` when nothing can be written there.
fn real_folder(file: &Path) -> Option<PathBuf> {
    let mut file = std::path::absolute(file).ok()?;
    // Linux follows at most 40, and macOS 32.
    for _ in 0..=40 {
        let folder = file.parent()?.canonicalize().ok()?;
        match file.read_link() {
            Ok(to) => file = folder.join(to),
            Err(_) => return Some(folder),
        }
    }
    None
}
