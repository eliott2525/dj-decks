//! Covers and small waveforms: what the program is asked for, and the answers that are kept.
use deck_catalogue::{Cover, SongId};
use decks_wave::Column;
use std::{collections::HashMap, hash::Hash, sync::Arc};

/// A question that nobody answered may have been forgotten. It is asked again after this long, when its song comes back.
const FORGOTTEN: u64 = 2_000_000_000;

struct Entry<T> {
    asked: u64,
    /// The picture that wanted it last.
    wanted: u64,
    answer: Option<T>,
}

/// Answers for songs, no more than `most` of them.
pub struct Bank<K, T> {
    all: HashMap<K, Entry<T>>,
    most: usize,
}

impl<K: Copy + Eq + Hash, T> Bank<K, T> {
    fn new(most: usize) -> Bank<K, T> {
        Bank { all: HashMap::new(), most }
    }

    /// Picture number `picture` wants it. Says whether it must be asked for.
    fn want(&mut self, key: K, picture: u64, now: u64) -> bool {
        if let Some(entry) = self.all.get_mut(&key) {
            let away = picture > entry.wanted + 1;
            entry.wanted = picture;
            let again = entry.answer.is_none() && away && now.saturating_sub(entry.asked) > FORGOTTEN;
            if again {
                entry.asked = now;
            }
            return again;
        }
        if self.all.len() >= self.most {
            let oldest = self.all.iter().min_by_key(|(_, entry)| entry.wanted).map(|(key, entry)| (*key, entry.wanted));
            match oldest {
                Some((old, wanted)) if wanted < picture => self.all.remove(&old),
                // Everything in here is on the screen now.
                _ => return false,
            };
        }
        self.all.insert(key, Entry { asked: now, wanted: picture, answer: None });
        true
    }

    /// An answer to something that nobody asked, or that belongs to the last source, is left out.
    fn answer(&mut self, key: K, answer: T) {
        if let Some(entry) = self.all.get_mut(&key) {
            entry.answer = Some(answer);
        }
    }

    pub fn get(&self, key: K) -> Option<&T> {
        self.all.get(&key)?.answer.as_ref()
    }
}

pub struct Asks {
    pub covers: Bank<SongId, Option<Cover>>,
    pub small: Bank<SongId, Option<Arc<[Column]>>>,
    picture: u64,
}

impl Default for Asks {
    fn default() -> Asks {
        // A screen with the pages around it needs 30 of each.
        Asks { covers: Bank::new(64), small: Bank::new(512), picture: 0 }
    }
}

impl Asks {
    /// Another source: the numbers of songs mean something else now.
    pub fn forget(&mut self) {
        *self = Asks { picture: self.picture, ..Asks::default() };
    }

    pub fn begin(&mut self) {
        self.picture += 1;
    }

    pub fn want_cover(&mut self, song: SongId, now: u64) -> bool {
        self.covers.want(song, self.picture, now)
    }

    pub fn want_small(&mut self, song: SongId, now: u64) -> bool {
        self.small.want(song, self.picture, now)
    }

    pub fn cover_came(&mut self, song: SongId, cover: Option<Cover>) {
        self.covers.answer(song, cover);
    }

    pub fn small_came(&mut self, song: SongId, columns: Option<Arc<[Column]>>) {
        self.small.answer(song, columns);
    }

    pub fn cover(&self, song: SongId) -> Option<&Cover> {
        self.covers.get(song)?.as_ref()
    }
}
