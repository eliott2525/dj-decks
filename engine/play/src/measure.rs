//! `deck-play load`: loads songs like a deck does, without playing them, and puts the times next to the goals of chapter 5.

use crate::machine;
use crate::os;
use crate::outputs::{Taken, write_report};
use crate::report::{print, say};
use crate::script::short;
use crate::songs::{Song, Wanted};
use crate::stick::Shelf;
use crate::times::rounded;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// From the choice of a song, in milliseconds. From `ROADMAP.md`, chapter 5.
const SOUND_GOAL: f64 = 500.0;
const WHOLE_GOAL: f64 = 2000.0;
/// Other endings of a name are not for the report, because they can be a part of the title.
const KINDS: [&str; 9] = ["aac", "aif", "aiff", "flac", "m4a", "mp3", "mp4", "ogg", "wav"];
/// So much of a file must come from the disk itself before its times count as cold.
const COLD: f64 = 0.95;

#[derive(Debug, Default, PartialEq)]
struct Asked {
    stick: Option<PathBuf>,
    cold: bool,
    json: Option<PathBuf>,
    songs: Vec<OsString>,
}

impl Asked {
    fn read(args: Vec<OsString>) -> Result<Asked, String> {
        let mut asked = Asked::default();
        let mut args = args.into_iter();
        let mut only_songs = false;
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy().into_owned();
            let mut value =
                || args.next().filter(|value| !value.is_empty()).ok_or(format!("'{text}' needs a value after it"));
            match text.as_str() {
                _ if only_songs => asked.songs.push(arg),
                "--" => only_songs = true,
                "--cold" => asked.cold = true,
                "--stick" => asked.stick = Some(value()?.into()),
                "--json" => asked.json = Some(value()?.into()),
                _ if text.starts_with("--") => return Err(format!("'load' has no option '{}'", short(&text))),
                _ => asked.songs.push(arg),
            }
        }
        if asked.songs.is_empty() && asked.stick.is_none() {
            return Err("'load' needs music files, or '--stick STICK' for all songs of a stick".into());
        }
        Ok(asked)
    }
}

/// `Ok` says whether each song could be played, was the right file, and kept to the goals.
pub fn load(args: Vec<OsString>) -> Result<bool, String> {
    let asked = Asked::read(args)?;
    let shelf = asked.stick.as_deref().map(Shelf::open).transpose()?;
    let wanted = match &shelf {
        Some(shelf) if asked.songs.is_empty() => Wanted::all(shelf),
        _ => {
            let read = asked.songs.iter().map(|name| Wanted::read(name, shelf.as_ref(), (None, None)));
            read.collect::<Result<_, _>>()?
        }
    };
    if wanted.iter().any(|wanted| wanted.file.as_os_str().is_empty()) {
        return Err("'load' needs a music file, because a track that is made up is always there".into());
    }
    let to_errors = asked.json.as_deref() == Some(Path::new("-"));
    let mut taken =
        Taken::new(wanted.iter().flat_map(Wanted::files).collect(), shelf.as_ref().map(|shelf| shelf.top().into()));
    let json_path = asked.json.as_deref().filter(|_| !to_errors);
    let mut json_file = json_path.map(|path| taken.open("--json", path)).transpose()?;
    say(
        to_errors,
        "Milliseconds after the choice of the song. The goals are 500 for the first sound, and 2000 for all.\n",
    );
    say(to_errors, "first sound  file read  all decoded  from the disk  song\n");

    let (mut good, mut loads) = (true, Vec::new());
    for wanted in wanted {
        let (name, file) = (wanted.name(), wanted.file.clone());
        let size = file.metadata().map_or(0, |about| about.len());
        // A file that can't be opened says so when it is loaded.
        let forgotten = !asked.cold || os::forget_file(&file).is_ok();
        let before = os::read_from_disk();
        let mut song = Song::choose(wanted, None);
        let played = song.wait(true);
        let from_disk = before.zip(os::read_from_disk()).map(|(before, after)| after.saturating_sub(before));
        let part = from_disk.map(|bytes| (bytes as f64 / size.max(1) as f64).min(1.0));
        let mut load = song.json();
        let millis = |key: &str| load[key].as_f64();
        let keeps = |key: &str, goal: f64| millis(key).is_some_and(|millis| millis <= goal);
        let in_time = keeps("first_sound_ms", SOUND_GOAL) && keeps("whole_ms", WHOLE_GOAL);
        let shown = |key: &str| millis(key).map_or_else(|| "-".to_string(), |millis| format!("{millis:.0}"));
        let mut line = format!(
            "{:>11}  {:>9}  {:>11}  {:>13}  {name}",
            shown("first_sound_ms"),
            shown("read_ms"),
            shown("whole_ms"),
            part.map_or_else(|| "not known".to_string(), |part| format!("{:.0}%", part * 100.0)),
        );
        match (&played, load["file"].as_str()) {
            (Err(why), _) => line += &format!(". REFUSED: {why}"),
            (_, Some(state @ ("changed" | "unreadable"))) => {
                line += &format!(". The file is {state}, so it gets no beats")
            }
            _ if !in_time => line += ". SLOWER than the goal",
            _ => {}
        }
        let cold = !asked.cold || (forgotten && part.is_none_or(|part| part >= COLD));
        if !cold && played.is_ok() {
            line += ". NOT COLD: the system still had it in memory";
        }
        say(to_errors, &format!("{line}\n"));
        good &= played.is_ok() && cold && in_time && !matches!(load["file"].as_str(), Some("changed" | "unreadable"));
        load["mb"] = json!(rounded(size as f64 / 1e6));
        load["seconds"] = json!(song.seconds().map(rounded));
        load["kind"] = json!(file.extension().and_then(|end| KINDS.iter().find(|kind| end.eq_ignore_ascii_case(kind))));
        load["from_disk"] = json!(part.map(rounded));
        loads.push(load);
    }
    let report = json!({
        "tool": "deck-play", "kind": "load", "format": 1,
        "version": env!("DECK_VERSION"),
        "machine": machine::describe(),
        "goals": {"first_sound_ms": SOUND_GOAL, "whole_ms": WHOLE_GOAL},
        "asked_cold": asked.cold,
        "loads": Value::Array(loads),
    });
    if let Some(path) = &asked.json {
        let text = format!("{report:#}\n");
        let written = match &mut json_file {
            Some(file) => write_report(file, &text),
            None => print(&text),
        };
        written.map_err(|err| format!("the JSON couldn't be written to '{}': {err}", path.display()))?;
    }
    Ok(good)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_of_load() {
        let read = |line: &str| Asked::read(line.split_whitespace().map(OsString::from).collect());
        let all = read("--cold --stick usb --json r.json one -- --two").unwrap();
        assert!(all.cold && all.stick == Some("usb".into()) && all.json == Some("r.json".into()));
        assert_eq!(all.songs, ["one", "--two"]);
        assert!(read("--stick usb").is_ok());
        for wrong in ["", "--cold", "--loud a.wav", "a.wav --json", "--stick"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
