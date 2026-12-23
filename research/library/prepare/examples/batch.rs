//! Makes a folder of made-up tracks, analyses it, and prints how long it took:
//!
//! ```text
//! cargo run --release -p library-prepare --example batch -- FOLDER [tracks 4] [minutes 6] [threads 1,2,4]
//! ```
//!
//! The tracks stay in the folder, so that a second run is faster. Delete it afterwards. The memory is only measured on
//! Linux.

mod common;

use common::{decode, ffmpeg, frames, made_up, write_wav};
use deck_core::Track;
use library_prepare::{Analyser, Answer, Master, beats, identify, key, wave};
use library_types::{Device, Field, What};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// An analyser with a clock.
struct Timed(Box<dyn Analyser>, AtomicU64);

impl Analyser for Timed {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn version(&self) -> u32 {
        self.0.version()
    }

    fn run(&self, track: &Track) -> Result<Answer, String> {
        let start = Instant::now();
        let answer = self.0.run(track);
        self.1.fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
        answer
    }
}

/// Always the same answer. It shows what saving costs.
struct Ready(&'static str, Answer);

impl Analyser for Ready {
    fn name(&self) -> &str {
        self.0
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, _: &Track) -> Result<Answer, String> {
        Ok(self.1.clone())
    }
}

/// The most memory since the last call, in MB. 0 when the system doesn't say.
fn most_memory() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kb = line.and_then(|line| line.split_whitespace().next()?.parse::<f64>().ok()).unwrap_or(0.0);
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    kb / 1024.0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |n: usize, other: f64| args.get(n).and_then(|text| text.parse::<f64>().ok()).unwrap_or(other);
    let folder = Path::new(args.first().expect("say in which folder"));
    let (tracks, minutes) = (number(1, 4.0) as u64, number(2, 6.0));
    let threads: Vec<usize> = args.get(3).map_or("1,2,4", |text| text).split(',').map(|n| n.parse().unwrap()).collect();
    let music = folder.join("music");
    std::fs::create_dir_all(&music).unwrap();

    // One after the other: MP3, M4A, FLAC, WAV.
    let kinds =
        [("mp3", "-c:a libmp3lame -b:a 320k"), ("m4a", "-c:a aac -b:a 256k"), ("flac", "-c:a flac"), ("wav", "")];
    for seed in 0..tracks {
        let (ending, settings) = kinds[seed as usize % 4];
        let file = music.join(format!("{seed:04}.{ending}"));
        if file.exists() {
            continue;
        }
        let recipe = made_up::Recipe { seconds: 60.0 * minutes, rate: 44_100, ..made_up::Recipe::random(seed) };
        let plain = folder.join("new.wav");
        write_wav(&plain, recipe.rate, &frames(&made_up::make(&recipe).track));
        if ending == "wav" {
            std::fs::rename(plain, file).unwrap();
        } else {
            assert!(ffmpeg(&plain, settings, &file));
            std::fs::remove_file(plain).unwrap();
        }
    }

    let files: Vec<_> = std::fs::read_dir(&music).unwrap().map(|file| file.unwrap().path()).collect();
    let count = files.len() as f64;
    println!("{count} tracks of {minutes} minutes\n");
    let (mut look, mut unpack) = (0.0, 0.0);
    for file in &files {
        let start = Instant::now();
        identify(file).unwrap();
        look += start.elapsed().as_secs_f64();
        let start = Instant::now();
        drop(decode(file));
        unpack += start.elapsed().as_secs_f64();
    }
    println!("Alone, for one track: identify {:.3} s, decode {:.2} s", look / count, unpack / count);

    let device = Device(1);
    let open = |name: &str| {
        let file = folder.join(name);
        let _ = std::fs::remove_file(&file);
        (Master::open(&file, device).unwrap(), file)
    };
    let mut before = None;
    for &threads in &threads {
        let analysers = [beats(), key(), wave()].map(|analyser| Timed(analyser, AtomicU64::new(0)));
        let all: Vec<&dyn Analyser> = analysers.iter().map(|analyser| analyser as &dyn Analyser).collect();
        let (mut master, file) = open("library.db");
        master.scan(&music).unwrap();
        most_memory();
        let start = Instant::now();
        let report = master.prepare(&all, threads, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        let seconds = start.elapsed().as_secs_f64();
        let each: Vec<String> = analysers
            .iter()
            .map(|a| match report.failed.iter().find(|(_, name, _)| name == a.name()) {
                Some((_, name, why)) => format!("{name} failed ({why})"),
                None => format!("{} {:.2} s", a.name(), a.1.load(Ordering::Relaxed) as f64 / 1e6 / count),
            })
            .collect();
        let bytes = file.metadata().unwrap().len() as f64;
        println!(
            "{threads} threads: {:.2} s for each track, at most {:.0} MB, {:.0} KB in the file for each. {}",
            seconds / count,
            most_memory(),
            bytes / count / 1000.0,
            each.join(", ")
        );
        // The order in which the songs finish changes no answer.
        let songs = master.library().unwrap().songs;
        assert!(before.is_none_or(|before| before == songs), "another number of threads gave other answers");
        before = Some(songs);
    }

    // Saving alone: short files, so that decoding costs next to nothing.
    let short = folder.join("short");
    std::fs::create_dir_all(&short).unwrap();
    for n in 0..20_u32 {
        write_wav(&short.join(format!("{n}.wav")), 44_100, &[[n as f32 / 100.0; 2]; 100]);
    }
    let (mut master, _) = open("saving.db");
    let ids = master.scan(&short).unwrap().new;
    let small = Ready("beats", Answer::Grid { grid: None, doubt: false });
    let large = Ready("wave", Answer::Wave(vec![7; 216_036]));
    for (what, ready) in [("beats or key", &small), ("waveform", &large)] {
        let start = Instant::now();
        master.prepare(&[ready], 1, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        println!("Saving one {what}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0 / ids.len() as f64);
    }
    let start = Instant::now();
    for &id in &ids {
        master.correct(id, What::Found(Field::Grid)).unwrap();
    }
    println!("Saving one correction: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0 / ids.len() as f64);
}
