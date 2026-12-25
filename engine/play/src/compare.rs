//! Puts two reports next to each other, and says how two saved sounds differ.

use crate::music::beats_mark;
use crate::report::say;
use crate::wav;
use serde_json::Value;
use std::fmt::Write as _;
use std::path::Path;

/// What has to be the same, and how to call it. Not the length of the track: that of an MP3 is only a guess until all of it
/// is decoded, and the mark tells another track.
const SAME: [(&str, &str); 15] = [
    ("/to", "the place where the sound went"),
    ("/sound_card", "the sound card"),
    ("/machine/cpu", "the processor"),
    ("/machine/arch", "the kind of processor"),
    ("/machine/cores", "the number of cores"),
    ("/rate", "the rate"),
    ("/block", "the block"),
    ("/script", "the script"),
    ("/script_hash", "what the script does"),
    ("/asked_seconds", "the length that was asked for"),
    ("/track/rate", "the rate of the track"),
    ("/track/made_up", "the kind of track"),
    ("/track/mark", "the track"),
    ("/track/beats", "the beats"),
    ("/format", "the format of the report"),
];

/// In real time, a run can lose a few blocks. One that lost more than this part of its length stopped early.
const LOST: f64 = 0.01;

/// What changes the numbers without making them useless.
const BETTER_SAME: [(&str, &str); 11] = [
    ("/search/answer", "what came of the search for the beats"),
    ("/search/came_at", "when the deck got its beats"),
    ("/machine/allowed_cores", "how many cores it could use"),
    ("/busy", "the number of busy threads"),
    ("/runs", "the number of runs"),
    ("/priority/got", "the real-time priority"),
    ("/priority/memory_locked", "whether the memory was kept in place"),
    ("/build/profile", "the kind of build"),
    ("/build/cpu_features", "what the processor must be able to do"),
    ("/build/rust", "the version of Rust"),
    ("/machine/kernel", "the kernel"),
];

const TIMES: [(&str, &str); 6] = [
    ("/mean_us", "mean, µs"),
    ("/p50_us", "half under, µs"),
    ("/p99_us", "99% under, µs"),
    ("/p999_us", "99.9% under, µs"),
    ("/max_us", "slowest, µs"),
    ("/max_percent", "slowest, % of a block"),
];

const REST: [(&str, &str); 28] = [
    ("/late/blocks", "late blocks"),
    ("/late/took_too_long", "  took too long"),
    ("/late/ready_too_late", "  ready too late"),
    ("/late/left_out", "  left out"),
    ("/late/stood_still_ms", "stood still besides, ms"),
    ("/late/once", "late in one run or more"),
    ("/late/once_max_us", "  slowest of any run, µs"),
    ("/late/presses", "late presses"),
    ("/late/hands", "late hands"),
    ("/missing_frames", "missing frames"),
    ("/sound/broken", "broken numbers in the sound"),
    ("/card_errors/xruns", "xruns of the card"),
    ("/card_errors/other", "other errors of the card"),
    ("/wake/p50_us", "woke late, half under, µs"),
    ("/wake/p99_us", "woke late, 99% under, µs"),
    ("/wake/max_us", "woke late, at most, µs"),
    ("/cpu/sound_percent", "sound thread, % of a core"),
    ("/cpu/process_percent", "whole program, % of a core"),
    ("/memory/track_mb", "memory of the track, MB"),
    ("/memory/deck_mb", "memory of the deck, MB"),
    ("/memory/peak_mb", "memory at most, MB"),
    ("/memory/end_mb", "memory at the end, MB"),
    ("/memory/allocations", "memory reserved or freed"),
    ("/memory/page_faults", "page faults"),
    ("/decode/first_sound_ms", "first sound decoded, ms"),
    ("/decode/whole_ms", "whole track decoded, ms"),
    ("/temperature/max", "highest temperature, °C"),
    ("/clock_mhz/min", "slowest clock, MHz"),
];

