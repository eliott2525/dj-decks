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
    paused(place, 64)
}

/// With blocks of this size, in the middle of the minute.
fn paused_with(block: usize) -> Card {
    paused(30.0, block)
}

fn paused(place: f64, block: usize) -> Card {
    let mut card = Card::new(48_000, block);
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
    assert_eq!(card.place(), cue);
    turn(&mut card, 0.1, 100);
    card.wait(200);
    assert!((card.place() - cue - 0.18 + STARTS).abs() < 0.0001, "after a rest it counts again: {}", card.place());
}

/// When a press is made: with the last report of the edge, or before or after it. The board waits up to 5 ms before it
/// believes a finger, and the wheel goes on telling.
const BESIDE: [i64; 6] = [-5000, -1000, 0, 20, 300, 1000];

/// The edge turns at `speed` seconds of the track in a second, and `act` comes in the middle of it, this many microseconds
/// beside a report. Each report has its own time, also when blocks are long. Gives the deck back when all is at rest, and
/// where it was heard when the finger pressed.
fn pressed_in_a_turn(mut card: Card, drawn: bool, speed: f64, act: Act, beside: i64) -> (Card, f64) {
    let every = if drawn { 16 } else { 1 };
    let (mut heard, began) = (0.0, card.now);
    for n in 1..=400 / every {
        let now = began + n * every * MS;
        while card.now < now {
            card.wait(1);
        }
        let gone = speed * every as f64 / 1000.0;
        let edge = Edge { plays: gone * NUDGE / TURN, stands: gone };
        match drawn {
            true => card.deck.nudge(edge, now),
            false => card.deck.wheel_nudge(edge, now),
        }
        if n == 200 / every {
            heard = card.place();
            card.deck.act(act, now.saturating_add_signed(beside * 1000));
        }
    }
    if act == Act::Down(Button::Cue) {
        card.deck.act(Act::Up(Button::Cue), card.now);
    }
    card.wait(300);
    (card, heard)
}

/// What is wrong with each kind of press in the middle of a turn, with this wheel and blocks of this size.
fn presses_in_a_turn(drawn: bool, block: usize) -> Vec<String> {
    let mut wrong = Vec::new();
    let cases = [-1.5, 0.2].into_iter().flat_map(|speed| BESIDE.map(|beside| (speed, beside)));
    for (speed, beside, slip) in cases.flat_map(|(speed, beside)| [(speed, beside, false), (speed, beside, true)]) {
        let run = |act| {
            let mut card = paused_with(block);
            card.deck.set_wheel(if drawn { deck_core::Wheel::default() } else { deck_core::Wheel::JOG });
            if slip {
                card.deck.act(Act::Down(Button::Slip), card.now);
            }
            card.wait(100);
            pressed_in_a_turn(card, drawn, speed, act, beside)
        };
        // A press counts two blocks and 1 ms later than it was made, the hand is heard later than it is, and it runs out in
        // 20 ms (rules 2 and 57 of the engine).
        let late = 0.03 + if drawn { 0.04 } else { 0.0 } + 2.0 * block as f64 / 48_000.0;
        let near = |a: f64, b: f64| (a - b).abs() < late * speed.abs();
        let mut must = |good: bool, what: &str, card: &Card, heard: f64| {
            if !good {
                let status = card.deck.deck(card.now).0.status;
                let how = format!("drawn {drawn}, blocks of {block}, speed {speed}, {beside} us, slip {slip}");
                wrong.push(format!("{what}: {how}: heard at {heard:.4}, now {:.4} {status:?}", card.place()));
            }
        };
        let status = |card: &Card| card.deck.deck(card.now).0.status;

        // Cue: a point, and the deck stands on it. Held, it plays from there.
        let (mut card, heard) = run(Act::Down(Button::Cue));
        let cue = status(&card).cue;
        must(status(&card).position == cue as f64 && near(cue as f64 / 44_100.0, heard), "Cue", &card, heard);
        card.deck.act(Act::Down(Button::Cue), card.now);
        card.wait(200);
        must(card.state() == State::Previewing && status(&card).cue == cue, "Cue held", &card, heard);

        // A jump goes by its beats, from where the edge brought the deck.
        for (act, far) in [(Act::Jump(4.0), 2.0), (Act::Down(Button::JumpBack), -2.0)] {
            let (card, heard) = run(act);
            must(near(card.place(), heard + far) && card.state() == State::Paused, "a jump", &card, heard);
        }
        let (card, heard) = run(Act::Place(0.75));
        must(near(card.place(), 45.0), "a finger on the whole track", &card, heard);

        // Play starts there, also with slip: it doesn't go back to where the edge began.
        let (card, heard) = run(Act::Down(Button::Play));
        let far = (card.place() - heard - 0.5).abs();
        must(card.state() == State::Playing && far < late * (1.0 + speed.abs()), "Play", &card, heard);

        // The start of a loop, and a whole one.
        let (card, heard) = run(Act::Down(Button::LoopIn));
        let mark = status(&card).mark.map_or(0.0, |mark| mark as f64 / 44_100.0);
        must(near(mark, heard) && !status(&card).hand, "Loop in", &card, heard);
        let (card, heard) = run(Act::LoopSize(4.0));
        let (start, long) = status(&card).looping.map_or((0.0, 0.0), |on| (on.start as f64 / 44_100.0, on.length));
        must(near(start, heard) && (long - 88_200.0).abs() < 0.001, "a loop", &card, heard);
    }
    wrong
}

