//! Measures the ways to store and the ways to search, on a made-up library. Only on Linux, and only on a quiet
//! computer:
//!
//!     cargo run --release -p library-store --example timings -- [songs] [folder]
//!
//! Each part runs in a process of its own, so that one doesn't warm up or fill the memory for another. "Read" and
//! "written" are the bytes that the program asked the system for. The files are in the memory of the computer already,
//! so no time here is the time of a real stick.

use library_store::search::{Kind, Memory, Sqlite};
use library_store::{Ask, Search, Sort, made_up, shelves, words};
use library_types::{Key, Library};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const WAYS: [&str; 3] = ["memory", "fts5", "like"];

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let songs = arguments.first().and_then(|songs| songs.parse().ok()).unwrap_or(50_000);
    let folder = PathBuf::from(arguments.get(1).map_or("target/timings", String::as_str));
    if let Some(part) = arguments.get(2) {
        let way = arguments.get(3).map_or("", String::as_str);
        match part.as_str() {
            "store" => store(songs, &folder, way),
            "start" => start(songs, &folder, way),
            _ => search(songs, &folder, way),
        }
        return;
    }

    let line = |file: &str, name: &str| {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines().find(|line| line.starts_with(name)).unwrap_or("?").to_string()
    };
    println!("{songs} songs, {}, load {}", line("/proc/cpuinfo", "model name"), line("/proc/loadavg", ""));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let again = |part: &str, way: &str| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        assert!(command.arg(songs.to_string()).arg(&folder).args([part, way]).status().unwrap().success());
    };
    println!("\nStoring: middle of 5 days");
    shelves().iter().for_each(|shelf| again("store", shelf.name()));
    println!("\nMaking and using the files for the search");
    WAYS.iter().for_each(|way| again("search", way));
    println!("\nFrom an empty start to the first answer");
    ["own-copies", "sqlite-copies", "fts5", "like"].iter().for_each(|way| again("start", way));
    println!("\nLoad at the end: {}", line("/proc/loadavg", ""));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Bytes and calls that this process has read and written so far.
#[derive(Clone, Copy)]
struct Counts([u64; 4]);

impl Counts {
    fn now() -> Counts {
        let text = std::fs::read_to_string("/proc/self/io").unwrap();
        let number = |name| {
            let line = text.lines().find_map(|line| line.strip_prefix(name)).unwrap();
            line.trim().parse().unwrap()
        };
        Counts(["rchar:", "syscr:", "wchar:", "syscw:"].map(number))
    }

