//! A computer that is full (rule D12). The song that plays must go on, whatever is asked for beside it.
#![cfg(target_os = "linux")]
use crate::sounds::{folder, head};
use crate::wired::Wired;
use std::fs;
use std::io::Write;
use std::process::Command;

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
