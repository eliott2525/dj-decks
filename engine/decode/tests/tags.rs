//! Tags after the sound of an MP3 or AAC file. They must never be played, and never take a piece of the sound away.

use deck_core::{Frame, SILENCE};
use deck_decode::{Edges, Outcome, edges, open, source};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("files").join(name)
}

fn temp_file(bytes: &[u8]) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tags {}-{id}", std::process::id()));
    fs::write(&file, bytes).unwrap();
    file
}

fn frames(file: &Path) -> (Vec<Frame>, Outcome) {
    let (track, outcome) = open(file).unwrap().wait();
    let mut frames = vec![SILENCE; track.len().unwrap() as usize];
    assert_eq!(track.read(0, &mut frames), 0);
    (frames, outcome)
}

/// A picture that looks like MP3 sound inside: the start of a packet, again and again.
fn picture() -> Vec<u8> {
    [0xff, 0xfb, 0x90, 0x64, 1, 2, 3, 4].repeat(3000)
}

/// APE version 2, or version 1 without a head.
fn ape(head: bool) -> Vec<u8> {
    let little = |n: usize| (n as u32).to_le_bytes();
    let item = |name: &str, kind: usize, inside: &[u8]| {
        [&little(inside.len())[..], &little(kind), name.as_bytes(), &[0], inside].concat()
    };
    let items = [item("Title", 0, b"From APE"), item("Cover Art (Front)", 2, &picture())].concat();
    let edge = |flags: u32| {
        let version = little(if head { 2000 } else { 1000 });
        [&b"APETAGEX"[..], &version, &little(items.len() + 32), &little(2), &flags.to_le_bytes(), &[0; 8]].concat()
    };
    if head {
        [edge(0xa000_0000), items.clone(), edge(0x8000_0000)].concat()
    } else {
        [items.clone(), edge(0)].concat()
    }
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

/// ID3 version 2.4 at the end, with its own end.
fn id3v2() -> Vec<u8> {
    let inside = [&b"PRIV\0\x01\x3b\x40\0\0"[..], &picture()].concat();
    let size = [21, 14, 7, 0].map(|shift| (inside.len() >> shift & 0x7f) as u8);
    [&b"ID3\x04\0\x10"[..], &size, &inside, b"3DI\x04\0\x10", &size].concat()
}

const FILES: [&str; 3] = ["mp3_xing.mp3", "mp3_noxing.mp3", "aac_adts.aac"];

#[test]
fn tags_after_the_sound_are_never_played() {
    let all = [
        ("APE 2", ape(true)),
        ("APE 1", ape(false)),
        ("ID3v1", id3v1()),
        ("ID3v2", id3v2()),
        ("Lyrics3", lyrics3()),
        ("APE and ID3v1", [ape(true), id3v1()].concat()),
        ("all of them", [id3v2(), ape(false), lyrics3(), ape(true), id3v1()].concat()),
    ];
    for name in FILES.into_iter().chain(["flac_s16.flac"]) {
        let sound = fs::read(fixture(name)).unwrap();
        let (wanted, about) = (frames(&fixture(name)), edges(&fixture(name)).unwrap());
        assert_eq!((&wanted.1, about.end), (&Outcome::default(), sound.len() as u64));
        for (what, tag) in &all {
            let file = temp_file(&[&sound[..], tag].concat());
            let got = frames(&file);
            assert_eq!((got.0.len(), &got.1), (wanted.0.len(), &wanted.1), "{name} with {what}");
            assert!(got.0 == wanted.0, "{name} with {what}: other sound");
            assert_eq!(edges(&file).unwrap(), about, "{name} with {what}");
        }
    }
}

/// A tag with a wrong size, or bytes that look like the end of a tag by chance, must not take music away.
#[test]
fn a_damaged_tag_cuts_no_sound_off() {
    for name in FILES {
        let sound = fs::read(fixture(name)).unwrap();
        let wanted = frames(&fixture(name)).0;
        for (tag, place) in [(ape(true), 20), (ape(false), 20), (id3v2(), 4), (lyrics3(), 15)] {
            let mut file = [&sound[..], &tag].concat();
            let (at, digits) = (file.len() - place, place == 15);
            if digits {
                file[at..at + 6].copy_from_slice(b"009000");
            } else {
                // 1,000 to 130,000 bytes more or less, by the kind of tag.
                file[at + 1] ^= 0x10;
            }
            let got = frames(&temp_file(&file)).0;
            // The last packet of a plain AAC file can end differently when bytes follow it.
            let safe = wanted.len() - 2048;
            assert!(got.len() >= safe && got[..safe] == wanted[..safe], "{name}, tag with {place}");
        }
    }
}

/// The three letters TAG can stand 128 bytes before the end of a FLAC by chance. Those bytes are sound.
#[test]
fn sound_that_begins_like_a_tag_stays() {
    let sound = fs::read(fixture("flac_s16.flac")).unwrap();
    let mut noise = 1_u32;
    let noise = std::iter::repeat_with(|| {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (noise >> 24) as u8
    });
    let like = [&b"TAG"[..], &noise.take(125).collect::<Vec<_>>()].concat();
    let mut with_track = id3v1();
    with_track[126] = 7;
    for (tag, is_sound) in [(like, true), (id3v1(), false), (with_track, false)] {
        let file = temp_file(&[&sound[..], &tag].concat());
        let end = sound.len() + if is_sound { 128 } else { 0 };
        assert_eq!(edges(&file).unwrap().end, end as u64);
    }
}

/// The numbers for a program that doesn't decode are those that the decoder uses.
#[test]
fn the_edges_are_those_of_the_decoder() {
    let delays = [("mp3_xing.mp3", 1105), ("aac_m4a.m4a", 1024), ("aac_adts.aac", 0), ("flac_s16.flac", 0)];
    for (name, delay) in delays {
        assert_eq!(edges(&fixture(name)).unwrap().delay, delay, "{name}");
    }
    for file in fs::read_dir(fixture("")).unwrap().map(|file| file.unwrap().path()) {
        if file.extension().is_some_and(|ending| ending == "md") {
            assert!(edges(&file).is_err());
            continue;
        }
        let Edges { end, frames: most, .. } = edges(&file).unwrap();
        assert_eq!(end, file.metadata().unwrap().len(), "{file:?}");
        if let Some(most) = most {
            assert_eq!(frames(&file).0.len() as u64, most, "{file:?}");
        }
    }
    // A file that can't be played, because its numbers have more bits than there can be, still has edges.
    let mut alac = fs::read(fixture("alac_s16.m4a")).unwrap();
    let name = alac.windows(4).rposition(|name| name == b"alac").unwrap();
    alac[name + 13] = 200;
    let alac = temp_file(&alac);
    assert!(open(&alac).is_err());
    assert_eq!(edges(&alac).unwrap().delay, 0);
    let m4a = fs::read(fixture("aac_m4a.m4a")).unwrap();
    assert!(edges(&temp_file(&m4a[..m4a.len() / 2])).is_err());
    assert!(edges(&temp_file(b"")).is_err());
    assert!(edges(Path::new("/nothing/here.mp3")).is_err());
}

#[test]
fn the_source_ends_where_the_sound_ends() {
    let sound = fs::read(fixture("mp3_xing.mp3")).unwrap();
    let mut source = source(File::open(temp_file(&[&sound[..], &ape(true), &id3v1()].concat())).unwrap()).unwrap();
    let mut read = Vec::new();
    source.read_to_end(&mut read).unwrap();
    assert!(read == sound);
    assert_eq!(
        (source.byte_len(), source.seek(SeekFrom::End(-100)).unwrap()),
        (Some(sound.len() as u64), sound.len() as u64 - 100)
    );
    read.clear();
    source.read_to_end(&mut read).unwrap();
    assert!(read == sound[sound.len() - 100..]);
    assert_eq!(source.seek(SeekFrom::Start(5)).unwrap(), 5);
    assert_eq!(source.seek(SeekFrom::Current(-2)).unwrap(), 3);
}
