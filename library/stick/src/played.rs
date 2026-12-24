//! Tests with a Mac and a Linux computer that are played. The answers have the format of real ones: `diskutil` on
//! macOS 15 and 26, with other names and numbers. The top folder of the stick is a real folder.

use crate::run::{Answer, Run};
use crate::stick::{Stick, System};
use crate::{Format, Problem, Ready, linux::Linux, mac::Mac};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What goes wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Trouble {
    /// Another program uses the stick.
    Busy,
    /// Errors are left after the repair, however often it runs.
    Broken,
    /// The first pass of the repair makes a new error, and the second one takes it away.
    TwoPasses,
    /// This user may not write on the device.
    NoRight,
    /// Nor may the service that repairs it for him.
    NoService,
    NoMount,
    /// Another stick has its place when it is mounted again.
    Swapped,
    /// It comes back as `NAME 1`.
    Elsewhere,
    /// It can only be read when it comes back.
    ReadOnlyLater,
    /// Another program mounts it while it is repaired: once, or each time.
    MountedOnce,
    MountedAlways,
}

/// One partition of a stick, and the computer around it.
#[derive(Debug, Clone)]
struct Disk {
    linux: bool,
    root: bool,
    /// Our own empty folder.
    home: PathBuf,
    /// Where the stick is mounted now.
    at: Option<PathBuf>,
    bus: &'static str,
    internal: bool,
    removable: bool,
    kind: &'static str,
    kind_name: &'static str,
    size: u64,
    volume: &'static str,
    media_writable: bool,
    writable: bool,
    /// The next pass of the repair finds nothing.
    clean: bool,
    trouble: Vec<Trouble>,
    /// What was run, in short.
    log: Vec<String>,
}

#[derive(Debug)]
struct Played(Mutex<Disk>);

const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
"#;

fn good(out: &str) -> Answer {
    Answer { code: 0, out: out.into(), err: String::new() }
}

fn bad(code: i32, out: &str, err: &str) -> Answer {
    Answer { code, out: out.into(), err: err.into() }
}

fn yes(yes: bool) -> &'static str {
    if yes { "<true/>" } else { "<false/>" }
}

impl Disk {
    fn has(&self, trouble: Trouble) -> bool {
        self.trouble.contains(&trouble)
    }

    fn mount(&mut self, name: &str) {
        let from = self.at.clone().unwrap_or(self.home.join("off"));
        let to = self.home.join(name);
        std::fs::rename(from, &to).unwrap();
        self.at = Some(to);
    }

    fn unmount(&mut self) {
        if let Some(at) = self.at.take() {
            std::fs::rename(at, self.home.join("off")).unwrap();
        }
    }

    fn come_back(&mut self) {
        self.mount(if self.has(Trouble::Elsewhere) { "MY STICK 1" } else { "MY STICK" });
        if self.has(Trouble::Swapped) {
            self.volume = "0E239BC6-0000-3107-89CF-1C97F78BB46B";
        }
        self.writable &= !self.has(Trouble::ReadOnlyLater);
    }

    /// What the repair program says.
    fn repair(&mut self) -> Result<(), Trouble> {
        assert!(self.at.is_none(), "a mounted stick was repaired");
        if self.has(Trouble::NoRight) {
            return Err(Trouble::NoRight);
        }
        if self.has(Trouble::MountedOnce) || self.has(Trouble::MountedAlways) {
            self.trouble.retain(|trouble| *trouble != Trouble::MountedOnce);
            self.mount("MY STICK");
        }
        if self.has(Trouble::Broken) { Err(Trouble::Broken) } else { Ok(()) }
    }

