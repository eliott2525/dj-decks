//! Finds the beats of every music file in a folder, and prints one line for each:
//!   cargo run --release -p deck-app --example find_beats -- FOLDER

use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let Some(folder) = std::env::args_os().nth(1) else {
        eprintln!("Which folder?");
        std::process::exit(1);
    };
    let entries = std::fs::read_dir(&folder).expect("the folder can't be read");
    let mut files: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    files.sort();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Ok(decoding) = deck_decode::open(&file) else { continue };
        let (track, _) = decoding.wait();
        let start = Instant::now();
        let (found, text) = beat_finder::look(&track);
        let took = start.elapsed().as_secs_f64();
        let found = found.map_or("no steady tempo".into(), |f| {
            format!("{:.4} BPM, a beat at {:.4} s, sure {:.2}", f.bpm, f.first, f.sure)
        });
        println!("{name}: {found}, in {took:.2} s{text}");
        if let (Some(_), Some(found)) = (std::env::var_os("PROFILE"), beat_finder::find(&track)) {
            println!("{}", beat_finder::profile(&track, found));
        }
    }
}
