//! The covers of the songs for the page. One thread does this, one cover after the other: a large one needs time and up to
//! 200 MB, and a disk can be slow. So a small copy of each cover stays in the folder of the library. The copies only save
//! time: without them, each cover is read from its music file again.
use base64::prelude::*;
use decks_cover::Square;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::ops::RangeInclusive;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SIDES: RangeInclusive<u64> = 16..=1024;
/// All copies together take no more bytes than this. Those that nobody has seen for the longest time go first.
const MOST: u64 = 400 << 20;
/// Some disks tell the time of a change in steps of two seconds. A file that changed just now could change once more and
/// look the same, so it gets no copy yet.
const SETTLED: Duration = Duration::from_secs(3);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// What a copy is called before all of it is there.
const HALF: &str = "half";

pub struct Covers {
    folder: PathBuf,
    most: u64,
    settled: Duration,
    /// Looked up at the first question.
    copies: Option<Copies>,
}

impl Covers {
    /// The copies go into a folder of their own in the one of the library.
    pub fn new(library: &Path) -> Covers {
        Covers { folder: library.join("covers"), most: MOST, settled: SETTLED, copies: None }
    }

    /// The address of a PNG, ready for the `src` of a picture. Null when none of the files has a cover that can be shown.
    pub fn read(&mut self, files: &[PathBuf], side: &Value) -> Result<Value, String> {
        let side = side.as_u64().filter(|side| SIDES.contains(side)).ok_or("Ask for a cover of 16 to 1024 pixels.")?;
        for file in files {
            let Some(source) = Source::of(file, side) else { continue };
            let png = match self.copy(&source) {
                Some(png) => png,
                None => {
                    // No cover, or a disk that failed for a moment. Nobody can tell, so the next question looks again.
                    let Some(packed) = decks_cover::packed(file) else { continue };
                    let square = decks_cover::squares(&packed, &[side as usize]).and_then(|mut all| all.pop());
                    // One that can't be shown is remembered as an empty copy, because finding that out can take long.
                    let png = square.map_or(Ok(Vec::new()), |square| packed_again(&square))?;
                    if source.older_than(self.settled) && Source::of(file, side).as_ref() == Some(&source) {
                        self.keep(&source, &png);
                    }
                    png
                }
            };
            if !png.is_empty() {
                return Ok(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png)).into());
            }
        }
        Ok(Value::Null)
    }

    fn copy(&mut self, source: &Source) -> Option<Vec<u8>> {
        let (name, path) = (source.name(), self.path(source.name()));
        let mut file = File::open(&path).ok()?;
        let mut bytes = Vec::new();
        let png = file.read_to_end(&mut bytes).ok().and_then(|_| source.unwrap(&bytes));
        let copies = self.copies();
        let Some(png) = png.map(<[u8]>::to_vec) else {
            // Cut by a power cut, or damaged on the disk.
            copies.forget(name);
            let _ = fs::remove_file(path);
            return None;
        };
        copies.used(name, bytes.len() as u64);
        // The time of the file says after a restart which copies were used last. Once a day is enough for that.
        let now = SystemTime::now();
        if file.metadata().and_then(|about| about.modified()).is_ok_and(|then| then + DAY < now) {
            let _ = file.set_modified(now);
        }
        Some(png)
    }

    /// All of it gets its name in one step, so a program that is killed here leaves no half copy under that name. Without
    /// room, or without the right to write here, there is just no copy.
    fn keep(&mut self, source: &Source, png: &[u8]) {
        let (name, bytes) = (source.name(), source.wrap(png));
        let path = self.path(name);
        let half = path.with_extension(format!("{}.{HALF}", std::process::id()));
        // Never the folder of the library itself: one that is missing must stay missing.
        let _ = fs::create_dir(&self.folder);
        if fs::write(&half, &bytes).and_then(|()| fs::rename(&half, path)).is_err() {
            let _ = fs::remove_file(half);
            return;
        }
        self.copies().used(name, bytes.len() as u64);
        self.make_room();
    }

    fn make_room(&mut self) {
        while let Some(copies) = self.copies.as_mut().filter(|copies| copies.bytes > self.most) {
            let Some(oldest) = copies.oldest() else { return };
            copies.forget(oldest);
            let _ = fs::remove_file(self.path(oldest));
        }
    }

    fn copies(&mut self) -> &mut Copies {
        if self.copies.is_none() {
            self.copies = Some(Copies::look(&self.folder));
            self.make_room();
        }
        self.copies.as_mut().unwrap()
    }

    fn path(&self, name: u64) -> PathBuf {
        self.folder.join(format!("{name:016x}"))
    }
}

