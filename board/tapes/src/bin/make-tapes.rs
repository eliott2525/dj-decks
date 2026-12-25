//! Writes all tapes and their news into the folder `recordings`:
//!   cargo run -p board-tapes --bin make-tapes
use std::{fs, path::Path};

use board_tapes::scenes;

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../recordings");
    fs::create_dir_all(&folder)?;
    for scene in scenes() {
        let news: String = scene.tape.tell().0.into_iter().map(|told| told.line + "\n").collect();
        fs::write(folder.join(format!("{}.tape", scene.name)), scene.tape.write())?;
        fs::write(folder.join(format!("{}.news", scene.name)), &news)?;
        println!("{:<22} {:>4} messages, {:>3} news", scene.name, scene.tape.lines.len(), news.lines().count());
    }
    Ok(())
}
