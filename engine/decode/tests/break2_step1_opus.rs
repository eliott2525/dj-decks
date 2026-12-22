//! Second attack on step 1: files as they really arrive on a DJ's computer. Each file is made here, or comes from the
//! sounds that this project calculated itself.

use deck_core::{Frame, SILENCE, Track};
use deck_decode::{Outcome, Problem, open};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const M4A: &[u8] = include_bytes!("made/clicks.m4a");
const MP3: &[u8] = include_bytes!("made/clicks.mp3");

/// A file that is removed at the end of the test.
struct Temp(PathBuf);

impl Temp {
    fn new(bytes: &[u8]) -> Temp {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("deck-break2-{}-{id}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Temp(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn decode(bytes: &[u8]) -> Result<(Arc<Track>, Outcome), Problem> {
    open(&Temp::new(bytes).0).map(|work| work.wait())
}

fn frames(track: &Track) -> Vec<Frame> {
    let mut out = vec![SILENCE; track.decoded() as usize];
    assert_eq!(track.read(0, &mut out), 0);
    out
}

/// Where the click of each side is.
fn clicks(track: &Track) -> [usize; 2] {
    let all = frames(track);
    [0, 1].map(|side| (0..all.len()).max_by(|a, b| all[*a][side].abs().total_cmp(&all[*b][side].abs())).unwrap())
}

/// One box of an MP4 file: its size, its name and what it holds.
fn boxed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let inside = parts.concat();
    [&(inside.len() as u32 + 8).to_be_bytes(), &name[..], &inside].concat()
}

/// The bytes of a box of `clicks.m4a`, without its size and its name.
fn from_m4a(name: &[u8; 4]) -> &'static [u8] {
    let at = M4A.windows(4).position(|four| four == name).unwrap();
    let size = u32::from_be_bytes(M4A[at - 4..at].try_into().unwrap()) as usize;
    &M4A[at + 4..at - 4 + size]
}

