//! The rules I1 and I4 of `../../SPEC.md`: what changes the id of a song, and what doesn't. The files come from the engine's own tests. The tags are
//! written here, byte by byte, so that the test doesn't need another program.

mod common;

use common::{engine_file, folder, put, song};
use decks_analyse::{Identity, MUSIC, identify};
use std::path::Path;

fn first_frames(path: &Path) -> (u32, u64, Vec<[f32; 2]>) {
    let (track, _) = deck_decode::open(path).unwrap().wait();
    let mut frames = vec![[0.0; 2]; 6000];
    track.read(0, &mut frames);
    (track.rate(), track.len().unwrap(), frames)
}

/// A picture that looks like MP3 sound inside: the start of a frame, again and again.
fn picture() -> Vec<u8> {
    [0xff, 0xfb, 0x90, 0x64, 1, 2, 3, 4].repeat(3000)
}

fn big(n: usize) -> [u8; 4] {
    (n as u32).to_be_bytes()
}

fn little(n: usize) -> [u8; 4] {
    (n as u32).to_le_bytes()
}

/// ID3v2.3, with a title, an artist and a picture.
fn id3(title: &str) -> Vec<u8> {
    let frame = |name: &[u8], inside: &[u8]| [name, &big(inside.len()), &[0, 0], inside].concat();
    let text = |name: &[u8], text: &str| frame(name, &[&[0], text.as_bytes()].concat());
    let cover = frame(b"APIC", &[&b"\0image/jpeg\0\x03\0"[..], &picture()].concat());
    let inside = [text(b"TIT2", title), text(b"TPE1", "Someone"), text(b"TALB", "Album"), cover].concat();
    let size = [21, 14, 7, 0].map(|shift| (inside.len() >> shift & 0x7f) as u8);
    [b"ID3\x03\0\0", &size[..], &inside].concat()
}

/// APE version 2, as some programs put it at the end of an MP3.
fn ape() -> Vec<u8> {
    let item = |name: &str, kind: usize, inside: &[u8]| {
        [&little(inside.len())[..], &little(kind), name.as_bytes(), &[0], inside].concat()
    };
    let items = [item("Title", 0, b"From APE"), item("Cover Art (Front)", 2, &picture())].concat();
    let edge = |flags: u32| {
        [&b"APETAGEX"[..], &little(2000), &little(items.len() + 32), &little(2), &flags.to_le_bytes(), &[0; 8]].concat()
    };
    [edge(0xa000_0000), items.clone(), edge(0x8000_0000)].concat()
}

fn id3v1() -> Vec<u8> {
    let mut tag = b"TAGOld title".to_vec();
    tag.resize(128, 0);
    tag
}

fn lyrics3() -> Vec<u8> {
    let inside = [&b"LYRICSBEGININD00002\x3110LYR"[..], &picture()[..999]].concat();
    [&inside[..], format!("{:06}LYRICS200", inside.len()).as_bytes()].concat()
}

/// Adds a piece at the end of a WAV or AIFF, and repairs the length at its start.
fn with_chunk(file: &[u8], name: &[u8], inside: &[u8], number: fn(usize) -> [u8; 4]) -> Vec<u8> {
    let mut file = [file, name, &number(inside.len()), inside].concat();
    if file.len() % 2 == 1 {
        file.push(0);
    }
    let size = number(file.len() - 8);
    file[4..8].copy_from_slice(&size);
    file
}

/// Replaces all blocks of a FLAC after the first one by a title and a picture.
fn retagged_flac(file: &[u8]) -> Vec<u8> {
    let mut sound = 4;
    loop {
        let size = u32::from_be_bytes([0, file[sound + 1], file[sound + 2], file[sound + 3]]) as usize;
        let last = file[sound] & 0x80 != 0;
        sound += 4 + size;
        if last {
            break;
        }
    }
    let text = b"TITLE=New title";
    let tags = [&little(4)[..], b"test", &little(1), &little(text.len()), text].concat();
    let cover = [&big(3)[..], &big(10), b"image/jpeg", &[0; 20], &big(picture().len()), &picture()].concat();
    let block = |kind: u8, inside: &[u8]| [&[kind], &big(inside.len())[1..], inside].concat();
    let mut first = file[..42].to_vec();
    first[4] = 0;
    [first, block(4, &tags), block(0x86, &cover), file[sound..].to_vec()].concat()
}

