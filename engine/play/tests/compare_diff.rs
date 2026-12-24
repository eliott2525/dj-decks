//! `compare` puts two reports next to each other, and `diff` two sounds.

mod tools;

use deck_bench::tracks::{note, places};
use serde_json::{Value, json};
use tools::*;

/// A real report, on a machine that isn't there and with round times, so that each change can be seen.
fn made_report(folder: &Folder) -> Value {
    let script = folder.write("script.txt", "0.1 play\n0.3 section loop\n0.3 loop 1/4\n0.6 end\n");
    let mut report = report(folder, "made-up:2", &["--script", &script, "--runs", "1"]).1;
    report["machine"] = json!({"cpu": "Test", "arch": "test", "cores": 4, "kernel": "6.0", "governor": "performance"});
    times(&mut report, 100.0);
    report
}

/// Gives the whole and every section these times.
fn times(report: &mut Value, us: f64) {
    let deadline = report["time"]["deadline_us"].as_f64().unwrap();
    let set = |part: &mut Value| {
        for (name, times) in [("mean_us", 1.0), ("p50_us", 1.0), ("p99_us", 2.0), ("p999_us", 4.0), ("max_us", 5.0)] {
            part[name] = json!(us * times);
        }
        part["max_percent"] = json!(us * 5.0 / deadline * 100.0);
    };
    set(&mut report["time"]);
    report["sections"].as_array_mut().unwrap().iter_mut().for_each(set);
}

fn compare(folder: &Folder, before: &Value, after: &Value) -> Done {
    let before = folder.write("before.json", before.to_string());
    let after = folder.write("after.json", after.to_string());
    let done = deck_play(&["compare", &before, &after]);
    assert!(!done.all().contains("NaN") && !done.all().contains("inf%"), "{}", done.all());
    done
}

/// The numbers in a text, without their signs.
fn numbers(text: &str) -> Vec<f64> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|part| part.trim_matches('.').parse().ok())
        .collect()
}

#[test]
fn a_report_next_to_itself_is_the_same() {
    let folder = Folder::new();
    let report = made_report(&folder);
    let done = compare(&folder, &report, &report);
    assert_eq!(done.code, Some(0), "{}", done.err);
    assert!(done.out.to_lowercase().contains("same"), "it says that the sounds are the same: {}", done.out);
    assert!(done.out.contains("loop"), "each section has its place: {}", done.out);
}

#[test]
fn another_sound_is_said_and_is_no_error() {
    let folder = Folder::new();
    let before = made_report(&folder);
    let mut after = before.clone();
    let hash = hash(&before);
    let turned: String = hash.chars().rev().collect();
    after["sound"]["hash"] = json!(if turned == hash { format!("{hash}0") } else { turned });
    let (same, other) = (compare(&folder, &before, &before), compare(&folder, &before, &after));
    assert_eq!(other.code, Some(0), "{}", other.err);
    assert_ne!(same.all(), other.all(), "it says nothing about the sound");
}

