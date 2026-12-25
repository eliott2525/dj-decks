//! A stick as our Mac app writes it, with far too many songs and with impossible numbers. The test writes the file of the
//! library itself (`library/store/src/bytes.rs`, version 2), because the app would refuse some of them.
use crate::robot::Robot;
use crate::sounds::{folder, put, text, wav};
use std::fs;
use std::path::Path;

/// One song. Only what the tests change.
struct Entry {
    title: String,
    place: String,
    size: u64,
    sum: [u8; 32],
    seconds: f64,
    /// BPM and the time of the first beat.
    grid: Option<(f64, f64)>,
}

/// Writes the library. The songs of a playlist are numbers in the list of songs.
fn write(top: &Path, songs: &[Entry], lists: &[(String, Vec<u32>)]) {
    let mut to: Vec<u8> = Vec::new();
    let words = |to: &mut Vec<u8>, text: &str| {
        to.extend((text.len() as u32).to_le_bytes());
        to.extend(text.as_bytes());
    };
    to.extend(7_u64.to_le_bytes());
    to.extend(1_u64.to_le_bytes());
    to.extend(1_u32.to_le_bytes());
    to.extend((songs.len() as u32).to_le_bytes());
    for (n, song) in songs.iter().enumerate() {
        to.extend((n as u128 + 1).to_le_bytes());
        to.extend(song.size.to_le_bytes());
        to.extend(&song.sum[..16]);
        for text in [&song.place, &song.title, &format!("Artist {}", n % 9000), "Album", "House"] {
            words(&mut to, text);
        }
        to.extend(song.seconds.to_le_bytes());
        match song.grid {
            None => to.push(0),
            Some((bpm, first)) => {
                to.push(2);
                to.extend(bpm.to_le_bytes());
                to.extend(first.to_le_bytes());
            }
        }
        to.push(1 + (n % 24) as u8);
        to.push(0);
        to.extend(0_f64.to_le_bytes());
        to.extend((20_000 + n as u32 % 400).to_le_bytes());
    }
    to.extend((lists.len() as u32).to_le_bytes());
    for (name, songs) in lists {
        words(&mut to, name);
        to.extend((songs.len() as u32).to_le_bytes());
        songs.iter().for_each(|song| to.extend(song.to_le_bytes()));
    }
    to.extend(0_u32.to_le_bytes());
    // The seal before it.
    let mut file = b"DJDECKSL".to_vec();
    file.extend(2_u32.to_le_bytes());
    file.extend(1_u64.to_le_bytes());
    file.extend((to.len() as u64).to_le_bytes());
    file.extend(sum(&to));
    let seal = sum(&file);
    file.extend(&seal[..8]);
    file.extend(to);
    put(top, "DECKS/LIBRARY.1", &file);
}

/// F1, F3, L2: 50,000 songs and 5,000 playlists on a prepared stick. One of them holds each song, and the longest list
/// can be walked, sorted and searched.
#[test]
fn fifty_thousand_songs_and_five_thousand_playlists_on_a_stick() {
    let top = folder("many_on_a_stick");
    let music = wav(20.0);
    let (size, sum) = (music.len() as u64, sum(&music));
    let songs: Vec<Entry> = (0..50_000)
        .map(|n| Entry {
            title: format!("song {n:05}"),
            place: format!("DECKS/MUSIC/{:02X}/{n:05}.wav", n % 256),
            size,
            sum,
            seconds: 20.0,
            grid: Some((125.0, 0.0)),
        })
        .collect();
    for n in [0, 25_000, 49_999] {
        put(&top, &songs[n].place, &music);
    }
    let mut lists: Vec<(String, Vec<u32>)> =
        (0..4999).map(|n| (format!("list {n:04}"), (0..10).map(|k| (n * 10 + k) % 50_000).collect())).collect();
    lists.push(("list with all".into(), (0..50_000).rev().collect()));
    write(&top, &songs, &lists);
    let mut robot = Robot::start(&["--stick", &text(&top), "--clock", "real"]);
    let mut looks = 0;
    while robot.state().text("/source/is") != "ready" {
        looks += 1;
        assert!(looks < 300, "it reads for ever: {:?}", robot.state().texts());
        robot.wait(100);
    }
    eprintln!("ready after {looks} looks of 100 ms");
    robot.lists();
    robot.kind("Track");
    assert_eq!(robot.state().count("/list/many"), 50_000);
    robot.all(&["turn 25000", "wait 200"]);
    assert_eq!(robot.state().text("/list/song/title"), "song 25000");
    robot.all(&["tap knob", "wait 1500", "tap play", "wait 500"]);
    let seen = robot.state();
    assert!(seen.plays() && seen.yes("/deck/has_beats"), "{}", seen.at("/deck"));
    robot.lists();
    robot.kind("Playlist");
    assert_eq!(robot.state().count("/list/many"), 5000);
    robot.all(&["turn 4999", "wait 200", "tap knob", "wait 400"]);
    let seen = robot.state();
    assert_eq!((seen.count("/list/many"), seen.text("/list/song/title")), (50_000, "song 49999"));
    // Each column sorts it, and the list stays whole.
    for column in ["BPM", "Key", "Artist"] {
        robot.head(column);
        robot.all(&["turn 100000", "wait 100", "turn -100000", "wait 100"]);
        assert_eq!(robot.state().count("/list/many"), 50_000, "{column}");
    }
    assert!(robot.state().plays());
    robot.search("49999");
    robot.wait(500);
    assert_eq!(robot.state().text("/list/song/title"), "song 49999");
    drop(robot);
    fs::remove_dir_all(&top).expect("away with them");
}

