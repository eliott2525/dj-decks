//! The report: its fields, whether its numbers agree with each other, and what must never be in it.

mod tools;

use deck_bench::tracks::places;
use serde_json::Value;
use tools::*;

/// A second and a half with three sections. The second one comes twice.
const SECTIONS: &str = "0.1 play\n0.3 section short loop\n0.3 loop 1/8\n0.6 section exit\n0.6 loop-exit\n\
                        0.8 section short loop\n0.8 loop 1/4\n1.1 section exit\n1.1 loop-exit\n1.5 end\n";

fn sections_report(folder: &Folder, options: &[&str]) -> Value {
    let script = folder.write("sections.txt", SECTIONS);
    report(folder, "made-up:4", &[&["--script", &script], options].concat()).1
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value} isn't a number"))
}

fn count(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("{value} isn't a count"))
}

/// Every name in the README is there, with the right kind of value.
#[cfg(target_os = "linux")]
#[test]
fn every_field_is_there_with_the_right_type() {
    let folder = Folder::new();
    let track = folder.track("track.wav", 44_100, &places(0, 88_200));
    let beats = ["--bpm", "120", "--first", "0"];
    for (track, made_up) in [("made-up:4", true), (track.as_str(), false)] {
        let script = folder.write("sections.txt", SECTIONS);
        let report = report(&folder, track, &[&["--script", &script], &beats[..]].concat()).1;
        let at = |path: &str| {
            let value = report.pointer(path);
            value.unwrap_or_else(|| panic!("{path} is missing in {report}")).clone()
        };
        for path in ["/version", "/build/rust", "/build/target", "/build/profile", "/machine/cpu", "/machine/arch"] {
            assert!(at(path).as_str().is_some_and(|text| !text.is_empty()), "{path}: {}", at(path));
        }
        assert!(at("/machine/kernel").is_string() && at("/script").is_string() && at("/sound/hash").is_string());
        assert!(at("/build/cpu_features").as_array().unwrap().iter().all(Value::is_string));
        // A virtual machine has no governor.
        assert!(at("/machine/governor").is_string() || at("/machine/governor").is_null());
        assert_eq!((at("/tool"), at("/format")), ("deck-play".into(), 1.into()));
        for path in [
            "/machine/cores /rate /block /runs /busy /track/rate /priority/asked /priority/got /late/blocks",
            "/late/took_too_long /late/ready_too_late /late/left_out /late/once /late/presses /late/hands",
            "/missing_frames /card_errors/xruns /card_errors/other /time/blocks /memory/allocations",
            "/memory/page_faults /sound/frames",
        ]
        .iter()
        .flat_map(|line| line.split(' '))
        {
            count(&at(path));
        }
        for path in [
            "/seconds /track/seconds /time/deadline_us /time/mean_us /time/p50_us /time/p99_us /time/p999_us",
            "/time/max_us /time/max_percent /time/max_at /memory/track_mb /memory/deck_mb /memory/peak_mb",
            "/memory/end_mb /cpu/sound_percent /cpu/process_percent",
        ]
        .iter()
        .flat_map(|line| line.split(' '))
        {
            assert!(number(&at(path)) >= 0.0, "{path}: {}", at(path));
        }
        assert!(at("/late/events").is_array() && at("/time/max_in").is_string());
        assert!(at("/priority/memory_locked").is_boolean());
        for section in at("/sections").as_array().unwrap() {
            assert!(section["name"].is_string());
            count(&section["blocks"]);
            for name in ["mean_us", "p50_us", "p99_us", "p999_us", "max_us", "max_percent"] {
                assert!(number(&section[name]) >= 0.0, "{name} in {section}");
            }
        }
        // Nothing of a sound card, and nothing in real time.
        assert_eq!((at("/to"), at("/real_time")), ("nowhere".into(), false.into()));
        assert!(at("/sound_card").is_null() && at("/wake").is_null());
        assert_eq!(at("/track/made_up"), made_up);
        assert_eq!(at("/decode").is_null(), made_up);
        if !made_up {
            let (first, whole) = (number(&at("/decode/first_sound_ms")), number(&at("/decode/whole_ms")));
            // Both can be rounded.
            assert!(first >= 0.0 && first <= whole + 1.0, "{first} and {whole} ms");
            assert_eq!((at("/track/rate"), number(&at("/track/seconds"))), (44_100.into(), 2.0));
        }
        // What Linux doesn't always say.
        for (path, names) in [("/temperature", &["start", "max", "end"][..]), ("/clock_mhz", &["min", "max"])] {
            let value = at(path);
            assert!(value.is_null() || names.iter().all(|name| value[name].is_number()), "{path}: {value}");
        }
        assert!(at("/temperature").is_null() || at("/temperature/from").is_string());
        assert!(at("/throttled").is_null() || at("/throttled").is_string());
    }
}