/// Reports from before `--beats find` don't have this part, and later ones have nothing in it without the option.
#[test]
fn another_search_for_the_beats_is_told_and_none_is_not() {
    let folder = Folder::new();
    let with = |search: Value| {
        let mut report = made_report(&folder);
        report["search"] = search;
        report
    };
    let mut old = with(json!(null));
    old.as_object_mut().unwrap().remove("search");
    let sure = |at: f64| with(json!({"answer": "sure", "came_at": at}));
    let told = |before: &Value, after: &Value| {
        let done = compare(&folder, before, after);
        assert_eq!(done.code, Some(0), "{}", done.all());
        let warnings = done.out.lines().filter(|line| line.starts_with("Warning") && line.contains("beats"));
        warnings.map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(told(&old, &with(json!(null))), Vec::<String>::new());
    assert_eq!(told(&sure(1.5), &sure(1.5)), Vec::<String>::new());
    let known = with(json!({"answer": "known", "came_at": null}));
    let unsure = with(json!({"answer": "unsure", "came_at": null}));
    let warned = told(&known, &unsure);
    assert!(warned.len() == 1 && warned[0].contains("'known' before, 'unsure' after"), "{warned:?}");
    let warned = told(&sure(1.5), &sure(2.0));
    assert!(warned.len() == 1 && warned[0].contains("1.5 before, 2.0 after"), "{warned:?}");
}

#[test]
fn slower_is_shown_in_percent_and_is_no_error() {
    let folder = Folder::new();
    let before = made_report(&folder);
    let mut after = before.clone();
    times(&mut after, 137.0);
    // The point of comparing is another version.
    after["version"] = json!("abcdef0+changes");
    // Other numbers of a real report, such as its memory, can be near it by chance. They are the same in both texts.
    let near = |done: &Done, wanted: f64| numbers(&done.out).iter().filter(|n| (*n - wanted).abs() < 0.6).count();
    let same = compare(&folder, &before, &before);
    let slower = compare(&folder, &before, &after);
    assert_eq!(slower.code, Some(0), "{}", slower.err);
    assert!(near(&slower, 37.0) > near(&same, 37.0), "37% more: {}", slower.out);
    let faster = compare(&folder, &after, &before);
    assert_eq!(faster.code, Some(0), "{}", faster.err);
    assert!(near(&faster, 27.0) > near(&same, 27.0), "27% less: {}", faster.out);
}

#[test]
fn it_warns_when_the_clock_of_the_processor_could_change() {
    let folder = Folder::new();
    let steady = made_report(&folder);
    let mut free = steady.clone();
    free["machine"]["governor"] = json!("powersave");
    let quiet = compare(&folder, &steady, &steady).all().to_lowercase();
    let warned = compare(&folder, &free, &free);
    assert_eq!(warned.code, Some(0), "{}", warned.err);
    let warned = warned.all().to_lowercase();
    let words =
        |text: &str| ["clock", "governor", "powersave"].iter().map(|word| text.matches(word).count()).sum::<usize>();
    assert!(words(&warned) > words(&quiet), "no warning: {warned}");
}

#[test]
fn reports_of_two_different_things_can_not_be_compared() {
    let folder = Folder::new();
    let before = made_report(&folder);
    let change = |edit: &dyn Fn(&mut Value)| {
        let mut after = before.clone();
        edit(&mut after);
        after
    };
    let others = [
        (
            "machine",
            change(&|r| {
                r["machine"] =
                    json!({"cpu": "Other", "arch": "other", "cores": 8, "kernel": "6.0", "governor": "performance"})
            }),
        ),
        ("rate", change(&|r| r["rate"] = json!(44_100))),
        ("block", change(&|r| r["block"] = json!(512))),
        ("script", change(&|r| r["script"] = json!("jumps"))),
        ("length", change(&|r| r["seconds"] = json!(60.0))),
        (
            "place",
            change(&|r| {
                r["to"] = json!("clock");
                r["real_time"] = json!(true);
                r["wake"] = json!({"p50_us": 1.0, "p99_us": 2.0, "max_us": 3.0});
                r["sound"]["hash"] = Value::Null;
            }),
        ),
    ];
    for (what, after) in &others {
        for (a, b) in [(&before, after), (after, &before)] {
            let done = compare(&folder, a, b);
            assert_eq!(done.code, Some(2), "another {what}: {}", done.all());
            assert!(!done.all().trim().is_empty(), "another {what}, without a word");
        }
    }
}

#[test]
fn reports_from_the_clock_can_be_compared_without_a_hash() {
    let folder = Folder::new();
    let mut report = made_report(&folder);
    report["to"] = json!("clock");
    report["real_time"] = json!(true);
    report["wake"] = json!({"p50_us": 50.0, "p99_us": 80.0, "max_us": 90.0});
    report["sound"]["hash"] = Value::Null;
    let done = compare(&folder, &report, &report);
    assert_eq!(done.code, Some(0), "{}", done.err);
}

#[test]
fn compare_refuses_what_is_not_a_report() {
    let folder = Folder::new();
    let good = folder.write("good.json", made_report(&folder).to_string());
    let bad = [
        folder.write("empty.json", ""),
        folder.write("text.json", "Not a report."),
        folder.write("object.json", "{}"),
        folder.write("list.json", "[1, 2]"),
        folder.write("other.json", r#"{"tool": "another-tool", "format": 1}"#),
        folder.write("cut.json", &std::fs::read(&good).unwrap()[..200]),
        folder.write("bytes.json", [0xff, 0xfe, 0x00]),
        folder.track("sound.wav", RATE, &places(0, 100)),
        folder.path("missing.json"),
        folder.path(""),
    ];
    for bad in &bad {
        refused(&["compare", &good, bad]);
        refused(&["compare", bad, &good]);
    }
    refused(&["compare", &good]);
    refused(&["compare"]);
}

#[test]
fn diff_says_that_two_sounds_are_the_same() {
    let folder = Folder::new();
    let script = "0.1 play\n0.5 end\n";
    let sound = play(&folder, "made-up:1", script, &[]).sound;
    let (a, b) = (folder.track("a.wav", RATE, &sound), folder.track("b.wav", RATE, &sound));
    let done = deck_play(&["diff", &a, &b]);
    assert_eq!(done.code, Some(0), "{}", done.all());
    assert!(done.out.to_lowercase().contains("same"), "{}", done.out);
    // Two files that the tool itself wrote.
    let files = ["one.wav", "two.wav"].map(|name| folder.path(name));
    let path = folder.write("script.txt", script);
    for file in &files {
        deck_play(&["run", "--script", &path, "--runs", "1", "--save", file, "made-up:1"]);
    }
    assert_eq!(deck_play(&["diff", &files[0], &files[1]]).code, Some(0));
}

#[test]
fn diff_gives_the_biggest_difference_and_where_it_is() {
    let folder = Folder::new();
    let sound = note(RATE, 2 * RATE as usize, 440.0, 0.25);
    let mut other = sound.clone();
    other[1_000][0] += 0.01;
    // Half of full volume is -6.02 dB, at a second and a quarter.
    other[60_000][1] += 0.5;
    let (a, b) = (folder.track("a.wav", RATE, &sound), folder.track("b.wav", RATE, &other));
    for files in [[&a, &b], [&b, &a]] {
        let done = deck_play(&["diff", files[0], files[1]]);
        assert_eq!(done.code, Some(1), "{}", done.all());
        let found = numbers(&done.out);
        assert!(found.iter().any(|n| (n - 6.02).abs() < 0.06), "-6 dB: {}", done.out);
        let place = |n: &f64| (n - 1.25).abs() < 0.01 || *n == 60_000.0;
        assert!(found.iter().any(place) || done.out.contains("60,000"), "at 1.25 s: {}", done.out);
    }
}

#[test]
fn diff_sees_the_smallest_difference() {
    let folder = Folder::new();
    let sound = note(RATE, 4_800, 440.0, 0.25);
    let mut last = sound.clone();
    last[4_799][1] = f32::from_bits(last[4_799][1].to_bits() + 1);
    // Two zeros that aren't the same bits.
    let (mut plus, mut minus) = (sound.clone(), sound.clone());
    (plus[7], minus[7]) = ([0.0, 0.0], [-0.0, -0.0]);
    for (a, b) in [(&sound, &last), (&plus, &minus)] {
        let (a, b) = (folder.track("a.wav", RATE, a), folder.track("b.wav", RATE, b));
        let done = deck_play(&["diff", &a, &b]);
        assert_eq!(done.code, Some(1), "{}", done.all());
        assert!(!done.all().contains("NaN"), "{}", done.all());
    }
}

#[test]
fn diff_refuses_what_can_not_be_compared() {
    let folder = Folder::new();
    let sound = places(0, 4_800);
    let good = folder.track("good.wav", RATE, &sound);
    let bad = [
        folder.track("shorter.wav", RATE, &sound[..4_799]),
        folder.track("other-rate.wav", 44_100, &sound),
        folder.write("text.wav", "This is no sound."),
        folder.write("empty.wav", ""),
        folder.write("header.wav", &std::fs::read(&good).unwrap()[..30]),
        folder.path("missing.wav"),
        folder.path(""),
    ];
    for bad in &bad {
        refused(&["diff", &good, bad]);
        refused(&["diff", bad, &good]);
    }
    let text = folder.write("text.json", "{}");
    refused(&["diff", &text, &text]);
    refused(&["diff", &good]);
    refused(&["diff"]);
}
