//! Rules 15 and 23: the program is killed at random moments. The test starts itself again as that program.

use crate::common::{Fake, Folder, Rng, Short, answer, grid, prepare, seeds, sorted, write_songs};
use decks_home::Home;
use decks_types::{AudioId, Field, What};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const THREADS: usize = 3;

/// The program that gets killed. It does nothing in a normal run of the tests.
#[test]
fn child() {
    let Ok(job) = std::env::var("OWN_JOB") else { return };
    let folder = std::env::var("OWN_FOLDER").unwrap();
    let folder = Path::new(&folder);
    let mut master = Home::open(&folder.join("master")).unwrap();
    println!("\n@go");
    if job == "correct" {
        let id = AudioId::parse(&std::env::var("OWN_ID").unwrap()).unwrap();
        loop {
            let number = 1 + master.history(id, Field::Grid).unwrap().len();
            master.correct(id, What::Grid(Some(grid(number as u32)))).unwrap();
            println!("@ok {number}");
        }
    }
    let log = |name: &str, song: i16| {
        let mut file = OpenOptions::new().append(true).create(true).open(folder.join("log")).unwrap();
        file.write_all(format!("{name} {song}\n").as_bytes()).unwrap();
    };
    let job = job.as_str();
    let fake = |name: &'static str| {
        Fake::new(name, 1, move |song, version| {
            if job == "abort" && name == "key" && song == 3 {
                // Long after "beats" of this song is finished.
                std::thread::sleep(Duration::from_millis(500));
                std::process::abort();
            }
            std::thread::sleep(Duration::from_micros(500 + 300 * (song as u64 % 5)));
            log(name, song);
            Ok(answer(name, song, version, 0))
        })
    };
    let all = [fake("beats"), fake("key"), fake("wave")];
    prepare(&mut master, &[&all[0], &all[1], &all[2]], if job == "abort" { 1 } else { THREADS });
    println!("@end");
}

fn command(job: &str, folder: &Folder) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "kill::child", "--nocapture"]).stdout(Stdio::piped()).stderr(Stdio::null());
    command.env("OWN_JOB", job).env("OWN_FOLDER", &**folder);
    command
}

/// `KILLS=10` does ten times as much, for GitHub.
fn rounds(usual: u32) -> u32 {
    usual * std::env::var("KILLS").map_or(1, |times| times.parse::<u32>().unwrap())
}

