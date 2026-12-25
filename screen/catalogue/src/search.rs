//! The search (rules S1 to S3). Each word that a song has gets a number, in the order of the alphabet. So the words that
//! begin with some letters are one range of numbers, and looking through all songs only compares numbers.

use crate::{Next, Song, whole_bpm};
use decks_store::words;
use std::ops::Range;

/// How well a song fits: 0 is a title that begins with the text, then a title with all its words, then an artist that
/// begins with it, then the rest (rule S2).
pub const NOT_FOUND: u8 = 4;

/// The numbers of the words that begin with something.
type Beginning = Range<u32>;

#[derive(Clone, Default)]
struct Entry {
    /// Its words are `Words::of[from..end]`: those of the title up to `artist`, then those of the artist, and the BPM when
    /// it has one.
    from: u32,
    artist: u32,
    end: u32,
    /// The words of the title and of the artist with one space between them, and without `the` at the beginning, are at
    /// these places of `Words::text`.
    title: Name,
    name: Name,
}

/// A name in `Words::text`.
#[derive(Clone, Default)]
struct Name {
    /// With `the`.
    from: u32,
    /// Without it.
    key: u32,
    end: u32,
}

#[derive(Clone, Default)]
pub struct Words {
    /// Every word that a song has, once, in order.
    all: Vec<Box<str>>,
    /// The numbers of the words of each song, one song after the other.
    of: Vec<u32>,
    text: String,
    songs: Vec<Entry>,
}

impl Words {
    pub fn new(songs: &[Song]) -> Words {
        let split: Vec<[Vec<String>; 2]> = songs.iter().map(|song| [words(&song.title), words(&song.artist)]).collect();
        let tempos: Vec<Option<String>> = songs.iter().map(|song| song.bpm.map(whole_bpm)).collect();
        let mut all: Vec<&str> = split.iter().flatten().flatten().map(String::as_str).collect();
        all.extend(tempos.iter().flatten().map(String::as_str));
        all.sort_unstable();
        all.dedup();
        let mut to = Words::default();
        for ([title, artist], tempo) in split.iter().zip(&tempos) {
            let mut number = |list: &[String]| {
                to.of.extend(list.iter().map(|word| all.partition_point(|other| other < &word.as_str()) as u32));
                to.of.len() as u32
            };
            let from = number(&[]);
            let artist_from = number(title);
            number(artist);
            let end = number(tempo.as_slice());
            let [title, name] = [title, artist].map(|list| {
                let from = to.text.len() as u32;
                let the = list.len() > 1 && list.first().is_some_and(|word| word == "the");
                to.text += &list.join(" ");
                Name { from, key: from + if the { 4 } else { 0 }, end: to.text.len() as u32 }
            });
            to.songs.push(Entry { from, artist: artist_from, end, title, name });
        }
        to.all = all.into_iter().map(Into::into).collect();
        to
    }

    /// How well each song fits, in the order of the songs. Nothing typed finds nothing.
    pub fn find(&self, typed: &str) -> Vec<u8> {
        let asked = words(typed);
        if asked.is_empty() {
            return vec![NOT_FOUND; self.songs.len()];
        }
        let placed = self.longest(&asked);
        let whole = asked.join(" ");
        // `t` and `th` are no beginning of `The Window`, because it stands under W.
        let with_the = whole.starts_with("the ");
        let begins = |name: &Name| {
            let from =
                |at: u32| self.text.get(at as usize..name.end as usize).is_some_and(|text| text.starts_with(&whole));
            from(name.key) || with_the && from(name.from)
        };
        let rank = |song: &Entry| {
            if !holds(self.of(song.from, song.end), &placed) {
                NOT_FOUND
            } else if begins(&song.title) {
                0
            } else if holds(self.of(song.from, song.artist), &placed) {
                1
            } else if begins(&song.name) {
                2
            } else {
                3
            }
        };
        self.songs.iter().map(rank).collect()
    }

    pub fn next(&self, typed: &str) -> Next {
        let mut asked = words(typed);
        let open = typed.is_empty() || typed.ends_with(' ');
        let letters = self.letters(&mut asked.clone(), open);
        let space = !open && !asked.is_empty() && {
            let placed = self.longest(&asked);
            // As in the prototype: when only one song is left, another word finds nothing better.
            let mut found = self.songs.iter().filter(|song| holds(self.of(song.from, song.end), &placed));
            found.nth(1).is_some() && self.any_letter(&mut asked)
        };
        Next { letters, space }
    }

    fn any_letter(&self, asked: &mut Vec<String>) -> bool {
        !self.letters(asked, true).is_empty()
    }

    /// The letters that can come next. `open`: a new word begins. Otherwise the last word goes on.
    fn letters(&self, asked: &mut Vec<String>, open: bool) -> Vec<char> {
        let last = if open { String::new() } else { asked.pop().unwrap_or_default() };
        // For each letter: the words that begin with what the last word would be then.
        let mut open: Vec<(char, Vec<Beginning>)> = ('0'..='9')
            .chain('a'..='z')
            .filter_map(|letter| {
                let grown = format!("{last}{letter}");
                if self.beginning(&grown).is_empty() {
                    return None;
                }
                let mut with = asked.clone();
                with.push(grown);
                Some((letter, self.longest(&with)))
            })
            .collect();
        let mut letters = Vec::new();
        for song in &self.songs {
            if open.is_empty() {
                break;
            }
            let own = self.of(song.from, song.end);
            open.retain(|(letter, placed)| {
                let leads = holds(own, placed);
                if leads {
                    letters.push(*letter);
                }
                !leads
            });
        }
        letters.sort_unstable();
        letters
    }

    fn of(&self, from: u32, end: u32) -> &[u32] {
        self.of.get(from as usize..end as usize).unwrap_or_default()
    }

    fn beginning(&self, letters: &str) -> Beginning {
        let from = self.all.partition_point(|word| &**word < letters);
        let many = self.all[from..].partition_point(|word| word.starts_with(letters));
        from as u32..(from + many) as u32
    }

    /// The longest is placed first, so a short one never takes its word.
    fn longest(&self, asked: &[String]) -> Vec<Beginning> {
        let mut asked: Vec<&String> = asked.iter().collect();
        asked.sort_by_key(|word| std::cmp::Reverse(word.len()));
        asked.into_iter().map(|word| self.beginning(word)).collect()
    }
}

/// Each of `placed` begins another one of these words.
fn holds(own: &[u32], placed: &[Beginning]) -> bool {
    match placed {
        [] => true,
        [one] => own.iter().any(|word| one.contains(word)),
        _ => {
            // Nobody types more words than a song has, and few have more than 64. The rest of a longer one can't be found
            // together with other words.
            let mut taken = 0_u64;
            placed.iter().all(|asked| {
                let free = |(at, word): &(usize, &u32)| taken & 1 << at == 0 && asked.contains(word);
                let place = own.iter().enumerate().take(64).find(free).map(|(at, _)| at);
                place.inspect(|at| taken |= 1 << at).is_some()
            })
        }
    }
}
