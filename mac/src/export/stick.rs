//! The same tracks on a stick that is in this Mac. [`write_stick`] repairs it, copies, and reads it again (rules S4 to S11a
//! of `library/SPEC.md`). Here is what stands around that: what the owner sees first, a new stick that gets all or
//! nothing too, what stays after a cancel, and what went wrong in words that say what to do.
use super::*;
use crate::drives::{Drive, Sticks};
use decks_sync::{music_inside, take_from_stick};
use std::collections::BTreeMap;
use std::io::Read;

/// Which playlists a stick got the last time, by its number. Without this file the owner chooses again.
const CHOICES: &str = "sticks.json";

/// The stick that the owner chose, and what was on it then.
pub(super) struct OnStick {
    pub number: u64,
    drive: Drive,
    /// `None` when it has none, or when nothing of it can be read.
    before: Option<Library>,
    damaged: bool,
    /// Corrections of players that nobody can read any more.
    lost: usize,
}

impl Exports {
    /// Looks at a stick and takes what players corrected on it (rule N2). It writes nothing on the stick.
    pub fn stick(&mut self, sticks: &Sticks, args: &Value) -> Result<Value, String> {
        (self.place, self.stick, self.changes) = (None, None, None);
        let drive = sticks.get(&args["id"])?;
        let title = drive.about().name.clone();
        let drive = drive.now().ok_or_else(|| format!("“{title}” isn't there any more. Put it in again."))?;
        if let Some(why) = drive.why_not() {
            return Err(why);
        }
        let top = &drive.about().folder;
        let mut home = Home::open(&self.dir).map_err(|why| why.0)?;
        if let Some(folder) = music_inside(&home, top).map_err(|why| why.0)? {
            return Err(format!(
                "{} is a music folder of your library, and Decks keeps its own files there. Take it out of your library \
                 first.",
                folder.display()
            ));
        }
        let took = take_from_stick(&mut home, top).map_err(|why| cant_read(&title, &why.0))?;
        let number = self.number();
        let choices = Choices::read(&self.dir);
        let id = took.library.as_ref().map_or(0, |library| library.stick);
        let update = took.library.as_ref().map(|library| {
            let playlists: Vec<_> = library.playlists.iter().map(|list| &list.name).collect();
            json!({"tracks": library.songs.len(), "playlists": playlists, "older": took.damaged, "all": has_all(library)})
        });
        // An empty one is what a first copy left that never ended.
        let begun = took.library.as_ref().is_some_and(|library| library.songs.is_empty());
        let other = !begun && id != 0 && home.stick_number(id).map_err(|why| why.0)?.is_none();
        let answer = json!({
            "number": number, "name": title, "update": update.filter(|_| !begun), "other": other,
            "damaged": took.library.is_none() && took.damaged, "repair": choices.doubt(id), "chosen": choices.of(id),
            "corrections": took.new.len(), "lost": lost(took.lost)
        });
        let damaged = took.library.is_none() && took.damaged;
        self.stick = Some(OnStick { number, drive, before: took.library, damaged, lost: took.lost });
        Ok(answer)
    }

