//! The program as a person starts it, and its live part at the end of a pretended cable.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const TURN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/known-turn.tape");

/// An empty folder that no other test uses.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn start(words: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wheel-check")).args(words).output().unwrap()
}

/// What it printed, when it ended with this code.
fn says(words: &[&str], code: i32) -> String {
    let out = start(words);
    let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(code), "{words:?}\n{text}");
    text
}

#[test]
fn the_known_turn_is_right() {
    let text = says(&["turns", "--tape", TURN], 0);
    for part in ["SIMULATED hands", "counts up when you turn to the right", "16384 were due", "+1.800 s are due"] {
        assert!(text.contains(part), "no '{part}' in\n{text}");
    }
}

#[test]
fn what_is_wrong_ends_with_1_and_what_it_cannot_do_with_2() {
    assert!(says(&["turns", "2", "--tape", TURN], 1).contains("WRONG"));
    let wrong: [(&[&str], &str); 10] = [
        (&["turn"], "nothing is called turn"),
        (&["turns", "0", "--tape", TURN], "no number"),
        (&["turns", "1", "2"], "too much: 2"),
        (&["turns", "--tapes", TURN], "nothing is called --tapes"),
        (&["turns", "--tape"], "--tape needs something"),
        (&["turns", "--tape", "/no/such.tape"], "can't read /no/such.tape"),
        (&["turns", "--for", "never"], "--for needs a number"),
        (&["turns", "--tape", concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")], "Cargo.toml: "),
        (&["turns", "--feel", TURN, "--tape", TURN], "known-turn.tape: line 1"),
        (&["pretend"], "needs a folder"),
    ];
    for (words, part) in wrong {
        let text = says(words, 2);
        assert!(text.contains(part), "no '{part}' in\n{text}");
    }
    assert!(says(&[], 0).contains("wheel-check CHECK"));
    assert_eq!(says(&["--help"], 0), says(&[], 0));
}

#[test]
fn all_fills_in_the_worksheet_and_never_writes_over_it() {
    let (tapes, to) = (folder("all-tapes"), folder("all-results"));
    let (tapes, to) = (tapes.to_str().unwrap(), to.to_str().unwrap());
    assert_eq!(says(&["pretend", tapes], 0).lines().count(), 6);
    says(&["all", "--tape", tapes, "--to", to], 0);
    let sheet = fs::read_to_string(Path::new(to).join("worksheet.md")).unwrap();
    assert_eq!(sheet.matches("SIMULATED hands").count(), 6);
    assert!(sheet.contains("## 6. Throws, and the brake") && sheet.contains("## Your choice"), "{sheet}");
    let feel = fs::read_to_string(Path::new(to).join("feel.txt")).unwrap();
    assert!(feel.contains("SIMULATED") && feel.contains("\nturn 1.8\n"), "{feel}");
    // The player can read it.
    assert_eq!(deck_board::Feel::read(&feel), Ok(deck_board::Feel::default()));

    // A second time gets a folder of its own.
    says(&["all", "--tape", tapes, "--to", to], 0);
    let second = PathBuf::from(format!("{to}-2"));
    assert_eq!(fs::read_to_string(second.join("worksheet.md")).unwrap(), sheet);
    fs::remove_dir_all(second).unwrap();

    // One that is missing stays empty.
    fs::remove_file(Path::new(tapes).join("edge.tape")).unwrap();
    fs::remove_dir_all(to).unwrap();
    says(&["all", "--tape", tapes, "--to", to], 0);
    let part = fs::read_to_string(Path::new(to).join("worksheet.md")).unwrap();
    assert_eq!((part.matches("SIMULATED hands").count(), part.matches("`wheel-check edge 10`").count()), (5, 1));
    assert!(says(&["all", "--tape", to], 2).contains("no recording is in"));
}

/// A sensor that trembles more than the player allows changes one number, and nothing else.
#[test]
fn only_still_comes_from_a_measurement() {
    let (tapes, to) = (folder("still-tapes"), folder("still-results"));
    let (tapes, to) = (tapes.to_str().unwrap(), to.to_str().unwrap());
    says(&["pretend", tapes], 0);
    let small = Path::new(tapes).join("small.txt");
    fs::write(&small, "still 1\nturn 2\n").unwrap();
    let text = says(&["all", "--tape", tapes, "--to", to, "--feel", small.to_str().unwrap()], 1);
    assert!(text.contains("It trembles by more than the player allows"), "{text}");
    let feel = fs::read_to_string(Path::new(to).join("feel.txt")).unwrap();
    let read = deck_board::Feel::read(&feel).unwrap();
    assert!(read.still > 2.0 && read.still <= 5.0 && feel.contains("`still` was measured"), "{feel}");
    assert_eq!(read, deck_board::Feel { still: read.still, turn: 2.0, ..deck_board::Feel::default() });
}

#[test]
fn a_result_has_the_name_of_its_recording() {
    let to = folder("names");
    fs::create_dir_all(&to).unwrap();
    let tape = to.join("turns-2.tape");
    fs::copy(TURN, &tape).unwrap();
    says(&["turns", "--tape", tape.to_str().unwrap(), "--to", to.to_str().unwrap()], 0);
    assert!(fs::read_to_string(to.join("turns-2.txt")).unwrap().contains("16384 were due"));
}

#[test]
fn numbers_of_the_player_come_from_its_own_file() {
    let to = folder("feel");
    fs::create_dir_all(&to).unwrap();
    let file = to.join("feel.txt");
    fs::write(&file, "turn 0.9 # half a record\n").unwrap();
    assert!(says(&["turns", "--tape", TURN, "--feel", file.to_str().unwrap()], 0).contains("+0.900 s are due"));
}

#[cfg(target_os = "linux")]
mod live {
    use board_message::Orders;
    use board_tapes::{Line, Tape};
    use deck_board::{Feel, port::Port};
    use std::{
        fs::{File, OpenOptions},
        io::ErrorKind,
        os::{fd::OwnedFd, unix::net::UnixDatagram},
        sync::mpsc::channel,
        thread,
        time::{Duration, Instant},
    };
    use wheel_check::{Check, Mark, live::Live};

    /// The known turn comes over a real cable of sockets, at its real speed, and gives the same as the recording.
    #[test]
    fn a_turn_on_a_cable_is_the_turn_of_the_tape() {
        let (ours, board) = UnixDatagram::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        board.set_nonblocking(true).unwrap();
        let ours = File::from(OwnedFd::from(ours));
        let port = Port::of(ours.try_clone().unwrap(), ours);
        let tape = Tape::read(&std::fs::read_to_string(super::TURN).unwrap()).unwrap();
        let lines = tape.lines.clone();
        let (key, keys) = channel();
        let plays = thread::spawn(move || {
            let (start, mut heard) = (Instant::now(), 0);
            for (at, line) in &lines {
                thread::sleep(Duration::from_micros(*at).saturating_sub(start.elapsed()));
                if let Line::Message(bytes) = line {
                    // A cable that is full takes it a moment later.
                    while board.send(bytes).is_err_and(|err| err.kind() == ErrorKind::WouldBlock) {
                        thread::yield_now();
                    }
                }
                let mut bytes = [0; 128];
                while let Ok(many) = board.recv(&mut bytes) {
                    // The number of the report comes first, and it is 0.
                    Orders::read(&bytes[1..many]).expect("orders that the board can read");
                    heard += 1;
                }
            }
            key.send(String::new()).unwrap();
            thread::sleep(Duration::from_millis(50));
            heard
        });
        let mut shown = 0;
        let mut live = Live::new(port, keys).unwrap();
        let lines = live.record(&Feel::default(), None, |_| shown += 1).unwrap();
        let heard = plays.join().unwrap();
        assert!(heard >= 3, "the board heard us {heard} times");
        assert!(shown >= 3);

        let messages =
            |lines: &[(u64, Line)]| lines.iter().filter(|(_, line)| matches!(line, Line::Message(_))).count();
        assert_eq!(messages(&lines), messages(&tape.lines), "nothing got lost on the way");
        let report = Check::Turns(1).report(&lines, &Feel::default());
        assert!(report.simulated);
        assert_eq!(report.worst(), Mark::Good, "{report}");
        // What it recorded can be measured again later.
        let again = Tape { lines, ..tape };
        let again = Tape::read(&again.write()).unwrap();
        assert_eq!(Check::Turns(1).report(&again.lines, &Feel::default()), report);
    }

    #[test]
    fn a_cable_that_comes_out_ends_the_recording() {
        let (ours, board) = UnixDatagram::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let back = OpenOptions::new().write(true).open("/dev/null").unwrap();
        let (_key, keys) = channel();
        let mut live = Live::new(Port::of(File::from(OwnedFd::from(ours)), back), keys).unwrap();
        // An empty message is what a file at its end looks like.
        board.send(&[]).unwrap();
        let lines = live.record(&Feel::default(), None, |_| {}).unwrap();
        assert!(matches!(lines[lines.len() - 2..], [(_, Line::Closed), (_, Line::End)]), "{lines:?}");
    }

    #[test]
    fn without_a_keyboard_it_must_know_how_long() {
        let (ours, _board) = UnixDatagram::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let ours = File::from(OwnedFd::from(ours));
        let (key, keys) = channel();
        drop(key);
        let mut live = Live::new(Port::of(ours.try_clone().unwrap(), ours), keys).unwrap();
        assert!(live.record(&Feel::default(), None, |_| {}).is_err());
        let lines = live.record(&Feel::default(), Some(Duration::from_millis(30)), |_| {}).unwrap();
        assert_eq!(lines.len(), 2);
    }
}
