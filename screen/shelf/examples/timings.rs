//! How long the shelf takes, and how much memory.
//!
//! ```sh
//! cargo run --release -p deck-shelf --example timings -- stick PLACE [WORDS OF A SONG]...
//! cargo run --release -p deck-shelf --example timings -- folder PLACE [WORDS OF A SONG]...
//! ```

use deck_catalogue::{Catalogue, News, Source, What};
use deck_shelf::{Place, Shelf, Step, Ticket, Told};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

struct Heard {
    shelf: Shelf,
    woken: Receiver<()>,
    waiting: Vec<Told>,
    begun: Instant,
}

impl Heard {
    /// The next news, and when it came.
    fn next(&mut self) -> Option<(Duration, Told)> {
        while self.waiting.is_empty() {
            if self.shelf.quiet() {
                return None;
            }
            let _ = self.woken.recv_timeout(Duration::from_millis(20));
            self.waiting = self.shelf.told();
        }
        Some((self.begun.elapsed(), self.waiting.remove(0)))
    }
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [kind, place, asked @ ..] = &words[..] else { return println!("say stick or folder, and a place") };
    let place = if kind == "folder" { Place::Folder(place.into()) } else { Place::Stick(place.into()) };
    let (wake, woken) = channel();
    let wake = std::sync::Mutex::new(wake);
    let begun = Instant::now();
    let shelf = Shelf::new(Some(place), move || {
        let _ = wake.lock().map(|wake| wake.send(()));
    });
    let mut heard = Heard { shelf, woken, waiting: Vec::new(), begun };
    let mut songs = Arc::new(Catalogue::default());
    while let Some((at, told)) = heard.next() {
        match told {
            Told::News(News::Songs(all)) => {
                println!("{at:>10.1?}  {} songs", all.songs().len());
                songs = all;
            }
            Told::News(News::Source(source)) => {
                println!("{at:>10.1?}  {source:?}");
                if matches!(source, Source::Ready { .. } | Source::Unreadable { .. }) {
                    break;
                }
            }
            _ => {}
        }
    }
    memory();
    for asked in asked {
        let Some(id) = songs.list(What::Found(asked), None, false).first().copied() else {
            println!("nothing is called {asked}");
            continue;
        };
        println!("\n{}", songs.song(id).map(|song| format!("{song:?}")).unwrap_or_default());
        heard.begun = Instant::now();
        heard.shelf.cover(id);
        while let Some((at, told)) = heard.next() {
            if let Told::News(News::Cover { cover, .. }) = told {
                println!("{at:>10.1?}  the cover: {cover:?}");
            }
        }
        heard.begun = Instant::now();
        let ticket: Ticket = heard.shelf.load(id);
        let mut waves = 0;
        while let Some((at, told)) = heard.next() {
            let Told::Load { ticket: own, step } = told else { continue };
            if own != ticket {
                continue;
            }
            match step {
                Step::Open(opened) => {
                    let beats = opened.beats.is_some();
                    println!("{at:>10.1?}  open, beats: {beats}, waveform: {}", opened.wave.is_some());
                }
                Step::Wave(_) => waves += 1,
                Step::Beats { bpm, first, .. } => println!("{at:>10.1?}  beats: {bpm} {first:?}"),
                other => println!("{at:>10.1?}  {other:?}"),
            }
        }
        println!("{:>10.1?}  all of it, {waves} waveforms", heard.begun.elapsed());
    }
    memory();
    let begun = Instant::now();
    drop(heard);
    println!("{:>10.1?}  to end it", begun.elapsed());
}

fn memory() {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let lines = status.lines().filter(|line| line.starts_with("VmRSS") || line.starts_with("VmHWM"));
    println!("{}", lines.collect::<Vec<_>>().join("  "));
}
