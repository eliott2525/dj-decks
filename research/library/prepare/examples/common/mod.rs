//! What the examples share: made-up tracks of the beat finder's tests as files, and `ffmpeg`.
#![allow(dead_code)]

#[rustfmt::skip]
#[path = "../../../../../engine/beat-finder/tests/made_up/mod.rs"]
pub mod made_up;

use deck_core::{Frame, Track};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::Command;

pub fn frames(track: &Track) -> Vec<Frame> {
    let mut frames = vec![[0.0; 2]; track.len().unwrap() as usize];
    track.read(0, &mut frames);
    frames
}

/// Writes 16-bit stereo.
pub fn write_wav(path: &Path, rate: u32, frames: &[Frame]) {
    let mut to = BufWriter::new(std::fs::File::create(path).unwrap());
    let size = 4 * frames.len() as u32;
    to.write_all(&[b"RIFF", &(36 + size).to_le_bytes()[..], b"WAVEfmt \x10\0\0\0\x01\0\x02\0"].concat()).unwrap();
    to.write_all(&[rate.to_le_bytes(), (4 * rate).to_le_bytes()].concat()).unwrap();
    to.write_all(&[b"\x04\0\x10\0data", &size.to_le_bytes()[..]].concat()).unwrap();
    for number in frames.as_flattened() {
        to.write_all(&((number * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16).to_le_bytes()).unwrap();
    }
    to.flush().unwrap();
}

/// Runs a program, and says whether it worked.
pub fn run(program: &str, args: &[&str]) -> bool {
    let output = Command::new(program).args(args).output();
    let ok = output.as_ref().is_ok_and(|output| output.status.success());
    if !ok {
        println!("({program} {} didn't work)", args.join(" "));
    }
    ok
}

/// Runs `ffmpeg` from one file to another, with these settings between them.
pub fn ffmpeg(from: &Path, settings: &str, to: &Path) -> bool {
    let mut args = vec!["-y", "-v", "error", "-i", from.to_str().unwrap()];
    args.extend(settings.split_whitespace());
    args.push(to.to_str().unwrap());
    run("ffmpeg", &args)
}

pub fn decode(path: &Path) -> std::sync::Arc<Track> {
    deck_decode::open(path).unwrap().wait().0
}
