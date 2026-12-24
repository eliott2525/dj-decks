//! Our own small format: a library as bytes, one thing after the other. It has no checksum and no version.
//! [`crate::copies`] puts both around it, and only gives bytes to [`library_from`] that are exactly the ones that were
//! written.

use decks_types::{
    AudioId, Correction, Damage, Device, Field, Grid, Key, Library, MOST_REPLACED, Playlist, Song, Stamp, What,
};

/// The version of the files on a stick: the library and the corrections. It goes up when one of them changes. It stands
/// in the start of each file, and that start must keep its shape in every later version. So an old program can always
/// see that a file comes from a newer one. It then says so, and never writes over it.
///
/// Version 1 was the trial, which nobody used.
pub const VERSION: u32 = 2;

pub fn library_to(library: &Library) -> Vec<u8> {
    let mut to = Vec::with_capacity(library.songs.len() * 260 + 1000);
    put_u64(&mut to, library.stick);
    put_u64(&mut to, library.number);
    put_u32(&mut to, library.decoder);
    put_u32(&mut to, library.songs.len() as u32);
    for song in &library.songs {
        to.extend(song.id.0);
        put_u64(&mut to, song.size);
        to.extend(song.sum);
        for text in [&song.place, &song.title, &song.artist, &song.album, &song.genre] {
            put_text(&mut to, text);
        }
        put_f64(&mut to, song.seconds);
        put_grid(&mut to, song.found_grid);
        put_key(&mut to, song.found_key);
        let marks = [song.beats_doubt, song.bar_doubt, song.key_doubt, song.damage.cut];
        to.push(marks.iter().rev().fold(0, |byte, &mark| byte << 1 | u8::from(mark)));
        put_f64(&mut to, song.damage.silent);
        put_u32(&mut to, song.added);
    }
    put_u32(&mut to, library.playlists.len() as u32);
    for playlist in &library.playlists {
        put_text(&mut to, &playlist.name);
        put_u32(&mut to, playlist.songs.len() as u32);
        playlist.songs.iter().for_each(|&song| put_u32(&mut to, song));
    }
    put_u32(&mut to, library.corrections.len() as u32);
    library.corrections.iter().for_each(|correction| put_correction(&mut to, correction));
    to
}

/// `None` when these bytes aren't a library.
pub fn library_from(bytes: &[u8]) -> Option<Library> {
    let mut from = From(bytes);
    let (stick, number, decoder) = (from.u64()?, from.u64()?, from.u32()?);
    let songs = from.list(83, From::song)?;
    let playlists = from.list(8, |from| Some(Playlist { name: from.text()?, songs: from.list(4, From::u32)? }))?;
    let corrections = from.list(SHORTEST, From::correction)?;
    from.0.is_empty().then_some(Library { stick, number, decoder, songs, playlists, corrections })
}

pub fn put_u32(to: &mut Vec<u8>, x: u32) {
    to.extend(x.to_le_bytes());
}

pub fn put_u64(to: &mut Vec<u8>, x: u64) {
    to.extend(x.to_le_bytes());
}

fn put_f64(to: &mut Vec<u8>, x: f64) {
    to.extend(x.to_le_bytes());
}

fn put_text(to: &mut Vec<u8>, text: &str) {
    put_u32(to, text.len() as u32);
    to.extend(text.as_bytes());
}

fn put_grid(to: &mut Vec<u8>, grid: Option<Grid>) {
    match grid {
        None => to.push(0),
        Some(grid) => {
            to.push(1 + u8::from(grid.bar));
            put_f64(to, grid.bpm);
            put_f64(to, grid.first);
        }
    }
}

fn put_key(to: &mut Vec<u8>, key: Option<Key>) {
    to.push(key.map_or(0, |key| 1 + 2 * (key.tonic % 12) + u8::from(key.minor)));
}

fn put_stamp(to: &mut Vec<u8>, stamp: Stamp) {
    put_u64(to, stamp.count);
    put_u32(to, stamp.by.0);
}

/// A correction takes at least and at most this many bytes.
pub const SHORTEST: usize = 34;
pub const LONGEST: usize = 51 + 12 * MOST_REPLACED;

pub fn put_correction(to: &mut Vec<u8>, correction: &Correction) {
    to.extend(correction.id.0);
    put_stamp(to, correction.stamp);
    put_u32(to, correction.decoder);
    match correction.what {
        What::Grid(grid) => {
            to.push(0);
            put_grid(to, grid);
        }
        What::Key(key) => {
            to.push(1);
            put_key(to, key);
        }
        What::Found(Field::Grid) => to.push(2),
        What::Found(Field::Key) => to.push(3),
    }
    to.push(correction.replaces.len() as u8);
    correction.replaces.iter().for_each(|&stamp| put_stamp(to, stamp));
}

