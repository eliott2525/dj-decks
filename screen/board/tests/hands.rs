//! Pretended hands on a pretended board: its real rules, its real messages, the real `Reader`, and what the player does.
use board_message::{Button as Key, Reader};
use board_tapes::{Line, Stage, Tape, play};
use deck_board::{Does, Feel, Moves};
use deck_controls::Button;

const MS: u64 = 1000;
const TURN: f64 = 16_384.0;

/// Steps a second for a wheel at this many normal speeds.
fn speed(normal: f64) -> i32 {
    (normal / 1.8 * TURN).round() as i32
}

/// What the player does, with the time that each was made, for a deck with this speed of its own.
fn does(lines: &[(u64, Line)], deck: f64) -> Vec<(u64, Does)> {
    let (mut moves, mut reader, mut out) = (Moves::new(Feel::default()), Reader::new(), Vec::new());
    let mut news = Vec::new();
    play(lines, &mut reader, &mut |now, one| news.push((now, one)));
    let end = lines.last().expect("a line").0;
    let mut tick = 0;
    for (now, one) in news {
        // Between two news, the player looks every 10 ms.
        while tick + 10 * MS < now {
            tick += 10 * MS;
            moves.tick(tick, || deck, &mut |does, at| out.push((at, does)));
        }
        moves.news(&one, now, || deck, &mut |does, at| out.push((at, does)));
    }
    while tick < end {
        tick += 10 * MS;
        moves.tick(tick, || deck, &mut |does, at| out.push((at, does)));
    }
    assert!(out.windows(2).all(|two| two[0].0 <= two[1].0 || !is_wheel(&two[1].1)), "the wheel goes back in time");
    out
}

fn is_wheel(does: &Does) -> bool {
    matches!(does, Does::Hand { .. } | Does::Nudge(_))
}

/// A board with a wheel. Time begins at 100 ms, when the player knows the board.
fn stage() -> Stage {
    let mut stage = Stage::new(7);
    stage.wheel(true, 0);
    stage
}

fn run(mut stage: Stage, until: u64, deck: f64) -> Vec<(u64, Does)> {
    stage.run(until * MS);
    does(&stage.finish("", "").lines, deck)
}

fn touches(all: &[(u64, Does)]) -> Vec<(u64, bool)> {
    all.iter()
        .filter_map(|(at, does)| match does {
            Does::Hand { first: true, .. } => Some((*at, true)),
            Does::Hand { on: false, .. } => Some((*at, false)),
            _ => None,
        })
        .collect()
}

/// How far the record went in the last touch.
fn gone(all: &[(u64, Does)]) -> f64 {
    all.iter().rev().find_map(|(_, does)| if let Does::Hand { gone, .. } = does { Some(*gone) } else { None }).unwrap()
}

fn nudged(all: &[(u64, Does)]) -> f64 {
    all.iter().map(|(_, does)| if let Does::Nudge(by) = does { *by } else { 0.0 }).sum()
}

fn near(a: u64, b: u64, by: u64) -> bool {
    a.abs_diff(b) <= by * MS
}

#[test]
fn each_button_of_the_board_is_the_button_of_the_player_with_the_same_name() {
    for key in Key::ALL {
        assert_eq!(deck_board::button(key).map(Button::name), (key != Key::Hand).then(|| key.name()));
    }
    let mut stage = stage();
    for (n, key) in Stage::keys().into_iter().enumerate() {
        stage.press(key, (100 + 50 * n as u64) * MS, 20 * MS);
    }
    let all: Vec<_> = run(stage, 700, 0.0).into_iter().filter(|(_, does)| matches!(does, Does::Button(..))).collect();
    assert_eq!(all.len(), 2 * Stage::keys().len());
    for (n, key) in Stage::keys().into_iter().enumerate() {
        let button = deck_board::button(key).unwrap();
        let made = (100 + 50 * n as u64) * MS;
        assert_eq!((all[2 * n].1, all[2 * n + 1].1), (Does::Button(button, true), Does::Button(button, false)));
        // The time is that of the finger, to a millisecond, and never the time of the message.
        assert!(near(all[2 * n].0, made, 1) && near(all[2 * n + 1].0, made + 20 * MS, 1), "{:?}", all[2 * n]);
    }
}