    fn info(&self) -> String {
        let at = self.at.as_ref().map_or(String::new(), |at| at.display().to_string());
        format!(
            "{PLIST}<dict>
	<key>BusProtocol</key><string>{}</string>
	<key>Content</key><string>Windows_FAT_32</string>
	<key>DeviceBlockSize</key><integer>512</integer>
	<key>DeviceIdentifier</key><string>disk4s1</string>
	<key>DeviceNode</key><string>/dev/disk4s1</string>
	<key>Ejectable</key><true/>
	<key>FilesystemName</key><string>{}</string>
	<key>FilesystemType</key><string>{}</string>
	<key>FilesystemUserVisibleName</key><string>{}</string>
	<key>FreeSpace</key><integer>29052506112</integer>
	<key>IORegistryEntryName</key><string>Untitled 1</string>
	<key>Internal</key>{}
	<key>MediaName</key><string></string>
	<key>MountPoint</key><string>{at}</string>
	<key>ParentWholeDisk</key><string>disk4</string>
	<key>RemovableMedia</key>{}
	<key>RemovableMediaOrExternalDevice</key><true/>
	<key>Size</key><integer>29118954496</integer>
	<key>TotalSize</key><integer>{}</integer>
	<key>VolumeName</key><string>MY STICK</string>
	<key>VolumeUUID</key><string>{}</string>
	<key>WholeDisk</key><false/>
	<key>WritableMedia</key>{}
	<key>WritableVolume</key>{}
</dict>
</plist>",
            self.bus,
            self.kind_name,
            self.kind,
            self.kind_name.replace("MS-DOS FAT32", "MS-DOS (FAT32)"),
            yes(self.internal),
            yes(self.removable),
            self.size,
            self.volume,
            yes(self.media_writable),
            yes(self.writable && self.at.is_some()),
        )
    }

