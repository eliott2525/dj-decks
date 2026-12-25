//! Libraries that we make up, for tests and measurements. Each name in them is invented.
//!
//! Only whole numbers, `+ - * /` and lists are used, so each computer makes the same library from the same seed.

use crate::names;
use decks_types::{
    AudioId, Correction, Damage, Device, Field, Grid, Key, Library, Playlist, Song, Stamp, What, settle,
};
use std::path::Path;

/// 1 January 2016, as days since 1970.
const FIRST_DAY: u32 = 16_801;
/// Ten years later.
const LAST_DAY: u32 = FIRST_DAY + 3_650;

/// Random numbers from a seed (SplitMix64).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// From 0 up to, but without, `end`. 0 when `end` is 0.
    fn below(&mut self, end: usize) -> usize {
        ((u128::from(self.next()) * end as u128) >> 64) as usize
    }

    /// True this many times out of 1000.
    fn chance(&mut self, of_1000: usize) -> bool {
        self.below(1000) < of_1000
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }

    /// A place in a list, where the first places come much more often than the last ones.
    fn early(&mut self, end: usize) -> usize {
        let x = self.below(1 << 20) as f64 / (1 << 20) as f64;
        ((x * x * x * end as f64) as usize).min(end.saturating_sub(1))
    }
}

const STARTS: [&str; 24] = [
    "b", "br", "d", "dr", "f", "g", "gl", "h", "j", "k", "kr", "l", "m", "n", "p", "r", "s", "st", "t", "tr", "v",
    "vl", "z", "sh",
];
const VOWELS: [&str; 8] = ["a", "e", "i", "o", "u", "a", "o", "ei"];
const ACCENTS: [&str; 12] = ["á", "é", "è", "ê", "ï", "ö", "ü", "ø", "å", "ã", "æ", "œ"];
const ENDS: [&str; 12] = ["", "", "", "n", "r", "l", "s", "x", "k", "m", "ß", "ł"];
const CYRILLIC: [&str; 14] = ["ба", "во", "ги", "до", "жу", "ка", "ли", "мё", "ний", "ро", "са", "ту", "ша", "яр"];
const JAPANESE: [&str; 20] = [
    "カ", "ガ", "ラ", "ミ", "ド", "ノ", "ー", "ト", "ピ", "そ", "ら", "ね", "ぐ", "も", "夜", "海", "電", "光", "雨",
    "森",
];
/// Plain words. A title always has an invented one too, except for the few in `PLAIN`.
const COMMON: [&str; 48] = [
    "The", "The", "The", "Of", "In", "My", "You", "Your", "Me", "Love", "Night", "Day", "Deep", "Down", "Dance",
    "Dark", "Dream", "Drum", "Light", "House", "Music", "Move", "Body", "Time", "Feel", "Feeling", "Heart", "Sun",
    "Moon", "Fire", "Water", "Sound", "System", "Back", "Up", "Go", "On", "Don't", "Can't", "It's", "Let's", "No",
    "One", "Two", "Rain", "Soul", "City", "Street",
];
const PLAIN: [&str; 8] = ["Intro", "Untitled", "Outro", "Track 1", "Interlude", "Loop", "Test", "Sunrise"];
const GENRES: [&str; 12] = [
    "House",
    "Deep House",
    "Tech House",
    "Techno",
    "Melodic Techno",
    "Disco",
    "Drum & Bass",
    "Garage",
    "Trance",
    "Électro",
    "Hip-Hop",
    "",
];

fn capital(word: &str) -> String {
    let mut signs = word.chars();
    signs.next().map(|first| first.to_uppercase().chain(signs).collect()).unwrap_or_default()
}

/// One invented word in Latin letters.
fn word(dice: &mut Dice) -> String {
    let mut word = String::new();
    for _ in 0..2 + dice.below(2) {
        word += dice.pick(&STARTS);
        word += if dice.chance(50) { dice.pick(&ACCENTS) } else { dice.pick(&VOWELS) };
    }
    // The rare signs at the end of the list come less often.
    let ends = if dice.chance(100) { ENDS.len() } else { ENDS.len() - 2 };
    word += ENDS[dice.below(ends)];
    capital(&word)
}

fn joined(dice: &mut Dice, from: &[&str], count: usize) -> String {
    (0..count).map(|_| dice.pick(from)).collect()
}

