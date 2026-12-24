//! Puts music, waveforms and the library on a stick, in an order that is safe at every moment: rules S10 to S12.
//!
//! 1. Look at what is there. A song that a readable library has, with a file of the right length, is kept as it is.
//! 2. Take away files that no readable library names, and that the new one doesn't need. There can be three readable
//!    libraries, and all of them count.
//! 3. Copy what is missing. No library names these files yet, so a broken copy does no harm.
//! 4. Wait until all of it is safe, and only then publish the library.
//! 5. Take away what no library names any more. The files of songs that are gone go two fills later, because the two
//!    libraries before this one still name them.
//!
//! When a file doesn't fit, the files that are only in older libraries have to go first. So the library without the
//! missing songs is published until no older one is left. Then the old files go, and the copying goes on.
//!
//! With [`fill_whole`], the library that is on the stick stays the one in use until everything new is there (rule S10a).
//! When there is too little room, only the files of the libraries before it go: it is written over them, as it is. And a
//! file that it names is never written over, also not to repair it: the repaired one goes beside it.
//!
//! When a `fill` was broken off, whole files can be there that no library names. Their names say which song they should
//! be, but not that they are finished. So the next `fill` compares them with the file on the Mac, and copies only what
//! is different. Reading a stick is much faster than writing it.

use crate::check::sum_of;
use crate::copies::{self, COPIES};
use crate::names::{self, MUSIC, WAVES};
use crate::notebook::by_chance;
use crate::{Problem, bytes, disk, publish, read};
use decks_stick::{FOLDER, Ready};
use decks_types::{AudioId, Library, Playlist, Song};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// What the Mac wants on a stick.
pub struct Load<'a> {
    /// The songs without a `place`, `size` and `sum`, and without `stick` and `number`: [`fill`] finds those out.
    pub library: Library,
    /// The music file of each song on the Mac, in the order of the songs.
    pub files: Vec<PathBuf>,
    /// The bytes of the waveform of a song, when there is one. Asked up to twice for each song.
    pub wave: &'a dyn Fn(AudioId) -> Option<Vec<u8>>,
    /// Whether this file on the Mac still holds this song. Asked after a copy.
    pub still: &'a dyn Fn(AudioId, &Path) -> bool,
    /// The largest number that the Mac remembers for this stick, or 0.
    pub last: u64,
}

/// What [`fill`] did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filled {
    /// What is on the stick now, exactly as [`read`] gives it.
    pub library: Library,
    /// Songs that were copied, and the bytes of those.
    pub copied: usize,
    pub bytes: u64,
    /// Songs that were there already.
    pub kept: usize,
    /// Files that no library names any more, and that were taken away.
    pub removed: usize,
    /// Songs that aren't on the stick, and why. After a stop, the ones that had no turn yet aren't listed.
    pub failed: Vec<(AudioId, String)>,
    /// So many bytes more must be free for everything to fit. 0 when it did.
    pub missing: u64,
    /// `stop` became true. What is on the stick is complete, but not everything that was asked for.
    pub stopped: bool,
    /// Only after [`fill_whole`]: not everything got there, so the stick still has the library from before. The songs that
    /// were copied wait beside it, and the next fill finds them.
    pub old_stays: bool,
}

/// What [`fill`] does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    /// Looks at what is on the stick already: this many songs of all.
    Looking { done: usize, of: usize },
    /// Copies the song with this title. `number` counts from 1. The bytes are those of all songs that have to be copied.
    Copying { title: &'a str, number: usize, of: usize, bytes: u64, of_bytes: u64 },
    /// Takes away old files.
    Removing { done: usize, of: usize },
    /// Writes the library.
    Publishing,
}

/// FAT32 can't hold a longer file. So it is refused on exFAT too: the owner can use another stick next time.
pub const LONGEST: u64 = u32::MAX as u64;
const TOO_LONG: &str = "The file is longer than 4 GB, which is too long for a USB stick.";

