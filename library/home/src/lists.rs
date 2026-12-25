//! Playlists: folders, and M3U files from any program (rules P1 to P3). Those that the owner makes come first: see
//! `playlists.rs`.
//!
//! An M3U file has a path in each line, and nobody ever agreed on how to write one. We compare each line with the files
//! that we know, in several ways, and remember which song it led to.

use crate::home::{ids, path};
use crate::missing::hidden;
use crate::scan::folders;
use crate::{Home, ListId, OwnList, Problem, Scan};
use decks_types::AudioId;
use rusqlite::{Connection, params};
use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// No list of paths is this long. In bytes.
const LONGEST: u64 = 64 << 20;

/// The signs from 128 on. A dash says that there is none.
const WINDOWS_1252: &str = "€-‚ƒ„…†‡ˆ‰Š‹Œ-Ž--‘’“”•–—˜™š›œ-žŸ";
const MAC_ROMAN: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// Where a playlist comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The owner made it here.
    Own(ListId),
    /// A folder with music, and its place.
    Folder(PathBuf),
    /// An M3U file, and its place.
    File(PathBuf),
}

/// A playlist as the owner sees it on the Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    pub name: String,
    pub kind: Kind,
    /// One of the owner also has the songs whose files are gone (rule P7), except those that the owner took out (M7).
    pub songs: Vec<AudioId>,
    /// The number of each place, only for one of the owner: see [`crate::Item`].
    pub items: Vec<u32>,
}

impl Home {
    /// What a stick gets of the playlists: their names and the songs that are there. Those of the owner come first, in
    /// the owner's order, and then the others by name. No two have the same name.
    pub fn playlists(&self) -> Result<Vec<(String, Vec<AudioId>)>, Problem> {
        let (lists, there) = self.all_lists()?;
        let songs = |songs: Vec<AudioId>| songs.into_iter().filter(|id| there.contains(id)).collect();
        Ok(lists.into_iter().map(|list| (list.name, songs(list.songs))).collect())
    }

    /// The same playlists with all that the Mac shows of them.
    pub fn lists(&self) -> Result<Vec<List>, Problem> {
        Ok(self.all_lists()?.0)
    }