#[test]
fn the_knob_gives_its_clicks_and_the_slider_its_tempo() {
    let mut stage = stage();
    stage.browse(5, 100 * MS, 20 * MS);
    stage.browse(-3, 300 * MS, 20 * MS);
    stage.slide([4095; 2], 450 * MS);
    stage.slide([0; 2], 500 * MS);
    let all = run(stage, 600, 0.0);
    let clicks: Vec<i32> =
        all.iter().filter_map(|(_, does)| if let Does::Turn(clicks) = does { Some(*clicks) } else { None }).collect();
    assert_eq!(clicks, [1, 1, 1, 1, 1, -1, -1, -1]);
    let tempo: Vec<f64> =
        all.iter().filter_map(|(_, does)| if let Does::Tempo(to) = does { Some(*to) } else { None }).collect();
    // The board first says where the slider stands: in the middle.
    assert_eq!(tempo[0], 0.0);
    assert_eq!(tempo.iter().copied().fold(0.0, f64::max), 0.1);
    assert_eq!(*tempo.last().unwrap(), -0.1);
}

#[test]
fn a_wheel_that_nobody_touches_says_nothing() {
    let all = run(stage(), 3000, 1.0);
    assert!(!all.iter().any(|(_, does)| is_wheel(does)), "{all:?}");
    // And a hand that lies still on it only holds the record.
    let mut stage = stage();
    stage.contact(Key::Hand, true, 100 * MS, 0);
    stage.contact(Key::Hand, false, 2000 * MS, 0);
    let all: Vec<_> = run(stage, 2500, 1.0).into_iter().filter(|(_, does)| is_wheel(does)).collect();
    assert_eq!(touches(&all).len(), 2);
    assert!(all.len() <= 4 && gone(&all).abs() < 0.001, "{all:?}");
}

#[test]
fn the_edge_nudges_by_the_way_and_not_by_the_speed() {
    for (turns_a_second, ms) in [(1.0, 250), (0.25, 1000), (-0.5, 500)] {
        let mut stage = stage();
        stage.spin((turns_a_second * TURN) as i32, 100 * MS);
        stage.spin(0, (100 + ms) * MS);
        let all = run(stage, 1500, 1.0);
        assert!(touches(&all).is_empty());
        // As decided: a quarter turn is 22 ms. The noise of the sensor takes at most a tenth of a millisecond of it.
        let wanted = 0.0225 * f64::signum(turns_a_second);
        assert!((nudged(&all) - wanted).abs() < 0.0001, "{} for {turns_a_second}", nudged(&all));
    }
}

#[test]
fn a_hand_on_top_moves_the_record_with_the_wheel() {
    let mut stage = stage();
    stage.contact(Key::Hand, true, 100 * MS, 0);
    stage.spin(speed(-3.0), 200 * MS);
    stage.spin(0, 400 * MS);
    stage.contact(Key::Hand, false, 600 * MS, 0);
    let all = run(stage, 1000, 1.0);
    let touches = touches(&all);
    assert_eq!(touches.len(), 2);
    assert!(near(touches[0].0, 100 * MS, 1) && near(touches[1].0, 600 * MS, 1), "{touches:?}");
    // 0.2 s at three times the normal speed, backwards.
    assert!((gone(&all) + 0.6).abs() < 0.002, "{}", gone(&all));
    assert_eq!(nudged(&all), 0.0);
    // There is a report each millisecond while it moves.
    let reports = all.iter().filter(|(at, does)| (200 * MS..400 * MS).contains(at) && is_wheel(does)).count();
    assert!(reports >= 195, "{reports}");
}

/// The hand throws the wheel at this speed, and the brake stops it in a straight line.
fn thrown(at: f64, stops_in: u64, deck: f64) -> Vec<(u64, Does)> {
    let mut stage = stage();
    stage.contact(Key::Hand, true, 100 * MS, 0);
    stage.spin(speed(at), 200 * MS);
    stage.contact(Key::Hand, false, 300 * MS, 0);
    for step in 0..stops_in {
        stage.spin(speed(at * (1.0 - step as f64 / stops_in as f64)), (300 + step) * MS);
    }
    stage.spin(0, (300 + stops_in) * MS);
    run(stage, 1500, deck)
}