    fn mac(&mut self, program: &str, words: &[&str]) -> Answer {
        let not_found = |what: &str| {
            let text = format!(
                "{PLIST}<dict><key>Error</key><true/><key>ErrorMessage</key><string>Could not find disk: {what}</string>\
                 <key>ExitCode</key><integer>1</integer></dict></plist>"
            );
            bad(1, &text, "")
        };
        let at = self.at.clone().unwrap_or_default();
        match (program, words) {
            ("/usr/sbin/diskutil", ["info", "-plist", "/"]) => good(&format!(
                "{PLIST}<dict><key>APFSPhysicalStores</key><array><dict><key>APFSPhysicalStore</key>\
                 <string>disk0s2</string></dict></array><key>BusProtocol</key><string>Apple Fabric</string>\
                 <key>DeviceIdentifier</key><string>disk3s1s1</string><key>FilesystemType</key><string>apfs</string>\
                 <key>Internal</key><true/><key>MountPoint</key><string>/</string>\
                 <key>ParentWholeDisk</key><string>disk3</string><key>RemovableMedia</key><false/>\
                 <key>VolumeName</key><string>Macintosh HD</string></dict></plist>"
            )),
            ("/usr/sbin/diskutil", ["info", "-plist", which]) => {
                if *which == "/dev/disk4s1" || (self.at.is_some() && Path::new(which) == at) {
                    good(&self.info())
                } else {
                    not_found(which)
                }
            }
            ("/usr/sbin/diskutil", ["list", "-plist"]) => good(&format!(
                "{PLIST}<dict><key>AllDisks</key><array><string>disk0</string><string>disk4</string></array>
<key>AllDisksAndPartitions</key><array>
<dict><key>Content</key><string>GUID_partition_scheme</string><key>DeviceIdentifier</key><string>disk0</string>
 <key>Partitions</key><array><dict><key>DeviceIdentifier</key><string>disk0s2</string></dict></array></dict>
<dict><key>APFSVolumes</key><array>
 <dict><key>DeviceIdentifier</key><string>disk3s1</string><key>MountedSnapshots</key><array/>
  <key>MountPoint</key><string>/</string></dict>
 <dict><key>DeviceIdentifier</key><string>disk3s5</string><key>MountPoint</key><string>/System/Volumes/Data</string></dict>
 </array><key>DeviceIdentifier</key><string>disk3</string></dict>
<dict><key>Content</key><string>FDisk_partition_scheme</string><key>DeviceIdentifier</key><string>disk4</string>
 <key>Partitions</key><array><dict><key>Content</key><string>Windows_FAT_32</string>
  <key>DeviceIdentifier</key><string>disk4s1</string>{}<key>VolumeName</key><string>MY STICK</string></dict></array></dict>
</array></dict></plist>",
                if at == Path::new("") {
                    String::new()
                } else {
                    format!("<key>MountPoint</key><string>{}</string>", at.display())
                }
            )),
            ("/usr/sbin/diskutil", ["unmount", "/dev/disk4s1"]) => {
                if self.has(Trouble::Busy) {
                    let finder = "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder";
                    let text = format!(
                        "Volume MY STICK on disk4s1 failed to unmount: dissented by PID 412 ({finder})\nDissenter parent \
                         PPID 1 (/sbin/launchd)"
                    );
                    return bad(1, &text, "");
                }
                self.unmount();
                good("Volume MY STICK on disk4s1 unmounted\n")
            }
            ("/sbin/fsck_msdos" | "/sbin/fsck_exfat", ["-y", "/dev/rdisk4s1"]) => match self.repair() {
                Ok(()) => good("** /dev/rdisk4s1\n** Phase 1 - Preparing FAT\n12 files, 28 MiB free\n"),
                Err(Trouble::NoRight) => good("** /dev/rdisk4s1 (NO WRITE)\n** Phase 1 - Preparing FAT\n"),
                Err(_) => bad(8, "** /dev/rdisk4s1\nFILE SYSTEM IS NOT REPAIRED\n", ""),
            },
            ("/usr/sbin/diskutil", ["repairVolume", "/dev/disk4s1"]) => {
                assert!(self.at.is_none(), "a mounted stick was repaired");
                if self.has(Trouble::NoService) || self.has(Trouble::Broken) {
                    let text = "File system check exit code is 8\nRestoring the original state found as unmounted";
                    return bad(1, text, "Error: -69845: File system verify or repair failed");
                }
                good("Started file system repair on disk4s1 (MY STICK)\nFinished file system repair on disk4s1\n")
            }
            ("/usr/sbin/diskutil", ["mount", "/dev/disk4s1"]) => {
                if self.has(Trouble::NoMount) {
                    return bad(1, "Volume on disk4s1 failed to mount\n", "");
                }
                self.come_back();
                good("Volume MY STICK on /dev/disk4s1 mounted\n")
            }
            ("/usr/sbin/diskutil", ["eject", "/dev/disk4"]) => {
                self.unmount();
                good("Disk /dev/disk4 ejected\n")
            }
            ("/sbin/mount", []) => good(&format!(
                "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n//me@server/music on {}/share (smbfs, \
                 nodev, nosuid, mounted by me)\n",
                self.home.display()
            )),
            other => panic!("A Mac wasn't expected to run {other:?}"),
        }
    }