    /// And the songs that are there.
    fn all_lists(&self) -> Result<(Vec<List>, HashSet<AudioId>), Problem> {
        // All of it from the same moment, also when another program writes. `pack` has begun one already.
        let _moment = self.db.is_autocommit().then(|| self.db.unchecked_transaction()).transpose()?;
        let folders = folders(&self.db)?;
        // When a folder is inside another one, the outer one gives the names.
        let root =
            |path: &Path| folders.iter().filter(|one| path.starts_with(one)).min_by_key(|one| one.as_os_str().len());

        let mut shelves: BTreeMap<PathBuf, Vec<(String, AudioId)>> = BTreeMap::new();
        let mut there = HashSet::new();
        for (id, files) in self.files()? {
            there.insert(id);
            for file in files {
                let name = file.file_name().map(plain).unwrap_or_default();
                shelves.entry(file.parent().unwrap_or(&file).into()).or_default().push((name, id));
            }
        }
        // Name, 0 for a folder and 1 for an M3U file, and the place.
        let mut all: Vec<(String, u8, PathBuf, Vec<AudioId>)> = Vec::new();
        for (folder, mut songs) in shelves {
            let Some(inside) = root(&folder).and_then(|root| folder.strip_prefix(root).ok()) else { continue };
            if inside.as_os_str().is_empty() {
                // Songs that lie in the added folder itself belong to no playlist.
                continue;
            }
            let name = inside.iter().map(plain).collect::<Vec<_>>().join(" / ");
            songs.sort_by(|a, b| by_name(&a.0, &b.0).then(a.1.cmp(&b.1)));
            let mut twice = HashSet::new();
            let songs = songs.into_iter().map(|(_, id)| id).filter(|id| twice.insert(*id)).collect();
            all.push((name, 0, folder, songs));
        }
        let mut lines = self.db.prepare("SELECT id FROM lines WHERE list = ? AND id IS NOT NULL ORDER BY place")?;
        for (nr, file) in m3us(&self.db)? {
            if root(&file).is_some() {
                let songs = lines.query_map([nr], |row| Ok(AudioId(row.get(0)?)))?.collect::<Result<Vec<_>, _>>()?;
                let songs = songs.into_iter().filter(|id| there.contains(id)).collect();
                all.push((file.file_stem().map(plain).unwrap_or_default(), 1, file, songs));
            }
        }
        all.sort_by(|a, b| by_name(&a.0, &b.0).then_with(|| (a.1, &a.2).cmp(&(b.1, &b.2))));

        // The owner's keep their names, and have different ones already.
        // A song that the owner took out keeps its places. They are here again when its file is found.
        let hidden = hidden(&self.db)?;
        let own = self.own_lists()?.into_iter().map(|OwnList { id, name, items }| {
            let shown = items.into_iter().filter(|item| there.contains(&item.song) || !hidden.contains(&item.song));
            let (items, songs) = shown.map(|item| (item.number, item.song)).unzip();
            List { name, kind: Kind::Own(id), songs, items }
        });
        let mut lists: Vec<List> = own.collect();
        let mut first: HashSet<String> = lists.iter().map(|list| list.name.clone()).collect();
        let mut used: HashSet<String> = first.iter().cloned().chain(all.iter().map(|list| list.0.clone())).collect();
        for (name, kind, place, songs) in all {
            let name = if first.insert(name.clone()) {
                name
            } else {
                let other = (2_u64..).map(|n| format!("{name} ({n})")).find(|other| !used.contains(other));
                let other = other.unwrap_or_default();
                used.insert(other.clone());
                other
            };
            let kind = if kind == 0 { Kind::Folder(place) } else { Kind::File(place) };
            lists.push(List { name, kind, songs, items: Vec::new() });
        }
        Ok((lists, there))
    }

    /// The lines of all M3U files that lead to no song now: the M3U file, and the line. A folder that was added later
    /// can have the songs that were missing before.
    pub fn missing_lines(&self) -> Result<Vec<(PathBuf, String)>, Problem> {
        let (folders, there) = (folders(&self.db)?, ids(&self.db, "SELECT id FROM files WHERE there")?);
        let mut missing = Vec::new();
        for (nr, file) in m3us(&self.db)?.into_iter().filter(|(_, file)| folders.iter().any(|f| file.starts_with(f))) {
            let lines = lines(&self.db, nr)?.into_iter();
            missing.extend(lines.filter(|line| line.lost(|id| there.contains(id))).map(|l| (file.clone(), l.text())));
        }
        Ok(missing)
    }
}

/// One line of an M3U file as it is there, and the song that it led to.
struct Line {
    bytes: Vec<u8>,
    id: Option<AudioId>,
}

impl Line {
    /// The owner should hear about it. A line that begins with `#` was a note, unless it leads to a song.
    fn lost(&self, there: impl Fn(&AudioId) -> bool) -> bool {
        !self.id.is_some_and(|id| there(&id)) && (self.id.is_some() || !self.bytes.starts_with(b"#"))
    }

    fn text(&self) -> String {
        String::from_utf8(readings(&self.bytes).swap_remove(0)).unwrap_or_default().trim().into()
    }
}

fn m3us(db: &Connection) -> rusqlite::Result<Vec<(i64, PathBuf)>> {
    let mut rows = db.prepare("SELECT nr, path FROM lists ORDER BY path")?;
    rows.query_map([], |row| Ok((row.get(0)?, path(row, 1)?)))?.collect()
}

fn lines(db: &Connection, list: i64) -> rusqlite::Result<Vec<Line>> {
    let mut rows = db.prepare_cached("SELECT line, id FROM lines WHERE list = ? ORDER BY place")?;
    let read = |row: &rusqlite::Row| Ok(Line { bytes: row.get(0)?, id: row.get::<_, Option<_>>(1)?.map(AudioId) });
    rows.query_map([list], read)?.collect()
}

