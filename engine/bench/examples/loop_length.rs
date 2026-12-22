//! Makes the clips of the blind test "how long should the blend be": the same loop with each length, and the track
//! simply playing on. All of it comes out of the real engine.
//!
//! `cargo run -p deck-bench --example loop_length -- SONGS CLIPS`, with `ffmpeg` installed.
//!
//! SONGS is a folder with `songs.json` and the sound of each song: raw stereo f32, little-endian, 44100 Hz. The list has
//! for each piece: `id`, `file`, `artist`, `title`, `listen` (what to listen for), `first` (the frame of beat 0) and
//! `beat` (its length in frames), both with a fraction, `start` (the beat where the loop begins) and `beats` (how many
//! beats it lasts). The music belongs to its artists, so neither folder is ever in this repo. The website shows the test
//! when the clips are next to it, in `loops-length`.

use deck_bench::run::{Blocks, Script, run, save};
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, START_MS, Track, frames_in};
use serde_json::{Value, json};
use std::{error::Error, fs, path::Path, process::Command};

const RATE: u32 = 44_100;
const LENGTHS: [u32; 5] = [5, 10, 15, 20, 40];
/// Six laps of four beats.
const CLIP_BEATS: u32 = 24;
const LUFS: f64 = -16.0;

struct Piece {
    sound: Vec<Frame>,
    first: f64,
    beat: f64,
    start: u32,
    beats: u32,
}

impl Piece {
    fn place(&self, beat: u32) -> f64 {
        self.first + f64::from(beat) * self.beat
    }

    fn clip_frames(&self) -> usize {
        (f64::from(CLIP_BEATS) * self.beat).round() as usize
    }

    /// From the first beat of the loop. `blend` is the longest blend in milliseconds, or nothing for no loop.
    fn play(&self, blend: Option<u32>) -> Vec<Frame> {
        let rise = frames_in(START_MS, RATE) as usize;
        let start = self.place(self.start).round();
        // Beats before the first frame can't be in the list.
        let beats = (0..).map(|n| self.place(n)).skip_while(|b| *b < 0.0).take_while(|b| *b < self.sound.len() as f64);
        let track = Loaded { track: Track::from_frames(RATE, &self.sound), beats: Beats::new(beats).into() };
        let from = rise + start as usize;
        let mut script = Script::new((from + self.clip_frames()) as u64)
            .press(0, Press::Load(track))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play);
        let mut deck = Engine::new(RATE);
        if let Some(ms) = blend {
            deck.set_loop_blend(f64::from(ms));
            // A quarter of a beat early, so the first blend is whole too.
            let out = from as f64 + (f64::from(self.beats) - 0.25) * self.beat;
            script = script.press(from as u64, Press::LoopIn).press(out as u64, Press::LoopOut);
        }
        let sound = run(&mut deck, &script, &Blocks::Same(256)).sound;
        let status = deck.status();
        assert_eq!(status.missing, 0);
        assert_eq!(status.looping.is_some(), blend.is_some());
        if let Some(on) = status.looping {
            assert_eq!(on.start as f64, start);
            assert!((on.length - f64::from(self.beats) * self.beat).abs() < 1e-6);
        }
        sound[from..].to_vec()
    }
}

/// Integrated loudness as in BS.1770, at 44.1 kHz, for clips without quiet parts.
fn loudness(sound: &[Frame]) -> f64 {
    let mut power = 0.0;
    for side in 0..2 {
        let mut y: Vec<f64> = sound.iter().map(|f| f64::from(f[side])).collect();
        for [b0, b1, b2, a1, a2] in [
            [1.53084123005, -2.65097999515, 1.16907907992, -1.66365511326, 0.71259542807],
            [1.0, -2.0, 1.0, -1.98916967363, 0.98919903579],
        ] {
            let (mut u, mut v) = (0.0, 0.0);
            for x in &mut y {
                let out = b0 * *x + u;
                u = b1 * *x - a1 * out + v;
                v = b2 * *x - a2 * out;
                *x = out;
            }
        }
        power += y.iter().map(|x| x * x).sum::<f64>() / y.len() as f64;
    }
    -0.691 + 10.0 * power.log10()
}

