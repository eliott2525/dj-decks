//! Third attack on step 1: did the repairs of the file reader change normal files, and do they cure the neighbours of the
//! old faults? Each file is made here, or comes from the sounds that this project calculated itself.

use deck_core::{Frame, SILENCE, Track};
use deck_decode::{Outcome, open};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const M4A: &[u8] = include_bytes!("made/clicks.m4a");

/// A file that is removed at the end of the test.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn decode(bytes: &[u8]) -> (Arc<Track>, Outcome) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = Temp(std::env::temp_dir().join(format!("deck-break3-{}-{id}", std::process::id())));
    std::fs::write(&file.0, bytes).unwrap();
    open(&file.0).expect("a file with sound").wait()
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

/// An M4A says how much silence the encoder put in front, and `Mp4Trim::delay` removes it. A few bytes behind the last
/// box, like the old 128-byte tag of MP3 files, change nothing in the music. So every sound must stay at its place: 1024
/// frames later is 21 ms, and then each saved beat and cue is 21 ms off, without a word on the screen.
#[test]
fn bytes_after_the_last_box_of_an_m4a_move_nothing() {
    let (plain, _) = decode(M4A);
    let mut tag = b"TAG".to_vec();
    tag.resize(128, b' ');
    let mut moved = Vec::new();
    for extra in [&b"\n"[..], &[0; 4], &tag] {
        let (track, outcome) = decode(&[M4A, extra].concat());
        if (track.len(), clicks(&track)) != (plain.len(), clicks(&plain)) {
            moved.push((extra.len(), track.len(), clicks(&track), outcome));
        }
    }
    assert!(moved.is_empty(), "not {:?} {:?}: {moved:?}", plain.len(), clicks(&plain));
}

/// A WAV often has a tag after its sound. When the header says how long the sound is, the tag must never be played as
/// noise. It must not matter whether the size of the whole file is right, missing, unknown, or forgets the tag.
#[test]
fn a_tag_after_the_sound_of_a_wav_is_never_played() {
    for samples in [4001_u32, 4002] {
        // 8 bits and one side, so an odd number of samples needs an empty byte before the tag.
        let sound: Vec<u8> = (0..samples).map(|i| (i % 251) as u8).collect();
        let pad = vec![0; samples as usize % 2];
        for name in [b"LIST", b"id3 ", b"bext"] {
            let tag = [&name[..], &3000_u32.to_le_bytes(), &[0xff; 3000]].concat();
            let without_tag = 36 + samples + pad.len() as u32;
            for riff in [without_tag + tag.len() as u32, 0, u32::MAX, without_tag] {
                let head = b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\x80\xbb\0\0\x01\0\x08\0data";
                let size = samples.to_le_bytes();
                let file = [b"RIFF", &riff.to_le_bytes()[..], head, &size, &sound, &pad, &tag].concat();
                let (track, outcome) = decode(&file);
                let all = frames(&track);
                assert_eq!((all.len(), outcome.cut), (samples as usize, false), "{name:?} {riff}");
                assert!(all.iter().zip(&sound).all(|(f, s)| *f == [(f32::from(*s) - 128.0) / 128.0; 2]));
            }
        }
    }
}
