use deck_app::beats_file::{BeatsFile, parse};
use deck_app::find_beats::{Answer, GRID_STEP, Search, model_file, moved, next_bar_start, times_tempo, write_found};
use deck_app::helpers::{same_places, steady_beats_for_track};
use deck_core::{Frame, Track};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 40 seconds with a short drum every half second.
fn drums() -> Vec<Frame> {
    let rate = 44_100;
    (0..40 * rate)
        .map(|i| {
            let t = (i % (rate / 2)) as f32 / rate as f32;
            [0.8 * (t * 60.0 * std::f32::consts::TAU).sin() * (-t / 0.05).exp(); 2]
        })
        .collect()
}

fn no_model() -> PathBuf {
    std::env::temp_dir().join("no such folder").join("beat_this_small.onnx")
}

/// Waits for the answer, with these texts in the fields.
fn wait(search: &Search, bpm: &str, first: &str) -> Answer {
    let start = Instant::now();
    loop {
        if let Some(answer) = search.poll(bpm, first) {
            return answer;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the search never ends");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn finds_the_beats_of_a_finished_track() {
    let track = Track::from_frames(44_100, &drums());
    let Answer::Use(beats, text) = wait(&Search::start(track, no_model(), "", ""), "", "") else {
        panic!("nothing found")
    };
    assert_eq!(beats.bpm, 120.0);
    let off = (beats.first + 0.25) % 0.5 - 0.25;
    assert!(off.abs() < 0.003, "{beats:?}");
    assert!(!beats.bar);
    assert_eq!(
        text,
        "Found 120.00 BPM. To find the first beat of the bar, put beat_this_small.onnx next to the program."
    );
}

#[test]
fn a_broken_model_file_is_named_and_the_beats_are_still_found() {
    let file = std::env::temp_dir().join(format!("dj-decks-broken-{}.onnx", std::process::id()));
    std::fs::write(&file, "this is no model").unwrap();
    let track = Track::from_frames(44_100, &drums());
    let answer = wait(&Search::start(track, file.clone(), "", ""), "", "");
    std::fs::remove_file(&file).unwrap();
    let Answer::Use(beats, text) = answer else { panic!("nothing found") };
    assert_eq!((beats.bpm, beats.bar), (120.0, false));
    assert!(text.starts_with("Found 120.00 BPM. beat_this_small.onnx can't be used"), "{text}");
}

#[test]
fn the_model_is_looked_for_next_to_the_program() {
    assert_eq!(model_file().parent(), std::env::current_exe().unwrap().parent());
}

#[test]
fn waits_for_the_end_of_the_decoding() {
    let (mut writer, track) = Track::new(44_100, None);
    let frames = drums();
    let (start, end) = frames.split_at(frames.len() / 2);
    writer.push(start).unwrap();
    let search = Search::start(Arc::clone(&track), no_model(), "", "");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(search.poll("", ""), None);
    writer.push(end).unwrap();
    writer.finish();
    assert!(matches!(wait(&search, "", ""), Answer::Use(..)));
}

#[test]
fn keeps_what_the_owner_typed_meanwhile() {
    let track = Track::from_frames(44_100, &drums());
    let search = Search::start(track, no_model(), "", "");
    assert_eq!(wait(&search, "97", ""), Answer::Keep("Found 120.00 BPM, but kept what you typed.".into()));
}

#[test]
fn says_when_there_is_no_steady_tempo() {
    let track = Track::from_frames(44_100, &vec![[0.0; 2]; 44_100 * 30]);
    let answer = wait(&Search::start(track, no_model(), "", ""), "", "");
    assert_eq!(answer, Answer::Keep("No steady tempo found, type it in.".into()));
}

#[test]
fn a_dropped_search_lets_go_of_the_track() {
    let (writer, track) = Track::new(44_100, None);
    drop(Search::start(track, no_model(), "", ""));
    let start = Instant::now();
    while writer.wanted() {
        assert!(start.elapsed() < Duration::from_secs(10), "the search still holds the track");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn found_beats_are_saved_so_that_they_can_be_read_again() {
    let beats = BeatsFile { bpm: 124.5, first: 0.35, bar: false };
    let text = write_found(&beats);
    assert!(text.starts_with('#'));
    assert_eq!(parse(&text), Ok(beats));
    let with_bar = BeatsFile { bar: true, ..beats };
    assert_eq!(parse(&write_found(&with_bar)), Ok(with_bar));
}

#[test]
fn the_first_beat_of_the_bar_moves_by_one_beat() {
    let beats = BeatsFile { bpm: 120.0, first: 0.2, bar: false };
    // Nobody knew the bars: the first press only shows them.
    let shown = next_bar_start(beats);
    assert_eq!(shown, BeatsFile { bar: true, ..beats });
    assert_eq!(next_bar_start(shown), BeatsFile { first: 0.7, ..shown });
    // For the deck, that is the same grid.
    let track = Track::from_frames(44_100, &drums());
    let places = |beats| steady_beats_for_track(beats, &track);
    let odd = BeatsFile { bpm: 123.45, ..shown };
    assert!(same_places(&places(odd), &places(next_bar_start(odd))));
    assert!(!same_places(&places(odd), &places(moved(odd, GRID_STEP))));
    // To the left of the start of the track, the grid goes on a whole bar later.
    assert_eq!(moved(BeatsFile { first: 0.002, ..shown }, -GRID_STEP).first, 1.997);
}

#[test]
fn the_grid_moves_both_ways_but_never_before_the_start() {
    let beats = BeatsFile { bpm: 120.0, first: 0.007, bar: false };
    assert_eq!(moved(beats, GRID_STEP), BeatsFile { bpm: 120.0, first: 0.012, bar: false });
    let once = moved(beats, -GRID_STEP);
    assert_eq!(once, BeatsFile { bpm: 120.0, first: 0.002, bar: false });
    // One beat later is the same grid.
    assert_eq!(moved(once, -GRID_STEP), BeatsFile { bpm: 120.0, first: 0.497, bar: false });
}

#[test]
fn half_and_double_stay_inside_the_limits() {
    let beats = BeatsFile { bpm: 87.0, first: 0.1, bar: false };
    assert_eq!(times_tempo(beats, 2.0), Some(BeatsFile { bpm: 174.0, first: 0.1, bar: false }));
    assert_eq!(times_tempo(beats, 0.5), Some(BeatsFile { bpm: 43.5, first: 0.1, bar: false }));
    assert_eq!(times_tempo(BeatsFile { bpm: 600.0, first: 0.0, bar: false }, 2.0), None);
    assert_eq!(times_tempo(BeatsFile { bpm: 1.5, first: 0.0, bar: false }, 0.5), None);
}
