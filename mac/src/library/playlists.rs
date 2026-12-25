//! Playlists and the search, for any page. The rules are P1 to P10 and F1 to F4 of `library/SPEC.md`, and the messages are
//! in `mac/BRIDGE.md`. Nothing here knows how the page looks.

use super::{Catalog, Step, UNKNOWN, message, song_id};
use decks_home::{Home, Kind, List, ListId};
use decks_store::search::{Ask, Memory, Sort};
use decks_types::{AudioId, Key, Library};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

const MOST_STEPS: usize = 500;
/// Each step keeps a copy of the playlists that it changed. All of them together have no more places than this: 40 MB.
const MOST_PLACES: usize = 2_000_000;

/// The songs in the order that the search counts them, and what it knows about them.
pub(super) type Search = (Vec<AudioId>, Memory);

impl Catalog {
    pub(super) fn playlist_request(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        let home = &mut self.home;
        let name = || args["name"].as_str().ok_or("Give the playlist a name.");
        let id = || own(&args["id"]);
        let before = || match &args["before"] {
            Value::Null => Ok(None),
            number => item(number).map(Some),
        };
        let mut made = None;
        let edit = match op {
            "playlistMake" => home.make_list(name()?, &songs(&args["ids"])?).map(|(id, edit)| {
                made = Some(id.to_string());
                edit
            }),
            "playlistName" => home.rename_list(id()?, name()?),
            "playlistDelete" => home.delete_list(id()?),
            "playlistBack" => home.bring_back(id()?),
            "playlistPlace" => {
                let before = (!args["before"].is_null()).then(|| own(&args["before"])).transpose()?;
                home.place_list(id()?, before)
            }
            "playlistAdd" => home.add_to_list(id()?, &songs(&args["ids"])?, before()?, args["twice"] == true),
            "playlistMove" => home.move_in_list(id()?, &items(&args["items"])?, before()?),
            "playlistRemove" => home.take_from_list(id()?, &items(&args["items"])?),
            _ => return Err("Unknown library request.".into()),
        };
        let edit = edit.map_err(message)?;
        if !edit.is_empty() {
            self.remember(Step::Playlists(edit));
        }
        let mut answer = self.playlists()?;
        answer["made"] = made.into();
        Ok(answer)
    }

    pub(super) fn remember(&mut self, step: Step) {
        self.undo.push(step);
        let size = |step: &Step| match step {
            Step::Correction(_) => 0,
            Step::TakenOut(songs) => songs.len(),
            Step::Playlists(edit) => edit.places(),
        };
        let mut places: usize = self.undo.iter().map(size).sum();
        while self.undo.len() > MOST_STEPS || places > MOST_PLACES && self.undo.len() > 1 {
            places -= size(&self.undo.remove(0));
        }
    }

    /// All playlists as they are now. The page gets the same after each command, so it never has to work out a change.
    pub(super) fn playlists(&self) -> Result<Value, String> {
        let lists = self.home.lists().map_err(message)?;
        let lists: Vec<Value> = lists
            .into_iter()
            .map(|List { name, kind, songs, items }| {
                let (which, items) = match kind {
                    Kind::Own(_) => ("own", Some(items)),
                    Kind::Folder(_) => ("folder", None),
                    Kind::File(_) => ("file", None),
                };
                let ids: Vec<String> = songs.iter().map(AudioId::to_string).collect();
                json!({"key": key(&kind), "name": name, "kind": which, "ids": ids, "items": items})
            })
            .collect();
        let deleted = self.home.deleted_lists().map_err(message)?.into_iter();
        let deleted: Vec<Value> = deleted
            .map(|list| json!({"key": list.id.to_string(), "name": list.name, "count": list.items.len()}))
            .collect();
        Ok(json!({"playlists": lists, "deleted": deleted, "canUndo": !self.undo.is_empty()}))
    }

    /// The files that may hold the cover of a song. Reading one can take long, so another thread does it.
    pub fn files(&mut self, id: &str) -> Result<Vec<PathBuf>, String> {
        let id = song_id(id)?;
        self.known(id)?;
        Ok(self.entries.get(&id).ok_or(UNKNOWN)?.files.clone())
    }

