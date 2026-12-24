//! Sticks on a Mac, with `diskutil` and Apple's repair programs.
//!
//! Who may repair: macOS gives the device files of every disk to the user who is logged in on the screen, with the right
//! to read and write (`DAServer.c` in Apple's DiskArbitration). So no `sudo` is needed there, and also not for
//! `diskutil repairVolume`. Someone who only came in over the network has no such right.

use crate::Problem;
use crate::run::{Answer, Run};
use crate::stick::{self, About, Format, Found, Kind, System};
use plist::{Dictionary, Value};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DISKUTIL: &str = "/usr/sbin/diskutil";

#[derive(Debug)]
pub struct Mac(pub Arc<dyn Run>);

impl Mac {
    fn run(&self, program: &str, words: &[&str]) -> Result<Answer, Problem> {
        self.0.run(program, words).map_err(|err| stick::cant_start(program, &err))
    }

    /// The answer of `diskutil` as a table. `None` when it doesn't know this disk.
    fn table(&self, words: &[&str]) -> Result<Option<Dictionary>, Problem> {
        let answer = self.run(DISKUTIL, words)?;
        let table = Value::from_reader_xml(answer.out.as_bytes()).ok().and_then(Value::into_dictionary);
        match table {
            Some(table) if answer.good() && !yes(&table, "Error") => Ok(Some(table)),
            Some(_) => Ok(None),
            None => Err(Problem(format!("diskutil gave an answer that we can't read: {}.", answer.short()))),
        }
    }

    /// `which` is a device or a top folder. `None` when nothing is there, or when it isn't mounted.
    fn info(&self, which: &str) -> Result<Option<Found>, Problem> {
        let Some(table) = self.table(&["info", "-plist", which])? else { return Ok(None) };
        let folder = text(&table, "MountPoint");
        if folder.is_empty() {
            return Ok(None);
        }
        let folder = PathBuf::from(folder);
        let whole = text(&table, "ParentWholeDisk");
        // An outside disk says that it isn't internal. A card reader inside the Mac is internal, but its cards can be
        // taken out. When the Mac doesn't say, it counts as one of its own.
        let outside = table.get("Internal").and_then(Value::as_boolean) == Some(false) || yes(&table, "RemovableMedia");
        let kind = if text(&table, "BusProtocol") == "Disk Image" {
            Kind::Image
        } else if outside && !whole.is_empty() && !self.own_disks()?.contains(&whole) {
            Kind::Outside
        } else {
            Kind::Inside
        };
        let name = text(&table, "VolumeName");
        let about = About {
            name: if name.is_empty() { last_name(&folder) } else { name },
            format: format(&table),
            size: number(&table, "TotalSize"),
            free: stick::free(&folder).unwrap_or(0),
            device: format!("/dev/{}", text(&table, "DeviceIdentifier")),
            read_only: !yes(&table, "WritableVolume"),
            folder,
        };
        let locked = table.get("WritableMedia").and_then(Value::as_boolean) == Some(false);
        let volume = text(&table, "VolumeUUID");
        Ok(Some(Found {
            about,
            kind,
            whole: format!("/dev/{whole}"),
            volume,
            turn: String::new(),
            locked,
            keep: Vec::new(),
        }))
    }

    /// The whole disks that the Mac itself runs from. It can have been started from an outside one.
    fn own_disks(&self) -> Result<Vec<String>, Problem> {
        let Some(table) = self.table(&["info", "-plist", "/"])? else {
            return Err(Problem("The Mac doesn't say which disk is its own, so nothing is written.".into()));
        };
        let stores = table.get("APFSPhysicalStores").and_then(Value::as_array).into_iter().flatten();
        let stores = stores.filter_map(Value::as_dictionary).map(|store| {
            // `disk0s2` is on `disk0`.
            let store = text(store, "APFSPhysicalStore");
            let digits = store.strip_prefix("disk").unwrap_or("").chars().take_while(char::is_ascii_digit).count();
            store.chars().take(4 + digits).collect()
        });
        Ok(stores.chain([text(&table, "ParentWholeDisk")]).collect())
    }
}

fn text(table: &Dictionary, key: &str) -> String {
    table.get(key).and_then(Value::as_string).unwrap_or_default().to_owned()
}

fn number(table: &Dictionary, key: &str) -> u64 {
    table.get(key).and_then(Value::as_unsigned_integer).unwrap_or(0)
}

fn yes(table: &Dictionary, key: &str) -> bool {
    table.get(key).and_then(Value::as_boolean) == Some(true)
}

fn last_name(folder: &Path) -> String {
    folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
}

fn format(table: &Dictionary) -> Format {
    let names = [text(table, "FilesystemName"), text(table, "FilesystemUserVisibleName")];
    match text(table, "FilesystemType").as_str() {
        "exfat" => Format::Exfat,
        // FAT12 and FAT16 have the same type.
        "msdos" if names.iter().any(|name| name.contains("FAT32")) => Format::Fat32,
        kind => {
            let [exact, shown] = names;
            Format::Other([shown, exact, kind.to_owned()].into_iter().find(|name| !name.is_empty()).unwrap_or_default())
        }
    }
}

