//! Cuts the power in the middle of a write, pulls the stick out, and damages files, on disposable disks. The rules are
//! in `../SPEC.md`.
//!
//! Everything that needs a disk only runs on GitHub's machines, as root, on image files that it made itself.
#![forbid(unsafe_code)]

mod cuts;
mod damage;
mod day;
mod dice;
mod disk;
mod judge;
mod log;
mod pulled;
mod ways;

use disk::Format;
use std::process::ExitCode;

const HELP: &str = "\
decks-torture COMMAND name=value ...

  cuts     records a day, and tries the disk after each write of it, and with some of the writes missing
  moment   tries one of these moments again, and says more about it
  lying    the same record, on a stick that ignores flushes
  again    cuts the power, goes on, and cuts it a second time
  pulled   takes the disk away while it is written
  reading  can't read the disk for a short time, while nobody writes
  damage   damages files (needs no disk and no root)
  unread   some files can't be read for a while (needs no disk, and not root)

  way=own|whole|bad-one-copy|bad-no-flush|bad-rename|bad-one-flush|bad-music-last|bad-early
  format=fat32|exfat   seed=1
  cuts: more=1500 (so many with missing writes, after every single one in order)   part=1/4 (every fourth one)
        on=yes (also goes on with the day for a wrong way)
  moment: moment=NUMBER, and the words of `cuts`   keep=FOLDER (writes the disk of this moment there)
  again: rounds=12   second=60   pulled: rounds=60   repair=yes (before each use)   reading: mount=ro|rw   damage: rounds=4";

/// The words after the command.
pub struct Options(Vec<(String, String)>);

impl Options {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    pub fn number(&self, name: &str, usual: usize) -> usize {
        self.get(name).map_or(usual, |text| text.parse().unwrap_or_else(|_| panic!("{name} isn't a number: {text}")))
    }

    pub fn way(&self) -> &str {
        self.get("way").unwrap_or("own")
    }

    pub fn format(&self) -> Format {
        match self.get("format").unwrap_or("fat32") {
            "fat32" => Format::Fat32,
            "exfat" => Format::Exfat,
            other => panic!("Unknown format: {other}"),
        }
    }
}

fn main() -> ExitCode {
    let mut words = std::env::args().skip(1);
    let command = words.next().unwrap_or_default();
    let options = Options(
        words
            .map(|word| {
                let (name, value) = word.split_once('=').unwrap_or_else(|| panic!("Not name=value: {word}"));
                (name.to_owned(), value.to_owned())
            })
            .collect(),
    );
    let good = match command.as_str() {
        "cuts" => cuts::cuts(&options),
        "moment" => cuts::moment(&options),
        "lying" => cuts::lying(&options),
        "again" => cuts::again(&options),
        "pulled" => pulled::pulled(&options),
        "reading" => pulled::reading(&options),
        "damage" => damage::damage(&options),
        "unread" => damage::unread(&options),
        _ => {
            eprintln!("{HELP}");
            false
        }
    };
    if good { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
