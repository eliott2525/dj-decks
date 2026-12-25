//! Writes the songs of a plan on a stick, as the Mac would: WAV files, and the library with the beats of each one.

use crate::plan::{self, Song};
use crate::songs;
use decks_store::{Ready, publish};
use decks_types::{AudioId, Damage, Grid, Library};
use mixer_core::Channel;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::Path;

/// The bytes before the sound of a WAV file with 16 bits.
fn head(rate: u32, frames: u64) -> Result<Vec<u8>, String> {
    let size = u32::try_from(frames * 4).ok().filter(|size| *size < u32::MAX - 36);
    let size = size.ok_or("a song is too long for a WAV file")?;
    let mut head = Vec::new();
    head.extend(b"RIFF");
    head.extend((size + 36).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16_u32.to_le_bytes());
    // Whole numbers, two sides.
    head.extend([1_u16, 2].map(u16::to_le_bytes).as_flattened());
    head.extend([rate, rate * 4].map(u32::to_le_bytes).as_flattened());
    // Bytes in a frame, bits in a number.
    head.extend([4_u16, 16].map(u16::to_le_bytes).as_flattened());
    head.extend(b"data");
    head.extend(size.to_le_bytes());
    Ok(head)
}

/// Writes one song. Gives its length in bytes and the first half of its checksum.
fn write_song(song: &Song, path: &Path) -> Result<(u64, [u8; 16]), String> {
    let cant = |err| format!("can't write '{}': {err}", path.display());
    let mut file = BufWriter::with_capacity(1 << 20, File::create(path).map_err(cant)?);
    let mut sum = blake3::Hasher::new();
    let mut size = 0;
    let mut failed = None;
    let mut write = |bytes: &[u8]| {
        sum.update(bytes);
        size += bytes.len() as u64;
        if failed.is_none() {
            failed = file.write_all(bytes).err();
        }
    };
    write(&head(songs::rate(song), songs::frames(song))?);
    let mut bytes = Vec::new();
    songs::calculate(song, |part| {
        bytes.clear();
        bytes.extend(part.as_flattened().iter().flat_map(|x| x.to_le_bytes()));
        write(&bytes);
    });
    if let Some(err) = failed.or_else(|| file.flush().err()) {
        return Err(cant(err));
    }
    let sum = sum.finalize();
    let [half, _] = sum.as_bytes().as_chunks::<16>().0 else { return Err("no checksum".into()) };
    Ok((size, *half))
}

/// Writes these songs into the folder, which is made when it isn't there. It holds a beat of a song in memory at a time.
pub fn write<'a>(folder: &Path, songs: impl IntoIterator<Item = &'a Song>) -> Result<(), String> {
    let music = folder.join("DECKS/MUSIC");
    std::fs::create_dir_all(&music).map_err(|err| format!("can't make '{}': {err}", music.display()))?;
    let mut library = Library { stick: 7, number: 1, decoder: 1, ..Library::default() };
    for (number, song) in songs.into_iter().enumerate() {
        let place = format!("DECKS/MUSIC/{number:03}.wav");
        let (size, sum) = write_song(song, &folder.join(&place))?;
        library.songs.push(decks_types::Song {
            id: AudioId(sum),
            place,
            size,
            sum,
            title: song.name.clone(),
            artist: String::new(),
            album: String::new(),
            genre: String::new(),
            seconds: song.seconds,
            found_grid: Some(Grid { bpm: song.bpm, first: song.first, bar: true }),
            beats_doubt: false,
            bar_doubt: false,
            found_key: None,
            key_doubt: false,
            damage: Damage::default(),
            added: 0,
        });
    }
    let stick = Ready::test_folder(folder).map_err(|problem| problem.to_string())?;
    publish(&stick, &library).map_err(|problem| problem.to_string())
}

/// `sets stick seed=7 minutes=120 trouble=random:6 FOLDER-A FOLDER-B`: the sticks of player A and of player B in this plan.
/// Without the second folder, only the one of player A.
pub fn word(words: &[String]) -> Result<(), String> {
    let (plan, folders) = plan::read(words)?;
    if !(1..=2).contains(&folders.len()) {
        return Err("it needs a folder for the stick of player A and one for player B".into());
    }
    let one = |(folder, on): (&String, Channel)| {
        let songs = plan.songs.iter().filter(|song| song.on == on);
        let count = songs.clone().count();
        write(Path::new(folder), songs)?;
        println!("{count} songs on the stick of player {on:?}: {folder}");
        Ok(())
    };
    // One after the other would take twice as long.
    std::thread::scope(|scope| {
        let all: Vec<_> = folders.iter().zip([Channel::A, Channel::B]).map(|to| scope.spawn(move || one(to))).collect();
        all.into_iter().try_for_each(|one| one.join().map_err(|_| "writing a stick stopped")?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stick_has_the_same_sound_and_the_exact_beats() {
        let folder = std::env::temp_dir().join(format!("sets-stick-{}", std::process::id()));
        let song = |n: u64| Song {
            name: format!("song {n:02}"),
            seed: n,
            bpm: 124.1 + 0.2 * n as f64,
            first: 0.1 + 0.2,
            seconds: 5.0,
            on: Channel::B,
        };
        let songs = [song(1), song(2)];
        write(&folder, &songs).unwrap();
        let read = decks_store::read(&folder).unwrap();
        for (on_stick, song) in read.library.songs.iter().zip(&songs) {
            let grid = on_stick.found_grid.unwrap();
            assert_eq!((grid.bpm.to_bits(), grid.first.to_bits()), (song.bpm.to_bits(), song.first.to_bits()));
            let bytes = std::fs::read(folder.join(&on_stick.place)).unwrap();
            assert_eq!(
                (bytes.len() as u64, bytes[40..44].to_vec()),
                (on_stick.size, (songs::frames(song) as u32 * 4).to_le_bytes().to_vec())
            );
            assert_eq!(blake3::hash(&bytes).as_bytes()[..16], on_stick.sum);
            let mut at = 44;
            songs::calculate(song, |part| {
                for x in part.as_flattened() {
                    assert_eq!(bytes[at..at + 2], x.to_le_bytes());
                    at += 2;
                }
            });
            assert_eq!(at, bytes.len());
        }
        assert_eq!(read.library.songs.len(), 2);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
