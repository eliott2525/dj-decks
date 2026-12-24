//! Looks through all texts in memory, for each letter again. There is no index. Rules F1 to F5 of `../SPEC.md`.

use crate::{Problem, words};
use decks_types::{Key, Library, Shown};
use memchr::memmem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Artist,
    Title,
    /// From slow to fast. Songs without a tempo come last.
    Bpm,
    /// From the newest to the oldest.
    Added,
}

/// What the owner is looking for. Everything must fit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ask {
    pub words: String,
    /// The slowest and the fastest tempo, both included.
    pub bpm: Option<(f64, f64)>,
    pub goes_with: Option<Key>,
    /// Only songs that the owner should look at: [`Shown::needs_a_look`].
    pub needs_a_look: bool,
    pub sort: Sort,
    /// How many songs to skip, and how many to give at most.
    pub skip: usize,
    pub limit: usize,
}

/// The answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hits {
    /// Places in [`Library::songs`].
    pub songs: Vec<u32>,
    /// How many songs fit, without `skip` and `limit`.
    pub total: usize,
}

/// All that the search needs to know about the songs. It goes on without the stick. After a correction, make a new one:
/// that takes about 0.1 s for 50,000 songs.
pub struct Memory {
    /// The words of the title, the artist and the album of each song, with one space before each word, and a line end
    /// after each song.
    text: Vec<u8>,
    /// Where the text of each song ends.
    ends: Vec<usize>,
    /// For each [`Sort`]: the places of all songs, in this order.
    orders: [Vec<u32>; 4],
    bpm: Vec<Option<f64>>,
    key: Vec<Option<Key>>,
    look: Vec<bool>,
}

impl Memory {
    /// `shown` has one for each song, in the same order: [`Library::shown`].
    pub fn new(library: &Library, shown: &[Shown]) -> Result<Memory, Problem> {
        if library.songs.len() != shown.len() {
            return Err(Problem::Damaged("The list of what to show doesn't belong to this library.".into()));
        }
        let join = |text: &str| words(text).join(" ");
        let artists: Vec<String> = library.songs.iter().map(|song| join(&song.artist)).collect();
        let titles: Vec<String> = library.songs.iter().map(|song| join(&song.title)).collect();
        let (mut text, mut ends) = (Vec::new(), Vec::with_capacity(library.songs.len()));
        for (song, (artist, title)) in library.songs.iter().zip(artists.iter().zip(&titles)) {
            for part in [title, artist, &join(&song.album)] {
                if !part.is_empty() {
                    text.push(b' ');
                    text.extend(part.as_bytes());
                }
            }
            text.push(b'\n');
            ends.push(text.len());
        }
        text.shrink_to_fit();
        let bpm: Vec<Option<f64>> = shown.iter().map(|shown| shown.grid.map(|grid| grid.bpm)).collect();

        // Empty ones come last: `false` is before `true`.
        let artist = |i: &u32| (artists[*i as usize].is_empty(), &artists[*i as usize]);
        let title = |i: &u32| (titles[*i as usize].is_empty(), &titles[*i as usize]);
        let mut by_artist: Vec<u32> = (0..library.songs.len() as u32).collect();
        by_artist.sort_by(|a, b| (artist(a), title(a), a).cmp(&(artist(b), title(b), b)));
        // The others start from that order, and `sort_by` keeps it where two are equal.
        let sorted = |by: &dyn Fn(&u32, &u32) -> std::cmp::Ordering| {
            let mut order = by_artist.clone();
            order.sort_by(by);
            order
        };
        let by_title = sorted(&|a, b| title(a).cmp(&title(b)));
        let by_bpm = sorted(&|a, b| match (bpm[*a as usize], bpm[*b as usize]) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        });
        let added = |i: &u32| library.songs[*i as usize].added;
        let by_added = sorted(&|a, b| added(b).cmp(&added(a)));
        Ok(Memory {
            text,
            ends,
            orders: [by_artist, by_title, by_bpm, by_added],
            bpm,
            key: shown.iter().map(|shown| shown.key).collect(),
            look: shown.iter().map(Shown::needs_a_look).collect(),
        })
    }

    /// How many bytes it takes.
    pub fn size(&self) -> usize {
        self.text.capacity()
            + size_of::<usize>() * self.ends.capacity()
            + self.orders.iter().map(|order| 4 * order.capacity()).sum::<usize>()
            + size_of::<Option<f64>>() * self.bpm.capacity()
            + size_of::<Option<Key>>() * self.key.capacity()
            + self.look.capacity()
    }

    pub fn find(&self, ask: &Ask) -> Hits {
        let mut fits: Vec<bool> = vec![true; self.ends.len()];
        for word in asked(&ask.words) {
            let mut has = vec![false; fits.len()];
            // The space before it says that a word begins here.
            let mut song = 0;
            for at in memmem::find_iter(&self.text, &format!(" {word}")) {
                while self.ends[song] <= at {
                    song += 1;
                }
                has[song] = true;
            }
            fits.iter_mut().zip(has).for_each(|(fits, has)| *fits &= has);
        }
        if let Some((slowest, fastest)) = ask.bpm {
            let inside = |bpm: &Option<f64>| bpm.is_some_and(|bpm| slowest <= bpm && bpm <= fastest);
            fits.iter_mut().zip(&self.bpm).for_each(|(fits, bpm)| *fits &= inside(bpm));
        }
        if let Some(wanted) = ask.goes_with {
            let goes = |key: &Option<Key>| key.is_some_and(|key| key.goes_with(wanted));
            fits.iter_mut().zip(&self.key).for_each(|(fits, key)| *fits = *fits && goes(key));
        }
        if ask.needs_a_look {
            fits.iter_mut().zip(&self.look).for_each(|(fits, look)| *fits &= look);
        }
        let total = fits.iter().filter(|fits| **fits).count();
        let order = self.orders[ask.sort as usize].iter().copied().filter(|&song| fits[song as usize]);
        Hits { songs: order.skip(ask.skip).take(ask.limit).collect(), total }
    }
}

/// The words of a question. One that is the beginning of another one says nothing new, so it is left out.
fn asked(text: &str) -> Vec<String> {
    let mut all = words(text);
    all.sort();
    // Sorted, a word comes right before those that begin with it.
    let mut asked: Vec<String> = Vec::new();
    for word in all {
        if asked.last().is_some_and(|last| word.starts_with(last.as_str())) {
            asked.pop();
        }
        asked.push(word);
    }
    asked
}
