//! A song of the list in the headphones while a deck plays. The first thing here: not one number of it is ever in the room.
use super::attack::{Dice, block, rated, seeds, sine, write};
use super::*;

impl Trial {
    /// As the page does it: the wish, the file, and then the sound.
    fn listen_to(&mut self, start: f64, song: (Song, Decoding)) -> Result<bool, String> {
        let wish = self.desk.listen()?;
        self.desk.hear(wish, start, Ok(song))
    }
}

/// Deck A plays into the room, and the headphones are on 3 and 4.
fn mixing(room: impl FnMut(usize) -> i16) -> Trial {
    let mut t = Trial::new(&[FOUR]);
    t.load(0, sound("a", 9.0, room), grid(120.0, 0.5));
    t.hear("separate");
    t.press(0, "play", Value::Null);
    t.run(0.2);
    t
}

#[test]
fn h1_a_song_of_the_list_is_on_3_and_4_and_changes_nothing_on_1_and_2() {
    // Twins: one listens and the other doesn't.
    let mut twins = [true, false].map(|listens| {
        let mut t = mixing(noise(1));
        if listens {
            assert_eq!(t.listen_to(0.0, sound("s", 3.0, noise(2))), Ok(true));
        } else {
            // The same time passes.
            t.desk.look();
        }
        t
    });
    let [one, two] = twins.each_mut().map(|t| t.run(1.0));
    assert!(loudest(&one[0]) > 0.4, "deck A is heard");
    assert_eq!(one[..2], two[..2], "outputs 1 and 2 are the room");
    assert!(loudest(&one[2][9600..]) > 0.2 && loudest(&two[2]) == 0.0);
    let hear = twins[0].desk.state()["hear"].clone();
    assert!((hear["position"].as_f64().unwrap() - 1.0).abs() < 0.05, "{hear}");
    assert_eq!((&hear["id"], &hear["speed"]), (&json!("s"), &json!(1.0)));

    // At the end of the song, and when the owner ends it, the headphones have their mix again.
    let [one, two] = twins.each_mut().map(|t| t.run(3.0));
    assert_eq!((one[..2] == two[..2], loudest(&one[2][3 * 48_000 - 9_600..])), (true, 0.0));
    assert_eq!(twins[0].desk.state()["hear"], Value::Null);
}

#[test]
fn h2_without_a_way_of_their_own_the_headphones_get_nothing() {
    for (row, listens) in [
        (PHONES, &["room", "phones", "split"][..]),
        (("three", 3, 48_000), &["room", "phones", "split"]),
        (("one", 1, 48_000), &["room"]),
        (("built-in speakers", 4, 48_000), &["room"]),
        (FOUR, &["room"]),
    ] {
        for listen in listens {
            let mut t = Trial::new(&[row]);
            t.load(0, sound("a", 9.0, silence), None);
            t.hear(listen);
            t.press(0, "play", Value::Null);
            t.run(0.1);
            let why = t.listen_to(0.0, sound("s", 3.0, noise(2))).unwrap_err();
            assert!(why.contains("3 and 4"), "{why}");
            assert!(t.run(0.5).iter().all(|heard| loudest(heard) == 0.0), "{row:?} {listen}");
            assert_eq!(t.desk.state()["hear"], Value::Null);
        }
    }
    let mut t = Trial::new(&[]);
    assert!(t.listen_to(0.0, sound("s", 1.0, silence)).is_err());
}

