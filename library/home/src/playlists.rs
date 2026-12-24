//! The playlists that the owner makes (rules P4 to P10). They belong to what the owner said, like the corrections: no
//! analysis and no look through a folder ever reads, changes or deletes one.
//!
//! Each playlist is one row with a checksum, and each command reads all rows, changes them in memory, and writes those
//! that are different now, all of them or none. So a command can only break a rule in one place: [`Home::change_lists`].

use crate::home::DAMAGED;
use crate::waves::sum;
use crate::{Home, Problem};
use decks_types::AudioId;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashSet;
use std::fmt;
use std::time::SystemTime;
use unicode_normalization::UnicodeNormalization;

/// `items`: 20 bytes for each place, its number and the song. `next`: the number of the next new place. `changes` goes up
/// with each change. `gone`: when the owner deleted it, in seconds since 1970, or 0. `sum` is a checksum of the whole row.
///
/// Older programs don't know this table, so it needs no new number for the format. They leave it alone, except when one of
/// them goes back to a backup: then the playlists are only in the file that it sets aside.
const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS own_lists (
        id BLOB PRIMARY KEY, name TEXT NOT NULL, place INTEGER NOT NULL, items BLOB NOT NULL, next INTEGER NOT NULL,
        changes INTEGER NOT NULL, gone INTEGER NOT NULL, sum INTEGER NOT NULL
    ) STRICT;
";

/// More than anybody needs. A mistake in a program must not fill the disk.
const MOST_ITEMS: usize = 50_000;
const MOST_LISTS: usize = 5_000;
/// In letters.
const LONGEST_NAME: usize = 200;

/// Who a playlist of the owner is. A new name or another order doesn't change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListId(pub [u8; 16]);

impl fmt::Display for ListId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        AudioId(self.0).fmt(f)
    }
}

impl ListId {
    /// Reads what [`ListId`] prints: 32 signs, small letters.
    pub fn parse(text: &str) -> Option<ListId> {
        AudioId::parse(text).map(|id| ListId(id.0))
    }
}

/// One place in a playlist. A song can be there twice, so a command says the number and not the song. The number stays
/// when the place moves, and no other place of this playlist ever gets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Item {
    pub number: u32,
    pub song: AudioId,
}

/// A playlist of the owner, also with the songs whose files are gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnList {
    pub id: ListId,
    pub name: String,
    pub items: Vec<Item>,
}

/// What one command changed, so that it can be taken back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edit(Vec<(Option<List>, List)>);

impl Edit {
    /// The playlists that are different now, also a deleted one.
    pub fn lists(&self) -> impl Iterator<Item = ListId> {
        self.0.iter().map(|(_, now)| now.id)
    }

    /// Nothing is different, so there is nothing to take back.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many places of playlists it keeps, for whoever has to limit the memory. One takes 20 bytes.
    pub fn places(&self) -> usize {
        self.0.iter().map(|(old, new)| old.as_ref().map_or(0, |old| old.items.len()) + new.items.len()).sum()
    }
}

/// A row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct List {
    id: ListId,
    name: String,
    place: i64,
    items: Vec<Item>,
    next: u32,
    changes: i64,
    gone: i64,
}

impl List {
    /// What the owner sees of it.
    fn looks_like(&self, other: &List) -> bool {
        (&self.name, self.place, &self.items, self.gone) == (&other.name, other.place, &other.items, other.gone)
    }

    fn packed_items(&self) -> Vec<u8> {
        self.items.iter().flat_map(|item| [&item.number.to_le_bytes()[..], &item.song.0].concat()).collect()
    }

    fn check(&self) -> i64 {
        let numbers = [self.place, self.next.into(), self.changes, self.gone, self.name.len() as i64];
        let mut bytes = self.id.0.to_vec();
        bytes.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
        bytes.extend(self.name.as_bytes());
        bytes.extend(self.packed_items());
        sum(&bytes)
    }

