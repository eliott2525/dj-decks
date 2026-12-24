//! Our own small format: a library as bytes, one thing after the other. It has no checksum. [`crate::copies`] puts one
//! around it, and only gives bytes to [`library_from`] that are exactly the ones that were written.

use library_types::{AudioId, Correction, Device, Field, Grid, Key, Library, Playlist, Song, What};

/// Goes up when the format changes.
const VERSION: u32 = 1;

pub fn library_to(library: &Library) -> Vec<u8> {
    let mut to = Vec::with_capacity(library.songs.len() * 220 + 1000);
    put_u32(&mut to, VERSION);
    put_u64(&mut to, library.number);
    put_u32(&mut to, library.songs.len() as u32);
    for song in &library.songs {
        to.extend(song.id.0);
        for text in [&song.place, &song.title, &song.artist, &song.album, &song.genre] {
            put_text(&mut to, text);
        }
        put_f64(&mut to, song.seconds);
        put_grid(&mut to, song.found_grid);
        put_key(&mut to, song.found_key);
        to.push(u8::from(song.grid_doubt) | u8::from(song.key_doubt) << 1);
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

/// `None` when these bytes aren't a library of this version.
pub fn library_from(bytes: &[u8]) -> Option<Library> {
    let mut from = From(bytes);
    if from.u32()? != VERSION {
        return None;
    }
    let number = from.u64()?;
    let songs = from.list(|from| {
        Some(Song {
            id: AudioId(from.array()?),
            place: from.text()?,
            title: from.text()?,
            artist: from.text()?,
            album: from.text()?,
            genre: from.text()?,
            seconds: from.f64()?,
            found_grid: from.grid()?,
            found_key: from.key()?,
            // Both doubts are in one byte. The lines below take it apart.
            grid_doubt: from.0.first()? & 1 != 0,
            key_doubt: from.u8()? & 2 != 0,
            added: from.u32()?,
        })
    })?;
    let playlists = from.list(|from| Some(Playlist { name: from.text()?, songs: from.list(From::u32)? }))?;
    let corrections = from.list(From::correction)?;
    from.0.is_empty().then_some(Library { number, songs, playlists, corrections })
}

pub fn put_u32(to: &mut Vec<u8>, x: u32) {
    to.extend(x.to_le_bytes());
}

pub fn put_u64(to: &mut Vec<u8>, x: u64) {
    to.extend(x.to_le_bytes());
}

fn put_f64(to: &mut Vec<u8>, x: f64) {
    // -0 becomes 0. They are equal, but SQLite doesn't keep the difference, and the bytes are compared too.
    to.extend((x + 0.0).to_le_bytes());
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
    to.push(key.map_or(0, |key| 1 + 2 * key.tonic + u8::from(key.minor)));
}

pub fn put_correction(to: &mut Vec<u8>, correction: &Correction) {
    to.extend(correction.id.0);
    put_u64(to, correction.count);
    put_u32(to, correction.by.0);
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

    fn list<T>(&mut self, one: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.u32()? as usize;
        // Each thing takes at least 4 bytes, so a wrong count can't reserve much memory.
        let mut list = Vec::with_capacity(count.min(self.0.len() / 4));
        for _ in 0..count {
            list.push(one(self)?);
        }
        Some(list)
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
            x => Some(Key { tonic: (x - 1) / 2, minor: (x - 1) % 2 == 1 }),
        })
    }

    pub fn correction(&mut self) -> Option<Correction> {
        let id = AudioId(self.array()?);
        let count = self.u64()?;
        let by = Device(self.u32()?);
        let what = match self.u8()? {
            0 => What::Grid(self.grid()?),
            1 => What::Key(self.key()?),
            2 => What::Found(Field::Grid),
            3 => What::Found(Field::Key),
            _ => return None,
        };
        Some(Correction { id, what, count, by })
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
    fn wrong_bytes_never_panic() {
        let bytes = library_to(&made_up::library(5, 12));
        for i in 0..bytes.len() {
            assert_eq!(library_from(&bytes[..i]), None);
            let mut wrong = bytes.clone();
            wrong[i] ^= 0xff;
            let _ = library_from(&wrong);
        }
    }
}