/// Grids, lengths and playlists that no analysis would give. Each song loads, plays, loops and jumps, or is refused. The
/// place stays inside the track, and nothing hangs.
#[test]
fn a_stick_with_impossible_numbers() {
    let top = folder("impossible");
    let music = wav(20.0);
    let (size, right) = (music.len() as u64, sum(&music));
    let (nan, endless) = (f64::NAN, f64::INFINITY);
    let grids = [
        None,
        Some((0.0, 0.0)),
        Some((-120.0, 0.0)),
        Some((1e-9, 0.0)),
        Some((1e9, 0.0)),
        Some((nan, 0.0)),
        Some((endless, 0.0)),
        Some((120.0, nan)),
        Some((120.0, -1e12)),
        Some((120.0, 1e12)),
        Some((120.0, 19.99)),
        Some((20.0, 5.0)),
        Some((999.0, 0.001)),
    ];
    let lengths = [20.0, 0.0, -5.0, nan, endless, 1e300, 3.0];
    let mut songs = Vec::new();
    for (n, grid) in grids.into_iter().enumerate() {
        songs.push(Entry {
            title: format!("grid {n:02}"),
            place: "DECKS/MUSIC/00/song.wav".into(),
            size,
            sum: right,
            seconds: 20.0,
            grid,
        });
    }
    for (n, seconds) in lengths.into_iter().enumerate() {
        let place = "DECKS/MUSIC/00/song.wav".into();
        songs.push(Entry { title: format!("long {n:02}"), place, size, sum: right, seconds, grid: Some((125.0, 0.0)) });
    }
    let places = ["", "../../../../etc/passwd", "/etc/passwd", "DECKS/MUSIC/00", "DECKS/LIBRARY.1"];
    for (n, place) in places.into_iter().enumerate() {
        let title = format!("place {n:02}");
        songs.push(Entry { title, place: place.into(), size, sum: right, seconds: 20.0, grid: None });
    }
    put(&top, "DECKS/MUSIC/00/song.wav", &music);
    let lists = vec![
        ("wrong numbers".into(), vec![0, u32::MAX, 1, 99_999]),
        ("the same song".into(), vec![0; 500]),
        (String::new(), vec![]),
    ];
    write(&top, &songs, &lists);
    let mut robot = Robot::start(&["--stick", &text(&top)]);
    robot.wait(500);
    assert_eq!(robot.state().text("/source/is"), "ready", "{:?}", robot.state().texts());
    robot.lists();
    robot.kind("Track");
    assert_eq!(robot.state().count("/list/many"), songs.len() as i64);
    for (n, song) in songs.iter().enumerate() {
        robot.lists();
        robot.all(&["turn -100", &format!("turn {n}"), "wait 50", "tap knob"]);
        let mut looks = 0;
        while !robot.state().at("/coming").is_null() {
            looks += 1;
            assert!(looks < 100, "it loads for ever\n{}", robot.story());
            robot.wait(50);
        }
        if !robot.state().at("/refused").is_null() || robot.state().at("/deck/track").is_null() {
            robot.wait(4500);
            continue;
        }
        let title = &song.title;
        robot.all(&["wait 300", "tap play", "wait 300", "tap four", "wait 700", "jump 4", "wait 300", "jump -16"]);
        robot.all(&["wait 300", "loop 1", "wait 300", "loop 64", "wait 300", "tap loop-out", "wait 300"]);
        robot.all(&["tap jump-ahead", "wait 200", "tap loop-in", "wait 700", "tap loop-out", "wait 200"]);
        let seen = robot.state();
        let long = seen.number("/deck/length");
        assert!((0.0..=long + 0.001).contains(&seen.place()), "{title}: {}", seen.at("/deck"));
        assert!((long - 20.0).abs() < 0.01, "{title}: {long}");
        robot.all(&["tap waveform", "wait 100"]);
        if robot.deck().plays() {
            robot.all(&["tap play", "wait 200"]);
        }
        assert!(!robot.deck().plays(), "{title}: Play pauses it");
    }
    robot.lists();
    robot.kind("Playlist");
    for n in 0..lists.len() {
        robot.all(&["turn -9", &format!("turn {n}"), "wait 50", "tap knob", "wait 300", "turn 700", "wait 100"]);
        robot.lists();
        robot.kind("Playlist");
    }
}