/// Makes the stick hold these songs, playlists and corrections. A problem with a file on the Mac only fails that song. A
/// problem with the stick stops everything.
pub fn fill(stick: &Ready, load: &Load, stop: &AtomicBool, tell: &mut dyn FnMut(Step)) -> Result<Filled, Problem> {
    fill_as(stick, load, How::default(), stop, tell)
}

/// The same, after [`check`](crate::check) with `deep` found damaged files. `wrong` are the songs of these. Their files
/// are read, and written again when their content is really wrong. A plain [`fill`] sees missing files and wrong
/// lengths, but it doesn't read all of the music, so it can't see a changed byte.
pub fn fill_again(
    stick: &Ready,
    load: &Load,
    wrong: &[AudioId],
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Step),
) -> Result<Filled, Problem> {
    fill_as(stick, load, How { wrong, ..How::default() }, stop, tell)
}

/// The same, but all or nothing (rule S10a): after a stop, a song that can't be copied or too little room, a player still
/// finds the library from before, with all of its songs. A stick without a library has nothing to lose, so there it is the
/// same as [`fill_again`]. A song that is too long for any stick stays out, and doesn't keep the others from it.
pub fn fill_whole(
    stick: &Ready,
    load: &Load,
    wrong: &[AudioId],
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Step),
) -> Result<Filled, Problem> {
    fill_as(stick, load, How { wrong, whole: true, ..How::default() }, stop, tell)
}

/// For tests: as if our folder on the stick could only hold this many bytes.
#[doc(hidden)]
pub fn fill_limited(
    stick: &Ready,
    load: &Load,
    wrong: &[AudioId],
    limit: Option<u64>,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Step),
) -> Result<Filled, Problem> {
    fill_as(stick, load, How { wrong, limit, ..How::default() }, stop, tell)
}

/// How to fill.
#[derive(Clone, Copy, Default)]
pub struct How<'a> {
    /// See [`fill_again`].
    pub wrong: &'a [AudioId],
    /// See [`fill_whole`].
    pub whole: bool,
    /// So many bytes stay free, for others who use the same disk.
    pub leave: u64,
    /// See [`fill_limited`].
    pub limit: Option<u64>,
}

/// All of the above in one.
pub fn fill_as(
    stick: &Ready,
    load: &Load,
    How { wrong, whole, leave, limit }: How,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Step),
) -> Result<Filled, Problem> {
    let good = copies::all(stick.top())?;
    let mut work = Work {
        stick,
        load,
        leave,
        limit,
        stop,
        tell,
        here: files_here(stick.top())?,
        done: HashMap::new(),
        wanted: HashSet::new(),
        changed: BTreeSet::new(),
        unsure: Vec::new(),
        repaired: false,
        too_long: 0,
        old_waves: Vec::new(),
        id: good.iter().map(|library| library.stick).find(|&id| id != 0).map_or_else(by_chance, Ok)?,
        number: good.iter().map(|library| library.number).chain([load.last]).max().unwrap_or(0),
        library_size: 0,
        old: good.first().filter(|_| whole).cloned(),
        filled: Filled::default(),
    };
    let Some(jobs) = work.look(&good, wrong)? else {
        // Nothing was changed yet.
        let library = good.into_iter().next().unwrap_or_default();
        return Ok(Filled { library, stopped: true, old_stays: work.old.is_some(), ..Filled::default() });
    };
    drop(good);
    work.tidy()?;
    work.copy_all(&jobs)?;
    let all_there = !work.filled.stopped && work.filled.missing == 0 && work.filled.failed.len() == work.too_long;
    if work.old.is_some() && !all_there {
        // What was copied is safe, and no library names it.
        work.flush()?;
        return Ok(Filled { library: read(stick.top())?.library, old_stays: true, ..work.filled });
    }
    work.publish()?;
    if work.repaired {
        // An older library still names the damaged file. When the newest one is lost some day, or the repaired file, that
        // one would count as good, because only its content is wrong. So no library may name it any more.
        work.make_room()?;
    }
    work.tidy()?;
    let now = read(stick.top())?;
    // As bytes, because a number that is no number isn't equal to itself.
    if now.older || bytes::library_to(&now.library) != bytes::library_to(&work.library()) {
        return Err(Problem::Damaged("The stick doesn't give back the library that was just written.".into()));
    }
    Ok(Filled { library: now.library, ..work.filled })
}

