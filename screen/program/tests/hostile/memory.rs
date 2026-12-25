//! A computer that is full (rule D12). The song that plays must go on, whatever is asked for beside it.
#![cfg(target_os = "linux")]
use crate::sounds::{folder, head};
use crate::wired::Wired;
use std::fs;
use std::io::Write;
use std::process::Command;

/// What Linux says about the program: megabytes in memory, threads, and open files.
fn uses(robot: &Wired) -> (u64, u64, usize) {
    let id = robot.child.id();
    let about = fs::read_to_string(format!("/proc/{id}/status")).expect("it lives");
    let of = |name: &str| {
        let line = about.lines().find(|line| line.starts_with(name)).expect("Linux says it");
        line.split_whitespace().nth(1).and_then(|number| number.parse::<u64>().ok()).expect("a number")
    };
    let files = fs::read_dir(format!("/proc/{id}/fd")).expect("its files").count();
    (of("VmRSS:") / 1024, of("Threads:"), files)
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

/// The song that plays takes 1.27 GB, and the program may have 3 GB. A second one doesn't fit beside it for long.
#[test]
fn a_song_that_doesnt_fit_leaves_the_music_alone() {
    let dir = folder("memory");
    let data = 44_100 * 2 * 3600;
    for name in ["a.wav", "b.wav", "c.wav", "d.wav"] {
        let mut file = fs::File::create(dir.join(name)).expect("a file");
        file.write_all(&head(44_100, data)).expect("its head");
        file.set_len(u64::from(data) + 44).expect("its length");
    }
    let mut program = Command::new("sh");
    program.args(["-c", "ulimit -v 3000000; exec \"$0\" --robot --clock real --folder \"$1\""]);
    program.arg(env!("CARGO_BIN_EXE_deck-screen")).arg(&dir);
    let mut robot = Wired::start(program);
    robot.wait(1000);
    robot.lists();
    robot.all(&["tap knob", "wait 1000", "tap play", "wait 200"]);
    assert!(robot.state().plays());
    for n in 0..3 {
        robot.lists();
        robot.all(&["turn 1", "wait 50", "down knob", "wait 420", "up knob", "wait 380"]);
        assert!(robot.state().asks(), "{}", robot.story());
        robot.all(&["tap knob"]);
        for _ in 0..50 {
            robot.wait(200);
            let seen = robot.state();
            if seen.at("/coming").is_null() && !seen.plays() {
                // It landed, so the DJ starts it.
                robot.all(&["tap play", "wait 300"]);
                assert!(robot.state().plays(), "song {n}\n{}", robot.story());
            }
        }
        let before = robot.deck();
        robot.wait(1000);
        let after = robot.deck();
        assert!(after.plays() && after.place() > before.place() + 0.9, "song {n}: {}", after.at("/deck"));
        assert_eq!(after.count("/sound/missing_frames"), 0);
    }
    fs::remove_dir_all(&dir).expect("away with them");
}
