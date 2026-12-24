//! A stick with songs that are made here.

use super::{Folder, RATE, wav};
use deck_bench::tracks::places;
use decks_store::{Ready, publish};
use decks_types::{AudioId, Damage, Grid, Library, Song};
use std::fs;

/// The places of a song begin so many after those of the song before it.
pub const SONG: u64 = 1_000_000;

/// A WAV file with the places from here on.
pub fn sound(from: u64, seconds: u64) -> Vec<u8> {
    wav(RATE, 2, places(from, (seconds * u64::from(RATE)) as usize).as_flattened())
}

/// A stick as the Mac writes it, with songs whose frames say where they are.
pub struct Stick {
    pub folder: Folder,
    library: Library,
}

impl Stick {
    /// Songs with a name and a number of seconds. Each frame says where it is, see `SONG`.
    /// The Mac has found 120 beats per minute in each, with a beat at 0.
    pub fn new(songs: &[(&str, u64)]) -> Stick {
        let folder = Folder::new();
        fs::create_dir_all(folder.path("stick/DECKS/MUSIC")).unwrap();
        let mut stick = Stick { folder, library: Library { stick: 7, decoder: 1, ..Library::default() } };
        for (at, (title, seconds)) in songs.iter().enumerate() {
            let file = sound(at as u64 * SONG, *seconds);
            let place = format!("DECKS/MUSIC/{at}.wav");
            fs::write(stick.file(at), &file).unwrap();
            stick.library.songs.push(Song {
                id: AudioId([at as u8 + 1; 16]),
                place,
                size: file.len() as u64,
                sum: *blake3::hash(&file).as_bytes().first_chunk().unwrap(),
                title: title.to_string(),
                artist: String::new(),
                album: String::new(),
                genre: String::new(),
                seconds: *seconds as f64,
                found_grid: Some(Grid { bpm: 120.0, first: 0.0, bar: true }),
                beats_doubt: false,
                bar_doubt: false,
                found_key: None,
                key_doubt: false,
                damage: Damage::default(),
                added: 0,
            });
        }
        stick.library.number = 1;
        let ready = Ready::test_folder(stick.folder.path("stick").as_ref()).unwrap();
        publish(&ready, &stick.library).unwrap();
        stick
    }

    pub fn file(&self, song: usize) -> String {
        self.folder.path(&format!("stick/DECKS/MUSIC/{song}.wav"))
    }
}
