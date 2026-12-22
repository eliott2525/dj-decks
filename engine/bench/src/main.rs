//! `cargo run --release -p deck-bench` measures everything and prints it.

use deck_bench::report::{Measurement, Row, run_self_check};
use std::process::ExitCode;

fn column_width(name: &str) -> usize {
    match name {
        "Exact" | "Pitch" | "First" => 6,
        "Beat" | "Level" => 8,
        _ => 7,
    }
}

fn format_value(m: &Measurement) -> String {
    let raw = match (m.name, m.value) {
        (_, None) => {
            if matches!(m.name, "Beat" | "Level" | "Shape") {
                "missed".to_string()
            } else {
                "none".to_string()
            }
        }
        ("Exact", Some(v)) => format!("{}", v.round() as u64),
        ("Click" | "Shape" | "Noise", Some(v)) => {
            if v.is_infinite() && v.is_sign_negative() {
                "-inf".to_string()
            } else {
                format!("{v:.1}")
            }
        }
        ("Beat" | "Level" | "Pitch", Some(v)) => format!("{v:.2}"),
        ("Pos", Some(v)) => format!("{v:.1}"),
        ("Slow" | "First", Some(v)) => format!("{v:.1}%"),
        (_, Some(v)) => format!("{v:.2}"),
    };
    if !m.ok && !m.info { format!("{raw}!") } else { raw }
}

fn format_table(rows: &[Row]) -> Vec<String> {
    let Some(first) = rows.first() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    lines.push(format!("OS: {}, CPU: {}", std::env::consts::OS, std::env::consts::ARCH));
    lines.push(String::new());

    let mut head = format!("{:<10}", "Deck");
    let mut limits = format!("{:<10}", "");
    let mut rule = "-".repeat(10);
    for m in &first.measurements {
        let w = column_width(m.name);
        head.push_str(&format!("  {:>w$}", m.name));
        limits.push_str(&format!("  {:>w$}", m.limit));
        rule.push_str("  ");
        rule.push_str(&"-".repeat(w));
    }
    lines.push(head);
    lines.push(limits);
    lines.push(rule);

    for row in rows {
        let mut line = format!("{:<10}", row.name);
        for m in &row.measurements {
            let w = column_width(m.name);
            line.push_str(&format!("  {:>w$}", format_value(m)));
        }
        lines.push(line);
    }

    lines.push(String::new());
    lines.push("! = over the limit".to_string());
    lines
}

fn parse_args() -> Result<bool, String> {
    let mut skip_time = false;
    for arg in std::env::args().skip(1) {
        if arg == "--skip-time" {
            skip_time = true;
        } else {
            return Err(format!("unknown argument: {arg}\nusage: deck-bench [--skip-time]"));
        }
    }
    Ok(skip_time)
}

fn main() -> ExitCode {
    let skip_time = match parse_args() {
        Ok(skip) => skip,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::FAILURE;
        }
    };

    let rows = run_self_check(skip_time);
    for line in format_table(&rows) {
        println!("{line}");
    }

    if rows.iter().all(Row::matches_expectation) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_stays_within_100_characters() {
        let rows = run_self_check(false);
        for line in format_table(&rows) {
            assert!(line.len() <= 100, "line too wide ({} chars): {line}", line.len());
        }
    }
}
