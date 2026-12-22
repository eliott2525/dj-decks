//! `cargo run --release -p deck-bench` runs the bench self-check and then measures the real `deck_core::Engine`.

use deck_bench::report::baseline::{DB_ZERO_FLOOR, json_value};
use deck_bench::report::{
    Baseline, Comparison, Measurement, NOT_BUILT, RealMeasurement, Row, cpu_name, measure_open_file, measure_real_deck,
    run_self_check,
};
use deck_core::Engine;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_WIDTH: usize = 100;

static QUIET_PANICS: AtomicBool = AtomicBool::new(false);

fn install_quiet_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !QUIET_PANICS.load(Ordering::Relaxed) {
            default_hook(info);
        }
    }));
}

fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    if width <= 2 {
        return text.chars().take(width).collect();
    }
    let mut out: String = text.chars().take(width - 2).collect();
    out.push_str("..");
    out
}

fn column_width(name: &str) -> usize {
    match name {
        "Pitch" | "First" => 6,
        "Beat" | "Level" => 8,
        _ => 7,
    }
}

fn format_self_value(m: &Measurement) -> String {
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
        ("Pitch", Some(v)) => format!("{v:.3}"),
        ("Pos", Some(v)) => format!("{v:.1}"),
        ("Slow" | "First", Some(v)) => format!("{v:.1}%"),
        (_, Some(v)) => format!("{v:.2}"),
    };
    if !m.ok && !m.info { format!("{raw}!") } else { raw }
}

fn format_self_table(rows: &[Row], cpu: &str) -> Vec<String> {
    let Some(first) = rows.first() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let header = format!("OS: {}, CPU: {} ({cpu})", std::env::consts::OS, std::env::consts::ARCH);
    lines.push(fit(&header, MAX_WIDTH));
    lines.push(String::new());
    lines.push("Self-check (pretend decks)".to_string());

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
            line.push_str(&format!("  {:>w$}", format_self_value(m)));
        }
        lines.push(line);
    }

    lines.push(String::new());
    lines.push("! = over the limit".to_string());
    lines
}

fn format_accepted_db(v: f64) -> String {
    if v <= DB_ZERO_FLOOR + 0.1 { "-inf dB".to_string() } else { format!("{v:.1} dB") }
}

fn format_accepted(m: &RealMeasurement, baseline: &Baseline, current_cpu: &str) -> (String, bool) {
    if m.time_dependent && baseline.has_different_cpu(current_cpu) {
        return ("diff cpu".to_string(), false);
    }
    match m.key {
        "press_max_ms" => {
            let min = baseline.values.get("press_min_ms").copied();
            let max = baseline.values.get("press_max_ms").copied();
            match (min, max) {
                (Some(lo), Some(hi)) => {
                    let worse = m
                        .baseline_values
                        .iter()
                        .any(|&(k, v)| baseline.compare(k, v, false, current_cpu) == Comparison::Worse);
                    (format!("{lo:.2}..{hi:.2} ms"), worse)
                }
                _ => ("-".to_string(), false),
            }
        }
        "slow_pct" | "kl_slow_pct" | "wheel_slow_pct" => {
            let us_key = match m.key {
                "kl_slow_pct" => "kl_slow_us",
                "wheel_slow_pct" => "wheel_slow_us",
                _ => "slow_us",
            };
            let us = baseline.values.get(us_key).copied();
            let pct = baseline.values.get(m.key).copied();
            match (us, pct) {
                (Some(u), Some(p)) => {
                    let worse = m
                        .baseline_values
                        .iter()
                        .any(|&(k, v)| baseline.compare(k, v, true, current_cpu) == Comparison::Worse);
                    (format!("{u:.1}us {p:.1}%"), worse)
                }
                _ => ("-".to_string(), false),
            }
        }
        _ => {
            let Some(&acc) = baseline.values.get(m.key) else {
                return ("-".to_string(), false);
            };
            let text = match m.key {
                "exact_wrong" | "ten_min_wrong" | "loop_laps_wrong" | "wheel_place_wrong" => {
                    format!("{}", acc.round() as u64)
                }
                "pos_frames" | "loop_pos_frames" | "slip_hour_frames" | "nudge_frames" => format!("{acc:.2} fr"),
                "click_db"
                | "shape_db"
                | "cue_attack_db"
                | "noise_db"
                | "false_notes_db"
                | "loop_click_db"
                | "loop_first_shape_db"
                | "loop_shape_db"
                | "tempo_noise_db"
                | "tempo_false_db"
                | "tempo_click_db"
                | "tempo_loop_click_db"
                | "kl_first_kick_db"
                | "kl_switch_db"
                | "kl_loop_clk_db"
                | "wheel_false_db"
                | "wheel_click_db"
                | "nudge_click_db" => format_accepted_db(acc),
                "beat_ms" | "loop_first_beat_ms" | "loop_beat_ms" | "tempo_moves_ms" | "tempo_loop_beat_ms"
                | "kl_beat_ms" | "kl_loop_beat_ms" | "wheel_pad_ms" | "wheel_jog_ms" | "wheel_scratch_ms"
                | "wheel_touches_ms" | "jumps_ms" => format!("{acc:.3} ms"),
                "level_db" | "high_notes_db" | "loop_first_level_db" | "loop_level_db" | "tempo_high_db" => {
                    format!("{acc:.3} dB")
                }
                "loop_hold_db" => format!("{acc:.4} dB"),
                "pitch_cents" => format!("{acc:.4} c"),
                "kl_pitch_cents" => format!("{acc:.3} c"),
                "speed_pct" | "tempo_speed_pct" => format!("{acc:.5}%"),
                "memory_mb" => format!("{acc:.2} MB"),
                _ => format!("{acc:.3}"),
            };
            // The row "Jumps" keeps four numbers, and shows one.
            let values = if m.key == "jumps_ms" {
                m.baseline_values.clone()
            } else {
                m.value.map(|v| (m.key, v)).into_iter().collect()
            };
            let worse = values
                .iter()
                .any(|&(key, v)| baseline.compare(key, v, m.time_dependent, current_cpu) == Comparison::Worse);
            (text, worse)
        }
    }
}

