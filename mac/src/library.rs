//! The window's view of the Mac library. Only the catalog worker owns this
//! connection and the Undo history. Preparation opens its own connection.
#[cfg(test)]
pub mod fixture;
pub mod music;
#[cfg(test)]
mod music_tests;
mod playlists;
pub mod prepare;
#[cfg(test)]
mod tests;

pub use prepare::{Look, News, add, listen, quick};

use base64::prelude::{BASE64_STANDARD, Engine};
use decks_analyse::{DECODER, beats_version};
use decks_home::{Edit, Entry, Home, Problem};
use decks_types::{AudioId, Field, Grid, Heads, Key, Stamp, What, settle};
use decks_wave::{PER_SECOND, Wave};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Catalog {
    home: Home,
    dir: PathBuf,
    model: Option<PathBuf>,
    // Refreshed on list. A waveform, play or correction needs just one song.
    entries: HashMap<AudioId, Entry>,
    undo: Vec<Step>,
    /// Made by the first search after a change.
    search: Option<playlists::Search>,
}

/// What Undo takes back.
enum Step {
    Correction(Undo),
    Playlists(Edit),
    /// Songs without a file that the owner took out of the library.
    TakenOut(Vec<AudioId>),
}

#[derive(Clone, Copy)]
struct Undo {
    id: AudioId,
    stamp: Stamp,
    before: What,
    decoder: u32,
    previous: Option<Stamp>,
}

/// What a deck needs to know about a song, with the corrections of the owner.
#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub seconds: f64,
    pub grid: Option<Grid>,
}

fn message(problem: Problem) -> String {
    problem.0
}

fn song_id(text: &str) -> Result<AudioId, String> {
    AudioId::parse(text).ok_or_else(|| "Choose a song from the library.".into())
}

const UNKNOWN: &str = "This song isn't in the library. Refresh the list.";
const CHANGED: &str = "This correction changed elsewhere. Refresh the list before editing again.";

/// A missing library with existing backups is a recovery case, never a new library (M5).
pub fn check(dir: &Path) -> Result<(), String> {
    if !dir.join("library.sqlite").metadata().is_ok_and(|m| m.len() > 0)
        && !Home::backups(dir).map_err(message)?.is_empty()
    {
        return Err("The library is missing or empty. Restore a backup with decks-library before continuing.".into());
    }
    Ok(())
}

impl Catalog {
    pub fn open(dir: &Path, model: Option<&Path>) -> Result<Self, String> {
        Ok(Self {
            home: Home::open(dir).map_err(message)?,
            dir: dir.into(),
            model: model.map(PathBuf::from),
            entries: HashMap::new(),
            undo: Vec::new(),
            search: None,
        })
    }

    pub fn request(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        match op {
            "list" => self.list(),
            "undo" => self.undo(),
            "search" => self.search(args),
            "playlists" => self.playlists(),
            "music" => self.music(),
            "takeOut" => self.take_out(args),
            _ if op.starts_with("playlist") => self.playlist_request(op, args),
            "wave" | "edit" => {
                let id = song_id(args["id"].as_str().unwrap_or_default())?;
                self.known(id)?;
                if op == "wave" {
                    return self.wave(id);
                }
                let what = edit(args)?;
                self.verified(id)?;
                self.change(id, what, None)
            }
            _ => Err("Unknown library request.".into()),
        }
    }

    fn list(&mut self) -> Result<Value, String> {
        let entries = self.home.entries().map_err(message)?;
        let model = self.has_model();
        let mut tracks = Vec::with_capacity(entries.len());
        self.entries.clear();
        self.search = None;
        for entry in entries {
            tracks.push(track(&entry, available(&entry), model));
            self.entries.insert(entry.song.id, entry);
        }
        let folders: Vec<_> = music::folders(&self.dir, &self.home)?
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        // Move the large arrays directly into the response.
        let mut list = self.playlists()?;
        list["folders"] = json!(folders);
        list["model"] = model.into();
        list["tracks"] = Value::Array(tracks);
        Ok(list)
    }