fn read(path: &Path) -> Result<Value, String> {
    let name = path.display();
    let text = std::fs::read(path).map_err(|err| format!("can't read '{name}': {err}"))?;
    let report: Value = serde_json::from_slice(&text).map_err(|err| format!("'{name}' isn't JSON: {err}"))?;
    if report["tool"] != "deck-play" || !report["time"].is_object() {
        return Err(format!("'{name}' isn't a report that 'deck-play --json' wrote"));
    }
    if report["format"] != 1 {
        return Err(format!("'{name}' comes from another version of deck-play, and this one can't read it"));
    }
    Ok(report)
}

fn show(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "nothing".into(),
        Some(Value::String(text)) => format!("'{text}'"),
        Some(other) => other.to_string(),
    }
}

/// In an older report, a place can be missing. That is the same as a place with nothing in it.
fn differ<'a>(a: &'a Value, b: &'a Value, places: &'a [(&str, &str)]) -> impl Iterator<Item = String> + 'a {
    places
        .iter()
        .filter(move |(place, _)| {
            let [x, y] = [a, b].map(|report| report.pointer(place).filter(|value| !value.is_null()));
            x != y
        })
        .map(|(place, name)| format!("{name}: {} before, {} after", show(a.pointer(place)), show(b.pointer(place))))
}

/// Whether a report doesn't know this about the song of the command line, because the run was over or another one took its
/// place before all of it was read. How soon that happens depends on the stick.
fn not_known(report: &Value, place: &str) -> bool {
    let is = |place: &str, what: &str| report.pointer(place).is_some_and(|value| value == what);
    match place {
        // A file that can't be read to its end has no mark either. But then the report says when that was known.
        "/track/mark" => is(place, "") && report.pointer("/loads/0/read_ms").is_none_or(Value::is_null),
        // The beats of the options are on the deck from the start, whatever comes of the ones in the library.
        "/track/beats" => is("/stick/why_no_grid", "not_in_time") && is(place, &beats_mark(None)),
        _ => false,
    }
}

/// The songs behind a `load`, in the order in which they were chosen. That is the same order in both, because the script is
/// the same. `certain` asks for songs that are other ones for sure. Otherwise, it asks for what one report says about a
/// song and the other one doesn't: a song that wasn't read to its end has no mark, and on another day, a slow stick can
/// bring it or its beats too late.
fn other_songs(a: &Value, b: &Value, certain: bool) -> Option<String> {
    let loads = |report: &Value| report["loads"].as_array().cloned().unwrap_or_default();
    loads(a).iter().zip(&loads(b)).enumerate().skip(1).find_map(|(number, (a, b))| {
        let differs = |a: Option<&str>, b: Option<&str>| a != b && certain == (a.is_some() && b.is_some());
        let word = |load: &Value, key: &str| load[key].as_str().filter(|word| !word.is_empty()).map(String::from);
        let [old, new] =
            [a, b].map(|load| [word(load, "mark"), word(load, "beats").filter(|_| load["beats_at"].is_number())]);
        let on_deck = [a, b].map(|load| load["on_deck_at"].is_number());
        let what = if differs(old[0].as_deref(), new[0].as_deref()) {
            "the track of"
        } else if differs(old[1].as_deref(), new[1].as_deref()) {
            "the beats of"
        } else if !certain && on_deck[0] != on_deck[1] {
            "whether the deck got"
        } else {
            return None;
        };
        Some(format!("{what} song {number} that was loaded"))
    })
}

/// Whether both made about as much sound.
fn as_long(a: &Value, b: &Value) -> bool {
    match (a["seconds"].as_f64(), b["seconds"].as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= LOST * a.max(b),
        (a, b) => a == b,
    }
}

/// One line for each number that at least one of them has.
fn rows(text: &mut String, before: &Value, after: &Value, places: &[(&str, &str)]) {
    for (place, name) in places {
        let (x, y) = (before.pointer(place).and_then(Value::as_f64), after.pointer(place).and_then(Value::as_f64));
        if x.is_none() && y.is_none() {
            continue;
        }
        let shown = |number: Option<f64>| number.map_or("-".into(), |number| number.to_string());
        let change = match (x, y) {
            (Some(x), Some(y)) if x == y => "same".into(),
            (Some(x), Some(y)) if x != 0.0 => format!("{:+.1}%", (y - x) / x * 100.0),
            _ => "-".into(),
        };
        let _ = writeln!(text, "  {name:<28} {:>12} {:>12} {change:>9}", shown(x), shown(y));
    }
}

