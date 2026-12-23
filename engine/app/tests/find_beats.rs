use beat_finder::Heard;
use deck_app::beats_file::{self, BeatsFile, By};
use deck_app::find_beats::{
    Answer, BY_HAND, GRID_STEP, Listened, Search, after_load, doubts, fields, model_file, moved, next_bar_start,
    times_tempo,
};
use deck_app::helpers::steady_beats_for_track;
use deck_core::{Frame, Track};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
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
    std::env::temp_dir().join("no such folder").join("beat_this.onnx")
}

/// Waits for the answer, with these texts in the fields.
fn wait(search: &mut Search, bpm: &str, first: &str) -> Answer {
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
    let Answer::Use(beats, text) = wait(&mut Search::start(track, no_model(), "", ""), "", "") else {
        panic!("nothing found")
    };
    assert_eq!(beats.bpm, 120.0);
    let off = (beats.first + 0.25) % 0.5 - 0.25;
    assert!(off.abs() < 0.003, "{beats:?}");
    assert!(!beats.bar);
    assert_eq!(text, "Found 120.00 BPM. To find the first beat of the bar, put beat_this.onnx next to the program.");
}

#[test]
fn a_broken_model_file_is_named_and_the_beats_are_still_found() {
    let file = std::env::temp_dir().join(format!("dj-decks-broken-{}.onnx", std::process::id()));
    std::fs::write(&file, "this is no model").unwrap();
    let track = Track::from_frames(44_100, &drums());
    let mut search = Search::start(track, file.clone(), "", "");
    let Answer::Early(early, _) = wait(&mut search, "", "") else { panic!("nothing found early") };
    let [bpm, first] = fields(&early);
    let answer = wait(&mut search, &bpm, &first);
    std::fs::remove_file(&file).unwrap();
    let Answer::Use(beats, text) = answer else { panic!("nothing found") };
    assert_eq!((beats.bpm, beats.bar), (120.0, false));
    assert!(text.starts_with("Found 120.00 BPM. beat_this.onnx can't be used"), "{text}");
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
    let mut search = Search::start(Arc::clone(&track), no_model(), "", "");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(search.poll("", ""), None);
    writer.push(end).unwrap();
    writer.finish();
    assert!(matches!(wait(&mut search, "", ""), Answer::Use(..)));
}

#[test]
fn keeps_what_the_owner_typed_meanwhile() {
    let track = Track::from_frames(44_100, &drums());
    let mut search = Search::start(track, no_model(), "", "");
    assert_eq!(wait(&mut search, "97", ""), Answer::Keep("Found 120.00 BPM, but kept what you typed.".into()));
}

#[test]
fn says_when_there_is_no_steady_tempo() {
    let track = Track::from_frames(44_100, &vec![[0.0; 2]; 44_100 * 30]);
    let answer = wait(&mut Search::start(track, no_model(), "", ""), "", "");
    assert_eq!(answer, Answer::Keep(format!("No steady tempo found. {BY_HAND}")));
}

/// Someone who hears a beat every half second from here on, and calls every fourth one the first of a bar.
fn hears(from: f64) -> Result<impl FnOnce(&Track, &AtomicBool) -> Option<Listened> + Send, String> {
    let mut heard = Heard { rate: 50.0, beat: vec![-6.0; 2000], first: vec![-6.0; 2000] };
    for n in 0..79 {
        let at = (50.0 * from) as usize + 25 * n;
        heard.beat[at] = 5.0;
        heard.first[at] = if n % 4 == 2 { 4.0 } else { -4.0 };
    }
    Ok(move |_: &Track, _: &AtomicBool| Some(Ok(heard)))
}

#[test]
fn the_beats_come_first_and_the_first_beat_of_the_bar_later() {
    let track = Track::from_frames(44_100, &drums());
    let mut search = Search::with(track, hears(0.02), "", "");
    let Answer::Early(early, text) = wait(&mut search, "", "") else { panic!("nothing found early") };
    assert!(!early.bar && text.contains("Still listening"), "{text}");
    let [bpm, first] = fields(&early);
    let Answer::Use(beats, text) = wait(&mut search, &bpm, &first) else { panic!("nothing found") };
    assert_eq!(text, "Found 120.00 BPM.");
    assert_eq!((beats.bpm, beats.bar), (early.bpm, true));
    // The third beat is the first of a bar.
    assert!((beats.first - 1.0).abs() < 0.003, "{beats:?}");
}

