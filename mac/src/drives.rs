//! The sticks that are in this Mac. [`Sticks`] tells the window when one comes or goes, and gives each a number, so that
//! the page never names a place. [`Drives`] is the comparison of the old page, which never writes.
use decks_home::{Home, Pack};
use decks_stick::{About, Format, Ready, Stick};
use decks_types::{Library, Song};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Something that the owner can copy to.
#[derive(Debug, Clone)]
pub enum Drive {
    /// `image`: a test said that a disk image is fine. Nothing else does.
    Real { stick: Stick, image: bool },
    /// A folder that plays a stick in a test. It has no repair, and nobody can pull it out while a file is open.
    #[cfg(any(test, not(target_os = "macos")))]
    Folder(About),
}

impl Drive {
    pub fn about(&self) -> &About {
        match self {
            Drive::Real { stick, .. } => stick.about(),
            #[cfg(any(test, not(target_os = "macos")))]
            Drive::Folder(about) => about,
        }
    }

    /// Why nothing can be copied to it, and what the owner can do.
    pub fn why_not(&self) -> Option<String> {
        let About { format, read_only, .. } = self.about();
        if let Format::Other(other) = format {
            return Some(format!(
                "Its format is {other}, and the player reads exFAT and FAT32. Use another stick, or erase this one as \
                 ExFAT in Disk Utility. That takes everything off it."
            ));
        }
        if matches!(self, Drive::Real { stick, .. } if stick.why_not().is_some()) {
            return Some(
                "It is locked. A card and its adapter can have a small switch on the side. Take it out, move the switch \
                 away from LOCK, and put it in again."
                    .into(),
            );
        }
        read_only.then(|| "It can only be read now. Take it out and put it in again, or use another stick.".into())
    }

    /// Takes it off, repairs it and mounts it again (rule S4). Nothing can be written before.
    pub fn ready(&self) -> Result<Ready, String> {
        match self {
            Drive::Real { stick, .. } => stick.clone().make_ready().map_err(|why| why.0),
            #[cfg(any(test, not(target_os = "macos")))]
            Drive::Folder(about) => Ready::test_folder(&about.folder).map_err(|why| why.0),
        }
    }

    /// The same one, as it is mounted now. `None` when it was pulled out.
    pub fn now(&self) -> Option<Drive> {
        let now = match self {
            Drive::Real { stick, image: true } => {
                Drive::Real { stick: Stick::test_image(&stick.about().folder).ok()?, image: true }
            }
            Drive::Real { .. } => {
                let all = Stick::all().ok()?.into_iter().map(|stick| Drive::Real { stick, image: false });
                return all.into_iter().find(|one| one.is(self));
            }
            #[cfg(any(test, not(target_os = "macos")))]
            Drive::Folder(about) => about.folder.is_dir().then(|| self.clone())?,
        };
        now.is(self).then_some(now)
    }

    /// Whether this is the same disk. Its folder and its free room can be others.
    fn is(&self, other: &Drive) -> bool {
        let (a, b) = (self.about(), other.about());
        (&a.device, &a.name, &a.format, a.size) == (&b.device, &b.name, &b.format, b.size)
    }

    fn eject(self) -> Result<(), String> {
        match self {
            Drive::Real { stick, .. } => stick.eject().map_err(|why| why.0),
            #[cfg(any(test, not(target_os = "macos")))]
            Drive::Folder(about) => std::fs::rename(&about.folder, about.folder.with_extension("ejected"))
                .map_err(|err| format!("“{}” can't be ejected: {err}.", about.name)),
        }
    }
}

/// All that are in now. A Mac has no pretend stick, so a test puts a file `test-image` into the folder of the library. It
/// says where a disk image is mounted. A folder or a disk of the Mac itself never counts, whatever the file says.
#[cfg(target_os = "macos")]
fn find(dir: &Path) -> Result<Vec<Drive>, String> {
    let all = Stick::all().map_err(|why| why.0)?;
    let image = std::fs::read_to_string(dir.join("test-image"));
    let image = image.ok().and_then(|folder| Stick::test_image(Path::new(folder.trim_end())).ok());
    let real = all.into_iter().map(|stick| Drive::Real { stick, image: false });
    Ok(real.chain(image.map(|stick| Drive::Real { stick, image: true })).collect())
}

