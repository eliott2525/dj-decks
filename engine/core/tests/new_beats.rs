//! `Press::Beats` (rule 23a): new beats for the track that is on the deck.

use deck_core::{Beats, Deck, Engine, Frame, Hand, Loaded, Press, ROOM, SILENCE, Stamped, State, Track};
use std::sync::Arc;

const RATE: u32 = 48_000;

fn sound() -> Vec<Frame> {
    (0..10 * RATE).map(|i| [((i * 37) % 1000) as f32 / 2000.0, ((i * 91) % 1000) as f32 / 2000.0]).collect()
}

fn beats(first: f64) -> Arc<Beats> {
    Arc::new(Beats::new((0..15).map(|i| first + f64::from(i) * 30_000.0)))
}

fn press(deck: &mut Engine, press: Press) {
    let now = deck.status().frame;
    deck.press(Stamped { press, at: now, heard: now }).expect("there is room");
}

fn run(deck: &mut Engine, frames: usize) -> Vec<Frame> {
    let mut out = vec![SILENCE; frames];
    deck.render(&mut out);
    out
}

fn with_track(track: &Arc<Track>, first: &Arc<Beats>) -> Engine {
    let mut deck = Engine::new(RATE);
    press(&mut deck, Press::Load(Loaded { track: track.clone(), beats: first.clone() }));
    press(&mut deck, Press::Quantize(true));
    deck
}

#[test]
fn the_old_beats_come_back_and_the_track_stays() {
    let track = Track::from_frames(RATE, &sound());
    let (old, new) = (beats(0.0), beats(700.0));
    let mut deck = with_track(&track, &old);
    press(&mut deck, Press::Beats(new.clone()));
    run(&mut deck, 1);
    let back = deck.take_back().expect("the old beats");
    assert!(Arc::ptr_eq(&back.beats, &old) && Arc::ptr_eq(&back.track, &track));
    assert!(deck.take_back().is_none());
    drop(back);
    assert_eq!(Arc::strong_count(&old), 1, "the deck still has the old beats");
    assert_eq!(Arc::strong_count(&track), 2);
    assert_eq!((deck.status().state, deck.status().track), (State::Paused, 1));
}

#[test]
fn without_a_track_the_new_beats_come_back_with_an_empty_one() {
    let mut deck = Engine::new(RATE);
    let new = beats(0.0);
    let before = deck.status();
    press(&mut deck, Press::Beats(new.clone()));
    run(&mut deck, 1);
    let back = deck.take_back().expect("the new beats");
    assert!(Arc::ptr_eq(&back.beats, &new) && back.track.is_empty());
    assert_eq!(back.track.read(0, &mut [SILENCE; 3]), 0);
    assert_eq!(deck.status(), deck_core::Status { frame: 1, ..before });
}

#[test]
fn each_press_after_it_uses_the_new_beats() {
    let track = Track::from_frames(RATE, &sound());
    let mut deck = with_track(&track, &beats(0.0));
    press(&mut deck, Press::Play);
    run(&mut deck, 65_000);
    // The owner heard this before the new beats came.
    let now = deck.status().frame;
    deck.press(Stamped { press: Press::Beats(beats(5_000.0)), at: now + 100, heard: now }).unwrap();
    deck.press(Stamped { press: Press::LoopIn, at: now + 100, heard: now }).unwrap();
    run(&mut deck, 200);
    assert_eq!((deck.status().mark, deck.status().cue), (Some(65_000), 65_000));
}

#[test]
fn a_loop_in_from_before_ends_a_whole_number_of_new_beats_later() {
    let track = Track::from_frames(RATE, &sound());
    let mut deck = with_track(&track, &beats(0.0));
    press(&mut deck, Press::Play);
    run(&mut deck, 60_200);
    press(&mut deck, Press::LoopIn);
    press(&mut deck, Press::Beats(Arc::new(Beats::new((0..30).map(|i| 100.0 + f64::from(i) * 15_000.0)))));
    run(&mut deck, 46_000);
    press(&mut deck, Press::LoopOut);
    run(&mut deck, 1);
    let on = deck.status().looping.expect("a loop");
    assert_eq!(on.start, 60_000);
    assert!((on.length - 45_000.0).abs() < 1e-6, "{on:?}");
}

