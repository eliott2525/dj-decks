//! A computer that is full (rule D12). The song that plays must go on, whatever is asked for beside it.
#![cfg(target_os = "linux")]
use crate::sounds::{folder, head, kicks};
use crate::wired::Wired;
use std::fs;
use std::io::Write;
use std::process::Command;
use std::time::{Duration, Instant};

/// One number that Linux knows about a program.
fn says(id: u32, name: &str) -> u64 {
    let about = fs::read_to_string(format!("/proc/{id}/status")).expect("it lives");
    let line = about.lines().find(|line| line.starts_with(name)).expect("Linux says it");
    line.split_whitespace().nth(1).and_then(|number| number.parse().ok()).expect("a number")
}

/// Megabytes in memory, threads, and open files.
fn uses(robot: &Wired) -> (u64, u64, usize) {
    let id = robot.child.id();
    let files = fs::read_dir(format!("/proc/{id}/fd")).expect("its files").count();
    (says(id, "VmRSS:") / 1024, says(id, "Threads:"), files)
}

/// A night: 120 songs of 5 minutes, and the source goes and comes back 40 times. Nothing piles up.
#[test]
fn a_night_leaves_nothing_behind() {
    let dir = folder("night");
    let data = 44_100 * 2 * 300;
    for name in ["a.wav", "b.wav", "c.wav", "d.wav"] {
        let mut file = fs::File::create(dir.join(name)).expect("a file");
        file.write_all(&head(44_100, data)).expect("its head");
        file.set_len(u64::from(data) + 44).expect("its length");
    }
    let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
    program.args(["--robot", "--clock", "steps", "--scale", "0.1", "--folder"]).arg(&dir);
    let mut robot = Wired::start(program);
    robot.wait(1000);
    let mut first = None;
    for n in 0..120 {
        robot.lists();
        robot.all(&[if n % 4 == 0 { "turn -9" } else { "turn 1" }, "wait 50", "tap knob"]);
        while !robot.state().at("/coming").is_null() || {
            let seen = robot.state();
            seen.number("/deck/read") < seen.number("/deck/length")
        } {
            robot.wait(100);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        robot.all(&["tap play", "wait 500", "tap play", "wait 200"]);
        if n % 3 == 0 {
            robot.all(&["pull", "wait 300", &format!("folder {}", dir.display()), "wait 700"]);
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if n == 20 {
            first = Some(uses(&robot));
        }
    }
    let ((memory, threads, files), last) = (first.expect("it was looked at"), uses(&robot));
    eprintln!("after 20 songs {memory} MB, {threads} threads, {files} files. After 120 {last:?}");
    assert!(last.0 < memory * 3 / 2 + 50 && last.1 <= threads + 3 && last.2 <= files + 3);
    fs::remove_dir_all(&dir).expect("away with them");
}

/// A player with little memory, and a DJ who quickly chooses one song of an hour after another. Each takes 1.27 GB, and
/// the search for its beats holds it for seconds after it left the deck. Three of them, with the rest of the program, are
/// too much.
#[test]
fn many_long_songs_dont_fill_the_memory() {
    /// What the program may ask for, in kilobytes. It asks for about 1 GB that it never uses.
    const PLAYER: u64 = 4_500_000;
    /// Two songs, and 600 MB for the files that they come from and the rest of the program.
    const MOST: u64 = (2 * 3600 * 44_100 * 8 + (600 << 20)) / 1024;
    let dir = folder("memory");
    let minute = kicks(44_100, 60.0);
    let mut file = fs::File::create(dir.join("a.wav")).expect("a file");
    file.write_all(&head(44_100, minute.len() as u32 * 60)).expect("its head");
    for _ in 0..60 {
        file.write_all(&minute).expect("a minute");
    }
    drop(file);
    for name in ["b.wav", "c.wav", "d.wav", "e.wav"] {
        fs::hard_link(dir.join("a.wav"), dir.join(name)).expect("the same bytes");
    }
    let mut program = Command::new("sh");
    program.args(["-c", &format!("ulimit -v {PLAYER}; exec \"$0\" --robot --clock real --folder \"$1\"")]);
    program.arg(env!("CARGO_BIN_EXE_deck-screen")).arg(&dir);
    let mut robot = Wired::start(program);
    robot.wait(1000);
    robot.lists();
    robot.all(&["tap knob", "wait 1000", "tap play", "wait 200"]);
    assert!(robot.state().plays());
    let mut waited = false;
    for n in 0..4 {
        // All of it is in memory.
        while {
            let seen = robot.deck();
            seen.number("/deck/read") < seen.number("/deck/length")
        } {
            robot.wait(20);
        }
        robot.lists();
        robot.all(&["turn 1", "wait 50", "down knob", "wait 420", "up knob", "wait 380"]);
        assert!(robot.state().asks(), "{}", robot.story());
        let mut before = robot.deck();
        let (load, begun) = (before.number("/deck/load"), Instant::now());
        robot.all(&["tap knob"]);
        // The song on the deck plays on until the next one has room.
        loop {
            robot.wait(200);
            let now = robot.deck();
            if now.number("/deck/load") > load {
                break;
            }
            assert!(now.plays() && now.place() > before.place() + 0.1, "song {n}: {}", now.at("/deck"));
            // The stick isn't to blame for a memory that is full.
            let words = robot.state().at("/fault").to_string();
            assert!(
                !words.contains("Nothing comes"),
                "song {n}, after {:.1} s: {words}",
                begun.elapsed().as_secs_f64()
            );
            waited |= words.contains("room in the memory");
            assert!(begun.elapsed() < Duration::from_secs(60), "song {n} never came\n{}", robot.story());
            before = now;
        }
        eprintln!("song {n} was on the deck after {:.1} s", begun.elapsed().as_secs_f64());
        robot.all(&["tap play", "wait 300"]);
        let before = robot.deck();
        robot.wait(1000);
        let after = robot.deck();
        assert!(after.plays() && after.place() > before.place() + 0.9, "song {n}: {}", after.at("/deck"));
        assert_eq!(after.count("/sound/missing_frames"), 0);
    }
    eprintln!("the screen said that a song waits for memory: {waited}");
    let most = says(robot.child.id(), "VmHWM:");
    eprintln!(
        "at most {} MB were in memory, and {} MB asked for",
        most / 1024,
        says(robot.child.id(), "VmPeak:") / 1024
    );
    assert!(most < MOST, "{most} kB");
    fs::remove_dir_all(&dir).expect("away with them");
}