/// Reads the M3U files of this folder again, and looks for the songs of all of them: the folder can also have the songs
/// of an M3U file that is somewhere else.
pub(crate) fn look_again(
    change: &Connection,
    folder: &Path,
    found: &[PathBuf],
    away: &impl Fn(&Path) -> bool,
    scan: &mut Scan,
) -> Result<(), Problem> {
    let mut known = m3us(change)?;
    if known.is_empty() && found.is_empty() {
        return Ok(());
    }
    let files = Files::new(change)?;
    follow(change, &files, &mut known, found, away)?;
    // Their lines, for those that aren't the same as the last time.
    let mut changed: HashMap<&Path, Vec<Vec<u8>>> = HashMap::new();
    for file in found {
        let about = std::fs::metadata(file).map(|about| about.len());
        if about.as_ref().is_ok_and(|size| *size > LONGEST) {
            scan.unreadable.push((file.clone(), "This playlist is too long to be one.".into()));
            continue;
        }
        match about.and_then(|_| std::fs::read(file)) {
            Ok(bytes) => {
                let old = known.iter().find(|(_, path)| path == file).map(|(nr, _)| lines(change, *nr)).transpose()?;
                let new = cut(&bytes);
                if !old.is_some_and(|old| old.iter().map(|line| &line.bytes).eq(&new)) {
                    changed.insert(file, new);
                }
            }
            Err(err) => scan.unreadable.push((file.clone(), format!("This playlist can't be read: {err}."))),
        }
    }
    let gone = |path: &PathBuf| path.starts_with(folder) && !found.contains(path) && !away(path);
    for (nr, _) in known.iter().filter(|(_, path)| gone(path)) {
        change.execute("DELETE FROM lines WHERE list = ?", [nr])?;
        change.execute("DELETE FROM lists WHERE nr = ?", [nr])?;
    }
    for file in changed.keys() {
        change.execute("INSERT OR IGNORE INTO lists (path) VALUES (?)", [file.as_os_str().as_bytes()])?;
    }
    for (nr, file) in m3us(change)? {
        let beside = file.parent().unwrap_or(&file);
        let old = lines(change, nr)?;
        let mut now = Vec::with_capacity(old.len());
        if let Some(new) = changed.get(file.as_path()) {
            // The program that wrote it may mean another file with the same name now, so we look first, and remember only
            // when there is nothing.
            let remembered: HashMap<&[u8], AudioId> =
                old.iter().filter_map(|line| Some((&line.bytes[..], line.id?))).collect();
            for bytes in new {
                let id = files.find(bytes, beside).or_else(|| remembered.get(&bytes[..]).copied());
                now.push(Line { bytes: bytes.clone(), id });
            }
            change.execute("DELETE FROM lines WHERE list = ?", [nr])?;
            let mut add = change.prepare_cached("INSERT INTO lines VALUES (?, ?, ?, ?)")?;
            for (place, line) in now.iter().enumerate() {
                add.execute(params![nr, place as i64, line.bytes, line.id.map(|id| id.0)])?;
            }
        } else {
            // Nobody touched the M3U, so the song that it meant counts, wherever it is now (rule P3).
            for (place, line) in old.into_iter().enumerate() {
                let id = line.id.filter(|id| files.there.contains(id));
                let id = id.or_else(|| files.find(&line.bytes, beside)).or(line.id);
                if id != line.id {
                    let sql = "UPDATE lines SET id = ? WHERE list = ? AND place = ?";
                    change.execute(sql, params![id.map(|id| id.0), nr, place as i64])?;
                }
                now.push(Line { id, ..line });
            }
        }
        if file.starts_with(folder) {
            let lost = now.iter().filter(|line| line.lost(|id| files.there.contains(id)));
            scan.missing.extend(lost.map(|line| (file.clone(), line.text())));
        }
    }
    Ok(())
}

