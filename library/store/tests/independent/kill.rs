//! Rules S6 and N1: the program is killed at random moments, or the disk refuses to take more.
//! The test starts itself again as the program that gets killed.

use crate::common::{Folder, Rng, add, clear, files, library, publish, put, rounds, seeds, stamps};
use decks_store::{corrections, read};
use decks_types::{Correction, Device, Key, Library, What};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Each number has its own library, so both processes know it.
fn numbered(number: u64) -> Library {
    library(&mut Rng(number), number, 5 + (number % 7) as usize * 40)
}

fn said(count: u64) -> Correction {
    let mut rng = Rng(count);
    let (id, what) = (rng.id(), What::Key(Some(Key::new(rng.below(12) as u8, true))));
    Correction { replaces: stamps(&mut rng), ..crate::common::said(id, what, count, 1 + (count % 3) as u32) }
}

/// The program that gets killed. It does nothing in a normal run of the tests.
#[test]
fn child() {
    let Ok(job) = std::env::var("OWN_JOB") else { return };
    let stick = std::env::var("OWN_STICK").unwrap();
    let stick = Path::new(&stick);
    let from: u64 = std::env::var("OWN_FROM").unwrap().parse().unwrap();
    println!();
    for number in from.. {
        // The work before the first write is done before the parent is told.
        let new = numbered(number);
        println!("@go {number}");
        let done = match job.as_str() {
            "publish" => publish(stick, &new),
            "add" => add(stick, &said(number)),
            // The Mac knows those with an even count.
            _ => {
                let known: Vec<_> = (1..=200).step_by(2).map(|i| said(i + 1)).collect();
                let mut all = [1, 2, 3].into_iter().map(|by| clear(stick, Device(by), &known));
                all.find(|done| done.is_err()).unwrap_or(Ok(()))
            }
        };
        match done {
            Ok(()) => println!("@ok {number}"),
            Err(problem) => println!("@no {number} {problem:?}"),
        }
        if job == "clear" || std::env::var("OWN_ONCE").is_ok() {
            return;
        }
    }
}

fn command(job: &str, stick: &Path, from: u64) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "kill::child", "--nocapture"]).stdout(Stdio::piped()).stderr(Stdio::null());
    command.env("OWN_JOB", job).env("OWN_STICK", stick).env("OWN_FROM", from.to_string());
    command
}

/// Lets it work for a random time, and kills it. Gives the last number that began, and the last that was `Ok`.
fn kill(rng: &mut Rng, job: &str, stick: &Path, from: u64, most: u64) -> (u64, u64) {
    let mut child = command(job, stick, from).spawn().unwrap();
    let mut said = BufReader::new(child.stdout.take().unwrap());
    let mut text = String::new();
    while !text.contains("@go") {
        assert!(said.read_line(&mut text).unwrap() > 0, "the child never began: {text}");
    }
    // Often very soon, sometimes after several rounds.
    let part = rng.part();
    std::thread::sleep(Duration::from_micros((part * part * most as f64) as u64));
    child.kill().unwrap();
    child.wait().unwrap();
    said.read_to_string(&mut text).unwrap();
    let last = |sign: &str| {
        text.lines()
            .filter_map(|line| line.split_once(sign))
            .filter_map(|(_, number)| number.trim().parse().ok())
            .next_back()
    };
    assert!(!text.contains("@no"), "{text}");
    (last("@go").unwrap(), last("@ok").unwrap_or(from - 1))
}

#[test]
fn a_killed_publish_leaves_one_whole_library() {
    let mut rng = Rng(seeds(27, 1).start);
    let stick = Folder::new("kill");
    let mut now = numbered(1);
    publish(&stick, &now).unwrap();
    let (mut before, mut after) = (0, 0);
    for round in 0..rounds(80, 250) {
        let (began, done) = kill(&mut rng, "publish", &stick, now.number + 1, 12_000);
        let read = read(&stick).unwrap_or_else(|p| panic!("round {round}, from {began}: {p:?}"));
        let number = read.library.number;
        assert!(read.library == numbered(number), "round {round}: a library that was never published");
        assert!(number == done || number == began, "round {round}: {number} is there, {done} was Ok, {began} began");
        assert!(
            !(read.older && number == began && done < began),
            "round {round}: {number} is the newest, not an older one"
        );
        if done < began {
            if number == began { after += 1 } else { before += 1 }
        }
        now = read.library;
    }
    println!("killed in the middle: {before} times the library from before, {after} times the new one");
    assert!(
        before > 0 && after > 0,
        "killed in the middle: {before} times the library from before, {after} times the new one"
    );
}

