//! The news of the board drives the real engine of the player: what the music does when a cable comes out. The track is
//! silent, and the sound card is only a count of frames. Joining the two for real is the work of the player's program.
use board_message::{Button, Fault, News, Reader};
use board_tapes::{Stage, Tape, play, scenes};
use deck_core::{Beats, Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Track};

const RATE: u64 = 48_000;

fn frames(us: u64) -> u64 {
    us * RATE / 1_000_000
}

/// Plays a tape into an engine, and gives its state at the end of each millisecond.
fn deck_of(tape: &Tape) -> (Vec<(u64, State, f64)>, Vec<Fault>) {
    let mut deck = Engine::new(RATE as u32);
    let track = Track::from_frames(RATE as u32, &vec![SILENCE; 10 * RATE as usize]);
    let beats = std::sync::Arc::new(Beats::new([]));
    let load = Press::Load(Loaded { track, beats });
    deck.press(Stamped { press: load, at: 0, heard: 0 }).ok().unwrap();
    let mut news = Vec::new();
    play(&tape.lines, &mut Reader::new(), &mut |at, n| news.push((at, n)));
    let (mut news, mut faults, mut states) = (news.into_iter().peekable(), Vec::new(), Vec::new());
    let end = tape.lines.last().unwrap().0;
    for now in (0..=end).step_by(1000) {
        while let Some((_, one)) = news.next_if(|(at, _)| *at <= now) {
            let (press, made) = match one {
                News::Down { button: Button::Play, at } => (Press::Play, at),
                News::Down { button: Button::Cue, at } => (Press::CueDown, at),
                News::Up { button: Button::Cue, at, .. } => (Press::CueUp, at),
                News::Fault(fault) => {
                    faults.push(fault);
                    continue;
                }
                _ => continue,
            };
            // Every press waits 10 ms from the moment it was made, as with a small sound card.
            let at = (frames(made) + 480).max(deck.status().frame);
            deck.press(Stamped { press, at, heard: frames(made) }).ok().unwrap();
        }
        deck.render(&mut [SILENCE; 48]);
        let status = deck.status();
        states.push((now, status.state, status.position));
    }
    (states, faults)
}

fn at(states: &[(u64, State, f64)], ms: u64) -> (State, f64) {
    let (_, state, position) = states[ms as usize];
    (state, position)
}

fn scene(name: &str) -> Tape {
    scenes().into_iter().find(|s| s.name == name).unwrap().tape
}

#[test]
fn with_cue_held_and_the_cable_out_the_track_goes_back_and_stops() {
    let (states, _) = deck_of(&scene("cable-out-while-cue"));
    assert_eq!(at(&states, 90).0, State::Paused);
    assert_eq!(at(&states, 390).0, State::Previewing, "it plays as long as Cue is held");
    assert!(at(&states, 390).1 > 10_000.0);
    // The cable is out at 400 ms. 10 ms of waiting and 10 ms of falling silent.
    assert_eq!(at(&states, 425), (State::Paused, 0.0));
    // It comes back with Cue still held, and nothing starts until the finger pressed again at 1,300 ms.
    for ms in 425..1_300 {
        assert_eq!(at(&states, ms), (State::Paused, 0.0), "at {ms} ms");
    }
    assert_eq!(at(&states, 1_380).0, State::Previewing);
    assert_eq!(at(&states, 1_450), (State::Paused, 0.0));
}

#[test]
fn with_nine_unseen_changes_the_track_stops_and_nothing_starts() {
    let (states, faults) = deck_of(&scene("nine-unseen"));
    assert_eq!(at(&states, 170).0, State::Previewing, "until something arrives again, nobody can know");
    assert_eq!(faults, [Fault::Missed { unseen: 9 }]);
    for ms in 215..300 {
        assert_eq!(at(&states, ms), (State::Paused, 0.0), "at {ms} ms");
    }
    assert_eq!(at(&states, 350).0, State::Playing, "the next press works");
}

#[test]
fn after_a_long_silence_the_track_has_stopped_and_nothing_starts() {
    let (states, faults) = deck_of(&scene("long-silence"));
    assert_eq!(at(&states, 190).0, State::Previewing);
    assert_eq!(faults, [Fault::Missed { unseen: 9 }]);
    // The last message came before 100 ms. 100 ms of silence, 20 ms until somebody looks, and 10 ms of falling silent.
    for ms in 235..800 {
        assert_eq!(at(&states, ms), (State::Paused, 0.0), "at {ms} ms");
    }
}

#[test]
fn a_track_that_was_started_with_play_plays_on_without_the_board() {
    let mut stage = Stage::new(1);
    stage.press(Button::Play, 100_000, 60_000);
    stage.unplug(300_000);
    stage.hang(300_000);
    stage.run(900_000);
    let (states, _) = deck_of(&stage.finish("", ""));
    assert_eq!(at(&states, 890).0, State::Playing);
    let played = at(&states, 890).1 - at(&states, 290).1;
    assert_eq!(played, frames(600_000) as f64);
}