/// When an M3U file is gone, and one with the same name and the same lines is in another place, it has moved: perhaps the
/// folder around it has a new name. Its lines go with it, because they remember their songs. But many albums have a
/// playlist with the same name and the lines "01.wav", "02.wav". So the lines have to lead to the same songs there.
fn follow(
    change: &Connection,
    files: &Files,
    known: &mut [(i64, PathBuf)],
    found: &[PathBuf],
    away: &impl Fn(&Path) -> bool,
) -> Result<(), Problem> {
    let mut there: HashSet<PathBuf> =
        known.iter().map(|(_, path)| path.clone()).filter(|path| path.is_file()).collect();
    // Songs with a file that isn't on a missing disk.
    let here: OnceCell<HashSet<AudioId>> = OnceCell::new();
    let wait = |lines: &[Line]| {
        let all = files.exact.iter().filter(|(path, _)| !away(path)).map(|(_, id)| *id);
        let here = here.get_or_init(|| all.collect());
        let songs = lines.iter().filter_map(|line| line.id).filter(|id| files.there.contains(id));
        let (here, waiting): (Vec<_>, Vec<_>) = songs.partition(|id| here.contains(id));
        !waiting.is_empty() && waiting.len() >= here.len()
    };
    for (nr, old) in known {
        if there.contains(old) {
            continue;
        }
        let lines = lines(change, *nr)?;
        let same_songs = |new: &Path| {
            let beside = new.parent().unwrap_or(new);
            let led = lines.iter().filter_map(|line| Some(files.find(&line.bytes, beside)? == line.id?));
            let (same, other): (Vec<bool>, Vec<bool>) = led.partition(|same| *same);
            // When none of them leads anywhere, as with whole paths, only the memory knows the songs. The list may take it
            // along, unless its old place is on a disk that isn't connected: then most of its songs are too.
            same.len() > other.len() || same.is_empty() && other.is_empty() && !(away(old) && wait(&lines))
        };
        let same = |new: &&PathBuf| {
            let small = std::fs::metadata(new).is_ok_and(|about| about.len() <= LONGEST);
            !there.contains(*new)
                && new.file_name() == old.file_name()
                && small
                && std::fs::read(new).is_ok_and(|bytes| cut(&bytes).iter().eq(lines.iter().map(|line| &line.bytes)))
                && same_songs(new)
        };
        if let Some(new) = found.iter().find(same).cloned() {
            change.execute("UPDATE lists SET path = ? WHERE nr = ?", params![new.as_os_str().as_bytes(), *nr])?;
            there.insert(new.clone());
            *old = new;
        }
    }
    Ok(())
}

/// Cuts the file into lines, without empty ones and without the lines with times and titles.
fn cut(bytes: &[u8]) -> Vec<Vec<u8>> {
    let wide = |rest: &[u8], order: fn([u8; 2]) -> u16| {
        let (pairs, _) = rest.as_chunks::<2>();
        String::from_utf16_lossy(&pairs.iter().map(|two| order(*two)).collect::<Vec<_>>()).into_bytes()
    };
    let text = match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => rest.to_vec(),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => bytes.to_vec(),
    };
    let lines = text.split(|sign| matches!(sign, b'\n' | b'\r' | 0));
    let wanted = lines.filter(|line| !line.trim_ascii().is_empty() && !line.trim_ascii_start().starts_with(b"#EXT"));
    wanted.map(<[u8]>::to_vec).collect()
}

/// The texts that these bytes can be. When they are no UTF-8, an older program wrote them. At least one.
fn readings(bytes: &[u8]) -> Vec<Vec<u8>> {
    if std::str::from_utf8(bytes).is_ok() {
        return vec![bytes.to_vec()];
    }
    let read = |table: &str| {
        let table: Vec<char> = table.chars().collect();
        let sign = |byte: &u8| match byte {
            0..128 => char::from(*byte),
            // Windows-1252 is Latin-1 from 160 on.
            _ => *table.get(usize::from(byte - 128)).unwrap_or(&char::from(*byte)),
        };
        bytes.iter().map(sign).collect::<String>().into_bytes()
    };
    vec![read(WINDOWS_1252), read(MAC_ROMAN)]
}