/// Something to copy.
struct Job {
    /// The place in the list of songs.
    song: usize,
    /// Where the music goes, inside `DECKS`, and its length. `None` when it is there already.
    music: Option<(String, u64)>,
    /// Where the waveform goes, and its length. `None` when it is there, or when there is none.
    wave: Option<(String, u64)>,
}

/// Where a song is on the stick, from the top, and the length and checksum of its file.
struct Done {
    place: String,
    size: u64,
    sum: [u8; 16],
}

/// How a copy ended, without a problem of the stick.
enum Copied {
    Yes(Done, bool),
    No(String),
    Stopped,
}

struct Work<'a, 'l> {
    stick: &'a Ready,
    load: &'a Load<'l>,
    leave: u64,
    limit: Option<u64>,
    stop: &'a AtomicBool,
    tell: &'a mut dyn FnMut(Step),
    /// All files with a name of our form: their place inside `DECKS` and their length, by the key of the place.
    here: HashMap<String, (String, u64)>,
    /// Songs whose music is on the stick.
    done: HashMap<AudioId, Done>,
    /// The keys of all files that the new library needs.
    wanted: HashSet<String>,
    /// Folders whose names must be flushed before a library may name them.
    changed: BTreeSet<String>,
    /// Files that a broken off `fill` left. All of their bytes can be read, but nobody knows whether the stick has them
    /// already or only the memory of the computer. They must be flushed before a library may name them.
    unsure: Vec<String>,
    /// A new file goes beside a damaged one.
    repaired: bool,
    /// Songs of `failed` that no stick can ever hold.
    too_long: usize,
    /// Waveforms that have a newer one next to them.
    old_waves: Vec<String>,
    id: u64,
    number: u64,
    /// About how many bytes the new library takes.
    library_size: u64,
    /// The library that stays in use until everything new is there (rule S10a).
    old: Option<Library>,
    filled: Filled,
}