    /// Copies. Until everything new is there, a player finds what it found before: also nothing, on a new stick. Only
    /// `inParts` is different, for a stick without room for the old and the new songs at once.
    pub(super) fn fill(
        &self,
        place: &OnStick,
        args: &Value,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(Value),
    ) -> Result<Value, String> {
        let tracks = self.tracks.as_ref().filter(|tracks| args["tracks"] == tracks.number).ok_or(LOOK_AGAIN)?;
        let ours = |changes: &&Changes| {
            args["changes"] == changes.number && (changes.tracks, changes.place) == (tracks.number, place.number)
        };
        let seen = self.changes.as_ref().filter(ours).ok_or(LOOK_AGAIN)?;
        let in_parts = args["inParts"] == true;
        let title = &place.drive.about().name;
        let nothing = |why: &str| format!("{why} Nothing on “{title}” was changed.");
        let mut tell = seldom(progress);

        let mut home = Home::open(&self.dir).map_err(|why| why.0)?;
        let _busy = home.busy().map_err(|why| why.0)?;
        let none = Library::default();
        let before = place.before.as_ref().unwrap_or(&none);
        let top = &place.drive.about().folder;
        let now = load(&home, tracks.playlists.as_deref(), Some((top, before)))?;
        if (&now.ids, now.bytes) != (&tracks.ids, tracks.bytes) || lists_going(before, &now) != seen.lists {
            return Err(nothing(CHANGED));
        }
        if now.ids.len() == now.too_long.len() {
            return Err(nothing("There are no songs to copy."));
        }

        tell(At { stage: "Getting ready", ..At::default() });
        let mut choices = Choices::read(&self.dir);
        let mut id = before.stick;
        let wish = Wish {
            playlists: tracks.playlists.clone(),
            repair_files: choices.doubt(id),
            whole: !in_parts,
            may_go: Some(seen.going.clone()),
            ..Wish::default()
        };
        let ready = place.drive.ready().map_err(|why| if self.is_there(place) { why } else { gone(title, place) })?;
        if stop.load(Ordering::Relaxed) {
            return Ok(json!({"stopped": true}));
        }
        let there = There::look(ready.top()).map_err(|err| self.trouble(place, in_parts, &err.to_string()))?;
        match decks_store::read(ready.top()) {
            Ok(read) if place.before.as_ref() == Some(&read.library) => {}
            Err(decks_store::Problem::Nothing | decks_store::Problem::Damaged(_)) if place.before.is_none() => {
                if !in_parts {
                    // A list without songs. So the new one only counts when all of it is there.
                    let stick =
                        by_chance().map_err(|err| nothing(&format!("This Mac gives no random number: {err}.")))?;
                    let empty = Library { stick, number: 1, decoder: now.pack.library.decoder, ..Library::default() };
                    decks_store::publish(&ready, &empty)
                        .map_err(|why| self.trouble(place, in_parts, &why.to_string()))?;
                    id = stick;
                }
            }
            Ok(_) | Err(decks_store::Problem::Nothing | decks_store::Problem::Damaged(_)) => {
                return Err(nothing(&format!("“{title}” has changed since you looked at it. Look again.")));
            }
            Err(why) => return Err(self.trouble(place, in_parts, &why.to_string())),
        }

        // Also when this copy doesn't end, so that the next one goes on with the same playlists.
        choices.set(id, &args["chosen"]);
        let mut heard = Heard { new: 0, lost: place.lost };
        let wrote = write_stick(&mut home, ready, &wish, stop, &mut |step| {
            if let Now::Took(took) = &step {
                heard = Heard { new: took.new.len(), lost: took.lost };
            }
            tell(At::from(&step));
        });
        let wrote = wrote.map_err(|why| self.trouble(place, in_parts, &why.0))?;
        let mut answer = json!({"name": title, "corrections": heard.new, "lost": lost(heard.lost)});
        let filled = &wrote.filled;
        let count = filled.library.songs.len();
        if filled.stopped {
            answer["stopped"] = true.into();
            if in_parts {
                (answer["there"], answer["of"]) = (json!(count), json!(now.ids.len()));
            } else if self.cancelled.load(Ordering::Acquire) {
                let ids: HashSet<_> = now.ids.iter().map(AudioId::to_string).collect();
                tell(At { stage: "Cancelling", ..At::default() });
                there
                    .put_back(&wrote.stick, &ids, place.before.is_none() && !place.damaged)
                    .map_err(|why| self.trouble(place, in_parts, &why.0))?;
            }
            return Ok(answer);
        }
        let failed = failed(&home, &wrote, &now)?;
        if filled.old_stays {
            if filled.missing > 0 {
                return Err(nothing(&format!(
                    "“{title}” is too full. {} more must be free. Choose fewer playlists, or take files off it in Finder.",
                    size(filled.missing)
                )));
            }
            return Err(format!(
                "Not every song could be copied, so a player still finds on “{title}” what was there before. {} Repair \
                 that, or take these songs out of the playlists, and copy again.",
                failed.join(" ")
            ));
        }
        choices.set(filled.library.stick, &args["chosen"]);
        if !wrote.all_there {
            choices.set_doubt(filled.library.stick, true);
            return Err(damaged(title, wrote.checked.iter().flat_map(|checked| checked.wrong()).count()));
        }

        // Only now everything that is read comes from the stick (rule S7). Some sticks say that they have saved what they
        // have not, and some have less room than they say.
        let wrong =
            again(&home, &wrote, &now, &there, stop, &mut tell).map_err(|why| self.trouble(place, true, &why))?;
        if !wrong.is_empty() {
            choices.set_doubt(filled.library.stick, true);
            return Err(damaged(title, wrong.len()));
        }
        choices.set_doubt(filled.library.stick, false);
        let had: HashSet<_> = before.songs.iter().map(|song| song.id).collect();
        let songs = &filled.library.songs;
        for (name, value) in [
            ("stopped", json!(false)),
            ("tracks", json!(count)),
            ("bytes", json!(songs.iter().map(|song| song.size).sum::<u64>())),
            ("playlists", json!(filled.library.playlists.len())),
            ("new", json!(songs.iter().filter(|song| !had.contains(&song.id)).count())),
            ("went", json!(wrote.went.len())),
            ("missing", json!(filled.missing)),
            ("failed", json!(failed)),
            ("unchecked", json!(stop.load(Ordering::Relaxed))),
        ] {
            answer[name] = value;
        }
        Ok(answer)
    }