/// The bytes that are still to be read. Each step gives `None` when there are too few of them, or when they make no
/// sense.
pub struct From<'a>(pub &'a [u8]);

impl From<'_> {
    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }

    fn u8(&mut self) -> Option<u8> {
        self.array().map(|[x]| x)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes)
    }

    fn text(&mut self) -> Option<String> {
        let length = self.u32()? as usize;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        String::from_utf8(text.to_vec()).ok()
    }

    /// `least` is how many bytes one of them takes at least. So a wrong count can't reserve much memory.
    fn list<T>(&mut self, least: usize, one: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.u32()? as usize;
        if count > self.0.len() / least {
            return None;
        }
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            list.push(one(self)?);
        }
        Some(list)
    }

    fn song(&mut self) -> Option<Song> {
        let mut song = Song {
            id: AudioId(self.array()?),
            size: self.u64()?,
            sum: self.array()?,
            place: self.text()?,
            title: self.text()?,
            artist: self.text()?,
            album: self.text()?,
            genre: self.text()?,
            seconds: self.f64()?,
            found_grid: self.grid()?,
            found_key: self.key()?,
            beats_doubt: false,
            bar_doubt: false,
            key_doubt: false,
            damage: Damage::default(),
            added: 0,
        };
        let marks = self.u8().filter(|marks| *marks < 16)?;
        let mark = |number: u8| marks >> number & 1 == 1;
        (song.beats_doubt, song.bar_doubt, song.key_doubt) = (mark(0), mark(1), mark(2));
        song.damage = Damage { cut: mark(3), silent: self.f64()? };
        song.added = self.u32()?;
        Some(song)
    }

    fn grid(&mut self) -> Option<Option<Grid>> {
        Some(match self.u8()? {
            0 => None,
            kind @ (1 | 2) => Some(Grid { bar: kind == 2, bpm: self.f64()?, first: self.f64()? }),
            _ => return None,
        })
    }

    fn key(&mut self) -> Option<Option<Key>> {
        Some(match self.u8()? {
            0 => None,
            x @ 1..=24 => Some(Key { tonic: (x - 1) / 2, minor: (x - 1) % 2 == 1 }),
            _ => return None,
        })
    }

    fn stamp(&mut self) -> Option<Stamp> {
        Some(Stamp { count: self.u64()?, by: Device(self.u32()?) })
    }

    pub fn correction(&mut self) -> Option<Correction> {
        let id = AudioId(self.array()?);
        let stamp = self.stamp()?;
        let decoder = self.u32()?;
        let what = match self.u8()? {
            0 => What::Grid(self.grid()?),
            1 => What::Key(self.key()?),
            2 => What::Found(Field::Grid),
            3 => What::Found(Field::Key),
            _ => return None,
        };
        let count = usize::from(self.u8()?);
        let replaces = (0..count).map(|_| self.stamp()).collect::<Option<_>>()?;
        Some(Correction { id, what, stamp, replaces, decoder })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up;

    #[test]
    fn it_comes_back_exactly() {
        for songs in [0, 1, 500] {
            let library = made_up::library(5, songs);
            let bytes = library_to(&library);
            assert_eq!(library_from(&bytes), Some(library));
        }
    }

    #[test]
    fn a_correction_has_the_length_that_we_say() {
        let stamp = Stamp { count: u64::MAX, by: Device(u32::MAX) };
        let grid = What::Grid(Some(Grid { bpm: 1.0, first: 0.0, bar: true }));
        for (what, replaces, length) in
            [(What::Found(Field::Key), vec![], SHORTEST), (grid, vec![stamp; MOST_REPLACED], LONGEST)]
        {
            let one = Correction { id: AudioId([1; 16]), what, stamp, replaces, decoder: 3 };
            let mut bytes = Vec::new();
            put_correction(&mut bytes, &one);
            assert_eq!(bytes.len(), length);
            assert_eq!(From(&bytes).correction(), Some(one));
        }
    }

    #[test]
    fn wrong_bytes_never_panic() {
        let bytes = library_to(&made_up::library(5, 12));
        for i in 0..bytes.len() {
            assert_eq!(library_from(&bytes[..i]), None);
            for change in [0xff, 0x01, 0x80] {
                let mut wrong = bytes.clone();
                wrong[i] ^= change;
                let _ = library_from(&wrong);
            }
        }
    }
}
