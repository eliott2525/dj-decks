//! The edge of the wheel on a deck that stands still (rule B13): how a cue point gets exactly on the kick.
use crate::clock::Card;
use crate::robot::Robot;
use deck_board::{Edge, Top};
use deck_controls::{Act, Button};
use deck_core::{CHUNK, State, Track};
use deck_screen::clock::{MS, SECOND};
use std::sync::Arc;

/// Seconds of music in one turn, while the deck stands still and while it plays.
const TURN: f64 = 1.8;
const NUDGE: f64 = 0.09;
/// An edge that rested goes this far before the track goes along.
const STARTS: f64 = 0.002;

/// A paused deck at `place` seconds, on a tone of 100 Hz that shows each click.
fn paused_at(place: f64) -> Card {
    let mut card = Card::new(48_000, 64);
    card.load(tone(60));
    card.wait(200);
    card.deck.act(Act::Down(Button::Quantize), card.now);
    card.deck.act(Act::Place(place / 60.0), card.now);
    card.wait(200);
    assert!((card.place() - place).abs() < 0.0001 && card.state() == State::Paused, "{}", card.place());
    card
}

fn tone(seconds: usize) -> Arc<Track> {
    let wave = |n: usize| (std::f64::consts::TAU * 100.0 * n as f64 / 44_100.0).sin() as f32 * 0.5;
    let frames: Vec<_> = (0..seconds * 44_100).map(|n| [wave(n); 2]).collect();
    Track::from_frames(44_100, &frames)
}

/// The edge turns this far in this time.
fn turn(card: &mut Card, turns: f64, ms: u64) {
    let (from, mut done) = (card.now, 0.0);
    while card.now < from + ms * MS {
        card.wait(1);
        let far = turns * ((card.now - from) as f64 / (ms * MS) as f64).min(1.0);
        card.deck.wheel_nudge(Edge { plays: (far - done) * NUDGE, stands: (far - done) * TURN }, card.now);
        done = far;
    }
}

/// The biggest step between two frames since this one. The tone itself makes 0.0065 at its own speed.
fn step(card: &Card, from: usize) -> f32 {
    card.out[from..].windows(2).map(|two| (two[1][0] - two[0][0]).abs()).fold(0.0, f32::max)
}

#[test]
fn one_turn_is_135_frames_of_a_cd_and_back_is_the_same_place() {
    for ms in [300, 2000, 9000] {
        let mut card = paused_at(20.0);
        turn(&mut card, 1.0, ms);
        card.wait(300);
        assert!((card.place() - 21.8 + STARTS).abs() < 0.0001, "{}", card.place());
        turn(&mut card, -1.0, ms);
        card.wait(300);
        // After a rest, it is the same the other way round.
        assert!((card.place() - 20.0).abs() < 0.0001, "{}", card.place());
        assert_eq!(card.state(), State::Paused);
        assert!(!card.deck.deck(card.now).0.status.hand, "nothing holds the record any more");
    }
}

/// Cue afterwards, at once and later. With quantize it goes to the beat, and held, it plays from there.
#[test]
fn cue_makes_a_point_there() {
    for (quantize, rest) in [(false, 30), (false, 500), (true, 30), (true, 500)] {
        let mut card = paused_at(20.0);
        if quantize {
            card.deck.act(Act::Down(Button::Quantize), card.now);
        }
        turn(&mut card, 0.1, 700);
        card.wait(rest);
        card.tap(Button::Cue);
        card.wait(300);
        let status = card.deck.deck(card.now).0.status;
        let cue = status.cue as f64 / 44_100.0;
        assert!((cue - if quantize { 20.0 } else { 20.18 - STARTS }).abs() < 0.0001, "{quantize} {rest}: {cue}");
        assert_eq!((status.position, status.state), (status.cue as f64, State::Paused));
        // Held, it plays, and then the edge is a nudge.
        card.deck.act(Act::Down(Button::Cue), card.now);
        card.wait(500);
        assert_eq!(card.state(), State::Previewing);
        let (place, now) = (card.place(), card.now);
        turn(&mut card, 1.0, 1000);
        card.wait(100);
        let nudged = card.place() - place - (card.now - now) as f64 / SECOND as f64;
        assert!((nudged - NUDGE).abs() < 0.002, "{nudged}");
        card.deck.act(Act::Up(Button::Cue), card.now);
        turn(&mut card, 0.1, 100);
        card.wait(300);
        assert_eq!((card.place(), card.state()), (cue, State::Paused), "the push that still ran out moves nothing");
    }
}

