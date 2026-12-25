//! Where the music is: what the owner adds, the places that the library knows, and songs whose file is gone. The rules
//! are M6 to M8 of `library/SPEC.md`, and the messages are in `mac/BRIDGE.md`.
use super::{Catalog, Step, check, message, song_id};
use decks_analyse::identify;
use decks_home::Home;
use decks_types::AudioId;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// What the owner has added, until a look has gone through all of it. The library itself only knows a folder when the
// first files of it are saved, and Decks can end before that, or in the middle.
const PENDING: &str = "pending-folders.json";
/// The window adds to it while a look takes away.
static WRITER: Mutex<()> = Mutex::new(());

pub(super) fn pending(dir: &Path) -> Result<Vec<PathBuf>, String> {
    match fs::read(dir.join(PENDING)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|why| format!("Can't read the folders waiting for a scan. {why}"))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(format!("Can't read the folders waiting for a scan. {err}")),
    }
}

/// Changes the list in one step. Readers see either complete list.
pub(super) fn change_pending(dir: &Path, change: impl FnOnce(&mut Vec<PathBuf>)) -> Result<(), String> {
    let _writer = WRITER.lock().unwrap_or_else(|broken| broken.into_inner());
    let old = pending(dir)?;
    let mut paths = old.clone();
    change(&mut paths);
    if paths == old {
        return Ok(());
    }
    let save = || -> std::io::Result<()> {
        let path = dir.join(PENDING);
        if paths.is_empty() {
            return fs::remove_file(path);
        }
        let bytes = serde_json::to_vec(&paths)?;
        let tmp = dir.join(format!("{PENDING}.{}.tmp", std::process::id()));
        let _ = fs::remove_file(&tmp);
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&bytes).and_then(|()| file.sync_all()).and_then(|()| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    };
    save().map_err(|err| format!("Can't save the folders waiting for a scan. {err}"))
}

/// Writes down what the owner adds, so that nothing is forgotten when Decks ends now.
pub(super) fn remember(dir: &Path, places: &[PathBuf]) -> Result<(), String> {
    change_pending(dir, |waiting| {
        for place in places {
            if !waiting.contains(place) {
                waiting.push(place.clone());
            }
        }
    })
}

/// The whole paths of what the owner chose, written down. `find` is the song that the owner looks for, if any: a file
/// with another sound is refused, because it would be another song, without the corrections and playlists of this one.
pub fn chosen(dir: &Path, places: &[PathBuf], find: &Value) -> Result<Vec<PathBuf>, String> {
    let mut whole = Vec::with_capacity(places.len());
    for place in places {
        match place.canonicalize() {
            Ok(place) => whole.push(place),
            Err(err) if places.len() == 1 => return Err(format!("Can't open {}. {err}", place.display())),
            // It vanished since the hand took it. The others are still there.
            Err(_) => {}
        }
    }
    if whole.is_empty() {
        return Err("Nothing of this is there any more.".into());
    }
    if let Some(id) = find.as_str() {
        let id = song_id(id)?;
        for file in whole.iter().filter(|place| place.is_file()) {
            if identify(file)?.id != id {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                return Err(format!(
                    "{name} has another sound, so Decks takes it for another song. Add it with Add music."
                ));
            }
        }
    }
    check(dir)?;
    // The library may not be there yet, when this is the first music.
    fs::create_dir_all(dir).map_err(|err| format!("Can't use {}. {err}", dir.display()))?;
    remember(dir, &whole)?;
    Ok(whole)
}

/// All folders of the library, also those that wait for their first look.
pub(crate) fn folders(dir: &Path, home: &Home) -> Result<Vec<PathBuf>, String> {
    let mut folders = home.folders().map_err(message)?;
    for place in pending(dir)? {
        if !folders.contains(&place) && !place.is_file() {
            folders.push(place);
        }
    }
    Ok(folders)
}

