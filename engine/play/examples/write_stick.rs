//! Writes a stick for `loading-on-images.sh`: the library that the Mac would write, without the Mac.
//!   write_stick FOLDER FILE...
//! Each file is a song with its own name. 120 beats per minute are "found" in it, with a beat at 0.

use decks_store::{Ready, publish};
use decks_types::{AudioId, Damage, Grid, Library, Song};
use std::error::Error;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let top = args.next().ok_or("it needs a folder and files")?;
    fs::create_dir_all(top.join("DECKS/MUSIC"))?;
    let mut library = Library { stick: 7, number: 1, decoder: 1, ..Library::default() };
    for (number, from) in (1..).zip(args) {
        let file = fs::read(&from)?;
        let end = from.extension().unwrap_or_default().to_string_lossy();
        let place = format!("DECKS/MUSIC/{number}.{end}");
        fs::write(top.join(&place), &file)?;
        library.songs.push(Song {
            id: AudioId([number; 16]),
            place,
            size: file.len() as u64,
            sum: *blake3::hash(&file).as_bytes().first_chunk().ok_or("no checksum")?,
            title: from.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            artist: String::new(),
            album: String::new(),
            genre: String::new(),
            seconds: 0.0,
            found_grid: Some(Grid { bpm: 120.0, first: 0.0, bar: true }),
            beats_doubt: false,
            bar_doubt: false,
            found_key: None,
            key_doubt: false,
            damage: Damage::default(),
            added: 0,
        });
    }
    publish(&Ready::test_folder(&top)?, &library).map_err(|problem| problem.to_string())?;
    Ok(())
}