    fn linux(&mut self, program: &str, words: &[&str]) -> Answer {
        match (program, words) {
            ("id", ["-u"]) => good(if self.root { "0\n" } else { "1000\n" }),
            ("blkid", ["-p", "-o", "export", "/dev/sda1"]) if self.root => good(&format!(
                "DEVNAME=/dev/sda1\nLABEL=MY\\ STICK\nUUID={}\nVERSION={}\nTYPE={}\nUSAGE=filesystem\n",
                self.volume, self.kind_name, self.kind
            )),
            ("blkid", _) => bad(2, "", ""),
            ("umount", [_]) | ("udisksctl", ["unmount", "--no-user-interaction", "-b", "/dev/sda1"]) => {
                assert_eq!(program == "umount", self.root);
                if self.has(Trouble::Busy) {
                    return bad(32, "", "umount: /media/me/MY STICK: target is busy.\n");
                }
                self.unmount();
                good("")
            }
            ("fsck.fat" | "fsck.exfat", ["-a" | "-y", "/dev/sda1"]) => match self.repair() {
                Ok(()) if self.clean => good("/dev/sda1: 3 files\n"),
                Ok(()) => {
                    self.clean = !self.has(Trouble::TwoPasses);
                    self.trouble.retain(|trouble| *trouble != Trouble::TwoPasses);
                    bad(1, "Dirty bit is set.\n*** Filesystem was changed ***\n", "")
                }
                // Yes, it gives a 1 here too.
                Err(Trouble::NoRight) => bad(1, "", "open: Permission denied\n"),
                Err(_) => bad(1, "/dev/sda1: 3 files\n", ""),
            },
            ("busctl", [.., "Repair" | "Check", "a{sv}", "0"]) => {
                if self.has(Trouble::NoService) {
                    bad(1, "", "Not authorized")
                } else {
                    good("b true\n")
                }
            }
            ("mkdir", ["-p", _]) => good(""),
            ("mount", ["-t", "vfat" | "exfat", "-o", options, "/dev/sda1", _]) => {
                assert!(self.root && options.contains("uid=1000"), "{options}");
                assert!(self.kind != "vfat" || options.contains("utf8=1"), "accents would be spoiled: {options}");
                if self.has(Trouble::NoMount) {
                    return bad(32, "", "mount: can't read superblock on /dev/sda1.\n");
                }
                self.come_back();
                good("")
            }
            ("udisksctl", ["mount", "--no-user-interaction", "-b", "/dev/sda1"]) => {
                self.come_back();
                good("Mounted /dev/sda1 at /media/me/MY STICK\n")
            }
            other => panic!("Linux wasn't expected to run {other:?}"),
        }
    }
}

const USB: &str = "/sys/devices/pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host4/target4:0:0/4:0:0:0/block/sda";
const NVME: &str = "/sys/devices/pci0000:00/0000:01:00.0/nvme/nvme0/nvme0n1";

impl Run for Played {
    fn run(&self, program: &str, words: &[&str]) -> io::Result<Answer> {
        let mut disk = self.0.lock().unwrap();
        let short = Path::new(program).file_name().unwrap().to_string_lossy().into_owned();
        let what = words.first().filter(|_| short == "diskutil" || short == "udisksctl");
        if !matches!(short.as_str(), "id" | "blkid" | "mkdir") && !what.is_some_and(|w| ["info", "list"].contains(w)) {
            disk.log.push(what.map_or(short.clone(), |what| format!("{short} {what}")));
        }
        Ok(if disk.linux { disk.linux(program, words) } else { disk.mac(program, words) })
    }

    fn text(&self, path: &Path) -> io::Result<String> {
        let disk = self.0.lock().unwrap();
        assert!(disk.linux, "a Mac has no {path:?}");
        let text = match path.to_str().unwrap() {
            "/proc/self/mountinfo" => {
                let mut all = "28 1 254:1 / / rw,relatime shared:1 - ext4 /dev/mapper/root rw\n\
                    29 28 0:41 / /mnt/nas rw - nfs4 server:/music rw\n"
                    .to_owned();
                if let Some(at) = &disk.at {
                    all += &format!(
                        "90 28 8:1 / {} rw,nosuid shared:9 - {} /dev/sda1 {},uid=1000,gid=1000,codepage=437\n",
                        at.display().to_string().replace(' ', "\\040"),
                        disk.kind,
                        if disk.writable { "rw" } else { "ro" }
                    );
                }
                all
            }
            "/run/udev/data/b8:1" => format!(
                "S:disk/by-uuid/x\nE:ID_FS_LABEL=MY_STICK\nE:ID_FS_UUID={}\nE:ID_FS_VERSION={}\nE:ID_FS_TYPE={}\n",
                disk.volume, disk.kind_name, disk.kind
            ),
            path => {
                let sda = path.strip_prefix(USB).or(path.strip_prefix("/sys/devices/pci0000:00/ata1/block/sda"));
                match sda {
                    Some("/sda1/partition") => "1\n".into(),
                    Some("/sda1/dev") => "8:1\n".into(),
                    Some("/sda1/size") => format!("{}\n", disk.size / 512),
                    Some("/removable") => format!("{}\n", u8::from(disk.removable)),
                    Some("/diskseq") => "17\n".into(),
                    Some("/ro") => format!("{}\n", u8::from(!disk.media_writable)),
                    _ => return Err(io::ErrorKind::NotFound.into()),
                }
            }
        };
        Ok(text)
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        let usb = self.0.lock().unwrap().bus == "USB";
        let sda = if usb { USB } else { "/sys/devices/pci0000:00/ata1/block/sda" };
        Ok(match path.to_str().unwrap() {
            "/sys/dev/block/254:1" => "/sys/devices/virtual/block/dm-0".into(),
            "/sys/class/block/nvme0n1p2" => format!("{NVME}/nvme0n1p2").into(),
            "/sys/dev/block/8:1" => format!("{sda}/sda1").into(),
            _ => return Err(io::ErrorKind::NotFound.into()),
        })
    }

