//! `--wait`: a player that is switched on without a screen. It needs no graphics card, because it asks for one that isn't
//! there.
#![cfg(target_os = "linux")]

use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

fn start(options: &[&str]) -> Child {
    let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
    program.args(options).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("it starts")
}

fn signal(program: &Child, name: &str) {
    // The one of the shell: a small Linux has no program called kill.
    let done =
        Command::new("sh").args(["-c", "kill $0 $1", name, &program.id().to_string()]).status().expect("a shell");
    assert!(done.success());
}

#[test]
fn without_a_screen_it_waits_and_says_so_once() {
    for name in ["-INT", "-TERM"] {
        let mut program = start(&["--panel", "--wait", "--display", "/dev/dri/not-there"]);
        let mut said = BufReader::new(program.stderr.take().expect("piped"));
        let mut first = String::new();
        said.read_line(&mut first).expect("a line");
        assert!(first.starts_with("No screen: ") && first.contains("again every second"), "{first}");
        // Long enough to have looked again.
        sleep(Duration::from_millis(1300));
        assert!(program.try_wait().expect("asked").is_none(), "it goes on");
        signal(&program, name);
        let since = Instant::now();
        assert!(program.wait().expect("it ends").success(), "to be stopped is no mistake");
        assert!(since.elapsed() < Duration::from_secs(1));
        let mut rest = String::new();
        said.read_to_string(&mut rest).expect("text");
        assert_eq!(rest, "", "the same reason isn't said again");
    }
}

#[test]
fn without_wait_it_ends_and_says_why() {
    let program = start(&["--panel", "--display", "/dev/dri/not-there"]).wait_with_output().expect("it ends");
    let said = String::from_utf8_lossy(&program.stderr);
    assert!(!program.status.success() && said.contains("/dev/dri/not-there"), "{said}");
}

/// A file that is no graphics card will never be one.
#[test]
fn what_waiting_cannot_repair_ends_it() {
    let program = start(&["--panel", "--wait", "--display", "/"]).wait_with_output().expect("it ends");
    let said = String::from_utf8_lossy(&program.stderr);
    assert!(!program.status.success() && said.contains("can't be opened"), "{said}");
}