#[test]
fn the_numbers_agree_with_each_other() {
    let folder = Folder::new();
    for (rate, block) in [(48_000, 256), (44_100, 100)] {
        let report = sections_report(&folder, &["--rate", &rate.to_string(), "--block", &block.to_string()]);
        let (time, frames) = (&report["time"], count(&report["sound"]["frames"]));
        assert_eq!((count(&report["rate"]), count(&report["block"])), (rate, block));
        // The last block can be shorter.
        assert_eq!(count(&time["blocks"]), frames.div_ceil(block));
        assert!((number(&report["seconds"]) - frames as f64 / rate as f64).abs() < 0.01, "{}", report["seconds"]);
        let deadline = block as f64 * 1e6 / rate as f64;
        assert!((number(&time["deadline_us"]) - deadline).abs() < 0.1, "{}", time["deadline_us"]);
        let sections = report["sections"].as_array().unwrap();
        for part in sections.iter().chain([time]) {
            let of = |name: &str| number(&part[name]);
            assert!(of("p50_us") <= of("p99_us") && of("p99_us") <= of("p999_us"), "{part}");
            assert!(of("p999_us") <= of("max_us") && of("mean_us") <= of("max_us"), "{part}");
            // One microsecond for rounding.
            let percent = of("max_us") / deadline * 100.0;
            assert!((of("max_percent") - percent).abs() <= 0.1 + 100.0 / deadline, "{percent}% and {part}");
        }
        // The sections are the whole.
        let sum: u64 = sections.iter().map(|section| count(&section["blocks"])).sum();
        assert_eq!(sum, count(&time["blocks"]));
        let mean = sections.iter().map(|s| number(&s["mean_us"]) * number(&s["blocks"])).sum::<f64>() / sum as f64;
        assert!((mean - number(&time["mean_us"])).abs() <= 1.0 + mean * 0.01, "{mean} and {}", time["mean_us"]);
        let slowest = sections.iter().map(|section| number(&section["max_us"])).fold(0.0, f64::max);
        assert_eq!(slowest, number(&time["max_us"]));
        let named = sections.iter().find(|section| section["name"] == time["max_in"]).expect("the slowest section");
        assert_eq!(number(&named["max_us"]), slowest);
        assert!(number(&time["max_at"]) <= number(&report["seconds"]));
        assert!(count(&report["late"]["blocks"]) <= count(&report["late"]["once"]));
        assert_eq!(count(&report["memory"]["allocations"]), 0);
        assert_eq!(count(&report["missing_frames"]), 0);
    }
}