impl Work<'_, '_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Finds out what is there and what has to be copied. It only reads. `None` when `stop` became true.
    fn look(&mut self, good: &[Library], wrong: &[AudioId]) -> Result<Option<Vec<Job>>, Problem> {
        let (load, top) = (self.load, self.stick.top());
        let wrong: HashSet<AudioId> = wrong.iter().copied().collect();
        // The newest library comes first. `true` for its songs.
        let mut before: HashMap<AudioId, Vec<(bool, &Song)>> = HashMap::new();
        let mut owners: HashMap<String, AudioId> = HashMap::new();
        let songs =
            good.iter().enumerate().flat_map(|(n, library)| library.songs.iter().map(move |song| (n == 0, song)));
        for (newest, song) in songs {
            before.entry(song.id).or_default().push((newest, song));
            owners.extend(names::key_from_top(&song.place).map(|key| (key, song.id)));
        }
        // What a player finds now isn't written over: a stop would take the file away.
        let old = self.old.iter().flat_map(|library| &library.songs);
        let stays: HashSet<String> =
            old.filter_map(|song| names::key_from_top(&song.place)).filter(|key| self.here.contains_key(key)).collect();
        let mut seen = HashSet::new();
        let mut jobs = Vec::new();
        for (i, song) in load.library.songs.iter().enumerate() {
            (self.tell)(Step::Looking { done: i, of: load.library.songs.len() });
            if self.stopped() {
                return Ok(None);
            }
            if !seen.insert(song.id) {
                continue;
            }
            let doubt = wrong.contains(&song.id);
            let is_here = |(newest, old): &&(bool, &Song)| {
                let length = names::key_from_top(&old.place).and_then(|key| self.here.get(&key)).map(|here| here.1);
                // One that can't be read is as bad as a changed one: it will be written again.
                let sum_fits = || sum_of(&crate::music(top, old), self.stop).is_ok_and(|sum| sum == Some(old.sum));
                // A song that comes back can have left because its file was damaged, and `check` only looks at the newest.
                length == Some(old.size) && (*newest && !doubt || sum_fits())
            };
            let mut job = Job { song: i, music: None, wave: None };
            if let Some((_, old)) = before.get(&song.id).and_then(|songs| songs.iter().find(is_here)) {
                let done = Done { place: old.place.clone(), size: old.size, sum: old.sum };
                self.wanted.extend(names::key_from_top(&old.place));
                self.done.insert(song.id, done);
                self.filled.kept += 1;
            } else if self.stopped() {
                return Ok(None);
            } else {
                let file = load.files.get(i).map_or(Path::new(""), PathBuf::as_path);
                let size = match std::fs::metadata(file) {
                    Ok(about) if !about.is_file() => Err("It is no file.".to_string()),
                    Ok(about) if about.len() > LONGEST => {
                        self.too_long += 1;
                        Err(TOO_LONG.to_string())
                    }
                    Ok(about) => Ok(about.len()),
                    Err(err) => Err(cant_be_read(&err)),
                };
                let size = match size {
                    Ok(size) => size,
                    Err(why) => {
                        self.filled.failed.push((song.id, why));
                        continue;
                    }
                };
                // Another song with the same name and the same first signs of the id: that takes a lot of bad luck.
                let free = |place: &String| {
                    let key = names::key(place);
                    owners.get(&key).is_none_or(|owner| *owner == song.id)
                        && !self.wanted.contains(&key)
                        && !stays.contains(&key)
                };
                let Some(place) = (1..).map(|copy| names::music(song, file, copy)).find(free) else { continue };
                let is_damaged =
                    |(_, old): &(bool, &Song)| names::key_from_top(&old.place).is_some_and(|key| stays.contains(&key));
                self.repaired |= before.get(&song.id).is_some_and(|songs| songs.iter().any(is_damaged));
                self.wanted.insert(names::key(&place));
                job.music = Some((place, size));
            }
            job.wave = self.look_at_wave(song.id, doubt || !before.contains_key(&song.id));
            if job.music.is_some() || job.wave.is_some() {
                jobs.push(job);
            }
        }
        Ok(Some(jobs))
    }

    /// Whether the waveform has to be written, and where.
    fn look_at_wave(&mut self, id: AudioId, doubt: bool) -> Option<(String, u64)> {
        let places = names::waves(id);
        self.wanted.extend(places.iter().map(|place| names::key(place)));
        let new = (self.load.wave)(id)?;
        let here: [Option<(String, u64)>; 2] =
            places.each_ref().map(|place| self.here.get(&names::key(place)).cloned());
        let folder = self.stick.top().join(FOLDER);
        let same = |(place, length): &(String, u64)| {
            // A waveform ends with a checksum of all of it. So the last bytes say whether it is the same one, and we don't
            // have to read 10 GB for 50,000 songs. After a power cut, the end can be there without the middle. So all of
            // it is read when no library has this song, and before one of two is taken away.
            let from = if doubt || here.iter().all(Option::is_some) { 0 } else { new.len().saturating_sub(32) };
            *length == new.len() as u64 && end_of(&folder.join(place), from as u64).is_ok_and(|end| end == new[from..])
        };
        if let Some(right) = here.iter().position(|here| here.as_ref().is_some_and(same)) {
            let other = here[1 - right].clone().map(|(place, _)| place);
            // The other one goes, and then this one is the only one.
            if doubt || other.is_some() {
                self.unsure.push(places[right].clone());
            }
            self.old_waves.extend(other);
            return None;
        }
        // Next to the old one. When there are two, over the one that a player wouldn't take.
        let to = match &here {
            [None, _] => 0,
            [_, None] => 1,
            [Some((first, _)), Some(_)] => {
                let bytes = std::fs::read(folder.join(first)).unwrap_or_default();
                usize::from(decks_wave::Wave::from_bytes(&bytes).is_ok())
            }
        };
        Some((places[to].clone(), new.len() as u64))
    }

    /// How many more bytes this job takes than there are now.
    fn needs(&self, job: &Job) -> u64 {
        let more = |(place, length): &(String, u64)| {
            length.saturating_sub(self.here.get(&names::key(place)).map_or(0, |here| here.1))
        };
        job.music.iter().chain(&job.wave).map(more).sum()
    }

    /// Some room is never used for music. The three copies of the library can still grow to the size of the new one, and
    /// a quarter more. 8 MB are for the corrections of the players: 1,000 of them take less than 1 MB for each player.
    /// And a disk gives room in blocks of up to 128 KB, for the music and the waveform.
    fn reserve(&self) -> u64 {
        let copies = self.library_size + self.library_size / 4;
        let grows: u64 = copies::sizes(self.stick.top()).iter().map(|size| copies.saturating_sub(*size)).sum();
        grows + (8 << 20) + (256 << 10)
    }

    /// Bytes that are free. `None` when nobody knows. Then we try, and a full stick gives an error.
    fn free(&self) -> Option<u64> {
        match self.limit {
            None => self.stick.free().ok().map(|free| free.saturating_sub(self.leave)),
            Some(limit) => Some(limit.saturating_sub(size_of_folder(&self.stick.top().join(FOLDER)))),
        }
    }

    fn copy_all(&mut self, jobs: &[Job]) -> Result<(), Problem> {
        if jobs.is_empty() {
            return Ok(());
        }
        let load = self.load;
        // The places aren't in the library yet. Each has less than 165 bytes.
        self.library_size = (bytes::library_to(&load.library).len() + 165 * load.library.songs.len()) as u64;
        let of_bytes = jobs.iter().filter_map(|job| job.music.as_ref()).map(|(_, size)| size).sum();
        let mut before = 0;
        let mut made_room = false;
        if self.old.is_some() {
            // A part of it is of no use, so it is better to know now.
            let lacks = |work: &Self| {
                let needed = jobs.iter().map(|job| work.needs(job)).sum::<u64>() + work.reserve();
                work.free().map_or(0, |free| needed.saturating_sub(free))
            };
            if lacks(self) > 0 {
                self.make_room_beside_the_old()?;
                made_room = true;
            }
            self.filled.missing = lacks(self);
            if self.filled.missing > 0 {
                return self.no_room(jobs);
            }
        }
        for (number, job) in jobs.iter().enumerate() {
            let song = &load.library.songs[job.song];
            if self.stopped() {
                self.filled.stopped = true;
                return Ok(());
            }
            let mut needed = self.needs(job) + self.reserve();
            let mut free = self.free();
            if free.is_some_and(|free| free < needed) && !made_room {
                // Files take more room than their length, and something else can write on the stick. So this can also
                // happen when all of it seemed to fit.
                if self.old.is_some() {
                    self.make_room_beside_the_old()?
                } else {
                    self.make_room()?
                }
                (made_room, free) = (true, self.free());
                needed = self.needs(job) + self.reserve();
            }
            if let Some(free) = free.filter(|free| *free < needed) {
                let rest: u64 = jobs[number..].iter().map(|job| self.needs(job)).sum();
                self.filled.missing = rest + self.reserve() - free;
                return self.no_room(&jobs[number..]);
            }
            if let Some((place, size)) = &job.music {
                let step = |bytes| Step::Copying {
                    title: &song.title,
                    number: number + 1,
                    of: jobs.len(),
                    bytes: before + bytes,
                    of_bytes,
                };
                match self.copy(song.id, &load.files[job.song], place, *size, &step)? {
                    Copied::Yes(done, new) => {
                        if new {
                            self.filled.copied += 1;
                            self.filled.bytes += done.size;
                        } else {
                            self.filled.kept += 1;
                        }
                        self.done.insert(song.id, done);
                    }
                    Copied::No(why) => {
                        self.filled.failed.push((song.id, why));
                        before += size;
                        continue;
                    }
                    Copied::Stopped => {
                        self.filled.stopped = true;
                        return Ok(());
                    }
                }
                before += size;
            }
            if let Some(((place, _), wave)) = job.wave.as_ref().zip((load.wave)(song.id)) {
                self.make_folder_of(place)?;
                self.stick.copy_in(place, &mut &wave[..], &mut |_| true)?;
                self.here.insert(names::key(place), (place.clone(), wave.len() as u64));
                let places = names::waves(song.id);
                let other = places.iter().find(|other| *other != place).and_then(|o| self.here.get(&names::key(o)));
                self.old_waves.extend(other.map(|(place, _)| place.clone()));
            }
        }
        Ok(())
    }

    /// Nothing more is copied. A song that only misses its new waveform stays, with the old one when that is whole. A
    /// damaged one goes: nobody can draw it, and the stick would look as if it was bad, when it is only full.
    fn no_room(&mut self, rest: &[Job]) -> Result<(), Problem> {
        let missing = (self.filled.missing as f64 / 1e6).ceil();
        let why =
            format!("There is no room for it. {missing} MB more must be free on the stick for everything to fit.");
        for job in rest {
            let id = self.load.library.songs[job.song].id;
            if job.music.is_some() {
                self.filled.failed.push((id, why.clone()));
                continue;
            }
            if self.old.is_some() {
                // Nothing of the library that stays goes away, not even what is damaged.
                continue;
            }
            for place in names::waves(id) {
                let path = self.stick.top().join(FOLDER).join(&place);
                let whole = |bytes: Vec<u8>| decks_wave::Wave::from_bytes(&bytes).is_ok();
                if self.here.contains_key(&names::key(&place)) && std::fs::read(path).is_ok_and(|bytes| !whole(bytes)) {
                    self.stick.remove(&place)?;
                    self.changed.extend(folder_of(&place));
                    self.here.remove(&names::key(&place));
                    self.filled.removed += 1;
                }
            }
        }
        Ok(())
    }

    /// Copies one song, or finds out that all of it is there already.
    fn copy<'s>(
        &mut self,
        id: AudioId,
        from: &Path,
        place: &str,
        size: u64,
        step: &dyn Fn(u64) -> Step<'s>,
    ) -> Result<Copied, Problem> {
        let mut file = match File::open(from) {
            Ok(file) => file,
            Err(err) => return Ok(Copied::No(cant_be_read(&err))),
        };
        let key = names::key(place);
        let path = self.stick.top().join(FOLDER).join(place);
        let (stop, tell) = (self.stop, &mut self.tell);
        tell(step(0));

        let mut old = None;
        if self.here.get(&key).is_some_and(|here| here.1 == size) {
            // From a `fill` that was broken off, or one that `check` doubts.
            let mut sum = blake3::Hasher::new();
            let mut length = 0;
            let whole = disk::pieces(&mut file, &mut |piece| {
                sum.update(piece);
                length += piece.len() as u64;
                tell(step(length));
                !stop.load(Ordering::Relaxed)
            });
            match whole {
                Err(err) => return Ok(Copied::No(cant_be_read(&err))),
                Ok(false) => return Ok(Copied::Stopped),
                Ok(true) => {}
            }
            // If the old one can't be read, it is written again.
            let there = sum_of(&path, stop).unwrap_or_default();
            if stop.load(Ordering::Relaxed) {
                return Ok(Copied::Stopped);
            }
            let sum = disk::short(&sum);
            old = (there == Some(sum) && length == size).then_some((length, sum));
            if let Err(err) = file.seek(SeekFrom::Start(0)) {
                return Ok(Copied::No(cant_be_read(&err)));
            }
        }

        let is_new = old.is_none();
        let (length, sum) = if let Some(old) = old {
            self.unsure.push(place.to_string());
            old
        } else {
            self.make_folder_of(place)?;
            let mut sum = blake3::Hasher::new();
            let mut length = 0;
            let tell = &mut self.tell;
            let written = self.stick.copy_in(place, &mut file, &mut |piece| {
                length += piece.len() as u64;
                if length > LONGEST {
                    return false;
                }
                sum.update(piece);
                tell(step(length));
                !stop.load(Ordering::Relaxed)
            });
            let given_up = match written {
                Ok(Some(_)) => None,
                Ok(None) if length > LONGEST => Some(Copied::No(TOO_LONG.into())),
                Ok(None) => Some(Copied::Stopped),
                Err(problem) if self.stick.has_failed() => return Err(problem.into()),
                // The disk of the Mac made this error, so only this song fails.
                Err(problem) => Some(Copied::No(problem.0)),
            };
            if let Some(why) = given_up {
                self.here.remove(&key);
                return Ok(why);
            }
            self.here.insert(key.clone(), (place.to_string(), length));
            (length, disk::short(&sum))
        };
        if !(self.load.still)(id, from) {
            self.changed.extend(folder_of(place));
            self.stick.remove(place)?;
            self.here.remove(&key);
            return Ok(Copied::No("The file has changed since it was analysed. Look through its folder again.".into()));
        }
        Ok(Copied::Yes(Done { place: names::from_top(place), size: length, sum }, is_new))
    }

    fn make_folder_of(&mut self, place: &str) -> Result<(), Problem> {
        if let Some(folder) = folder_of(place)
            && self.changed.insert(folder.clone())
        {
            self.stick.make_folder(&folder)?;
        }
        Ok(())
    }

    /// Waits until all that was copied or taken away so far is safe.
    fn flush(&mut self) -> Result<(), Problem> {
        for place in std::mem::take(&mut self.unsure) {
            // One that wasn't wanted after all can be gone.
            if self.here.contains_key(&names::key(&place)) {
                self.stick.flush_file(&place)?;
                self.changed.extend(folder_of(&place));
            }
        }
        for folder in std::mem::take(&mut self.changed) {
            self.stick.flush(&folder)?;
        }
        Ok(())
    }

    /// The library as far as its music is on the stick now.
    fn library(&self) -> Library {
        let from = &self.load.library;
        let mut places = Vec::with_capacity(from.songs.len());
        let mut songs = Vec::with_capacity(self.done.len());
        for song in &from.songs {
            let done = self.done.get(&song.id);
            places.push(done.map(|_| songs.len() as u32));
            songs.extend(done.map(|done| Song {
                place: done.place.clone(),
                size: done.size,
                sum: done.sum,
                ..song.clone()
            }));
        }
        let moved = |song: &u32| places.get(*song as usize).copied().flatten();
        let playlists = from.playlists.iter().map(|playlist| Playlist {
            name: playlist.name.clone(),
            songs: playlist.songs.iter().filter_map(moved).collect(),
        });
        Library {
            stick: self.id,
            number: self.number,
            decoder: from.decoder,
            songs,
            playlists: playlists.collect(),
            corrections: from.corrections.clone(),
        }
    }

    fn publish(&mut self) -> Result<(), Problem> {
        (self.tell)(Step::Publishing);
        self.flush()?;
        self.number = self.number.saturating_add(1);
        publish(self.stick, &self.library())
    }

    /// Takes away what no readable library names and the new one doesn't need. Says whether more could go once the
    /// older libraries are gone.
    fn tidy(&mut self) -> Result<bool, Problem> {
        // A waveform goes only when the newer one is safe.
        self.flush()?;
        let mut away = std::mem::take(&mut self.old_waves);
        let mut named = HashSet::new();
        for song in copies::all(self.stick.top())?.iter().flat_map(|library| &library.songs) {
            named.extend(names::key_from_top(&song.place));
            named.extend(names::waves(song.id).iter().map(|place| names::key(place)));
        }
        let others: Vec<(&String, &String)> =
            self.here.iter().filter(|(key, _)| !self.wanted.contains(*key)).map(|(key, (p, _))| (key, p)).collect();
        away.extend(others.into_iter().filter(|(key, _)| !named.contains(*key)).map(|(_, place)| place.clone()));
        away.sort();
        away.dedup();
        for (done, place) in away.iter().enumerate() {
            (self.tell)(Step::Removing { done, of: away.len() });
            self.stick.remove(place)?;
            self.changed.extend(folder_of(place));
            let key = names::key(place);
            self.here.remove(&key);
            self.filled.removed += 1;
        }
        // Before the free room is used again. Otherwise a power cut could leave the old name, with a part of the disk
        // that belongs to another file by then, and the repair would cut one of the two.
        self.flush()?;
        Ok(self.here.keys().any(|key| !self.wanted.contains(key)))
    }

    /// Publishes what is there until no older library names other files, and takes those away.
    fn make_room(&mut self) -> Result<(), Problem> {
        for _ in 0..COPIES {
            if !self.tidy()? {
                return Ok(());
            }
            self.publish()?;
        }
        self.tidy().map(|_| ())
    }

    /// The same, but the library that is in use stays, with all of its files. It is written over the older ones, until
    /// only its own files and the new ones are left.
    fn make_room_beside_the_old(&mut self) -> Result<(), Problem> {
        let Some(old) = self.old.clone() else { return Ok(()) };
        let mut stays: HashSet<String> = old.songs.iter().filter_map(|song| names::key_from_top(&song.place)).collect();
        stays.extend(old.songs.iter().flat_map(|song| names::waves(song.id)).map(|place| names::key(&place)));
        for _ in 0..COPIES {
            self.tidy()?;
            if self.here.keys().all(|key| self.wanted.contains(key) || stays.contains(key)) {
                return Ok(());
            }
            (self.tell)(Step::Publishing);
            self.number = self.number.saturating_add(1);
            publish(self.stick, &Library { stick: self.id, number: self.number, ..old.clone() })?;
        }
        self.tidy().map(|_| ())
    }
}

