//! USB sticks: which ones are there, the repair before the first write, and every write on them. The rules are in
//! `../SPEC.md`, "The stick".
//!
//! ```no_run
//! # fn main() -> Result<(), decks_stick::Problem> {
//! let stick = decks_stick::Stick::at("/Volumes/MY STICK".as_ref())?;
//! let ready = stick.make_ready()?; // Takes it off, repairs it, and mounts it again.
//! ready.make_folder("")?;
//! ready.write_over("LIBRARY.1", &[b"a library"])?;
//! let ready = ready.again()?; // From here on, reading comes from the stick, and not from memory.
//! ready.eject()
//! # }
//! ```
#![forbid(unsafe_code)]

mod linux;
mod mac;
#[cfg(test)]
mod played;
mod ready;
mod run;
mod stick;

pub use ready::Ready;
pub use stick::{About, Format, Stick};

/// Why something didn't work. The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}

/// The only folder that we use on a stick.
pub const FOLDER: &str = "DECKS";