/// The hand has its own way to handle presses.
#[test]
fn under_the_hand_they_count_too_and_nothing_else_changes() {
    let play = |new: Option<Arc<Beats>>| {
        let track = Track::from_frames(RATE, &sound());
        let mut deck = with_track(&track, &beats(0.0));
        press(&mut deck, Press::Play);
        let mut heard = run(&mut deck, 65_000);
        for i in 0..20u64 {
            let at = 65_000 + i * 400;
            deck.hand(Hand { touch: 1, at, gone: i as f64 * 0.004, on: i < 19 }).unwrap();
        }
        heard.extend(run(&mut deck, 3000));
        assert!(deck.status().hand);
        if let Some(new) = new {
            press(&mut deck, Press::Beats(new));
        }
        heard.extend(run(&mut deck, 1000));
        let under = deck.status();
        press(&mut deck, Press::CueDown);
        run(&mut deck, 1);
        let cue = deck.status().cue;
        press(&mut deck, Press::CueUp);
        heard.extend(run(&mut deck, 20_000));
        (heard, under, cue, deck.status().position)
    };
    let (without, with) = (play(None), play(Some(beats(5_000.0))));
    assert!(without.0 == with.0, "the sound changed");
    assert_eq!((without.1, without.3), (with.1, with.3));
    assert_eq!((without.2, with.2), (60_000, 65_000));
}

/// The deck keeps a place for all that must come back, so nothing is ever freed or lost.
#[test]
fn many_new_beats_and_tracks_all_come_back_in_order() {
    let track = Track::from_frames(RATE, &sound()[..2000]);
    let all: Vec<_> = (0..300).map(|i| beats(f64::from(i))).collect();
    let mut deck = with_track(&track.another(), &all[0]);
    run(&mut deck, 1);
    // As many as the deck must keep waiting, although each one needs a place to come back.
    let mut next = 1;
    let (mut back, mut refused) = (Vec::new(), 0);
    for round in 0..400 {
        while next < all.len() {
            let one = if next % 7 == 3 {
                Press::Load(Loaded { track: track.another(), beats: all[next].clone() })
            } else {
                Press::Beats(all[next].clone())
            };
            let at = deck.status().frame + 5;
            if let Err(same) = deck.press(Stamped { press: one, at, heard: at }) {
                assert!(matches!(same.press, Press::Load(_) | Press::Beats(_)));
                refused += 1;
                break;
            }
            next += 1;
        }
        assert!(round > 0 || next >= ROOM, "only {next} could wait");
        run(&mut deck, 3);
        // Slower than they come, so that the places run out.
        back.extend((0..round % 4).filter_map(|_| deck.take_back()));
    }
    run(&mut deck, 1000);
    back.extend(std::iter::from_fn(|| deck.take_back()));
    assert!(refused > 0, "the places never ran out");
    assert_eq!(back.len(), all.len() - 1);
    // A track that still falls comes a little later than what replaced its beats, but this one never played.
    assert!(back.iter().zip(&all).all(|(one, sent)| Arc::ptr_eq(&one.beats, sent)));
    drop(back);
    assert!(all.iter().rev().skip(1).all(|one| Arc::strong_count(one) == 1), "the deck still has old beats");
}

#[test]
fn as_many_new_beats_as_presses_can_wait() {
    let track = Track::from_frames(RATE, &sound());
    let mut deck = with_track(&track, &beats(0.0));
    run(&mut deck, 1);
    for i in 0..ROOM {
        press(&mut deck, Press::Beats(beats(i as f64)));
    }
    run(&mut deck, 1);
    assert_eq!(std::iter::from_fn(|| deck.take_back()).count(), ROOM);
}

/// Rules 23a, 87 and 90: slip goes on through new beats, whichever action hides it, and the deck returns to the same place.
#[test]
fn new_beats_in_an_action_of_slip_change_nothing() {
    let track = Track::from_frames(RATE, &sound());
    let hand = |deck: &mut Engine, on: bool| {
        let at = deck.status().frame;
        deck.hand(Hand { touch: 1, at, gone: if on { 0.0 } else { -0.05 }, on }).expect("there is room");
    };
    let play = |action: usize, with_new: bool| {
        let mut deck = with_track(&track, &beats(0.0));
        press(&mut deck, Press::Slip(true));
        press(&mut deck, Press::Play);
        let mut heard = run(&mut deck, 40_000);
        match action {
            0 => press(&mut deck, Press::Play),
            1 => press(&mut deck, Press::LoopBeats(0.25)),
            _ => hand(&mut deck, true),
        }
        heard.extend(run(&mut deck, 9_000));
        assert!(deck.status().ghost.is_some());
        if with_new {
            press(&mut deck, Press::Beats(beats(5_000.0)));
        }
        heard.extend(run(&mut deck, 9_000));
        let inside = deck.status();
        match action {
            0 => press(&mut deck, Press::Play),
            1 => press(&mut deck, Press::LoopExit),
            _ => hand(&mut deck, false),
        }
        heard.extend(run(&mut deck, 20_000));
        (heard, inside, deck.status())
    };
    for action in 0..3 {
        let (sound, inside, after) = play(action, true);
        assert!((sound, inside, after) == play(action, false), "action {action}");
        assert!(after.slip && after.ghost.is_none() && after.state == State::Playing);
    }
}
