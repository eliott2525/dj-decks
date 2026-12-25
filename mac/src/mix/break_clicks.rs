//! Clicks: every press and every control, at every speed, on a loud low note. The note has nothing above 3 kHz, so what is
//! there was made here. 0 dB is one track at full volume in the room.
use super::*;

/// Two of these don't fit into each other, so no loop and no jump ends where the note began.
const NOTE: f64 = 53.3;
const BPM: f64 = 123.0;

/// What a hand does, and for how long nothing else happens. The sound is measured from just before it on.
type Step = (&'static str, Vec<(&'static str, Value)>);

fn press(press: &'static str, value: Value) -> (&'static str, Value) {
    ("mixPress", json!({"deck": 0, "press": press, "value": value}))
}

fn steps(speed: f64) -> Vec<Step> {
    let one = |name: &'static str, value: Value| (name, vec![press(name, value)]);
    let mut all = vec![
        ("pause", vec![press("play", Value::Null)]),
        ("play", vec![press("play", Value::Null)]),
        ("cue while it plays", vec![press("cueDown", Value::Null), press("cueUp", Value::Null)]),
        ("cue held", vec![press("cueDown", Value::Null)]),
        ("play while cue is held", vec![press("play", Value::Null), press("cueUp", Value::Null)]),
        ("cue while it plays", vec![press("cueDown", Value::Null), press("cueUp", Value::Null)]),
        ("cue held", vec![press("cueDown", Value::Null)]),
        ("cue let go", vec![press("cueUp", Value::Null)]),
        ("play", vec![press("play", Value::Null)]),
        ("pause and play at once", vec![press("play", Value::Null), press("play", Value::Null)]),
        ("tempo to the other end", vec![press("tempo", json!(-speed))]),
        ("tempo back", vec![press("tempo", json!(speed))]),
        ("tempo to 0", vec![press("tempo", json!(0.0))]),
        ("tempo away from 0", vec![press("tempo", json!(speed))]),
        ("key lock", vec![press("keyLock", json!(false))]),
        ("key lock", vec![press("keyLock", json!(true))]),
        one("bend", json!(0.02)),
        one("bend", json!(0.0)),
        one("bend", json!(-0.16)),
        one("bend", json!(0.0)),
        one("loop", json!(4.0)),
        one("loopHalve", Value::Null),
        one("loopHalve", Value::Null),
        one("loopHalve", Value::Null),
        one("loopHalve", Value::Null),
        one("loopHalve", Value::Null),
        one("loopHalve", Value::Null),
        one("loopDouble", Value::Null),
        one("loopDouble", Value::Null),
        one("loopExit", Value::Null),
        one("loop", json!(1.0 / 32.0)),
        one("loop", json!(1.0)),
        one("loopExit", Value::Null),
        one("jump", json!(1.0)),
        one("jump", json!(-4.0)),
        one("jump", json!(0.25)),
        one("jump", json!(-1.0 / 32.0)),
        one("seek", json!(20.0)),
        one("seek", json!(5.0)),
        one("quantize", json!(false)),
        one("quantize", json!(true)),
    ];
    for (control, ends) in [
        ("fader", vec![0.0, 1.0]),
        ("main", vec![0.0, 1.0]),
        ("gain", vec![-1.0, 0.0, 1.0, 0.0]),
        ("low", vec![-1.0, 0.0, 1.0, -1.0, 1.0, 0.0]),
        ("mid", vec![-1.0, 0.0, 1.0, 0.0]),
        ("high", vec![-1.0, 0.0, 1.0, 0.0]),
        ("filter", vec![-1.0, 0.0, 1.0, -1.0, 0.0]),
        ("echo", vec![1.0]),
        ("echoAmount", vec![0.0, 1.0, 0.5]),
        ("echoBeats", vec![0.0625, 4.0, 0.5]),
        ("echo", vec![0.0]),
        ("reverb", vec![1.0]),
        ("reverbAmount", vec![0.0, 1.0, 0.5]),
        ("reverbLength", vec![0.0, 1.0, 0.5]),
        ("reverb", vec![0.0]),
    ] {
        all.extend(
            ends.into_iter()
                .map(|to| (control, vec![("mixTurn", json!({"control": control, "deck": 0, "value": to}))])),
        );
    }
    // The same note in the headphones: Cue, the way between Cue and room, and the volume.
    all.push(("headphones mix", vec![("mixListen", json!({"to": "phones"}))]));
    for (control, ends) in [("cue", vec![1.0]), ("blend", vec![1.0, 0.0]), ("phones", vec![0.0, 1.0])] {
        all.extend(
            ends.into_iter()
                .map(|to| (control, vec![("mixTurn", json!({"control": control, "deck": 0, "value": to}))])),
        );
    }
    all.push(("split", vec![("mixListen", json!({"to": "split"}))]));
    all.push(("room", vec![("mixListen", json!({"to": "room"}))]));
    all.push(("cue", vec![("mixTurn", json!({"control": "cue", "deck": 0, "value": 0.0}))]));
    all
}

