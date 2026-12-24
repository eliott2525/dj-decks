//! Starts the real program with a time limit, and reads what it wrote. Nothing here uses the code of deck-play.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod stick;

use deck_bench::tracks::place;
use deck_core::Frame;
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// The rate of the card when no option says otherwise.
pub const RATE: u32 = 48_000;
/// The size of a block when no option says otherwise.
pub const BLOCK: usize = 256;
/// One beat at 120 beats per minute, in frames of 48 kHz.
pub const BEAT: u64 = 24_000;

/// Nothing here takes this long, also on a slow machine that does other work. What does, hangs.
const LIMIT: Duration = Duration::from_secs(90);

/// A folder of its own for each test, removed at the end.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("deck-play-tests-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("a temporary folder");
        Folder(path)
    }

    pub fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("a plain path").to_string()
    }

    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) -> String {
        let path = self.path(name);
        fs::write(&path, content).expect("a file in the temporary folder");
        path
    }

    /// A stereo track as a WAV file with 32-bit floats.
    pub fn track(&self, name: &str, rate: u32, frames: &[Frame]) -> String {
        self.write(name, wav(rate, 2, frames.as_flattened()))
    }

    /// The message without the name of this folder, which has numbers in it.
    pub fn without(&self, text: &str) -> String {
        text.replace(self.0.to_str().expect("a plain path"), "")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What a program did.
#[derive(Debug)]
pub struct Done {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
    pub took: Duration,
}

impl Done {
    pub fn all(&self) -> String {
        format!("{}\n{}", self.out, self.err)
    }
}

/// What the program finds on its input.
pub enum Input {
    /// Nothing: it is at its end from the start.
    Closed,
    /// This text, and then the end.
    Text(String),
    /// A pipe that stays open, and on which nothing ever comes.
    Silent,
}

/// Runs a program to its end. One that takes longer than `limit` is stopped with all that it started, and gives `None`.
pub fn finish(command: &mut Command, input: Input, limit: Duration) -> Option<Done> {
    let start = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.stdin(if matches!(input, Input::Closed) { Stdio::null() } else { Stdio::piped() });
    // A group of its own, so that all of it can be stopped.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = command.spawn().expect("the program starts");
    let mut stdin = child.stdin.take();
    if let Input::Text(text) = input {
        // A program that stops before it has read everything closes the pipe. That isn't an error here.
        let _ = stdin.take().expect("a pipe").write_all(text.as_bytes());
    }
    let out = reader(child.stdout.take().expect("a pipe"));
    let err = reader(child.stderr.take().expect("a pipe"));
    let status = wait(&mut child, limit);
    drop(stdin);
    let took = start.elapsed();
    // Something that it started can still hold the outputs, and they would never end.
    while !(out.is_finished() && err.is_finished()) {
        if status.is_none() || start.elapsed() > limit {
            let group = format!("kill -KILL -{}", child.id());
            let _ = Command::new("sh").args(["-c", &group]).stderr(Stdio::null()).status();
            return None;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let (out, err) = (out.join().expect("the output"), err.join().expect("the error output"));
    status.map(|status| Done { code: status.code(), out, err, took })
}

fn reader(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut all = Vec::new();
        let _ = pipe.read_to_end(&mut all);
        String::from_utf8_lossy(&all).into_owned()
    })
}

/// Waits for the end, or stops the program after `limit`.
pub fn wait(child: &mut std::process::Child, limit: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the state of the program") {
            return Some(status);
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Runs deck-play. It must come to an end by itself, and never panic.
pub fn deck_play(args: &[&str]) -> Done {
    deck_play_with(args, Input::Closed)
}

pub fn deck_play_with(args: &[&str], input: Input) -> Done {
    let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
    command.args(args);
    let done = finish(&mut command, input, LIMIT).unwrap_or_else(|| panic!("{args:?} hangs"));
    assert!(!done.all().contains("panicked"), "{args:?} panics: {}", done.err);
    assert!(done.code.is_some(), "{args:?} was killed by a signal: {}", done.err);
    done
}

/// Runs deck-play with something it can't do: it must say why on the error output, and end with 2.
pub fn refused(args: &[&str]) -> Done {
    let done = deck_play(args);
    assert_eq!(done.code, Some(2), "{args:?} must end with 2. It said: {}", done.all());
    assert!(!done.err.trim().is_empty(), "{args:?} ends with 2, but without a message on the error output");
    done
}

/// What `run` did, with its report and the sound that it saved.
pub struct Played {
    pub done: Done,
    pub report: Value,
    pub sound: Vec<Frame>,
}

impl Played {
    pub fn hash(&self) -> &str {
        hash(&self.report)
    }
}

pub fn hash(report: &Value) -> &str {
    report["sound"]["hash"].as_str().filter(|hash| !hash.is_empty()).expect("a hash of the sound")
}

/// Plays a script given as text, with beats at 120 per minute from 0 on, once.
pub fn play(folder: &Folder, track: &str, script: &str, options: &[&str]) -> Played {
    let script = folder.write(&unique("script", "txt"), script);
    play_script(folder, track, &script, options)
}

/// The same with the name or the file of a script.
pub fn play_script(folder: &Folder, track: &str, script: &str, options: &[&str]) -> Played {
    let saved = folder.path(&unique("sound", "wav"));
    let mut args = vec!["--script", script, "--save", &saved];
    for (option, usual) in [("--runs", "1"), ("--bpm", "120"), ("--first", "0")] {
        if !options.contains(&option) {
            args.extend([option, usual]);
        }
    }
    args.extend(options);
    let (done, report) = report(folder, track, &args);
    let (rate, sound) = read_wav(&fs::read(&saved).expect("the saved sound"));
    assert_eq!(Some(u64::from(rate)), report["rate"].as_u64(), "the rate of the saved file");
    // 35 MB for some of the built-in scripts.
    let _ = fs::remove_file(&saved);
    Played { done, report, sound }
}

/// `run` with these options, and its report. It may end with 1 only when the report says what was wrong: a machine that
/// does other work can make any block late.
pub fn report(folder: &Folder, track: &str, options: &[&str]) -> (Done, Value) {
    let json = folder.path(&unique("report", "json"));
    let mut args = vec!["run"];
    args.extend(options);
    args.extend(["--json", &json, track]);
    let done = deck_play(&args);
    assert!(matches!(done.code, Some(0 | 1)), "{args:?} ends with {:?}: {}", done.code, done.err);
    let text = fs::read_to_string(&json).expect("the report");
    let report: Value = serde_json::from_str(&text).expect("a report in JSON");
    let count = |value: &Value| value.as_u64().expect("a count");
    let late = count(&report["late"]["blocks"]);
    let broken = count(&report["missing_frames"])
        + count(&report["card_errors"]["xruns"])
        + count(&report["card_errors"]["other"]);
    if done.code == Some(0) {
        assert_eq!(late + broken, 0, "it ends with 0, so nothing was late, missing or broken");
    } else {
        let more = count(&report["late"]["presses"])
            + count(&report["memory"]["allocations"])
            + count(&report["sound"]["broken"])
            + u64::from(report["late"]["stood_still_ms"].as_f64().expect("a time") > 0.0);
        assert!(late + broken + more > 0, "it ends with 1, but the report doesn't say why: {report}");
    }
    (done, report)
}

fn unique(name: &str, end: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!("{name}-{}.{end}", COUNT.fetch_add(1, Ordering::Relaxed))
}

/// A WAV file with 32-bit floats. With one channel, each number is a frame.
pub fn wav(rate: u32, channels: u16, numbers: &[f32]) -> Vec<u8> {
    let bytes = numbers.len() as u32 * 4;
    let mut file = Vec::with_capacity(numbers.len() * 4 + 44);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(3u16.to_le_bytes());
    file.extend(channels.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * u32::from(channels) * 4).to_le_bytes());
    file.extend((channels * 4).to_le_bytes());
    file.extend(32u16.to_le_bytes());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    file
}

/// Reads a stereo WAV file with 32-bit floats: its rate and its frames, bit for bit. Other pieces in the file are skipped.
pub fn read_wav(file: &[u8]) -> (u32, Vec<Frame>) {
    let short = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]);
    let long = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
    assert!(file.len() >= 12 && &file[..4] == b"RIFF" && &file[8..12] == b"WAVE", "this isn't a WAV file");
    let (mut at, mut rate) = (12, None);
    while at + 8 <= file.len() {
        let (name, size, body) = (&file[at..at + 4], long(at + 4) as usize, at + 8);
        if name == b"fmt " {
            // 0xfffe is the longer kind of header, that says further on what is inside.
            assert!(matches!(short(body), 3 | 0xfffe), "the saved numbers aren't floats");
            assert_eq!((short(body + 2), short(body + 14)), (2, 32), "channels and bits of the saved file");
            rate = Some(long(body + 4));
        } else if name == b"data" {
            assert_eq!(body + size, (body + size).min(file.len()), "the saved file is cut");
            assert_eq!(size % 8, 0, "the saved file ends inside a frame");
            let (fours, _) = file[body..body + size].as_chunks::<4>();
            let numbers: Vec<f32> = fours.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
            let frames = numbers.as_chunks::<2>().0.to_vec();
            return (rate.expect("the rate comes before the sound"), frames);
        }
        at = body + size + size % 2;
    }
    panic!("no sound in this WAV file");
}