/// All places where something is mounted, in the answer of `diskutil list -plist`: whole disks, partitions, and the
/// volumes of APFS.
fn mounted(value: &Value, places: &mut Vec<String>) {
    match value {
        Value::Array(all) => all.iter().for_each(|one| mounted(one, places)),
        Value::Dictionary(table) => {
            let place = text(table, "MountPoint");
            if !place.is_empty() {
                places.push(place);
            }
            table.values().for_each(|one| mounted(one, places));
        }
        _ => {}
    }
}

impl System for Mac {
    fn all(&self) -> Result<Vec<Found>, Problem> {
        // Not only `external`: a card reader inside the Mac isn't in that list.
        let Some(table) = self.table(&["list", "-plist"])? else {
            return Err(Problem("The Mac doesn't say which disks it has.".into()));
        };
        let mut places = Vec::new();
        table.get("AllDisksAndPartitions").into_iter().for_each(|all| mounted(all, &mut places));
        let mut all = Vec::new();
        for place in places.iter().filter(|place| *place != "/" && !place.starts_with("/System/")) {
            // One that is gone since a moment ago is left out.
            all.extend(self.info(place)?.filter(|found| found.kind != Kind::Inside));
        }
        Ok(all)
    }

    fn at(&self, folder: &Path) -> Result<Option<Found>, Problem> {
        // Not compared as text: a Mac can write the accents of one name in two ways. An ordinary folder could also give
        // an answer, about the disk around it.
        let same = |found: &Found| {
            let who = |folder: &Path| std::fs::metadata(folder).map(|data| (data.dev(), data.ino())).ok();
            who(folder).is_some() && who(folder) == who(&found.about.folder)
        };
        match self.info(&folder.to_string_lossy())?.filter(same) {
            Some(found) => Ok(Some(found)),
            None => Ok(self.all()?.into_iter().find(same)),
        }
    }

    fn now(&self, found: &Found) -> Result<Option<Found>, Problem> {
        self.info(&found.about.device)
    }

    fn network(&self, folder: &Path) -> bool {
        // //me@server/music on /Volumes/music (smbfs, nodev, nosuid, mounted by me)
        let Ok(answer) = self.0.run("/sbin/mount", &[]) else { return false };
        answer.out.lines().any(|line| {
            let Some((before, kind)) = line.rsplit_once(" (") else { return false };
            let on_network = ["smbfs", "afpfs", "nfs", "webdav", "ftp"].iter().any(|name| kind.starts_with(name));
            let place = before.split_once(" on ").map(|(_, place)| place);
            on_network && place.is_some_and(|place| folder.starts_with(place))
        })
    }

    fn unmount(&self, found: &Found) -> Result<(), Problem> {
        let answer = self.run(DISKUTIL, &["unmount", &found.about.device])?;
        if answer.good() {
            return Ok(());
        }
        // Volume MUSIC on disk4s1 failed to unmount: dissented by PID 412 (/System/Library/.../Finder)
        let said = format!("{}{}", answer.out, answer.err);
        let after = said.split_once("PID ").and_then(|(_, rest)| rest.split_once('(')).map(|(_, rest)| rest);
        let by = after.and_then(|rest| rest.split([')', '\n']).next()).map(|path| last_name(Path::new(path)));
        Err(stick::in_use(&found.about.name, by.as_deref().filter(|by| !by.is_empty())))
    }

    /// macOS repairs exFAT itself while it mounts it, but not FAT32. We do both, and don't trust that it did.
    fn repair(&self, found: &Found) -> Result<(), Problem> {
        let About { name, device, format, .. } = &found.about;
        let program = if *format == Format::Fat32 { "/sbin/fsck_msdos" } else { "/sbin/fsck_exfat" };
        let raw = device.replacen("/dev/disk", "/dev/rdisk", 1);
        // Both end with 0 when the disk is clean, or when all errors were repaired. Any other number means that errors
        // are left: 8, or 200 to 207 since macOS 13. Without the right to write, the disk may still look clean.
        let good = |answer: &Answer| answer.good() && !answer.no_right();
        let first = self.run(program, &["-y", &raw])?;
        if good(&first) {
            return Ok(());
        }
        // `diskutil` starts the same program, but as another user.
        let second = self.run(DISKUTIL, &["repairVolume", device])?;
        if good(&second) {
            return Ok(());
        }
        if first.no_right() {
            return Err(stick::no_right(name, &format!("{device} {raw}")));
        }
        Err(stick::not_repaired(name, &first.short()))
    }

    fn mount(&self, found: &Found) -> Result<(), Problem> {
        let answer = self.run(DISKUTIL, &["mount", &found.about.device])?;
        if answer.good() {
            return Ok(());
        }
        Err(Problem(format!(
            "\"{}\" couldn't be opened again: {}. Take it out and put it in again.",
            found.about.name,
            answer.short()
        )))
    }

    fn eject(&self, found: &Found) -> Result<(), Problem> {
        let answer = self.run(DISKUTIL, &["eject", &found.whole])?;
        if answer.good() {
            return Ok(());
        }
        Err(Problem(format!(
            "\"{}\" can't be ejected: {}. Close all files, windows and terminals that use it, and try again. Don't pull \
             it out before.",
            found.about.name,
            answer.short()
        )))
    }
}