/// Whether the file of this song seems to be on the stick already, as far as its name and length say. Then a copy was
/// stopped, or an older library has the song. [`fill`] compares all of it before it counts.
pub fn waits(top: &Path, song: &Song, file: &Path, length: u64) -> bool {
    let place = |copy| top.join(FOLDER).join(names::music(song, file, copy));
    (1..=3)
        .any(|copy| std::fs::symlink_metadata(place(copy)).is_ok_and(|about| about.is_file() && about.len() == length))
}

fn cant_be_read(err: &std::io::Error) -> String {
    format!("The music file can't be read: {err}.")
}

fn folder_of(place: &str) -> Option<String> {
    place.rsplit_once('/').map(|(folder, _)| folder.to_string())
}

/// The bytes of a file from this place on.
fn end_of(path: &Path, from: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    Ok(end)
}

/// Every file in `MUSIC` and `WAVES` whose name has our form, by its key. All others are never looked at again.
fn files_here(top: &Path) -> Result<HashMap<String, (String, u64)>, Problem> {
    let mut all = HashMap::new();
    let Some(decks) = disk::folder(top)? else { return Ok(all) };
    let list = |path: &Path| match std::fs::read_dir(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        list => list.and_then(|list| list.collect::<Result<Vec<_>, _>>()).map_err(disk::unread),
    };
    for kind in [MUSIC, WAVES] {
        for folder in list(&decks.join(kind))? {
            let name = folder.file_name();
            let Some(two) = name.to_str().filter(|name| name.len() == 2) else { continue };
            if !folder.file_type().map_err(disk::unread)?.is_dir() {
                continue;
            }
            for file in list(&folder.path())? {
                let name = file.file_name();
                let Some(name) = name.to_str().filter(|name| names::is_ours(kind, two, name)) else { continue };
                let about = file.metadata().map_err(disk::unread)?;
                if about.is_file() {
                    let place = format!("{kind}/{two}/{name}");
                    all.insert(names::key(&place), (place, about.len()));
                }
            }
        }
    }
    Ok(all)
}

/// Only for [`fill_limited`].
fn size_of_folder(path: &Path) -> u64 {
    let Ok(list) = std::fs::read_dir(path) else { return 0 };
    let size = |file: std::fs::DirEntry| match file.metadata() {
        Ok(about) if about.is_dir() => size_of_folder(&file.path()),
        about => about.map_or(0, |about| about.len()),
    };
    list.flatten().map(size).sum()
}