fn cyrillic(dice: &mut Dice) -> String {
    let count = 2 + dice.below(3);
    capital(&joined(dice, &CYRILLIC, count))
}

fn japanese(dice: &mut Dice) -> String {
    let count = 2 + dice.below(5);
    joined(dice, &JAPANESE, count)
}

fn artist_name(dice: &mut Dice) -> String {
    match dice.below(100) {
        0..40 => word(dice),
        40..72 => format!("{} {}", word(dice), word(dice)),
        72..78 => format!("DJ {}", word(dice)),
        78..84 => format!("The {}s", word(dice)),
        84..87 => format!("O'{}", word(dice)),
        87..89 => format!("D’{}", word(dice)),
        89..94 => format!("{} & {}", word(dice), word(dice)),
        94..96 => cyrillic(dice),
        96..99 => japanese(dice),
        _ => format!("{} {}", word(dice).to_uppercase(), 1 + dice.below(99)),
    }
}

fn title_name(dice: &mut Dice, artists: &[String]) -> String {
    let mut title = match dice.below(1000) {
        0..20 => return dice.pick(&PLAIN).to_string(),
        // No letter at all. The search sees no words in it.
        20..23 => return "???".to_string(),
        23..45 => cyrillic(dice),
        45..80 => japanese(dice),
        80..90 => (0..15 + dice.below(15)).map(|_| title_word(dice)).collect::<Vec<_>>().join(" "),
        _ => {
            let mut words: Vec<String> = (0..dice.below(4)).map(|_| dice.pick(&COMMON).to_string()).collect();
            words.insert(dice.below(words.len() + 1), word(dice));
            words.join(" ")
        }
    };
    if dice.chance(120) {
        title += &format!(" feat. {}", artists[dice.early(artists.len())]);
    }
    match dice.below(100) {
        0..18 => title += " (Original Mix)",
        18..30 => title += " (Extended Mix)",
        30..48 => title += &format!(" ({} Remix)", artists[dice.early(artists.len())]),
        48..52 => title += &format!(" (Live {})", 1990 + dice.below(36)),
        52..55 => title += &format!(" Pt. {}", 1 + dice.below(4)),
        _ => {}
    }
    title
}

fn title_word(dice: &mut Dice) -> String {
    if dice.chance(700) { dice.pick(&COMMON).to_string() } else { word(dice) }
}

fn grid(dice: &mut Dice) -> Grid {
    let hundredths = match dice.below(100) {
        // Most dance music has a whole tempo between 120 and 130.
        0..60 => 100 * (120 + dice.below(11)),
        60..80 => 12_000 + dice.below(1_001),
        80..92 => 100 * (85 + dice.below(95)),
        _ => 7_000 + dice.below(11_000),
    };
    let bpm = hundredths as f64 / 100.0;
    let first = dice.below(6_000_000 / hundredths) as f64 / 1000.0;
    Grid { bpm, first, bar: dice.chance(850) }
}

/// Minor comes more often than major, and some notes more often than others.
fn key(dice: &mut Dice) -> Key {
    const NOTES: [u8; 24] = [9, 9, 9, 7, 7, 7, 5, 5, 5, 0, 0, 0, 2, 2, 4, 4, 10, 10, 11, 6, 8, 3, 1, 1];
    Key::new(dice.pick(&NOTES), dice.chance(700))
}

