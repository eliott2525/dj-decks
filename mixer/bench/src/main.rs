//! `cargo run --release -p mixer-bench` measures the mixer against the targets of `mixer/SPEC.md` and prints one table. It ends
//! with 1 when a line fails.
//!
//! - `--skip-time`: without the time, for a computer that does other things too;
//! - `--json FILE`: also writes the table to a file;
//! - `--curves FILE`: only writes the measured curves of the EQ and the filter, for the page that draws them;
//! - `--clicks FILE [RATE]`: only writes the full table of what moving controls add, the worst first.

use mixer_bench::measure::hands;
use mixer_bench::report::{self, Row, Target};
use mixer_core::Mixer;
use std::process::ExitCode;

fn number(x: f64) -> String {
    match x {
        f64::NEG_INFINITY => "nothing".to_string(),
        _ if x == 0.0 || x.abs() >= 0.01 => format!("{x:.2}"),
        _ => format!("{x:.1e}"),
    }
}

fn show(rows: &[Row]) {
    println!("{:<26} {:<48} {:>10} {:<10} {:<18} passed", "what", "on what", "measured", "", "target");
    for r in rows {
        let passed = if r.target == Target::Shown {
            "-"
        } else if r.passed() {
            "yes"
        } else {
            "NO"
        };
        println!(
            "{:<26} {:<48} {:>10} {:<10} {:<18} {passed}",
            r.what,
            r.on,
            number(r.measured),
            r.unit,
            r.target_text()
        );
    }
}

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).map(|i| args.get(i + 1));
    if let Some(file) = after("--curves") {
        std::fs::write(file.ok_or("--curves needs a file")?, report::curves_json(Mixer::new))?;
        return Ok(true);
    }
    if let Some(file) = after("--clicks") {
        let place = args.iter().position(|a| a == "--clicks").unwrap_or(0);
        let rate = args.get(place + 2).map_or(Ok(48_000), |r| r.parse())?;
        let lines = hands::table(Mixer::new, &hands::cases(), &[50.0, 100.0, 400.0], &[0.0, 0.05, 0.2], &[rate]);
        let text: Vec<String> = lines.iter().map(hands::show).collect();
        std::fs::write(file.ok_or("--clicks needs a file")?, text.join("\n") + "\n")?;
        return Ok(true);
    }
    let mut rows = report::rows(Mixer::new);
    if !args.iter().any(|a| a == "--skip-time") {
        rows.extend(report::time(Mixer::new));
    }
    show(&rows);
    let failed = rows.iter().filter(|r| !r.passed()).count();
    println!("\n{} lines, {failed} failed", rows.len());
    if let Some(file) = after("--json") {
        let lines: Vec<String> = rows.iter().map(Row::json).collect();
        std::fs::write(file.ok_or("--json needs a file")?, format!("[\n{}\n]\n", lines.join(",\n")))?;
    }
    Ok(failed == 0)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
