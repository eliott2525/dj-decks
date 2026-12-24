//! Turns the report into text for people. Every number comes from the JSON, so the two can't disagree.

use serde_json::Value;
use std::fmt::Write as _;
use std::io::Write as _;

/// Prints to the output, or to the error output. Nobody may be reading any more, and that is no mistake.
pub fn say(to_errors: bool, text: &str) {
    let _ = if to_errors { std::io::stderr().write_all(text.as_bytes()) } else { print(text) };
}

/// Prints to the output, and says if that worked.
pub fn print(text: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    out.write_all(text.as_bytes())?;
    out.flush()
}

fn count(report: &Value, place: &str) -> u64 {
    report.pointer(place).and_then(Value::as_u64).unwrap_or(0)
}

fn real(report: &Value, place: &str) -> f64 {
    report.pointer(place).and_then(Value::as_f64).unwrap_or(0.0)
}

fn word<'a>(report: &'a Value, place: &str) -> &'a str {
    report.pointer(place).and_then(Value::as_str).unwrap_or("not known")
}

/// What was late, missing or broken.
pub fn problems(report: &Value) -> Vec<String> {
    let late = if report["real_time"] == true { "blocks came late" } else { "blocks took longer than they last" };
    let kinds = [
        ("/late/blocks", late),
        ("/late/presses", "presses came late"),
        ("/late/hands", "movements of the hand came late"),
        ("/missing_frames", "frames weren't decoded in time"),
        ("/card_errors/xruns", "times, the card ran out of sound"),
        ("/card_errors/other", "other errors of the card"),
        ("/sound/broken", "values of the sound weren't a number"),
        ("/memory/allocations", "times, the thread of the sound reserved or freed memory"),
    ];
    let found = kinds.into_iter().map(|(place, what)| (count(report, place), what));
    let mut list: Vec<String> =
        found.filter(|(count, _)| *count > 0).map(|(count, what)| format!("{count} {what}")).collect();
    let still = real(report, "/late/stood_still_ms");
    if still > 0.0 {
        list.push(format!("the sound stood still for {still} ms, and no late block above counts that"));
    }
    list
}

/// What makes the numbers worth less, or needs a word.
fn warnings(report: &Value) -> Vec<String> {
    let mut list = Vec::new();
    match word(report, "/machine/governor") {
        "performance" => {}
        "not known" => list.push("The system doesn't say whether the clock of the processor can change.".into()),
        name => list.push(format!(
            "The governor is '{name}', so the clock of the processor can change while it plays. Times are only steady \
             with 'performance'."
        )),
    }
    let (asked, got) = (count(report, "/priority/asked"), count(report, "/priority/got"));
    if got < asked {
        list.push(format!(
            "It asked for the real-time priority {asked}, and the system gave {}.",
            match got {
                0 => "none".to_string(),
                got => got.to_string(),
            }
        ));
    }
    if asked > 0 && report.pointer("/priority/memory_locked") != Some(&Value::Bool(true)) {
        list.push("The system didn't let it keep its memory in place.".into());
    }
    let (cores, allowed) = (count(report, "/machine/cores"), count(report, "/machine/allowed_cores"));
    if allowed < cores {
        list.push(format!("Something on this computer let it use only {allowed} of the {cores} cores."));
    }
    if word(report, "/build/profile") != "release" {
        list.push("This isn't a release build, so it is much slower than it could be.".into());
    }
    list
}

fn time_line(name: &str, times: &Value) -> String {
    let of = |key: &str| times[key].as_f64().unwrap_or(0.0);
    // A long name can come from somebody's own script.
    let name: String = name.chars().take(30).collect();
    format!(
        "{name:<30} {:>8} {:>8.1} {:>8.1} {:>8.1} {:>8.1} {:>8.1} {:>7.1}%\n",
        times["blocks"].as_u64().unwrap_or(0),
        of("mean_us"),
        of("p50_us"),
        of("p99_us"),
        of("p999_us"),
        of("max_us"),
        of("max_percent"),
    )
}

/// How long the parts of one song took.
fn loading(times: &Value) -> String {
    let after = |key: &str, what: &str, never: &str| match times[key].as_f64() {
        Some(millis) => format!("{what} after {millis} ms"),
        None => never.into(),
    };
    format!(
        "{}, {}, {}",
        after("first_sound_ms", "first sound", "always there"),
        after("read_ms", "the file was read", "the file wasn't read to its end yet"),
        after("whole_ms", "everything decoded", "not decoded to its end when it stopped"),
    )
}