    fn names(&self, folder: &Path) -> io::Result<Vec<String>> {
        match folder.to_str().unwrap() {
            "/sys/devices/virtual/block/dm-0/slaves" => Ok(vec!["nvme0n1p2".into()]),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

/// A computer with a good FAT32 stick in it.
fn computer(name: &str, linux: bool, change: impl FnOnce(&mut Disk)) -> (Arc<Played>, Arc<dyn System>) {
    let home = std::env::temp_dir().join(format!("decks-played-{}-{name}-{linux}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("MY STICK/Holiday")).unwrap();
    let home = home.canonicalize().unwrap();
    let mut disk = Disk {
        linux,
        root: true,
        at: Some(home.join("MY STICK")),
        home,
        bus: "USB",
        internal: false,
        removable: true,
        kind: if linux { "vfat" } else { "msdos" },
        kind_name: if linux { "FAT32" } else { "MS-DOS FAT32" },
        size: 29_061_902_336,
        volume: "83FFC12E-67E1-307F-91AD-E584C2E01E87",
        media_writable: true,
        writable: true,
        clean: false,
        trouble: Vec::new(),
        log: Vec::new(),
    };
    change(&mut disk);
    let played = Arc::new(Played(Mutex::new(disk)));
    let system: Arc<dyn System> = if linux { Arc::new(Linux(played.clone())) } else { Arc::new(Mac(played.clone())) };
    (played, system)
}

impl Played {
    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().log)
    }

    fn top(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().at.clone()
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0.lock().unwrap().home);
    }
}

fn at(played: &Played, system: &Arc<dyn System>) -> Result<Stick, Problem> {
    Stick::at_of(system.clone(), &played.top().unwrap(), false)
}

/// S4 and S7: off, repair, on, and later off and on without a repair.
#[test]
fn a_good_stick_is_repaired_and_mounted_again() {
    for linux in [false, true] {
        let (played, system) = computer("good", linux, |_| {});
        let all = Stick::all_of(system.clone()).unwrap();
        assert_eq!(all.len(), 1);
        let about = all[0].about();
        assert_eq!((about.name.as_str(), &about.format, about.size), ("MY STICK", &Format::Fat32, 29_061_902_336));
        assert_eq!(about.device, if linux { "/dev/sda1" } else { "/dev/disk4s1" });
        assert!(!about.read_only && about.free > 0 && all[0].why_not().is_none());
        assert_eq!(played.log(), [""; 0], "looking changed something");

        let ready = at(&played, &system).unwrap().make_ready().unwrap();
        let wanted: &[&str] = if linux {
            &["umount", "fsck.fat", "fsck.fat", "mount"]
        } else {
            &["diskutil unmount", "fsck_msdos", "diskutil mount"]
        };
        assert_eq!(played.log(), wanted);
        assert!(!ready.is_test() && ready.about().is_some() && ready.free().unwrap() > 0);
        ready.make_folder("MUSIC/A").unwrap();
        ready.write_over("LIBRARY.1", &[b"one ", b"library"]).unwrap();

        let ready = ready.again().unwrap();
        let wanted: &[&str] = if linux { &["umount", "mount"] } else { &["diskutil unmount", "diskutil mount"] };
        assert_eq!(played.log(), wanted);
        assert_eq!(std::fs::read(ready.top().join("DECKS/LIBRARY.1")).unwrap(), b"one library");
        ready.eject().unwrap();
        assert_eq!(played.log(), [if linux { "umount" } else { "diskutil eject" }]);
        assert_eq!(played.top(), None);
    }
}

/// S4: an exFAT stick has its own repair program, and it can come back at another folder.
#[test]
fn it_can_come_back_at_another_folder() {
    for linux in [false, true] {
        let (played, system) = computer("elsewhere", linux, |disk| {
            (disk.kind, disk.kind_name) = ("exfat", if linux { "1.0" } else { "ExFAT" });
            disk.trouble = vec![Trouble::Elsewhere];
        });
        let ready = at(&played, &system).unwrap().make_ready().unwrap();
        assert!(ready.top().ends_with("MY STICK 1"));
        assert_eq!(ready.about().unwrap().format, Format::Exfat);
        assert!(played.log().contains(&if linux { "fsck.exfat" } else { "fsck_exfat" }.to_owned()));
        ready.make_folder("").unwrap();
        assert!(played.top().unwrap().join("DECKS").is_dir());
    }
}

/// S4 and S5: after an error while writing, only a repair makes the stick usable again.
#[test]
fn after_an_error_the_stick_is_repaired() {
    for linux in [false, true] {
        let (played, system) = computer("error", linux, |_| {});
        let ready = at(&played, &system).unwrap().make_ready().unwrap();
        played.log();
        // There is no folder DECKS yet.
        assert!(ready.write_over("LIBRARY.1", &[b"x"]).is_err() && ready.has_failed());
        let problem = ready.make_folder("").unwrap_err();
        assert!(problem.0.contains("Nothing more is written after an error"), "{problem}");
        let ready = ready.again().unwrap();
        assert!(played.log().iter().any(|program| program.starts_with("fsck")), "not repaired");
        assert!(!ready.has_failed());
        ready.make_folder("").unwrap();
    }
}

/// S4: when anything fails there is no [`Ready`], a clear text, and the owner still sees his stick if that is possible.
#[test]
fn each_failure_gives_a_clear_text_and_no_ready() {
    let cases = [
        (vec![Trouble::Busy], "still uses \"MY STICK\"", true),
        (vec![Trouble::Broken], "errors that couldn't all be repaired", true),
        (vec![Trouble::NoRight, Trouble::NoService], "sudo chown \"$(id -un)\" /dev/", true),
        (vec![Trouble::NoMount], "couldn't be opened again", false),
        (vec![Trouble::Broken, Trouble::NoMount], "Take it out and put it in again", false),
        (vec![Trouble::Swapped], "There is another stick now", true),
        (vec![Trouble::ReadOnlyLater], "can only be read after the repair", true),
        (vec![Trouble::MountedAlways], "again and again", true),
    ];
    for linux in [false, true] {
        for (at_, (trouble, text, visible)) in cases.iter().enumerate() {
            let (played, system) = computer(&format!("fails-{at_}"), linux, |disk| disk.trouble = trouble.clone());
            let problem = at(&played, &system).unwrap().make_ready().unwrap_err();
            assert!(problem.0.contains(text), "{linux} {trouble:?}: {problem}");
            assert_eq!(played.top().is_some(), *visible, "{linux} {trouble:?}");
            let top = played.top().unwrap_or(played.0.lock().unwrap().home.join("off"));
            assert_eq!(std::fs::read_dir(top).unwrap().count(), 1, "something was written");
        }
    }
    // The Mac says who uses it.
    let (played, system) = computer("finder", false, |disk| disk.trouble = vec![Trouble::Busy]);
    let problem = at(&played, &system).unwrap().make_ready().unwrap_err();
    assert!(problem.0.starts_with("The program Finder still uses \"MY STICK\""), "{problem}");
}

/// S4: without the right to repair it, the service of the system does it. And a repair counts only when nobody had the
/// stick open at its end.
#[test]
fn it_is_repaired_in_another_way() {
    for linux in [false, true] {
        let (played, system) = computer("service", linux, |disk| {
            disk.trouble = vec![Trouble::NoRight];
            disk.root = false;
        });
        at(&played, &system).unwrap().make_ready().unwrap();
        let log = played.log();
        let wanted: &[&str] = if linux {
            &["udisksctl unmount", "fsck.fat", "busctl", "busctl", "udisksctl mount"]
        } else {
            &["diskutil unmount", "fsck_msdos", "diskutil repairVolume", "diskutil mount"]
        };
        assert_eq!(log, wanted);

        if linux {
            let (played, system) = computer("passes", linux, |disk| disk.trouble = vec![Trouble::TwoPasses]);
            at(&played, &system).unwrap().make_ready().unwrap();
            assert_eq!(played.log(), ["umount", "fsck.fat", "fsck.fat", "fsck.fat", "mount"]);
        }

        let (played, system) = computer("twice", linux, |disk| disk.trouble = vec![Trouble::MountedOnce]);
        at(&played, &system).unwrap().make_ready().unwrap();
        let off = if linux { "umount" } else { "diskutil unmount" };
        assert_eq!(played.log().iter().filter(|program| *program == off).count(), 2);
    }
}

/// S2: only sticks, cards and outside disks, only with FAT32 or exFAT, and never without a reason that the owner
/// understands. Nothing is ever changed on the others, and nobody offers to format.
#[test]
fn other_disks_are_refused_with_a_reason() {
    type Change = fn(&mut Disk);
    let cases: [(&str, bool, Change, &str, bool); 13] = [
        ("inside", false, |d| (d.internal, d.removable) = (true, false), "a disk of this computer itself", false),
        ("image", false, |d| d.bus = "Disk Image", "is a disk image", false),
        ("hfs", false, |d| (d.kind, d.kind_name) = ("hfs", "Mac OS Extended"), "uses Mac OS Extended", true),
        ("apfs", false, |d| (d.kind, d.kind_name) = ("apfs", "APFS"), "uses APFS", true),
        ("ntfs", false, |d| (d.kind, d.kind_name) = ("ntfs", "NTFS"), "uses NTFS", true),
        ("fat16", false, |d| d.kind_name = "MS-DOS FAT16", "uses MS-DOS FAT16", true),
        ("lock", false, |d| (d.media_writable, d.writable) = (false, false), "move the switch away from LOCK", true),
        ("inside", true, |d| (d.bus, d.removable) = ("SATA", false), "a disk of this computer itself", false),
        ("ext4", true, |d| (d.kind, d.kind_name) = ("ext4", "1.0"), "uses ext4", true),
        ("ntfs", true, |d| (d.kind, d.kind_name) = ("ntfs3", ""), "uses NTFS", true),
        ("fat16", true, |d| d.kind_name = "FAT16", "uses FAT16", true),
        ("fat?", true, |d| d.kind_name = "", "an old kind of FAT", true),
        ("lock", true, |d| (d.media_writable, d.writable) = (false, false), "move the switch away from LOCK", true),
    ];
    for (name, linux, change, text, shown) in cases {
        let (played, system) = computer(name, linux, change);
        let problem = at(&played, &system).unwrap_err();
        assert!(problem.0.contains(text), "{name}: {problem}");
        assert!(!problem.0.to_lowercase().contains("format"), "{name}: {problem}");
        let all = Stick::all_of(system.clone()).unwrap();
        assert_eq!(all.len(), usize::from(shown), "{name}");
        // Not even when it was found in the list.
        for stick in all {
            assert_eq!(stick.why_not().as_ref(), Some(&problem));
            assert_eq!(stick.make_ready().unwrap_err(), problem);
        }
        assert_eq!(played.log(), [""; 0], "{name}: something was changed");
    }
}

/// S2: cards in a reader of the computer count, a test may use an image, and a folder must be the top folder.
#[test]
fn cards_images_and_other_folders() {
    // The card reader inside a MacBook calls itself internal.
    let (played, system) = computer("card", false, |d| (d.bus, d.internal) = ("Secure Digital", true));
    at(&played, &system).unwrap().make_ready().unwrap();

    let (played, system) = computer("test-image", false, |d| d.bus = "Disk Image");
    let top = played.top().unwrap();
    Stick::at_of(system, &top, true).unwrap().make_ready().unwrap();
    let (played, system) = computer("test-inside", false, |d| (d.internal, d.removable) = (true, false));
    assert!(Stick::at_of(system, &played.top().unwrap(), true).is_err(), "a test may never use a disk inside");

    for linux in [false, true] {
        let (played, system) = computer("folders", linux, |_| {});
        let top = played.top().unwrap();
        let problem = Stick::at_of(system.clone(), &top.join("Holiday"), false).unwrap_err();
        assert!(problem.0.ends_with(&format!("Give the top folder of the stick: {}", top.display())), "{problem}");
        let home = top.parent().unwrap();
        let problem = Stick::at_of(system.clone(), home, false).unwrap_err();
        assert!(problem.0.contains("isn't the top folder of a stick"), "{problem}");
        let problem = Stick::at_of(system.clone(), &home.join("nothing"), false).unwrap_err();
        assert!(problem.0.contains("Is the stick in"), "{problem}");
        if !linux {
            std::fs::create_dir(home.join("share")).unwrap();
            let problem = Stick::at_of(system.clone(), &home.join("share"), false).unwrap_err();
            assert!(problem.0.contains("on a disk of the network"), "{problem}");
        } else {
            assert!(system.network(Path::new("/mnt/nas/Music")) && !system.network(home));
        }
        assert_eq!(played.log().iter().filter(|program| *program != "mount").count(), 0);
    }
}

/// The stick was pulled out, or another one was put in, between the look and the repair.
#[test]
fn a_stick_that_left_is_not_repaired() {
    for linux in [false, true] {
        let (played, system) = computer("left", linux, |_| {});
        let stick = at(&played, &system).unwrap();
        played.0.lock().unwrap().unmount();
        assert!(stick.clone().make_ready().unwrap_err().0.contains("isn't there any more"));
        played.0.lock().unwrap().mount("MY STICK");
        played.0.lock().unwrap().volume = "0E239BC6-0000-3107-89CF-1C97F78BB46B";
        assert!(stick.make_ready().unwrap_err().0.contains("There is another stick now"));
        assert_eq!(played.log(), [""; 0]);
    }
}

/// S3: when the folder of the stick is another one now, nothing is written there.
#[test]
fn nothing_is_written_when_the_folder_is_gone() {
    let (played, system) = computer("gone", false, |_| {});
    let ready: Ready = at(&played, &system).unwrap().make_ready().unwrap();
    ready.make_folder("").unwrap();
    let top = played.top().unwrap();
    played.0.lock().unwrap().unmount();
    let problem = ready.write_over("LIBRARY.1", &[b"x"]).unwrap_err();
    assert!(problem.0.contains("can't be written"), "{problem}");
    assert!(ready.has_failed() && !top.exists());
    assert!(ready.free().is_err());
}