/// Something that is other when a stick came or went. `diskutil` takes too long to ask it each second.
#[cfg(target_os = "macos")]
fn signs(_: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let disks = std::fs::read_dir("/Volumes").into_iter().flatten().flatten();
    let mut disks: Vec<_> = disks
        .map(|disk| format!("{:?} {:?}", disk.file_name(), disk.metadata().map(|about| about.dev()).ok()))
        .collect();
    disks.sort();
    disks.join("\n")
}

/// A test has a file `sticks` beside its library. Each line is the folder where one is mounted, a disk image too, or
/// describes a folder that plays one: `{"path", "format", "size", "free"}`.
#[cfg(not(target_os = "macos"))]
fn find(dir: &Path) -> Result<Vec<Drive>, String> {
    let lines = std::fs::read_to_string(dir.with_file_name("sticks")).unwrap_or_default();
    Ok(lines.lines().filter_map(played).collect())
}

#[cfg(not(target_os = "macos"))]
fn played(line: &str) -> Option<Drive> {
    let Ok(said) = serde_json::from_str::<Value>(line) else {
        let folder = Path::new(line);
        let real = Stick::at(folder).map(|stick| Drive::Real { stick, image: false });
        return real.or_else(|_| Stick::test_image(folder).map(|stick| Drive::Real { stick, image: true })).ok();
    };
    let folder = PathBuf::from(said["path"].as_str()?).canonicalize().ok()?;
    let room = rustix::fs::statvfs(&folder).ok()?;
    let format = match said["format"].as_str().unwrap_or("exFAT") {
        "exFAT" => Format::Exfat,
        "FAT32" => Format::Fat32,
        other => Format::Other(other.into()),
    };
    Some(Drive::Folder(About {
        name: folder.file_name()?.to_string_lossy().into_owned(),
        size: said["size"].as_u64().unwrap_or(room.f_blocks * room.f_frsize),
        free: said["free"].as_u64().unwrap_or(room.f_bavail * room.f_frsize),
        device: folder.display().to_string(),
        read_only: said["locked"] == true,
        folder,
        format,
    }))
}

#[cfg(not(target_os = "macos"))]
fn signs(dir: &Path) -> String {
    let lines = std::fs::read_to_string(dir.with_file_name("sticks")).unwrap_or_default();
    let there = |line: &str| played(line).is_some().to_string();
    lines.lines().map(there).chain([lines.clone()]).collect::<Vec<_>>().join("\n")
}

/// The sticks that the page knows, by number.
#[derive(Clone)]
pub struct Sticks(Arc<Shared>);

struct Shared {
    dir: PathBuf,
    /// Every one that was ever in, so that the same stick keeps its number when a copy takes it off and mounts it again.
    known: Mutex<Vec<Drive>>,
    /// What the page heard last. The lock is held while somebody looks.
    there: Mutex<There>,
}

struct There {
    list: Value,
    signs: String,
    /// A copy takes the stick off and mounts it again. The window must not think that somebody pulled it out.
    held: bool,
}

/// While it lives, nobody looks which sticks are there.
pub struct Hold(Sticks);

impl Drop for Hold {
    fn drop(&mut self) {
        let mut there = self.0.0.there.lock().unwrap();
        // Its free room is another one now.
        (there.held, there.signs) = (false, String::from("?"));
    }
}

impl Sticks {
    pub fn new(dir: &Path) -> Self {
        let there = There { list: json!([]), signs: String::new(), held: false };
        Self(Arc::new(Shared { dir: dir.into(), known: Mutex::default(), there: Mutex::new(there) }))
    }

    /// These, in this order, with the numbers from 0.
    #[cfg(test)]
    pub fn test(dir: &Path, drives: Vec<Drive>) -> Self {
        let sticks = Self::new(dir);
        *sticks.0.known.lock().unwrap() = drives;
        sticks
    }

    fn scan(&self) -> Result<Value, String> {
        let found = find(&self.0.dir)?;
        Ok(found.into_iter().map(|drive| self.describe(drive)).collect())
    }

