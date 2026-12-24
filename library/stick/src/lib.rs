//! USB sticks: which ones are there, the repair before the first write, and every write on them. The rules are in
//! `../SPEC.md`, "The stick".
#![forbid(unsafe_code)]

mod ready;

pub use ready::Ready;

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