#[test]
fn a_throw_goes_on_until_the_wheel_is_as_slow_as_the_deck() {
    // Speed of the throw, that of the deck, and the speed at which the record is with the deck again.
    for (at, deck, ends) in [(6.0, 1.0, 1.0), (6.0, 0.0, 0.0), (-6.0, 1.0, 0.0), (-6.0, 0.0, 0.0), (4.0, 1.04, 1.04)] {
        let all = thrown(at, 300, deck);
        let touches = touches(&all);
        assert_eq!(touches.len(), 2, "{at} on {deck}");
        let over = 300.0 + 300.0 * (at - ends) / at;
        let was = touches[1].0 as f64 / 1000.0;
        assert!((was - over).abs() < 25.0, "{at} on {deck}: it ends at {was} ms and not at {over}");
        // The whole way: 0.1 s in the hand, and what the wheel did after it. Its rest is no nudge.
        let left = at * 0.1 + (at + ends) / 2.0 * (over - 300.0) / 1000.0;
        assert!((gone(&all) - left).abs() < 0.03, "{at} on {deck}: {} and not {left}", gone(&all));
        assert!(nudged(&all).abs() < 0.0002, "{at} on {deck}: {}", nudged(&all));
    }
}

#[test]
fn a_wheel_that_runs_out_after_a_slow_release_is_no_nudge() {
    // The hand goes along with the music and lets go. The wheel stops by itself, and the beat stays where it is.
    for at in [1.0, -0.8, 1.4] {
        let all = thrown(at, 300, 1.0);
        let touches = touches(&all);
        // The board waits 3 ms before it believes a release, and the wheel has reported meanwhile.
        assert!(near(touches[1].0, 300 * MS, 4), "{at}: {touches:?}");
        assert!(nudged(&all).abs() < 0.0002, "{at}: {}", nudged(&all));
    }
}

#[test]
fn a_push_while_the_wheel_runs_out_is_a_nudge_again() {
    for push in [2.0, -1.0] {
        let mut stage = stage();
        stage.contact(Key::Hand, true, 100 * MS, 0);
        stage.spin(speed(1.0), 200 * MS);
        stage.contact(Key::Hand, false, 300 * MS, 0);
        stage.spin(speed(0.6), 350 * MS);
        stage.spin(speed(push), 400 * MS);
        stage.spin(0, 600 * MS);
        let all = run(stage, 1000, 1.0);
        // 0.2 s of the push, less what it takes to notice it.
        let whole = push * 0.2 / 20.0;
        let part = nudged(&all) / whole;
        assert!((0.85..=1.01).contains(&part), "{push}: {part} of it");
    }
}

#[test]
fn a_hand_on_a_thrown_wheel_catches_the_record() {
    let mut stage = stage();
    stage.contact(Key::Hand, true, 100 * MS, 0);
    stage.spin(speed(-6.0), 200 * MS);
    stage.contact(Key::Hand, false, 300 * MS, 0);
    stage.contact(Key::Hand, true, 400 * MS, 0);
    stage.spin(0, 400 * MS);
    stage.contact(Key::Hand, false, 600 * MS, 0);
    let all = run(stage, 900, 1.0);
    let firsts: Vec<u64> = touches(&all).into_iter().filter(|(_, first)| *first).map(|(at, _)| at).collect();
    assert!(firsts.len() == 2 && near(firsts[1], 400 * MS, 1), "{firsts:?}");
    assert!(near(touches(&all).last().unwrap().0, 600 * MS, 1));
    assert!(gone(&all).abs() < 0.01, "the second touch counts from where it came down: {}", gone(&all));
}

