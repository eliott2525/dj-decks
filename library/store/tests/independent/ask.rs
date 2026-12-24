//! Rules F1 to F4: the search next to a plain loop over all songs.

use crate::common::{PIECES, Rng, key, library, said, seeds, stamps, what};
use decks_store::search::{Ask, Hits, Memory, Sort};
use decks_store::words;
use decks_types::{Correction, Key, Library, Shown, Song};
use std::cmp::Ordering;

/// Rule F1 for the signs that the tests use, without any table of Unicode.
fn own_words(text: &str) -> Vec<String> {
    const WITHOUT_ACCENT: &[(&str, &str)] = &[
        ("àáâãäåāă", "a"),
        ("çćč", "c"),
        ("èéêëēė", "e"),
        ("ìíîïī", "i"),
        ("ñń", "n"),
        ("òóôõöō", "o"),
        ("ùúûüū", "u"),
        ("ýÿ", "y"),
        ("žźż", "z"),
        ("šś", "s"),
        ("ř", "r"),
        ("ğ", "g"),
        ("ß", "ss"),
        ("æ", "ae"),
        ("œ", "oe"),
        ("ø", "o"),
        ("đ", "d"),
        ("ł", "l"),
        ("ı", "i"),
        ("й", "и"),
        ("ё", "е"),
        ("ά", "α"),
        ("ί", "ι"),
    ];
    let mut all = vec![];
    let mut word = String::new();
    for sign in text.chars().flat_map(char::to_lowercase) {
        match sign {
            '\'' | '’' | '\u{300}'..='\u{36f}' => {}
            'ぁ'..='ゖ' | 'ァ'..='ヺ' | '一'..='鿿' => {
                all.extend([std::mem::take(&mut word), sign.to_string()]);
            }
            _ => match WITHOUT_ACCENT.iter().find(|(from, _)| from.contains(sign)) {
                Some((_, to)) => word.push_str(to),
                None if sign.is_alphanumeric() => word.push(sign),
                None => all.push(std::mem::take(&mut word)),
            },
        }
    }
    all.push(word);
    all.retain(|word| !word.is_empty());
    all
}

/// Empty names come after all others.
fn names(a: &str, b: &str) -> Ordering {
    a.is_empty().cmp(&b.is_empty()).then_with(|| a.cmp(b))
}

struct Plain<'a> {
    songs: Vec<(&'a Song, Shown, Vec<String>, String, String)>,
    words: fn(&str) -> Vec<String>,
}

