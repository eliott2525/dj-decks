//! Files that can't be played, and files of which only a part can.

use crate::dice::Dice;
use crate::songs::{Kind, Song, frames, wav};
use deck_core::{SILENCE, Track};
use deck_decode::Outcome;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Files that must give an error, and never a track. The last one isn't there at all.
pub fn unplayable(folder: &Path, songs: &[Song], dice: &mut Dice) -> Vec<(&'static str, PathBuf)> {
    // Without 255, nothing in it looks like the start of an MP3.
    let noise: Vec<u8> = (0..200_000).map(|_| dice.below(255) as u8).collect();
    let begin = |kind: Kind, len: usize| {
        let song = songs.iter().find(|song| song.kind == kind).unwrap();
        fs::read(&song.file).unwrap()[..len].to_vec()
    };
    let m4a = include_bytes!("../../../engine/decode/tests/files/aac_m4a.m4a");
    // Unlike each other format. The library that reads it looks for what follows the sound before it gives any sound, and
    // there the file has ended. When the decoder can do better, this one belongs in `playable`.
    let aiff = songs.iter().find(|song| song.kind == Kind::Aiff16).unwrap();
    let half = fs::metadata(&aiff.file).unwrap().len() as usize / 2;
    let files: [(&str, &str, Vec<u8>); 9] = [
        ("empty", "empty.mp3", Vec::new()),
        ("a text", "text.mp3", b"This is no music.\n".repeat(500)),
        ("noise", "noise.flac", noise),
        ("a WAV without sound", "silent.wav", wav(44_100, 1, 16, &[])),
        ("a WAV cut in its head", "head.wav", begin(Kind::Wav16, 20)),
        ("a FLAC cut in its head", "head.flac", begin(Kind::Flac16, 30)),
        ("a FLAC cut before its sound", "begin.flac", begin(Kind::Flac16, 42)),
        ("an M4A of which half has arrived", "half.m4a", m4a[..m4a.len() / 2].to_vec()),
        ("half of an AIFF", "half.aiff", begin(Kind::Aiff16, half)),
    ];
    let mut all: Vec<_> = files
        .into_iter()
        .map(|(what, name, bytes)| {
            let file = folder.join(name);
            fs::write(&file, bytes).unwrap();
            (what, file)
        })
        .collect();
    fs::create_dir(folder.join("folder.mp3")).unwrap();
    all.push(("a folder", folder.join("folder.mp3")));
    let closed = folder.join("closed.wav");
    fs::copy(&songs[0].file, &closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // An administrator can read it anyway.
    if fs::File::open(&closed).is_err() {
        all.push(("a file that nobody may read", closed));
    }
    all.push(("a file that isn't there", folder.join("gone.mp3")));
    all
}

/// A file that plays, but not as it should.
pub struct Hurt {
    pub what: String,
    pub file: PathBuf,
    /// What the decoder said about it before the night. It must always say the same.
    pub outcome: Outcome,
    /// What must be heard, and it isn't taken from the decoder.
    pub sound: Arc<Track>,
}

/// Files that are cut or damaged, or very short.
pub fn playable(folder: &Path, songs: &[Song]) -> Vec<Hurt> {
    let mut all = Vec::new();
    for kind in [Kind::Wav16, Kind::Wav24, Kind::Flac16, Kind::Mp3] {
        let song = songs.iter().find(|song| song.kind == kind).unwrap();
        let bytes = fs::read(&song.file).unwrap();
        let half = check(folder, &format!("half of a {kind:?}"), &bytes[..bytes.len() / 2 + 1], song);
        let part = half.sound.len().unwrap() as f64 / song.frames() as f64;
        // An MP3 without a table doesn't say how long it is, so nobody can see that it was cut.
        let told = half.outcome.cut || kind == Kind::Mp3;
        assert!(told && (0.49..0.51).contains(&part), "{}: {:?}, {part}", half.what, half.outcome);
        all.push(half);
        if kind == Kind::Flac16 {
            let mut bytes = bytes;
            let middle = bytes.len() / 2;
            bytes[middle..middle + 64].fill(0x55);
            let spot = check(folder, "a FLAC with a bad spot", &bytes, song);
            assert!((1..=3 * 4096).contains(&spot.outcome.damaged) && !spot.outcome.cut, "{:?}", spot.outcome);
            assert_eq!(spot.sound.len(), song.sound.len(), "what follows the spot isn't in its place");
            all.push(spot);
        }
    }
    let wav16 = songs.iter().find(|song| song.kind == Kind::Wav16).unwrap();
    let bytes = fs::read(&wav16.file).unwrap();
    for len in [1, 100, 5_000] {
        let file = wav(wav16.sound.rate(), 1, 16, &bytes[44..44 + 4 * len]);
        let short = check(folder, &format!("a song of {len} frames"), &file, wav16);
        assert_eq!((short.sound.len(), &short.outcome), (Some(len as u64), &Outcome::default()));
        all.push(short);
    }
    all
}

/// Reads such a file once. Each frame must be the one of the whole song, or silent when the decoder says that so many are
/// damaged.
fn check(folder: &Path, what: &str, bytes: &[u8], song: &Song) -> Hurt {
    let file = folder.join(format!("{what}.bin"));
    fs::write(&file, bytes).unwrap();
    let (track, outcome) = deck_decode::open(&file).unwrap_or_else(|problem| panic!("{what}: {problem}")).wait();
    let (got, mut right) = (frames(&track), frames(&song.sound));
    assert!(got.len() <= right.len(), "{what} is longer than the song");
    right.truncate(got.len());
    let mut silent = 0;
    for (at, (got, right)) in got.iter().zip(&mut right).enumerate() {
        if got != right {
            assert_eq!(*got, SILENCE, "{what}, frame {at}: neither the song nor silence");
            silent += 1;
            *right = SILENCE;
        }
    }
    assert!(silent <= outcome.damaged, "{what}: {silent} frames are silent, and the decoder says {}", outcome.damaged);
    Hurt { what: what.into(), file, outcome, sound: Track::from_frames(track.rate(), &right) }
}