    /// `None` when the checksum doesn't fit.
    fn read(row: &Row) -> rusqlite::Result<Option<List>> {
        let (items, rest) = row.get_ref(3)?.as_blob().unwrap_or_default().as_chunks::<20>();
        let item =
            |[a, b, c, d, song @ ..]: [u8; 20]| Item { number: u32::from_le_bytes([a, b, c, d]), song: AudioId(song) };
        let list = List {
            id: ListId(row.get(0)?),
            name: row.get(1)?,
            place: row.get(2)?,
            items: items.iter().copied().map(item).collect(),
            next: row.get(4)?,
            changes: row.get(5)?,
            gone: row.get(6)?,
        };
        Ok((rest.is_empty() && list.check() == row.get::<_, i64>(7)?).then_some(list))
    }

    fn write(&self, change: &Connection) -> rusqlite::Result<()> {
        let sql = "INSERT INTO own_lists VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT (id) DO UPDATE SET
                   name = ?2, place = ?3, items = ?4, next = ?5, changes = ?6, gone = ?7, sum = ?8";
        let all = params![
            self.id.0,
            self.name,
            self.place,
            self.packed_items(),
            self.next,
            self.changes,
            self.gone,
            self.check()
        ];
        change.prepare_cached(sql)?.execute(all).map(drop)
    }

    /// Puts these songs before this place, or at the end.
    fn put(&mut self, songs: &[AudioId], before: Option<u32>) -> Result<(), Problem> {
        let at = self.at(before)?;
        let last = u32::try_from(songs.len()).ok().and_then(|more| self.next.checked_add(more));
        let numbers = self.next..last.ok_or_else(too_long)?;
        self.next = numbers.end;
        let new = numbers.zip(songs).map(|(number, song)| Item { number, song: *song });
        self.items.splice(at..at, new);
        Ok(())
    }

    fn at(&self, before: Option<u32>) -> Result<usize, Problem> {
        match before {
            None => Ok(self.items.len()),
            Some(number) => self.items.iter().position(|item| item.number == number).ok_or_else(moved_on),
        }
    }

    /// Takes these places out and gives them back, in the order that they had.
    fn take(&mut self, numbers: &[u32]) -> Result<Vec<Item>, Problem> {
        let wanted: HashSet<u32> = numbers.iter().copied().collect();
        let (taken, stay): (Vec<_>, Vec<_>) = self.items.iter().partition(|item| wanted.contains(&item.number));
        if taken.len() < wanted.len() {
            return Err(moved_on());
        }
        self.items = stay;
        Ok(taken)
    }
}

fn moved_on() -> Problem {
    Problem("This playlist has changed. Look at it again.".into())
}

fn too_long() -> Problem {
    Problem(format!("A playlist can't have more than {MOST_ITEMS} songs."))
}

fn unknown() -> Problem {
    Problem("This playlist isn't in the library any more.".into())
}

fn living(lists: &mut [List], id: ListId) -> Result<&mut List, Problem> {
    lists.iter_mut().find(|list| list.id == id && list.gone == 0).ok_or_else(unknown)
}

/// Makes the table in a library from before it. Only for whoever writes into the library now.
pub(crate) fn make_table(change: &Connection) -> rusqlite::Result<()> {
    change.execute_batch(TABLE)
}

pub(crate) fn has_table(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'own_lists')", [], |row| row.get(0))
}

/// All rows, in the order of the owner, also the deleted ones. A damaged one is an error: nobody may lose it in silence.
pub(crate) fn all_lists(db: &Connection) -> Result<Vec<List>, Problem> {
    if !has_table(db)? {
        return Ok(Vec::new());
    }
    let mut rows = db.prepare_cached("SELECT * FROM own_lists ORDER BY place, id")?;
    let all = rows.query_map([], List::read)?.collect::<Result<Option<Vec<_>>, _>>()?;
    all.ok_or_else(|| Problem(DAMAGED.into()))
}

