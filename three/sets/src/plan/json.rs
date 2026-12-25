//! A plan for a person, and for a program that isn't written in Rust.

use super::{Drift, Failure, Life, Plan, Song, What, Who};
use mixer_core::Channel;
use serde_json::{Value, json};

fn letter(channel: Channel) -> &'static str {
    if channel == Channel::A { "A" } else { "B" }
}

impl What {
    /// One word, and whom it is about.
    pub fn words(self) -> (&'static str, Option<&'static str>) {
        let whom = |who| match who {
            Who::Player(channel) => letter(channel),
            Who::Mixer => "mixer",
        };
        match self {
            What::Crash(who) => ("crash", Some(whom(who))),
            What::Freeze(who) => ("freeze", Some(whom(who))),
            What::Cable(channel) => ("cable", Some(letter(channel))),
            What::Card => ("card", None),
            What::CardStalls => ("card_stalls", None),
            What::Hands => ("hands", None),
            What::Stick(channel) => ("stick", Some(letter(channel))),
            What::Disk => ("disk", None),
            What::Busy => ("busy", None),
        }
    }
}

/// `1:02:03.45`, or `2:03.45` in the first hour.
pub fn clock(at: f64) -> String {
    let hundredths = (at * 100.0).round() as u64;
    let (hours, minutes, seconds) = (hundredths / 360_000, hundredths / 6000 % 60, hundredths % 6000);
    let rest = format!("{:02}.{:02}", seconds / 100, seconds % 100);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest}") } else { format!("{minutes}:{rest}") }
}

impl Plan {
    pub fn json(&self) -> Result<Value, String> {
        let life = |life: &Life| -> Result<Value, String> {
            Ok(json!({
                "at": life.at,
                "until": life.until,
                "first": self.songs[life.first].name,
                "script": script(life, &self.songs)?,
            }))
        };
        let lives = |lives: &[Life]| lives.iter().map(life).collect::<Result<Vec<_>, _>>();
        let drift = |drift: &Drift| drift.iter().map(|(at, much)| json!([at, much])).collect::<Vec<_>>();
        let failure = |f: &Failure| {
            let (what, who) = f.what.words();
            json!({ "at": f.at, "lasts": f.lasts, "what": what, "who": who, "moment": f.moment })
        };
        Ok(json!({
            "seed": self.seed,
            "seconds": self.seconds,
            "songs": self.songs.iter().map(|s| json!({ "name": s.name, "on": letter(s.on) })).collect::<Vec<_>>(),
            "lives": { "A": lives(&self.lives[0])?, "B": lives(&self.lives[1])? },
            "turns": self.turns.iter()
                .map(|t| json!([t.at, format!("{:?}", t.control), t.value]))
                .collect::<Vec<_>>(),
            "failures": self.failures.iter().map(failure).collect::<Vec<_>>(),
            "drifts": {
                "A": drift(&self.drifts[0]),
                "B": drift(&self.drifts[1]),
                "card": drift(&self.drifts[2]),
            },
            "diary": self.diary.iter().map(|(at, words)| json!([at, words])).collect::<Vec<_>>(),
        }))
    }

    /// The diary, with the numbers of the set above it.
    pub fn text(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let steps: usize = self.lives.iter().flatten().map(|life| life.steps.len()).sum();
        let _ = writeln!(
            out,
            "Set {}: {} long, {} songs, {} presses on the players, {} turns on the mixer, {} failures.\n",
            self.seed,
            clock(self.seconds),
            self.songs.len(),
            steps,
            self.turns.len(),
            self.failures.len()
        );
        for (at, words) in &self.diary {
            let _ = writeln!(out, "{:>11}  {words}", clock(*at));
        }
        out
    }
}

/// Empty until `script.rs` is there.
fn script(_life: &Life, _songs: &[Song]) -> Result<String, String> {
    Ok(String::new())
}
