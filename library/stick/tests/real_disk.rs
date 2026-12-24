//! S2 to S7 with a real file system and the real programs of Linux: a pretend USB stick of the kernel (`scsi_debug`),
//! with FAT32 and exFAT. It makes and mounts disks, so it only runs as root on GitHub's own machines:
//!
//! ```sh
//! sudo -E cargo test -p decks-stick --test real_disk -- --ignored
//! ```

use decks_stick::{Format, Ready, Stick};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn try_run(program: &str, words: &[&str]) -> (bool, String) {
    let out = Command::new(program).args(words).output().unwrap();
    let text = [out.stdout, out.stderr].map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned());
    (out.status.success(), text.join(" ").trim().to_owned())
}

fn run(program: &str, words: &[&str]) -> String {
    let (good, text) = try_run(program, words);
    assert!(good, "{program} {words:?}: {text}");
    text
}

/// Waits for the first disk of `scsi_debug`. The model is always the same, so it can't be a real disk.
fn pretend_stick() -> String {
    for _ in 0..100 {
        let disks = fs::read_dir("/sys/block").unwrap().map(|disk| disk.unwrap().file_name().into_string().unwrap());
        let model = |disk: &String| fs::read_to_string(format!("/sys/block/{disk}/device/model")).unwrap_or_default();
        if let Some(disk) = disks.into_iter().find(|disk| model(disk).trim() == "scsi_debug")
            && Path::new(&format!("/dev/{disk}1")).exists()
        {
            return disk;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("the pretend stick doesn't come");
}

/// Makes a file system, writes on it, and leaves the disk as it is when the plug is pulled in the middle.
fn dirty(device: &str, format: &Format, place: &Path) {
    let to = place.to_str().unwrap();
    let kind = match format {
        Format::Fat32 => {
            run("mkfs.vfat", &["-F", "32", "-n", "MY STICK", device]);
            "vfat"
        }
        _ => {
            run("mkfs.exfat", &["-L", "MY STICK", device]);
            "exfat"
        }
    };
    run("udevadm", &["settle"]);
    fs::create_dir_all(place).unwrap();
    run("mount", &["-t", kind, "-o", "uid=1234", device, to]);
    fs::write(place.join("holiday.jpg"), vec![1; 300_000]).unwrap();
    run("sync", &[]);
    fs::write(place.join("half.jpg"), vec![2; 300_000]).unwrap();
    let copy = Path::new("/dev/shm/decks-real-copy");
    run("dd", &[&format!("if={device}"), &format!("of={}", copy.display()), "bs=1M"]);
    run("umount", &[to]);
    if kind == "exfat" {
        // `fsck.exfat` calls a disk clean when only the last flush is missing. So we also spoil the entry of the half
        // file, as if only one of its sectors had been written.
        let mut bytes = fs::read(copy).unwrap();
        let name: Vec<u8> = "half".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let at = bytes.windows(8).position(|some| some == name).unwrap();
        bytes[at] = b'x';
        fs::write(copy, bytes).unwrap();
    }
    run("dd", &[&format!("if={}", copy.display()), &format!("of={device}"), "bs=1M", "conv=fsync"]);
    fs::remove_file(copy).unwrap();
    run("udevadm", &["settle"]);
    let checker = if kind == "vfat" { "fsck.fat" } else { "fsck.exfat" };
    let (clean, text) = try_run(checker, &["-n", device]);
    assert!(!clean, "the stick should be dirty: {text}");
    println!("{device} before: {}", text.replace('\n', " | "));
    run("mount", &["-t", kind, "-o", "uid=1234", device, to]);
}

fn write_all(ready: &Ready) {
    ready.make_folder("MUSIC").unwrap();
    ready.write_over("LIBRARY.1", &[b"a library"]).unwrap();
    // S12: accents and large letters stay what they are.
    let copied = ready.copy_in("MUSIC/Café Ünder.mp3", &mut &vec![3; 2 << 20][..], &mut |_| true).unwrap();
    assert_eq!(copied, Some(2 << 20));
    ready.flush("MUSIC").unwrap();
}

fn all_there(top: &Path) {
    assert_eq!(fs::read(top.join("DECKS/LIBRARY.1")).unwrap(), b"a library");
    assert_eq!(fs::read(top.join("DECKS/MUSIC/Café Ünder.mp3")).unwrap(), vec![3; 2 << 20]);
    assert_eq!(fs::read(top.join("holiday.jpg")).unwrap(), vec![1; 300_000], "a file of the owner has changed");
    let names: Vec<_> = fs::read_dir(top.join("DECKS/MUSIC")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["Café Ünder.mp3"]);
}

fn mounted(device: &str) -> bool {
    fs::read_to_string("/proc/self/mountinfo").unwrap().contains(&format!(" {device} "))
}

#[test]
#[ignore = "makes disks, so it only runs on GitHub's machines"]
fn a_dirty_stick_is_repaired_written_and_pulled_out() {
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|now| now == value);
    assert!(is("GITHUB_ACTIONS", "true") && is("RUNNER_ENVIRONMENT", "github-hosted"), "only on GitHub's own machines");
    assert_eq!(run("id", &["-u"]), "0", "this needs sudo");

    // S2: the disk of the computer itself.
    assert!(Stick::at(Path::new("/")).unwrap_err().0.contains("a disk of this computer itself"));
    assert!(Stick::at(Path::new("/usr")).is_err());
    let before = Stick::all().unwrap().len();

    let loaded = try_run("modprobe", &["scsi_debug", "removable=1", "dev_size_mb=600", "num_parts=1"]);
    assert!(loaded.0, "scsi_debug isn't there: {}", loaded.1);
    let place = PathBuf::from("/run/decks real/MY STICK");
    for format in [Format::Fat32, Format::Exfat] {
        let disk = pretend_stick();
        let device = format!("/dev/{disk}1");
        dirty(&device, &format, &place);

        assert_eq!(Stick::all().unwrap().len(), before + 1);
        let stick = Stick::at(&place).unwrap();
        println!("{:?}", stick.about());
        let about = stick.about().clone();
        assert_eq!((about.format.clone(), about.name.as_str()), (format.clone(), "MY STICK"));
        assert_eq!((about.device.as_str(), about.read_only), (device.as_str(), false));
        assert!(about.size > 500 << 20 && about.free > 400 << 20 && about.free < about.size);

        // In use: a program has a file open.
        let holds = fs::File::open(place.join("holiday.jpg")).unwrap();
        let problem = stick.clone().make_ready().unwrap_err();
        assert!(problem.0.contains("still uses"), "{problem}");
        assert!(mounted(&device));
        drop(holds);

        let ready = stick.make_ready().unwrap();
        // The files still belong to the same user.
        assert_eq!(std::os::unix::fs::MetadataExt::uid(&fs::metadata(ready.top()).unwrap()), 1234);
        write_all(&ready);
        assert!(ready.free().unwrap() < about.size);
        let ready = ready.again().unwrap();
        all_there(ready.top());
        ready.eject().unwrap();
        assert!(!mounted(&device));
        let checker = if format == Format::Fat32 { "fsck.fat" } else { "fsck.exfat" };
        run(checker, &["-n", &device]);

        // Pulled out while it is written: nothing goes to the disk of the computer.
        run("mount", &[&device, place.to_str().unwrap()]);
        let ready = Stick::at(&place).unwrap().make_ready().unwrap();
        fs::write(format!("/sys/block/{disk}/device/delete"), "1").unwrap();
        let problem = ready.write_over("LIBRARY.2", &[&vec![4; 5 << 20]]).unwrap_err();
        println!("{problem}");
        assert!(ready.has_failed());
        let problem = ready.again().unwrap_err();
        println!("{problem}");
        run("umount", &["-l", place.to_str().unwrap()]);
        assert_eq!(fs::read_dir(&place).unwrap().count(), 0, "something was written on the computer");
        for host in fs::read_dir("/sys/class/scsi_host").unwrap() {
            let host = host.unwrap().path();
            if fs::read_to_string(host.join("proc_name")).unwrap().trim() == "scsi_debug" {
                fs::write(host.join("scan"), "- - -").unwrap();
            }
        }
        // It comes back, and is good after the repair.
        let device = format!("/dev/{}1", pretend_stick());
        let kind = if format == Format::Fat32 { "vfat" } else { "exfat" };
        run("mount", &["-t", kind, &device, place.to_str().unwrap()]);
        let ready = Stick::at(&place).unwrap().make_ready().unwrap();
        all_there(ready.top());
        ready.write_over("LIBRARY.2", &[&vec![4; 5 << 20]]).unwrap();
        ready.eject().unwrap();
    }

    // A disk image is refused, unless the owner says that this is a test.
    let image = "/dev/shm/decks-real-image";
    fs::File::create(image).unwrap().set_len(300 << 20).unwrap();
    let device = run("losetup", &["--find", "--show", image]);
    dirty(&device, &Format::Fat32, &place);
    assert!(Stick::at(&place).unwrap_err().0.contains("is a disk image"));
    let ready = Stick::test_image(&place).unwrap().make_ready().unwrap();
    write_all(&ready);
    let ready = ready.again().unwrap();
    all_there(ready.top());
    ready.eject().unwrap();
    run("losetup", &["-d", &device]);
}