    fn is_there(&self, place: &OnStick) -> bool {
        place.drive.now().is_some()
    }

    /// What went wrong while the stick was written, and what a player finds on it now.
    fn trouble(&self, place: &OnStick, in_parts: bool, why: &str) -> String {
        let title = &place.drive.about().name;
        if !self.is_there(place) {
            return if in_parts {
                format!(
                    "“{title}” was pulled out, and it has only a part of the songs. Put it in again and copy again: it goes \
                     on where it stopped."
                )
            } else {
                gone(title, place)
            };
        }
        let why = why.replace("The stick", &format!("“{title}”"));
        if why.contains("Nothing was written") {
            return why;
        }
        format!("{why} Take it out, put it in again, and copy again. If this comes back, use another stick.")
    }
}

fn gone(title: &str, place: &OnStick) -> String {
    let has = match place.before.as_ref().is_some_and(|library| !library.songs.is_empty()) {
        true => "A player still finds on it what was there before.",
        false => "There is nothing on it for a player yet.",
    };
    format!("“{title}” was pulled out. {has} Put it in again and copy again: it goes on where it stopped.")
}

fn damaged(title: &str, many: usize) -> String {
    let songs = if many == 1 { "1 song".into() } else { format!("{many} songs") };
    format!(
        "“{title}” didn't keep {songs} as they were written. Copy again: Decks then reads all of it and repairs it. When \
         this happens twice, use another stick."
    )
}

fn cant_read(title: &str, why: &str) -> String {
    let refused = ["not permitted", "ermission denied"].iter().any(|text| why.contains(text));
    if refused {
        return format!(
            "macOS doesn't let Decks look at “{title}”. Allow Removable Volumes for Decks in System Settings, Privacy & \
             Security, Files and Folders."
        );
    }
    why.replace("The stick", &format!("“{title}”"))
}

/// As Finder counts.
fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 1000.0 { format!("{:.0} MB", mb.max(1.0).ceil()) } else { format!("{:.1} GB", (mb / 100.0).ceil() / 10.0) }
}