impl<'a> Plain<'a> {
    fn new(library: &'a Library, shown: &[Shown], words: fn(&str) -> Vec<String>) -> Plain<'a> {
        let songs = library.songs.iter().zip(shown).map(|(song, shown)| {
            let (title, artist) = (words(&song.title), words(&song.artist));
            let all = [title.clone(), artist.clone(), words(&song.album)].concat();
            (song, *shown, all, artist.join(" "), title.join(" "))
        });
        Plain { songs: songs.collect(), words }
    }

    fn find(&self, ask: &Ask) -> Hits {
        let asked = (self.words)(&ask.words);
        let mut fit = vec![];
        for (place, (_, shown, all, ..)) in self.songs.iter().enumerate() {
            let found = asked.iter().all(|asked| all.iter().any(|word| word.starts_with(asked.as_str())));
            let bpm = ask.bpm.is_none_or(|(from, to)| shown.grid.is_some_and(|g| from <= g.bpm && g.bpm <= to));
            let key = ask.goes_with.is_none_or(|key| shown.key.is_some_and(|k| key.goes_with(k)));
            let look = shown.beats_doubt || shown.bar_doubt || shown.grid_other_decoder;
            let look = !ask.needs_a_look || look || shown.grid_disagrees || shown.key_disagrees;
            if found && bpm && key && look {
                fit.push(place);
            }
        }
        fit.sort_by(|&a, &b| {
            let ((song_a, shown_a, _, artist_a, title_a), (song_b, shown_b, _, artist_b, title_b)) =
                (&self.songs[a], &self.songs[b]);
            let first = match ask.sort {
                Sort::Artist => Ordering::Equal,
                Sort::Title => names(title_a, title_b),
                Sort::Added => song_b.added.cmp(&song_a.added),
                Sort::Bpm => match (shown_a.grid, shown_b.grid) {
                    (Some(a), Some(b)) => a.bpm.partial_cmp(&b.bpm).unwrap(),
                    (a, b) => a.is_none().cmp(&b.is_none()),
                },
            };
            first.then_with(|| names(artist_a, artist_b)).then_with(|| names(title_a, title_b)).then(a.cmp(&b))
        });
        let total = fit.len();
        Hits { songs: fit.into_iter().skip(ask.skip).take(ask.limit).map(|place| place as u32).collect(), total }
    }
}

fn ask(rng: &mut Rng, library: &Library) -> Ask {
    let mut asked = vec![];
    for _ in 0..*rng.pick(&[0, 1, 1, 1, 2, 2, 3, 6]) {
        let text = if rng.chance(70) && !library.songs.is_empty() {
            let song = rng.pick(&library.songs);
            rng.pick(&[&song.title, &song.artist, &song.album]).to_string()
        } else {
            rng.pick(PIECES).to_string()
        };
        let word = text.split(' ').nth(rng.below(3)).unwrap_or(&text).to_string();
        let long = word.chars().count();
        let cut: String = word.chars().take(if rng.chance(50) { long } else { 1 + rng.below(long) }).collect();
        asked.push(match rng.below(4) {
            0 => cut.to_uppercase(),
            1 => cut.to_lowercase(),
            _ => cut,
        });
    }
    let some = |rng: &mut Rng| *rng.pick(&[0.0, 1.0, 90.0, 120.0, 120.00000000000001, 128.0, 500.0, 1000.0, 1e9]);
    Ask {
        words: asked.join(rng.pick(&[" ", " ", "  ", " - "])),
        bpm: rng.chance(30).then(|| (some(rng), some(rng))),
        goes_with: rng.chance(30).then(|| key(rng)),
        needs_a_look: rng.chance(20),
        sort: *rng.pick(&[Sort::Artist, Sort::Title, Sort::Bpm, Sort::Added]),
        skip: *rng.pick(&[0, 0, 0, 1, 5, 1000]),
        limit: *rng.pick(&[0, 1, 10, 100, 100_000]),
    }
}

/// Corrections that a player made after the library was written.
fn newer(rng: &mut Rng, library: &Library) -> Vec<Correction> {
    let many = if library.songs.is_empty() { 0 } else { rng.below(8) };
    let one = |rng: &mut Rng| {
        let (id, what, count) = (rng.pick(&library.songs).id, what(rng), 1 + rng.next() % 1_000_000);
        // The library has these for some songs, so some of the new ones replace them.
        let old = library.corrections.iter().filter(|c| c.id == id && c.what.field() == what.field());
        let mut replaces: Vec<_> = old.map(|c| c.stamp).filter(|_| rng.chance(50)).collect();
        replaces.extend(stamps(rng).into_iter().take(3));
        Correction { replaces, ..said(id, what, count, 5) }
    };
    (0..many).map(|_| one(rng)).collect()
}

fn check(library: &Library, shown: &[Shown], asks: &[Ask], words: fn(&str) -> Vec<String>, seed: u64) {
    let plain = Plain::new(library, shown, words);
    let memory = Memory::new(library, shown).unwrap();
    for ask in asks {
        let wanted = plain.find(ask);
        let got = memory.find(ask);
        if got != wanted {
            let show = |hits: &Hits| -> Vec<_> {
                let one = |&place: &u32| {
                    let song = &library.songs[place as usize];
                    (place, song.artist.clone(), song.title.clone(), song.album.clone())
                };
                hits.songs.iter().take(12).map(one).collect()
            };
            let (songs, wanted_songs) = (show(&got), show(&wanted));
            panic!("seed {seed}: {ask:?}\n got {} {songs:?}\nwant {} {wanted_songs:?}", got.total, wanted.total);
        }
    }
}

#[test]
fn it_answers_like_a_plain_loop() {
    for seed in seeds(0, 150) {
        let mut rng = Rng(seed);
        let songs = *rng.pick(&[0, 1, 2, 5, 40, 300]);
        let library = library(&mut rng, 1, songs);
        let shown = library.shown(&newer(&mut rng, &library));
        let asks: Vec<Ask> = (0..150).map(|_| ask(&mut rng, &library)).collect();
        check(&library, &shown, &asks, own_words, seed);
    }
}

/// Any sign of Unicode, also in the question. What a word is, comes from `words` here: only rule F2 counts.
#[test]
fn it_agrees_on_strange_signs() {
    fn strange(rng: &mut Rng) -> String {
        let sign = |rng: &mut Rng| loop {
            let end = *rng.pick(&[0x80, 0x250, 0x600, 0x3100, 0xffff, 0x2_ffff]);
            if let Some(sign) = char::from_u32(1 + rng.below(end) as u32) {
                return if rng.chance(15) { ' ' } else { sign };
            }
        };
        (0..rng.below(12)).map(|_| sign(rng)).collect()
    }
    for seed in seeds(1, 60) {
        let mut rng = Rng(seed);
        let mut library = library(&mut rng, 1, 60);
        for song in &mut library.songs {
            (song.title, song.artist, song.album) = (strange(&mut rng), strange(&mut rng), strange(&mut rng));
        }
        let asks: Vec<Ask> = (0..200)
            .map(|_| {
                let mut ask = ask(&mut rng, &library);
                if rng.chance(20) {
                    ask.words = strange(&mut rng);
                }
                ask
            })
            .collect();
        check(&library, &library.shown(&[]), &asks, words, seed);
    }
}

#[test]
fn words_follow_rule_f1() {
    let examples: &[(&str, &[&str])] = &[
        ("", &[]),
        (" - !? ", &[]),
        ("Don't", &["dont"]),
        ("Don’t", &["dont"]),
        ("'", &[]),
        ("rock'n'roll", &["rocknroll"]),
        ("É", &["e"]),
        ("E\u{301}t\u{e9}", &["ete"]),
        (
            "ß ẞ æ Æ œ Œ ø Ø đ Đ ł Ł ı I İ",
            &["ss", "ss", "ae", "ae", "oe", "oe", "o", "o", "d", "d", "l", "l", "i", "i", "i"],
        ),
        ("a_b", &["a", "b"]),
        ("Vol.2", &["vol", "2"]),
        ("12\"", &["12"]),
        ("東京abcさナ", &["東", "京", "abc", "さ", "ナ"]),
        ("НОЧЬ", &["ночь"]),
        ("x🎧y", &["x", "y"]),
    ];
    for (text, wanted) in examples {
        assert_eq!(words(text), *wanted, "{text:?}");
        assert_eq!(own_words(text), *wanted, "the test itself: {text:?}");
    }
    let mut rng = Rng(34);
    for _ in 0..50_000 {
        let text: String = (0..rng.below(6)).map(|_| *rng.pick(PIECES)).collect();
        let text = if rng.chance(30) { text.to_uppercase() } else { text };
        assert_eq!(words(&text), own_words(&text), "{text:?}");
    }
}

fn song(title: &str, artist: &str) -> Song {
    let mut rng = Rng(title.len() as u64 * 1000 + artist.len() as u64);
    let mut song = library(&mut rng, 1, 1).songs.remove(0);
    (song.title, song.artist, song.album) = (title.into(), artist.into(), String::new());
    song
}

/// "Everything from here on", as large as the type allows.
#[test]
fn the_largest_limit_gives_every_song() {
    let songs = vec![song("b", "x"), song("a", "x")];
    let library = Library { number: 1, songs, ..Library::default() };
    let all = Ask { limit: usize::MAX, ..Ask::default() };
    let past = Ask { skip: usize::MAX, limit: usize::MAX, ..Ask::default() };
    let endless = Ask { bpm: Some((0.0, f64::INFINITY)), limit: usize::MAX, ..Ask::default() };
    check(&library, &library.shown(&[]), &[all, past, endless], own_words, 0);
}

/// A tag can hold a zero byte.
#[test]
fn a_zero_byte_in_a_name_changes_nothing() {
    let songs = vec![song("one\0two", "x"), song("one", "x\0y"), song("\0", "a")];
    let library = Library { number: 1, songs, ..Library::default() };
    let asks =
        ["", "one", "two", "x y", "y", "one\0two"].map(|words| Ask { words: words.into(), limit: 9, ..Ask::default() });
    check(&library, &library.shown(&[]), &asks, own_words, 0);
}

/// Rule F3: the search uses the owner's word, and not what a program found.
#[test]
fn the_owners_word_is_searched() {
    use decks_types::{Grid, What};
    let mut one = song("t", "a");
    one.found_grid = Some(Grid { bpm: 100.0, first: 0.0, bar: true });
    one.found_key = Some(Key::new(0, false));
    let said = |what, count| said(one.id, what, count, 1);
    let corrections =
        vec![said(What::Grid(Some(Grid { bpm: 140.0, first: 0.0, bar: true })), 1), said(What::Key(None), 2)];
    let library = Library { number: 1, songs: vec![one.clone()], corrections, ..Library::default() };
    let memory = Memory::new(&library, &library.shown(&[])).unwrap();
    let total = |ask: Ask| memory.find(&Ask { limit: 5, ..ask }).total;
    assert_eq!(total(Ask { bpm: Some((140.0, 140.0)), ..Ask::default() }), 1);
    assert_eq!(total(Ask { bpm: Some((100.0, 100.0)), ..Ask::default() }), 0);
    assert_eq!(total(Ask { goes_with: one.found_key, ..Ask::default() }), 0);
}
