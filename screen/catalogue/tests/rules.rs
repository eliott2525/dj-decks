//! The rules of `../../SPEC.md` where the prototype says nothing: names that are missing, other alphabets, many songs.

use deck_catalogue::{By, Catalogue, Group, Key, Playlist, Song, SongId, What};
use std::time::{Duration, Instant};

fn song(title: &str, artist: &str, bpm: f64, key: &str) -> Song {
    Song { title: title.into(), artist: artist.into(), bpm: Some(bpm), key: Key::parse(key), ..Song::default() }
}

fn words(all: &Catalogue, group: Group) -> Vec<&str> {
    all.names(group).iter().map(|name| name.words.as_str()).collect()
}

fn titles(all: &Catalogue, songs: &[SongId]) -> Vec<String> {
    songs.iter().map(|id| all.song(*id).unwrap().title.clone()).collect()
}

#[test]
fn what_nobody_knows_comes_last_in_both_directions() {
    let songs = vec![
        song("A", "The Zebra", 0.0, ""),
        song("B", "", 128.0, "8A"),
        song("C", "Älg", f64::NAN, "1B"),
        song("D", "zebu", 120.0, ""),
        song("E", "  ", 124.0, "1A"),
    ];
    let all = Catalogue::new(songs, vec![]);
    let list = |by, down| titles(&all, &all.list(What::All, Some(by), down)).concat();
    assert_eq!([list(By::Bpm, false), list(By::Bpm, true)], ["DEBCA", "BEDCA"]);
    assert_eq!([list(By::Key, false), list(By::Key, true)], ["ECBAD", "BCEAD"]);
    assert_eq!([list(By::Artist, false), list(By::Artist, true)], ["CADBE", "DACBE"]);
    assert_eq!(words(&all, Group::Artist), ["Älg", "The Zebra", "zebu", "No artist"]);
    assert_eq!(words(&all, Group::Bpm), ["120", "124", "128"]);
    assert_eq!(words(&all, Group::Key), ["1A", "1B", "8A"]);
    assert_eq!(all.letter(0, By::Artist, 0), "Z");
    for by in [By::Bpm, By::Key, By::Added] {
        assert_eq!(all.letter(0, by, 0), "–");
    }
}

#[test]
fn a_bpm_is_behind_the_number_that_is_shown() {
    let bpms = [128.0, 127.97, 128.5, 127.94, 128.96, 9.99];
    let all = Catalogue::new(bpms.iter().map(|bpm| song("x", "y", *bpm, "8A")).collect(), vec![]);
    assert_eq!(words(&all, Group::Bpm), ["10", "127", "128", "129"]);
    assert_eq!(all.list(What::Behind { group: Group::Bpm, name: 2 }, None, false).len(), 3);
    assert_eq!(all.list(What::Found("128"), None, false).len(), 3);
}

#[test]
fn a_playlist_keeps_the_order_of_the_owner() {
    let songs = ["b", "a", "c"].map(|title| song(title, "", 120.0, "8A")).to_vec();
    let lists = [("Late", vec![2, 0, 9, 2, 1]), ("Empty", vec![])];
    let lists = lists.map(|(name, songs)| Playlist { name: name.into(), songs }).to_vec();
    let all = Catalogue::new(songs, lists);
    assert_eq!(words(&all, Group::Playlist), ["Late", "Empty"]);
    assert_eq!(all.names(Group::Playlist)[0].many, 4);
    let late = What::Behind { group: Group::Playlist, name: 0 };
    assert_eq!(all.list(late, None, false), [2, 0, 2, 1]);
    assert_eq!(all.list(late, None, true), [1, 2, 0, 2]);
    assert_eq!(all.list(late, Some(By::Title), false), [1, 0, 2, 2]);
    assert_eq!(all.list(What::These(&[2, 7, 0]), None, false), [2, 0]);
    assert!(all.list(What::Behind { group: Group::Playlist, name: 5 }, None, false).is_empty());
}

#[test]
fn artists_that_differ_in_capitals_are_one() {
    let songs = ["Mø", "Mo", "MO", "Mo", " mo "].map(|artist| song("x", artist, 120.0, "8A")).to_vec();
    let all = Catalogue::new(songs, vec![]);
    assert_eq!(
        all.names(Group::Artist).iter().map(|name| (name.words.as_str(), name.many)).collect::<Vec<_>>(),
        [("Mo", 4), ("Mø", 1)]
    );
}

