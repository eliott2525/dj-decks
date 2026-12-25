//! Sticks on Linux. As root, it uses the programs `mount` and `umount`. For anyone else, it asks the service UDisks,
//! which allows it for sticks and cards.

use crate::Problem;
use crate::run::{Answer, Run};
use crate::stick::{self, About, Format, Found, Kind, System};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug)]
pub struct Linux(pub Arc<dyn Run>);

/// One line of `/proc/self/mountinfo`.
#[derive(Debug, Clone, PartialEq)]
struct Mount {
    /// `8:1`, the number of the partition. `0:41` and the like for anything that is no disk.
    number: String,
    /// The folder of the disk that is shown. `/` is all of it.
    root: String,
    folder: PathBuf,
    kind: String,
    from: String,
    options: Vec<String>,
}

/// Spaces and other signs are written like `\040`.
fn plain(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let digits = after.get(..3).filter(|d| byte == b'\\' && d.iter().all(|d| (b'0'..=b'7').contains(d)));
        match digits {
            Some(d) => {
                bytes.push(d.iter().fold(0u8, |sum, d| sum.wrapping_mul(8).wrapping_add(d - b'0')));
                rest = &after[3..];
            }
            None => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn read_mount(line: &str) -> Option<Mount> {
    // 36 35 8:1 / /media/me/MY\040STICK rw,nosuid shared:1 - vfat /dev/sda1 rw,uid=1000
    let (left, right) = line.split_once(" - ")?;
    let mut left = left.split(' ').skip(2);
    let (number, root, folder, options) = (left.next()?, left.next()?, left.next()?, left.next()?);
    let mut right = right.split(' ');
    let (kind, from) = (right.next()?, right.next()?);
    let options = options.split(',').chain(right.next().unwrap_or("").split(',')).map(str::to_owned).collect();
    let [number, kind] = [number, kind].map(str::to_owned);
    Some(Mount { number, root: plain(root), folder: plain(folder).into(), kind, from: plain(from), options })
}

/// Folders that belong to the computer itself. The disk that has one of them is its own, also when it is a USB disk or
/// the card of a small computer.
const OWN: [&str; 9] = ["/", "/boot", "/boot/efi", "/boot/firmware", "/usr", "/var", "/home", "/nix", "/opt"];

impl Linux {
    fn run(&self, program: &str, words: &[&str]) -> Result<Answer, Problem> {
        self.0.run(program, words).map_err(|err| stick::cant_start(program, &err))
    }

    /// The first line of a small file of the system, or nothing.
    fn line(&self, path: PathBuf) -> String {
        self.0.text(&path).unwrap_or_default().lines().next().unwrap_or_default().trim().to_owned()
    }

    fn mounts(&self) -> Result<Vec<Mount>, Problem> {
        let text = self.0.text(Path::new("/proc/self/mountinfo"));
        let text = text.map_err(|err| Problem(format!("Linux doesn't say which disks are there: {err}.")))?;
        Ok(text.lines().filter_map(read_mount).collect())
    }

    /// Where Linux describes this partition. Programs like `ntfs-3g` hide its number, but not its device.
    fn node(&self, mount: &Mount) -> Option<PathBuf> {
        let link = if mount.number.starts_with("0:") {
            Path::new("/sys/class/block").join(mount.from.strip_prefix("/dev/")?)
        } else {
            Path::new("/sys/dev/block").join(&mount.number)
        };
        self.0.real(&link).ok()
    }

    /// The whole disk that a partition is on.
    fn whole(&self, node: &Path) -> PathBuf {
        let part = !self.line(node.join("partition")).is_empty();
        node.parent().filter(|_| part).unwrap_or(node).to_owned()
    }

    /// The disks that the computer runs from. Several disks can be put together into one, so this looks below, too.
    fn own_disks(&self, mounts: &[Mount]) -> BTreeSet<PathBuf> {
        let own = mounts.iter().filter(|mount| OWN.iter().any(|own| mount.folder == Path::new(own)));
        let mut look: Vec<PathBuf> = own.filter_map(|mount| self.node(mount)).collect();
        let mut disks = BTreeSet::new();
        while let Some(node) = look.pop() {
            let below = self.0.names(&node.join("slaves")).unwrap_or_default();
            look.extend(below.iter().filter_map(|name| self.0.real(&Path::new("/sys/class/block").join(name)).ok()));
            disks.insert(self.whole(&node));
        }
        disks
    }

    /// What is on the partition: its format, version, number and name.
    fn content(&self, device: &str, number: &str) -> Vec<(String, String)> {
        // This looks at the disk itself, but not everybody may.
        if let Ok(answer) = self.0.run("blkid", &["-p", "-o", "export", device])
            && answer.good()
        {
            let pairs = answer.out.lines().filter_map(|line| line.split_once('='));
            return pairs.map(|(key, value)| (key.to_owned(), value.replace('\\', ""))).collect();
        }
        // This is what the system saw when the stick came in, and everybody may read it.
        let seen = self.0.text(&Path::new("/run/udev/data").join(format!("b{number}"))).unwrap_or_default();
        let pairs = seen.lines().filter_map(|line| line.strip_prefix("E:ID_FS_")?.split_once('='));
        pairs.map(|(key, value)| (key.to_owned(), value.to_owned())).collect()
    }

    fn found(&self, mount: &Mount, own: &BTreeSet<PathBuf>) -> Option<Found> {
        let node = self.node(mount)?;
        let whole = self.whole(&node);
        let name = |node: &Path| node.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let whole_name = name(&whole);
        let usb = whole.components().any(|part| {
            let digits = part.as_os_str().to_str().and_then(|part| part.strip_prefix("usb"));
            digits.is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        });
        // Memory that is soldered in has the type MMC.
        let card = whole_name.starts_with("mmcblk") && self.line(whole.join("device/type")) == "SD";
        let removable = self.line(whole.join("removable")) == "1";
        let kind = if whole_name.starts_with("loop") {
            Kind::Image
        } else if (usb || card || removable) && !own.contains(&whole) {
            Kind::Outside
        } else {
            Kind::Inside
        };

        let device = format!("/dev/{}", name(&node));
        let content =
            if kind == Kind::Inside { Vec::new() } else { self.content(&device, &self.line(node.join("dev"))) };
        let get =
            |key: &str| content.iter().find(|(k, _)| k == key).map(|(_, value)| value.clone()).unwrap_or_default();
        let format = match (mount.kind.as_str(), get("VERSION").as_str()) {
            ("exfat", _) => Format::Exfat,
            ("vfat", "FAT32") => Format::Fat32,
            ("vfat", "") => Format::Other("an old kind of FAT, or one that we couldn't find out".into()),
            ("vfat", old) => Format::Other(old.to_owned()),
            (kind, _) => {
                let kind = if kind == "fuseblk" { get("TYPE") } else { kind.to_owned() };
                Format::Other(match kind.as_str() {
                    "ntfs" | "ntfs3" => "NTFS".into(),
                    "hfsplus" => "HFS+".into(),
                    // It can be written, but not through this helper program.
                    "exfat" => "exFAT through a helper program (FUSE)".into(),
                    _ => kind,
                })
            }
        };
        let owner = ["uid=", "gid=", "fmask=", "dmask="];
        let label = get("LABEL");
        let folder = mount.folder.clone();
        let about = About {
            name: if label.trim().is_empty() { name(&folder) } else { label },
            format,
            size: self.line(node.join("size")).parse::<u64>().unwrap_or(0) * 512,
            free: stick::free(&folder).unwrap_or(0),
            device,
            read_only: mount.options.iter().any(|option| option == "ro"),
            folder,
        };
        Some(Found {
            about,
            kind,
            volume: get("UUID"),
            turn: self.line(whole.join("diskseq")),
            locked: [&whole, &node].iter().any(|node| self.line(node.join("ro")) == "1"),
            whole: format!("/dev/{whole_name}"),
            keep: mount.options.iter().filter(|option| owner.iter().any(|o| option.starts_with(o))).cloned().collect(),
        })
    }

    /// The places where a device is mounted. The newest comes first.
    fn places(&self, device: &str) -> Result<Vec<Mount>, Problem> {
        let mut places: Vec<Mount> = self.mounts()?;
        places.retain(|mount| self.node(mount).is_some_and(|node| node.file_name() == Path::new(device).file_name()));
        places.reverse();
        Ok(places)
    }

    fn root(&self) -> Result<bool, Problem> {
        Ok(self.run("id", &["-u"])?.out.trim() == "0")
    }

    fn unmount_device(&self, device: &str, name: &str) -> Result<(), Problem> {
        // The same disk can be mounted several times, also over itself.
        for _ in 0..16 {
            let Some(mount) = self.places(device)?.into_iter().next() else { return Ok(()) };
            let answer = if self.root()? {
                self.run("umount", &[&mount.folder.to_string_lossy()])?
            } else {
                self.run("udisksctl", &["unmount", "--no-user-interaction", "-b", device])?
            };
            if answer.good() {
                continue;
            }
            if answer.err.contains("busy") {
                return Err(stick::in_use(name, None));
            }
            return Err(Problem(format!("\"{name}\" can't be taken off: {}. Nothing was written.", answer.short())));
        }
        Err(Problem(format!("\"{name}\" is mounted again and again by another program. Nothing was written.")))
    }

    /// Asks the service UDisks about a partition. It gives `true` or `false`.
    fn ask_service(&self, device: &str, what: &str) -> bool {
        let object = format!("/org/freedesktop/UDisks2/block_devices/{}", device.trim_start_matches("/dev/"));
        let (service, face) = ("org.freedesktop.UDisks2", "org.freedesktop.UDisks2.Filesystem");
        // A repair can take long, and `busctl` would only wait for 25 seconds.
        let words = ["--timeout=3600", "call", service, &object, face, what, "a{sv}", "0"];
        self.0.run("busctl", &words).is_ok_and(|answer| answer.good() && answer.out.trim() == "b true")
    }
}

impl System for Linux {
    fn all(&self) -> Result<Vec<Found>, Problem> {
        let mounts = self.mounts()?;
        let own = self.own_disks(&mounts);
        let mut all: Vec<Found> = Vec::new();
        for mount in mounts.iter().filter(|mount| mount.root == "/") {
            let found = self.found(mount, &own).filter(|found| found.kind != Kind::Inside);
            // Once is enough for a disk that is mounted at two places.
            all.extend(found.filter(|found| all.iter().all(|one| one.about.device != found.about.device)));
        }
        Ok(all)
    }

    fn at(&self, folder: &Path) -> Result<Option<Found>, Problem> {
        let mounts = self.mounts()?;
        // The last one that was mounted there hides the others.
        let mount = mounts.iter().rev().find(|mount| mount.folder == folder);
        let own = self.own_disks(&mounts);
        Ok(mount.filter(|mount| mount.root == "/").and_then(|mount| self.found(mount, &own)))
    }

    fn now(&self, found: &Found) -> Result<Option<Found>, Problem> {
        let own = self.own_disks(&self.mounts()?);
        let mounts = self.places(&found.about.device)?;
        // The folder from before counts first, when it is mounted at two places.
        let same = mounts.iter().find(|mount| mount.folder == found.about.folder);
        let whole = mounts.iter().find(|mount| mount.root == "/");
        Ok(same.or(whole).and_then(|mount| self.found(mount, &own)))
    }

    fn network(&self, folder: &Path) -> bool {
        let mounts = self.mounts().unwrap_or_default();
        let around = mounts.iter().filter(|mount| folder.starts_with(&mount.folder));
        let nearest = around.max_by_key(|mount| mount.folder.components().count());
        let kinds = ["nfs", "nfs4", "cifs", "smb3", "fuse.sshfs", "fuse.rclone", "9p", "davfs", "ceph"];
        nearest.is_some_and(|mount| kinds.contains(&mount.kind.as_str()))
    }

    fn unmount(&self, found: &Found) -> Result<(), Problem> {
        self.unmount_device(&found.about.device, &found.about.name)
    }

    /// Both programs end with 0 only when nothing is wrong. With 1 they repaired something, but `fsck.fat` also ends
    /// with 1 when it couldn't even open the disk. And one pass isn't always enough for it: it first gives a half made
    /// folder an end, and only the next pass takes this folder away. So it runs until it finds nothing any more.
    fn repair(&self, found: &Found) -> Result<(), Problem> {
        const PASSES: usize = 4;
        let About { name, device, format, .. } = &found.about;
        let (program, repair) = if *format == Format::Fat32 { ("fsck.fat", "-a") } else { ("fsck.exfat", "-y") };
        let mut last = self.run(program, &[repair, device])?;
        for _ in 1..PASSES {
            if last.code != 1 || last.no_right() {
                break;
            }
            // Another program can have mounted it in between, and a disk in use must not be repaired.
            self.unmount(found)?;
            last = self.run(program, &[repair, device])?;
        }
        if last.good() {
            return Ok(());
        }
        if !last.no_right() {
            return Err(stick::not_repaired(name, &last.short()));
        }
        if (0..PASSES).any(|_| self.ask_service(device, "Repair") && self.ask_service(device, "Check")) {
            return Ok(());
        }
        Err(stick::no_right(name, device))
    }

    fn mount(&self, found: &Found) -> Result<(), Problem> {
        let About { name, device, format, folder, .. } = &found.about;
        if !self.places(device)?.is_empty() {
            return Ok(());
        }
        let answer = if self.root()? {
            let place = folder.to_string_lossy();
            // UDisks takes its folders away when the disk is gone.
            self.run("mkdir", &["-p", &place])?;
            // Without `utf8`, FAT32 spoils all names with accents (rule S12).
            let (kind, options) = match format {
                Format::Fat32 => ("vfat", "rw,nosuid,nodev,noatime,utf8=1,shortname=mixed"),
                _ => ("exfat", "rw,nosuid,nodev,noatime"),
            };
            let options = [options.to_owned(), found.keep.join(",")].join(",");
            self.run("mount", &["-t", kind, "-o", options.trim_end_matches(','), device, &place])?
        } else {
            self.run("udisksctl", &["mount", "--no-user-interaction", "-b", device])?
        };
        if answer.good() {
            return Ok(());
        }
        Err(Problem(format!(
            "\"{name}\" couldn't be opened again: {}. Take it out and put it in again.",
            answer.short()
        )))
    }

    fn eject(&self, found: &Found) -> Result<(), Problem> {
        // Linux writes everything on the disk before it lets go of it. We don't switch off its power: a card reader that
        // is built in would then be gone until the computer starts again.
        let whole = Path::new(&found.whole).file_name();
        let mounts = self.mounts()?;
        let nodes: BTreeSet<PathBuf> = mounts.iter().filter_map(|mount| self.node(mount)).collect();
        for node in nodes.iter().filter(|node| self.whole(node).file_name() == whole) {
            let device = format!("/dev/{}", node.file_name().unwrap_or_default().to_string_lossy());
            self.unmount_device(&device, &found.about.name)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_mountinfo_is_read() {
        let line = r"36 35 8:1 / /media/me/MY\040STICK\134 rw,nosuid shared:1 master:2 - vfat /dev/sda1 ro,uid=1000";
        let mount = read_mount(line).unwrap();
        assert_eq!((mount.number.as_str(), mount.kind.as_str(), mount.from.as_str()), ("8:1", "vfat", "/dev/sda1"));
        assert_eq!(mount.folder, Path::new("/media/me/MY STICK\\"));
        assert_eq!(mount.options, ["rw", "nosuid", "ro", "uid=1000"]);
        assert_eq!(read_mount("36 35 8:1 /"), None);
        assert_eq!(plain(r"caf\303\251 \9 \04"), r"café \9 \04");
    }
}