fn both(before: &Value, after: &Value) -> Result<String, String> {
    let (vague, same): (Vec<_>, Vec<_>) =
        SAME.into_iter().partition(|(place, _)| [before, after].iter().any(|report| not_known(report, place)));
    let mut why: Vec<String> = differ(before, after, &same).collect();
    why.extend(other_songs(before, after, true));
    if !as_long(before, after) {
        why.extend(differ(before, after, &[("/seconds", "how many seconds of sound were made")]));
    }
    if !why.is_empty() {
        return Err(format!("these two reports can't be compared, because this isn't the same: {}", why.join("; ")));
    }
    let mut text = format!(
        "Before: version {}. After: version {}. Both to {}.\n",
        before["version"].as_str().unwrap_or("not known"),
        after["version"].as_str().unwrap_or("not known"),
        before["to"].as_str().unwrap_or("not known"),
    );
    let governor = "/machine/governor";
    if [before, after].iter().any(|report| report.pointer(governor).is_none_or(|name| name != "performance")) {
        let _ = writeln!(
            text,
            "Warning: the clock of the processor could change between them, because the governor wasn't 'performance' \
             ({} before, {} after). Small changes prove nothing.",
            show(before.pointer(governor)),
            show(after.pointer(governor)),
        );
    }
    let less = differ(before, after, &vague).chain(differ(before, after, &BETTER_SAME));
    for difference in less.chain(other_songs(before, after, false)) {
        let _ = writeln!(text, "Warning: not the same is {difference}.");
    }

    let _ = writeln!(text, "\n{:<30} {:>12} {:>12} {:>9}", "", "before", "after", "change");
    let _ = writeln!(text, "The whole");
    rows(&mut text, &before["time"], &after["time"], &TIMES);
    rows(&mut text, before, after, &REST);
    let throttled = [before, after].map(|report| report["throttled"].as_str());
    if throttled != [None, None] {
        let [x, y] = throttled.map(|said| said.unwrap_or("nothing"));
        let _ = writeln!(text, "  the Raspberry Pi said: {x} before, {y} after");
    }

    let sections = |report: &Value| report["sections"].as_array().cloned().unwrap_or_default();
    let (mine, others) = (sections(before), sections(after));
    let find = |list: &[Value], name: &Value| list.iter().find(|section| section["name"] == *name).cloned();
    let only_after = others.iter().filter(|section| find(&mine, &section["name"]).is_none());
    for name in mine.iter().chain(only_after).map(|section| &section["name"]) {
        let _ = writeln!(text, "{}", name.as_str().unwrap_or("?"));
        let (x, y) = (find(&mine, name).unwrap_or_default(), find(&others, name).unwrap_or_default());
        rows(&mut text, &x, &y, &TIMES);
    }

    if before["to"] == "nowhere" {
        let hash = |report: &Value| report.pointer("/sound/hash").and_then(Value::as_str).map(String::from);
        text += match (hash(before), hash(after)) {
            (Some(x), Some(y)) if x == y => "\nThe two sounds are the same, in every bit.\n",
            (Some(_), Some(_)) => {
                "\nThe two sounds are not the same. '--save' both, and 'deck-play diff' says how much they differ.\n"
            }
            _ => "\nNobody knows whether the two sounds are the same: a report has no hash.\n",
        };
    }
    Ok(text)
}

/// The command `compare`.
pub fn reports(before: &Path, after: &Path) -> Result<(), String> {
    say(false, &both(&read(before)?, &read(after)?)?);
    Ok(())
}

/// Against full volume.
fn decibels(level: f64) -> f64 {
    20.0 * level.log10()
}

