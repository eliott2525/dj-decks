//! How long the commands of a playlist take in a large library of made-up songs. The program on the Mac reads all
//! playlists again after each command, so that counts too.
//!
//! ```sh
//! cargo run --release -p decks-home --example sorting -- SONGS
//! ```

use decks_home::{Home, Problem};
use decks_types::AudioId;
use std::time::{Duration, Instant};

const FILL: &str = "
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
    INSERT INTO songs (id, added, title, artist, album, genre, seconds)
    SELECT randomblob(16), i, 'Title ' || i, 'Artist ' || (i % 900), 'Album ' || (i % 4000), 'House', 300 FROM n";
const FILES: &str = "
    INSERT INTO files (path, id, there, title, artist, album, genre, seconds, size, modified, entry, inode)
    SELECT CAST('/music/Crate ' || (nr % 300) || '/' || nr || '.mp3' AS BLOB), id, 1, title, artist, album, genre,
    seconds, 9000000, 1, 1, nr FROM songs";

fn main() -> Result<(), Problem> {
    let songs: u32 = std::env::args().nth(1).and_then(|songs| songs.parse().ok()).unwrap_or(50_000);
    let dir = std::env::temp_dir().join(format!("decks-sorting-{}", std::process::id()));
    drop(Home::open(&dir)?);
    let db = rusqlite::Connection::open(dir.join("library.sqlite"))?;
    db.execute("INSERT INTO folders (path) VALUES (CAST('/music' AS BLOB))", [])?;
    db.execute(FILL, [songs])?;
    db.execute(FILES, [])?;
    drop(db);

    let mut home = Home::open(&dir)?;
    let ids: Vec<AudioId> = home.entries()?.into_iter().map(|entry| entry.song.id).collect();
    for list in ids.chunks(ids.len().div_ceil(100)) {
        home.make_list("Mine", &list[..list.len().min(200)])?;
    }
    let first = home.own_lists()?.remove(0);
    let mut commands = Vec::new();
    let mut reads = Vec::new();
    for n in 0..200 {
        let begun = Instant::now();
        home.move_in_list(first.id, &[first.items[n % first.items.len()].number], None)?;
        commands.push(begun.elapsed());
        let begun = Instant::now();
        assert_eq!(home.lists()?.len(), 400);
        reads.push(begun.elapsed());
    }
    let say = |what: &str, times: &mut Vec<Duration>| {
        times.sort();
        println!("{what:<24} {:>8.1?} in the middle, {:>8.1?} at most", times[times.len() / 2], times[times.len() - 1]);
    };
    println!("{songs} songs, 100 own playlists of up to 200 songs, 300 folders");
    say("Move one song", &mut commands);
    say("Read all playlists again", &mut reads);
    drop(home);
    std::fs::remove_dir_all(&dir).map_err(|why| Problem(why.to_string()))
}