    /// What the page learns when it asks for the list.
    fn look(&self) -> Result<Value, String> {
        let mut there = self.0.there.lock().unwrap();
        if !there.held {
            // Read the signs first so a change during the scan triggers another look.
            let signs = signs(&self.0.dir);
            there.list = self.scan()?;
            there.signs = signs;
        }
        Ok(there.list.clone())
    }

    fn describe(&self, drive: Drive) -> Value {
        let mut known = self.0.known.lock().unwrap();
        let at = known.iter().position(|one| one.is(&drive)).unwrap_or(known.len());
        let About { name, format, size, free, .. } = drive.about();
        let answer = json!({
            "id": at.to_string(), "name": name, "format": format.to_string(), "size": size, "free": free,
            "why": drive.why_not()
        });
        if at == known.len() {
            known.push(drive);
        } else {
            known[at] = drive;
        }
        answer
    }

    pub fn get(&self, id: &Value) -> Result<Drive, String> {
        let known = self.0.known.lock().unwrap();
        let drive = id.as_str().and_then(|id| id.parse::<usize>().ok()).and_then(|at| known.get(at));
        drive.cloned().ok_or_else(|| "Choose a stick.".into())
    }

    /// The number of the stick that this folder is on.
    pub fn around(&self, folder: &Path) -> Option<String> {
        // Learn any new drive numbers without consuming a change meant for the page.
        let there = self.0.there.lock().unwrap();
        if !there.held {
            self.scan().ok()?;
        }
        drop(there);
        let folder = folder.canonicalize().ok()?;
        let known = self.0.known.lock().unwrap();
        let at = known.iter().position(|one| folder.starts_with(&one.about().folder) && one.now().is_some())?;
        Some(at.to_string())
    }

    pub fn hold(&self) -> Hold {
        self.0.there.lock().unwrap().held = true;
        Hold(self.clone())
    }

    /// Takes a stick off, so that it can be pulled out.
    pub fn eject(&self, id: &Value) -> Result<Value, String> {
        let drive = self.get(id)?;
        let name = drive.about().name.clone();
        let _hold = self.hold();
        let now = drive.now().ok_or_else(|| format!("“{name}” isn't there any more."))?;
        now.eject()?;
        // A successful reply removes the stick from the page immediately. It can
        // be back with exactly the same details before the next poll.
        if let Some(list) = self.0.there.lock().unwrap().list.as_array_mut() {
            list.retain(|one| &one["id"] != id);
        }
        Ok(json!({"name": name}))
    }

    fn poll(&self) -> Option<Value> {
        let mut there = self.0.there.lock().unwrap();
        if there.held {
            return None;
        }
        let signs = signs(&self.0.dir);
        if there.signs == signs {
            return None;
        }
        let list = self.scan().ok()?;
        there.signs = signs;
        if list == there.list {
            return None;
        }
        there.list = list.clone();
        Some(list)
    }

    /// Answers the page, and tells it when a stick came or went.
    pub fn watch(self, asked: mpsc::Receiver<crate::Request>, tell: impl Fn(Value)) {
        loop {
            match asked.recv_timeout(Duration::from_secs(1)) {
                Ok(request) => request.reply(self.look()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(list) = self.poll() {
                        tell(json!({"sticks": list}));
                    }
                }
            }
        }
    }
}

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
                .push("Corrections on the drive have not been imported. This compares song membership only.".into());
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
        warnings.push("A whole-library export would drop the listed songs. Check missing sources first.".into());
    }
    json!({"add":add, "remove":remove, "keep":here.intersection(&there).count(), "warnings":warnings})
}

#[cfg(test)]
mod tests {
    use super::*;
    use decks_types::AudioId;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reinsert_between_polls() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("decks-reinsert-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let folder = root.join("MY STICK");
        fs::create_dir(&folder).unwrap();
        // Even the free space is identical when it comes back.
        let drive = json!({"path": folder, "size": 1_000_000, "free": 500_000});
        fs::write(root.join("sticks"), drive.to_string()).unwrap();
        let sticks = Sticks::new(&root.join("library"));
        let before = sticks.look().unwrap();
        sticks.eject(&before[0]["id"]).unwrap();
        fs::rename(folder.with_extension("ejected"), &folder).unwrap();
        let returned = sticks.poll();
        let repeated = sticks.poll();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(returned, Some(before));
        assert_eq!(repeated, None);
    }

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
