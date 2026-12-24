//! Cuts the power in the middle of a write, on disposable disks. The rules are in `../SPEC.md`, and what came out is in
//! `../notes/05-power-cuts.md`.
//!
//! Everything that needs a disk only runs on GitHub's machines, as root, on image files that it made itself.
#![forbid(unsafe_code)]

mod cuts;
mod damage;
mod dice;
mod disk;
mod judge;
mod log;
mod pulled;
mod ways;
mod work;

use disk::Format;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
library-torture COMMAND name=value ...

  cuts     records a series of writes, and tries the disk after each of them, and with some of them missing
  lying    the same record, on a stick that ignores flushes
  again    cuts the power, goes on, and cuts it a second time
  pulled   takes the disk away while it is used
  damage   damages files (needs no disk and no root)
  unread   some files can't be read for a while (needs no disk, and not root)
  go-on    writes on a mounted stick after a cut, or looks at it afterwards
  write    does the series in a folder, without any cut
  check    says whether a folder is right after some steps of the series
  replay   does the series again, and writes the disk of one moment as a file

  way=own-copies|sqlite-copies|sqlite-journal|sqlite-wal|bad-one-copy|bad-no-flush|bad-rename|bad-one-flush|
      rename-and-flush
  format=fat32|exfat   songs=300   seed=1   moments=1500   series=usual|new-life   keep=FOLDER
  pulled: rounds=60   careful=yes (writes nothing more after an error)   repair=yes (before each use)   damage: rounds=300
  write and check: stick=FOLDER   check: done=STEPS doing=yes|no
  go-on: stick=FOLDER part=1|2 done=STEPS doing=yes|no (as `replay` says) look=yes|no
  replay: moment=NUMBER out=FILE, and the same words as for `cuts`";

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
        self.get("way").unwrap_or("own-copies")
    }

    pub fn format(&self) -> Format {
        match self.get("format").unwrap_or("fat32") {
            "fat32" => Format::Fat32,
            "exfat" => Format::Exfat,
            other => panic!("Unknown format: {other}"),
        }
    }

    pub fn series(&self) -> work::Series {
        let (seed, songs) = (self.number("seed", 1) as u64, self.number("songs", 300));
        match self.get("series").unwrap_or("usual") {
            "usual" => work::Series::usual(seed, songs),
            "new-life" => work::Series::new_life(seed, songs),
            other => panic!("Unknown series: {other}"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        PathBuf::from(self.get(name).unwrap_or_else(|| panic!("{name}= is missing")))
    }
}

fn write(options: &Options) -> bool {
    let (way, series) = (ways::way(options.way()), options.series());
    let stick = options.path("stick");
    for (at, step) in series.steps.iter().enumerate() {
        println!("{at}: {step:?}");
        series.take(&way, step, &stick).unwrap();
    }
    true
}

fn check(options: &Options) -> bool {
    let (way, series) = (ways::way(options.way()), options.series());
    let done = options.number("done", series.steps.len());
    let doing = options.get("doing") == Some("yes");
    let expect = series.expect(&work::Known::default(), 0, done, doing);
    let seen = judge::look(&way, &options.path("stick"), &expect, &series.libraries);
    println!("library: {:?}, {}", seen.library.0, seen.library.1);
    println!("corrections: {:?}, {}", seen.corrections.0, seen.corrections.1);
    seen.worst() < judge::Class::Broken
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
        "lying" => cuts::lying(&options),
        "again" => cuts::again(&options),
        "pulled" => pulled::pulled(&options),
        "damage" => damage::damage(&options),
        "unread" => damage::unread(&options),
        "go-on" => cuts::go_on(&options, &options.path("stick")),
        "write" => write(&options),
        "check" => check(&options),
        "replay" => cuts::replay(&options, Path::new(options.get("out").unwrap_or("moment.img"))),
        _ => {
            eprintln!("{HELP}");
            false
        }
    };
    if good { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
