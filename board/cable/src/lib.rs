//! The cable, on Linux: finds one of our boards by its number, reads its messages and writes its lights, through `hidraw`.
//! What the bytes mean is the job of `board-message`.
//!
//! Reading never waits for writing. A write waits in the kernel until the board has taken it, for up to 5 seconds when the
//! board hangs. So [`Lights`] belongs on a thread of its own, or a hand on a knob would wait for as long.
#![cfg(target_os = "linux")]

use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

/// The boards of this project. Each number is one of those for tests at home: see "Open" in `../../SPEC.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Kind {
    /// `1209:0001`, behind the buttons of a player.
    Buttons = 1,
    /// `1209:0002`, behind the knobs of the mixer.
    Knobs = 2,
}

impl Kind {
    /// As Linux writes it in `uevent`: the bus, the maker and the product.
    fn hid_id(self) -> String {
        format!("HID_ID=0003:00001209:{:08X}", self as u16)
    }
}

/// A board that is there and open.
#[derive(Debug)]
pub struct Port {
    file: File,
    /// Where the lights go when that isn't the same file: only in a test.
    back: Option<File>,
    path: PathBuf,
}

/// What a read gave.
#[derive(Debug)]
pub enum Got {
    /// This many bytes of one message.
    Message(usize),
    /// Nothing is waiting.
    Nothing,
    /// The cable is out, or reading failed.
    Gone(io::Error),
}

/// A board that is there, and can't be opened.
#[derive(Debug)]
pub struct Closed {
    pub path: PathBuf,
    pub why: io::Error,
}

impl Port {
    /// The first board of this kind on this computer that opens. `Ok(None)`: there is none.
    pub fn find(kind: Kind) -> Result<Option<Port>, Closed> {
        Port::find_in(kind, Path::new("/sys/class/hidraw"), Path::new("/dev"))
    }

    /// The same in other folders, for a test.
    pub fn find_in(kind: Kind, class: &Path, dev: &Path) -> Result<Option<Port>, Closed> {
        let mut closed = None;
        for name in boards(kind, class) {
            let path = dev.join(name);
            // The kernel gives a file that is opened like this back at once when nothing is waiting.
            match OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(&path) {
                Ok(file) => return Ok(Some(Port { file, back: None, path })),
                // It was pulled out just now.
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(why) => closed = closed.or(Some(Closed { path, why })),
            }
        }
        closed.map_or(Ok(None), Err)
    }

    /// Something else, for a test: `file` gives one message for each read and never waits, and `back` takes the lights.
    pub fn of(file: File, back: File) -> Port {
        Port { file, back: Some(back), path: PathBuf::from("a test") }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Waits until something is there to read, or the cable is out, but at most this long.
    pub fn wait(&self, ms: u16) {
        let mut poll = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: `poll` is one place, as the call hears, and lives as long as it. A signal only ends the wait early.
        unsafe { libc::poll(&mut poll, 1, i32::from(ms)) };
    }

    /// Takes the oldest message that waits. `bytes` should have room for one byte more than a message, so that a longer one is
    /// noticed.
    pub fn read(&mut self, bytes: &mut [u8]) -> Got {
        loop {
            return match self.file.read(bytes) {
                Ok(0) => Got::Gone(ErrorKind::UnexpectedEof.into()),
                Ok(many) => Got::Message(many),
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == ErrorKind::WouldBlock => Got::Nothing,
                Err(err) => Got::Gone(err),
            };
        }
    }

    /// The way back to the board.
    pub fn lights(&self) -> io::Result<Lights> {
        self.back.as_ref().unwrap_or(&self.file).try_clone().map(Lights)
    }
}

/// Writes to the board. It can wait for a long time, see above.
#[derive(Debug)]
pub struct Lights(File);

impl Lights {
    pub fn write(&mut self, orders: &[u8]) -> io::Result<()> {
        // Linux wants the number of the report first, and ours has none. Both have to go in one write.
        let mut bytes = Vec::with_capacity(orders.len() + 1);
        bytes.push(0);
        bytes.extend_from_slice(orders);
        self.0.write_all(&bytes)
    }
}

/// The names of all boards of this kind, such as `hidraw3`, in the order of their numbers.
fn boards(kind: Kind, class: &Path) -> Vec<String> {
    let hid_id = kind.hid_id();
    let mut found: Vec<(u32, String)> = fs::read_dir(class)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("hidraw")?.parse().ok()?;
            let says = fs::read_to_string(entry.path().join("device/uevent")).ok()?;
            says.lines().any(|line| line.trim() == hid_id).then_some((number, name))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own under `target/`, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/tmp").join(format!("port-{name}"));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("dev")).expect("a folder");
            Folder(path)
        }

        fn device(&self, name: &str, uevent: &str) {
            let at = self.0.join("class").join(name).join("device");
            fs::create_dir_all(&at).expect("a folder");
            fs::write(at.join("uevent"), uevent).expect("a file");
        }

        fn find(&self) -> Result<Option<Port>, Closed> {
            Port::find_in(Kind::Knobs, &self.0.join("class"), &self.0.join("dev"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_finds_the_board_among_other_devices() {
        let folder = Folder::new("finds");
        assert!(matches!(folder.find(), Ok(None)), "no folder at all");
        folder.device("hidraw0", "DRIVER=hid-generic\nHID_ID=0003:0000046D:0000C52B\nHID_NAME=A mouse\n");
        assert!(matches!(folder.find(), Ok(None)));
        folder.device("hidraw1", "DRIVER=hid-generic\nHID_ID=0003:00001209:00000001\nHID_NAME=Button board\n");
        fs::write(folder.0.join("dev/hidraw1"), "").expect("a file");
        assert!(matches!(folder.find(), Ok(None)), "the board of a player is another one");
        for name in ["hidraw10", "hidraw9"] {
            folder.device(name, "DRIVER=hid-generic\nHID_ID=0003:00001209:00000002\nHID_NAME=Knob board\n");
        }
        assert!(matches!(folder.find(), Ok(None)), "it was pulled out before we opened it");
        fs::write(folder.0.join("dev/hidraw9"), "").expect("a file");
        fs::write(folder.0.join("dev/hidraw10"), "").expect("a file");
        let port = folder.find().expect("opens").expect("is there");
        assert!(port.path().ends_with("hidraw9"));
    }

    #[test]
    fn one_that_nobody_may_open_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("closed");
        folder.device("hidraw0", "HID_ID=0003:00001209:00000002\n");
        let path = folder.0.join("dev/hidraw0");
        fs::write(&path, "").expect("a file");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("closes it");
        // Whoever is root may open everything.
        if File::open(&path).is_err() {
            let closed = folder.find().expect_err("closed");
            assert_eq!((closed.why.kind(), &closed.path), (ErrorKind::PermissionDenied, &path));
            // Another one that opens is better.
            folder.device("hidraw1", "HID_ID=0003:00001209:00000002\n");
            fs::write(folder.0.join("dev/hidraw1"), "").expect("a file");
            assert!(folder.find().expect("opens").expect("is there").path().ends_with("hidraw1"));
        }
    }
}