/// Adds a box at the end of the `moov` box, which must be the last box of the file.
fn with_box(file: &[u8], new: &[u8]) -> Vec<u8> {
    let at = file.windows(4).rposition(|name| name == b"moov").unwrap() - 4;
    let size = u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!(at + size, file.len(), "moov is the last box");
    let mut file = [file, new].concat();
    file[at..at + 4].copy_from_slice(&big(size + new.len()));
    file
}

fn atom(name: &[u8], inside: &[u8]) -> Vec<u8> {
    [&big(inside.len() + 8)[..], name, inside].concat()
}

/// What iTunes writes: a title, and how much silence to leave out.
fn itunes(title: &str, silence: Option<&str>) -> Vec<u8> {
    let data = |text: &str| atom(b"data", &[&big(1)[..], &big(0), text.as_bytes()].concat());
    let mut list = atom(b"\xa9nam", &data(title));
    if let Some(silence) = silence {
        let names = [atom(b"mean", b"\0\0\0\0com.apple.iTunes"), atom(b"name", b"\0\0\0\0iTunSMPB")].concat();
        list.extend(atom(b"----", &[names, data(silence)].concat()));
    }
    let handler = atom(b"hdlr", &[&[0; 8][..], b"mdirappl", &[0; 9]].concat());
    atom(b"udta", &atom(b"meta", &[&[0; 4][..], &handler, &atom(b"ilst", &list)].concat()))
}

/// Checks that the id, the length and the first frames are the same after a change of the file.
fn same(folder: &Path, old: &str, name: &str, bytes: &[u8]) -> Identity {
    let (before, new) = (engine_file(old), put(folder, name, bytes));
    let (was, is) = (identify(&before).unwrap(), identify(&new).unwrap_or_else(|why| panic!("{name}: {why}")));
    assert_eq!(is.id, was.id, "{name}: the id changed");
    assert!((is.seconds - was.seconds).abs() < 1e-9, "{name}: {} and {}", is.seconds, was.seconds);
    let (a, b) = (first_frames(&before), first_frames(&new));
    assert_eq!((a.0, a.2), (b.0, b.2), "{name}: the first frames moved");
    is
}

#[test]
fn new_tags_and_pictures_change_nothing() {
    let folder = folder("tags");
    let read = |name: &str| std::fs::read(engine_file(name)).unwrap();
    for old in ["mp3_xing.mp3", "mp3_noxing.mp3"] {
        let mp3 = read(old);
        let new = same(&folder, old, "a.mp3", &[id3("New title"), mp3.clone()].concat());
        assert_eq!((new.title.as_str(), new.artist.as_str(), new.album.as_str()), ("New title", "Someone", "Album"));
        assert_eq!(same(&folder, old, "b.mp3", &[mp3.clone(), id3v1()].concat()).title, "Old title");
        assert_eq!(same(&folder, old, "c.mp3", &[mp3.clone(), ape()].concat()).title, "From APE");
        let all = [id3("Best title"), mp3.clone(), ape(), lyrics3(), id3v1()].concat();
        assert_eq!(same(&folder, old, "d.mp3", &all).title, "Best title");
        assert_eq!(same(&folder, old, "No tags at all.mp3", &mp3).title, "No tags at all");
    }
    let aac = read("aac_adts.aac");
    assert_eq!(same(&folder, "aac_adts.aac", "a.aac", &[id3("New title"), aac.clone()].concat()).title, "New title");
    assert_eq!(same(&folder, "aac_adts.aac", "b.aac", &[aac, ape(), id3v1()].concat()).title, "From APE");
    let flac = same(&folder, "flac_s16.flac", "a.flac", &retagged_flac(&read("flac_s16.flac")));
    assert_eq!(flac.title, "New title");
    let wave = read("wav_s16.wav");
    let tagged = with_chunk(&wave, b"id3 ", &id3("New title"), little);
    let new = same(&folder, "wav_s16.wav", "a.wav", &tagged);
    assert_eq!((new.title.as_str(), new.artist.as_str()), ("New title", "Someone"));
    let info = with_chunk(&wave, b"LIST", b"INFOINAM\x0a\0\0\0New title\0IART\x03\0\0\0Me\0\0", little);
    let new = same(&folder, "wav_s16.wav", "b.wav", &info);
    assert_eq!((new.title.as_str(), new.artist.as_str()), ("New title", "Me"));
    let aiff = with_chunk(&read("aiff_s16.aiff"), b"ID3 ", &id3("New title"), big);
    assert_eq!(same(&folder, "aiff_s16.aiff", "a.aiff", &aiff).title, "New title");
    for old in ["aac_m4a.m4a", "alac_s16.m4a"] {
        let new = same(&folder, old, "a.m4a", &with_box(&read(old), &itunes("New title", None)));
        assert_eq!(new.title, "New title");
    }
}