/// Each press while the edge turns does what it does on a deck that stands still, with both wheels and with small and large
/// blocks. After it, the edge moves nothing until it has rested, except under Play, where it is a nudge.
#[test]
fn every_press_counts_while_the_edge_turns() {
    let all = [(false, 64), (false, 1024), (true, 64), (true, 1024)];
    let wrong: Vec<_> = std::thread::scope(|scope| {
        let threads = all.map(|(drawn, block)| scope.spawn(move || presses_in_a_turn(drawn, block)));
        threads.into_iter().flat_map(|thread| thread.join().expect("no panic")).collect()
    });
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// The same with the buttons of the board, which waits before it believes them. A held Cue then plays from the new point.
#[test]
fn buttons_of_the_board_while_the_edge_turns() {
    let mut robot = Robot::start(&["--songs", "50", "--scale", "0.1"]);
    robot.all(&["wait 100", "board plug", "wait 150", "tap browse", "wait 400", "board tap knob", "wait 400"]);
    robot.all(&["tap quantize", "board tap play", "wait 9000", "board tap play", "wait 500"]);
    let (mut beside, mut silent, mut lost) = (Vec::new(), 0, 0);
    for speed in ["0.2", "-0.2", "0.5", "-0.5"] {
        for ms in 300..320 {
            robot.all(&[&format!("board wheel {speed}"), &format!("wait {ms}"), "board down cue", "wait 60"]);
            robot.all(&["board up cue", "wait 20", "board wheel 0", "wait 400"]);
            let deck = robot.deck();
            assert_eq!(deck.text("/deck/state"), "paused");
            let far = deck.place() - deck.number("/deck/cue");
            if far != 0.0 {
                beside.push(far);
            }
            robot.all(&["board down cue", "wait 200"]);
            silent += usize::from(robot.deck().text("/deck/state") != "previewing");
            robot.all(&["board up cue", "wait 300", &format!("board wheel {speed}"), &format!("wait {ms}")]);
            let before = robot.deck().place();
            robot.say(if ms % 2 == 0 { "board tap jump-ahead" } else { "board tap jump-back" });
            robot.all(&["wait 60", "board wheel 0", "wait 400"]);
            // 4 beats are about 2 seconds.
            lost += usize::from((robot.deck().place() - before).abs() < 1.0);
        }
    }
    assert!(beside.is_empty(), "{} of 80 times beside the cue point: {beside:?}", beside.len());
    assert_eq!((silent, lost), (0, 0), "a held Cue that was silent, and jumps that did nothing, of 80");
}

/// The edge lets go by itself 0.1 second after it stopped. A finger that pressed just before is told up to 5 ms later, and
/// its press counts all the same.
#[test]
fn a_press_just_before_the_edge_comes_to_rest_is_not_lost() {
    let mut wrong = Vec::new();
    for (told, after) in [0, 3000, 5000].into_iter().flat_map(|told| (90..=106).map(move |after| (told, after))) {
        let run = |act| {
            let mut card = paused_with(64);
            card.deck.set_wheel(deck_core::Wheel::JOG);
            turn(&mut card, 0.1, 200);
            let finger = card.now + after * MS;
            card.wait(after);
            let before = card.place();
            while card.now < finger + told * 1000 {
                card.wait(1);
            }
            card.deck.act(act, finger);
            card.wait(300);
            (card, before)
        };
        let mut must = |good: bool, what: &str, card: &Card| {
            if !good {
                wrong
                    .push(format!("{what}: {after} ms after the edge stopped, told {told} us later: {}", card.place()));
            }
        };
        for (act, far) in [(Act::Jump(4.0), 2.0), (Act::Down(Button::JumpBack), -2.0)] {
            let (card, before) = run(act);
            must((card.place() - before - far).abs() < 0.0001, "a jump", &card);
        }
        let (card, _) = run(Act::Place(0.75));
        must((card.place() - 45.0).abs() < 0.0001, "a finger on the whole track", &card);
        let (card, before) = run(Act::Down(Button::Cue));
        let cue = card.deck.deck(card.now).0.status.cue as f64 / 44_100.0;
        must(card.place() == cue && (cue - before).abs() < 0.0001, "Cue", &card);
        let (card, _) = run(Act::Down(Button::Play));
        must(card.state() == State::Playing, "Play", &card);
        let (card, _) = run(Act::LoopSize(4.0));
        must(card.deck.deck(card.now).0.status.looping.is_some(), "a loop", &card);
    }
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// A turn without a rest on a song that is still being read: 4 seconds are there when it begins, and a minute soon after.
#[test]
fn a_long_turn_goes_on_into_what_was_read_since() {
    let mut card = Card::new(48_000, 64);
    let (mut writer, track) = Track::new(44_100, Some(60 * 44_100));
    writer.push(&vec![[0.1; 2]; 4 * 44_100]).expect("room");
    card.load(track);
    card.wait(300);
    turn(&mut card, 0.5, 200);
    writer.push(&vec![[0.1; 2]; 56 * 44_100]).expect("room");
    writer.finish();
    turn(&mut card, 5.0, 4000);
    card.wait(300);
    assert!((card.place() - 5.5 * TURN + STARTS).abs() < 0.0001, "{}", card.place());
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

/// Cue ends a throw also when it comes right after the finger left the wheel. The board waits 3 ms before it believes that,
/// and until then the hand is still on (rule B5).
#[test]
fn cue_right_after_a_throw_goes_to_the_cue_point() {
    for ms in 3..=16 {
        let mut robot = Robot::start(&["--songs", "50", "--scale", "0.1"]);
        robot.all(&["wait 100", "board plug", "wait 150", "tap browse", "wait 400", "board tap knob", "wait 200"]);
        robot.all(&["board tap play", "wait 5000", "board down hand", "wait 100", "board wheel -3 20", "wait 50"]);
        robot.all(&["board up hand", &format!("wait {ms}"), "board tap cue", "wait 300"]);
        let deck = robot.deck();
        let seen = (deck.text("/deck/state"), deck.place(), deck.number("/deck/cue"), deck.yes("/deck/hand"));
        assert_eq!(seen, ("paused", 0.0, 0.0, false), "{ms} ms after the throw");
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

/// Slip and quantize are switches, so the edge goes on under them. Play then starts where the edge put the track, and Cue
/// goes to the beat.
#[test]
fn a_switch_in_the_middle_of_a_turn_leaves_the_edge_alone() {
    for (was, presses) in [(false, 1), (true, 1), (true, 2), (false, 2)] {
        for rest in [0, 300] {
            let mut card = paused_at(20.0);
            if was {
                card.deck.act(Act::Down(Button::Slip), card.now);
                card.wait(100);
            }
            turn(&mut card, 0.5, 500);
            for _ in 0..presses {
                card.deck.act(Act::Down(Button::Slip), card.now);
                turn(&mut card, 0.25, 250);
            }
            card.wait(rest);
            let (place, now) = (card.place(), card.now);
            let all = 20.0 + (0.5 + 0.25 * f64::from(presses)) * TURN - STARTS;
            assert!((place - all).abs() < if rest == 0 { 0.03 } else { 0.0001 }, "{was} {presses}: {place}");
            card.deck.act(Act::Down(Button::Play), card.now);
            card.wait(1000);
            let far = card.place() - place - (card.now - now) as f64 / SECOND as f64;
            assert!(card.state() == State::Playing && far.abs() < 0.03, "slip {was}, {presses}, {rest}: {far}");
        }
    }
    let mut card = paused_at(20.0);
    turn(&mut card, 0.1, 200);
    card.deck.act(Act::Down(Button::Quantize), card.now);
    turn(&mut card, 0.1, 200);
    card.tap(Button::Cue);
    card.wait(300);
    let status = card.deck.deck(card.now).0.status;
    assert_eq!((status.cue, status.position), (20 * 44_100 + 22_050, 20.5 * 44_100.0));
}
