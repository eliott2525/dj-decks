//! The whole worksheet with a board that exists only in the kernel of Linux, and a person who answers on a keyboard. The
//! hands and the wheel are pretended. The way through `/dev/hidraw` is the real one.
#![cfg(target_os = "linux")]

use board_message::SIZE;
use board_tapes::{Line, Tape};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use wheel_check::{Check, pretend};

/// The numbers of `linux/uhid.h`.
mod uhid {
    pub const DESTROY: u32 = 1;
    pub const CREATE2: u32 = 11;
    pub const INPUT2: u32 = 12;
    /// The longest event with its kind, `uhid_create2_req`.
    pub const EVENT: usize = 4 + 128 + 64 + 64 + 2 + 2 + 4 * 4 + 4096;
}

/// `DESCRIPTOR` of `board/firmware/src/main.rs`.
const DESCRIPTOR: [u8; 27] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 64, 0x09, 0x01, 0x81,
    0x02, 0x95, 8, 0x09, 0x02, 0x91, 0x02, 0xc0,
];

/// A board on a cable. When it is dropped, the cable is out.
struct Board(File);

impl Board {
    fn plug() -> Board {
        let file = OpenOptions::new().read(true).write(true).open("/dev/uhid");
        let mut file = file.expect("this test needs root and the module uhid");
        let mut event = uhid::CREATE2.to_ne_bytes().to_vec();
        event.extend(b"Button board");
        event.resize(4 + 128 + 64 + 64, 0);
        event.extend((DESCRIPTOR.len() as u16).to_ne_bytes());
        // The bus: USB.
        event.extend(3u16.to_ne_bytes());
        // The maker, the product, the version and the country.
        for number in [0x1209u32, 0x0001, 1, 0] {
            event.extend(number.to_ne_bytes());
        }
        event.extend(DESCRIPTOR);
        event.resize(uhid::EVENT, 0);
        file.write_all(&event).expect("the kernel makes the board");
        // What the program writes to the board is taken, so that it never waits.
        let mut back = file.try_clone().unwrap();
        thread::spawn(move || while back.read(&mut [0; uhid::EVENT]).is_ok_and(|many| many > 0) {});
        Board(file)
    }

    /// Says what the tape says, at its speed, for as long as `lasts`.
    fn play(&mut self, tape: &Tape, lasts: Duration) {
        let start = Instant::now();
        for (at, line) in &tape.lines {
            let at = Duration::from_micros(*at);
            if at > lasts {
                return;
            }
            thread::sleep(at.saturating_sub(start.elapsed()));
            if let Line::Message(message) = line {
                let mut event = uhid::INPUT2.to_ne_bytes().to_vec();
                event.extend((SIZE as u16).to_ne_bytes());
                event.extend(message);
                self.0.write_all(&event).expect("the kernel takes a message");
            }
        }
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = self.0.write_all(&uhid::DESTROY.to_ne_bytes());
    }
}

/// The program, and the person in front of it.
struct Person {
    child: Child,
    keys: ChildStdin,
    text: Arc<Mutex<String>>,
    read: usize,
}

impl Person {
    fn start(words: &[&str]) -> Person {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wheel-check"));
        let mut child = command.args(words).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (keys, mut out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let text = Arc::new(Mutex::new(String::new()));
        let theirs = text.clone();
        thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(many @ 1..) = out.read(&mut bytes) {
                theirs.lock().unwrap().push_str(&String::from_utf8_lossy(&bytes[..many]));
            }
        });
        Person { child, keys, text, read: 0 }
    }

    /// Reads on until this stands there.
    fn reads(&mut self, what: &str) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let text = self.text.lock().unwrap().clone();
            if let Some(at) = text[self.read..].find(what) {
                self.read += at + what.len();
                return;
            }
            assert!(Instant::now() < end, "'{what}' never came after\n{}", &text[self.read..]);
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn writes(&mut self, what: &str) {
        // The program asks first, and then it listens.
        thread::sleep(Duration::from_millis(50));
        writeln!(self.keys, "{what}").unwrap();
    }
}

#[test]
#[ignore = "needs root and uhid"]
fn the_whole_worksheet_with_a_cable_that_comes_out() {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kernel");
    let _ = fs::remove_dir_all(&to);
    let whole = Duration::MAX;
    let tapes = Check::ALL.map(|check| (check, pretend::tape(check)));

    let mut person = Person::start(&["all", "--to", to.to_str().unwrap()]);
    person.reads("Plug in the button board.");
    let mut board = Board::plug();
    for (check, tape) in &tapes {
        person.reads("Hands off the wheel, and press Enter.");
        person.writes("");
        person.reads("Hands off, wait");
        match check {
            // Nobody waits a minute here.
            Check::Rest => board.play(tape, Duration::from_secs(3)),
            // The first try is no good: the hand stops before the turn is whole.
            Check::Turns(_) => {
                board.play(tape, Duration::from_millis(500));
                person.writes("");
                person.reads("WRONG");
                person.reads("write `again`");
                person.writes("again");
                person.reads("Hands off the wheel, and press Enter.");
                person.writes("");
                person.reads("Hands off, wait");
                board.play(tape, whole);
            }
            // The cable comes out in the third throw, and somebody plugs it in again.
            Check::Throw(_) => {
                board.play(tape, Duration::from_millis(2500));
                drop(board);
                person.reads("was away 1 time");
                person.reads("write `again`");
                person.writes("again");
                person.reads("Hands off the wheel, and press Enter.");
                person.writes("");
                person.reads("Plug in the button board.");
                board = Board::plug();
                person.reads("Hands off, wait");
                board.play(tape, whole);
            }
            _ => board.play(tape, whole),
        }
        person.writes("");
        person.reads(check.title());
        person.reads("write `again`");
        person.writes("");
    }
    person.reads("worksheet.md");
    let ended = person.child.wait().unwrap();
    let text = person.text.lock().unwrap().clone();
    assert!(ended.success(), "{text}");

    let sheet = fs::read_to_string(to.join("worksheet.md")).unwrap();
    assert_eq!(sheet.matches("SIMULATED hands").count(), 6, "{sheet}");
    assert_eq!(sheet.matches("and none is missing").count(), 6, "{sheet}");
    assert!(!sheet.contains("WRONG"), "{sheet}");
    // The recordings of the sheet have the names that `all --tape` looks for, and what was no good is kept beside them.
    let again = Command::new(env!("CARGO_BIN_EXE_wheel-check")).args(["all", "--tape"]).arg(&to).output().unwrap();
    assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stdout));
    for name in ["turns-not-used.tape", "throw-not-used.tape", "feel.txt"] {
        assert!(fs::metadata(to.join(name)).unwrap().len() > 0, "{name}");
    }
}