#[test]
fn a_correction_between_the_two_answers_wins() {
    let mut search = Search::with(Track::from_frames(44_100, &drums()), hears(0.02), "", "");
    let Answer::Early(early, _) = wait(&mut search, "", "") else { panic!("nothing found early") };
    let first = fields(&early)[1].clone();
    assert_eq!(wait(&mut search, "97", &first), Answer::Keep("Found 120.00 BPM, but kept what you typed.".into()));
}

#[test]
fn a_model_that_hears_no_beats_at_all_leaves_a_doubt() {
    let heard = Heard { rate: 50.0, beat: vec![-6.0; 2000], first: vec![-6.0; 2000] };
    let listener = Ok(move |_: &Track, _: &AtomicBool| Some(Ok(heard)));
    let mut search = Search::with(Track::from_frames(44_100, &drums()), listener, "", "");
    let Answer::Early(early, _) = wait(&mut search, "", "") else { panic!("nothing found early") };
    let [bpm, first] = fields(&early);
    let Answer::Use(beats, text) = wait(&mut search, &bpm, &first) else { panic!("nothing found") };
    assert!(beats.doubt_beats && !beats.bar && text.contains("Not sure"), "{text}");
}

#[test]
fn a_doubt_goes_away_when_the_owner_corrects_that_thing() {
    let found = BeatsFile { bar: true, doubt_beats: true, doubt_bar: true, ..BeatsFile::new(120.0, 1.0) };
    let [lines, bars] = [moved(found, GRID_STEP), next_bar_start(found)];
    assert_eq!((lines.doubt_beats, lines.doubt_bar), (false, true));
    assert_eq!((bars.doubt_beats, bars.doubt_bar), (true, false));
    assert!(!times_tempo(found, 2.0).unwrap().doubt_beats);
    assert_eq!(doubts(&next_bar_start(lines)), "");
}

/// A new folder that is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("dj-decks-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).unwrap();
        let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn two_kinds_of_one_song_have_their_own_beats_and_the_old_name_is_still_read() {
    let folder = Folder::new("names");
    let [mp3, flac] = ["Song.mp3", "Song.flac"].map(|name| folder.0.join(name));
    assert_eq!(beats_file::read(&mp3), Ok(None));
    std::fs::write(folder.0.join("Song.beats.txt"), "bpm 100\nfirst 1").unwrap();
    beats_file::save(&mp3, &beats_file::write(&BeatsFile::new(120.0, 0.5))).unwrap();
    assert_eq!(beats_file::read(&mp3), Ok(Some(BeatsFile::new(120.0, 0.5))));
    assert_eq!(beats_file::read(&flac), Ok(Some(BeatsFile::new(100.0, 1.0))));
    // Nothing else is left behind.
    assert_eq!(folder.names(), ["Song.beats.txt", "Song.mp3.beats.txt"]);
}

#[test]
fn an_empty_or_broken_file_is_an_error_that_names_it() {
    let folder = Folder::new("broken");
    let track = folder.0.join("Song.mp3");
    for text in ["", "bpm fast\nfirst 0"] {
        std::fs::write(beats_file::path_for(&track), text).unwrap();
        let problem = beats_file::read(&track).unwrap_err();
        assert!(problem.contains("Song.mp3.beats.txt"), "{problem}");
    }
}