/// Cue while the edge still turns: the point is where it was heard, and the wheel moves nothing until it has rested.
#[test]
fn cue_in_the_middle_of_a_turn_stays() {
    let mut card = paused_at(20.0);
    turn(&mut card, 0.2, 1000);
    let heard = card.place();
    card.deck.act(Act::Down(Button::Cue), card.now);
    turn(&mut card, 0.2, 1000);
    card.deck.act(Act::Up(Button::Cue), card.now);
    card.wait(300);
    let status = card.deck.deck(card.now).0.status;
    let cue = status.cue as f64 / 44_100.0;
    assert!((cue - heard).abs() < 0.002, "heard at {heard}, the point is at {cue}");
    assert!((card.place() - cue).abs() < 0.012, "{} {cue}", card.place());
    turn(&mut card, 0.1, 100);
    card.wait(200);
    assert!((card.place() - cue - 0.18).abs() < 0.012, "after a rest it counts again: {}", card.place());
}

/// The drawn wheel tells of itself 60 times a second, and the real one 1000 times (rule B12). After the real one, the engine
/// must know that. With the numbers of the real one, the record would stop and jump 60 times a second.
#[test]
fn the_drawn_edge_after_the_real_one_turns_evenly() {
    let mut card = paused_at(20.0);
    card.deck.set_wheel(deck_core::Wheel::JOG);
    turn(&mut card, 0.1, 200);
    card.wait(500);
    let (mut speeds, mut told) = (Vec::new(), card.now);
    for look in 0..60 {
        // One second of music in a second, told each 16 ms.
        let since = (card.now - std::mem::replace(&mut told, card.now)) as f64 / SECOND as f64;
        card.deck.nudge(Edge { plays: 0.0, stands: since }, card.now);
        for _ in 0..4 {
            let (from, now) = (card.place(), card.now);
            card.wait(3);
            if look > 20 {
                speeds.push((card.place() - from) / ((card.now - now) as f64 / SECOND as f64));
            }
        }
    }
    let ends = speeds.iter().fold((f64::MAX, f64::MIN), |(low, high), one| (low.min(*one), high.max(*one)));
    println!("the record turns at {ends:?} times its speed");
    assert!(ends.0 > 0.4 && ends.1 < 1.6, "{ends:?}");
}

/// A record that is thrown back over the start stands there for 1.5 ms before the deck gets it back. If it were let go
/// in its turn, it would go on before the start, and the track would begin after a silence.
#[test]
fn a_throw_over_the_start_begins_the_track_soon() {
    for speed in [2.0, 4.0, 8.0] {
        for late in 0..8 {
            let mut card = paused_at(1.0);
            card.tap(Button::Play);
            card.wait(200 + late * 3);
            let (from, began) = (card.out.len(), card.now);
            card.deck.wheel(0.0, Top::Down, card.now);
            let gone = |now| -speed * TURN * (now - began) as f64 / SECOND as f64;
            let mut top = Top::Holds;
            let mut start = None;
            while start.is_none_or(|start| card.now < start + 300 * MS) {
                card.wait(1);
                card.deck.wheel(gone(card.now), top, card.now);
                if card.now > began + 50 * MS {
                    top = Top::Throws;
                }
                if start.is_none() && card.place() == 0.0 {
                    start = Some(card.now);
                }
            }
            let silent = card.out[from..].iter().filter(|frame| **frame == [0.0; 2]).count();
            // 2 ms of it are on purpose: nothing of the first beat is cut.
            assert!(silent < 8 * 48, "{speed} turns a second, {late}: {:.1} ms of silence", silent as f64 / 48.0);
        }
    }
}

/// The wheel still turns from a throw of the last track, and the sound card breaks. The new card must not take the wheel for
/// a hand on the new track.
#[test]
fn a_load_ends_a_throw_also_for_a_new_card() {
    let mut card = paused_at(20.0);
    card.tap(Button::Play);
    card.wait(200);
    let began = card.now;
    let throw = |card: &mut Card, top, ms| {
        for _ in 0..ms {
            card.wait(1);
            card.deck.wheel(-2.0 * TURN * (card.now - began) as f64 / SECOND as f64, top, card.now);
        }
    };
    card.deck.wheel(0.0, Top::Down, card.now);
    throw(&mut card, Top::Holds, 60);
    throw(&mut card, Top::Throws, 60);
    card.load(tone(30));
    throw(&mut card, Top::Throws, 60);
    assert_eq!((card.place(), card.state()), (0.0, State::Paused));
    card.breaks(10);
    throw(&mut card, Top::Throws, 300);
    let status = card.deck.deck(card.now).0.status;
    assert_eq!((status.position, status.state, status.hand), (0.0, State::Paused, false));
}