/// The files that are there, to find the song of a line.
struct Files {
    folders: Vec<PathBuf>,
    exact: HashMap<PathBuf, AudioId>,
    there: HashSet<AudioId>,
    /// By the name in small letters, with the accents written in one way. For a Mac and Windows, that is the same name.
    folded: OnceCell<HashMap<String, AudioId>>,
}

impl Files {
    fn new(db: &Connection) -> Result<Files, Problem> {
        let mut rows = db.prepare("SELECT path, id FROM files WHERE there")?;
        let exact = rows.query_map([], |row| Ok((path(row, 0)?, AudioId(row.get(1)?))))?;
        let exact: HashMap<_, _> = exact.collect::<Result<_, _>>()?;
        let there = exact.values().copied().collect();
        Ok(Files { folders: folders(db)?, exact, there, folded: OnceCell::new() })
    }

    /// The song that this line leads to, from an M3U file in the folder `beside`.
    fn find(&self, line: &[u8], beside: &Path) -> Option<AudioId> {
        // The bytes as they are come first: on Linux, a name can be anything.
        let mut texts = vec![line.to_vec()];
        texts.extend(readings(line));
        texts.extend(readings(line.trim_ascii()));
        texts.dedup();
        texts.iter().find_map(|text| {
            if let Some(rest) = text.get(..7).filter(|start| start.eq_ignore_ascii_case(b"file://")).map(|_| &text[7..])
            {
                // The name of the computer can stand before the path.
                let path = without_percent(&rest[rest.iter().position(|sign| *sign == b'/')?..]);
                return readings(&path).iter().find_map(|path| match path.get(1..) {
                    Some(windows) if has_drive(windows) => self.path(windows, beside),
                    _ => self.path(path, beside),
                });
            }
            if text.windows(3).take(12).any(|three| three == b"://") {
                return None;
            }
            self.path(text, beside).or_else(|| {
                let other = Some(without_percent(text)).filter(|other| other != text)?;
                readings(&other).iter().find_map(|path| self.path(path, beside))
            })
        })
    }

    fn path(&self, text: &[u8], beside: &Path) -> Option<AudioId> {
        let whole = beside.join(OsStr::from_bytes(text));
        if let Some(id) = self.at(&clean(&whole)) {
            return Some(id);
        }
        // Perhaps through a link, or with another name for the same folder.
        if let Ok(real) = whole.canonicalize() {
            return self.exact.get(&real).copied();
        }
        let windows = has_drive(text) || text.contains(&b'\\');
        if !windows && !text.starts_with(b"/") {
            return None;
        }
        let rest = if has_drive(text) { &text[2..] } else { text };
        let parts: Vec<&OsStr> = rest
            .split(|sign| matches!(sign, b'/' | b'\\'))
            .filter(|part| !part.is_empty())
            .map(OsStr::from_bytes)
            .collect();
        if !has_drive(text) && !text.starts_with(b"\\") && !text.starts_with(b"/") {
            let inside = beside.join(parts.iter().collect::<PathBuf>());
            if let Some(id) = self.at(&clean(&inside)) {
                return Some(id);
            }
        }
        // The path is from another computer. The end of it can be the same here, the longest one first. The name of the
        // file alone only counts beside the M3U, and only for a path of Windows from its top: many albums have a
        // "01 Intro", and a wrong song is worse than a missing one.
        let parts: Vec<&OsStr> = parts.into_iter().filter(|part| *part != "." && *part != "..").collect();
        (0..parts.len()).find_map(|from| {
            let end: PathBuf = parts[from..].iter().collect();
            let alone = from + 1 == parts.len();
            if alone && !has_drive(text) && !text.starts_with(b"\\") {
                return None;
            }
            let others = self.folders.iter().filter(|_| !alone).map(PathBuf::as_path);
            std::iter::once(beside).chain(others).find_map(|one| self.at(&one.join(&end)))
        })
    }

