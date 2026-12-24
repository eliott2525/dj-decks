//! Writes all tapes and their news into the folder `recordings`:
//!   cargo run -p board-tapes --bin make-tapes
use std::{fs, path::Path};

use board_message::Reader;
use board_tapes::{news_line, play, scenes};

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../recordings");
    fs::create_dir_all(&folder)?;
    for scene in scenes() {
        let mut news = String::new();
        play(&scene.tape.lines, &mut Reader::new(), &mut |at, n| news += &(news_line(at, &n) + "\n"));
        fs::write(folder.join(format!("{}.tape", scene.name)), scene.tape.write())?;
        fs::write(folder.join(format!("{}.news", scene.name)), &news)?;
        println!("{:<22} {:>4} messages, {:>3} news", scene.name, scene.tape.lines.len(), news.lines().count());
    }
    Ok(())
}