#[test]
fn another_silence_at_the_start_gives_another_song() {
    let folder = folder("silence");
    // The LAME part of the first frame of an MP3 says how much, in 12 bits.
    let mut mp3 = std::fs::read(engine_file("mp3_xing.mp3")).unwrap();
    let lame = mp3.windows(4).position(|name| name == b"Info" || name == b"Xing").unwrap() + 120;
    assert!(mp3[lame..].starts_with(b"Lavc"));
    let silence = u16::from(mp3[lame + 21]) << 4 | u16::from(mp3[lame + 22]) >> 4;
    let new = silence - 200;
    mp3[lame + 21] = (new >> 4) as u8;
    mp3[lame + 22] = (new << 4) as u8 | mp3[lame + 22] & 15;
    let (old, new) = (engine_file("mp3_xing.mp3"), put(&folder, "a.mp3", &mp3));
    assert_ne!(identify(&old).unwrap().id, identify(&new).unwrap().id);
    assert_eq!(first_frames(&old).2[..5000], first_frames(&new).2[200..5200], "the sound starts 200 frames later");

    let old = engine_file("aac_m4a.m4a");
    let text = " 00000000 00000300 000001C0 0000000000005000";
    let new = put(&folder, "a.m4a", &with_box(&std::fs::read(&old).unwrap(), &itunes("Title", Some(text))));
    assert_ne!(identify(&old).unwrap().id, identify(&new).unwrap().id);
    assert_eq!(first_frames(&old).2[..5000], first_frames(&new).2[256..5256], "1024 frames less 768");
}

#[test]
fn another_piece_of_sound_gives_another_song() {
    let folder = folder("sound");
    let all = ["aac_adts.aac", "aac_m4a.m4a", "aiff_s16.aiff", "alac_s16.m4a", "flac_s16.flac", "flac_s24.flac"];
    let all = all.into_iter().chain(["mp3_noxing.mp3", "mp3_xing.mp3", "mono_s16.wav", "wav_s16.wav", "wav_f32.wav"]);
    let mut ids = Vec::new();
    for name in all {
        let identity = identify(&engine_file(name)).unwrap();
        assert!(!ids.contains(&identity.id), "{name}");
        ids.push(identity.id);
        let mut bytes = std::fs::read(engine_file(name)).unwrap();
        // In the middle of the file there is always sound.
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        assert_ne!(identify(&put(&folder, name, &bytes)).unwrap().id, identity.id, "{name}");
    }
    // The same numbers at another speed are another song.
    let mut faster = song(1);
    faster[24..28].copy_from_slice(&48_000_u32.to_le_bytes());
    let [a, b] = [song(1), faster].map(|bytes| identify(&put(&folder, "x.wav", &bytes)).unwrap().id);
    assert_ne!(a, b);
}

