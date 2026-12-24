//! Rules C5 to C9, and files of a newer version.

#[allow(dead_code)]
#[path = "independent/common.rs"]
mod common;

use common::{Folder, Rng, add, clear, files, library, publish, ready, rounds, said, seeds};
use decks_store::{Notebook, Problem, corrections, read};
use decks_types::{AudioId, Correction, Device, Field, Grid, Heads, Key, Library, Stamp, What, settle};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const SONG: AudioId = AudioId([7; 16]);

fn tempo(bpm: f64) -> What {
    What::Grid(Some(Grid { bpm, first: 0.5, bar: true }))
}

fn grid_heads(all: &[Correction]) -> Heads {
    settle(all).remove(&(SONG, Field::Grid)).unwrap()
}

/// Rule C5: the count never goes back, also with another stick, and after the program was closed.
#[test]
fn a_player_never_uses_a_count_twice() {
    let own = Folder::new("notebook");
    let library = Library { corrections: vec![said(SONG, tempo(100.0), 40, 9)], ..Library::default() };
    let mut last = 0;
    let mut device = None;
    for round in 0..6 {
        let stick = Folder::new("stick");
        let mut book = Notebook::open(&own).unwrap();
        assert_eq!(*device.get_or_insert(book.device()), book.device());
        // The first stick has a library with a large count. The others know of nothing.
        let library = if round == 0 { &library } else { &Library::default() };
        for _ in 0..3 {
            let new = book.correct(&ready(&stick).unwrap(), library, &[], SONG, tempo(120.0), 3).unwrap();
            assert!(new.stamp.count > last.max(if round == 0 { 40 } else { 0 }), "round {round}");
            assert_eq!((new.stamp.by, new.decoder), (book.device(), 3));
            last = new.stamp.count;
        }
        assert_eq!(corrections::read(&stick).unwrap().all.len(), 3);
    }
    assert_eq!(last, 40 + 18);
}

/// Rule C5: a lost or damaged memory gives a new number, and never the old one with a guessed count.
#[test]
fn a_damaged_notebook_is_a_new_player() {
    let (own, stick) = (Folder::new("notebook"), Folder::new("stick"));
    let mut book = Notebook::open(&own).unwrap();
    book.correct(&ready(&stick).unwrap(), &Library::default(), &[], SONG, tempo(120.0), 3).unwrap();
    let old = book.device();
    drop(book);
    let whole = fs::read(own.join("NOTEBOOK")).unwrap();
    for at in 0..whole.len() {
        let mut wrong = whole.clone();
        wrong[at] ^= 1 << (at % 8);
        for wrong in [wrong, whole[..at].to_vec()] {
            fs::write(own.join("NOTEBOOK"), wrong).unwrap();
            assert_ne!(Notebook::open(&own).unwrap().device(), old, "byte {at}");
        }
    }
    fs::remove_file(own.join("NOTEBOOK")).unwrap();
    let new = Notebook::open(&own).unwrap().device();
    assert_ne!(new, old);
    assert_eq!(Notebook::open(&own).unwrap().device(), new);
    // A memory of a newer version is no damaged one.
    let mut newer = whole.clone();
    newer[8] += 1;
    let sum = blake3::hash(&newer[..24]);
    newer[24..].copy_from_slice(&sum.as_bytes()[..8]);
    fs::write(own.join("NOTEBOOK"), &newer).unwrap();
    assert!(Notebook::open(&own).unwrap_err().to_string().contains("newer version"));
    assert_eq!(fs::read(own.join("NOTEBOOK")).unwrap(), newer);
}

#[test]
fn only_one_program_has_the_notebook() {
    let own = Folder::new("notebook");
    let book = Notebook::open(&own).unwrap();
    assert!(Notebook::open(&own).unwrap_err().to_string().contains("another program"));
    let device = book.device();
    drop(book);
    assert_eq!(Notebook::open(&own).unwrap().device(), device);
}

