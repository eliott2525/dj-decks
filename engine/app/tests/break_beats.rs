//! What the owner loses in the window when beats are found or corrected.

#[path = "../../beat-finder/tests/made_up/mod.rs"]
mod made_up;

use deck_app::find_beats::{Answer, Search, write_found};
use deck_app::helpers::PendingBeats;
use deck_core::{Beats, Deck, Engine, Loaded, Press, Stamped, State, Status, Track};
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

/// The owner plays a new track at once, and sets a cue point at 10 seconds. The beats are found meanwhile, so they wait
/// for the next pause. The owner pauses at 20 seconds. This gives the beats to the deck in the same way as
/// `flush_pending_beats` and `use_beats` in the window. The track must still stand where the owner paused it, with its
/// cue point. The same happens at each press of "5 ms left" or "5 ms right" on a paused deck.
#[test]
fn new_beats_keep_the_place_and_the_cue_point() {
    let track = Track::from_frames(RATE, &vec![[0.1; 2]; 60 * RATE as usize]);
    let mut deck = Engine::new(RATE);
    press(&mut deck, Press::Load(Loaded { track: track.another(), beats: Arc::new(Beats::default()) }));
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

    let mut pending = PendingBeats::default();
    pending.queue_for_pause(Arc::new(Beats::steady(125.0, 0.1, RATE, 60 * u64::from(RATE))));
    press(&mut deck, Press::Play);
    let before = play(&mut deck, 0.1);
    assert_eq!(before.state, State::Paused);
    assert!(before.cue > 9 * u64::from(RATE) && before.position > 19.0 * f64::from(RATE), "{before:?}");

    let beats = pending.take_ready_for_pause(before.state).expect("the beats waited for this pause");
    press(&mut deck, Press::Load(Loaded { track, beats }));
    let after = play(&mut deck, 0.1);
    assert_eq!((after.position, after.cue), (before.position, before.cue));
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
    let search = Search::start(Track::from_frames(RATE, &[one, two].concat()), "", "");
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
    let file = write_found(&beats);
    assert!(file.to_lowercase().contains("not sure"), "the window says {text:?}, the file only {file:?}");
}
