//! How long the covers of these files take, each read from its music file, and then from the copies:
//!
//! ```text
//! cargo run --release --example covers -- FILE...
//! ```
//!
//! The copies go into a new folder and are removed afterwards. The music is only read.
#![allow(dead_code)]
#[path = "../src/covers.rs"]
mod covers;

use covers::Covers;
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let dir = std::env::temp_dir().join(format!("decks covers {}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for side in [192, 400] {
        println!("{side} pixels:   from the file   with a copy      size");
        for file in &files {
            let ask = |covers: &mut Covers| {
                let begun = Instant::now();
                let answer = covers.read(std::slice::from_ref(file), &json!(side)).unwrap();
                (begun.elapsed(), answer.as_str().map_or(0, str::len))
            };
            let mut covers = Covers::new(&dir);
            let (first, _) = ask(&mut covers);
            let (again, size) = ask(&mut covers);
            let name = file.file_name().unwrap().display();
            println!("              {first:>13.2?} {again:>13.2?} {:>6} kB  {name}", size / 1000);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