/// Whether it was written with all music: only then a song can be in no playlist.
fn has_all(library: &Library) -> bool {
    let listed: HashSet<_> = library.playlists.iter().flat_map(|list| &list.songs).collect();
    listed.len() < library.songs.len()
}

fn by_chance() -> std::io::Result<u64> {
    let mut bytes = [0; 8];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes).max(1))
}

impl OnStick {
    /// What would change, and whether it fits.
    pub fn changes(&self, number: u64, tracks: &Tracks, home: &Home) -> Result<(Changes, Value), String> {
        let title = &self.drive.about().name;
        let drive = self.drive.now().ok_or_else(|| format!("“{title}” isn't there any more. Put it in again."))?;
        let top = &drive.about().folder;
        let none = Library::default();
        let before = self.before.as_ref().unwrap_or(&none);
        let now = load(home, tracks.playlists.as_deref(), Some((top, before)))?;
        if self.damaged && !now.away.is_empty() {
            // Nobody can read which songs are on it, so nobody would notice that these go.
            return Err(format!(
                "The list on “{title}” is damaged, and the disk with the music of {} songs isn't connected. Connect it \
                 first.",
                now.away.len()
            ));
        }
        let (changes, mut answer) = compare(number, tracks, self.number, before, &now)?;
        let there = There::look(top).map_err(|err| cant_read(title, &format!("The stick can't be read: {err}.")))?;
        let (short, short_after) = there.lacks(drive.about().free, top, before, &now);
        answer["lost"] = json!(lost(self.lost));
        answer["same"] = (self.before.is_some() && is_same(before, &now)).into();
        (answer["short"], answer["shortAfter"], answer["free"]) =
            (json!(short), json!(short_after), json!(drive.about().free));
        Ok((changes, answer))
    }
}

/// Whether a player would find exactly the same on it afterwards.
pub(super) fn is_same(before: &Library, now: &Loaded) -> bool {
    let new = &now.pack.library;
    let fits = |song: &&decks_types::Song| !now.too_long.contains(&song.id);
    let place = |library: &Library, at: &u32| library.songs[*at as usize].id;
    let lists = |library: &Library| -> Vec<(String, Vec<AudioId>)> {
        let songs = |list: &decks_types::Playlist| {
            list.songs.iter().map(|at| place(library, at)).filter(|id| !now.too_long.contains(id)).collect()
        };
        library.playlists.iter().map(|list| (list.name.clone(), songs(list))).collect()
    };
    before.songs.len() == new.songs.iter().filter(fits).count()
        && before.songs.iter().zip(new.songs.iter().filter(fits)).all(|(old, song)| {
            let file = decks_types::Song { place: old.place.clone(), size: old.size, sum: old.sum, ..song.clone() };
            *old == file
        })
        && before.corrections == new.corrections
        && lists(before) == lists(new)
}

/// Our files on a stick, and our folders. Everything else there belongs to somebody else.
struct There {
    files: Vec<OurFile>,
    folders: HashSet<PathBuf>,
}

struct OurFile {
    /// Inside `DECKS`.
    place: String,
    /// The end of its name, which has the number of the song. A Mac can give the letters before it back in another way.
    key: String,
    bytes: u64,
}

/// `Artist - Title [3fa9c04d-2].mp3` gives `3fa9c04d-2].mp3`, and a waveform its whole name.
fn key(place: &str) -> &str {
    let name = place.rsplit('/').next().unwrap_or(place);
    name.rsplit_once(" [").map_or(name, |(_, key)| key)
}