fn numbers(list: &[u32]) -> Vec<u8> {
    list.iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// The same 13 packets as `clicks.m4a`, in two pieces that each have their own small table, as in sound that was
/// streamed. The main header then holds no length. With `index`, each piece has an index in front, as `ffmpeg` writes.
fn in_pieces(index: bool) -> Vec<u8> {
    let sizes: Vec<u32> =
        from_m4a(b"stsz")[12..].chunks(4).map(|n| u32::from_be_bytes(n.try_into().unwrap())).collect();
    let mut packets = from_m4a(b"mdat");
    let mut mdhd = from_m4a(b"mdhd").to_vec();
    mdhd[16..20].fill(0);
    let none = numbers(&[0, 0]);
    let tables = [
        boxed(b"stsd", &[from_m4a(b"stsd")]),
        boxed(b"stts", &[&none]),
        boxed(b"stsc", &[&none]),
        boxed(b"stsz", &[&none, &[0; 4]]),
        boxed(b"stco", &[&none]),
    ]
    .concat();
    let minf = [boxed(b"smhd", &[&none]), boxed(b"dinf", &[from_m4a(b"dinf")]), boxed(b"stbl", &[&tables])].concat();
    let mdia = [boxed(b"mdhd", &[&mdhd]), boxed(b"hdlr", &[from_m4a(b"hdlr")]), boxed(b"minf", &[&minf])].concat();
    let trak = [boxed(b"tkhd", &[from_m4a(b"tkhd")]), boxed(b"mdia", &[&mdia])].concat();
    let trex = boxed(b"trex", &[&numbers(&[0, 1, 1, 1024, 0, 0])]);
    let moov = [boxed(b"mvhd", &[from_m4a(b"mvhd")]), boxed(b"trak", &[&trak]), boxed(b"mvex", &[&trex])].concat();
    let mut file = [boxed(b"ftyp", &[from_m4a(b"ftyp")]), boxed(b"moov", &[&moov])].concat();

    for (piece, sizes) in [&sizes[..6], &sizes[6..]].into_iter().enumerate() {
        let count = sizes.len() as u32;
        let (now, later) = packets.split_at(sizes.iter().sum::<u32>() as usize);
        packets = later;
        // The first number after the count is the distance from the start of `moof` to the sound.
        let trun = |sound: u32| boxed(b"trun", &[&numbers(&[0x201, count, sound]), &numbers(sizes)]);
        let start = boxed(b"tfdt", &[&numbers(&[0, piece as u32 * 6 * 1024])]);
        let moof = |sound| {
            let traf = [boxed(b"tfhd", &[&numbers(&[0x2_0000, 1])]), start.clone(), trun(sound)].concat();
            boxed(b"moof", &[&boxed(b"mfhd", &[&numbers(&[0, piece as u32 + 1])]), &boxed(b"traf", &[&traf])])
        };
        let moof = moof(moof(0).len() as u32 + 8);
        let sound = boxed(b"mdat", &[now]);
        if index {
            let bytes = (moof.len() + sound.len()) as u32;
            file.extend(boxed(b"sidx", &[&numbers(&[0, 1, 48_000, 0, 0, 1, bytes, count * 1024, 0x9000_0000])]));
        }
        file.extend(moof);
        file.extend(sound);
    }
    file
}

/// `open` reads AAC in `.m4a`, and says `Empty` when "there is no sound in it". Sound saved from a stream is a file in
/// pieces, and its main header gives a length of 0. The music is all there and must play. No table gives the silence of
/// the encoder here, so the clicks are 1024 frames later than in `clicks.m4a`.
#[test]
fn an_m4a_in_pieces_plays() {
    let (track, outcome) = decode(&in_pieces(false)).expect("13 packets of sound");
    assert_eq!((track.len(), clicks(&track)), (Some(13 * 1024), [2400 + 1024, 9600 + 1024]), "{outcome:?}");
}

/// The same file with an index in front of each piece, as `ffmpeg` writes for the web. The first index gives the length
/// of the first piece only. `Outcome` says that what stops early is `cut`, so a track that ends after the first piece and
/// says nothing is the worst case: the music stops in the middle of a set.
#[test]
fn an_m4a_in_pieces_with_an_index_plays_to_the_end() {
    let (track, outcome) = decode(&in_pieces(true)).expect("13 packets of sound");
    assert_eq!((track.len(), clicks(&track)), (Some(13 * 1024), [2400 + 1024, 9600 + 1024]), "{outcome:?}");
}

/// LAME writes the silence to remove in 12 bits for each end. Every pair moves the sound by exactly that much and
/// never crashes, also when both together are longer than the file.
#[test]
fn every_gapless_value_moves_the_clicks_by_that_much() {
    let field = 44 + MP3[44..].windows(4).position(|w| w == b"Lavc" || w == b"LAME").unwrap() + 21;
    let whole = 12 * 1152;
    for (delay, padding) in [(0, 529), (576, 529), (576, 1000), (1105, 2000), (2000, 3000), (4095, 0)] {
        let mut file = MP3.to_vec();
        file[field..field + 3].copy_from_slice(&((delay << 12 | padding) as u32).to_be_bytes()[1..]);
        let (track, outcome) = decode(&file).unwrap();
        let (skipped, dropped) = (delay + 529, usize::saturating_sub(padding, 529));
        assert_eq!(track.len(), Some((whole - skipped - dropped) as u64), "{delay} {padding} {outcome:?}");
        // The file itself says 576, and its second click is at 9600.
        assert_eq!(clicks(&track)[1], 9600 + 1105 - skipped, "{delay} {padding}");
        // One packet of sound, and more to remove than there is.
        let first = field + MP3[field..].windows(2).position(|w| w == [0xff, 0xfb]).unwrap();
        match decode(&file[..first + 768]) {
            Ok((track, _)) => assert!(track.len().unwrap() <= 1152),
            Err(problem) => assert_eq!(problem, Problem::Empty),
        }
    }
}

/// `Outcome::cut` tells that a file stopped before its own end. Another program can shorten it while the deck reads it.
/// The reading ends, and what was read before stays right.
#[test]
fn a_file_that_shrinks_while_it_is_read_ends_cleanly() {
    let samples = 3_000_000_u32;
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data".to_vec();
    wav.extend((samples * 2).to_le_bytes());
    wav.extend((0..samples).flat_map(|i| (i as i16).to_le_bytes()));
    let size = wav.len() as u32 - 8;
    wav[4..8].copy_from_slice(&size.to_le_bytes());
    let file = Temp::new(&wav);
    let work = open(&file.0).unwrap();
    std::fs::OpenOptions::new().write(true).open(&file.0).unwrap().set_len(200_000).unwrap();
    let (track, outcome) = work.wait();
    let all = frames(&track);
    // The reader can be done before the file shrinks. Both ends are right.
    assert_eq!(outcome.cut, all.len() < samples as usize, "{outcome:?}");
    for (i, frame) in all.iter().enumerate() {
        assert_eq!(*frame, [f32::from(i as i16) / 32_768.0; 2]);
    }
}