fn packed_again(square: &Square) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut png = png::Encoder::new(&mut bytes, square.side as u32, square.side as u32);
    png.set_color(png::ColorType::Rgba);
    png.set_compression(png::Compression::Fast);
    let written = png.write_header().and_then(|mut png| png.write_image_data(&square.rgba));
    written.map_err(|why| format!("The cover can't be shown: {why}."))?;
    Ok(bytes)
}

/// Which file a copy was made from, how that file was at that moment, and the size of the copy. After any change of the
/// file it is another source, so an old copy is never shown for it. This is written in the copy itself.
#[derive(PartialEq)]
struct Source {
    words: Vec<u8>,
    /// Since 1970, the last change of the file or of what the disk knows about it.
    changed: Duration,
}

impl Source {
    /// `None` when the file isn't there.
    fn of(file: &Path, side: u64) -> Option<Source> {
        let about = file.metadata().ok().filter(|about| about.is_file())?;
        // The second time also changes when a program sets the first one back, as some that write tags do. The number of
        // the disk isn't here, because a Mac gives a disk another one when it is connected again.
        let times = [(about.mtime(), about.mtime_nsec()), (about.ctime(), about.ctime_nsec())];
        // Copies that are made in another way need another number here.
        let mut words = format!("cover 1, {side} pixels, {} bytes, {times:?}, ", about.len()).into_bytes();
        words.extend(file.as_os_str().as_bytes());
        let last = times.iter().max().map_or(0, |time| time.0);
        Some(Source { words, changed: Duration::from_secs(last.try_into().unwrap_or(0)) })
    }

    fn older_than(&self, least: Duration) -> bool {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        now.checked_sub(self.changed).is_some_and(|age| age >= least)
    }

    fn name(&self) -> u64 {
        checksum(&self.words)
    }

    /// A checksum over the rest, the length of the words, the words, and the picture.
    fn wrap(&self, png: &[u8]) -> Vec<u8> {
        let rest = [&(self.words.len() as u32).to_le_bytes()[..], &self.words, png].concat();
        [&checksum(&rest).to_le_bytes()[..], &rest].concat()
    }

    /// The picture, when all of it is there and it is of this source.
    fn unwrap<'a>(&self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        let (sum, rest) = bytes.split_first_chunk()?;
        let (length, inside) = rest.split_first_chunk()?;
        let (words, png) = inside.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        (words == self.words && checksum(rest) == u64::from_le_bytes(*sum)).then_some(png)
    }
}

/// FNV-1a. It is there to find damage and to make names, and not to stop somebody who wants to do harm.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3))
}

/// How large the copies are, and in which order they were used.
#[derive(Default)]
struct Copies {
    known: HashMap<u64, (u64, u64)>,
    order: BTreeMap<u64, u64>,
    turn: u64,
    bytes: u64,
}

impl Copies {
    fn look(folder: &Path) -> Copies {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            let Ok(about) = entry.metadata() else { continue };
            let changed = about.modified().unwrap_or(UNIX_EPOCH);
            if path.extension().is_some_and(|end| end == HALF) {
                // From a program that was killed. A second Decks can be writing one at this moment.
                if changed + DAY < SystemTime::now() {
                    let _ = fs::remove_file(&path);
                }
            } else if let (Ok(name), None) = (u64::from_str_radix(name, 16), path.extension()) {
                found.push((changed, name, about.len()));
            }
        }
        found.sort_unstable();
        let mut copies = Copies::default();
        found.into_iter().for_each(|(_, name, bytes)| copies.used(name, bytes));
        copies
    }

    fn used(&mut self, name: u64, bytes: u64) {
        self.forget(name);
        self.turn += 1;
        self.known.insert(name, (self.turn, bytes));
        self.order.insert(self.turn, name);
        self.bytes += bytes;
    }

    fn forget(&mut self, name: u64) {
        if let Some((turn, bytes)) = self.known.remove(&name) {
            self.order.remove(&turn);
            self.bytes -= bytes;
        }
    }

    fn oldest(&self) -> Option<u64> {
        self.order.first_key_value().map(|(_, name)| *name)
    }
}

/// Without copies.
#[cfg(test)]
pub fn read(files: &[PathBuf], side: &Value) -> Result<Value, String> {
    Covers::new(Path::new("/nowhere")).read(files, side)
}

#[cfg(test)]
#[path = "covers_tests.rs"]
mod tests;