fn format_real_table(
    results: &[RealMeasurement],
    baseline: &Baseline,
    current_cpu: &str,
    skip_time: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("Real deck (Engine)".to_string());
    lines.push(format!(
        "{:<16}  {:<12}  {:>14}  {:>14}  {:<6}  {:<28}",
        "Measure", "Target", "Accepted", "Result", "Status", "Note"
    ));
    lines.push(format!(
        "{}  {}  {}  {}  {}  {}",
        "-".repeat(16),
        "-".repeat(12),
        "-".repeat(14),
        "-".repeat(14),
        "-".repeat(6),
        "-".repeat(28)
    ));

    let mut any_worse = false;
    for m in results {
        let (accepted, worse) = format_accepted(m, baseline, current_cpu);
        if worse && m.ok {
            any_worse = true;
        }
        let status = if !m.ok && !m.info {
            "FAIL"
        } else if m.display == NOT_BUILT {
            "-"
        } else if worse {
            "ok*"
        } else {
            "ok"
        };
        let line = format!(
            "{:<16}  {:<12}  {:>14}  {:>14}  {:<6}  {}",
            fit(m.name, 16),
            fit(m.target, 12),
            fit(&accepted, 14),
            fit(&m.display, 14),
            status,
            fit(&m.note, 28),
        );
        lines.push(line.trim_end().to_string());
    }

    lines.push(String::new());
    lines.push("Press to sound is Engine only; sound card delay, 1 block and 1 ms come on top.".to_string());
    if any_worse {
        lines.push("* = worse than accepted baseline (margin exceeded)".to_string());
    }
    if !skip_time && baseline.has_different_cpu(current_cpu) {
        lines.push("Times not compared with baseline (different CPU).".to_string());
    }
    lines
}

#[derive(Debug, PartialEq, Eq)]
struct Args {
    skip_time: bool,
    accept: bool,
    file: Option<PathBuf>,
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut out = Args { skip_time: false, accept: false, file: None };
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--skip-time" {
            out.skip_time = true;
        } else if arg == "--accept" {
            out.accept = true;
        } else if arg == "--file" {
            let Some(path) = iter.next() else {
                return Err(
                    "missing path after --file\nusage: deck-bench [--skip-time] [--accept] [--file PATH]".into()
                );
            };
            out.file = Some(PathBuf::from(path));
        } else if let Some(path) = arg.strip_prefix("--file=") {
            if path.is_empty() {
                return Err(
                    "missing path after --file=\nusage: deck-bench [--skip-time] [--accept] [--file PATH]".into()
                );
            }
            out.file = Some(PathBuf::from(path));
        } else {
            return Err(format!("unknown argument: {arg}\nusage: deck-bench [--skip-time] [--accept] [--file PATH]"));
        }
    }
    Ok(out)
}

