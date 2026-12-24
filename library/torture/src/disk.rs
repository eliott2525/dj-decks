//! Disposable disks: image files in memory, seen as disks through loop devices. It refuses to run anywhere but on
//! GitHub's machines, and it never touches a device that it didn't make.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Fat32,
    Exfat,
}

/// The size of each disk. The limit is 1 GB.
pub const SIZE: u64 = 300 << 20;

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Fat32 => "fat32",
            Format::Exfat => "exfat",
        }
    }

    /// The name that Linux uses.
    fn kind(self) -> &'static str {
        match self {
            Format::Fat32 => "vfat",
            Format::Exfat => "exfat",
        }
    }
}

/// Runs a program, and gives what it printed.
pub fn run(program: &str, words: &[&str]) -> Result<String, String> {
    let out = Command::new(program).args(words).output().map_err(|err| format!("{program}: {err}"))?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    if out.status.success() {
        Ok(text(&out.stdout))
    } else {
        Err(format!("{program} {}: {} {}", words.join(" "), out.status, text(&out.stderr)))
    }
}

/// A folder of our own in memory, for the images and the places where they are mounted.
pub struct Lab(PathBuf);

const PLACE: &str = "/dev/shm/decks-torture-";

impl Lab {
    /// Panics when this isn't one of GitHub's machines, or when we aren't root there.
    pub fn new() -> Lab {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let github = std::env::var("GITHUB_ACTIONS").is_ok_and(|value| value == "true");
        let hosted = std::env::var("RUNNER_ENVIRONMENT").is_ok_and(|value| value == "github-hosted");
        assert!(github && hosted, "This makes disks, so it only runs on GitHub's own machines.");
        assert_eq!(run("id", &["-u"]).as_deref(), Ok("0"), "This needs sudo.");
        let folder = PathBuf::from(format!("{PLACE}{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&folder).unwrap();
        Lab(folder)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// A folder to mount a disk.
    pub fn place(&self, name: &str) -> PathBuf {
        let place = self.0.join(name);
        fs::create_dir_all(&place).unwrap();
        place
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        // Something can still be mounted here after a panic. Then this fails, and the machine is thrown away anyway.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Stops when the image isn't an ordinary file of our own, of at most 1 GB.
fn ours(image: &Path) -> &str {
    let file = fs::symlink_metadata(image).unwrap();
    let text = image.to_str().unwrap();
    assert!(text.starts_with(PLACE) && !text.contains(".."), "{text} isn't ours");
    assert!(file.is_file() && file.len() <= 1 << 30, "{text} isn't a file of at most 1 GB");
    text
}

/// An empty image file.
pub fn empty(path: &Path, size: u64) {
    fs::File::create(path).unwrap().set_len(size).unwrap();
}

/// Makes a file system on an image file.
pub fn format(image: &Path, format: Format) {
    make(ours(image), format);
}

fn make(disk: &str, format: Format) {
    match format {
        Format::Fat32 => run("mkfs.vfat", &["-F", "32", "-n", "TORTURE", disk]),
        Format::Exfat => run("mkfs.exfat", &["-L", "TORTURE", disk]),
    }
    .unwrap();
}

/// Repairs an image file without questions, as a computer does.
pub fn repair(image: &Path, format: Format) -> String {
    fix(ours(image), format)
}

fn fix(disk: &str, format: Format) -> String {
    let (program, words) = match format {
        Format::Fat32 => ("fsck.vfat", ["-a", disk]),
        Format::Exfat => ("fsck.exfat", ["-y", disk]),
    };
    let mut text = String::new();
    // 1 says that something was repaired. As in `decks-stick`, it runs until nothing is found any more.
    for _ in 0..4 {
        let out = Command::new(program).args(words).output().unwrap();
        match out.status.code() {
            Some(0) => return String::new(),
            code => text = format!("{program} gave {code:?}: {}", String::from_utf8_lossy(&out.stdout).trim()),
        }
    }
    text
}

/// What the repair program finds, without changing anything.
pub fn diagnose(image: &Path, format: Format) -> String {
    let program = if format == Format::Fat32 { "fsck.vfat" } else { "fsck.exfat" };
    let out = Command::new(program).args(["-n", ours(image)]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    text.trim().chars().take(900).collect()
}

/// The last things that Linux said about its disks.
pub fn kernel() -> String {
    let text = run("dmesg", &[]).unwrap_or_else(|err| err);
    let lines: Vec<&str> = text.lines().filter(|line| line.contains("FAT") || line.contains("I/O error")).collect();
    lines[lines.len().saturating_sub(25)..].join("\n")
}

/// How often Linux took a folder that it couldn't read for a damaged one.
pub fn lost_folders() -> usize {
    let text = run("dmesg", &[]).unwrap_or_default();
    text.lines().filter(|line| line.contains("corrupted directory (invalid entries)")).count()
}

/// An image file as a disk.
pub struct Loop {
    pub device: String,
    image: PathBuf,
}

impl Loop {
    pub fn new(image: &Path) -> Loop {
        Loop::make(image, false)
    }

    /// Always a new device. `mount -o loop` can take one that is just going away, with its old memory and still closed.
    fn make(image: &Path, closed: bool) -> Loop {
        let words = ["--find", "--show", "--read-only"];
        let words = &words[..if closed { 3 } else { 2 }];
        let device = run("losetup", &[words, &[ours(image)]].concat()).unwrap();
        let disk = Loop { device, image: image.to_owned() };
        disk.sure();
        let state = run("blockdev", &["--getro", &disk.device]).unwrap();
        assert_eq!(state, if closed { "1" } else { "0" }, "{} is open or closed by mistake", disk.device);
        disk
    }

    /// Stops when the device isn't the one that we made for our own file.
    fn sure(&self) {
        let number = self.device.strip_prefix("/dev/loop").and_then(|number| number.parse::<u32>().ok());
        let number = number.unwrap_or_else(|| panic!("{} isn't a loop device", self.device));
        let behind = fs::read_to_string(format!("/sys/block/loop{number}/loop/backing_file")).unwrap();
        assert_eq!(Path::new(behind.trim()), self.image, "{} isn't ours", self.device);
    }

    pub fn sectors(&self) -> u64 {
        fs::metadata(&self.image).unwrap().len() / 512
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        let _ = run("losetup", &["-d", &self.device]);
    }
}

/// A disk that Linux puts together from our loop devices.
pub struct Mapped {
    pub name: String,
}

impl Mapped {
    /// `table` gets the names of the devices. All of them are checked before.
    pub fn new(name: &str, devices: &[&Loop], table: &str) -> Mapped {
        devices.iter().for_each(|device| device.sure());
        let name = format!("decks-torture-{}-{name}", std::process::id());
        run("dmsetup", &["create", &name, "--table", table]).unwrap();
        Mapped { name }
    }

    pub fn device(&self) -> String {
        format!("/dev/mapper/{}", self.name)
    }

    /// Writes a text into the record, between the writes.
    pub fn mark(&self, text: &str) {
        run("dmsetup", &["message", &self.name, "0", "mark", text]).unwrap();
    }

    /// The same disk as a new device, like a stick that comes back. The old one still remembers what it couldn't write,
    /// and would give those errors to the next program.
    pub fn again(&self, table: &str) {
        let gone = (0..50).any(|_| {
            let gone = run("dmsetup", &["remove", &self.name]).is_ok();
            if !gone {
                std::thread::sleep(Duration::from_millis(100));
            }
            gone
        });
        assert!(gone, "{} can't be taken away", self.name);
        run("dmsetup", &["create", &self.name, "--table", table]).unwrap();
    }

    /// Repairs it. Linux may still remember parts of this disk, so nobody may change the image file behind its back.
    pub fn repair(&self, format: Format) -> String {
        fix(&self.device(), format)
    }

    /// Forgets everything, and makes a new file system.
    pub fn renew(&self, format: Format) {
        run("blkdiscard", &["--zeroout", &self.device()]).unwrap();
        make(&self.device(), format);
    }

    /// Another table from now on, without waiting for anything.
    pub fn change(&self, table: &str) {
        run("dmsetup", &["load", &self.name, "--table", table]).unwrap();
        run("dmsetup", &["suspend", "--noflush", "--nolockfs", &self.name]).unwrap();
        run("dmsetup", &["resume", &self.name]).unwrap();
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        for _ in 0..50 {
            if run("dmsetup", &["remove", &self.name]).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("{} can't be taken away", self.name);
    }
}

/// A mounted disk.
pub struct Mounted {
    pub place: PathBuf,
    /// Goes away after the disk is unmounted.
    _disk: Option<Loop>,
}

impl Mounted {
    /// An image file. With `closed`, nothing can be written: not even by Linux itself.
    pub fn image(image: &Path, place: &Path, format: Format, closed: bool) -> Result<Mounted, String> {
        let disk = Loop::make(image, closed);
        let device = disk.device.clone();
        Mounted::device(&device, place, format, closed, Some(disk))
    }

    pub fn mapped(disk: &Mapped, place: &Path, format: Format) -> Result<Mounted, String> {
        Mounted::device(&disk.device(), place, format, false, None)
    }

    /// Only for reading.
    pub fn mapped_closed(disk: &Mapped, place: &Path, format: Format) -> Result<Mounted, String> {
        Mounted::device(&disk.device(), place, format, true, None)
    }

    fn device(device: &str, place: &Path, format: Format, closed: bool, disk: Option<Loop>) -> Result<Mounted, String> {
        let open = if closed { "ro" } else { "rw" };
        // The same words as in `decks-stick`. Without `noatime`, a look at a file would already be a write.
        let names = if format == Format::Fat32 { ",utf8=1,shortname=mixed" } else { "" };
        let to = place.to_str().unwrap();
        run("mount", &["-t", format.kind(), "-o", &format!("{open},noatime{names}"), device, to])?;
        let mounted = Mounted { place: place.to_owned(), _disk: disk };
        // Linux may open a disk only for reading without a word. Then the test would blame the wrong one.
        let now = run("findmnt", &["-n", "-o", "OPTIONS", "--mountpoint", to]).unwrap();
        assert!(now.split(',').any(|one| one == open), "{to} should be {open}, but it is {now}");
        Ok(mounted)
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let place = self.place.to_str().unwrap();
        for _ in 0..50 {
            // `decks-stick` can have taken it off already, and then failed to mount it again.
            if run("mountpoint", &["-q", place]).is_err() || run("umount", &[place]).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("{place} can't be unmounted");
    }
}