    fn has_model(&self) -> bool {
        self.model.as_deref().is_some_and(Path::is_file)
    }

    /// Reads one song again, because something new was found out about it. `None` when the library doesn't have it.
    pub fn refresh(&mut self, id: AudioId) -> Result<Option<Value>, String> {
        let Some(entry) = self.home.entry(id).map_err(message)? else { return Ok(None) };
        let track = track(&entry, available(&entry), self.has_model());
        self.entries.insert(id, entry);
        self.search = None;
        Ok(Some(track))
    }

    pub fn preview(&self, id: &str) -> Result<crate::audio::Source, String> {
        self.verified(song_id(id)?)
    }

    /// The file of a song, checked, and what the decks show and use of it.
    pub fn song(&mut self, id: &str) -> Result<(crate::audio::Source, Song), String> {
        let id = song_id(id)?;
        self.known(id)?;
        let source = self.verified(id)?;
        let Entry { song, shown, .. } = &self.entries[&id];
        let (title, artist) = (song.title.clone(), song.artist.clone());
        Ok((source, Song { id: id.to_string(), title, artist, seconds: song.seconds, grid: shown.grid }))
    }

    /// The beats of a song as they are now, if the library has it.
    pub fn grid(&self, id: &str) -> Option<Option<Grid>> {
        self.entries.get(&AudioId::parse(id)?).map(|entry| entry.shown.grid)
    }

    fn known(&mut self, id: AudioId) -> Result<(), String> {
        if !self.entries.contains_key(&id) {
            let entry = self.home.entry(id).map_err(message)?.ok_or(UNKNOWN)?;
            self.entries.insert(id, entry);
        }
        Ok(())
    }

    fn verified(&self, id: AudioId) -> Result<crate::audio::Source, String> {
        let loaded;
        let entry = match self.entries.get(&id) {
            Some(entry) => entry,
            // Also allow playback before the first list request.
            None => {
                loaded = self.home.entry(id).map_err(message)?.ok_or(UNKNOWN)?;
                &loaded
            }
        };
        entry
            .files
            .iter()
            .filter_map(|path| crate::audio::Source::snapshot(path))
            .find(|source| self.home.still(id, &source.path))
            .ok_or_else(|| "The song is missing or its sound has changed. Reconnect its disk and rescan.".into())
    }

    fn wave(&self, id: AudioId) -> Result<Value, String> {
        let Some(bytes) = self.home.wave(id).map_err(message)? else {
            return Ok(Value::Null);
        };
        let wave = Wave::from_bytes(&bytes).map_err(|_| "The saved waveform is damaged.")?;
        let data: Vec<u8> = wave.columns.iter().flat_map(|c| [c.peak, c.low, c.mid, c.high]).collect();
        Ok(json!({"rate": PER_SECOND, "data": BASE64_STANDARD.encode(data)}))
    }

    fn undo(&mut self) -> Result<Value, String> {
        let edit = match self.undo.last().ok_or("There is nothing to undo.")? {
            Step::Correction(last) => {
                let last = *last;
                if let Err(why) = self.verified(last.id) {
                    // Its disk may come back. Until then, the steps of this song wait below all others.
                    let of_it = |step: &Step| matches!(step, Step::Correction(one) if one.id == last.id);
                    let (mut steps, others): (Vec<_>, Vec<_>) =
                        std::mem::take(&mut self.undo).into_iter().partition(of_it);
                    steps.extend(others);
                    self.undo = steps;
                    return Err(why);
                }
                return self.change(last.id, last.before, Some(last));
            }
            Step::Playlists(edit) => edit,
            Step::TakenOut(ids) => {
                let ids = ids.clone();
                self.undo.pop();
                return self.take_in(&ids);
            }
        };
        let done = self.home.take_back(edit).map_err(message)?;
        // Also when it can't be taken back any more. Otherwise nothing before it ever could.
        self.undo.pop();
        done.ok_or("This playlist was changed somewhere else since then. It stays as it is.")?;
        self.playlists()
    }

