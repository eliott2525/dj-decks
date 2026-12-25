//! Draws `pins.svg` from the pin table:
//!   cargo run -p board-tapes --bin draw-pins
use std::{fs, path::Path};

fn main() -> std::io::Result<()> {
    fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join("../pins.svg"), board_tapes::drawing::pins())
}