/// Those that can still be read from a damaged file, and how many can't. `None` when nobody knows how many there were.
/// `most` is a number that there can't be more of.
pub(crate) fn readable_lists(db: &Connection, most: i64) -> (Vec<List>, Option<usize>) {
    if let Ok(all) = all_lists(db) {
        return (all, Some(0));
    }
    let last = db.query_row("SELECT max(rowid) FROM own_lists", [], |row| row.get::<_, Option<i64>>(0));
    let last = last.ok().map(|last| last.unwrap_or(0)).filter(|last| *last <= most);
    // One at a time, so that a damaged page only hides its own rows. No row is ever deleted, so none is missing before.
    let Ok(mut row) = db.prepare("SELECT * FROM own_lists WHERE rowid = ?") else { return (Vec::new(), None) };
    let read = (1..=last.unwrap_or(most)).filter_map(|nr| row.query_row([nr], List::read).ok().flatten());
    let good: Vec<List> = read.collect();
    let lost = last.map(|last| last as usize - good.len());
    (good, lost)
}

/// Takes over the playlists of the library from before, when somebody goes back to a backup (rule M3). When both have
/// one, the one with more changes counts.
pub(crate) fn merge_lists(change: &Connection, present: Vec<List>) -> Result<(), Problem> {
    make_table(change)?;
    let mut all = all_lists(change)?;
    for list in present {
        match all.iter_mut().find(|known| known.id == list.id) {
            Some(known) if list.changes >= known.changes => *known = list,
            Some(_) => {}
            None => all.push(list),
        }
    }
    all.sort_by_key(|list| (list.place, list.id));
    let mut used = HashSet::new();
    for list in all.iter_mut().filter(|list| list.gone == 0) {
        list.name = free_name(&list.name, |name| used.contains(&fold(name)));
        used.insert(fold(&list.name));
    }
    all.iter().try_for_each(|list| list.write(change))?;
    Ok(())
}

/// For comparing: nobody can tell "Warm-up" from "warm-up" in a list.
fn fold(name: &str) -> String {
    name.to_lowercase()
}

/// Signs that nobody sees, and that can come along with a name from a web page. With one of them, two names look the same.
fn unseen(sign: &char) -> bool {
    matches!(sign, '\u{ad}' | '\u{200b}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// The name as the owner means it, in one line.
fn clean(name: &str) -> Result<String, Problem> {
    let name = name.chars().filter(|sign| !unseen(sign)).nfc();
    let name: String = name.map(|sign| if sign.is_control() { ' ' } else { sign }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Problem("Give the playlist a name.".into()));
    }
    if name.chars().count() > LONGEST_NAME {
        return Err(Problem(format!("The name of a playlist can't be longer than {LONGEST_NAME} letters.")));
    }
    Ok(name)
}

/// This name, or "Name (2)" and so on when it is taken. A long one loses its end for the number.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = |n: u64| {
        let number = format!(" ({n})");
        name.chars().take(LONGEST_NAME - number.len()).collect::<String>() + &number
    };
    let other = || (2..).map(numbered).find(|other| !taken(other)).unwrap_or_default();
    if taken(name) { other() } else { name.into() }
}

/// Whether a playlist that isn't deleted has this name, except this one.
fn taken<'a>(lists: &'a [List], but: Option<ListId>) -> impl Fn(&str) -> bool + 'a {
    move |name| lists.iter().any(|list| list.gone == 0 && Some(list.id) != but && fold(&list.name) == fold(name))
}

fn now() -> i64 {
    SystemTime::UNIX_EPOCH.elapsed().map_or(1, |time| time.as_secs().max(1) as i64)
}

impl Home {
    /// The playlists of the owner, in the owner's order.
    pub fn own_lists(&self) -> Result<Vec<OwnList>, Problem> {
        let lists = all_lists(&self.db)?.into_iter().filter(|list| list.gone == 0);
        Ok(lists.map(|List { id, name, items, .. }| OwnList { id, name, items }).collect())
    }