/// Rule C6: a new correction replaces what counts for this player now, of the same field and song only.
#[test]
fn a_correction_replaces_what_its_maker_saw() {
    let (own, stick) = (Folder::new("notebook"), Folder::new("stick"));
    let mut book = Notebook::open(&own).unwrap();
    let stamp = |count, by| Stamp { count, by: Device(by) };
    let library = Library {
        corrections: vec![
            said(SONG, tempo(100.0), 4, 1),
            said(SONG, tempo(101.0), 4, 2),
            said(SONG, What::Key(None), 5, 1),
            said(AudioId([8; 16]), tempo(99.0), 6, 1),
        ],
        ..Library::default()
    };
    // Another player's, on the stick, that replaces one of the two.
    let other = Correction { replaces: vec![stamp(4, 1)], ..said(SONG, tempo(102.0), 7, 3) };
    add(&stick, &other).unwrap();
    // And one that only `newer` has.
    let newer = [said(SONG, tempo(103.0), 3, 4)];
    let mut correct = |what| book.correct(&ready(&stick).unwrap(), &library, &newer, SONG, what, 3).unwrap();
    let first = correct(tempo(110.0));
    assert_eq!((first.replaces.clone(), first.stamp.count), (vec![stamp(3, 4), stamp(4, 2), stamp(7, 3)], 8));
    // The next one replaces the first one, although the caller didn't read the stick again.
    let second = correct(tempo(111.0));
    assert_eq!(second.replaces, [first.stamp]);
    assert_eq!(correct(What::Key(Some(Key::new(3, true)))).replaces, [stamp(5, 1)]);
    assert_eq!(correct(What::Found(Field::Grid)).replaces, [second.stamp]);
    let all: Vec<_> =
        library.corrections.iter().chain(&newer).cloned().chain(corrections::read(&stick).unwrap().all).collect();
    assert_eq!(grid_heads(&all).all().len(), 1);
    // Rule C9.
    let count = corrections::read(&stick).unwrap().all.len();
    let wrong = book.correct(&ready(&stick).unwrap(), &library, &[], SONG, tempo(0.5), 3);
    assert!(matches!(wrong, Err(Problem::Stick(_))), "{wrong:?}");
    assert_eq!(corrections::read(&stick).unwrap().all.len(), count);
}

/// A player, or a Mac: a Mac takes everything over, and says its word in the library.
enum Who {
    Player(Notebook),
    Mac { device: u32, known: Vec<Correction> },
}

impl Who {
    /// Puts the stick in, corrects the song, and takes it out.
    fn correct(&mut self, stick: &Path, number: u64, what: What) {
        let before = read(stick).map(|read| read.library).unwrap_or_default();
        let on_stick = corrections::read(stick).unwrap().all;
        match self {
            Who::Player(book) => {
                book.correct(&ready(stick).unwrap(), &before, &on_stick, SONG, what, 3).unwrap();
            }
            Who::Mac { device, known } => {
                // Rule N2.
                known.extend(before.corrections.iter().chain(&on_stick).cloned());
                let count = known.iter().map(|one| one.stamp.count).max().unwrap_or(0) + 1;
                let old = settle(&*known).remove(&(SONG, Field::Grid));
                let replaces = old.map(|heads| heads.stamps()).unwrap_or_default();
                known.push(Correction { replaces, ..said(SONG, what, count, *device) });
                // The heads, and each one that is on the way from a head down to something that is still on the stick.
                // Without those, an old correction on the stick would look as if nobody had replaced it.
                let mut list: Vec<Correction> =
                    settle(&*known).into_values().flat_map(|heads| heads.all().to_vec()).collect();
                let needed = known.iter().filter(|one| on_stick.iter().any(|old| replaces_it(known, one.stamp, old)));
                list.extend(needed.cloned());
                publish(stick, &Library { stick: 1, number, corrections: list, ..Library::default() }).unwrap();
                // Rule N3: only what the library before had already, itself or one that replaces it, also in steps.
                let had = |old: &Correction| {
                    before.corrections.iter().any(|one| one.stamp == old.stamp || replaces_it(known, one.stamp, old))
                };
                let safe: Vec<_> = on_stick.iter().filter(|old| had(old)).cloned().collect();
                for one in &on_stick {
                    clear(stick, one.stamp.by, &safe).unwrap();
                }
            }
        }
    }
}

/// Whether the correction with this stamp replaces the old one, directly or in several steps.
fn replaces_it(known: &[Correction], new: Stamp, old: &Correction) -> bool {
    let direct = known.iter().find(|one| one.stamp == new).map(|one| &one.replaces[..]).unwrap_or_default();
    direct.iter().any(|&next| next == old.stamp || replaces_it(known, next, old))
}

fn everything(stick: &Path) -> Vec<Correction> {
    let mut all = read(stick).map(|read| read.library.corrections).unwrap_or_default();
    all.extend(corrections::read(stick).unwrap().all);
    all
}

fn orders(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![vec![]];
    }
    let with = |order: Vec<usize>| (0..count).map(move |at| [&order[..at], &[count - 1], &order[at..]].concat());
    orders(count - 1).into_iter().flat_map(with).collect()
}

