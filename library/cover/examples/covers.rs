//! How long the covers of these files take, and how much memory.
//!
//! ```sh
//! cargo run --release -p decks-cover --example covers -- MUSIC...
//! ```

use std::time::Instant;

fn main() {
    for file in std::env::args().skip(1) {
        let begun = Instant::now();
        let squares = decks_cover::read(file.as_ref(), &[640, 96]);
        let took = begun.elapsed();
        let sides: Vec<usize> = squares.iter().flatten().map(|square| square.side).collect();
        println!("{took:>10.1?}  {sides:?}  {file}");
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().filter(|line| line.starts_with("VmHWM")).for_each(|line| println!("{line}"));
}