fn song(dice: &mut Dice, artists: &[String]) -> Song {
    let mut id = [0; 16];
    id[..8].copy_from_slice(&dice.next().to_le_bytes());
    id[8..].copy_from_slice(&dice.next().to_le_bytes());

    let (mut title, mut artist, mut album) = (title_name(dice, artists), String::new(), String::new());
    if dice.chance(30) {
        // A file without tags: the name of the file is all that we know.
        let (a, b) = (word(dice).to_lowercase(), word(dice).to_lowercase());
        title = format!("{:02}_{a}-{b}_master{}", 1 + dice.below(20), 1 + dice.below(4));
    } else {
        artist = artists[dice.early(artists.len())].clone();
        if dice.chance(60) {
            artist += &format!(" feat. {}", artists[dice.early(artists.len())]);
        }
        album = match dice.below(10) {
            0..3 => String::new(),
            3..6 => format!("{} EP", word(dice)),
            _ => format!("{} {}", title_word(dice), word(dice)),
        };
    }
    if dice.chance(2) {
        title.clear();
    }
    let ending = dice.pick(&["mp3", "mp3", "mp3", "aiff", "wav", "flac", "m4a"]);
    let found_grid = (!dice.chance(40)).then(|| grid(dice));
    let found_key = (!dice.chance(50)).then(|| key(dice));
    let mut song = Song {
        id: AudioId(id),
        place: String::new(),
        size: 2_000_000 + dice.below(400_000_000) as u64,
        sum: id.map(|byte| byte ^ 0x5a),
        title,
        artist,
        album,
        genre: dice.pick(&GENRES).to_string(),
        seconds: (12_000 + dice.below(48_000)) as f64 / 100.0,
        beats_doubt: dice.chance(60),
        bar_doubt: dice.chance(120),
        found_grid,
        found_key,
        key_doubt: dice.chance(200),
        damage: if dice.chance(5) { Damage { silent: 0.5, cut: dice.chance(500) } } else { Damage::default() },
        added: FIRST_DAY + dice.below((LAST_DAY - FIRST_DAY) as usize) as u32,
    };
    song.place = names::from_top(&names::music(&song, Path::new(&format!("x.{ending}")), 1));
    song
}

/// The decoder of the Mac. Some corrections come from another one.
const DECODER: u32 = 3;

/// Someone corrects this song, and mostly knows what was said before.
fn correct(dice: &mut Dice, said: &mut Vec<Correction>, id: AudioId) {
    let what = match dice.below(100) {
        0..70 => What::Grid(Some(grid(dice))),
        70..75 => What::Grid(None),
        75..90 => What::Key(Some(key(dice))),
        90..92 => What::Key(None),
        92..97 => What::Found(Field::Grid),
        _ => What::Found(Field::Key),
    };
    let count = said.iter().map(|one| one.stamp.count).max().unwrap_or(0) + 1;
    let stamp = Stamp { count, by: Device(1 + dice.below(3) as u32) };
    let heads = settle(said.iter().filter(|one| one.id == id));
    let knows = dice.chance(800);
    let replaces = heads.get(&(id, what.field())).filter(|_| knows).map(|heads| heads.stamps()).unwrap_or_default();
    let decoder = if dice.chance(950) { DECODER } else { DECODER - 1 };
    said.push(Correction { id, what, stamp, replaces, decoder });
}

fn heads(said: &[Correction]) -> Vec<Correction> {
    settle(said).into_values().flat_map(|heads| heads.all().to_vec()).collect()
}

/// A library of this many songs. The same seed gives the same one.
pub fn library(seed: u64, songs: usize) -> Library {
    let mut dice = Dice(seed);
    // A few of them get very many songs, and most of them one or two.
    let artists: Vec<String> = (0..songs * 3 / 10 + 1).map(|_| artist_name(&mut dice)).collect();
    let list: Vec<Song> = (0..songs).map(|_| song(&mut dice, &artists)).collect();

    let mut playlists = Vec::new();
    for number in 0..if songs == 0 { 0 } else { 3 + (songs / 400).min(200) } {
        let length = match number {
            0 => songs / 10 + 1,
            1 => songs / 25 + 1,
            _ => 5 + dice.below(120),
        };
        let name = format!("{} {}", title_word(&mut dice), word(&mut dice));
        playlists.push(Playlist { name, songs: (0..length).map(|_| dice.below(songs) as u32).collect() });
    }

    let mut said = Vec::new();
    for number in 0..songs / 25 {
        // Each 25th song or so, and some of them a second time.
        let near = (number * 25 + dice.below(30)).min(songs - 1);
        correct(&mut dice, &mut said, list[near].id);
        if dice.chance(100) {
            correct(&mut dice, &mut said, list[near].id);
        }
    }
    let stick = dice.next().max(1);
    Library { stick, number: 1, decoder: DECODER, songs: list, playlists, corrections: heads(&said) }
}