/// A piece of the output that plays a track made by `places` straight on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// The output frame at which it begins.
    pub at: u64,
    /// The track frame that sounds there.
    pub place: u64,
    pub frames: u64,
}

impl Piece {
    /// The first output frame after it.
    pub fn end(&self) -> u64 {
        self.at + self.frames
    }

    /// How far the track is ahead of the output. It is the same all along one piece.
    pub fn ahead(&self) -> i64 {
        self.place as i64 - self.at as i64
    }
}

/// Cuts a sound into the pieces that play the track straight on. What is quieter, a mix or silence is in none of them.
/// At the edge of a rise or a fall, a few frames are so near full volume that they are exact too.
pub fn pieces(sound: &[Frame]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (at, frame) in sound.iter().enumerate() {
        let Some(place) = place(*frame) else { continue };
        let at = at as u64;
        match pieces.last_mut() {
            Some(last) if last.end() == at && last.place + last.frames == place => last.frames += 1,
            _ => pieces.push(Piece { at, place, frames: 1 }),
        }
    }
    pieces
}

/// Where a track frame begins to sound, each time.
pub fn moments(pieces: &[Piece], place: u64) -> Vec<u64> {
    let inside = |piece: &&Piece| (piece.place..piece.place + piece.frames).contains(&place);
    pieces.iter().filter(inside).map(|piece| piece.at + place - piece.place).collect()
}