    /// The songs that fit, found by the same code as on the player.
    pub(super) fn search(&mut self, args: &Value) -> Result<Value, String> {
        let sort = match args["sort"].as_str() {
            None => None,
            Some("artist") => Some(Sort::Artist),
            Some("title") => Some(Sort::Title),
            Some("bpm") => Some(Sort::Bpm),
            Some("added") => Some(Sort::Added),
            Some(_) => return Err("Sort by artist, title, bpm or added.".into()),
        };
        let bpm = match &args["bpm"] {
            Value::Null => None,
            both => Some(both[0].as_f64().zip(both[1].as_f64()).ok_or("Give the slowest and the fastest tempo.")?),
        };
        let goes_with = match &args["goesWith"] {
            Value::Null => None,
            key => Some(key.as_str().and_then(Key::parse).ok_or("Choose a valid key.")?),
        };
        let words = args["words"].as_str().unwrap_or_default().into();
        let ask = Ask { words, bpm, goes_with, sort: sort.unwrap_or_default(), limit: usize::MAX, ..Ask::default() };

        if self.search.is_none() {
            self.search = Some(memory(&self.home)?);
        }
        let (songs, memory) = self.search.as_ref().ok_or(UNKNOWN)?;
        let found: Vec<AudioId> = memory.find(&ask).songs.iter().map(|place| songs[*place as usize]).collect();
        let Some(wanted) = args["playlist"].as_str() else {
            let ids: Vec<String> = found.iter().map(AudioId::to_string).collect();
            return Ok(json!({"ids": ids, "items": null}));
        };

        let lists = self.home.lists().map_err(message)?;
        let list = lists.into_iter().find(|list| key(&list.kind) == wanted);
        let list = list.ok_or("This playlist isn't in the library any more.")?;
        let rank: HashMap<AudioId, usize> = found.into_iter().enumerate().map(|(n, id)| (id, n)).collect();
        // In the order of the playlist, when nobody asks for another one.
        let mut places: Vec<usize> = (0..list.songs.len()).filter(|n| rank.contains_key(&list.songs[*n])).collect();
        if sort.is_some() {
            places.sort_by_key(|n| rank[&list.songs[*n]]);
        }
        let ids: Vec<String> = places.iter().map(|n| list.songs[*n].to_string()).collect();
        let items: Option<Vec<u32>> = places.iter().map(|n| list.items.get(*n).copied()).collect();
        Ok(json!({"ids": ids, "items": items}))
    }
}

fn memory(home: &Home) -> Result<Search, String> {
    let (songs, shown): (Vec<_>, Vec<_>) =
        home.entries().map_err(message)?.into_iter().map(|entry| (entry.song, entry.shown)).unzip();
    let ids = songs.iter().map(|song| song.id).collect();
    let library = Library { songs, ..Library::default() };
    Ok((ids, Memory::new(&library, &shown).map_err(|why| why.to_string())?))
}

/// Who a playlist is, also after a restart. A folder or file that moves is another one.
fn key(kind: &Kind) -> String {
    match kind {
        Kind::Own(id) => id.to_string(),
        Kind::Folder(path) => format!("folder:{}", path.display()),
        Kind::File(path) => format!("file:{}", path.display()),
    }
}

fn own(value: &Value) -> Result<ListId, String> {
    let id = value.as_str().and_then(ListId::parse);
    id.ok_or_else(|| "Only a playlist that you made can be changed. Copy the songs into one first.".into())
}

fn songs(value: &Value) -> Result<Vec<AudioId>, String> {
    let ids = value.as_array().map(Vec::as_slice).unwrap_or_default();
    ids.iter().map(|id| song_id(id.as_str().unwrap_or_default())).collect()
}

fn item(value: &Value) -> Result<u32, String> {
    value.as_u64().and_then(|n| n.try_into().ok()).ok_or_else(|| "Choose a place in the playlist.".into())
}

fn items(value: &Value) -> Result<Vec<u32>, String> {
    value.as_array().ok_or("Choose places in the playlist.")?.iter().map(item).collect()
}

#[cfg(test)]
mod tests;