impl There {
    fn look(top: &Path) -> std::io::Result<Self> {
        let ours = top.join(decks_stick::FOLDER);
        let mut there = Self { files: Vec::new(), folders: HashSet::new() };
        for kind in ["MUSIC", "WAVES"] {
            let mut open = vec![ours.join(kind)];
            while let Some(folder) = open.pop() {
                let all = match fs::read_dir(&folder) {
                    Err(err) if err.kind() == ErrorKind::NotFound => continue,
                    all => all?,
                };
                for entry in all {
                    let entry = entry?;
                    let about = entry.metadata()?;
                    if about.is_dir() {
                        open.push(entry.path());
                    } else if let Ok(place) = entry.path().strip_prefix(&ours) {
                        let place = place.to_string_lossy().into_owned();
                        let key = key(&place).to_string();
                        there.files.push(OurFile { place, key, bytes: about.len() });
                    }
                }
                there.folders.insert(folder);
            }
        }
        there.folders.extend(ours.is_dir().then_some(ours));
        Ok(there)
    }

    /// Whether this file is of one of these songs.
    fn is_of(file: &OurFile, ids: &HashSet<String>, short: &HashSet<&str>) -> bool {
        let Some(id) = file.key.split(['.', ']', '-']).next() else { return false };
        if file.place.starts_with("WAVES/") { ids.contains(id) } else { short.contains(id) }
    }

    /// How many bytes are missing for the new songs beside the old ones, and how many when the old ones go first. The
    /// writer has the last word. It also counts what this only estimates, so this is a little more.
    fn lacks(&self, free: u64, top: &Path, before: &Library, now: &Loaded) -> (u64, u64) {
        let block = rustix::fs::statvfs(top).map_or(4096, |room| room.f_frsize.max(room.f_bsize)).min(1 << 20);
        let whole = |bytes: u64| bytes.div_ceil(block) * block;
        let ids: HashSet<_> = now.ids.iter().map(AudioId::to_string).collect();
        let short = ids.iter().map(|id| &id[..8]).collect();
        let had: HashSet<_> = before.songs.iter().map(|song| song.id).collect();
        let here: HashSet<_> = self.files.iter().filter_map(|file| Some((file.key.get(..8)?, file.bytes))).collect();
        let waits = |song: &decks_types::Song, bytes: u64| here.contains(&(&song.id.to_string()[..8], bytes));
        let mut needed = 0;
        if now.new + now.waiting > 0 {
            for (song, file) in now.pack.library.songs.iter().zip(&now.pack.files) {
                if had.contains(&song.id) || now.too_long.contains(&song.id) {
                    continue;
                }
                let bytes = file.metadata().map_or(0, |about| about.len());
                // Four bytes for each of the 150 columns in a second.
                needed += whole((song.seconds * 600.0) as u64 + 128);
                needed += if now.waiting > 0 && waits(song, bytes) { 0 } else { whole(bytes) };
            }
            // Three copies of the list, and what the writer keeps free for the corrections of players.
            let words = |song: &decks_types::Song| {
                400 + song.title.len() + song.artist.len() + song.album.len() + song.genre.len()
            };
            let library = &now.pack.library;
            let places: usize = library.playlists.iter().map(|list| 4 * list.songs.len() + list.name.len() + 16).sum();
            let list = library.songs.iter().map(words).sum::<usize>() + places + 120 * library.corrections.len();
            needed += 4 * list as u64 + (9 << 20);
        }
        let named: HashSet<_> = before.songs.iter().map(|song| key(&song.place)).collect();
        let waves: HashSet<_> = before.songs.iter().map(|song| song.id.to_string()).collect();
        let (mut nobody, mut old) = (0, 0);
        for file in self.files.iter().filter(|file| !Self::is_of(file, &ids, &short)) {
            let is_old = named.contains(file.key.as_str())
                || file.place.starts_with("WAVES/") && file.key.get(..32).is_some_and(|id| waves.contains(id));
            if is_old { old += file.bytes } else { nobody += file.bytes }
        }
        (needed.saturating_sub(free + nobody), needed.saturating_sub(free + nobody + old))
    }