pub fn silent(sound: &[Frame]) -> bool {
    sound.iter().all(|frame| *frame == [0.0, 0.0])
}

/// Each number is one, and none is over full volume.
pub fn assert_clean(sound: &[Frame]) {
    let bad = sound.iter().position(|frame| frame.iter().any(|n| !n.is_finite() || n.abs() > 1.0));
    assert_eq!(bad.map(|at| (at, sound[at])), None, "a bad number, or one over full volume");
}

/// The pitch of a pure note on the left side, from the first to the last time that it goes up through 0.
pub fn pitch(sound: &[Frame], rate: u32) -> f64 {
    let up: Vec<f64> = sound
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0][0] < 0.0 && pair[1][0] >= 0.0)
        .map(|(at, pair)| at as f64 + f64::from(pair[0][0]) / f64::from(pair[0][0] - pair[1][0]))
        .collect();
    assert!(up.len() > 10, "too few waves to know the pitch: {}", up.len());
    (up.len() - 1) as f64 * f64::from(rate) / (up[up.len() - 1] - up[0])
}

/// The output frame that belongs to a time, in seconds.
pub fn frame(seconds: f64) -> u64 {
    (seconds * f64::from(RATE)).round() as u64
}

/// A press reaches the engine once per block, and may wait as long as with a sound card: not more than this.
pub const PATIENCE: u64 = RATE as u64 / 10;

/// Checks that something the script did at `seconds` was heard at the output frame `at`.
pub fn assert_soon(at: u64, seconds: f64) {
    let pressed = frame(seconds);
    assert!(
        at + BLOCK as u64 >= pressed && at <= pressed + PATIENCE,
        "pressed at frame {pressed}, and heard at frame {at}"
    );
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}