/// The same library after a normal day of work: a few songs more, a few gone, new grids, corrections and a changed
/// playlist. `number` is one higher.
pub fn next_day(library: &Library, seed: u64) -> Library {
    let mut dice = Dice(seed ^ 0x6e65_7874_5f64_6179);
    let mut next = library.clone();
    next.number += 1;

    // Up to 3 songs are gone, but never the last one that is left.
    for _ in 0..3.min(next.songs.len().saturating_sub(1)) {
        let gone = dice.below(next.songs.len());
        let id = next.songs.remove(gone).id;
        next.corrections.retain(|c| c.id != id);
        for playlist in &mut next.playlists {
            playlist.songs.retain(|&song| song as usize != gone);
            playlist.songs.iter_mut().filter(|song| **song as usize > gone).for_each(|song| *song -= 1);
        }
    }

    let mut artists: Vec<String> = (0..5).map(|_| artist_name(&mut dice)).collect();
    artists.extend(next.songs.iter().take(50).map(|song| song.artist.clone()).filter(|artist| !artist.is_empty()));
    let today = next.songs.iter().map(|song| song.added).max().unwrap_or(LAST_DAY) + 1;
    for _ in 0..20 {
        let mut new = song(&mut dice, &artists);
        new.added = today;
        next.songs.push(new);
    }

    for _ in 0..10 {
        let place = dice.below(next.songs.len());
        next.songs[place].found_grid = Some(grid(&mut dice));
        next.songs[place].beats_doubt = false;
    }
    let mut said = next.corrections.clone();
    for _ in 0..8 {
        let id = next.songs[dice.below(next.songs.len())].id;
        correct(&mut dice, &mut said, id);
    }
    next.corrections = heads(&said);

    if next.playlists.is_empty() {
        next.playlists.push(Playlist { name: word(&mut dice), songs: Vec::new() });
    }
    let changed = dice.below(next.playlists.len());
    let list = &mut next.playlists[changed].songs;
    for _ in 0..10 {
        list.insert(dice.below(list.len() + 1), dice.below(next.songs.len()) as u32);
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn it_looks_like_a_real_collection() {
        let library = library(7, 20_000);
        assert_eq!((library.number, library.songs.len()), (1, 20_000));
        let mut by_artist = BTreeMap::new();
        library.songs.iter().for_each(|song| *by_artist.entry(&song.artist).or_insert(0) += 1);
        assert!(by_artist.values().any(|&count| count > 300));
        assert!(by_artist.values().filter(|&&count| count == 1).count() > 1_000);
        let any = |fits: &dyn Fn(&Song) -> bool| library.songs.iter().filter(|song| fits(song)).count();
        assert!(any(&|s| s.artist.is_empty()) > 100 && any(&|s| s.title.is_empty()) > 5);
        assert!(any(&|s| s.title.contains("Remix")) > 1_000 && any(&|s| s.artist.contains("feat.")) > 500);
        assert!(any(&|s| s.title.contains('海')) > 50 && any(&|s| s.artist.contains("ка")) > 10);
        assert!(any(&|s| s.found_grid.is_none()) > 100 && any(&|s| s.found_key.is_none()) > 100);
        let keys: HashSet<Key> = library.songs.iter().filter_map(|s| s.found_key).collect();
        assert_eq!(keys.len(), 24);
        let longest = library.songs.iter().map(|s| s.place.chars().count()).max().unwrap();
        assert!((140..=165).contains(&longest), "{longest}");
        let places: HashSet<String> = library.songs.iter().map(|s| s.place.to_lowercase()).collect();
        let ids: HashSet<AudioId> = library.songs.iter().map(|s| s.id).collect();
        assert_eq!((places.len(), ids.len()), (20_000, 20_000));
        assert!(library.playlists[0].songs.len() > 1_000 && library.corrections.len() > 500);
        let shown = library.shown(&[]);
        assert!(shown.iter().any(|s| s.grid_disagrees) && shown.iter().any(|s| s.grid_other_decoder));
        for grid in library.songs.iter().filter_map(|s| s.found_grid) {
            assert!((1.0..=1000.0).contains(&grid.bpm) && grid.first >= 0.0);
        }
    }

    #[test]
    fn the_next_day_changes_a_little() {
        for songs in [0, 1, 2, 5, 3_000] {
            let before = library(3, songs);
            assert_eq!(before, library(3, songs));
            let after = next_day(&before, 9);
            assert_eq!(after, next_day(&before, 9));
            assert_eq!(after.number, 2);
            assert_eq!(after.songs.len(), songs - 3.min(songs.saturating_sub(1)) + 20);
            assert!(after.playlists.iter().flat_map(|p| &p.songs).all(|&s| (s as usize) < after.songs.len()));
            assert_eq!(heads(&after.corrections), after.corrections);
        }
        assert_ne!(library(3, 100).songs, library(4, 100).songs);
    }
}
