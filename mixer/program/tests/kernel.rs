//! The real programs with a board that exists only in the kernel: with a real `/dev/hidraw`, the search in `/sys`, and a
//! process that is really frozen. It needs root and the module `uhid`, so it only runs when it is asked to.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

#[path = "pretend/plugged.rs"]
mod plugged;
mod pretend;

use board_cable::{Kind, Port};
use board_message::mixer::{Key, Knob, PLACES};
use plugged::{Kernel, Plugged, until, wait};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// There is one place for a board in this computer, so one test at a time.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    let one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // The last board of the test before may need a moment to go.
    wait(200);
    assert!(Port::find(Kind::Knobs).expect("root may open it").is_none(), "a real board is plugged in");
    one
}

/// A program and all that it says. It is ended when this is dropped.
struct Program {
    child: Child,
    stdin: Option<ChildStdin>,
    said: Arc<Mutex<Vec<String>>>,
}

impl Program {
    fn start(path: &str, args: &[&str]) -> Program {
        let mut child =
            Command::new(path).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("starts");
        let (stdin, out) = (child.stdin.take(), child.stdout.take().unwrap());
        let said = Arc::new(Mutex::new(Vec::new()));
        let theirs = Arc::clone(&said);
        std::thread::spawn(move || {
            BufReader::new(out).lines().map_while(Result::ok).for_each(|line| theirs.lock().unwrap().push(line));
        });
        Program { child, stdin, said }
    }

    fn says(&self, part: &str) {
        let start = Instant::now();
        while !self.said.lock().unwrap().iter().any(|line| line.contains(part)) {
            let said = || self.said.lock().unwrap().join("\n");
            assert!(start.elapsed() < Duration::from_secs(10), "it never says '{part}':\n{}", said());
            wait(1);
        }
    }