/// Play while the edge turns: from there on it is a nudge. No jump, and no click.
#[test]
fn play_makes_a_nudge_of_it() {
    for turns in [-1.0, -0.2, 0.0, 0.05, 0.5, 1.5] {
        let mut card = paused_at(20.0);
        turn(&mut card, turns, 1000);
        let (place, now, from) = (card.place(), card.now, card.out.len() - 200);
        card.deck.act(Act::Down(Button::Play), card.now);
        turn(&mut card, turns, 1000);
        card.wait(200);
        assert_eq!(card.state(), State::Playing);
        let far = card.place() - place - (card.now - now) as f64 / SECOND as f64 - turns * NUDGE;
        // The hand is heard a little later than it is, and it runs out in 20 ms.
        assert!(far.abs() < 0.015 + turns.abs() * 0.03, "{turns}: {far} s beside");
        assert!(step(&card, from) < 0.02, "{turns}: a click of {}", step(&card, from));
    }
}

/// Pause while the edge still runs out from a nudge: the deck stays where it stopped. After a rest, the edge moves it.
#[test]
fn a_nudge_that_runs_out_doesnt_move_a_deck_that_stopped() {
    for turns in [-1.0, 1.0] {
        let mut card = paused_at(20.0);
        card.tap(Button::Play);
        turn(&mut card, turns, 1000);
        card.deck.act(Act::Down(Button::Play), card.now);
        card.wait(30);
        let place = card.place();
        turn(&mut card, turns, 1500);
        card.wait(200);
        assert_eq!((card.place(), card.state()), (place, State::Paused));
        turn(&mut card, turns, 500);
        card.wait(200);
        assert!((card.place() - place - turns * (TURN - STARTS)).abs() < 0.0001, "{place} {}", card.place());
        // Another way round is a push of its own, also without a rest.
        card.tap(Button::Play);
        turn(&mut card, turns, 1000);
        card.deck.act(Act::Down(Button::Play), card.now);
        card.wait(30);
        let place = card.place();
        turn(&mut card, -turns, 500);
        card.wait(200);
        assert!((card.place() - place + turns * TURN).abs() < 0.03, "{place} {}", card.place());
    }
}

/// It stays between the first and the last frame, and comes back from there at once. Never past what was read.
#[test]
fn it_stays_inside_the_track() {
    let mut card = paused_at(2.0);
    turn(&mut card, -3.0, 1000);
    card.wait(50);
    assert_eq!(card.place(), 0.0);
    turn(&mut card, 0.5, 500);
    card.wait(300);
    assert!((card.place() - 0.9).abs() < 0.0001, "{}", card.place());
    let mut card = paused_at(59.0);
    turn(&mut card, 3.0, 1000);
    card.wait(50);
    assert_eq!(card.place(), 60.0);
    turn(&mut card, -0.5, 500);
    card.wait(300);
    assert!((card.place() - 59.1).abs() < 0.0001, "{}", card.place());
    // Ten seconds of a minute are there.
    let (mut writer, track) = Track::new(44_100, None);
    (0..10 * 44_100 / CHUNK).for_each(|_| writer.push(&[[0.1; 2]; CHUNK]).expect("room"));
    let read = track.decoded() as f64 / 44_100.0;
    let mut card = Card::new(48_000, 64);
    card.load(track);
    card.wait(200);
    turn(&mut card, 9.0, 1000);
    card.wait(300);
    assert!(card.place() < read && card.place() > read - 0.3, "{} of {read}", card.place());
}

/// A loop stays on as long as the deck is before its end, as with a hand on top. Slip stays on, and Play starts here.
#[test]
fn a_loop_and_slip() {
    let mut card = paused_at(20.0);
    card.deck.act(Act::LoopSize(4.0), card.now);
    card.wait(100);
    turn(&mut card, 0.5, 500);
    card.wait(300);
    let looping = |card: &Card| card.deck.deck(card.now).0.status.looping.map(|on| (on.start, on.end()));
    assert_eq!(looping(&card), Some((882_000, 970_200.0)));
    assert!((card.place() - 20.9 + STARTS).abs() < 0.0001);
    turn(&mut card, 1.0, 500);
    card.wait(300);
    assert_eq!(looping(&card), None);

    let mut card = paused_at(20.0);
    card.deck.act(Act::Down(Button::Slip), card.now);
    card.tap(Button::Play);
    card.wait(2000);
    card.tap(Button::Play);
    card.wait(3000);
    let place = card.place();
    turn(&mut card, -0.5, 500);
    card.wait(300);
    card.deck.act(Act::Down(Button::Play), card.now);
    card.wait(1000);
    assert!((card.place() - place + 0.9 - 1.0).abs() < 0.03, "{place} {}", card.place());
    assert!(card.deck.deck(card.now).0.status.slip);
}