fn build_updated_baseline(
    existing: &Baseline,
    results: &[RealMeasurement],
    current_cpu: &str,
    skip_time: bool,
) -> Baseline {
    let mut next = if skip_time { existing.clone() } else { Baseline::default() };
    if !skip_time {
        next.cpu = Some(current_cpu.to_string());
    }
    for m in results {
        for &(key, val) in &m.baseline_values {
            if let Some(clean) = json_value(key, val) {
                next.values.insert(key.to_string(), clean);
            }
        }
    }
    next
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::FAILURE;
        }
    };

    install_quiet_panic_hook();
    let cpu = cpu_name();

    let rows = run_self_check(args.skip_time);
    for line in format_self_table(&rows, &cpu) {
        println!("{line}");
    }

    let baseline_path = Baseline::default_path();
    let baseline = match Baseline::load(&baseline_path) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    QUIET_PANICS.store(true, Ordering::Relaxed);
    let mut real =
        measure_real_deck(args.skip_time, &|rate| Box::new(Engine::with_key_lock(rate, Some(stretch_own::make))));
    // Once a function has an accepted result, a deck without it has lost it.
    for m in real.iter_mut().filter(|m| m.display == NOT_BUILT) {
        m.info = !baseline.values.contains_key(m.key);
    }
    if let Some(path) = &args.file {
        real.extend(measure_open_file(path));
    }
    QUIET_PANICS.store(false, Ordering::Relaxed);

    for line in format_real_table(&real, &baseline, &cpu, args.skip_time) {
        println!("{line}");
    }

    let self_ok = rows.iter().all(Row::matches_expectation);
    let real_ok = real.iter().all(|m| m.info || m.ok);

    if args.accept {
        if !self_ok || !real_ok {
            eprintln!("Not writing baseline.json because one or more checks failed.");
            return ExitCode::FAILURE;
        }
        let updated = build_updated_baseline(&baseline, &real, &cpu, args.skip_time);
        if let Err(err) = updated.save(&baseline_path) {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
        println!("Accepted baseline saved.");
    }

    if self_ok && real_ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_table_stays_within_100_characters() {
        let rows = run_self_check(false);
        for line in format_self_table(&rows, "Intel(R) Core(TM) i5-10505 CPU @ 3.20GHz with extra long text") {
            assert!(line.chars().count() <= 100, "line too wide ({} chars): {line}", line.chars().count());
        }
    }

    #[test]
    fn real_table_stays_within_100_characters_on_panic_and_baseline() {
        let mut baseline = Baseline { cpu: Some("Other CPU".to_string()), values: Default::default() };
        baseline.values.insert("click_db".to_string(), -115.0);
        baseline.values.insert("slow_us".to_string(), 40.0);
        baseline.values.insert("slow_pct".to_string(), 0.7);
        baseline.values.insert("press_min_ms".to_string(), 2.0);
        baseline.values.insert("press_max_ms".to_string(), 2.0);

        let real = measure_real_deck(true, &|_| panic!("a deck that can't be made"));
        assert!(real.len() >= 10, "expected all real measures to run after panics, got {}", real.len());
        assert!(real.iter().all(|m| !m.ok), "a deck that can't be made fails every measure");

        for line in format_real_table(&real, &baseline, "Test CPU", false) {
            assert!(line.chars().count() <= 100, "line too wide ({} chars): {line}", line.chars().count());
        }
    }

    #[test]
    fn cli_argument_parsing() {
        assert_eq!(
            parse_args(["--skip-time", "--accept", "--file", "a.mp3"].map(String::from)),
            Ok(Args { skip_time: true, accept: true, file: Some(PathBuf::from("a.mp3")) })
        );
        assert_eq!(
            parse_args(["--file=b.flac"].map(String::from)),
            Ok(Args { skip_time: false, accept: false, file: Some(PathBuf::from("b.flac")) })
        );
        assert!(parse_args(["--file"].map(String::from)).is_err());
        assert!(parse_args(["--bogus"].map(String::from)).is_err());
    }
}