/// Rules C6 and C7: two players and two Macs correct the same song, in each of the 24 orders, twice around.
#[test]
fn two_players_and_two_macs_in_every_order() {
    let all = orders(4);
    assert_eq!(all.len(), 24);
    for order in all {
        let own = [Folder::new("notebook"), Folder::new("notebook")];
        let mut who = [
            Who::Player(Notebook::open(&own[0]).unwrap()),
            Who::Player(Notebook::open(&own[1]).unwrap()),
            Who::Mac { device: 1, known: vec![] },
            Who::Mac { device: 2, known: vec![] },
        ];
        // One stick goes around. Each one sees the word of the one before, so the last word counts, and all agree.
        let stick = Folder::new("around");
        for (step, &i) in order.iter().chain(&order).enumerate() {
            let what = tempo(100.0 + step as f64);
            who[i].correct(&stick, step as u64 + 1, what);
            let heads = grid_heads(&everything(&stick));
            assert_eq!((heads.first().what, heads.disagree()), (what, false), "{order:?}, step {step}");
        }
        // Now with two sticks. The first two in the order don't know of the last two.
        let sticks = [Folder::new("one"), Folder::new("two")];
        for (step, &i) in order.iter().enumerate() {
            who[i].correct(&sticks[step / 2], 1 + step as u64, tempo(130.0 + step as f64));
        }
        let (a, b) = (everything(&sticks[0]), everything(&sticks[1]));
        let heads = grid_heads(&[a.clone(), b.clone()].concat());
        assert_eq!(heads, grid_heads(&[b.clone(), a.clone(), b.clone()].concat()), "{order:?}");
        // Each stick alone agrees. Together they say 131 and 133, except when a Mac knew more from before.
        assert!(!grid_heads(&a).disagree() && !grid_heads(&b).disagree(), "{order:?}");
        assert!(heads.disagree(), "{order:?}: {heads:?}");
        let best = heads.all().iter().map(|one| one.stamp).max().unwrap();
        assert_eq!(heads.first().stamp, best);
        // The owner chooses on a player that sees both. That ends it, wherever it is seen.
        for one in a.iter().chain(&b) {
            add(&sticks[0], one).unwrap();
        }
        let own = Folder::new("notebook");
        let mut book = Notebook::open(&own).unwrap();
        let choice =
            book.correct(&ready(&sticks[0]).unwrap(), &Library::default(), &[], SONG, tempo(131.0), 3).unwrap();
        assert_eq!(grid_heads(&[b, vec![choice.clone()], a].concat()).all(), [choice]);
    }
}

/// The program that gets killed. It does nothing in a normal run of the tests.
#[test]
fn child() {
    let Ok(stick) = std::env::var("BOOK_STICK") else { return };
    println!("\n@go");
    let mut book = Notebook::open(Path::new(&std::env::var("BOOK_OWN").unwrap())).unwrap();
    loop {
        let what = tempo(100.0 + std::process::id() as f64 % 700.0);
        let new = book.correct(&ready(Path::new(&stick)).unwrap(), &Library::default(), &[], SONG, what, 3).unwrap();
        println!("@ok {} {}", new.stamp.by.0, new.stamp.count);
    }
}

/// Rule C5: killed at any moment, no count is used twice, and nothing that was `Ok` is lost.
#[test]
fn a_killed_player_never_uses_a_count_twice() {
    let own = Folder::new("notebook");
    let mut rng = Rng(seeds(500, 1).start);
    let mut used = std::collections::BTreeSet::new();
    let mut unsure = 0;
    for round in 0..rounds(40, 400) {
        // Another stick each time, so only the notebook can know the largest count.
        let stick = Folder::new("stick");
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "child", "--nocapture"]).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = child.env("BOOK_STICK", &*stick).env("BOOK_OWN", &*own).spawn().unwrap();
        let mut said = BufReader::new(child.stdout.take().unwrap());
        let mut text = String::new();
        while !text.contains("@go") {
            assert!(said.read_line(&mut text).unwrap() > 0, "the child never began: {text}");
        }
        std::thread::sleep(Duration::from_micros(rng.below(100_000) as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        said.read_to_string(&mut text).unwrap();
        let there = corrections::read(&stick).unwrap();
        assert_eq!(there.damaged, 0);
        let ok = text.lines().filter_map(|line| line.split_once("@ok ")).count();
        assert!((ok..=ok + 1).contains(&there.all.len()), "round {round}: {ok} were Ok");
        unsure += usize::from(there.all.len() > ok);
        for one in there.all {
            assert!(used.insert(one.stamp), "round {round}: {:?} was used twice", one.stamp);
        }
    }
    let devices: std::collections::BTreeSet<Device> = used.iter().map(|stamp| stamp.by).collect();
    assert!(devices.len() == 1 && used.len() > 20, "{} corrections, {devices:?}", used.len());
    println!("{} corrections, {unsure} times killed after the correction was there", used.len());
}

