//! Measures the library and the search with made-up songs. Only on Linux, and only on a quiet computer:
//!
//!     cargo run --release -p decks-store --example timings -- [songs] [folder]
//!
//! The files are in the memory of the computer already, so no time here is the time of a real stick.

use decks_store::search::{Ask, Memory, Sort};
use decks_store::{Ready, made_up, publish, read, words};
use decks_types::{Key, Library};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

/// The memory that this process takes now, in MB.
fn memory() -> f64 {
    let text = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = text.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap();
    line.trim().trim_end_matches(" kB").parse::<f64>().unwrap() / 1000.0
}

/// From nothing to the first search.
fn start(folder: &Path) {
    let before = memory();
    let begin = Instant::now();
    let library = read(folder).unwrap().library;
    let done = ms(begin);
    let begin = Instant::now();
    let search = Memory::new(&library, &library.shown(&[])).unwrap();
    println!(
        "new process: read and check {done:.0} ms, search ready {:.0} ms, {:.1} MB for the search, {:.0} MB in all",
        ms(begin),
        search.size() as f64 / 1e6,
        memory() - before,
    );
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [part, folder] = &arguments[..]
        && part == "start"
    {
        return start(folder.as_ref());
    }
    let songs = arguments.first().and_then(|songs| songs.parse().ok()).unwrap_or(50_000);
    let folder = arguments.get(1).map_or_else(|| std::env::temp_dir().join("store timings"), PathBuf::from);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    println!("{songs} songs, load {}", load().trim());

    let stick = Ready::test_folder(&folder).unwrap();
    let mut days = vec![made_up::library(1, songs)];
    (0..5).for_each(|day| days.push(made_up::next_day(&days[days.len() - 1], day)));
    let times = days.iter().map(|library| {
        let begin = Instant::now();
        publish(&stick, library).unwrap();
        ms(begin)
    });
    let times: Vec<f64> = times.collect();
    let last = days.pop().unwrap();
    drop(days);
    let size = std::fs::metadata(folder.join("DECKS/LIBRARY.1")).unwrap().len() as f64 / 1e6;
    println!("publish: first {:.0} ms, middle of 5 days {:.0} ms, {size:.1} MB", times[0], middle(times[1..].to_vec()));

    assert!(read(&folder).unwrap().library == last);
    drop(last);

    // As a player does it: in a new process, whose memory is empty.
    for _ in 0..3 {
        let mut start = std::process::Command::new(std::env::current_exe().unwrap());
        assert!(start.args(["start".as_ref(), folder.as_os_str()]).status().unwrap().success());
    }
    let library = read(&folder).unwrap().library;
    let search = Memory::new(&library, &library.shown(&[])).unwrap();

    let asks: Vec<Ask> = typed(&library, 1_000).into_iter().flatten().collect();
    let mut times: Vec<(f64, &Ask)> = Vec::new();
    for ask in &asks {
        let begin = Instant::now();
        std::hint::black_box(search.find(ask));
        times.push((ms(begin), ask));
    }
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |part: usize| times[(times.len() - 1) * part / 1000].0;
    println!(
        "{} letters: middle {:.2} ms, 99 of 100 {:.2} ms, slowest {:.2} ms",
        times.len(),
        at(500),
        at(990),
        at(1000)
    );
    for (time, ask) in times.iter().rev().take(3) {
        println!("    {time:.2} ms: {:?} {:?} {:?} {:?}", ask.words, ask.bpm, ask.goes_with, ask.sort);
    }
    println!("load {}", load().trim());
    let _ = std::fs::remove_dir_all(&folder);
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
                needs_a_look: below(6) == 0,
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