/// The command `diff`. `Ok` says whether they are the same.
pub fn sounds(a: &Path, b: &Path) -> Result<bool, String> {
    let found = wav::compare(a, b)?;
    if found.different == 0 {
        say(false, &format!("The two sounds are the same in every bit ({} frames).\n", found.frames));
        return Ok(true);
    }
    let seconds = |frame: u64| frame as f64 / f64::from(found.rate.max(1));
    let mut text = format!(
        "The two sounds differ in {} of {} frames. The first is at {:.3} s (frame {}).\n",
        found.different,
        found.frames,
        seconds(found.first),
        found.first,
    );
    if found.biggest.0 > 0.0 {
        let _ = write!(
            text,
            "The biggest difference is {:.1} dB of full volume, at {:.3} s (frame {}).\nThe whole difference is as loud \
             as {:.1} dB.\n",
            decibels(found.biggest.0),
            seconds(found.biggest.1),
            found.biggest.1,
            decibels(found.mean),
        );
    } else if found.not_numbers == 0 {
        text += "Only the sign of zeros differs, which nobody can hear.\n";
    }
    if found.not_numbers > 0 {
        let _ = writeln!(
            text,
            "{} values can't be compared, because they aren't a number in one of them.",
            found.not_numbers
        );
    }
    say(false, &text);
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report() -> Value {
        json!({
            "tool": "deck-play", "format": 1, "to": "nowhere", "version": "a", "rate": 48000, "block": 256,
            "machine": {"cpu": "x", "governor": "performance"}, "late": {"blocks": 0},
            "time": {"mean_us": 100.0, "max_us": 200.0},
            "sections": [{"name": "play", "mean_us": 50.0}], "sound": {"hash": "1", "broken": 0},
            "track": {"mark": "aaaa", "beats": "aaaa"}, "build": {"cpu_features": ["sse2"]},
        })
    }

    #[test]
    fn changes_are_in_percent() {
        let mut after = report();
        after["time"]["mean_us"] = json!(80.0);
        after["late"]["blocks"] = json!(2);
        after["sections"] = json!([{"name": "play", "mean_us": 75.0}, {"name": "new", "mean_us": 1.0}]);
        let text = both(&report(), &after).unwrap();
        for part in ["-20.0%", "+50.0%", "new", "are the same"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("Warning") && !text.contains("inf"));
    }

    #[test]
    fn a_few_lost_blocks_are_fine_and_a_run_that_stopped_early_is_not() {
        let long = |seconds: f64| {
            let mut report = report();
            report["asked_seconds"] = json!(100.0);
            report["seconds"] = json!(seconds);
            report
        };
        for (seconds, fine) in [(100.0, true), (99.1, true), (98.9, false), (60.0, false)] {
            assert_eq!(both(&long(100.0), &long(seconds)).is_ok(), fine, "{seconds}");
            assert_eq!(both(&long(seconds), &long(100.0)).is_ok(), fine, "{seconds}");
        }
        let mut other = long(100.0);
        other["asked_seconds"] = json!(50.0);
        assert!(both(&long(100.0), &other).is_err());
        let mut guess = long(100.0);
        guess["track"]["seconds"] = json!(987.4);
        assert!(both(&long(100.0), &guess).is_ok());
    }

    #[test]
    fn another_machine_or_block_is_refused_and_another_governor_warned_about() {
        for (place, value) in [
            ("/block", json!(128)),
            ("/machine/cpu", json!("y")),
            ("/to", json!("clock")),
            ("/track/mark", json!("bbbb")),
            ("/track/beats", json!("bbbb")),
        ] {
            let mut after = report();
            *after.pointer_mut(place).unwrap() = value;
            assert!(both(&report(), &after).is_err(), "{place}");
        }
        let mut after = report();
        after["machine"]["governor"] = json!("powersave");
        after["sound"] = json!({"hash": "2", "broken": 900});
        after["build"]["cpu_features"] = json!(["sse2", "avx2"]);
        after["throttled"] = json!("throttled=0x50005");
        let text = both(&report(), &after).unwrap();
        for part in
            ["'powersave' after", "are not the same", "900", "\"avx2\"] after", "nothing before, throttled=0x50005"]
        {
            assert!(text.contains(part), "{part}\n{text}");
        }
    }
}