    /// Whoever calls this has checked the file of the song.
    fn change(&mut self, id: AudioId, what: What, undo: Option<Undo>) -> Result<Value, String> {
        let model = self.has_model();
        let entry = self.entries.get_mut(&id).ok_or(UNKNOWN)?;
        let field = what.field();
        let grid = self.home.said(id, Field::Grid).map_err(message)?;
        let key = self.home.said(id, Field::Key).map_err(message)?;
        let heads = match field {
            Field::Grid => grid.as_ref(),
            Field::Key => key.as_ref(),
        };
        let gone = undo.is_some_and(|last| {
            !heads.is_some_and(|heads| heads.all().len() == 1 && heads.first().stamp == last.stamp)
        });
        if gone {
            // It can never be taken back any more. The steps before it can.
            self.undo.pop();
        }
        if heads.is_some_and(Heads::disagree) {
            return Err("Two devices disagree. Resolve this field in decks-library before editing it.".into());
        }
        let previous = heads.map(Heads::first);
        let before = previous.map_or(What::Found(field), |one| one.what);
        if gone {
            return Err(CHANGED.into());
        }
        if undo.is_none() {
            // Another program can correct a song while it is on screen.
            let shown = entry.shown;
            let expected = match field {
                Field::Grid if shown.grid_by_owner => What::Grid(shown.grid),
                Field::Key if shown.key_by_owner => What::Key(shown.key),
                _ => What::Found(field),
            };
            if before != expected {
                return Err(CHANGED.into());
            }
        }

        let old_decoder = previous.map_or(DECODER, |one| one.decoder);
        // Changing just the tempo doesn't confirm the old decoder's timing.
        let decoder = match (undo, before, what) {
            (Some(last), _, _) => last.decoder,
            (_, What::Grid(Some(old)), What::Grid(Some(new))) if old.first == new.first && old.bpm != new.bpm => {
                old_decoder
            }
            _ => DECODER,
        };
        let saved = self.home.correct_as(id, what, decoder).map_err(message)?;
        if let Some(last) = undo {
            self.undo.pop();
            // Undo writes a fresh correction. An earlier Undo for this same
            // field must now recognize its replacement, even across other edits.
            if let Some(prior) = last.previous
                && let Some(stamp) = self.undo.iter_mut().rev().find_map(|step| match step {
                    Step::Correction(step) if step.stamp == prior => Some(&mut step.stamp),
                    _ => None,
                })
            {
                *stamp = saved.stamp;
            }
        } else {
            self.remember(Step::Correction(Undo {
                id,
                stamp: saved.stamp,
                before,
                decoder: old_decoder,
                previous: previous.map(|one| one.stamp),
            }));
        }
        self.search = None;
        let entry = self.entries.get_mut(&id).ok_or(UNKNOWN)?;

        let changed = settle([&saved]);
        entry.shown = entry.song.shown(
            |which| {
                if which == field {
                    changed.get(&(id, field))
                } else if which == Field::Grid {
                    grid.as_ref()
                } else {
                    key.as_ref()
                }
            },
            DECODER,
        );
        Ok(json!({"track": track(entry, true, model), "canUndo": !self.undo.is_empty()}))
    }
}

fn edit(args: &Value) -> Result<What, String> {
    let value = &args["value"];
    match args["field"].as_str() {
        Some("resetGrid") => Ok(What::Found(Field::Grid)),
        Some("resetKey") => Ok(What::Found(Field::Key)),
        Some("key") => {
            let key = value.as_str().and_then(Key::parse).ok_or("Choose a valid key.")?;
            Ok(What::Key(Some(key)))
        }
        Some("grid") => {
            let first = value["first"].as_f64().ok_or("Give the time of a beat in seconds.")?;
            let grid = Grid {
                bpm: value["bpm"].as_f64().ok_or("Give the tempo in BPM.")?,
                // SQLite stores both signs of zero as +0. The checksum needs the same bits.
                first: if first == 0.0 { 0.0 } else { first },
                bar: value["bar"].as_bool().ok_or("Say whether this beat starts a bar.")?,
            };
            if !grid.possible() {
                return Err("Use a tempo from 1 to 1000 BPM and a beat within the song.".into());
            }
            Ok(What::Grid(Some(grid)))
        }
        _ => Err("Choose a correction to the beats or key.".into()),
    }
}