/// A hand comes on top in the middle of a turn, and lets go again.
#[test]
fn a_hand_on_top_takes_the_record() {
    let mut card = paused_at(20.0);
    turn(&mut card, 0.5, 500);
    card.deck.wheel(0.0, Top::Down, card.now);
    for n in 1..=100 {
        card.wait(2);
        card.deck.wheel(f64::from(n) * 0.005, Top::Holds, card.now);
    }
    card.wait(100);
    card.deck.wheel(0.5, Top::Up, card.now);
    card.wait(300);
    // The edge was still moving when it was taken, and runs out in 20 ms.
    assert!((card.place() - 21.4).abs() < 0.03, "{}", card.place());
    let place = card.place();
    turn(&mut card, 0.1, 100);
    card.wait(300);
    assert!((card.place() - place - 0.18 + STARTS).abs() < 0.0001, "{place} {}", card.place());
}

/// A song is on its way (D4): the edge does nothing to the old one, and the new one lands on its first frame, also when the
/// wheel still turns.
#[test]
fn a_track_that_comes_lands_on_its_first_frame() {
    for waits in [false, true] {
        let mut card = paused_at(20.0);
        turn(&mut card, 0.1, 100);
        if waits {
            card.deck.coming(Some(card.now));
            card.wait(30);
            let place = card.place();
            turn(&mut card, 0.5, 500);
            assert!((card.place() - place).abs() < 0.0001);
        }
        card.load(tone(30));
        turn(&mut card, 0.5, 500);
        card.wait(200);
        assert_eq!((card.place(), card.state()), (0.0, State::Paused), "{waits}");
        turn(&mut card, 0.5, 500);
        card.wait(200);
        assert!((card.place() - 0.9 + STARTS).abs() < 0.0001, "{}", card.place());
    }
}

/// Nobody touches the wheel, and its sensor trembles. One frame beside the cue point, a held Cue would play nothing.
#[test]
fn a_wheel_that_trembles_moves_nothing() {
    let mut card = paused_at(20.0);
    card.tap(Button::Cue);
    card.wait(200);
    let mut was = 0.0;
    for n in 0..4000_u32 {
        card.wait(if n % 50 == 0 { 100 } else { 1 });
        // Up to 8 steps of 16,384 to each side of where it stands.
        let place = (f64::from(n * 7919 % 17) - 8.0) / 16_384.0;
        card.deck.wheel_nudge(Edge { plays: (place - was) * NUDGE, stands: (place - was) * TURN }, card.now);
        was = place;
    }
    assert_eq!(card.place(), 20.0);
    card.deck.act(Act::Down(Button::Cue), card.now);
    card.wait(200);
    assert_eq!(card.state(), State::Previewing);
}

/// The wheel that the window draws, with a finger on its rim, and with a scroll over it.
#[test]
fn the_drawn_wheel_does_the_same() {
    // Its middle, and how far from there a finger is on the rim.
    let (x, y, far) = (103.6, 884.0, 60.0);
    let mut robot = Robot::start(&["--songs", "5", "--scale", "0.1", "--body"]);
    robot.all(&["wait 200", "tap browse", "wait 400", "tap knob", "wait 1500", "tap play", "wait 1000", "tap play"]);
    robot.wait(400);
    let before = robot.deck();
    assert_eq!(before.text("/deck/state"), "paused");
    // A quarter of a turn, clockwise.
    robot.say(&format!("touch down {x} {}", y - far));
    for n in 1..=30 {
        let angle = std::f64::consts::FRAC_PI_2 * f64::from(n) / 30.0;
        robot.say(&format!("touch move {:.2} {:.2}", x + far * angle.sin(), y - far * angle.cos()));
        robot.wait(16);
    }
    robot.say(&format!("touch up {} {y}", x + far));
    robot.wait(300);
    let turned = robot.deck();
    let moved = turned.place() - before.place();
    assert!((moved - TURN / 4.0 + STARTS).abs() < 0.003, "{moved}");
    // 700 steps of a scroll are a turn.
    for _ in 0..10 {
        robot.say(&format!("scroll {x} {y} -35"));
        robot.wait(16);
    }
    robot.wait(300);
    let back = robot.deck();
    let moved = back.place() - turned.place();
    assert!((moved + TURN / 2.0 - STARTS).abs() < 0.003, "{moved}");
    assert_eq!((back.text("/deck/state"), back.yes("/deck/hand")), ("paused", false));
}