pub fn text(report: &Value, notes: &[String], problems: &[String]) -> String {
    let mut text = String::new();
    // Writing into a `String` can't fail.
    let mut line = |args: std::fmt::Arguments| {
        let _ = text.write_fmt(args);
        text.push('\n');
    };
    let real_time = report["real_time"] == true;
    let place = match word(report, "/to") {
        "nowhere" => "nowhere: a pretend card with a pretend clock. It says nothing about real time".into(),
        "clock" => "clock: a pretend card on the real clock. It says nothing about a sound card".into(),
        _ => format!("card: the real sound card '{}'", word(report, "/sound_card")),
    };
    line(format_args!("To {place}."));
    line(format_args!(
        "Version {}, {} build. {}, {} cores, {}, governor {}.",
        word(report, "/version"),
        word(report, "/build/profile"),
        word(report, "/machine/cpu"),
        count(report, "/machine/cores"),
        word(report, "/machine/arch"),
        word(report, "/machine/governor"),
    ));
    line(format_args!(
        "Script '{}': {} s of sound, {} Hz, blocks of {} ({} µs each). Runs: {}. Busy threads: {}.",
        word(report, "/script"),
        real(report, "/seconds"),
        count(report, "/rate"),
        count(report, "/block"),
        real(report, "/time/deadline_us"),
        count(report, "/runs"),
        count(report, "/busy"),
    ));

    line(format_args!(""));
    line(format_args!(
        "{:<30} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "Time of a block, in µs", "blocks", "mean", "half", "99%", "99.9%", "slowest", "of block"
    ));
    let mut times = time_line("everything together", &report["time"]);
    for section in report["sections"].as_array().into_iter().flatten() {
        times += &time_line(&format!("  {}", section["name"].as_str().unwrap_or_default()), section);
    }
    line(format_args!("{}", times.trim_end()));
    if count(report, "/time/blocks") > 0 {
        line(format_args!(
            "The slowest was at {} s, in '{}'.",
            real(report, "/time/max_at"),
            word(report, "/time/max_in")
        ));
    }
    line(format_args!(""));
    if real_time {
        line(format_args!(
            "Late blocks:  {} (took too long {}, ready too late {}, left out {})",
            count(report, "/late/blocks"),
            count(report, "/late/took_too_long"),
            count(report, "/late/ready_too_late"),
            count(report, "/late/left_out"),
        ));
        line(format_args!(
            "Stood still:  {} ms more, in long holes and at the ends",
            real(report, "/late/stood_still_ms")
        ));
        line(format_args!(
            "Woke up late: half of the time under {} µs, 99% under {} µs, at most {} µs",
            real(report, "/wake/p50_us"),
            real(report, "/wake/p99_us"),
            real(report, "/wake/max_us"),
        ));
    } else {
        line(format_args!(
            "Late blocks:  {} took longer than they last in every run, {} in at least one (the slowest {} µs)",
            count(report, "/late/blocks"),
            count(report, "/late/once"),
            real(report, "/late/once_max_us"),
        ));
    }
    line(format_args!(
        "Late presses: {}. Late movements of the hand: {}. Frames not decoded in time: {}.",
        count(report, "/late/presses"),
        count(report, "/late/hands"),
        count(report, "/missing_frames"),
    ));
    if word(report, "/to") == "card" {
        line(format_args!(
            "Card:         {} xruns, {} other errors",
            count(report, "/card_errors/xruns"),
            count(report, "/card_errors/other"),
        ));
    }
    line(format_args!(
        "Memory:       {} MB for the track, {} MB for the deck, {} MB at most, {} MB at the end",
        real(report, "/memory/track_mb"),
        real(report, "/memory/deck_mb"),
        real(report, "/memory/peak_mb"),
        real(report, "/memory/end_mb"),
    ));
    line(format_args!(
        "Sound thread: {} times memory reserved or freed, {} page faults, {}% of a core. The whole program: {}%",
        count(report, "/memory/allocations"),
        count(report, "/memory/page_faults"),
        real(report, "/cpu/sound_percent"),
        real(report, "/cpu/process_percent"),
    ));
    if report["decode"].is_object() {
        line(format_args!("Loading:      {}", loading(&report["decode"])));
    }
    for load in report["loads"].as_array().into_iter().flatten().filter(|load| load["at"].is_number()) {
        let what = if load["refused"].is_string() {
            "it can't be played, so the song before stayed on the deck".into()
        } else if load["left"] == true {
            "somebody chose another song before it could play".into()
        } else if load["on_deck_at"].is_null() {
            "the run was over before it could play".into()
        } else {
            loading(load)
        };
        line(format_args!("  at {:>7} s: {what}", real(load, "/at")));
    }
    if report["temperature"].is_object() {
        line(format_args!(
            "Temperature:  {} °C at the start, {} at most, {} at the end ({})",
            real(report, "/temperature/start"),
            real(report, "/temperature/max"),
            real(report, "/temperature/end"),
            word(report, "/temperature/from"),
        ));
    }
    if report["clock_mhz"].is_object() {
        let (min, max) = (real(report, "/clock_mhz/min"), real(report, "/clock_mhz/max"));
        line(format_args!("Clock:        {min} to {max} MHz"));
    }
    if let Some(throttled) = report["throttled"].as_str() {
        line(format_args!("Raspberry Pi: {throttled}"));
    }
    if let Some(hash) = report.pointer("/sound/hash").and_then(Value::as_str) {
        line(format_args!("Sound:        {hash}, {} frames", count(report, "/sound/frames")));
    }
    line(format_args!(""));
    for note in warnings(report).iter().chain(notes) {
        line(format_args!("Note: {note}"));
    }
    let once = count(report, "/late/once");
    if problems.is_empty() && once > 0 {
        line(format_args!(
            "Nothing was missing or broken, and no block was too slow in every run. But {once} took longer than they last in \
             at least one run, the slowest {} µs of {}. That usually comes from the computer, but not always.",
            real(report, "/late/once_max_us"),
            real(report, "/time/deadline_us"),
        ));
    } else if problems.is_empty() {
        line(format_args!("Nothing was late, missing or broken."));
    }
    for problem in problems {
        line(format_args!("PROBLEM: {problem}."));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn once_is_no_problem_and_the_first_line_says_where() {
        let mut report = json!({"to": "nowhere", "real_time": false, "late": {"blocks": 0, "once": 3}});
        assert!(problems(&report).is_empty());
        let words = text(&report, &[], &[]);
        assert!(words.lines().next().unwrap().contains("nowhere"));
        assert!(!words.contains("Nothing was late") && words.contains("But 3 took longer"), "{words}");
        report["late"]["blocks"] = json!(2);
        report["missing_frames"] = json!(1);
        assert_eq!(problems(&report).len(), 2);
        report["late"]["stood_still_ms"] = json!(2496.0);
        assert!(problems(&report)[2].contains("2496"));
    }
}
