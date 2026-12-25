//! Writes a folder as our Mac app would, for the tests and for the pictures. All of it is calculated music.
//!
//! ```sh
//! bun test/music.js MUSIC
//! cargo run --release -p deck-shelf --example make_stick -- MUSIC FOLDER    # the 5,000 songs of the prototype
//! cargo run --release -p deck-shelf --example make_stick -- 50000 FOLDER    # so many made-up songs, without music
//! ```
//!
//! Only a few of the 5,000 songs have a file. The others are in the library, and can't be loaded.

use deck_catalogue::{By, Catalogue, What};
use decks_store::{Load, Ready};
use decks_types::{AudioId, Damage, Grid, Key, Library, Playlist, Song};
use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The playlists of the prototype, in its order.
const PLAYLISTS: [&str; 7] =
    ["New this week", "Warm-up", "Rollers", "Peak time", "Closing", "Dubs and tools", "Vinyl rips"];

fn main() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &all[..] else { return Err("say MUSIC or a number of songs, and a FOLDER".into()) };
    std::fs::create_dir_all(to)?;
    let stick = Ready::test_folder(Path::new(to))?;
    let songs = match from.parse() {
        Ok(songs) => {
            decks_store::publish(&stick, &decks_store::made_up::library(1, songs))?;
            songs
        }
        Err(_) => write(&stick, Path::new(from))?,
    };
    println!("{songs} songs in {to}");
    Ok(())
}

fn write(stick: &Ready, music: &Path) -> Result<usize, Box<dyn Error>> {
    let text = std::fs::read_to_string(music.join("songs.tsv"))?;
    let (mut songs, mut files, mut names) = (Vec::new(), Vec::new(), Vec::new());
    for line in text.lines() {
        let columns: Vec<&str> = line.split('\t').collect();
        let [number, title, artist, album, genre, bpm, key, seconds, first, added, lists, file] = columns[..] else {
            return Err(format!("this line has another number of columns: {line}").into());
        };
        let sum = blake3::hash(number.as_bytes());
        let id = AudioId(*sum.as_bytes().first_chunk().ok_or("no id")?);
        songs.push(Song {
            id,
            place: format!("DECKS/MUSIC/none/{number}.flac"),
            size: 0,
            sum: [0; 16],
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            genre: genre.into(),
            seconds: seconds.parse()?,
            found_grid: Some(Grid { bpm: bpm.parse()?, first: first.parse()?, bar: true }),
            beats_doubt: false,
            bar_doubt: false,
            found_key: Key::parse(key),
            key_doubt: false,
            damage: Damage::default(),
            added: added.parse()?,
        });
        files.push((!file.is_empty()).then(|| music.join("music").join(file)));
        names.push(lists);
    }

    // The songs with a file go through the same `fill` as on the Mac: it finds their place, their length and their sum.
    let mut waves: HashMap<AudioId, Vec<u8>> = HashMap::new();
    let (mut some, mut paths): (Vec<Song>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    for (song, file) in songs.iter().zip(&files) {
        let Some(file) = file else { continue };
        let (track, outcome) = deck_decode::open(file)?.wait();
        println!("{} - {}: {:?}", song.artist, song.title, outcome);
        waves.insert(song.id, decks_wave::draw(&track).to_bytes());
        some.push(song.clone());
        paths.push(file.clone());
    }
    let load = Load {
        library: Library { decoder: 1, songs: some, ..Library::default() },
        files: paths,
        wave: &|id| waves.get(&id).cloned(),
        still: &|_, _| true,
        last: 0,
    };
    let filled = decks_store::fill(stick, &load, &AtomicBool::new(false), &mut |_| {})?;
    if !filled.failed.is_empty() {
        return Err(format!("these can't be copied: {:?}", filled.failed).into());
    }

    let copied: HashMap<AudioId, Song> = filled.library.songs.into_iter().map(|song| (song.id, song)).collect();
    for song in &mut songs {
        if let Some(copied) = copied.get(&song.id) {
            *song = copied.clone();
        }
    }
    let library = Library {
        stick: filled.library.stick,
        number: filled.library.number + 1,
        decoder: 1,
        playlists: playlists(&songs, &names),
        songs,
        corrections: Vec::new(),
    };
    decks_store::publish(stick, &library)?;
    Ok(library.songs.len())
}

/// By title, as the prototype shows them.
fn playlists(songs: &[Song], names: &[&str]) -> Vec<Playlist> {
    let titles = songs.iter().map(|song| deck_catalogue::Song { title: song.title.clone(), ..Default::default() });
    let order = Catalogue::new(titles.collect(), Vec::new()).list(What::All, Some(By::Title), false);
    let holds = |id: &u32, list: &str| names.get(*id as usize).is_some_and(|names| names.split(';').any(|n| n == list));
    PLAYLISTS
        .map(|list| Playlist { name: list.into(), songs: order.iter().copied().filter(|id| holds(id, list)).collect() })
        .into()
}
