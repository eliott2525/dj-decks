//! Looks at the waveform format: do the kicks stand on the lines of the grid, how small can the bytes get, and what
//! would a smallest and a largest number for each column add? It also draws one track.
//!
//! ```text
//! cargo run --release -p library-prepare --example shapes -- FOLDER [tracks 6] [first seed 0]
//! ```
//!
//! It uses `gzip` when it is there.

mod common;

use common::{frames, made_up};
use library_wave::{Column, PER_SECOND, Wave, draw};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

/// The size in bytes when each number is written as its change from the last one, with fewer bits for small changes
/// (Rice coding). The best choice of bits is made again for every 64 numbers.
fn packed(columns: &[Column]) -> usize {
    let planes: [fn(&Column) -> u8; 4] = [|c| c.peak, |c| c.low, |c| c.mid, |c| c.high];
    let mut bits = 0;
    for plane in planes {
        let numbers: Vec<i32> = std::iter::once(0).chain(columns.iter().map(|c| i32::from(plane(c)))).collect();
        let changes: Vec<u32> = numbers.windows(2).map(|w| w[1] - w[0]).map(|d| (d << 1 ^ d >> 31) as u32).collect();
        for block in changes.chunks(64) {
            bits += 3 + (0..8).map(|k| block.iter().map(|v| (v >> k) as usize + 1 + k).sum::<usize>()).min().unwrap();
        }
    }
    bits / 8
}

fn gzipped(folder: &Path, bytes: &[u8]) -> usize {
    let file = folder.join("wave.bin");
    std::fs::write(&file, bytes).unwrap();
    Command::new("gzip").args(["-9", "-c"]).arg(&file).output().map_or(0, |output| output.stdout.len())
}

/// Bars from the middle up and down: the whole peak in grey, then low, middle and high on top of each other.
fn bars(columns: &[Column], lines: &[f64], top: f64) -> String {
    let mut out = String::new();
    let wide = 1200.0 / columns.len() as f64;
    let middle = top + 90.0;
    for (n, c) in columns.iter().enumerate() {
        for (height, colour) in [(c.peak, "#ccc"), (c.low, "#2563eb"), (c.mid, "#f59e0b"), (c.high, "#111")] {
            let (x, h) = (n as f64 * wide, f64::from(height) * 80.0 / 255.0);
            let (y, h) = (middle - h, 2.0 * h);
            writeln!(out, r#"<rect x="{x:.2}" y="{y:.1}" width="{wide:.2}" height="{h:.1}" fill="{colour}"/>"#)
                .unwrap();
        }
    }
    for line in lines {
        let x = line * wide;
        writeln!(out, r#"<path d="M{x:.2} {top}v180" stroke="red" stroke-width="1"/>"#).unwrap();
    }
    out
}

fn picture(wave: &Wave, grid: impl Fn(f64) -> f64, from: f64) -> String {
    let column = |time: f64| time * f64::from(PER_SECOND);
    let part = |seconds: f64| {
        let start = column(from) as usize;
        let lines = (0..2000).map(|n| column(grid(f64::from(n))) - start as f64);
        let columns = &wave.columns[start..start + column(seconds) as usize];
        let lines: Vec<f64> = lines.filter(|&line| line >= 0.0 && line < columns.len() as f64).collect();
        (columns, lines)
    };
    let ((four, lines4), (half, lines05)) = (part(4.0), part(0.5));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600"><rect width="1200" height="600" fill="#fff"/>
{}{}{}</svg>"##,
        bars(&wave.overview(1200), &[], 0.0),
        bars(four, &lines4, 200.0),
        bars(half, &lines05, 400.0)
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |n: usize, other: u64| args.get(n).and_then(|text| text.parse().ok()).unwrap_or(other);
    let folder = Path::new(args.first().expect("say in which folder"));
    std::fs::create_dir_all(folder).unwrap();
    let (tracks, first) = (number(1, 6), number(2, 0));
    // For kicks that rise fast, then for slow ones: next to the known beat, and next to the found one.
    let mut by_place: [BTreeMap<i64, usize>; 4] = Default::default();
    println!(
        "| Track | KB for 6 minutes | gzip | Rice | Columns whose two sides differ by over 10% |\n|---|---|---|---|---|"
    );
    for seed in first..first + tracks {
        let recipe = made_up::Recipe { seconds: 180.0, ..made_up::Recipe::random(seed) };
        let made = made_up::make(&recipe);
        let wave = draw(&made.track);
        let found = beat_finder::find(&made.track);
        // Where the low sound begins to rise, near each beat with a kick: the first column above a third of the way.
        // Only house has a kick on every beat.
        let kicks = made.hit.iter().filter(|beat| recipe.style == made_up::Style::House && **beat > 0.1);
        let slow = if recipe.attack_ms > 3.0 { 2 } else { 0 };
        for &beat in kicks.filter(|beat| **beat < 179.0) {
            let near = (beat * 150.0) as usize;
            let low = |n: usize| i32::from(wave.columns[n].low);
            let (before, top) = (low(near - 3), (near..near + 8).map(low).max().unwrap());
            // In quiet tracks, or when the bass is as loud as the kick, there is no step to see.
            if top - before < 60 {
                continue;
            }
            let best = (near - 3..near + 8).find(|&n| 3 * (low(n) - before) > top - before).unwrap();
            *by_place[slow].entry(best as i64 - near as i64).or_default() += 1;
            if let Some(found) = found {
                let gap = 60.0 / found.bpm;
                let line = found.first + ((beat - found.first) / gap).round() * gap;
                *by_place[slow + 1].entry(best as i64 - (line * 150.0) as i64).or_default() += 1;
            }
        }
        // The loudest number above and below the middle, in each column.
        let all = frames(&made.track);
        let step = recipe.rate as usize / 150;
        let uneven = all.chunks(step).filter(|part| {
            let up = part.iter().map(|f| f[0]).fold(0.0, f32::max);
            let down = part.iter().map(|f| -f[0]).fold(0.0, f32::max);
            up.max(down) > 0.02 && (up - down).abs() > 0.1 * up.max(down)
        });
        let bytes = wave.to_bytes();
        println!(
            "| {seed} | {:.0} | {:.0}% | {:.0}% | {:.0}% |",
            2.0 * bytes.len() as f64 / 1000.0,
            100.0 * gzipped(folder, &bytes) as f64 / bytes.len() as f64,
            100.0 * packed(&wave.columns) as f64 / bytes.len() as f64,
            100.0 * uneven.count() as f64 / all.chunks(step).len() as f64
        );
        if seed == first {
            let grid = |n: f64| found.map_or(0.0, |f| f.first + n * 60.0 / f.bpm);
            std::fs::write(folder.join("wave.svg"), picture(&wave, grid, 60.0)).unwrap();
        }
    }
    let names = ["the known beat, 0 to 3 ms", "the found beat, 0 to 3 ms", "the known beat, 6 to 10 ms"];
    for (name, places) in names.iter().chain(&["the found beat, 6 to 10 ms"]).zip(&by_place) {
        let all: usize = places.values().sum();
        println!("\nThe low sound begins this many columns after {name} to full volume ({all} kicks):");
        for (columns, count) in places {
            println!("  {columns:+}: {:.1}%", 100.0 * *count as f64 / all as f64);
        }
    }
}
