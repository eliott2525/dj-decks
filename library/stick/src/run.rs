//! Everything that asks the system something goes through here, so that a test can play a Mac or a Linux computer.

use std::fmt::Debug;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What a program said.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    /// `-1` when it was killed.
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Answer {
    pub fn good(&self) -> bool {
        self.code == 0
    }

    /// All of it, in one line, short enough to show.
    pub fn short(&self) -> String {
        let text = format!("{} {}", self.err, self.out);
        let words: Vec<&str> = text.split_whitespace().collect();
        let text: String = words.join(" ").chars().take(300).collect();
        if text.is_empty() { format!("it ended with {}", self.code) } else { text.trim_end_matches('.').to_owned() }
    }

    /// The program wasn't allowed to do it.
    pub fn no_right(&self) -> bool {
        let text = format!("{}{}", self.out, self.err).to_lowercase();
        // Apple's repair program says NO WRITE when it could only open the disk for reading.
        ["permission denied", "not permitted", "no write", "not authorized", "must be root"]
            .iter()
            .any(|t| text.contains(t))
    }
}

pub trait Run: Debug + Send + Sync {
    /// Runs a program of the system and waits for its end.
    fn run(&self, program: &str, words: &[&str]) -> io::Result<Answer>;
    /// A small text file of the system, like `/proc/self/mountinfo`.
    fn text(&self, path: &Path) -> io::Result<String>;
    /// The place without links.
    fn real(&self, path: &Path) -> io::Result<PathBuf>;
    /// The names in a folder of the system.
    fn names(&self, folder: &Path) -> io::Result<Vec<String>>;
}

/// This computer.
#[derive(Debug)]
pub struct Here;

impl Run for Here {
    fn run(&self, program: &str, words: &[&str]) -> io::Result<Answer> {
        let out = Command::new(program)
            .args(words)
            // Only programs of the system, and in English. Some users don't have the `sbin` folders in their list.
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Ok(Answer { code: out.status.code().unwrap_or(-1), out: text(&out.stdout), err: text(&out.stderr) })
    }

    fn text(&self, path: &Path) -> io::Result<String> {
        Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        path.canonicalize()
    }

    fn names(&self, folder: &Path) -> io::Result<Vec<String>> {
        std::fs::read_dir(folder)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect()
    }
}