fn note(speed: f64, lock: bool) -> Trial {
    let mut t = Trial::new(&[PHONES]);
    t.load(0, sound("low", 40.0, low(NOTE, 0.9)), grid(BPM, 0.3));
    // The other deck plays something too, far too quiet to be measured, so all of the desk works.
    t.press(0, "tempo", json!(speed));
    t.press(0, "keyLock", json!(lock));
    t.turn("phones", 0, 1.0);
    let said = t.said("phones");
    t.ask("mixListen", said).unwrap();
    t.hear("room");
    t.press(0, "play", Value::Null);
    t.run(0.5);
    t
}

/// The change to another headphones mix is the loudest of all, with -55. No music is quiet enough to hear that.
const HEARD: f64 = -50.0;

#[test]
fn c1_no_press_and_no_control_clicks_at_any_speed() {
    let speeds = [-0.16, -0.06, 0.0, 0.03, 0.06, 0.16];
    let rounds = seeds(1);
    let silent = AtomicU64::new(0);
    let mut all: Vec<(f64, String)> = thread::scope(|scope| {
        let work = speeds.into_iter().flat_map(|speed| [false, true].map(|lock| (speed, lock)));
        let work = work.map(|(speed, lock)| {
            let silent = &silent;
            scope.spawn(move || {
                let mut found = Vec::new();
                for round in 0..rounds {
                    let mut t = note(speed, lock);
                    // The end of this is measured with the first step.
                    let mut before = t.run(0.05 + 0.0057 * round as f64).swap_remove(0);
                    before.drain(..before.len() - 400);
                    for (number, (name, presses)) in steps(speed).into_iter().enumerate() {
                        for (op, args) in presses {
                            t.ask(op, args).unwrap();
                        }
                        before.extend(&t.run(0.25)[0]);
                        let (loud, at) = click(&before, 48_000);
                        let ms = (at as f64 - 400.0) / 48.0;
                        let lock = if lock { ", key lock" } else { "" };
                        let line = format!("{name} (step {number}) at {:+.0}%{lock}, {ms:.1} ms later", speed * 100.0);
                        if loudest(&before) < 0.01 {
                            silent.fetch_add(1, Ordering::Relaxed);
                        }
                        found.push((loud, line));
                        before.drain(..before.len() - 400);
                    }
                }
                found
            })
        });
        work.collect::<Vec<_>>().into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} presses and turns. The loudest above 3 kHz, in dB:", all.len());
    all.iter().take(25).for_each(|(loud, line)| println!("{loud:7.1}  {line}"));
    println!("{:7.1}  half of them are quieter", all[all.len() / 2].0);
    // No hand moves the filter from one end to the other at once. Its edge makes a sound of its own then (rule 35 of the
    // mixer).
    let most = |line: &str| if line.starts_with("filter") { HEARD + 10.0 } else { HEARD };
    let wrong: Vec<_> =
        all.iter().filter(|(loud, line)| *loud > most(line)).map(|(loud, line)| format!("{loud:.1} {line}")).collect();
    assert!(wrong.is_empty(), "{} clicks:\n{}", wrong.len(), wrong.join("\n"));
    // A pause, a closed fader and the like. In silence nothing can click.
    let silent = silent.into_inner();
    println!("{silent} of them in silence");
    assert!(silent * 4 < all.len() as u64, "{silent} of {} in silence", all.len());
}

/// Both decks, and hands that never wait for the end of anything.
#[test]
fn c2_random_hands_never_click() {
    let all = seeds(12);
    let mut found: Vec<(f64, String)> = thread::scope(|scope| {
        let work = (0..4)
            .map(|part| scope.spawn(move || (0..all).filter(|seed| seed % 4 == part).map(hands).collect::<Vec<_>>()));
        work.collect::<Vec<_>>().into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("The loudest above 3 kHz in {all} evenings, in dB:");
    found.iter().take(10).for_each(|(loud, line)| println!("{loud:7.1}  {line}"));
    let wrong: Vec<_> =
        found.iter().filter(|(loud, _)| *loud > HEARD).map(|(loud, line)| format!("{loud:.1} {line}")).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn hands(seed: u64) -> (f64, String) {
    let mut dice = Dice(9000 + seed);
    let mut t = note([0.0, 0.03, -0.06, 0.1][dice.next(4)], dice.next(2) == 0);
    t.load(1, sound("low", 40.0, low(41.0, 0.6)), grid(118.0, 0.2));
    t.turn("fader", 1, 0.5);
    let mut worst = (-200.0, String::new());
    let mut log: Vec<(usize, String)> = Vec::new();
    let mut heard = t.run(0.05).swap_remove(0);
    heard.drain(..heard.len() - 400);
    let mut made = 0;
    for _ in 0..900 {
        if dice.next(4) == 0 {
            let deck = dice.next(2);
            let value = dice.next(1001) as f64 / 1000.0;
            let presses =
                |press: &'static str, value: Value| ("mixPress", json!({"deck": deck, "press": press, "value": value}));
            let (op, args) = match dice.next(32) {
                0..=4 => presses("play", Value::Null),
                5..=6 => presses("cueDown", Value::Null),
                7..=8 => presses("cueUp", Value::Null),
                9..=10 => presses("seek", json!(value * 30.0)),
                11..=12 => presses("loop", json!([1.0 / 32.0, 0.25, 1.0, 4.0][dice.next(4)])),
                13 => presses("loopHalve", Value::Null),
                14 => presses("loopDouble", Value::Null),
                15..=16 => presses("loopExit", Value::Null),
                17..=18 => presses("jump", json!([-4.0, -0.25, 0.5, 1.0][dice.next(4)])),
                19 => presses("tempo", json!((value - 0.5) * 0.32)),
                20 => presses("keyLock", json!(value > 0.5)),
                21 => presses("bend", json!((value - 0.5) * 0.1)),
                22 => presses("bend", json!(0.0)),
                23..=29 => {
                    let control = [
                        "fader",
                        "low",
                        "mid",
                        "high",
                        "cue",
                        "blend",
                        "main",
                        "echo",
                        "reverb",
                        "echoAmount",
                        "echoBeats",
                        "reverbAmount",
                        "reverbLength",
                    ][dice.next(13)];
                    let value = match control {
                        "low" | "mid" | "high" => value * 1.4 - 1.0,
                        "echo" | "reverb" => value.round(),
                        _ => value,
                    };
                    ("mixTurn", json!({"control": control, "deck": deck, "value": value}))
                }
                _ => ("mixListen", t.said(["room", "phones", "split"][dice.next(3)])),
            };
            if t.ask(op, args.clone()).is_ok() {
                log.push((made, format!("{op} {args}")));
            }
        }
        let (_, out) = block(&mut t, BLOCK, false).unwrap();
        t.desk.tick();
        heard.extend(out.iter().step_by(2));
        made += BLOCK;
    }
    let (loud, at) = click(&heard, 48_000);
    if loud > worst.0 {
        let before = log.iter().rev().filter(|(when, _)| when + 400 <= at).take(4);
        let last: Vec<_> =
            before.map(|(when, what)| format!("{what} ({:.1} ms before)", (at - 400 - when) as f64 / 48.0)).collect();
        worst = (loud, format!("seed {seed}: {}", last.join(", ")));
    }
    worst
}

/// The page sends the place of a control once for each picture, so a hand becomes a staircase with 60 steps a second.
#[test]
fn c3_a_hand_on_a_control_is_no_staircase() {
    let mut lines = Vec::new();
    for control in [
        "fader",
        "main",
        "gain",
        "low",
        "mid",
        "high",
        "blend",
        "phones",
        "cue",
        "filter",
        "echoAmount",
        "reverbAmount",
        "reverbLength",
    ] {
        for way in [0.05, 0.3, 1.0f64] {
            let mut t = note(0.03, true);
            t.turn("echo", 0, f64::from(control == "echoAmount"));
            t.turn("reverb", 0, f64::from(control.starts_with("reverb")));
            if matches!(control, "blend" | "phones" | "cue") {
                t.turn("cue", 0, 1.0);
                t.hear("phones");
            }
            let pictures = (way * 60.0).round() as usize;
            let place = |picture: usize| {
                let place = 1.0 - (picture as f64 / pictures as f64 - 1.0).abs();
                match control {
                    "blend" => place,
                    "gain" | "low" | "mid" | "high" | "filter" => -place,
                    _ => 1.0 - place,
                }
            };
            t.turn(control, 0, place(0));
            t.run(0.3);
            let mut heard = Vec::new();
            for picture in 0..=2 * pictures {
                t.turn(control, 0, place(picture));
                heard.extend(t.run(1.0 / 60.0).swap_remove(0));
            }
            lines.push((click(&heard, 48_000).0, format!("{control} in {way} s")));
        }
    }
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    lines.iter().take(8).for_each(|(loud, line)| println!("{loud:7.1}  {line}"));
    assert!(lines[0].0 < -60.0, "{lines:?}");
}

/// The desk gives a card 15 ms for the fall of the sound before it stops. A card that asks for long blocks doesn't come by
/// in that time.
#[test]
#[ignore = "open: with blocks of more than 15 ms, changing the output cuts the sound in the middle of a wave"]
fn c4_an_output_with_long_blocks_ends_without_a_step() {
    let mut lines = Vec::new();
    for block in [256, 512, 1024, 2048, 4096] {
        let last = Arc::new(AtomicU32::new(0));
        let listener: Listener = {
            let last = last.clone();
            Arc::new(move |card, out| {
                if card.socket.id == "ears" {
                    last.store(out[out.len() - 2].abs().to_bits(), Ordering::Release);
                }
            })
        };
        let mut worst = 0.0f32;
        for part in 0..6 {
            let rack = Rack::new(
                &[Socket { block, ..socket("ears", 2, 48_000) }, socket("boxes", 2, 48_000)],
                1,
                listener.clone(),
            );
            let mut desk = Desk::new(Box::new(rack.clone()));
            desk.request("mixOpen", &json!({}), rack.now()).unwrap();
            let new = sound("low", 5.0, low(NOTE, 0.9));
            let wish = desk.wish(0, Some(&new.0)).unwrap();
            desk.load(0, wish, Ok(new)).unwrap();
            desk.request("mixPress", &json!({"deck": 0, "press": "play"}), rack.now()).unwrap();
            rack.pass(0.3 + 0.003 * f64::from(part));
            desk.request("mixOutput", &json!({"id": "boxes"}), rack.now()).unwrap();
            worst = worst.max(f32::from_bits(last.load(Ordering::Acquire)));
        }
        lines.push((block, worst));
    }
    println!("frames in a block, and the last number before the output stopped: {lines:?}");
    assert!(lines.iter().all(|(_, last)| *last < 0.02), "{lines:?}");
}