/// Saves a clip at the common loudness. It ends with a short fall and a silence, because the page plays it in a circle.
fn write(folder: &Path, name: &str, mut sound: Vec<Frame>) -> Result<(), Box<dyn Error>> {
    let gain = 10_f64.powf((LUFS - loudness(&sound)) / 20.0) as f32;
    let fall = frames_in(30.0, RATE) as usize;
    let frames = sound.len();
    for (i, frame) in sound.iter_mut().enumerate() {
        let level = gain * ((frames - i) as f32 / fall as f32).min(1.0);
        *frame = frame.map(|x| x * level);
    }
    let peak = sound.iter().flatten().fold(0.0_f32, |m, x| m.max(x.abs()));
    assert!(peak < 1.0, "{name} is too loud: {peak}");
    println!("  {name}: gain {:.2} dB, peak {peak:.2}", 20.0 * gain.log10());
    sound.resize(frames + frames_in(700.0, RATE) as usize, [0.0; 2]);
    let wav = folder.join(format!("{name}.wav"));
    save(&sound, RATE, &wav)?;
    let done = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&wav)
        .args(["-sample_fmt", "s16", "-compression_level", "8"])
        .arg(wav.with_extension("flac"))
        .status()?;
    fs::remove_file(&wav)?;
    if done.success() { Ok(()) } else { Err(format!("ffmpeg could not write {name}").into()) }
}

/// How far two sounds are apart, against the loudness of the first, in dB.
fn apart(a: &[Frame], b: &[Frame]) -> f64 {
    let power = |x: f32| f64::from(x).powi(2);
    let gap: f64 = a.iter().zip(b).map(|(a, b)| power(a[0] - b[0]) + power(a[1] - b[1])).sum();
    10.0 * (gap / a.iter().flatten().map(|x| power(*x)).sum::<f64>()).log10()
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(songs), Some(clips)) = (args.next(), args.next()) else {
        return Err("usage: loop_length SONGS CLIPS".into());
    };
    let (songs, folder) = (Path::new(&songs), Path::new(&clips));
    fs::create_dir_all(folder)?;
    let list: Vec<Value> = serde_json::from_str(&fs::read_to_string(songs.join("songs.json"))?)?;
    let mut pieces = Vec::new();
    for song in &list {
        let text = |key: &str| song[key].as_str().ok_or(format!("a song has no {key}"));
        let number = |key: &str| song[key].as_f64().ok_or(format!("a song has no {key}"));
        let bytes = fs::read(songs.join(text("file")?))?;
        let numbers: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let piece = Piece {
            sound: numbers.as_chunks::<2>().0.to_vec(),
            first: number("first")?,
            beat: number("beat")?,
            start: number("start")? as u32,
            beats: number("beats")? as u32,
        };
        let id = text("id")?;
        println!("{id}");
        let short = piece.play(Some(LENGTHS[0]));
        let mut made = Vec::new();
        for ms in LENGTHS {
            let sound = piece.play(Some(ms));
            println!("  {ms} ms is {:.1} dB apart from {} ms", apart(&short, &sound), LENGTHS[0]);
            let name = format!("{id}-{ms}");
            write(folder, &name, sound)?;
            made.push(json!({ "id": ms, "ms": ms, "name": format!("{ms} ms"), "file": format!("{name}.flac") }));
        }
        let name = format!("{id}-on");
        write(folder, &name, piece.play(None))?;
        made.push(json!({ "id": "on", "name": "No jump, the track plays on", "file": format!("{name}.flac") }));
        pieces.push(json!({
            "id": id,
            "title": format!("{}, {}", text("artist")?, text("title")?),
            "shortTitle": if piece.beats == 1 { format!("{} (1 beat)", text("title")?) } else { text("title")?.into() },
            "note": format!("Loop of {} beat{}", piece.beats, if piece.beats == 1 { "" } else { "s" }),
            "listen": text("listen")?,
            "loopBeats": 4,
            "joins": 4 / piece.beats.clamp(1, 4),
            "clipSeconds": piece.clip_frames() as f64 / f64::from(RATE),
            "beatSeconds": piece.beat / f64::from(RATE),
            "clips": made,
        }));
    }
    let all = json!({ "folder": "loops-length", "pieces": pieces });
    fs::write(folder.join("clips.json"), serde_json::to_string_pretty(&all)? + "\n")?;
    Ok(())
}
