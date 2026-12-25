//! The filter, the echo and the reverb, from the message of the page to the output. How they sound is tested in `mixer/`.
//! Here: each knob reaches its own control, the echo is in time with the right deck, and nothing goes on by itself.
use super::attack::{Dice, block, seeds, sine};
use super::*;

/// A single loud number at half a second.
fn click(i: usize) -> i16 {
    if i == RATE / 2 { i16::MAX } else { 0 }
}

/// How loud one frequency is, in dB.
fn level(sound: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, n) in sound.iter().enumerate() {
        let (sin, cos) = (i as f64 * hz * std::f64::consts::TAU / RATE as f64).sin_cos();
        // A window that begins and ends at 0, so that one note is not measured in the place of another.
        let window = 1.0 - (i as f64 / sound.len() as f64 * std::f64::consts::TAU).cos();
        (re, im) = (re + f64::from(*n) * window * cos, im + f64::from(*n) * window * sin);
    }
    20.0 * ((re * re + im * im).sqrt() * 2.0 / sound.len() as f64).max(1e-9).log10()
}

/// The seconds between the click itself and its first echo.
fn first_echo(sound: &[f32]) -> f64 {
    let top = |from: usize, to: usize| {
        (from..to.min(sound.len())).max_by(|a, b| sound[*a].abs().total_cmp(&sound[*b].abs())).unwrap()
    };
    let itself = top(0, sound.len());
    let echo = top(itself + RATE / 50, sound.len());
    assert!(sound[echo].abs() > 0.1, "no echo: {}", sound[echo]);
    (echo - itself) as f64 / RATE as f64
}

fn tempo(t: &mut Trial) -> f64 {
    (t.desk.state()["controls"]["echoTempo"].as_f64().unwrap() * 100.0).round() / 100.0
}

#[test]
fn g1_each_knob_moves_its_own_control_and_no_other() {
    for (name, both, sent, got) in [
        ("filter", true, -0.25, -0.25),
        ("filter", true, 7.0, 1.0),
        ("echo", true, 1.0, 1.0),
        ("echo", true, 0.2, 0.0),
        ("reverb", true, 0.9, 1.0),
        ("reverb", true, -1.0, 0.0),
        ("echoAmount", false, 0.75, 0.75),
        ("echoBeats", false, 0.0, 0.0625),
        ("echoBeats", false, 9.0, 4.0),
        ("reverbAmount", false, 0.25, 0.25),
        ("reverbLength", false, 1.5, 1.0),
    ] {
        for deck in 0..if both { 2 } else { 1 } {
            let mut t = Trial::new(&[SPEAKERS]);
            let mut want = t.desk.state()["controls"].clone();
            t.turn(name, deck, sent);
            *(if both { &mut want[name][deck] } else { &mut want[name] }) = json!(got);
            assert_eq!(t.desk.state()["controls"], want, "{name} {deck} {sent}");
            for wrong in [Value::Null, json!("1"), json!(true)] {
                assert!(t.ask("mixTurn", json!({"control": name, "deck": deck, "value": wrong})).is_err());
            }
            assert_eq!(t.desk.state()["controls"], want);
        }
    }
}

#[test]
fn g2_the_filter_takes_the_treble_to_the_left_and_the_bass_to_the_right() {
    let heard = |deck: usize, place: f64| {
        let mut t = Trial::new(&[SPEAKERS]);
        // Both notes on both decks. The filter of one deck must leave the other one alone.
        for deck in 0..2 {
            let (mut low, mut high) = (sine(100.0), sine(8000.0));
            t.load(deck, sound("n", 3.0, move |i| low(i) / 4 + high(i) / 4), None);
        }
        t.turn("fader", 0, 0.0);
        t.turn("fader", deck, 1.0);
        t.turn("filter", 1 - deck, if place == 0.0 { 1.0 } else { place });
        t.press(deck, "play", Value::Null);
        t.run(0.3);
        t.turn("filter", deck, place);
        t.run(0.3);
        let sound = t.run(0.5).swap_remove(0);
        [level(&sound, 100.0), level(&sound, 8000.0)]
    };
    for deck in 0..2 {
        let [low, high] = heard(deck, 0.0);
        assert!((low - high).abs() < 0.2, "{low} {high}");
        let left = heard(deck, -0.6);
        assert!((left[0] - low).abs() < 1.0 && left[1] - high < -20.0, "{left:?} of {low} {high}");
        let right = heard(deck, 0.6);
        assert!((right[1] - high).abs() < 1.0 && right[0] - low < -20.0, "{right:?} of {low} {high}");
    }
}