/// The newest copy is damaged, and the Mac is killed while it repairs that. The older copy must not be lost.
#[test]
fn a_killed_repair_keeps_the_good_copy() {
    let mut rng = Rng(seeds(28, 1).start);
    let stick = Folder::new("repair");
    for number in 1..4 {
        publish(&stick, &numbered(number)).unwrap();
    }
    let whole = files(&stick);
    let mut tried = 0;
    for (name, bytes) in &whole {
        let Some(bytes) = bytes else { continue };
        let mut damaged = whole.clone();
        damaged.insert(name.clone(), Some(bytes[..bytes.len() / 2].to_vec()));
        put(&stick, &damaged);
        let Ok(old) = read(&stick) else { continue };
        tried += 1;
        for round in 0..rounds(25, 80) {
            put(&stick, &damaged);
            kill(&mut rng, "publish", &stick, 10, 4_000);
            let read = read(&stick).unwrap_or_else(|p| panic!("{name:?} is damaged, round {round}: {p:?}"));
            let number = read.library.number;
            assert!(read.library == numbered(number), "{name:?}, round {round}");
            assert!(number == old.library.number || number >= 10, "{name:?}, round {round}: {number}");
        }
    }
    assert!(tried > 0);
}

#[test]
fn a_killed_add_loses_nothing() {
    let mut rng = Rng(seeds(31, 1).start);
    let stick = Folder::new("add");
    let mut there: Vec<u64> = vec![];
    let mut next = 1;
    for round in 0..rounds(60, 200) {
        let (began, done) = kill(&mut rng, "add", &stick, next, 6_000);
        there.extend(next..=done);
        let read = corrections::read(&stick).unwrap();
        for &count in &there {
            assert!(read.all.contains(&said(count)), "round {round}: {count} was Ok, and is gone");
        }
        for one in &read.all {
            assert_eq!(*one, said(one.stamp.count), "round {round}");
            assert!(
                there.contains(&one.stamp.count) || one.stamp.count == began,
                "round {round}: {} never began",
                one.stamp.count
            );
        }
        if began > done && read.all.contains(&said(began)) {
            there.push(began);
        }
        next = began + 1;
    }
}

#[test]
fn a_killed_clear_keeps_what_the_mac_doesnt_have() {
    let mut rng = Rng(seeds(32, 1).start);
    let stick = Folder::new("clear");
    (1..=60).for_each(|count| add(&stick, &said(count)).unwrap());
    let whole = files(&stick);
    let mut half = 0;
    for round in 0..rounds(50, 150) {
        put(&stick, &whole);
        kill(&mut rng, "clear", &stick, 1, 5_000);
        let read = corrections::read(&stick).unwrap();
        for count in (1..=60).step_by(2) {
            assert!(read.all.contains(&said(count)), "round {round}: {count} is unknown to the Mac, and is gone");
        }
        assert!(read.all.iter().all(|one| *one == said(one.stamp.count)), "round {round}");
        half += usize::from((31..60).contains(&read.all.len()));
        // The next time, it can be finished.
        let known: Vec<_> = (1..=30).map(|i| said(2 * i)).collect();
        (1..=3).for_each(|by| clear(&stick, Device(by), &known).unwrap());
        assert_eq!(corrections::read(&stick).unwrap().all.len(), 30, "round {round}");
    }
    println!("killed in the middle {half} times");
}

/// No file may become longer than this many blocks of 512 bytes, as on a stick without room.
fn with_little_room(job: &str, stick: &Path, from: u64, blocks: usize) -> String {
    let own = command(job, stick, from);
    let mut shell = Command::new("sh");
    shell.args(["-c", &format!("trap '' XFSZ; ulimit -f {blocks}; exec \"$0\" \"$@\"")]);
    shell.arg(own.get_program()).args(own.get_args());
    shell.envs(own.get_envs().filter_map(|(name, value)| Some((name, value?)))).env("OWN_ONCE", "1");
    String::from_utf8_lossy(&shell.output().unwrap().stdout).into_owned()
}

#[test]
fn a_full_stick_keeps_the_old_library() {
    let stick = Folder::new("full");
    // This number has the most songs.
    let (old, new) = (numbered(6), numbered(13));
    let mut refused = 0;
    for blocks in 0..60 {
        publish(&stick, &old).unwrap();
        let text = with_little_room("publish", &stick, 13, blocks);
        let read = read(&stick).unwrap_or_else(|p| panic!("{blocks} blocks: {p:?}"));
        if text.contains("@ok 13") {
            assert!(read.library == new && !read.older, "{blocks} blocks");
        } else {
            assert!(text.contains("@no 13 Stick("), "{blocks} blocks: {text}");
            assert!(read.library == old, "{blocks} blocks");
            refused += 1;
        }
        let _ = std::fs::remove_dir_all(stick.join("DECKS"));
    }
    assert!(refused > 5, "only {refused} times too little room");
}

#[test]
fn a_full_stick_keeps_the_old_corrections() {
    let stick = Folder::new("full");
    (1..=30).for_each(|count| add(&stick, &said(count)).unwrap());
    let text = with_little_room("add", &stick, 31, 0);
    assert!(text.contains("@no 31 Stick("), "{text}");
    let read = corrections::read(&stick).unwrap();
    assert!((1..=30).all(|count| read.all.contains(&said(count))));
    // A clear without room must not lose anything either, whatever it says.
    with_little_room("clear", &stick, 1, 0);
    let read = corrections::read(&stick).unwrap();
    assert!((1..=30).step_by(2).all(|count| read.all.contains(&said(count))));
    // There is room again.
    add(&stick, &said(31)).unwrap();
    assert!(corrections::read(&stick).unwrap().all.contains(&said(31)));
}