#[test]
fn the_cable_and_the_sensor_let_go_of_everything() {
    // While a hand holds the record, and while a throw goes on.
    for thrown in [false, true] {
        for cable in [true, false] {
            let mut stage = stage();
            stage.contact(Key::Hand, true, 100 * MS, 0);
            stage.contact(Key::Cue, true, 150 * MS, 0);
            stage.spin(speed(-6.0), 200 * MS);
            if thrown {
                stage.contact(Key::Hand, false, 250 * MS, 0);
            }
            if cable {
                stage.unplug(300 * MS);
                stage.hang(300 * MS);
            } else {
                stage.wheel(false, 300 * MS);
            }
            let all = run(stage, 900, 1.0);
            let last = *touches(&all).last().unwrap();
            assert!(!last.1 && near(last.0, 300 * MS, 7), "thrown {thrown}, cable {cable}: {last:?}");
            let cue: Vec<_> = all.iter().filter(|(_, does)| matches!(does, Does::Button(Button::Cue, _))).collect();
            if cable {
                assert!(cue.len() == 2 && near(cue[1].0, 300 * MS, 1), "{cue:?}");
            } else {
                assert_eq!(cue.len(), 1, "the finger is still on Cue");
            }
            assert_eq!(nudged(&all), 0.0);
        }
    }
}

/// Random hands for minutes: each touch ends, nothing goes back in time, and the record never jumps.
#[test]
fn random_hands_on_the_wheel() {
    for seed in 1..=20 {
        let mut stage = Stage::new(seed);
        stage.wheel(true, 0);
        let (mut at, mut hand) = (100 * MS, false);
        while at < 20_000 * MS {
            match stage.dice().from(0, 9) {
                0..=3 => {
                    let to = stage.dice().from(0, 16_000) as f64 / 1000.0 - 8.0;
                    stage.spin(speed(to), at);
                }
                4..=5 => stage.spin(0, at),
                6..=8 => {
                    hand = !hand;
                    stage.contact(Key::Hand, hand, at, 0);
                }
                _ => {
                    stage.unplug(at);
                    let back = at + stage.dice().from(5, 300) * MS;
                    stage.plug(back);
                    at = back;
                }
            }
            at += stage.dice().from(20, 400) * MS;
        }
        if hand {
            stage.contact(Key::Hand, false, at, 0);
        }
        stage.spin(0, at);
        stage.run(at + 1000 * MS);
        let deck = if seed % 2 == 0 { 1.0 } else { 0.0 };
        let all = does(&stage.finish("", "").lines, deck);
        let (mut on, mut last) = (false, 0.0);
        for (_, does) in &all {
            match *does {
                Does::Hand { gone, first, on: held } => {
                    assert!(on || first, "seed {seed}: a report without a hand");
                    if first {
                        assert_eq!(gone, 0.0);
                    } else {
                        // At 8 times the normal speed, 1 ms is 8 ms of music. Messages are up to 10 ms apart.
                        assert!((gone - last).abs() < 0.1, "seed {seed}: it jumps from {last} to {gone}");
                    }
                    (on, last) = (held, gone);
                }
                Does::Nudge(_) => assert!(!on, "seed {seed}: a nudge under the hand"),
                _ => {}
            }
        }
        assert!(!on, "seed {seed}: the hand is still on");
    }
}

#[test]
fn the_recordings_of_the_board_can_be_played() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../board/recordings");
    let mut many = 0;
    for file in std::fs::read_dir(folder).expect("the recordings").flatten() {
        if file.path().extension().is_some_and(|end| end == "tape") {
            let tape = Tape::read(&std::fs::read_to_string(file.path()).expect("a tape")).expect("a tape");
            let all = does(&tape.lines, 0.0);
            let (mut down, mut hand) = (Vec::new(), false);
            for (_, does) in &all {
                match *does {
                    Does::Button(button, true) => down.push(button),
                    Does::Button(button, false) => {
                        let at = down.iter().position(|held| *held == button);
                        down.remove(at.expect("it went down before"));
                    }
                    Does::Hand { on, .. } => hand = on,
                    _ => {}
                }
            }
            assert!(down.is_empty() && !hand, "{:?} leaves something down", file.path());
            many += 1;
        }
    }
    assert_eq!(many, 16);
}
