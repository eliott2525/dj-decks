//! Rule 38 of `../../SPEC.md`: all ways to search give the same answer as the plain rules, written down again here.

use library_store::{Ask, Hits, Sort, made_up, searches, words};
use library_types::{Key, Library, Shown};
use std::cmp::Ordering;
use std::path::Path;

/// Rules 35 to 37 as directly as possible, without a thought for speed.
fn plain(library: &Library, shown: &[Shown], ask: &Ask) -> Hits {
    let asked = words(&ask.words);
    let mut songs: Vec<u32> = (0..library.songs.len() as u32)
        .filter(|&i| {
            let (song, shown) = (&library.songs[i as usize], &shown[i as usize]);
            let has: Vec<String> =
                [&song.title, &song.artist, &song.album].into_iter().flat_map(|t| words(t)).collect();
            asked.iter().all(|word| has.iter().any(|has| has.starts_with(word.as_str())))
                && ask.bpm.is_none_or(|(low, high)| shown.grid.is_some_and(|g| (low..=high).contains(&g.bpm)))
                && ask.goes_with.is_none_or(|key| shown.key.is_some_and(|other| key.goes_with(other)))
        })
        .collect();
    let text = |text: &str| {
        let text = words(text).join(" ");
        (text.is_empty(), text)
    };
    let names = |i: u32| (text(&library.songs[i as usize].artist), text(&library.songs[i as usize].title), i);
    let bpm = |i: u32| shown[i as usize].grid.map_or(f64::INFINITY, |grid| grid.bpm);
    songs.sort_by(|&a, &b| {
        let first = match ask.sort {
            Sort::Artist => Ordering::Equal,
            Sort::Title => names(a).1.cmp(&names(b).1),
            Sort::Bpm => bpm(a).total_cmp(&bpm(b)),
            Sort::Added => library.songs[b as usize].added.cmp(&library.songs[a as usize].added),
        };
        first.then_with(|| names(a).cmp(&names(b)))
    });
    let total = songs.len();
    Hits { songs: songs.into_iter().skip(ask.skip).take(ask.limit).collect(), total }
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % end.max(1) as u64) as usize
    }
}

fn question(dice: &mut Dice, library: &Library) -> Ask {
    let mut text = String::new();
    for _ in 0..dice.below(4) {
        // The start of a word from somewhere in the library, sometimes from another song, sometimes with a wrong letter.
        let song = &library.songs[dice.below(library.songs.len())];
        let from = [&song.title, &song.artist, &song.album][dice.below(3)];
        let words: Vec<&str> = from.split(' ').collect();
        let word: Vec<char> = words[dice.below(words.len())].chars().collect();
        text.extend(&word[..dice.below(word.len() + 1)]);
        text += ["", " ", " ", "  ", "q", "-", "'", "%", "\"", "*"][dice.below(10)];
    }
    let low = 70.0 + dice.below(90) as f64;
    Ask {
        words: text,
        bpm: (dice.below(3) == 0).then_some((low, low + dice.below(20) as f64 / 2.0)),
        goes_with: (dice.below(4) == 0).then(|| Key::new(dice.below(12) as u8, dice.below(2) == 0)),
        sort: [Sort::Artist, Sort::Title, Sort::Bpm, Sort::Added][dice.below(4)],
        skip: [0, 0, 1, 7, 1000, usize::MAX][dice.below(6)],
        limit: [0, 1, 20, 50, usize::MAX][dice.below(5)],
    }
}

#[test]
fn all_ways_give_the_same_answer() {
    for (seed, songs) in [(1, 0), (2, 1), (3, 40), (4, 300), (5, 300), (6, 2_000)] {
        let library = made_up::library(seed, songs);
        let shown = library.shown(&[]);
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("search {seed}"));
        std::fs::create_dir_all(&folder).unwrap();
        let ways = searches(&library, &shown, &folder).unwrap();
        assert_eq!(ways.iter().map(|way| way.name()).collect::<Vec<_>>(), ["memory", "fts5", "like"]);
        let mut dice = Dice(seed);
        let (mut some, mut none) = (0, 0);
        for _ in 0..if songs > 1_000 { 300 } else { 1_500 } {
            let ask = if songs == 0 { Ask { limit: 9, ..Ask::default() } } else { question(&mut dice, &library) };
            let wanted = plain(&library, &shown, &ask);
            *(if wanted.total > 0 { &mut some } else { &mut none }) += 1;
            for way in &ways {
                assert_eq!(way.find(&ask).as_ref(), Ok(&wanted), "{}, seed {seed}: {ask:?}", way.name());
            }
        }
        assert!(songs < 40 || some > 100 && none > 100, "{some} {none}");
    }
}

#[test]
fn a_very_long_question() {
    let mut library = made_up::library(9, 50);
    let long: Vec<String> = (0..3_000).map(|i| format!("w{i}x")).collect();
    library.songs[7].title = long.join(" ");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("search long");
    std::fs::create_dir_all(&folder).unwrap();
    let ask = Ask { words: long.join(" "), limit: 10, ..Ask::default() };
    for way in searches(&library, &library.shown(&[]), &folder).unwrap() {
        assert_eq!(way.find(&ask), Ok(Hits { songs: vec![7], total: 1 }), "{}", way.name());
    }
}

#[test]
fn the_memory_way_goes_on_without_the_stick() {
    let library = made_up::library(9, 50);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("search gone");
    std::fs::create_dir_all(&folder).unwrap();
    let ways = searches(&library, &library.shown(&[]), &folder).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(ways[0].find(&Ask { limit: 100, ..Ask::default() }).unwrap().total, 50);
}