    /// Those that the owner deleted, the last one first. They can be brought back. An empty one holds nothing that anybody
    /// could miss, such as a new playlist that was taken back, so it isn't here.
    pub fn deleted_lists(&self) -> Result<Vec<OwnList>, Problem> {
        let gone = |list: &List| list.gone != 0 && !list.items.is_empty();
        let mut lists: Vec<List> = all_lists(&self.db)?.into_iter().filter(gone).collect();
        lists.sort_by_key(|list| std::cmp::Reverse((list.gone, list.place)));
        Ok(lists.into_iter().map(|List { id, name, items, .. }| OwnList { id, name, items }).collect())
    }

    /// Makes a playlist with these songs, after the others. When the name is taken, it gets a number.
    pub fn make_list(&mut self, name: &str, songs: &[AudioId]) -> Result<(ListId, Edit), Problem> {
        let name = clean(name)?;
        self.know(songs)?;
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|err| Problem(format!("The system gives no random number: {err}.")))?;
        let id = ListId(id);
        let edit = self.change_lists(|lists| {
            let name = free_name(&name, taken(lists, None));
            let place = lists.iter().map(|list| list.place).max().unwrap_or(0) + 1;
            let mut list = List { id, name, place, items: Vec::new(), next: 1, changes: 0, gone: 0 };
            list.put(songs, None)?;
            lists.push(list);
            Ok(())
        })?;
        Ok((id, edit))
    }

    pub fn rename_list(&mut self, id: ListId, name: &str) -> Result<Edit, Problem> {
        let name = clean(name)?;
        self.change_lists(|lists| {
            if taken(lists, Some(id))(&name) {
                return Err(Problem(format!("There is already a playlist with the name \"{name}\".")));
            }
            living(lists, id)?.name = name;
            Ok(())
        })
    }

    /// The songs and their files stay. The playlist can be brought back.
    pub fn delete_list(&mut self, id: ListId) -> Result<Edit, Problem> {
        self.change_lists(|lists| {
            living(lists, id)?.gone = now();
            Ok(())
        })
    }

    /// Brings a deleted playlist back to its old place. When its name is taken now, it gets a number.
    pub fn bring_back(&mut self, id: ListId) -> Result<Edit, Problem> {
        self.change_lists(|lists| {
            let at = lists.iter().position(|list| list.id == id).ok_or_else(unknown)?;
            lists[at].name = free_name(&lists[at].name, taken(lists, Some(id)));
            lists[at].gone = 0;
            Ok(())
        })
    }

    /// Moves a playlist before another one, or to the end.
    pub fn place_list(&mut self, id: ListId, before: Option<ListId>) -> Result<Edit, Problem> {
        self.change_lists(|lists| {
            let living: Vec<(ListId, i64)> = lists.iter().filter(|l| l.gone == 0).map(|l| (l.id, l.place)).collect();
            let mut order: Vec<ListId> = living.iter().map(|(id, _)| *id).collect();
            let from = order.iter().position(|one| *one == id).ok_or_else(unknown)?;
            if before != Some(id) {
                order.remove(from);
                let to = match before {
                    Some(before) => order.iter().position(|one| *one == before).ok_or_else(unknown)?,
                    None => order.len(),
                };
                order.insert(to, id);
            }
            // They share the places that they have. After a merge, two can have the same one.
            let mut last = i64::MIN;
            for (id, (_, place)) in order.iter().zip(living) {
                last = place.max(last.saturating_add(1));
                lists.iter_mut().filter(|list| list.id == *id).for_each(|list| list.place = last);
            }
            Ok(())
        })
    }

    /// Puts these songs into a playlist, before this place or at the end. Without `twice`, a song that is there already
    /// stays where it is.
    pub fn add_to_list(
        &mut self,
        id: ListId,
        songs: &[AudioId],
        before: Option<u32>,
        twice: bool,
    ) -> Result<Edit, Problem> {
        self.know(songs)?;
        self.change_lists(|lists| {
            let list = living(lists, id)?;
            let mut there: HashSet<AudioId> = list.items.iter().map(|item| item.song).collect();
            let new: Vec<AudioId> = songs.iter().copied().filter(|song| twice || there.insert(*song)).collect();
            list.put(&new, before)
        })
    }

    /// Moves these places together, in the order that they have now, before this one or to the end.
    pub fn move_in_list(&mut self, id: ListId, items: &[u32], before: Option<u32>) -> Result<Edit, Problem> {
        self.change_lists(|lists| {
            let list = living(lists, id)?;
            // Before one that moves along means before the next one that stays.
            let at = list.at(before)?;
            let before = list.items[at..].iter().map(|item| item.number).find(|number| !items.contains(number));
            let moved = list.take(items)?;
            let at = list.at(before)?;
            list.items.splice(at..at, moved);
            Ok(())
        })
    }

    /// Takes these places out of a playlist. The songs stay in the library.
    pub fn take_from_list(&mut self, id: ListId, items: &[u32]) -> Result<Edit, Problem> {
        self.change_lists(|lists| living(lists, id)?.take(items).map(drop))
    }

    /// Takes a change back. The answer can be taken back too. `None` when somebody has changed the same playlists since
    /// then: they stay as they are.
    pub fn take_back(&mut self, edit: &Edit) -> Result<Option<Edit>, Problem> {
        let mut same = true;
        let back = self.change_lists(|lists| {
            same = edit.0.iter().all(|(_, after)| lists.iter().any(|one| one.id == after.id && one.looks_like(after)));
            for (before, after) in edit.0.iter().filter(|_| same) {
                let at = lists.iter().position(|list| list.id == after.id).ok_or_else(unknown)?;
                let free = |name: &str| free_name(name, taken(lists, Some(after.id)));
                let old = match before {
                    Some(old) if old.gone == 0 => List { name: free(&old.name), ..old.clone() },
                    Some(old) => old.clone(),
                    None => List { gone: now(), ..after.clone() },
                };
                // The numbers of places that were there in between are never used again.
                lists[at] = List { next: lists[at].next, changes: lists[at].changes, ..old };
            }
            Ok(())
        })?;
        Ok(same.then_some(back))
    }

    /// Every command: all of it is saved, or nothing.
    fn change_lists(&mut self, work: impl FnOnce(&mut Vec<List>) -> Result<(), Problem>) -> Result<Edit, Problem> {
        self.backup_if_due()?;
        let change = self.write()?;
        make_table(&change)?;
        let old = all_lists(&change)?;
        let mut new = old.clone();
        work(&mut new)?;
        if new.len() > MOST_LISTS {
            return Err(Problem(format!(
                "There can't be more than {MOST_LISTS} playlists, also counting deleted ones."
            )));
        }
        let mut edit = Edit::default();
        for mut list in new {
            let before = old.iter().find(|one| one.id == list.id);
            if before.is_some_and(|before| before.looks_like(&list)) {
                continue;
            }
            if list.items.len() > MOST_ITEMS {
                return Err(too_long());
            }
            list.changes += 1;
            list.write(&change)?;
            edit.0.push((before.cloned(), list));
        }
        change.commit()?;
        Ok(edit)
    }

    /// Only songs that the library has seen can be in a playlist. It never forgets one.
    fn know(&self, songs: &[AudioId]) -> Result<(), Problem> {
        let mut known = self.db.prepare_cached("SELECT 1 FROM songs WHERE id = ?")?;
        for song in songs {
            if known.query_row([song.0], |_| Ok(())).optional()?.is_none() {
                return Err(Problem("This song isn't in the library.".into()));
            }
        }
        Ok(())
    }
}
