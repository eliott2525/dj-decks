// A comparison only. No path in this module can obtain a decks_stick::Ready.
use decks_home::{Home, Pack};
use decks_stick::{Format, Stick};
use decks_types::{Library, Song};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

#[derive(Default)]
pub struct Drives(Vec<Stick>);

impl Drives {
    pub fn list(&mut self) -> Result<Value, String> {
        self.0 = Stick::all().map_err(|e| e.0)?;
        Ok(Value::Array(self.0.iter().enumerate().map(|(index, stick)| {
            let about = stick.about();
            json!({"id":index.to_string(), "name":about.name, "path":about.folder, "format":about.format.to_string()})
        }).collect()))
    }

    pub fn preview(&self, dir: &Path, id: &str) -> Result<Value, String> {
        let stick = id.parse::<usize>().ok().and_then(|i| self.0.get(i)).ok_or("Choose a drive first.")?;
        if let Some(reason) = stick.why_not() {
            return Err(reason.0);
        }
        let about = stick.about();
        let current = Stick::at(&about.folder).map_err(|e| e.0)?;
        let now = current.about();
        if now.device != about.device || now.name != about.name || now.size != about.size || now.format != about.format
        {
            return Err("The drive changed. Refresh and choose it again.".into());
        }
        let home = Home::open(dir).map_err(|e| e.0)?;
        let pack = home.pack(None).map_err(|e| e.0)?;
        let mut warnings = Vec::new();
        if now.read_only {
            warnings.push("The drive is locked for writing.".into());
        }
        let previous = match decks_store::read(&now.folder) {
            Ok(read) => {
                if read.older
                    || home
                        .stick_number(read.library.stick)
                        .map_err(|e| e.0)?
                        .is_some_and(|last| last > read.library.number)
                {
                    warnings.push("Only an older library is readable. Check the drive before using it.".into());
                }
                read.library
            }
            Err(decks_store::Problem::Nothing) => {
                warnings.push("No Decks library found. If there was one, player corrections may be lost.".into());
                Library::default()
            }
            Err(e) => return Err(e.to_string()),
        };
        let notes = decks_store::corrections::read(&now.folder).map_err(|e| e.to_string())?;
        if notes.damaged > 0 {
            warnings.push(format!("{} player correction files could not be read.", notes.damaged));
        }
        if !notes.all.is_empty() || !previous.corrections.is_empty() {
            warnings
                .push("Corrections on the drive have not been imported. This compares track membership only.".into());
        }
        Ok(compare(&pack, &previous, &now.format, now.free, warnings))
    }
}

fn compare(pack: &Pack, old: &Library, format: &Format, free: u64, mut warnings: Vec<String>) -> Value {
    if format == &Format::Fat32 {
        warnings
            .push("FAT32 can lose music or player corrections on a brief disconnect under Linux. Prefer exFAT.".into());
    }
    if !pack.left_out.is_empty() {
        warnings.push(format!(
            "{} sources are missing or changed. Reconnect any offline disks and rescan.",
            pack.left_out.len()
        ));
    }
    let ids = |lib: &Library| lib.songs.iter().map(|s| s.id).collect::<HashSet<_>>();
    let (here, there) = (ids(&pack.library), ids(old));
    let name = |s: &Song| if s.artist.is_empty() { s.title.clone() } else { format!("{} · {}", s.artist, s.title) };
    let add: Vec<_> = pack.library.songs.iter().filter(|s| !there.contains(&s.id)).map(name).collect();
    let remove: Vec<_> = old.songs.iter().filter(|s| !here.contains(&s.id)).map(name).collect();
    let bytes = pack
        .library
        .songs
        .iter()
        .zip(&pack.files)
        .filter(|(s, _)| !there.contains(&s.id))
        .try_fold(0u64, |sum, (_, file)| sum.checked_add(file.metadata().ok()?.len()));
    if bytes.is_none_or(|needed| needed > free) {
        warnings.push("Free space may not cover even the new music files.".into());
    }
    if !remove.is_empty() {
        warnings.push("A whole-library export would drop the listed tracks. Check missing sources first.".into());
    }
    json!({"add":add, "remove":remove, "keep":here.intersection(&there).count(), "warnings":warnings})
}

#[cfg(test)]
mod tests {
    use super::*;
    use decks_types::AudioId;

    fn song(n: u8) -> Song {
        Song {
            id: AudioId([n; 16]),
            title: n.to_string(),
            artist: String::new(),
            album: String::new(),
            genre: String::new(),
            place: String::new(),
            size: 0,
            sum: [0; 16],
            seconds: 1.0,
            found_grid: None,
            beats_doubt: false,
            bar_doubt: true,
            found_key: None,
            key_doubt: true,
            added: 0,
            damage: Default::default(),
        }
    }

    #[test]
    fn compares_ids_without_access_to_a_drive() {
        let old = Library { songs: vec![song(1), song(2)], ..Default::default() };
        let mut pack = Pack::default();
        pack.library.songs = vec![song(2), song(3)];
        pack.left_out.push(song(1).id);
        let result = compare(&pack, &old, &Format::Fat32, 0, vec![]);
        assert_eq!(result["add"], json!(["3"]));
        assert_eq!(result["remove"], json!(["1"]));
        assert_eq!(result["keep"], 1);
        assert!(result["warnings"].to_string().contains("FAT32"));
        assert!(result["warnings"].to_string().contains("missing"));
    }
}