#[test]
fn g3_the_echo_comes_in_time_with_the_deck_that_goes_into_it() {
    let mut wrong = Vec::new();
    for (bpm, slider, beats) in
        [(120.0, 0.0, 0.5), (120.0, 0.08, 0.5), (174.0, -0.16, 1.0), (93.7, 0.031, 0.75), (128.0, 0.0, 0.25)]
    {
        for deck in 0..2 {
            let mut t = Trial::new(&[SPEAKERS]);
            t.load(deck, sound("n", 3.0, click), grid(bpm, 0.0));
            // The other deck plays too, with other beats.
            t.load(1 - deck, sound("o", 9.0, silence), grid(100.0, 0.0));
            t.press(1 - deck, "play", Value::Null);
            t.turn("fader", deck, 1.0);
            t.press(deck, "keyLock", json!(false));
            t.press(deck, "tempo", json!(slider));
            t.turn("echoBeats", 0, beats);
            t.turn("echo", deck, 1.0);
            t.press(deck, "play", Value::Null);
            let heard = first_echo(&t.run(2.5)[0]);
            let want = beats * 60.0 / (bpm * (1.0 + slider));
            // Two frames: the click falls between two of them when the deck is faster or slower.
            if (heard - want).abs() * RATE as f64 > 2.0 {
                wrong.push(format!("{bpm} {slider} {beats}, deck {deck}: {heard} and not {want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn g4_which_deck_gives_the_echo_its_tempo() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 20.0, silence), grid(125.0, 0.0));
    t.load(1, sound("b", 20.0, silence), grid(100.0, 0.0));
    assert_eq!(tempo(&mut t), 120.0);
    // Nobody goes into the echo: its time stays.
    t.press(1, "play", Value::Null);
    t.run(0.1);
    assert_eq!(tempo(&mut t), 120.0);
    // A deck that stands still doesn't count. It does as soon as Play is pressed, before the sound begins.
    t.turn("echo", 0, 1.0);
    assert_eq!(tempo(&mut t), 120.0);
    t.press(0, "play", Value::Null);
    assert_eq!(tempo(&mut t), 125.0);
    t.press(0, "tempo", json!(0.08));
    t.run(0.1);
    assert_eq!(tempo(&mut t), 135.0);
    // A bend is a push, and no other tempo.
    t.press(0, "bend", json!(0.05));
    t.run(0.1);
    assert_eq!(tempo(&mut t), 135.0);
    t.press(0, "bend", json!(0.0));
    // Of two, the last one. Sending the same again is no new switch.
    t.turn("echo", 1, 1.0);
    assert_eq!(tempo(&mut t), 100.0);
    t.turn("echo", 0, 1.0);
    assert_eq!(tempo(&mut t), 100.0);
    t.turn("echo", 1, 0.0);
    assert_eq!(tempo(&mut t), 135.0);
    // Echo off, a pause and another song: what rings out keeps its time.
    t.turn("echo", 0, 0.0);
    t.run(0.1);
    assert_eq!(tempo(&mut t), 135.0);
    t.turn("echo", 0, 1.0);
    t.press(0, "play", Value::Null);
    t.run(0.1);
    t.load(0, sound("c", 20.0, silence), grid(140.0, 0.0));
    assert_eq!(tempo(&mut t), 135.0);
    t.press(0, "tempo", json!(0.0));
    t.press(0, "play", Value::Null);
    t.run(0.1);
    assert_eq!(tempo(&mut t), 140.0);
    // A correction in the library.
    t.desk.regrid("c", grid(70.0, 0.0));
    assert_eq!(tempo(&mut t), 70.0);
    // Without beats, the other deck, because it plays.
    t.desk.regrid("c", None);
    assert_eq!(tempo(&mut t), 100.0);
    t.press(1, "play", Value::Null);
    t.run(0.1);
    // The mixer takes 40 to 250. The echo stays on the beat.
    for (bpm, want) in [(20.0, 40.0), (39.0, 78.0), (1000.0, 250.0), (300.0, 150.0)] {
        t.desk.regrid("c", grid(bpm, 0.0));
        assert_eq!(tempo(&mut t), want);
    }
}

/// Both effects are full of noise, and the deck stands still.
fn ringing(rows: &[(&'static str, usize, u32)]) -> Trial {
    let mut t = Trial::new(rows);
    t.load(0, sound("a", 9.0, noise(1)), grid(120.0, 0.5));
    for (control, value) in [("echoBeats", 4.0), ("reverbLength", 1.0), ("echo", 1.0), ("reverb", 1.0)] {
        t.turn(control, 0, value);
    }
    t.press(0, "play", Value::Null);
    t.run(3.0);
    t.press(0, "play", Value::Null);
    t.run(0.1);
    assert!(loudest(&t.run(0.2)[0]) > 0.05, "nothing rings");
    t
}

#[test]
fn g5_what_rang_on_one_output_never_sounds_on_the_next_one() {
    for next in [SPEAKERS, ("speakers", 2, 48_000), ("speakers", 4, 96_000)] {
        // The cable goes, and the owner chooses.
        let mut t = ringing(&[SPEAKERS]);
        t.plug(&[]);
        t.wait(LOOK);
        t.plug(&[next]);
        t.choose("speakers");
        assert_eq!(loudest(&t.run(5.0)[0]), 0.0, "after a lost output, {next:?}");
        t.press(0, "play", Value::Null);
        assert!(loudest(&t.run(0.3)[0]) > 0.4, "the deck and its knobs still work");
    }
    for leave in ["mixRest", "mixClose"] {
        let mut t = ringing(&[SPEAKERS]);
        t.ask(leave, json!({})).unwrap();
        t.run(1.0);
        assert!(t.bench.runs.lock().unwrap().is_none());
        assert_eq!(f32::from_bits(t.bench.last.load(Ordering::Relaxed)), 0.0, "{leave} ends without a step");
        t.ask("mixOpen", json!({})).unwrap();
        assert_eq!(loudest(&t.run(5.0)[0]), 0.0, "after {leave}");
    }
}

/// The knobs of a new mixer begin in their middle. Nobody may hear how they arrive.
#[test]
fn g6_another_output_begins_with_the_knobs_where_they_are() {
    for next in [("other", 2, 44_100), ("other", 2, 48_000)] {
        let mut t = Trial::new(&[SPEAKERS, next]);
        t.load(0, sound("a", 9.0, sine(60.0)), None);
        for name in ["low", "mid", "high"] {
            t.turn(name, 0, -1.0);
        }
        t.press(0, "play", Value::Null);
        t.run(0.5);
        assert!(loudest(&t.run(0.2)[0]) < 1e-6);
        t.choose("other");
        assert!(loudest(&t.run(0.2)[0]) < 1e-6, "{next:?}");
    }
}

/// Low notes, so that any step in the sound is a fault of the program. A hand needs 50 ms from one end to the other, and the
/// page sends where it is 60 times in a second. On the filter it needs 200 ms: any filter makes a sound of its own when its
/// edge runs faster than that, and the tests of the mixer measure how much (rule 35). Also counts the memory.
#[test]
fn g7_no_hand_on_the_effects_clicks() {
    let mut worst = Vec::new();
    for seed in 0..seeds(10) {
        let mut dice = Dice(9000 + seed);
        let mut t = Trial::new(&[SPEAKERS]);
        for (deck, hz) in [(0, 40.0), (1, 55.0)] {
            t.load(deck, sound("a", 30.0, sine(hz)), grid(120.0 + 7.0 * deck as f64, 0.5));
            t.turn("fader", deck, 1.0);
            t.press(deck, "play", Value::Null);
        }
        t.run(0.1);
        let (mut last, mut log) = (None, String::new());
        let mut most = (0.0f32, String::new());
        let mut places = std::collections::HashMap::new();
        let mut hand = None;
        for number in 0..3000 {
            if hand.is_none() && dice.next(8) == 0 {
                let name = ["filter", "echo", "reverb", "echoAmount", "echoBeats", "reverbAmount", "reverbLength"]
                    [dice.next(7)];
                let to = dice.next(1000) as f64 / 1000.0;
                let deck = if name == "filter" || name == "echo" || name == "reverb" { dice.next(2) } else { 0 };
                hand = Some((name, deck, if name == "echo" || name == "reverb" { to.round() } else { to }));
                log = format!("{name} {deck} {to} < {}", log.chars().take(120).collect::<String>());
            }
            // Three blocks are 17 ms.
            if let Some((name, deck, to)) = hand
                && number % 3 == 0
            {
                // From 0 to 1, the whole way of the knob.
                let place = places.entry((name, deck)).or_insert(match name {
                    "echo" | "reverb" => 0.0,
                    "echoBeats" => 0.125,
                    _ => 0.5,
                });
                let far = if name == "filter" { 1.0 / 12.0 } else { 1.0 / 3.0 };
                *place += (to - *place).clamp(-far, far);
                let value = match name {
                    "filter" => *place * 2.0 - 1.0,
                    "echoBeats" => *place * 4.0,
                    "echo" | "reverb" => to,
                    _ => *place,
                };
                t.turn(name, deck, value);
                if *place == to {
                    hand = None;
                }
            }
            let (_, out) = block(&mut t, BLOCK, false).unwrap();
            t.desk.tick();
            for n in out.iter().step_by(2) {
                let step = last.map_or(0.0, |last: f32| (n - last).abs());
                if step > most.0 {
                    most = (step, log.clone());
                }
                last = Some(*n);
            }
        }
        worst.push((most.0, format!("seed {seed}: a step of {} after {}", most.0, most.1)));
    }
    let wrong: Vec<_> = worst.iter().filter(|w| w.0 > 0.03).map(|w| w.1.as_str()).collect();
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