/// BLAKE3, as its paper describes it, one block at a time. The library has it, and this test may not add a crate.
fn sum(bytes: &[u8]) -> [u8; 32] {
    const START: [u32; 8] =
        [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19];
    const FIRST: u32 = 1;
    const LAST: u32 = 2;
    const PARENT: u32 = 4;
    const ROOT: u32 = 8;
    fn mix(chain: &[u32; 8], block: &[u32; 16], count: u64, length: u32, flags: u32) -> [u32; 8] {
        const ORDER: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
        let mut s = [0; 16];
        s[..8].copy_from_slice(chain);
        s[8..12].copy_from_slice(&START[..4]);
        s[12..].copy_from_slice(&[count as u32, (count >> 32) as u32, length, flags]);
        let mut m = *block;
        let mut turn = |a: usize, b: usize, c: usize, d: usize, x: u32, y: u32| {
            for (word, [far, near]) in [(x, [16, 12]), (y, [8, 7])] {
                s[a] = s[a].wrapping_add(s[b]).wrapping_add(word);
                s[d] = (s[d] ^ s[a]).rotate_right(far);
                s[c] = s[c].wrapping_add(s[d]);
                s[b] = (s[b] ^ s[c]).rotate_right(near);
            }
        };
        for _ in 0..7 {
            for k in 0..4 {
                turn(k, 4 + k, 8 + k, 12 + k, m[2 * k], m[2 * k + 1]);
            }
            for k in 0..4 {
                turn(k, 4 + (k + 1) % 4, 8 + (k + 2) % 4, 12 + (k + 3) % 4, m[8 + 2 * k], m[9 + 2 * k]);
            }
            m = ORDER.map(|from| m[from]);
        }
        std::array::from_fn(|n| s[n] ^ s[n + 8])
    }
    fn words(piece: &[u8]) -> [u32; 16] {
        let mut whole = [0; 64];
        whole[..piece.len()].copy_from_slice(piece);
        std::array::from_fn(|n| u32::from_le_bytes([0, 1, 2, 3].map(|k| whole[4 * n + k])))
    }
    /// The chain of this part of the tree. `root` is only there for the whole.
    fn tree(bytes: &[u8], chunk: u64, root: u32) -> [u32; 8] {
        if bytes.len() <= 1024 {
            let mut chain = START;
            let blocks = bytes.len().div_ceil(64).max(1);
            for n in 0..blocks {
                let piece = &bytes[64 * n..bytes.len().min(64 * n + 64)];
                let ends = if n + 1 == blocks { LAST | root } else { 0 };
                let flags = ends | if n == 0 { FIRST } else { 0 };
                chain = mix(&chain, &words(piece), chunk, piece.len() as u32, flags);
            }
            return chain;
        }
        // The left side is the largest power of two chunks that leaves something for the right.
        let left = 1024 * (((bytes.len() - 1) / 1024 + 1).next_power_of_two() / 2);
        let mut block = [0; 16];
        block[..8].copy_from_slice(&tree(&bytes[..left], chunk, 0));
        block[8..].copy_from_slice(&tree(&bytes[left..], chunk + left as u64 / 1024, 0));
        mix(&START, &block, 0, 64, PARENT | root)
    }
    let mut out = [0; 32];
    for (to, word) in out.chunks_mut(4).zip(tree(bytes, 0, ROOT)) {
        to.copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// The sum of nothing, from the paper of BLAKE3.
#[test]
fn the_sum_is_a_blake3() {
    let hex = |bytes: &[u8]| sum(bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    assert_eq!(hex(b""), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
    assert_eq!(hex(b"abc"), "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");
}