/// Kills it some time after it opened the master, and gives what it printed.
fn kill(mut command: Command, rng: &mut Rng, most: usize) -> String {
    let mut child = command.spawn().unwrap();
    let mut said = BufReader::new(child.stdout.take().unwrap());
    let mut text = String::new();
    while !text.contains("@go") {
        assert!(said.read_line(&mut text).unwrap() > 0, "the child never began: {text}");
    }
    std::thread::sleep(Duration::from_micros(rng.below(most) as u64));
    let _ = child.kill();
    child.wait().unwrap();
    said.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn a_killed_run_goes_on_where_it_was() {
    let mut rng = Rng(seeds(15, 1).start);
    for round in 0..rounds(1) {
        let folder = Folder::new("killed");
        let ids = write_songs(&folder, 40);
        let mut master = folder.master();
        master.look(&folder.music()).unwrap();
        let said = master.correct(ids[0], What::Grid(Some(grid(77)))).unwrap();
        drop(master);
        let mut kills = 0;
        // Slow disks need more time to get anywhere at all, so the time grows with each kill.
        let time = |kills: usize| (5_000.0 * 1.05f64.powi(kills as i32)) as usize;
        loop {
            let ended = kill(command("prepare", &folder), &mut rng, time(kills)).contains("@end");
            // Rule A4, which the trial didn't have: a song that is in progress at three kills in a row counts as failed.
            // The owner asks for it again.
            let mut master = folder.master();
            if master.entries().unwrap().iter().any(|entry| !entry.missing.is_empty()) {
                master.forget_failures().unwrap();
            } else if ended {
                break;
            }
            kills += 1;
            assert!(kills < 200, "it never ends");
        }
        let log = fs::read_to_string(folder.join("log")).unwrap();
        let mut lines = sorted(log.lines());
        let all = lines.len();
        lines.dedup();
        assert_eq!(lines.len(), 120, "every answer was made");
        // At each kill, only the songs in progress may be made again.
        let again = all - 120;
        println!("round {round}: {kills} kills, {again} answers made again");
        assert!(kills > 2, "it was never killed in the middle");
        assert!(again <= kills * THREADS * 3, "{again} answers made again after {kills} kills");

        let mut master = folder.master();
        let fakes = ["beats", "key", "wave"].map(|name| Fake::good(name, 1));
        let report = prepare(&mut master, &[&fakes[0], &fakes[1], &fakes[2]], 2);
        assert_eq!((report.done.len(), report.kept), (0, 120));
        let got = master.library();
        assert_eq!(got.corrections, [said]);
        let mut other = Home::open(&folder.join("other")).unwrap();
        other.look(&folder.music()).unwrap();
        prepare(&mut other, &[&fakes[0], &fakes[1], &fakes[2]], 2);
        assert!(got.songs == other.library().songs, "round {round}: other answers than without kills");
        assert!(ids.iter().all(|id| master.wave(*id).unwrap() == other.wave(*id).unwrap()));
    }
}

/// "Each answer is saved as soon as it is there": half a second is more than enough.
#[test]
fn an_answer_is_saved_before_the_next_analyser_ends() {
    let folder = Folder::new("abort");
    write_songs(&folder, 5);
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    drop(master);
    let done = command("abort", &folder).output().unwrap();
    assert!(!done.status.success(), "it had to break");
    let finished = sorted(fs::read_to_string(folder.join("log")).unwrap().lines().map(String::from));
    assert!(finished.contains(&"beats 3".to_string()), "{finished:?}");
    let mut master = folder.master();
    let fakes = ["beats", "key", "wave"].map(|name| Fake::good(name, 1));
    prepare(&mut master, &[&fakes[0], &fakes[1], &fakes[2]], 2);
    let mut again = vec![];
    for fake in &fakes {
        again.extend(fake.ran().into_iter().map(|song| format!("{} {song}", fake.name)));
    }
    again.retain(|one| finished.contains(one));
    assert_eq!(again, Vec::<String>::new(), "finished before the crash, and made again");
}

/// Rule 23: once `correct` has answered, the word of the owner is never lost.
#[test]
fn a_killed_correct_loses_nothing() {
    let mut rng = Rng(seeds(23, 1).start);
    let folder = Folder::new("said");
    let id = write_songs(&folder, 1)[0];
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    drop(master);
    let mut there = 0;
    for round in 0..rounds(30) {
        let mut child = command("correct", &folder);
        child.env("OWN_ID", id.to_string());
        let text = kill(child, &mut rng, 80_000);
        let ok = text.lines().filter_map(|line| line.strip_prefix("@ok ")?.parse::<usize>().ok()).next_back();
        let master = folder.master();
        let all = master.history(id, Field::Grid).unwrap();
        let least = ok.unwrap_or(there);
        assert!((least..=least + 1).contains(&all.len()), "round {round}: {least} were Ok, {} are there", all.len());
        for (i, one) in all.iter().enumerate() {
            assert_eq!(one.what, What::Grid(Some(grid(i as u32 + 1))), "round {round}");
            assert!(master.made_here(one.stamp), "round {round}: it was said on this Mac");
        }
        // A kill just before the end can leave out a count, but none is used twice, and each one replaces the one before.
        assert!(all.windows(2).all(|two| two[0].stamp.count < two[1].stamp.count), "round {round}");
        assert_eq!(master.disagreements().unwrap(), [], "round {round}");
        there = all.len();
    }
    assert!(there > 5, "only {there} corrections");
}