#[test]
fn the_length_is_the_one_of_the_decoder() {
    for file in std::fs::read_dir(engine_file("")).unwrap().map(|file| file.unwrap().path()) {
        if file.extension().is_some_and(|ending| ending != "md") {
            let (rate, frames, _) = first_frames(&file);
            let seconds = identify(&file).unwrap().seconds;
            assert!((seconds - frames as f64 / f64::from(rate)).abs() < 1e-3, "{file:?}: {seconds}, {frames} frames");
        }
    }
}

/// When one of these changes, all songs in all libraries lose their answers and their corrections.
#[test]
fn the_ids_stay_the_same_forever() {
    let names = ["mp3_xing.mp3", "mp3_noxing.mp3", "aac_m4a.m4a", "aac_adts.aac", "alac_s16.m4a"];
    let names = names.into_iter().chain(["flac_s16.flac", "wav_s16.wav", "wav_s24.wav", "aiff_s16.aiff"]);
    let ids: Vec<String> = names.map(|name| identify(&engine_file(name)).unwrap().id.to_string()).collect();
    let always = [
        "0b4445cb8bf95b83ec15952b0881459e",
        "f4a9ddef0d36981a52aac8ad8082c7e9",
        "2c0efb71a728eee97114096198acc0a1",
        "ab825ba717c91e44dbd65968bee4a5de",
        "3c6281b07f087b9bb7166a4a9fb60769",
        "a3e6b3901cf0ee6b0ea520bb7593cefc",
        "da42f243c00b7bb6cf5f9ddba1a71e91",
        "a5f7be957d44efa30fdee6bdb60ee971",
        "dbd2474acd61d6d4cfb62ee9e110d3ae",
    ];
    assert_eq!(ids, always);
}

#[test]
fn files_that_arent_music_are_refused() {
    let folder = folder("refused");
    let m4a = std::fs::read(engine_file("aac_m4a.m4a")).unwrap();
    let text = "This is only a text about music. ".repeat(500);
    let bad: [(&str, &[u8]); 5] = [
        ("empty.mp3", b""),
        ("one byte.mp3", b"I"),
        ("text.mp3", text.as_bytes()),
        ("no sound.wav", &song(1)[..44]),
        ("cut.m4a", &m4a[..m4a.len() / 2]),
    ];
    for (name, bytes) in bad {
        let why = identify(&put(&folder, name, bytes)).unwrap_err();
        assert!(why.ends_with('.') && why.len() > 10, "{name}: {why}");
    }
    assert!(identify(&folder.join("nothing.mp3")).is_err());
}

/// A file that no deck can play is refused when it is found, with the kind in the text.
#[test]
fn a_kind_that_the_decoder_cant_play_is_named() {
    let folder = folder("kinds");
    let ogg = [&b"OggS"[..], &[0; 5000]].concat();
    let why = identify(&put(&folder, "a.mp3", &ogg)).unwrap_err();
    assert!(why.contains("Ogg") && why.ends_with('.'), "{why}");
}

/// I4: the files of the owner are only read. Not even the time of the last change moves.
#[test]
fn the_files_are_only_read() {
    let folder = folder("only read");
    for file in std::fs::read_dir(engine_file("")).unwrap().map(|file| file.unwrap().path()) {
        if file.extension().is_some_and(|ending| MUSIC.contains(&ending.to_str().unwrap())) {
            let copy = put(&folder, file.file_name().unwrap().to_str().unwrap(), &std::fs::read(&file).unwrap());
            let mut rights = copy.metadata().unwrap().permissions();
            rights.set_readonly(true);
            std::fs::set_permissions(&copy, rights).unwrap();
            let before = copy.metadata().unwrap();
            identify(&copy).unwrap();
            let after = copy.metadata().unwrap();
            assert_eq!((before.modified().unwrap(), before.len()), (after.modified().unwrap(), after.len()));
            assert!(std::fs::read(&copy).unwrap() == std::fs::read(&file).unwrap());
        }
    }
    let count = std::fs::read_dir(&folder).unwrap().count();
    assert_eq!(count, 16, "nothing new in the folder of the music");
}