    fn since(self) -> [u64; 4] {
        // Looking costs a few reads itself.
        let (own, now) = (Counts::now(), Counts::now());
        std::array::from_fn(|i| (own.0[i] - self.0[i]).saturating_sub(now.0[i] - own.0[i]))
    }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

/// The memory that this process takes now.
fn memory() -> f64 {
    let text = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = text.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap();
    line.trim().trim_end_matches(" kB").parse::<f64>().unwrap() / 1000.0
}

fn stick(folder: &Path, way: &str) -> PathBuf {
    folder.join(format!("stick-{way}"))
}

fn store(songs: usize, folder: &Path, way: &str) {
    let shelf = shelves().into_iter().find(|shelf| shelf.name() == way).unwrap();
    let stick = stick(folder, way);
    std::fs::create_dir_all(&stick).unwrap();
    let mut library = made_up::library(1, songs);
    let publish = |library: &Library| {
        let (counts, begin) = (Counts::now(), Instant::now());
        shelf.publish(&stick, library).unwrap();
        let time = ms(begin.elapsed());
        let [read, _, written, writes] = counts.since();
        (time, mb(read), mb(written), writes)
    };
    let first = publish(&library);
    let days: Vec<_> = (0..5)
        .map(|day| {
            library = made_up::next_day(&library, day);
            publish(&library)
        })
        .collect();
    let day = |of: fn(&(f64, f64, f64, u64)) -> f64| middle(days.iter().map(of).collect());
    let begin = Instant::now();
    assert_eq!(shelf.read(&stick).unwrap().library, library);
    let read = ms(begin.elapsed());
    let files = std::fs::read_dir(stick.join("DECKS")).unwrap();
    let mut sizes: Vec<String> =
        files.map(|file| format!("{:.1}", mb(file.unwrap().metadata().unwrap().len()))).collect();
    sizes.sort();
    println!(
        "{way:<15} first: {:.0} ms, {:.1} MB in {} writes | day: {:.0} ms, {:.2} MB in {} writes, {:.1} MB read | read: {read:.0} ms | files: {} MB",
        first.0,
        first.2,
        first.3,
        day(|d| d.0),
        day(|d| d.2),
        day(|d| d.3 as f64),
        day(|d| d.1),
        sizes.join(" + "),
    );
}

fn make(library: &Library, folder: &Path, way: &str) -> Box<dyn Search> {
    let shown = library.shown(&[]);
    match way {
        "memory" => {
            let memory = Memory::new(library, &shown).unwrap();
            println!("memory: {:.1} MB, counted exactly", mb(memory.size() as u64));
            Box::new(memory)
        }
        "fts5" => Box::new(Sqlite::make(library, &shown, &folder.join("fts5.db"), Kind::Fts).unwrap()),
        _ => Box::new(Sqlite::make(library, &shown, &folder.join("like.db"), Kind::Like).unwrap()),
    }
}

/// Opens what [`make`] left.
fn open(folder: &Path, way: &str) -> Sqlite {
    let kind = if way == "fts5" { Kind::Fts } else { Kind::Like };
    Sqlite::open(&folder.join(format!("{way}.db")), kind).unwrap()
}

fn start(songs: usize, folder: &Path, way: &str) {
    let first = Ask { words: "d".into(), limit: 50, ..Ask::default() };
    let before = memory();
    let (counts, begin) = (Counts::now(), Instant::now());
    let mut steps = String::new();
    let mut kept = None;
    let way_to_search: Box<dyn Search> = if WAYS.contains(&way) {
        Box::new(open(folder, way))
    } else {
        let shelf = shelves().into_iter().find(|shelf| shelf.name() == way).unwrap();
        let library = shelf.read(&stick(folder, way)).unwrap().library;
        let read = ms(begin.elapsed());
        let memory = Memory::new(&library, &library.shown(&[])).unwrap();
        steps = format!(" (reading and checking {read:.0} ms, preparing {:.0} ms)", ms(begin.elapsed()) - read);
        // The player needs the library itself too, to show the songs.
        kept = Some(library);
        Box::new(memory)
    };
    let hits = way_to_search.find(&first).unwrap();
    let time = ms(begin.elapsed());
    let [read, reads, ..] = counts.since();
    assert!(hits.total > songs / 1000);
    let library = made_up::library(1, 100);
    typed(&library, 30).iter().flatten().for_each(|ask| drop(way_to_search.find(ask).unwrap()));
    println!(
        "{way:<15} {time:.0} ms{steps}, {:.2} MB in {reads} reads. Calculated: {:.2} s at 25 MB/s, {:.2} s at 100 MB/s. Memory +{:.0} MB after 30 searches{}",
        mb(read),
        mb(read) / 25.0,
        mb(read) / 100.0,
        memory() - before,
        if kept.is_some() { ", with the library" } else { ", without the library" },
    );
}

/// What people type, letter by letter. The same list each time.
fn typed(library: &Library, count: usize) -> Vec<Vec<Ask>> {
    let mut state = 1_u64;
    let mut below = |end: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % end as u64) as usize
    };
    (0..count)
        .map(|number| {
            let song = &library.songs[below(library.songs.len())];
            let (artist, title) = (words(&song.artist), words(&song.title));
            let start = |words: &[String], most: usize| words.iter().take(most).cloned().collect::<Vec<_>>().join(" ");
            let text = match below(20) {
                0..8 => start(&artist, 2),
                8..13 => start(&title, 3),
                13..17 => format!("{} {}", start(&title, 1), start(&artist, 1)),
                17..19 => format!("{}xqz", start(&artist, 1)),
                _ => start(&title, 1).chars().take(1).collect(),
            };
            let low = 118.0 + below(10) as f64;
            let ask = Ask {
                words: String::new(),
                bpm: (below(4) == 0).then_some((low, low + 4.0)),
                goes_with: (below(5) == 0).then(|| Key::new(below(12) as u8, true)),
                sort: [Sort::Artist, Sort::Title, Sort::Bpm, Sort::Added][number % 4],
                skip: 0,
                limit: 50,
            };
            let wrong = if below(5) == 0 { below(6) } else { usize::MAX };
            // The empty question comes first: the list before anything is typed.
            let mut asks = vec![ask.clone()];
            let mut now = String::new();
            for (place, letter) in text.chars().take(14).enumerate() {
                if place == wrong {
                    // A wrong letter, and away with it.
                    asks.push(Ask { words: format!("{now}k"), ..ask.clone() });
                    asks.push(Ask { words: now.clone(), ..ask.clone() });
                }
                now.push(letter);
                asks.push(Ask { words: now.clone(), ..ask.clone() });
            }
            asks
        })
        .collect()
}

fn search(songs: usize, folder: &Path, way: &str) {
    let library = made_up::library(1, songs);
    let begin = Instant::now();
    let made = make(&library, folder, way);
    let preparing = ms(begin.elapsed());
    let size = std::fs::metadata(folder.join(format!("{way}.db"))).map_or(0, |data| data.len());
    println!("{way}: made in {preparing:.0} ms, file {:.1} MB", mb(size));

    let searches = typed(&library, 1_000);
    let mut times: Vec<(f64, &Ask)> = Vec::new();
    let begin = Instant::now();
    let mut done = 0;
    for asks in &searches {
        for ask in asks {
            let begin = Instant::now();
            std::hint::black_box(made.find(ask).unwrap());
            times.push((ms(begin.elapsed()), ask));
        }
        done += 1;
        // The slow ways only do the first part of the same list.
        if begin.elapsed() > Duration::from_secs(9) {
            break;
        }
    }
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |part: usize| times[(times.len() - 1) * part / 1000].0;
    println!(
        "{way}: {} letters in {done} searches: middle {:.2} ms, 99 of 100 {:.2} ms, 999 of 1000 {:.2} ms, slowest {:.2} ms",
        times.len(),
        at(500),
        at(990),
        at(999),
        at(1000),
    );
    for (time, ask) in times.iter().rev().take(3) {
        println!("    {time:.2} ms: {:?} {:?} {:?} {:?}", ask.words, ask.bpm, ask.goes_with, ask.sort);
    }
}