#[test]
fn a_text_with_the_in_front_is_the_beginning_of_a_title() {
    let songs = ["Under the Crown", "The Crown", "Tide", "Crown 2"].map(|title| song(title, "", 120.0, "8A")).to_vec();
    let all = Catalogue::new(songs, vec![]);
    let find = |typed| titles(&all, &all.list(What::Found(typed), None, false));
    assert_eq!(find("the c"), ["The Crown", "Under the Crown"]);
    assert_eq!(find("t"), ["Tide", "The Crown", "Under the Crown"]);
    assert_eq!(find("crown"), ["The Crown", "Crown 2", "Under the Crown"]);
}

#[test]
fn other_alphabets_can_be_sorted_and_dont_light_a_key() {
    let songs = ["Ночной поезд", "夜のドライブ", "Zulu", "???", "Don't", "Été 9"];
    let all = Catalogue::new(songs.map(|title| song(title, "", 120.0, "8A")).to_vec(), vec![]);
    let order = titles(&all, &all.list(What::All, None, false));
    assert_eq!(order, ["???", "Don't", "Été 9", "Zulu", "Ночной поезд", "夜のドライブ"]);
    let letters: Vec<String> = (0..6).map(|id| all.letter(id, By::Title, 0)).collect();
    assert_eq!(letters, ["Н", "夜", "Z", "0-9", "D", "E"]);
    assert_eq!(all.next("").letters, ['1', '9', 'd', 'e', 'z']);
    assert_eq!(titles(&all, &all.list(What::Found("DONT"), None, false)), ["Don't"]);
    assert_eq!(all.next("don").letters, ['t']);
}

#[test]
fn nothing_finds_nothing() {
    for all in [Catalogue::default(), Catalogue::new(vec![Song::default(), song("A", "B", 1.0, "8A")], vec![])] {
        assert!(all.list(What::Found(""), None, false).is_empty());
        assert!(all.list(What::Found(" ?"), Some(By::Bpm), true).is_empty());
        assert!(all.list(What::Matching { key: None, bpm: 120.0 }, None, false).is_empty());
        for bpm in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            assert!(all.list(What::Matching { key: Key::parse("8A"), bpm }, None, false).is_empty());
        }
        assert!(!all.next("").space && all.next("zz").letters.is_empty());
        assert_eq!((all.song(99), all.letter(99, By::Title, 0)), (None, String::new()));
    }
}

#[test]
fn added_says_how_long_ago() {
    let days = |added| Song { title: "x".into(), added: Some(added), ..Song::default() };
    let all = Catalogue::new([993, 992, 970, 969, 635, 634, 2000].map(days).to_vec(), vec![]);
    let letters: Vec<String> = (0..7).map(|id| all.letter(id, By::Added, 1000)).collect();
    assert_eq!(letters, ["This week", "This month", "This month", "This year", "This year", "Older", "This week"]);
    assert_eq!(all.list(What::All, Some(By::Added), false), [6, 0, 1, 2, 3, 4, 5]);
}

#[test]
fn it_is_fast_with_50_000_songs() {
    let library = decks_store::made_up::library(5, 50_000);
    let songs = library.songs.iter().map(|song| Song {
        title: song.title.clone(),
        artist: song.artist.clone(),
        bpm: song.found_grid.map(|grid| grid.bpm),
        key: song.found_key,
        added: Some(song.added),
        ..Song::default()
    });
    let songs: Vec<Song> = songs.collect();
    let lists = library.playlists.into_iter().map(|list| Playlist { name: list.name, songs: list.songs }).collect();
    let begun = Instant::now();
    let all = Catalogue::new(songs, lists);
    let made = begun.elapsed();
    let mut slowest = (Duration::ZERO, String::new());
    // The second time counts: another program can take the processor away for a moment.
    let mut time = |name: String, work: &dyn Fn()| {
        let took = (0..3).map(|_| {
            let begun = Instant::now();
            work();
            begun.elapsed()
        });
        slowest = slowest.clone().max((took.min().unwrap(), name));
    };
    for typed in
        ["", "a", "t", "th", "the", "the l", "1", "12", "128", "m o", "a a a", "s t r", "original mix a", "zz", "o m "]
    {
        time(format!("find {typed}"), &|| assert!(all.list(What::Found(typed), None, false).len() <= 50_000));
        time(format!("next {typed}"), &|| assert!(all.next(typed).letters.len() <= 36));
    }
    let key = Key::parse("8A");
    for by in [By::Title, By::Artist, By::Bpm, By::Key, By::Added] {
        for what in [What::All, What::Matching { key, bpm: 125.0 }, What::Behind { group: Group::Playlist, name: 0 }] {
            time(format!("list {by:?} {what:?}"), &|| assert!(!all.list(what, Some(by), true).is_empty()));
        }
    }
    println!("made in {made:?}, slowest: {slowest:?}");
    assert!(made < Duration::from_secs(3) && slowest.0 < Duration::from_millis(50), "{made:?} {slowest:?}");
}