    fn at(&self, path: &Path) -> Option<AudioId> {
        let fold = |path: &Path| Some(path.to_str()?.to_lowercase().nfc().collect::<String>());
        self.exact.get(path).copied().or_else(|| {
            let folded = self.folded.get_or_init(|| {
                let mut all: Vec<_> = self.exact.iter().collect();
                // When two names only differ in small and large letters, always the same one.
                all.sort_by(|a, b| b.0.cmp(a.0));
                all.into_iter().filter_map(|(path, id)| Some((fold(path)?, *id))).collect()
            });
            folded.get(&fold(path)?).copied()
        })
    }
}

/// "C:" at the start.
fn has_drive(text: &[u8]) -> bool {
    matches!(text, [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

/// `%20` is a space.
fn without_percent(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text;
    while let [first, after @ ..] = rest {
        let digit = |at: usize| after.get(at).and_then(|sign| char::from(*sign).to_digit(16));
        match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                plain.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            _ => {
                plain.push(*first);
                rest = after;
            }
        }
    }
    plain
}

/// Takes `.` and `..` out of a path, without looking at the disk.
fn clean(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(clean.pop()),
            part => clean.push(part),
        }
    }
    clean
}

/// A name for the owner, with the accents written in one way.
fn plain(name: &OsStr) -> String {
    name.to_string_lossy().nfc().collect()
}

/// The order that people expect: small and large letters are the same, and 2 comes before 10.
fn by_name(a: &str, b: &str) -> Ordering {
    let (small_a, small_b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (small_a.as_str(), small_b.as_str());
    loop {
        let digits = |text: &str| text.len() - text.trim_start_matches(|sign: char| sign.is_ascii_digit()).len();
        let (in_x, in_y) = (digits(x), digits(y));
        let order = if in_x > 0 && in_y > 0 {
            let numbers = [&x[..in_x], &y[..in_y]].map(|number| number.trim_start_matches('0'));
            (x, y) = (&x[in_x..], &y[in_y..]);
            numbers[0].len().cmp(&numbers[1].len()).then_with(|| numbers[0].cmp(numbers[1]))
        } else {
            let (mut left, mut right) = (x.chars(), y.chars());
            let order = left.next().cmp(&right.next());
            if order.is_eq() && x.is_empty() {
                return a.cmp(b);
            }
            (x, y) = (left.as_str(), right.as_str());
            order
        };
        if order.is_ne() {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_names_are_numbers() {
        let mut names =
            ["10 a", "2 a", "b", "B2", "b10", "02 a", "", "2", "1000000000000000000000000 x", "a 1.wav", "a.wav"];
        names.sort_by(|a, b| by_name(a, b));
        assert_eq!(
            names,
            ["", "2", "02 a", "2 a", "10 a", "1000000000000000000000000 x", "a 1.wav", "a.wav", "b", "B2", "b10"]
        );
    }

    #[test]
    fn old_letters_are_read() {
        assert_eq!(WINDOWS_1252.chars().count(), 32);
        assert_eq!(MAC_ROMAN.chars().count(), 128);
        let read = |bytes: &[u8]| readings(bytes).into_iter().map(|text| String::from_utf8(text).unwrap());
        assert_eq!(read(b"caf\xe9 \x80").collect::<Vec<_>>(), ["café €", "cafÈ Ä"]);
        assert_eq!(read(b"caf\x8e").next_back().unwrap(), "café");
        assert_eq!(read("Élan".as_bytes()).collect::<Vec<_>>(), ["Élan"]);
    }

    #[test]
    fn lines_are_cut_in_all_ways() {
        let want = [b"a.mp3".to_vec(), b"b.mp3".to_vec()];
        let wide: Vec<u8> = "\u{feff}a.mp3\r\nb.mp3".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for bytes in [
            &b"a.mp3\nb.mp3"[..],
            b"\xef\xbb\xbf#EXTM3U\r\n#EXTINF:1,x\r\na.mp3\r\n\r\n#EXTINF:2,y\r\nb.mp3\r\n",
            b"a.mp3\rb.mp3\r",
            &wide,
        ] {
            assert_eq!(cut(bytes), want);
        }
    }
}
