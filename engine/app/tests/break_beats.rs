//! What the owner loses in the window when beats are found or corrected.

#[path = "../../beat-finder/tests/made_up/mod.rs"]
mod made_up;

use deck_app::beats_file;
use deck_app::find_beats::{Answer, Search};
use deck_app::make_engine;
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, Stamped, State, Status, Track};
use made_up::{Recipe, make};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;

fn press(deck: &mut Engine, press: Press) {
    let now = deck.status().frame;
    deck.press(Stamped { press, at: now, heard: now }).expect("there is room");
}

fn play(deck: &mut Engine, seconds: f64) -> Status {
    let mut out = vec![[0.0; 2]; (seconds * f64::from(RATE)) as usize];
    deck.render(&mut out);
    while deck.take_back().is_some() {}
    deck.status()
}

/// The owner plays a new track at once, sets a cue point at 10 seconds, and pauses at 20 seconds. Then the beats are
/// found. This gives them to the deck in the same way as `use_beats` in the window. The track must still stand where the
/// owner paused it, with its cue point. The same happens at each press of "5 ms left" or "5 ms right".
#[test]
fn new_beats_keep_the_place_and_the_cue_point() {
    let track = Track::from_frames(RATE, &vec![[0.1; 2]; 60 * RATE as usize]);
    let mut deck = Engine::new(RATE);
    press(&mut deck, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }));
    press(&mut deck, Press::Play);
    play(&mut deck, 10.0);
    // Pause, set the cue point here, and go on.
    press(&mut deck, Press::Play);
    play(&mut deck, 0.1);
    press(&mut deck, Press::CueDown);
    play(&mut deck, 0.1);
    press(&mut deck, Press::CueUp);
    play(&mut deck, 0.1);
    press(&mut deck, Press::Play);
    play(&mut deck, 10.0);

    press(&mut deck, Press::Play);
    let before = play(&mut deck, 0.1);
    assert_eq!(before.state, State::Paused);
    assert!(before.cue > 9 * u64::from(RATE) && before.position > 19.0 * f64::from(RATE), "{before:?}");

    press(&mut deck, Press::Beats(Arc::new(Beats::steady(125.0, 0.1, RATE, 60 * u64::from(RATE)))));
    let after = play(&mut deck, 0.1);
    assert_eq!((after.position, after.cue), (before.position, before.cue));
    assert_eq!((after.state, after.track), (before.state, before.track));
}

/// Plays a loop of two beats, and gives the deck `new` in the middle of a lap. Gives the sound, and what the deck says
/// after each block.
fn loop_with(new: Option<Beats>, tempo: f64) -> (Vec<Frame>, Vec<Status>) {
    let sound: Vec<Frame> = (0..20 * RATE)
        .map(|i| {
            let x = f64::from(i) / f64::from(RATE) * std::f64::consts::TAU;
            [0.5 * (x * 110.0).sin() as f32, 0.4 * (x * 331.0).sin() as f32]
        })
        .collect();
    let beats = Arc::new(Beats::steady(125.0, 0.1, RATE, sound.len() as u64));
    let mut deck = make_engine(RATE);
    for first in [
        Press::Load(Loaded { track: Track::from_frames(RATE, &sound), beats }),
        Press::Quantize(true),
        Press::KeyLock(true),
        Press::Tempo(tempo),
        Press::Play,
    ] {
        press(&mut deck, first);
    }
    play(&mut deck, 2.0);
    press(&mut deck, Press::LoopIn);
    play(&mut deck, 0.96);
    press(&mut deck, Press::LoopOut);
    let on = play(&mut deck, 1.3);
    assert!(on.looping.is_some() && on.state == State::Playing, "{on:?}");
    if let Some(new) = new {
        press(&mut deck, Press::Beats(Arc::new(new)));
    }
    let (mut heard, mut said) = (Vec::new(), Vec::new());
    for _ in 0..700 {
        let mut out = [[0.0; 2]; 441];
        deck.render(&mut out);
        while deck.take_back().is_some() {}
        heard.extend(out);
        said.push(deck.status());
    }
    (heard, said)
}

#[test]
fn new_beats_change_nothing_in_a_loop_that_plays() {
    for tempo in [0.0, 0.05] {
        let (sound, said) = loop_with(None, tempo);
        assert!(sound.iter().any(|frame| frame[0].abs() > 0.3));
        for new in [Beats::steady(97.0, 0.3, RATE, 20 * u64::from(RATE)), Beats::default()] {
            let (other, other_said) = loop_with(Some(new), tempo);
            let same = |(a, b): (&Frame, &Frame)| a.map(f32::to_bits) == b.map(f32::to_bits);
            assert!(sound.iter().zip(&other).all(same), "another sound at tempo {tempo}");
            assert_eq!(said, other_said);
        }
    }
}

/// A grid that is "not sure" is saved like a sure one. The next time, the window reads the file and says nothing. So the
/// file must say it too, or the owner is warned only once, for a few seconds.
#[test]
fn the_file_of_a_doubtful_grid_says_so() {
    // Another tempo in the last 60 of 300 seconds.
    let [one, two] = [(125.0, 240.0), (134.0, 60.0)].map(|(bpm, seconds)| {
        let made = make(&Recipe::plain(1, bpm, seconds));
        let mut frames = vec![[0.0; 2]; made.track.decoded() as usize];
        made.track.read(0, &mut frames);
        frames
    });
    let no_model = std::path::PathBuf::from("no such file");
    let mut search = Search::start(Track::from_frames(RATE, &[one, two].concat()), no_model, "", "");
    let start = Instant::now();
    let answer = loop {
        if let Some(answer) = search.poll("", "") {
            break answer;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the search never ends");
        std::thread::sleep(Duration::from_millis(5));
    };
    let Answer::Use(beats, text) = answer else { panic!("{answer:?}") };
    assert!(text.contains("Not sure"), "{text}");
    let file = beats_file::write(&beats);
    assert!(file.to_lowercase().contains("not sure"), "the window says {text:?}, the file only {file:?}");
}
