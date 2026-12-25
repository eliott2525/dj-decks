//! Measures the whole analysis of calculated tracks, or of your own files:
//!
//! ```text
//! cargo run --release -p decks-analyse --example measure -- make FILE [minutes 6] [another number for each file]
//! cargo run --release -p decks-analyse --example measure -- THREADS MODEL|none FILE...
//! ```
//!
//! For the most memory, put `/usr/bin/time -v` in front of the program itself.

#[path = "../tests/common/sound.rs"]
mod sound;

use deck_core::Track;
use decks_analyse::{Analyser, Answer, Job, News, beats, identify, key, run, wave};
use std::path::PathBuf;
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

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        let start = Instant::now();
        let answer = self.0.run(track, stop);
        self.1.fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
        answer
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [first, second, rest @ ..] = &args[..] else { panic!("say what to do: see the first lines of this file") };
    if first == "make" {
        let number = |n: usize, other: f64| rest.get(n).map_or(other, |text| text.parse().expect("a number"));
        let music = sound::music(44_100, 60.0 * number(0, 6.0), 120.0 + number(1, 4.0), 0.7);
        std::fs::write(second, sound::wav(44_100, &music, &[], &[])).unwrap();
        return;
    }
    let threads: usize = first.parse().expect("the number of threads");
    let start = Instant::now();
    let model = (second != "none").then(|| PathBuf::from(second));
    let analysers = [beats(model.as_deref(), threads).unwrap(), key(), wave()].map(|one| Timed(one, AtomicU64::new(0)));
    println!("Ready after {:.2} s", start.elapsed().as_secs_f64());

    let start = Instant::now();
    let jobs: Vec<Job> = rest
        .iter()
        .map(|file| {
            let who = identify(file.as_ref()).unwrap();
            Job { id: who.id, files: vec![file.into()], seconds: who.seconds, missing: vec![0, 1, 2], alone: false }
        })
        .collect();
    let count = jobs.len() as f64;
    println!("identify: {:.3} s for each file", start.elapsed().as_secs_f64() / count);

    let list: Vec<&dyn Analyser> = analysers.iter().map(|one| one as &dyn Analyser).collect();
    let start = Instant::now();
    let mut unpacking = 0.0;
    let mut begun = Vec::new();
    let mut tell = |news| {
        match news {
            News::Begun(id) => begun.push((id, Instant::now())),
            News::Unpacked(id, _) => {
                let begun = begun.iter().find(|(other, _)| *other == id).unwrap().1;
                unpacking += begun.elapsed().as_secs_f64();
            }
            News::Answer(_, _, Ok(Answer::Wave(bytes))) => println!("wave: {} bytes", bytes.len()),
            News::Answer(_, which, answer) => println!("{}: {answer:?}", list[which].name()),
            News::NotNow(_, why) => println!("{why}"),
            News::Ended(..) => {}
        }
        Ok::<_, ()>(())
    };
    run(&jobs, &list, threads, &AtomicBool::new(false), &mut tell).unwrap();
    let all = start.elapsed().as_secs_f64();
    println!("{threads} threads: {:.2} s for each track, {all:.2} s for all", all / count);
    println!("On its thread, each track needs {:.2} s to unpack and check", unpacking / count);
    for one in &analysers {
        println!("  and {:.2} s for {}", one.1.load(Ordering::Relaxed) as f64 / 1e6 / count, one.0.name());
    }
}