/// Takes a folder or a single file out of the library, with the songs that have no other file. Nothing on the disk
/// changes. Whoever calls this has the library for itself: a look that runs would bring it back.
pub fn leave(dir: &Path, place: &Path) -> Result<Value, String> {
    check(dir)?;
    let waits = pending(dir)?.iter().any(|waiting| waiting.starts_with(place));
    change_pending(dir, |waiting| waiting.retain(|one| !one.starts_with(place)))?;
    let mut home = Home::open(dir).map_err(message)?;
    match home.leave(place) {
        Ok(songs) => Ok(json!({"songs": songs.len()})),
        // It had no look yet.
        Err(_) if waits => Ok(json!({"songs": 0})),
        Err(why) => Err(message(why)),
    }
}

impl Catalog {
    /// Where the music is, and where the songs were that have no file now.
    pub(super) fn music(&self) -> Result<Value, String> {
        let entries = self.home.entries().map_err(message)?;
        let (known, waiting) = (folders(&self.dir, &self.home)?, pending(&self.dir)?);
        // One inside another one is a part of it.
        let outer: Vec<&PathBuf> =
            known.iter().filter(|one| !known.iter().any(|other| other != *one && one.starts_with(other))).collect();
        let alone = self.home.single_files().map_err(message)?;
        let mut count = vec![0; outer.len()];
        for entry in &entries {
            for (n, folder) in outer.iter().enumerate() {
                count[n] += usize::from(entry.files.iter().any(|file| file.starts_with(folder)));
            }
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let folders: Vec<Value> = outer
            .iter()
            .zip(count)
            .map(|(folder, songs)| {
                let there = fs::read_dir(folder).is_ok();
                json!({"place": text(folder), "songs": songs, "there": there, "waits": waiting.contains(folder)})
            })
            .collect();

        let last = self.home.last_places().map_err(message)?;
        let mut files = Vec::new();
        let mut missing = Vec::new();
        for entry in &entries {
            let id = entry.song.id;
            if entry.files.iter().any(|file| file.is_file()) {
                files.extend(
                    entry
                        .files
                        .iter()
                        .filter(|file| alone.contains(file))
                        .map(|file| json!({"place": text(file), "id": id.to_string()})),
                );
                continue;
            }
            // The last look still saw some of them. Those are the best places to look at.
            let mut places: Vec<&PathBuf> = entry.files.iter().chain(last.get(&id).into_iter().flatten()).collect();
            let mut once = HashSet::new();
            places.retain(|place| once.insert(*place));
            let of = places.iter().find_map(|place| outer.iter().find(|folder| place.starts_with(folder)));
            let away = of.is_some_and(|folder| fs::read_dir(folder).is_err());
            let places: Vec<String> = places.into_iter().map(|place| text(place)).collect();
            missing.push(json!({
                "id": id.to_string(), "places": places, "folder": of.map(|folder| text(folder)), "away": away
            }));
        }
        Ok(json!({"folders": folders, "files": files, "missing": missing}))
    }

    /// Takes songs without a file out of the library. Undo takes it back.
    pub(super) fn take_out(&mut self, args: &Value) -> Result<Value, String> {
        let ids = args["ids"].as_array().map(Vec::as_slice).unwrap_or_default();
        let ids = ids.iter().map(|id| song_id(id.as_str().unwrap_or_default())).collect::<Result<Vec<AudioId>, _>>()?;
        let out = self.home.take_out(&ids).map_err(message)?;
        if out.is_empty() && !ids.is_empty() {
            return Err("The files of these songs are there. Look for new music to see them again.".into());
        }
        let count = out.len();
        self.remember(Step::TakenOut(out));
        let mut answer = self.playlists()?;
        answer["songs"] = json!(count);
        Ok(answer)
    }

    pub(super) fn take_in(&mut self, ids: &[AudioId]) -> Result<Value, String> {
        self.home.take_in(ids).map_err(message)?;
        let mut answer = self.playlists()?;
        answer["songs"] = json!(ids.len());
        Ok(answer)
    }
}