#[test]
fn a_file_that_cannot_be_written_leaves_the_old_one_alone() {
    let folder = Folder::new("full");
    let track = folder.0.join("Song.mp3");
    beats_file::save(&track, "bpm 120\nfirst 0").unwrap();
    // A folder in the place of the new file stops the writing.
    std::fs::create_dir(folder.0.join("Song.mp3.beats.txt.new")).unwrap();
    assert!(beats_file::save(&track, "bpm 90\nfirst 0").unwrap_err().contains("Song.mp3.beats.txt"));
    assert_eq!(beats_file::read(&track), Ok(Some(BeatsFile::new(120.0, 0.0))));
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

/// Loads a track of `drums` with this text in its old file, as the window does. Gives what the window shows at once, and
/// the last answer, if it searches. The answer is saved.
fn load(folder: &Folder, listener: Result<Listener, String>) -> (BeatsFile, String, Option<(BeatsFile, String)>) {
    let song = folder.0.join("Song.mp3");
    let saved = beats_file::read(&song).unwrap().expect("no file");
    let (search, text) = after_load(Some(saved), listener.is_ok());
    if !search {
        return (saved, text, None);
    }
    let [bpm, first] = fields(&saved);
    let track = Track::from_frames(44_100, &drums());
    let mut search = Search::with(track, listener, &bpm, &first).instead_of(Some(saved));
    // The old beats stay until the last answer, so there is no early one.
    let Answer::Use(beats, answer) = wait(&mut search, &bpm, &first) else { panic!("no last answer") };
    beats_file::save(&song, &beats_file::write(&beats)).unwrap();
    (saved, text, Some((beats, answer)))
}

type Listener = Box<dyn FnOnce(&Track, &AtomicBool) -> Option<Listened> + Send>;

fn hears_bars() -> Result<Listener, String> {
    hears(0.02).map(|listener| Box::new(listener) as Listener)
}

/// Someone who hears the beats, but no first beat of a bar.
fn hears_no_bars() -> Result<Listener, String> {
    let Ok(listener) = hears(0.02) else { unreachable!() };
    Ok(Box::new(move |track, stop| {
        let mut heard = listener(track, stop)?.unwrap();
        heard.first.fill(-6.0);
        Some(Ok(heard))
    }))
}

fn old_file(name: &str, text: &str) -> Folder {
    let folder = Folder::new(name);
    std::fs::write(folder.0.join("Song.beats.txt"), text).unwrap();
    folder
}

/// What the version `try-4c` wrote when it had found the beats.
const OLD_FOUND: &str = "# Found by the deck.\nbpm 120\nfirst 0.0001\n";

#[test]
fn beats_that_an_older_version_found_get_a_first_beat_of_the_bar_once() {
    let folder = old_file("old", OLD_FOUND);
    let (shown, text, answer) = load(&folder, hears_bars());
    assert_eq!((shown.bpm, shown.first), (120.0, 0.0001));
    assert!(text.contains("Listening for the first beat"), "{text}");
    let (beats, text) = answer.expect("it did not search");
    assert_eq!((beats.bar, beats.by, text.as_str()), (true, By::DeckAndModel, "Found 120.00 BPM."));
    // The old file stays, and the new one counts.
    assert_eq!(folder.names(), ["Song.beats.txt", "Song.mp3.beats.txt"]);
    let (shown, _, again) = load(&folder, hears_bars());
    assert_eq!((shown, again), (beats, None));
}

#[test]
fn the_text_says_when_the_old_lines_were_in_another_place() {
    let folder = old_file("moved", "# Found by the deck.\nbpm 120\nfirst 0.1\n");
    let (beats, text) = load(&folder, hears_bars()).2.expect("it did not search");
    assert!((beats.first - 1.0).abs() < 0.003 && text.contains("the lines moved"), "{beats:?} {text}");
}

#[test]
fn beats_of_the_owner_are_never_searched_again() {
    // The version `try-4c` wrote corrected beats without the first line.
    let folder = old_file("owner", "bpm 121\nfirst 0.1\n");
    let shown = BeatsFile::new(121.0, 0.1);
    for listener in [hears_bars(), Err("no model".into())] {
        assert_eq!(load(&folder, listener), (shown, String::new(), None));
    }
    // Each correction makes them the beats of the owner.
    let found = BeatsFile { by: By::Deck, ..shown };
    for corrected in [moved(found, GRID_STEP), next_bar_start(found), times_tempo(found, 0.5).unwrap()] {
        assert_eq!(corrected.by, By::Owner);
        assert!(!after_load(Some(corrected), true).0);
    }
}

#[test]
fn a_track_without_a_first_beat_is_not_searched_at_every_load() {
    let folder = old_file("no-bar", OLD_FOUND);
    let (beats, text) = load(&folder, hears_no_bars()).2.expect("it did not search");
    assert!(!beats.bar && text.contains("The first beat of the bar was not found."), "{text}");
    assert_eq!(load(&folder, hears_bars()), (beats, String::new(), None));
}

#[test]
fn beats_found_without_the_model_wait_for_it() {
    let folder = Folder::new("later");
    let track = Track::from_frames(44_100, &drums());
    let Answer::Use(found, _) = wait(&mut Search::start(track, no_model(), "", ""), "", "") else { panic!("nothing") };
    beats_file::save(&folder.0.join("Song.mp3"), &beats_file::write(&found)).unwrap();
    // Still no model: no new search, and the text says why there are no strong lines.
    let (shown, text, answer) = load(&folder, Err("no model".into()));
    assert_eq!((shown, answer), (found, None));
    assert_eq!(text, "To find the first beat of the bar, put beat_this.onnx next to the program.");
    let (beats, _) = load(&folder, hears_bars()).2.expect("it did not search");
    assert!(beats.bar);
    assert_eq!(load(&folder, hears_bars()).2, None);
}

#[test]
fn old_lines_stay_with_a_doubt_when_there_is_no_steady_tempo_any_more() {
    let old = BeatsFile { by: By::Deck, ..BeatsFile::new(120.0, 0.1) };
    let silence = Track::from_frames(44_100, &vec![[0.0; 2]; 44_100 * 30]);
    let mut search = Search::with(silence, hears_no_bars(), "120", "0.1").instead_of(Some(old));
    let Answer::Use(beats, text) = wait(&mut search, "120", "0.1") else { panic!("the old lines are gone") };
    assert_eq!(beats, BeatsFile { doubt_beats: true, by: By::DeckAndModel, ..old });
    assert!(text.starts_with("No steady tempo found, so the lines stay") && text.contains("Not sure"), "{text}");
}

#[test]
fn what_the_owner_types_during_a_new_search_wins() {
    let old = BeatsFile { by: By::Deck, ..BeatsFile::new(120.0, 0.1) };
    let track = Track::from_frames(44_100, &drums());
    let mut search = Search::with(track, hears_bars(), "120", "0.1").instead_of(Some(old));
    assert!(matches!(wait(&mut search, "97", "0.1"), Answer::Keep(..)));
}

#[test]
fn the_first_beat_of_the_bar_moves_by_one_beat() {
    let beats = BeatsFile::new(120.0, 0.2);
    // Nobody knew the bars: the first press only shows them.
    let shown = next_bar_start(beats);
    assert_eq!(shown, BeatsFile { bar: true, ..beats });
    assert_eq!(next_bar_start(shown), BeatsFile { first: 0.7, ..shown });
    // For the deck, that is the same grid.
    let track = Track::from_frames(44_100, &drums());
    let places = |beats| steady_beats_for_track(beats, &track).places().to_vec();
    let odd = BeatsFile { bpm: 123.45, ..shown };
    let (one, two) = (places(odd), places(next_bar_start(odd)));
    assert_eq!(one.len(), two.len());
    assert!(one.iter().zip(&two).all(|(a, b)| (a - b).abs() < 0.1));
    // To the left of the start of the track, the grid goes on a whole bar later.
    assert_eq!(moved(BeatsFile { first: 0.002, ..shown }, -GRID_STEP).first, 1.997);
}

#[test]
fn the_grid_moves_both_ways_but_never_before_the_start() {
    let beats = BeatsFile::new(120.0, 0.007);
    assert_eq!(moved(beats, GRID_STEP), BeatsFile::new(120.0, 0.012));
    let once = moved(beats, -GRID_STEP);
    assert_eq!(once, BeatsFile::new(120.0, 0.002));
    // One beat later is the same grid.
    assert_eq!(moved(once, -GRID_STEP), BeatsFile::new(120.0, 0.497));
}

#[test]
fn half_and_double_stay_inside_the_limits() {
    let beats = BeatsFile::new(87.0, 0.1);
    assert_eq!(times_tempo(beats, 2.0), Some(BeatsFile::new(174.0, 0.1)));
    assert_eq!(times_tempo(beats, 0.5), Some(BeatsFile::new(43.5, 0.1)));
    assert_eq!(times_tempo(BeatsFile::new(600.0, 0.0), 2.0), None);
    assert_eq!(times_tempo(BeatsFile::new(1.5, 0.0), 0.5), None);
}