    fn types(&mut self, line: &str) {
        self.stdin.as_mut().unwrap().write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    fn signal(&self, signal: i32) {
        // SAFETY: only a signal to a child that still runs.
        assert_eq!(unsafe { libc::kill(self.child.id() as i32, signal) }, 0);
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("knobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        Folder(path)
    }

    fn at(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().into()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Player A, that plays the same number all the time.
fn plays(at: &Path, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let mut to = UnixStream::connect(at).expect("the mixer listens");
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut hello = b"DECKS 1\n".to_vec();
        hello.extend(48_000u32.to_le_bytes());
        hello.extend(256u32.to_le_bytes());
        to.write_all(&hello).unwrap();
        // While the mixer is frozen, pieces are left out, as the player does it.
        to.set_write_timeout(Some(Duration::from_millis(20))).unwrap();
        for piece in 0.. {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let at = start + Duration::from_nanos(piece * 256 * 1_000_000_000 / 48_000);
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            let mut bytes = (piece * 256).to_le_bytes().to_vec();
            bytes.extend(256u64.to_le_bytes());
            for i in 0..256u64 {
                let x = (((piece * 256 + i) % 48) as f32 / 48.0 * std::f32::consts::TAU).sin() * 0.5;
                bytes.extend(x.to_le_bytes());
                bytes.extend(x.to_le_bytes());
            }
            // Never half a piece: it waits for room, or for the end.
            let mut rest = bytes.as_slice();
            while !rest.is_empty() && !stop.load(Ordering::Relaxed) {
                match to.write(rest) {
                    Ok(count) => rest = &rest[count..],
                    Err(err) if matches!(err.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    }
                    Err(_) => return,
                }
            }
        }
    })
}

/// Of each block on the tape: when the card got it, and its loudest number in the room.
fn blocks(path: &str) -> Vec<(u64, f32)> {
    let bytes = std::fs::read(path).unwrap();
    let (mut rest, mut all) = (bytes.as_slice(), Vec::new());
    while let Some((head, sound)) = rest.split_at_checked(32) {
        let number = |i: usize| u64::from_le_bytes(head[8 * i..8 * i + 8].try_into().unwrap());
        let Some((sound, after)) = sound.split_at_checked(number(2) as usize * 16) else { break };
        let x = |bytes: &[u8]| f32::from_le_bytes(bytes.try_into().unwrap()).abs();
        let peak = sound.chunks(16).fold(0.0f32, |most, frame| most.max(x(&frame[..4])).max(x(&frame[4..8])));
        all.push((number(1), peak));
        rest = after;
    }
    all
}

#[test]
#[ignore = "needs root and uhid"]
fn the_mixer_follows_a_board_that_only_the_kernel_has() {
    let _one = alone();
    let folder = Folder::new("mixer");
    let tapes = folder.at("tapes");
    std::fs::create_dir(&tapes).unwrap();
    let mut mixer =
        Program::start(env!("CARGO_BIN_EXE_deck-mixer"), &["--at", &folder.at(""), "--knobs", "--save", &tapes]);
    mixer.says("No board with knobs is plugged in");
    mixer.says("The outputs are closed");
    let stop = Arc::new(AtomicBool::new(false));
    let player = plays(&folder.0.join("a"), Arc::clone(&stop));
    let last = || blocks(&format!("{tapes}/out")).last().map_or(0.0, |(_, peak)| *peak);
    wait(500);
    assert_eq!(last(), 0.0, "nobody knows the hands");

    let board = Plugged::new(Kernel::new());
    mixer.says("The knobs are there");
    until("the tone is heard", || last() > 0.1);

    // The slider closes while the whole process is frozen.
    mixer.signal(libc::SIGSTOP);
    wait(1000);
    board.board().turn(Knob::SliderA, 0);
    wait(1000);
    // The entries of before may still wait for the disk, so the tape is only looked at later.
    let woke = blocks(&format!("{tapes}/out")).last().unwrap().0 + 1_500_000_000;
    mixer.signal(libc::SIGCONT);
    wait(1000);
    let after: Vec<_> = blocks(&format!("{tapes}/out")).into_iter().filter(|(at, _)| *at > woke).collect();
    assert!(after.len() > 100, "{} blocks", after.len());
    assert!(after.iter().all(|(_, peak)| *peak == 0.0), "a slider that was closed meanwhile is never heard");

    board.board().turn(Knob::SliderA, PLACES);
    until("the slider opens", || last() > 0.1);
    let press = |board: &Plugged, down| {
        let now = board.now();
        board.board().key(Key::CueA, down, now);
    };
    press(&board, true);
    until("the light of Cue", || board.shows().is_some_and(|orders| orders.on & 1 != 0));

    press(&board, false);
    wait(100);

    // The cable comes out, the slider is closed, and the cable is in again.
    drop(board);
    mixer.says("The cable of the knobs is out");
    wait(300);
    assert!(last() > 0.1, "the music goes on");
    let board = Plugged::new(Kernel::new());
    board.board().turn(Knob::SliderA, 0);
    until("the slider is closed", || last() == 0.0);

    // It ends at once, with a hand on a button.
    press(&board, true);
    wait(50);
    drop(mixer.stdin.take());
    let ends = until("the mixer ends", || mixer.child.try_wait().unwrap().is_some());
    println!("The mixer ends {:.1} ms after its input", ends as f64 / 1e6);
    stop.store(true, Ordering::Relaxed);
    player.join().unwrap();
}

#[test]
#[ignore = "needs root and uhid"]
fn the_first_evening_with_a_board_that_only_the_kernel_has() {
    let _one = alone();
    let folder = Folder::new("marks");
    let (file, knobs) = (folder.at("marks.txt"), env!("CARGO_BIN_EXE_deck-knobs"));
    let mut program = Program::start(knobs, &["--measure", &file]);
    program.says("No board with knobs is plugged in");
    let board = Plugged::new(Kernel::new());
    program.says("1 of 16. Turn Gain A all the way to the left");
    for knob in Knob::ALL {
        let has_click = knob.number() < 12 && !matches!(knob, Knob::SliderA | Knob::SliderB);
        for place in [30, 2_100, 4_000, 2_100] {
            if place == 2_100 && !has_click {
                continue;
            }
            board.board().turn(knob, place);
            wait(500);
            program.types("");
            // No hand is at the next knob before the program has read the key.
            wait(150);
        }
    }
    program.says("is written");
    let text = std::fs::read_to_string(&file).unwrap();
    for (name, places) in [("GainA", vec![50.0, 2_100.0, 3_980.0]), ("SliderB", vec![50.0, 3_980.0])] {
        let line = text.lines().find_map(|line| line.strip_prefix(name)).expect("each knob has a line");
        let read: Vec<f64> = line.split_whitespace().map(|word| word.parse().unwrap()).collect();
        assert!(read.len() == places.len() && read.iter().zip(places).all(|(a, b)| (a - b).abs() <= 5.0), "{text}");
    }
    drop(program);

    // It asks before it writes over the file.
    let mut program = Program::start(knobs, &["--measure", &file]);
    program.says("is there already");
    program.types("no");
    until("it ends", || program.child.try_wait().unwrap().is_some());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    let program = Program::start(knobs, &["--marks", &file]);
    program.says("The board is there");
    program.says("Gain A        ");
    program.says("+100.0%");
}