/// Gives the start of one of our files another version, with a right checksum. `end` is where the start ends.
fn with_version(bytes: &[u8], version: u32) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[8..12].copy_from_slice(&version.to_le_bytes());
    let sum = blake3::hash(&bytes[..60]);
    bytes[60..68].copy_from_slice(&sum.as_bytes()[..8]);
    bytes
}

fn is_newer<T: std::fmt::Debug>(done: Result<T, Problem>) -> bool {
    matches!(&done, Err(Problem::Stick(text)) if text.contains("written by a newer version"))
}

/// A stick of a newer version is never written over, whichever of its files we see first.
#[test]
fn a_library_of_a_newer_version() {
    let mut rng = Rng(600);
    let stick = Folder::new("newer");
    (1..4).for_each(|number| publish(&stick, &library(&mut rng, number, 4)).unwrap());
    let last = read(&stick).unwrap().library;
    for name in ["LIBRARY.1", "LIBRARY.2", "LIBRARY.3", "LIBRARY.NR"] {
        let path = stick.join("DECKS").join(name);
        let whole = fs::read(&path).unwrap();
        // The content of a newer version is unknown. Here it is even cut.
        let newer = with_version(&whole, 3);
        fs::write(&path, &newer[..newer.len().min(80)]).unwrap();
        let before = files(&stick);
        assert!(is_newer(read(&stick)), "{name}");
        assert!(is_newer(publish(&stick, &last)), "{name}");
        let load =
            decks_store::Load { library: last.clone(), files: vec![], wave: &|_| None, still: &|_, _| true, last: 0 };
        let stop = std::sync::atomic::AtomicBool::new(false);
        assert!(is_newer(decks_store::fill(&ready(&stick).unwrap(), &load, &stop, &mut |_| {})), "{name}");
        assert!(files(&stick) == before, "{name}: something was written");
        // A changed byte in the version is damage, and no newer version.
        let mut damaged = whole.clone();
        damaged[8] ^= 1;
        fs::write(&path, damaged).unwrap();
        assert!(read(&stick).is_ok(), "{name}");
        fs::write(&path, whole).unwrap();
    }
    assert_eq!(read(&stick).unwrap().library, last);
}

#[test]
fn corrections_of_a_newer_version() {
    let stick = Folder::new("newer");
    let (one, two) = (said(SONG, tempo(100.0), 1, 1), said(SONG, tempo(101.0), 2, 2));
    add(&stick, &one).unwrap();
    add(&stick, &two).unwrap();
    for ending in ["C1", "C2", "C3"] {
        let path = stick.join(format!("DECKS/00000001.{ending}"));
        let whole = fs::read(&path).unwrap();
        fs::write(&path, with_version(&whole, 3)).unwrap();
        let before = files(&stick);
        assert!(is_newer(corrections::read(&stick)));
        assert!(is_newer(add(&stick, &said(SONG, tempo(103.0), 3, 1))));
        assert!(is_newer(clear(&stick, Device(1), std::slice::from_ref(&one))));
        assert!(files(&stick) == before, "{ending}: something was written");
        // Another device can go on with its own files.
        add(&stick, &two).unwrap();
        fs::write(&path, whole).unwrap();
    }
}

/// Rule S8 for corrections: a file that is far too long doesn't fill the memory, and doesn't take minutes.
#[test]
fn a_giant_file_of_corrections() {
    let stick = Folder::new("giant");
    let one = said(SONG, tempo(100.0), 1, 1);
    add(&stick, &one).unwrap();
    for filler in [0, 0x22] {
        let mut bytes = fs::read(stick.join("DECKS/00000001.C1")).unwrap();
        bytes.resize(20 << 20, filler);
        // Lengths that could be right, all over the file.
        bytes[1000..].as_chunks_mut::<2>().0.iter_mut().for_each(|two| two.copy_from_slice(&[filler + 34, 0]));
        fs::write(stick.join("DECKS/00000001.C1"), bytes).unwrap();
        let begin = std::time::Instant::now();
        let read = corrections::read(&stick).unwrap();
        assert_eq!((read.all, read.damaged), (vec![one.clone()], 0));
        assert!(begin.elapsed() < Duration::from_secs(20), "{:?}", begin.elapsed());
    }
}

/// Another program that begins just when a player ends has its files open for a moment. That must not keep the lock.
#[test]
fn a_new_program_doesnt_keep_the_notebook() {
    let own = Folder::new("notebook");
    std::thread::scope(|scope| {
        let others = scope.spawn(|| {
            for _ in 0..200 {
                assert!(std::process::Command::new("true").status().unwrap().success());
            }
        });
        while !others.is_finished() {
            drop(Notebook::open(&own).unwrap());
        }
    });
}