#[test]
fn sections_are_in_the_order_in_which_they_first_appear() {
    let folder = Folder::new();
    let report = sections_report(&folder, &["--runs", "1"]);
    let sections = report["sections"].as_array().unwrap();
    let names: Vec<&str> = sections.iter().map(|section| section["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["start", "short loop", "exit"]);
    // 0.3 s, 0.6 s and 0.6 s. A press and a section reach the engine once per block.
    for (section, seconds) in sections.iter().zip([0.3, 0.6, 0.6]) {
        let blocks = seconds * f64::from(RATE) / BLOCK as f64;
        assert!((number(&section["blocks"]) - blocks).abs() < 6.0, "about {blocks} blocks, and not {section}");
    }
}

#[test]
fn the_options_are_in_the_report() {
    let folder = Folder::new();
    let options = ["--runs", "2", "--busy", "1", "--priority", "7", "--rate", "44100", "--block", "128"];
    let report = sections_report(&folder, &options);
    let found = ["runs", "busy", "rate", "block"].map(|name| count(&report[name]));
    assert_eq!(found, [2, 1, 44_100, 128]);
    let (asked, got) = (count(&report["priority"]["asked"]), count(&report["priority"]["got"]));
    assert!(asked == 7 && got <= 7, "asked {asked}, got {got}");
}

#[test]
fn without_options_run_plays_everything_as_the_readme_says() {
    let folder = Folder::new();
    let report = report(&folder, "made-up", &["--seconds", "0.5"]).1;
    assert_eq!((&report["script"], &report["to"]), (&"everything".into(), &"nowhere".into()));
    let found = ["runs", "busy", "rate", "block"].map(|name| count(&report[name]));
    assert_eq!(found, [3, 0, 48_000, 256]);
    assert_eq!((count(&report["priority"]["asked"]), number(&report["track"]["seconds"])), (0, 60.0));
}

#[test]
fn the_same_command_gives_the_same_hash_whatever_else_is_asked() {
    let folder = Folder::new();
    let once = sections_report(&folder, &["--runs", "1"]);
    for options in [&["--runs", "1"][..], &["--runs", "3"], &["--runs", "2", "--busy", "2"]] {
        let again = sections_report(&folder, options);
        assert_eq!(hash(&again), hash(&once), "{options:?}");
        assert_eq!(again["sound"]["frames"], once["sound"]["frames"], "{options:?}");
    }
    let other = folder.write("other.txt", SECTIONS.replace("loop 1/8", "loop 1/16"));
    let other = report(&folder, "made-up:4", &["--script", &other, "--runs", "1"]).1;
    assert_ne!(hash(&other), hash(&once));
}

#[test]
fn a_change_of_one_bit_in_the_track_gives_another_hash() {
    let folder = Folder::new();
    let mut frames = places(0, 24_000);
    let script = "0 key-lock off\n0.1 play\n0.8 end\n";
    let first = play(&folder, &folder.track("a.wav", RATE, &frames), script, &[]);
    frames[12_345][1] = f32::from_bits(frames[12_345][1].to_bits() ^ 1);
    let other = play(&folder, &folder.track("b.wav", RATE, &frames), script, &[]);
    assert_ne!(first.hash(), other.hash());
}

#[test]
fn save_writes_every_frame_and_is_the_same_without_a_report() {
    let folder = Folder::new();
    let script = folder.write("sections.txt", SECTIONS);
    let played = play_script(&folder, "made-up:4", &script, &[]);
    assert_eq!(played.sound.len() as u64, count(&played.report["sound"]["frames"]));
    let saved = folder.path("alone.wav");
    let options = ["--script", &script, "--bpm", "120", "--first", "0", "--runs", "2", "--save", &saved];
    let done = deck_play(&[&["run"], &options[..], &["made-up:4"]].concat());
    assert!(matches!(done.code, Some(0 | 1)), "{}", done.err);
    assert!(read_wav(&std::fs::read(&saved).unwrap()).1 == played.sound);
}

#[test]
fn a_beats_file_counts_like_the_two_options() {
    let folder = Folder::new();
    let track = folder.track("track.wav", RATE, &places(0, 3 * RATE as usize));
    let script = folder.write("script.txt", "0 key-lock off\n0.1 play\n0.5 loop 1/2\n1.4 end\n");
    let options = |more: &[&str]| report(&folder, &track, &[&["--script", &script, "--runs", "1"], more].concat()).1;
    let given = options(&["--bpm", "97.5", "--first", "0.2"]);
    folder.write("track.wav.beats.txt", "bpm 97.5\nfirst 0.2\n");
    let read = options(&[]);
    assert_eq!(hash(&given), hash(&read));
    assert_ne!(hash(&options(&["--bpm", "120", "--first", "0"])), hash(&read), "the options come before the file");
}

#[test]
fn json_on_the_output_is_alone_there() {
    let folder = Folder::new();
    let script = folder.write("sections.txt", SECTIONS);
    let done = deck_play(&["run", "--script", &script, "--runs", "1", "--json", "-", "made-up:4"]);
    assert!(matches!(done.code, Some(0 | 1)), "{}", done.err);
    let report: Value = serde_json::from_str(&done.out).expect("only JSON on the output");
    assert_eq!(hash(&report), hash(&sections_report(&folder, &["--runs", "1"])));
    // The text for people goes to the other output then.
    assert!(done.err.lines().next().is_some_and(|line| line.contains("nowhere")), "{}", done.err);
}

#[test]
fn the_first_line_of_the_text_says_where_the_sound_went() {
    let folder = Folder::new();
    let script = folder.write("short.txt", "0.1 play\n0.3 end\n");
    for to in ["nowhere", "clock"] {
        let done = deck_play(&["run", "--to", to, "--script", &script, "made-up:1"]);
        assert!(done.out.lines().next().is_some_and(|line| line.contains(to)), "{to}: {}", done.out);
    }
}

#[test]
fn a_report_never_names_the_track_the_folder_or_the_user() {
    let folder = Folder::new();
    std::fs::create_dir(folder.path("quiet-owl-folder")).unwrap();
    let track = folder.track("quiet-owl-folder/loud-heron-song.wav", RATE, &places(0, RATE as usize));
    folder.write("quiet-owl-folder/loud-heron-song.wav.beats.txt", "bpm 120\nfirst 0\n");
    let script = folder.write("quiet-owl-folder/script.txt", "0.1 play\n0.3 end\n");
    let json = folder.path("quiet-owl-folder/report.json");
    let saved = folder.path("quiet-owl-folder/saved.wav");
    let home = std::env::home_dir().and_then(|home| home.to_str().map(String::from));
    let user = std::env::var("USER").ok();
    for to in ["nowhere", "clock"] {
        let args = ["run", "--to", to, "--script", &script, "--save", &saved, "--json", &json, &track];
        let done = deck_play(&args);
        assert!(matches!(done.code, Some(0 | 1)), "{}", done.err);
        let text = std::fs::read_to_string(&json).unwrap();
        for word in ["quiet-owl", "loud-heron", "deck-play-tests"] {
            assert!(!text.contains(word), "{word} is in the report: {text}");
        }
        // A short name, like `pi`, can be a part of any word.
        for word in [&home, &user].into_iter().flatten().filter(|word| word.len() > 3) {
            let found = text.split(|c: char| !c.is_alphanumeric() && c != '/').any(|part| part.contains(word.as_str()));
            assert!(!found, "the home folder or the user is in the report: {text}");
        }
    }
}

#[test]
fn on_the_clock_it_takes_as_long_as_the_music() {
    let folder = Folder::new();
    let script = folder.write("clock.txt", "0.1 play\n1 loop 1/4\n2 end\n");
    let (done, report) = report(&folder, "made-up:4", &["--to", "clock", "--script", &script]);
    let took = done.took.as_secs_f64();
    // The last blocks can be made a little before they are due. A busy machine can take longer, but not three times.
    assert!((1.8..6.0).contains(&took), "2 s of sound took {took} s");
    assert_eq!((&report["to"], &report["real_time"]), (&"clock".into(), &true.into()));
    assert!(report["sound_card"].is_null());
    // A busy machine leaves blocks out. The sound that was made and what is counted as missing are still 2 s together.
    let late = &report["late"];
    let gone = count(&late["left_out"]) as f64 * 256.0 / 48_000.0 + number(&late["stood_still_ms"]) / 1000.0;
    let made = number(&report["seconds"]);
    assert!((made + gone - 2.0).abs() < 0.1, "{made} s made and {gone} s gone: {late}");
    let wake = ["p50_us", "p99_us", "max_us"].map(|name| number(&report["wake"][name]));
    assert!(wake[0] <= wake[1] && wake[1] <= wake[2], "{wake:?}");
    // The sound depends on the clock then, so there is nothing to compare.
    assert!(report["sound"]["hash"].is_null());
    assert_eq!(count(&report["priority"]["asked"]), 70);
    assert_eq!(count(&report["memory"]["allocations"]), 0);
}