    /// After a cancel: takes away what the copy had brought, and nothing that was there before. `new` is a stick that had
    /// nothing of ours.
    fn put_back(&self, stick: &Ready, ids: &HashSet<String>, new: bool) -> Result<(), decks_stick::Problem> {
        let cant = |err: std::io::Error| decks_stick::Problem(format!("The stick can't be read: {err}."));
        let now = Self::look(stick.top()).map_err(cant)?;
        let short = ids.iter().map(|id| &id[..8]).collect();
        let had: HashSet<_> = self.files.iter().map(|file| file.key.as_str()).collect();
        let mut changed = HashSet::new();
        for file in now.files.iter().filter(|file| !had.contains(file.key.as_str()) && Self::is_of(file, ids, &short)) {
            stick.remove(&file.place)?;
            changed.extend(file.place.rsplit_once('/').map(|(folder, _)| folder));
        }
        for folder in changed {
            stick.flush(folder)?;
        }
        if new {
            // The note goes first. Without it, a list that is left is still a list.
            for file in ["LIBRARY.NR", "LIBRARY.1", "LIBRARY.2", "LIBRARY.3"] {
                stick.remove(file)?;
            }
            stick.flush("")?;
        }
        let mut made: Vec<_> = now.folders.difference(&self.folders).collect();
        made.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
        for folder in made {
            // Only an empty one goes.
            let _ = fs::remove_dir(folder);
        }
        Ok(())
    }
}

/// Reads the songs that are new on the stick, and compares each byte with the file on the Mac. The names of those that are
/// wrong.
fn again(
    home: &Home,
    wrote: &Wrote,
    now: &Loaded,
    there: &There,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(At),
) -> Result<Vec<String>, String> {
    let had: HashSet<_> = there.files.iter().map(|file| file.key.as_str()).collect();
    let files: HashMap<_, _> = now.pack.library.songs.iter().map(|song| song.id).zip(&now.pack.files).collect();
    let library = &wrote.filled.library;
    let new: Vec<_> = library.songs.iter().filter(|song| !had.contains(key(&song.place))).collect();
    let of = new.iter().map(|song| song.size).sum();
    let (mut bytes, mut wrong) = (0, Vec::new());
    for (done, song) in new.iter().enumerate() {
        let Some(original) = files.get(&song.id) else { continue };
        let copy = decks_store::music(wrote.stick.top(), song);
        let mut each = |more: u64| {
            tell(At { stage: "Comparing", done, total: new.len(), name: &song.title, bytes: bytes + more, of });
            !stop.load(Ordering::Relaxed)
        };
        match are_equal(&copy, original, &mut each) {
            Ok(None) => return Ok(wrong),
            Ok(Some(true)) => {}
            // The owner changed the original in the meantime.
            Ok(Some(false)) | Err(Side::Mac) if !home.still(song.id, original) => {}
            // The disk of the Mac is gone. The stick has all of it, as far as anybody can tell.
            Err(Side::Mac) => {}
            Ok(Some(false)) => wrong.push(name(song)),
            // One that can't be read is damaged, unless the whole stick is gone.
            Err(Side::Stick(err)) if fs::read_dir(wrote.stick.top().join(decks_stick::FOLDER)).is_err() => {
                return Err(format!("The stick can't be read: {err}."));
            }
            Err(Side::Stick(_)) => wrong.push(name(song)),
        }
        bytes += song.size;
    }
    Ok(wrong)
}

/// Which file couldn't be read.
enum Side {
    Stick(std::io::Error),
    Mac,
}

/// `None` when `each` said stop.
fn are_equal(copy: &Path, original: &Path, each: &mut dyn FnMut(u64) -> bool) -> Result<Option<bool>, Side> {
    let mut copy = File::open(copy).map_err(Side::Stick)?;
    let mut original = File::open(original).map_err(|_| Side::Mac)?;
    let (mut a, mut b, mut done) = (vec![0; 1 << 20], vec![0; 1 << 20], 0);
    loop {
        if !each(done) {
            return Ok(None);
        }
        let read = fill(&mut copy, &mut a).map_err(Side::Stick)?;
        if read != fill(&mut original, &mut b).map_err(|_| Side::Mac)? || a[..read] != b[..read] {
            return Ok(Some(false));
        }
        if read < a.len() {
            return Ok(Some(true));
        }
        done += read as u64;
    }
}