/// Whatever changes about the output ends the listening, and it never comes back by itself.
#[test]
fn h3_it_ends_with_every_change_of_the_output() {
    type Change = (&'static str, fn(&mut Trial));
    let changes: [Change; 9] = [
        ("the room", |t| t.hear("room")),
        ("another output", |t| t.choose("other")),
        ("the cable", |t| {
            t.plug(&[]);
            t.wait(LOOK);
            t.plug(&[FOUR]);
            t.choose("interface");
        }),
        ("another rate", |t| {
            t.plug(&[("interface", 4, 96_000)]);
            t.wait(LOOK);
        }),
        ("a sleep", |t| {
            assert_eq!(loudest(&t.sleep()), 0.0);
            t.desk.tick();
        }),
        ("mixClose", |t| {
            t.ask("mixClose", json!({})).unwrap();
            t.ask("mixOpen", json!({})).unwrap();
        }),
        ("mixRest", |t| drop(t.ask("mixRest", json!({})).unwrap())),
        ("the page is gone", |t| t.desk.release()),
        ("mixHush", |t| drop(t.ask("mixHush", json!({})).unwrap())),
    ];
    for (name, change) in changes {
        let mut t = mixing(silence);
        t.plug(&[FOUR, ("other", 4, 48_000)]);
        t.listen_to(0.0, sound("s", 9.0, noise(2))).unwrap();
        assert!(loudest(&t.run(0.3)[2]) > 0.2);
        change(&mut t);
        assert_eq!(t.desk.state()["hear"], Value::Null, "{name}");
        // The 10 ms of its fall, and the delay of a press.
        t.run(0.05);
        assert!(t.run(0.5).iter().all(|heard| loudest(heard) == 0.0), "{name}");
        t.ask("mixOpen", json!({})).unwrap();
        t.hear("separate");
        assert!(t.run(0.5).iter().all(|heard| loudest(heard) == 0.0), "{name}, and separate again");
        // A new wish works.
        assert_eq!(t.listen_to(1.0, sound("s", 9.0, noise(2))), Ok(true), "{name}");
        assert!(loudest(&t.run(0.3)[2]) > 0.2, "{name}");
    }
}

/// The hand changes its mind while files open.
#[test]
fn h4_only_the_newest_wish_is_heard() {
    let mut t = mixing(silence);
    let old = t.desk.listen().unwrap();
    let new = t.desk.listen().unwrap();
    assert_eq!(t.desk.hear(new, 0.0, Ok(sound("new", 9.0, |_| 10_000))), Ok(true));
    t.run(0.1);
    assert_eq!(t.desk.hear(old, 0.0, Ok(sound("old", 9.0, |_| -20_000))), Ok(false));
    assert_eq!(t.desk.hear(old, 0.0, Err("gone".into())), Ok(false), "nobody asks for it any more");
    assert!(t.run(0.2)[2].iter().all(|n| *n > 0.0));
    // Straight from one song to the next, also right after each other and at the end of a song.
    for wait in [0.0, 0.003, 0.01, 0.2, 2.0] {
        for number in [20_000, -20_000] {
            assert_eq!(t.listen_to(0.5, sound("s", 1.0, move |_| number)), Ok(true));
            t.run(wait);
        }
        t.listen_to(0.5, sound("s", 1.0, |_| 5_000)).unwrap();
        t.run(0.05);
        assert!(t.run(0.2)[2].iter().all(|n| *n > 0.0), "after {wait} s");
    }
    // Ended while the file opens.
    let wish = t.desk.listen().unwrap();
    t.ask("mixHush", json!({})).unwrap();
    assert_eq!(t.desk.hear(wish, 0.0, Ok(sound("s", 1.0, noise(1)))), Ok(false));
    // The choice of the output changed while the file opened.
    let wish = t.desk.listen().unwrap();
    t.hear("room");
    assert_eq!(t.desk.hear(wish, 0.0, Ok(sound("s", 1.0, noise(1)))), Ok(false));
    t.run(0.1);
    assert!(t.run(0.3).iter().all(|heard| loudest(heard) == 0.0));
}

#[test]
fn h5_it_begins_where_the_hand_clicked() {
    let mut t = mixing(silence);
    // Each second has a number of its own.
    for start in [0.0, 0.01, 1.5, 63.99, 64.01, 100.25] {
        assert_eq!(t.listen_to(start, sound("s", 120.0, |i| (i / RATE) as i16 * 100 + 100)), Ok(true));
        t.run(0.2);
        let hear = t.desk.state()["hear"].clone();
        let place = hear["position"].as_f64().unwrap() - start;
        // Less than 1/32 of a second is no way for the engine.
        assert!((0.15..=0.25).contains(&place) || start == 0.01, "{start}: {hear}");
        let heard = *t.run(0.05)[2].last().unwrap() / HEADROOM_AND_KNOB * 32_768.0;
        assert!((f64::from(heard) / 100.0 - 1.0 - (start + 0.25).floor()).abs() < 0.1, "{start}: {heard}");
    }
    for start in [120.0, 1e5] {
        assert!(t.listen_to(start, sound("s", 120.0, silence)).is_err());
    }
    // More than 34 minutes, where the way is counted in minutes.
    assert_eq!(t.listen_to(2300.5, rated(8_000, 2400, 1, false)), Ok(true));
    t.run(0.2);
    let place = t.desk.state()["hear"]["position"].as_f64().unwrap() - 2300.5;
    assert!((0.15..=0.25).contains(&place), "{place}");
}

/// The volume of the headphones as a new desk has it, 0.8, and the half that the mixer leaves.
const HEADROOM_AND_KNOB: f32 = 0.5 * ((0.8 - 0.01) / 0.98) * ((0.8 - 0.01) / 0.98);

#[test]
fn h6_it_is_as_loud_as_a_deck_with_cue_and_no_louder_than_the_mixer() {
    let level = |knob: f64, listed: bool| {
        let mut t = mixing(silence);
        t.turn("phones", 0, knob);
        if listed {
            t.listen_to(0.0, sound("s", 3.0, sine(300.0))).unwrap();
        } else {
            t.load(1, sound("s", 3.0, sine(300.0)), None);
            t.turn("cue", 1, 1.0);
            t.press(1, "play", Value::Null);
        }
        t.run(0.3);
        loudest(&t.run(0.5)[2])
    };
    for knob in [0.0, 0.005, 0.1, 0.5, 0.8, 1.0] {
        let [song, deck] = [level(knob, true), level(knob, false)];
        assert!((song - deck).abs() < 0.002 * deck + 1e-6, "{knob}: {song} and {deck}");
        assert!(song < 0.8907);
    }
}

/// Low notes, and a hand on everything that has to do with listening. Any step in the sound is a fault.
#[test]
fn h7_listening_never_clicks_and_never_asks_for_memory() {
    for seed in 0..seeds(8) {
        let mut dice = Dice(700 + seed);
        let mut t = mixing(sine(50.0));
        t.turn("cue", 0, 1.0);
        let heard = t.run(0.1);
        let (mut last, mut log) = ([0, 1, 2, 3].map(|n: usize| *heard[n].last().unwrap()), String::new());
        for step in 0..1500 {
            let what = dice.next(60);
            match what {
                0..=4 => {
                    let start = dice.next(80) as f64 / 10.0;
                    t.listen_to(start, sound("s", 9.0, sine(40.0))).unwrap();
                }
                5 | 6 => drop(t.ask("mixHush", json!({})).unwrap()),
                // 60 times in a second, a hand moves it by a third at most.
                7..=9 => t.turn("phones", 0, 0.7 + 0.3 * dice.next(100) as f64 / 100.0),
                10 => t.press(0, "play", Value::Null),
                _ => {}
            }
            if what < 11 {
                log = format!("{step}: {what} < {}", log.chars().take(60).collect::<String>());
            }
            let (_, out) = block(&mut t, BLOCK, false).unwrap();
            t.desk.tick();
            for frame in out.chunks(4) {
                for (n, last) in frame.iter().zip(&mut last) {
                    assert!((n - *last).abs() < 0.03, "seed {seed}: from {last} to {n}, after {log}");
                    *last = *n;
                }
            }
        }
    }
}

/// Any hands, cables and sleeps, on cards of 1 to 8 outputs. In one of the twins the song of the list is loud, and in the
/// other one it is silent. Whatever happens, everything but outputs 3 and 4 of a card with four or more is the same.
#[test]
fn h8_random_hands_never_bring_it_into_the_room() {
    let all = seeds(24);
    let heard: Vec<usize> = std::thread::scope(|scope| {
        let work = (0..4)
            .map(|part| scope.spawn(move || (part * all / 4..(part + 1) * all / 4).map(script).collect::<Vec<_>>()));
        work.collect::<Vec<_>>().into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    // A test of nothing would pass too.
    let with = heard.iter().filter(|n| **n > 0).count();
    println!("{with} of {all} evenings had a song in the headphones, {} numbers of it", heard.iter().sum::<usize>());
    assert!(with * 2 > heard.len(), "{heard:?}");
}

/// Gives how many numbers of the song were in the headphones.
fn script(seed: u64) -> usize {
    let mut heard = 0;
    let rows = [
        ("one", 1, 48_000),
        PHONES,
        ("three", 3, 44_100),
        FOUR,
        ("six", 6, 96_000),
        ("eight", 8, 44_100),
        ("built-in speakers", 4, 48_000),
    ];
    let mut twins = [true, false].map(|_| {
        let mut t = Trial::new(&rows);
        t.load(0, sound("a", 9.0, noise(1)), grid(120.0, 0.5));
        t.load(1, sound("b", 9.0, noise(3)), grid(120.0, 0.5));
        t
    });
    let mut dice = [Dice(seed), Dice(seed)];
    let mut log = Vec::new();
    for step in 0..600 {
        let results = std::array::from_fn::<_, 2, _>(|i| {
            let (t, dice) = (&mut twins[i], &mut dice[i]);
            let (what, value, deck) = (dice.next(80), dice.next(1000) as f64 / 1000.0, dice.next(2));
            let result = match what {
                0..=7 => {
                    let song = if i == 0 { sound("s", 2.0, noise(9)) } else { sound("s", 2.0, silence) };
                    let result = t.listen_to(value, song);
                    if result.is_ok() {
                        assert_eq!(t.listen(), Listen::Separate, "seed {seed}, step {step}");
                    }
                    result.map(|_| Value::Null)
                }
                8 => t.ask("mixHush", json!({})),
                9..=16 => {
                    let said = t.said(["separate", "separate", "room", "phones", "split"][dice.next(5)]);
                    t.ask("mixListen", said)
                }
                17..=19 => t.ask("mixOutput", json!({"id": rows[dice.next(rows.len())].0})),
                20 => {
                    let gone = dice.next(rows.len());
                    t.plug(&rows.iter().enumerate().filter(|(i, _)| *i != gone).map(|(_, r)| *r).collect::<Vec<_>>());
                    t.wait(LOOK);
                    t.plug(&rows);
                    Ok(Value::Null)
                }
                21..=24 => t.ask("mixPress", json!({"deck": deck, "press": "play"})),
                25..=30 => {
                    let name =
                        ["fader", "cue", "blend", "phones", "main", "echo", "reverb", "echoAmount"][dice.next(8)];
                    t.ask("mixTurn", json!({"control": name, "deck": deck, "value": value}))
                }
                31 => t.ask(["mixRest", "mixClose"][dice.next(2)], json!({})),
                32..=34 => t.ask("mixOpen", json!({})),
                _ => Ok(Value::Null),
            };
            if what < 35 && i == 0 {
                log.push(format!("{step}: {what} {}", result.is_ok()));
            }
            result.is_ok()
        });
        assert_eq!(results[0], results[1], "seed {seed}, step {step}");
        let frames = [BLOCK, BLOCK, 64, 512, 5000][dice[0].next(5)];
        let slept = dice[0].next(150) == 0;
        dice[1].next(5);
        dice[1].next(150);
        let [one, two] = twins.each_mut().map(|t| block(t, frames, slept));
        if let (Some((channels, a)), Some((_, b))) = (one, two) {
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                let own = channels > 3 && (2..4).contains(&(i % channels));
                assert!(
                    own || a.to_bits() == b.to_bits(),
                    "seed {seed}, step {step}: the song is on output {} of {channels}, after {:?}",
                    i % channels + 1,
                    log.iter().rev().take(5).collect::<Vec<_>>()
                );
                heard += usize::from(own && a != b);
                assert!(a.is_finite() && a.abs() < 0.8907);
            }
        }
        for t in &mut twins {
            t.desk.tick();
        }
    }
    heard
}

/// Through the messages and the real thread: each one gets an answer, about its own song, and a load doesn't wait.
#[cfg(not(target_os = "macos"))]
#[test]
fn h9_every_message_gets_its_answer() {
    static ANSWERS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    fn deliver(answer: Value) {
        ANSWERS.lock().unwrap().push(answer);
    }
    let mix = crate::mix::Mix::start();
    let request = |number: u64, op: &str, args: Value| crate::Request::new(number, 1, op, args, deliver);
    let answer = |number: u64| {
        let begun = std::time::Instant::now();
        loop {
            if let Some(a) = ANSWERS.lock().unwrap().iter().find(|a| a["number"] == number) {
                return a.clone();
            }
            assert!(begun.elapsed().as_secs() < 20, "no answer to {number}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let file = || write(RATE as u32, 30, 1, true);
    let found = |path: &PathBuf, id: &str| {
        let song =
            Song { id: id.into(), title: id.into(), artist: String::new(), seconds: 30.0, grid: grid(120.0, 0.5) };
        Ok((crate::audio::Source::snapshot(path).unwrap(), song))
    };
    mix.page(request(1, "mixOpen", json!({})));
    mix.page(request(2, "mixOutput", json!({"id": "interface"})));
    mix.page(request(3, "mixListen", json!({"to": "separate"})));
    assert_eq!(answer(3)["error"], Value::Null);

    let path = file();
    // Two after each other, and a load right behind them.
    mix.song(request(4, "mixHear", json!({"id": "x", "start": 20.0})), found(&path, "x"));
    mix.song(request(5, "mixHear", json!({"id": "y"})), found(&path, "y"));
    mix.song(request(6, "mixLoad", json!({"deck": 0, "id": "z"})), found(&path, "z"));
    assert_eq!([4, 5, 6].map(|n| answer(n)["result"].clone()), [json!(false), json!(true), json!(true)]);
    mix.page(request(7, "mixState", json!({})));
    let state = answer(7)["result"].clone();
    assert_eq!((&state["hear"]["id"], &state["decks"][0]["id"]), (&json!("y"), &json!("z")));
    // Without a place, it begins on the first beat.
    assert!((0.5..5.0).contains(&state["hear"]["position"].as_f64().unwrap()), "{state}");

    // The library doesn't have it, the file has changed since the library looked, or it is gone.
    mix.song(request(8, "mixHear", json!({"id": "x"})), Err("This track isn't in the library.".into()));
    assert_eq!(answer(8)["error"], "This track isn't in the library.");
    let changed = found(&path, "x");
    fs::write(&path, b"something else").unwrap();
    mix.song(request(9, "mixHear", json!({"id": "x"})), changed);
    assert!(answer(9)["error"].as_str().unwrap().contains("changed"));
    let gone = found(&path, "x");
    fs::remove_file(&path).unwrap();
    mix.song(request(10, "mixHear", json!({"id": "x"})), gone);
    assert!(answer(10)["error"].is_string());
    let path = file();
    for (number, start) in [(11, json!(-1.0)), (12, json!("1")), (13, json!(30.0))] {
        mix.song(request(number, "mixHear", json!({"id": "x", "start": start})), found(&path, "x"));
        assert!(answer(number)["error"].as_str().unwrap().contains("place"), "{start}");
    }
    mix.page(request(14, "mixState", json!({})));
    assert_eq!(answer(14)["result"]["hear"], Value::Null, "none of these is heard");

    // The library is slow, and the hand goes on meanwhile. What ended a listen before it opened has ended it.
    let mut number = 20;
    let mut next = |op: &str, args: Value| {
        number += 1;
        (number, request(number, op, args))
    };
    type End = Option<(&'static str, Value)>;
    let ends: [End; 5] = [
        Some(("mixHush", json!({}))),
        Some(("mixListen", json!({"to": "room"}))),
        Some(("mixRest", json!({}))),
        Some(("mixOutput", json!({"id": "speakers"}))),
        None,
    ];
    for end in ends {
        let (_, open) = next("mixOpen", json!({}));
        mix.page(open);
        let (_, card) = next("mixOutput", json!({"id": "interface"}));
        mix.page(card);
        let (_, own) = next("mixListen", json!({"to": "separate"}));
        mix.page(own);
        let (listen, wish) = next("mixHear", json!({"id": "x"}));
        let wish = mix.coming(wish);
        let what = end.clone().map_or("the page is gone", |(op, _)| op);
        match end {
            Some((op, args)) => mix.page(next(op, args).1),
            None => mix.interrupt(),
        }
        mix.song(wish, found(&path, "x"));
        assert_eq!(answer(listen)["result"], false, "{what}: {}", answer(listen));
        let (state, asked) = next("mixState", json!({}));
        mix.page(asked);
        assert_eq!(answer(state)["result"]["hear"], Value::Null, "{what}");
    }
    // Two after each other: the library still looks for both.
    let (_, own) = next("mixListen", json!({"to": "separate"}));
    mix.page(own);
    let [(first, one), (second, two)] = ["x", "y"].map(|id| {
        let (number, wish) = next("mixHear", json!({"id": id}));
        (number, mix.coming(wish))
    });
    assert_eq!([mix.replaced(&one), mix.replaced(&two)], [true, false]);
    mix.song(one, found(&path, "x"));
    mix.song(two, found(&path, "y"));
    assert_eq!([first, second].map(|n| answer(n)["result"].clone()), [json!(false), json!(true)]);
    fs::remove_file(path).unwrap();
}