/// Don't read every audio file to show the list. Verify the actual sound against the id at the point of use.
fn available(entry: &Entry) -> bool {
    entry.files.iter().any(|file| file.is_file())
}

/// What the song still waits for: its first analysis, or the AI model when there is one. Neither is a question for the
/// owner.
fn waiting(entry: &Entry, model: bool) -> Option<&'static str> {
    if entry.missing.iter().any(|(_, reason)| reason.is_none()) {
        return Some("analysis");
    }
    (model && entry.beats_version < beats_version(true)).then_some("model")
}

fn track(entry: &Entry, available: bool, model: bool) -> Value {
    let (song, shown) = (&entry.song, entry.shown);
    let grid = shown.grid.map(|grid| json!({"first": grid.first, "bpm": grid.bpm, "bar": grid.bar}));
    let wheel = shown.key.map(|key| {
        let (number, letter) = key.wheel();
        format!("{number}{letter}")
    });
    let waiting = waiting(entry, model);
    let (review, issues) = issues(entry, available, waiting.is_some());
    json!({
        "id": song.id.to_string(), "title": song.title, "artist": song.artist,
        "album": song.album, "seconds": song.seconds, "grid": grid,
        "key": shown.key.map(|key| key.to_string()), "wheel": wheel,
        "review": review, "issues": issues, "gridEdited": shown.grid_by_owner,
        "keyEdited": shown.key_by_owner, "available": available, "waiting": waiting
    })
}

fn issues(entry: &Entry, available: bool, waiting: bool) -> (Option<&'static str>, Vec<String>) {
    let shown = entry.shown;
    let mut review = None;
    let mut issues = Vec::new();
    // One short label in the list. Keep every detail for the editor.
    let mut warn = |label, detail| {
        review.get_or_insert(label);
        issues.push(detail);
    };
    if !available {
        warn("File missing", "The file is missing or its disk is disconnected.".into());
    }
    // What is wrong with the file comes before every doubt: it is the only label that the list shows.
    let damage = entry.song.damage;
    if damage.cut {
        warn("Cut short", "The file stops too early.".into());
    }
    if damage.silent > 0.0 {
        warn("Damaged audio", format!("{:.2} seconds of damaged audio are silent.", damage.silent));
    }
    for (name, reason) in &entry.missing {
        if let Some(reason) = reason {
            warn("Analysis failed", format!("Missing {name}. {reason}"));
        }
    }
    // These doubts are only of the first pass, and the AI model will answer them. What the owner set stays as it is.
    let open = waiting && !shown.grid_by_owner;
    if shown.beats_doubt && !open {
        if shown.grid.is_some() {
            warn("Check grid", "The beats may be wrong.".into());
        } else {
            warn("No beat grid", "No steady beat found.".into());
        }
    }
    if let Some(grid) = shown.grid.filter(|_| !open) {
        if !grid.bar {
            warn("Find first beat", "The first beat of the bar is unknown.".into());
        } else if shown.bar_doubt {
            warn("Check first beat", "The first beat of the bar may be wrong.".into());
        }
    }
    if shown.key_doubt {
        warn("Check key", "The key may be wrong.".into());
    }
    if shown.grid_disagrees {
        warn("Grid conflict", "Two devices disagree about the beats.".into());
    }
    if shown.key_disagrees {
        warn("Key conflict", "Two devices disagree about the key.".into());
    }
    if shown.grid_other_decoder {
        warn("Check timing", "These beats were corrected with a different decoder. Check their timing.".into());
    }
    (review, issues)
}