/// Reads until the piece is full or the file ends.
fn fill(file: &mut File, piece: &mut [u8]) -> std::io::Result<usize> {
    let mut done = 0;
    while done < piece.len() {
        match file.read(&mut piece[done..]) {
            Ok(0) => break,
            Ok(read) => done += read,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(done)
}

/// How far it is.
#[derive(Default)]
struct At<'a> {
    stage: &'a str,
    done: usize,
    total: usize,
    name: &'a str,
    /// Of all that have to be copied or read. 0 of 0 in a stage that has none.
    bytes: u64,
    of: u64,
}

impl<'a> From<&Now<'a>> for At<'a> {
    fn from(now: &Now<'a>) -> Self {
        let plain = |stage, done, total| At { stage, done, total, ..At::default() };
        match now {
            Now::Took(_) | Now::Going(_) => plain("Getting ready", 0, 0),
            Now::Reading { done, of } => plain("Checking", *done, *of),
            Now::Filling(Step::Looking { .. }) => plain("Getting ready", 0, 0),
            Now::Filling(Step::Copying { title, number, of, bytes, of_bytes }) => {
                At { stage: "Copying", done: number - 1, total: *of, name: title, bytes: *bytes, of: *of_bytes }
            }
            Now::Filling(Step::Removing { done, of }) => plain("Removing", *done, *of),
            Now::Filling(Step::Publishing) => plain("Finishing", 0, 0),
            Now::Checking { done, of } => plain("Checking", *done, *of),
        }
    }
}

/// So long between two updates of one stage. A test sees each of them.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 100 });

fn seldom(send: &mut dyn FnMut(Value)) -> impl FnMut(At) {
    let mut last: Option<(Instant, String)> = None;
    move |At { stage, done, total, name, bytes, of }| {
        if last.as_ref().is_none_or(|(time, old)| old != stage || time.elapsed() >= PAUSE) {
            send(json!({"stage": stage, "done": done, "total": total, "name": name, "bytes": bytes, "of": of}));
            last = Some((Instant::now(), stage.into()));
        }
    }
}

/// What the owner chose for each stick, and which ones need a repair of their files. Nothing is lost with it.
struct Choices {
    file: PathBuf,
    all: BTreeMap<String, Value>,
}

impl Choices {
    fn read(dir: &Path) -> Self {
        let file = dir.join(CHOICES);
        let all = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { file, all }
    }

    fn of(&self, stick: u64) -> Value {
        self.all.get(&stick.to_string()).map_or(Value::Null, |one| one["chosen"].clone())
    }

    fn doubt(&self, stick: u64) -> bool {
        self.all.get(&stick.to_string()).is_some_and(|one| one["doubt"] == true)
    }

    /// `chosen` is what the page sent: `{all, keys}`.
    fn set(&mut self, stick: u64, chosen: &Value) {
        let keys = chosen["keys"].as_array().map(|keys| keys.iter().filter(|key| key.is_string()).collect::<Vec<_>>());
        if let Some(keys) = keys.filter(|_| stick != 0) {
            let chosen = json!({"all": chosen["all"] == true, "keys": keys});
            self.change(stick, "chosen", chosen);
        }
    }

    fn set_doubt(&mut self, stick: u64, doubt: bool) {
        if self.doubt(stick) != doubt {
            self.change(stick, "doubt", doubt.into());
        }
    }

    fn change(&mut self, stick: u64, name: &str, value: Value) {
        self.all.entry(stick.to_string()).or_insert_with(|| json!({}))[name] = value;
        let new = self.file.with_extension("new");
        let bytes = serde_json::to_vec_pretty(&self.all).unwrap_or_default();
        let _ = fs::write(&new, bytes).and_then(|()| fs::rename(&new, &self.file));
    }
}
