//! Attempts to break the sound side of the Mix view: single cases, and random scripts of hands, cables and loads. The
//! random ones take more seeds with `DECKS_SEEDS=150`.
use super::*;

const OTHER: (&str, usize, u32) = ("other", 2, 48_000);

pub(super) fn sine(hz: f64) -> impl FnMut(usize) -> i16 {
    move |i| ((i as f64 * hz * std::f64::consts::TAU / RATE as f64).sin() * 30_000.0) as i16
}

/// One block, and nobody looks at the decks afterwards.
pub(super) fn block(t: &mut Trial, frames: usize, slept: bool) -> Option<(usize, Vec<f32>)> {
    let (row, stage) = t.bench.runs.lock().unwrap().clone()?;
    let mut out = vec![0.0; frames * row.channels];
    let length = frames as u64 * 1_000_000_000 / u64::from(row.rate);
    let now = t.bench.now();
    let before = ASKED.get();
    stage.fill(&mut out, row.channels, slept, Some(now + length), || now);
    assert_eq!(ASKED.get(), before, "the callback asked for memory");
    t.bench.clock.fetch_add(length, Ordering::Relaxed);
    Some((row.channels, out))
}

fn wait(t: &mut Trial, nanos: u64) {
    t.bench.clock.fetch_add(nanos, Ordering::Relaxed);
}

/// Everything unplugged, noticed, plugged in again and chosen. Gives the state of deck A in between, and what is heard
/// after.
fn lose_and_return(t: &mut Trial) -> (Value, f32) {
    t.plug(&[]);
    wait(t, LOOK);
    t.desk.tick();
    let state = t.deck(0)["state"].clone();
    t.plug(&[SPEAKERS]);
    t.choose("speakers");
    (state, loudest(&t.run(0.5)[0]))
}

fn playing() -> Trial {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 20.0, noise(1)), grid(120.0, 0.5));
    t.press(0, "play", Value::Null);
    t.run(0.3);
    t
}

#[test]
fn a1_cue_stays_out_of_the_first_blocks_of_another_output() {
    let mut wrong = Vec::new();
    for to in ["phones", "split"] {
        for new in [SPEAKERS, OTHER] {
            for asked in [true, false] {
                let mut t = cueing(&[PHONES, new], noise(2));
                t.press(0, "play", Value::Null);
                t.hear(to);
                t.run(0.2);
                // The card runs before `open` returns: a thread of the system starts it.
                t.bench.early.store(6, Ordering::Relaxed);
                if !asked {
                    t.plug(&[new]);
                    wait(&mut t, LOOK);
                    t.desk.tick();
                }
                t.choose(new.0);
                assert_eq!(t.desk.state()["output"]["id"], new.0);
                let first = t.bench.first.lock().unwrap().clone();
                if loudest(&first) > 0.0 {
                    let from = first.iter().position(|n| *n != 0.0).unwrap();
                    wrong.push(format!("{to}->{} asked={asked}: {} from frame {from}", new.0, loudest(&first)));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "the headphones mix is on the speakers:\n{}", wrong.join("\n"));
}

#[test]
fn a2_a_pause_on_a_dead_output_is_not_a_start() {
    let mut wrong = Vec::new();
    for script in [&["play"][..], &["cueDown"], &["cueDown", "cueUp"], &["play", "play"], &["play", "play", "play"]] {
        let mut t = playing();
        t.plug(&[]);
        for press in script {
            t.press(0, press, Value::Null);
        }
        let (state, heard) = lose_and_return(&mut t);
        if state != "paused" || heard > 0.0 {
            wrong.push(format!("lost, {script:?}: {state}, then {heard} heard"));
        }
        // The same at the end of the program, when the owner stays after all.
        let mut t = playing();
        for press in script {
            t.press(0, press, Value::Null);
        }
        t.ask("mixClose", json!({})).unwrap();
        let sounding = t.desk.sounding().load(Ordering::Acquire);
        t.ask("mixOpen", json!({})).unwrap();
        let heard = loudest(&t.run(0.5)[0]);
        if sounding || heard > 0.0 {
            wrong.push(format!("closed, {script:?}: sounding {sounding}, then {heard} heard"));
        }
    }
    assert!(wrong.is_empty(), "a deck starts by itself:\n{}", wrong.join("\n"));
}

#[test]
fn a3_pause_and_play_again_just_before_leaving() {
    let mut wrong = Vec::new();
    for (one, two) in (0..5).flat_map(|a| (0..5).map(move |b| (a, b))) {
        let mut t = playing();
        t.press(0, "play", Value::Null);
        for _ in 0..one {
            block(&mut t, BLOCK, false);
        }
        t.press(0, "play", Value::Null);
        for _ in 0..two {
            block(&mut t, BLOCK, false);
        }
        t.ask("mixRest", json!({})).unwrap();
        if t.bench.runs.lock().unwrap().is_none() {
            t.ask("mixOpen", json!({})).unwrap();
            wrong.push(format!("{one}+{two} blocks: closed, then {} heard", loudest(&t.run(0.5)[0])));
        }
    }
    assert!(wrong.is_empty(), "closed under a deck that was started last:\n{}", wrong.join("\n"));
}

#[test]
fn a4_a_card_that_starts_slowly_does_not_forget_a_play() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 4.0, noise(1)), grid(120.0, 0.5));
    t.ask("mixOutput", json!({"id": "speakers"})).unwrap();
    // Wireless headphones take longer than this before the first callback.
    t.press(0, "play", Value::Null);
    wait(&mut t, 600_000_000);
    t.desk.tick();
    let sounding = t.desk.sounding().load(Ordering::Acquire);
    let free = t.desk.wish(0, None).is_ok();
    let later = loudest(&t.run(0.3)[0]);
    let mut u = Trial::new(&[SPEAKERS]);
    u.load(0, sound("a", 4.0, noise(1)), grid(120.0, 0.5));
    u.press(0, "play", Value::Null);
    wait(&mut u, 600_000_000);
    u.ask("mixRest", json!({})).unwrap();
    for _ in 0..5 {
        wait(&mut u, 600_000_000);
        u.desk.tick();
    }
    let kept = u.bench.runs.lock().unwrap().is_some() && u.desk.sounding().load(Ordering::Acquire);
    assert!(sounding && !free && later > 0.4 && kept, "{sounding} {free} {later} {kept}");
}

#[test]
fn a5_an_output_begins_and_ends_without_a_step() {
    let mut worst = (0.0f32, 0.0f32);
    for k in 0..12 {
        let mut t = Trial::new(&[PHONES, OTHER]);
        t.load(0, sound("a", 6.0, sine(50.0)), None);
        t.press(0, "play", Value::Null);
        t.run(0.3 + f64::from(k) * 0.0053);
        t.ask("mixOutput", json!({"id": "other"})).unwrap();
        let after = t.run(0.1);
        worst.0 = worst.0.max(f32::from_bits(t.bench.last.load(Ordering::Relaxed)));
        worst.1 = worst.1.max(after[0][0].abs());
    }
    assert!(worst.0 < 0.02 && worst.1 < 0.02, "last number {}, first number {}", worst.0, worst.1);
}

#[test]
fn a6_leaving_right_after_a_pause_keeps_its_fall() {
    let mut worst = (0.0f32, 0.0f32);
    for k in 0..12 {
        let mut t = Trial::new(&[PHONES]);
        t.load(0, sound("a", 6.0, sine(50.0)), None);
        t.press(0, "play", Value::Null);
        t.run(0.3 + f64::from(k) * 0.0053);
        t.press(0, "play", Value::Null);
        t.ask("mixRest", json!({})).unwrap();
        let mut last = 0.0f32;
        while let Some((_, out)) = block(&mut t, BLOCK, false) {
            last = out[out.len() - 2];
            t.desk.tick();
        }
        t.ask("mixOpen", json!({})).unwrap();
        worst = (worst.0.max(last.abs()), worst.1.max(loudest(&t.run(0.2)[0])));
    }
    assert!(worst.0 < 0.02 && worst.1 == 0.0, "stops at {}, and the rest is heard later: {}", worst.0, worst.1);
}

#[test]
fn a7_two_clicks_on_the_overview_go_to_the_last_one() {
    let mut wrong = Vec::new();
    for g in [grid(120.0, 0.5), None] {
        for between in [0, 1, 2, 3, 4] {
            let mut t = Trial::new(&[SPEAKERS]);
            t.load(0, sound("a", 100.0, noise(1)), g);
            t.press(0, "seek", json!(30.0));
            for _ in 0..between {
                block(&mut t, BLOCK, false);
            }
            t.press(0, "seek", json!(40.0));
            t.run(0.1);
            let place = t.place(0) / RATE as f64;
            if (place - 40.0).abs() > 0.51 {
                wrong.push(format!("grid {}, {between} blocks apart: {place}", g.is_some()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a8_a_far_click_while_playing_arrives_in_one_step() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 420.0, noise(1)), grid(1000.0, 0.0));
    t.press(0, "play", Value::Null);
    t.run(0.3);
    t.press(0, "seek", json!(400.0));
    let mut places = Vec::new();
    for _ in 0..12 {
        block(&mut t, BLOCK, false);
        places.push((t.place(0) / RATE as f64).round());
    }
    places.dedup();
    assert!(places.len() <= 2, "it plays at {places:?} on the way");
}

/// With long blocks, a press waits longer than the decks go on for after the last card has gone. Found by 150 random
/// scripts: the deck started with the next output, or was called a playing one without any.
#[test]
fn a10_a_press_that_waits_for_a_long_block_does_not_start_a_deck() {
    for plays in [false, true] {
        let mut t = Trial::new(&[SPEAKERS]);
        t.load(0, sound("a", 20.0, noise(1)), grid(120.0, 0.5));
        if plays {
            t.press(0, "play", Value::Null);
        }
        for _ in 0..20 {
            block(&mut t, 5000, false);
        }
        t.press(0, "play", Value::Null);
        block(&mut t, 64, false);
        assert_eq!(lose_and_return(&mut t), (json!("paused"), 0.0), "{plays}");
    }
}

#[test]
fn a9_a_new_system_output_that_cannot_be_used_leaves_the_music_alone() {
    let mut t = playing();
    // A headset with a microphone connects during a call. The speakers are still there.
    t.plug(&[("call", 1, 16_000), SPEAKERS]);
    wait(&mut t, LOOK);
    t.desk.tick();
    let state = t.desk.state();
    assert_eq!((&state["decks"][0]["state"], &state["output"]["id"]), (&json!("playing"), &json!("speakers")));
    assert!(state["note"]["text"].as_str().unwrap().ends_with("Decks stays on speakers."), "{state}");
    // The call ends, and the next one begins. It was said once.
    for rows in [&[SPEAKERS][..], &[("call", 1, 16_000), SPEAKERS]] {
        t.plug(rows);
        assert!(loudest(&t.run(1.2)[0]) > 0.4);
    }
    assert_eq!((&t.desk.state()["note"]["number"], t.opens()), (&state["note"]["number"], 1));
}

#[test]
fn b1_leaving_mix_while_a_file_opens_keeps_the_load() {
    let mut t = Trial::new(&[SPEAKERS]);
    let (song, file) = sound("a", 2.0, noise(1));
    let wish = t.desk.wish(0, Some(&song)).unwrap();
    t.ask("mixRest", json!({})).unwrap();
    t.run(0.7);
    assert!(t.bench.runs.lock().unwrap().is_none());
    assert_eq!(t.desk.load(0, wish, Ok((song, file))), Ok(true));
    let state = t.ask("mixOpen", json!({})).unwrap();
    assert_eq!((&state["decks"][0]["id"], &state["decks"][0]["busy"]), (&json!("a"), &json!(false)));
}

#[test]
fn b2_old_tracks_leave_memory() {
    let mut t = Trial::new(&[SPEAKERS]);
    let mut old = Vec::new();
    for i in 0..6 {
        let (song, file) = sound("a", 2.0, noise(i));
        old.push(Arc::downgrade(&file.track));
        t.load(0, (song, file), None);
        assert_eq!(old.iter().filter(|w| w.upgrade().is_some()).count(), 1);
    }
    let (song, file) = sound("b", 2.0, noise(9));
    let wish = t.desk.wish(0, Some(&song)).unwrap();
    t.desk.load(0, wish, Ok((song, file))).unwrap();
    t.ask("mixRest", json!({})).unwrap();
    t.run(0.7);
    assert!(t.bench.runs.lock().unwrap().is_none());
    assert!(old[5].upgrade().is_none(), "the track before stays in memory while Mix is closed");
}

#[test]
fn b3_odd_callbacks() {
    for rate in [44_100, 88_200, 192_000] {
        let (_remotes, _lates, mut rig) = rig(rate);
        for channels in [0, 1, 2, 3, 5, 64] {
            for frames in [0, 1, 7, 4095, 4096, 4097, 20_000] {
                let mut out = vec![0.0; frames * channels];
                for leaves in [None, Some(0), Some(1), Some(u64::MAX)] {
                    rig.fill(&mut out, channels, leaves, || 0);
                    rig.woke();
                    rig.fill(&mut out, channels, leaves, || 1 << 62);
                    assert!(out.iter().all(|n| *n == 0.0));
                }
            }
        }
        rig.fill(&mut [0.0; 5], 2, Some(3), || 5);
        rig.fill(&mut [0.0; 5], 9, Some(3), || 5);
    }
}

/// Each number says at which frame of the track it is.
fn ruler(i: usize) -> i16 {
    (i % 32_000) as i16
}

#[test]
fn b4_the_place_on_the_screen_is_the_one_in_the_speaker() {
    let mut worst = 0.0f64;
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 20.0, ruler), None);
    t.press(0, "play", Value::Null);
    let start = t.bench.now();
    let heard = t.run(0.5).swap_remove(0);
    let length = BLOCK as u64 * 1_000_000_000 / RATE as u64;
    for back in 0..40u64 {
        // The block that was asked for at `at` leaves one length later.
        let index = heard.len() - 1 - BLOCK - back as usize;
        let when =
            start + (index / BLOCK) as u64 * length + length + (index % BLOCK) as u64 * 1_000_000_000 / RATE as u64;
        let shown = t.desk.decks[0].remote.report(when).heard.position;
        let real = f64::from(heard[index]) * 2.0 * 32768.0;
        worst = worst.max((shown.rem_euclid(32_000.0) - real).abs());
    }
    assert!(worst < 5.0, "{worst} frames apart");
}

#[test]
fn b5_a_press_counts_from_the_hand_and_not_from_the_block() {
    let mut delays = Vec::new();
    for part in 0..16u64 {
        for age in [0u64, 1_000_000, 4_000_000] {
            let mut t = Trial::new(&[SPEAKERS]);
            t.load(0, sound("a", 4.0, |_| 20_000), None);
            t.run(1.0);
            let length = BLOCK as u64 * 1_000_000_000 / RATE as u64;
            // The hand moves inside the block that has just been made, and the message takes `age` longer.
            let when = t.bench.now() - length + part * length / 16;
            let blocks = age / length;
            let start = t.bench.now();
            for _ in 0..blocks {
                block(&mut t, BLOCK, false);
            }
            t.desk.request("mixPress", &json!({"deck": 0, "press": "play"}), when).unwrap();
            let heard = t.run(0.1).swap_remove(0);
            let onset =
                heard.iter().position(|n| *n != 0.0).unwrap() as f64 / RATE as f64 + (blocks * length) as f64 / 1e9;
            delays.push((onset - (when as f64 - start as f64) / 1e9) * 1000.0);
        }
    }
    let least = delays.iter().copied().fold(f64::MAX, f64::min);
    let most = delays.iter().copied().fold(f64::MIN, f64::max);
    assert!(most - least < 1.0, "from {least:.2} to {most:.2} ms");
}

pub(super) struct Dice(pub(super) u64);
impl Dice {
    pub(super) fn next(&mut self, of: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % of
    }
}

/// One random thing that a hand, a cable or the library does. The same dice give the same thing.
fn act(
    t: &mut Trial,
    dice: &mut Dice,
    secret: bool,
    (careful, effects): (bool, bool),
    log: &mut Vec<String>,
) -> [bool; 2] {
    let deck = dice.next(2);
    let mut started = [false; 2];
    let value = dice.next(1000) as f64 / 1000.0;
    let mut what = dice.next(100);
    // Without an output there is nothing to hear, so one is chosen soon.
    if t.bench.runs.lock().unwrap().is_none() && dice.next(3) == 0 {
        what = 76;
    }
    let seed = dice.next(1 << 20) as u32;
    if careful && what >= 74 {
        // Nothing waits when an output goes.
        for _ in 0..80 {
            block(t, BLOCK, false);
        }
        t.desk.tick();
    }
    const EFFECTS: [&str; 7] = ["filter", "echo", "reverb", "echoAmount", "echoBeats", "reverbAmount", "reverbLength"];
    let (op, args) = match what {
        12..=48 if effects && dice.next(3) == 0 => {
            let name = EFFECTS[dice.next(7)];
            // Echoes of up to a second. Longer ones hardly come back before the next thing happens.
            let value = match name {
                "filter" => value * 2.0 - 1.0,
                "echoBeats" => value * 2.0,
                _ => value,
            };
            ("mixTurn", json!({"deck": deck, "control": name, "value": value}))
        }
        0..=16 => ("mixPress", json!({"deck": deck, "press": "play"})),
        17..=21 => ("mixPress", json!({"deck": deck, "press": "cueDown"})),
        22..=28 => ("mixPress", json!({"deck": deck, "press": "cueUp"})),
        29..=31 => ("mixPress", json!({"deck": deck, "press": "bend", "value": (value - 0.5) * 0.1})),
        32..=33 => ("mixPress", json!({"deck": deck, "press": "bend", "value": 0.0})),
        34..=35 => ("mixPress", json!({"deck": deck, "press": "tempo", "value": (value - 0.5) * 0.3})),
        36..=38 => ("mixPress", json!({"deck": deck, "press": "loop", "value": ([0.25, 1.0, 4.0][dice.next(3)])})),
        39..=40 => ("mixPress", json!({"deck": deck, "press": "loopExit"})),
        41..=43 => ("mixPress", json!({"deck": deck, "press": "jump", "value": ([-1.0, 1.0, 4.0][dice.next(3)])})),
        44..=47 => ("mixPress", json!({"deck": deck, "press": "seek", "value": value * 3.0})),
        48 => ("mixPress", json!({"deck": deck, "press": "keyLock", "value": value > 0.5})),
        49..=53 => ("mixTurn", json!({"deck": deck, "control": "cue", "value": f64::from(u8::from(value > 0.3))})),
        54..=57 => (
            "mixTurn",
            json!({"deck": deck, "control": (["gain", "low", "mid", "high"][dice.next(4)]), "value": value * 2.0 - 1.0}),
        ),
        58 => (
            "mixTurn",
            json!({"deck": 0, "control": (["fader", "blend", "main", "phones"][dice.next(4)]), "value": value}),
        ),
        59..=66 => {
            // Another track, if the deck is free.
            let rate = [8_000, 44_100, 48_000, 96_000][dice.next(4)];
            let new = rated(rate, 3, seed, deck == 0 || secret);
            let mut song = new.0;
            song.grid = grid(120.0, value);
            let wish = t.desk.wish(deck, Some(&song));
            let done = wish.and_then(|wish| t.desk.load(deck, wish, Ok((song, new.1))));
            log.push(format!("load {deck}: {done:?}"));
            return started;
        }
        67..=73 => {
            let to = ["room", "phones", "split", "separate"][dice.next(4)];
            // Sometimes the answer is about the output before this one.
            ("mixListen", json!({"to": to, "alone": t.desk.opened - u64::from(dice.next(4) == 0 && t.desk.opened > 0)}))
        }
        74..=78 => ("mixOutput", json!({"id": (["", "headphones", "speakers", "interface"][dice.next(4)])})),
        79..=84 => {
            let rows = [
                &[PHONES, SPEAKERS, FOUR][..],
                &[SPEAKERS, PHONES],
                &[FOUR],
                &[],
                &[("interface", 2, 48_000)],
                &[PHONES],
                &[("interface", 4, 96_000), ("headphones", 2, 44_100)],
                &[("interface", 6, 48_000), PHONES, SPEAKERS],
            ];
            let rows = rows[dice.next(8)];
            log.push(format!("plug {rows:?}"));
            t.plug(rows);
            wait(t, LOOK);
            t.desk.tick();
            return started;
        }
        85..=87 if !careful => ("mixRest", json!({})),
        88 => ("mixClose", json!({})),
        85..=95 => ("mixOpen", json!({})),
        96..=97 => {
            t.desk.regrid("n", grid(90.0 + value * 60.0, value));
            return started;
        }
        _ => {
            t.desk.release();
            return started;
        }
    };
    // A message can be on its way for a while.
    let when = t.bench.now() - dice.next(100) as u64 * dice.next(2) as u64 * 1_000_000;
    let said = t.desk.alone && !t.desk.shared.slept();
    let result = t.desk.request(op, &args, when);
    if op == "mixListen" && result.is_ok() && t.listen().shares() {
        assert!(said || args["alone"] == t.desk.opened, "an old answer counted: {args}");
    }
    log.push(format!("{op} {args}: {}", result.is_ok()));
    if result.is_ok() && op == "mixPress" && (args["press"] == "play" || args["press"] == "cueDown") {
        started[deck] = true;
    }
    started
}

/// A few on every run. More when somebody looks for something.
pub(super) fn seeds(few: u64) -> u64 {
    std::env::var("DECKS_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(few)
}

/// Every script stands alone, so they run side by side.
fn random(careful: bool, effects: bool, all: u64) {
    std::thread::scope(|scope| {
        for part in 0..4 {
            scope.spawn(move || scripts((careful, effects), part * all / 4..(part + 1) * all / 4));
        }
    });
}

fn scripts(careful: (bool, bool), seeds: std::ops::Range<u64>) {
    let mut wrong: Vec<String> = Vec::new();
    for seed in seeds.clone() {
        let mut dice = [Dice(seed), Dice(seed)];
        let mut twins = [true, false].map(|secret| {
            let mut t = Trial::new(&[PHONES, SPEAKERS, FOUR]);
            t.load(0, sound("n", 3.0, noise(1)), grid(120.0, 0.5));
            t.load(1, if secret { sound("b", 3.0, noise(2)) } else { sound("b", 3.0, silence) }, grid(120.0, 0.5));
            t.turn("cue", 1, 1.0);
            t.turn("phones", 0, 1.0);
            t.bench.early.store(0, Ordering::Relaxed);
            t
        });
        let mut logs = [Vec::new(), Vec::new()];
        // Whether each deck was started by a hand since the last time that the output went away.
        let mut armed = [false; 2];
        let mut changing = 0.0f64;
        let (mut quiet, mut silent) = (0.0f64, false);
        let mut opens = twins[0].opens();
        // An output went away, and nobody has chosen another one yet.
        let mut lost = false;
        let mut found = None;
        'script: for step in 0..500 {
            if dice[0].next(4) == 0 {
                dice[1].next(4);
                let old = twins[0].listen();
                // Outside the Mix view, silent decks close the output, and nothing is lost.
                let ran = twins[0].desk.open && twins[0].bench.runs.lock().unwrap().is_some();
                for (i, t) in twins.iter_mut().enumerate() {
                    let started = act(t, &mut dice[i], i == 0, careful, &mut logs[i]);
                    if i == 0 {
                        for (armed, started) in armed.iter_mut().zip(started) {
                            *armed |= started;
                        }
                    }
                }
                assert_eq!(logs[0].last(), logs[1].last(), "seed {seed}, step {step}: the twins do different things");
                if twins[0].listen() != old {
                    changing = 0.0115;
                }
                let gone = twins[0].bench.runs.lock().unwrap().is_none();
                let now = twins[0].opens();
                if gone {
                    armed = [false; 2];
                }
                let last = logs[0].last().map_or("", String::as_str);
                if last.starts_with("mixOutput") {
                    lost = gone;
                } else if ran && gone && last.starts_with("plug") {
                    lost = true;
                }
                if now != opens {
                    (opens, changing) = (now, 0.0);
                    if lost || twins[0].listen().shares() {
                        found = Some(format!("step {step}: an output opened by itself, or with the headphones mix"));
                        break 'script;
                    }
                }
                for (deck, armed) in armed.into_iter().enumerate() {
                    let state = twins[0].deck(deck)["state"].clone();
                    if !armed && (state == "playing" || state == "cueing") {
                        found = Some(format!("step {step}: deck {deck} is {state} by itself"));
                        break 'script;
                    }
                }
            } else {
                dice[1].next(4);
            }
            let frames = [BLOCK, BLOCK, BLOCK, 64, 1, 512, 5000][dice[0].next(7)];
            dice[1].next(7);
            let slept = dice[0].next(200) == 0;
            dice[1].next(200);
            let mut listen = twins[0].listen();
            if slept {
                // Everything begins again, and the headphones mix on a shared output doesn't.
                changing = 0.0;
                listen = if listen.shares() { Listen::Room } else { listen };
            }
            let [one, two] = &mut twins;
            let (Some((channels, a)), Some((_, b))) = (block(one, frames, slept), block(two, frames, slept)) else {
                armed = [false; 2];
                continue;
            };
            let rate = f64::from(one.bench.runs.lock().unwrap().as_ref().unwrap().0.rate);
            if a.iter().any(|n| !n.is_finite() || n.abs() > 0.8907) {
                found = Some(format!("step {step}: too loud, {}", loudest(&a)));
                break;
            }
            // On four outputs or more, nothing that anybody does may change this, not even for one number.
            let fixed = channels > 3;
            let room = |c: usize| match listen {
                _ if fixed && c < 2 => true,
                Listen::Room => true,
                Listen::Phones => false,
                Listen::Split => c == 1,
                Listen::Separate => c < 2,
            };
            let settled = (changing * rate).max(0.0) as usize;
            for (i, (a, b)) in a.chunks(channels).zip(b.chunks(channels)).enumerate() {
                if (0..channels).any(|c| (i >= settled || fixed && c < 2) && room(c) && a[c] != b[c]) {
                    found =
                        Some(format!("step {step}, frame {i}: the cued deck is in the room, {listen:?} on {channels}"));
                    break 'script;
                }
            }
            changing = (changing - frames as f64 / rate).max(0.0);
            one.desk.tick();
            two.desk.tick();
            if one.opens() != opens {
                (opens, changing) = (one.opens(), 0.0);
                if lost || one.listen().shares() {
                    found = Some(format!("step {step}: a look opened an output, or with the headphones mix"));
                    break;
                }
            }
            // The EQ rings on for longer, far below anything that can be heard.
            let sounds = loudest(&a) > 0.001;
            // It counts from the end of the first block after which they said so.
            quiet += frames as f64 / rate;
            if one.desk.sounding().load(Ordering::Acquire) {
                (quiet, silent) = (0.0, false);
            } else if !silent {
                (quiet, silent) = (0.0, true);
            }
            // The echo and the reverb go on after the deck. Then only a sound that nobody started is a fault.
            if careful.1 && armed == [false; 2] && loudest(&a) > 0.0 {
                found = Some(format!("step {step}: sound, and nobody has pressed Play on this output"));
                break;
            }
            if !careful.1 && sounds && quiet > 0.015 + frames as f64 / rate {
                found = Some(format!("step {step}: sound, and the decks say that they are silent for {quiet} s"));
                break;
            }
        }
        if let Some(found) = found {
            let last = logs[0].iter().rev().take(5).rev().cloned().collect::<Vec<_>>().join(" | ");
            wrong.push(format!("seed {seed}, {found} after {last}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {seeds:?}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn c1_random_hands_and_cables() {
    random(false, false, seeds(12));
}

#[test]
fn c2_random_hands_and_cables_with_time_before_each_change() {
    random(true, false, seeds(12));
}

#[test]
fn c5_random_hands_on_the_effects_too() {
    random(false, true, seeds(12));
}

/// Low tones, so that any step in the sound is a fault of the program.
#[test]
fn c3_random_hands_never_click() {
    let mut wrong = Vec::new();
    for seed in 0..seeds(10) {
        let mut dice = Dice(1000 + seed);
        let mut t = Trial::new(&[PHONES]);
        t.load(0, sound("a", 20.0, sine(40.0)), grid(120.0, 0.5));
        t.load(1, sound("b", 20.0, sine(55.0)), grid(120.0, 0.5));
        t.turn("cue", 1, 1.0);
        t.turn("phones", 0, 1.0);
        let mut last = 0.0f32;
        let mut worst = (0.0f32, String::new());
        let mut log = vec![String::new()];
        for _ in 0..800 {
            if dice.next(6) == 0 {
                let deck = dice.next(2);
                let value = dice.next(1000) as f64 / 1000.0;
                let (op, args) = match dice.next(14) {
                    0..=2 => ("mixPress", json!({"deck": deck, "press": "play"})),
                    3 => ("mixPress", json!({"deck": deck, "press": "cueDown"})),
                    4 => ("mixPress", json!({"deck": deck, "press": "cueUp"})),
                    5 => ("mixPress", json!({"deck": deck, "press": "seek", "value": value * 15.0})),
                    6 => ("mixPress", json!({"deck": deck, "press": "loop", "value": 1.0})),
                    7 => ("mixPress", json!({"deck": deck, "press": "loopExit"})),
                    8 => ("mixTurn", json!({"deck": deck, "control": "fader", "value": value})),
                    9 => ("mixTurn", json!({"deck": deck, "control": "low", "value": value * 2.0 - 1.0})),
                    10 => ("mixTurn", json!({"deck": deck, "control": "cue", "value": value})),
                    11 => ("mixPress", json!({"deck": deck, "press": "bend", "value": 0.02})),
                    _ => ("mixListen", t.said(["room", "phones", "split"][dice.next(3)])),
                };
                let _ = t.ask(op, args.clone());
                log.push(format!("{op} {args}"));
            }
            let (_, out) = block(&mut t, BLOCK, false).unwrap();
            t.desk.tick();
            for n in out.iter().step_by(2) {
                if (n - last).abs() > worst.0 {
                    worst = ((n - last).abs(), log.iter().rev().take(3).cloned().collect::<Vec<_>>().join(" < "));
                }
                last = *n;
            }
        }
        if worst.0 > 0.03 {
            wrong.push(format!("seed {seed}: a step of {} after {}", worst.0, worst.1));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The real thread and a card with its own thread. Everybody hurries, and nobody may hang. A Mac has no pretend card.
#[cfg(not(target_os = "macos"))]
#[test]
fn c4_everything_at_once() {
    use std::sync::mpsc;
    let (done, ended) = mpsc::channel();
    std::thread::spawn(move || {
        let mut desk = Desk::new(Box::new(crate::mix::pretend::System));
        let (songs, stop) = (desk.songs(), Arc::new(AtomicBool::new(false)));
        let watching = stop.clone();
        // The library, and the window that asks whether a deck sounds.
        let library = std::thread::spawn(move || {
            while !watching.load(Ordering::Relaxed) {
                let songs = songs.lock().unwrap();
                std::hint::black_box(songs.on.iter().chain(&songs.coming).flatten().count());
            }
        });
        let mut dice = Dice(5);
        desk.request("mixOpen", &json!({}), 0).unwrap();
        for i in 0..400 {
            let now = crate::mix::now();
            let deck = dice.next(2);
            match dice.next(10) {
                0 => {
                    let id = ["", "ears", "speakers", "interface", "call"][dice.next(5)];
                    let _ = desk.request("mixOutput", &json!({"id": id}), now);
                }
                1 => {
                    let (device, plugged) = (["ears", "speakers"][dice.next(2)], dice.next(2) == 0);
                    crate::mix::test(&json!({"device": device, "plugged": plugged}));
                }
                2 => {
                    let new = sound("x", 0.5, noise(i));
                    if let Ok(wish) = desk.wish(deck, Some(&new.0)) {
                        let _ = desk.load(deck, wish, Ok(new));
                    }
                }
                3 => drop(desk.request(["mixRest", "mixOpen", "mixClose"][dice.next(3)], &json!({}), now)),
                4 => drop(desk.state()),
                _ => drop(desk.request("mixPress", &json!({"deck": deck, "press": "play"}), now)),
            }
            desk.tick();
        }
        stop.store(true, Ordering::Relaxed);
        library.join().unwrap();
        drop(desk);
        done.send(()).unwrap();
    });
    ended.recv_timeout(std::time::Duration::from_secs(60)).expect("something hangs");
}

#[test]
fn d1_a_lost_output_keeps_the_place_of_the_other_deck() {
    let mut t = cueing(&[PHONES], noise(2));
    t.press(1, "play", Value::Null);
    t.run(0.1);
    let place = t.place(0);
    // Deck B starts again, and the cable goes before the card has seen it.
    t.press(1, "play", Value::Null);
    t.plug(&[]);
    wait(&mut t, LOOK);
    t.desk.tick();
    let on = (t.place(0) - place) / RATE as f64;
    assert!(on < 0.1, "deck A went on for {on} s that nobody heard");
}

#[test]
fn d2_no_number_stops_the_desk() {
    let numbers = [0.0, -0.0, 1e-300, 1e300, -1e300, 0.03, 64.0, 65.0, 1e9, -1.0, f64::from(f32::MAX) * 10.0];
    for g in [None, grid(1000.0, 86_400.0), grid(1.0, 0.0), grid(120.0, 1.0)] {
        let mut t = Trial::new(&[FOUR]);
        t.load(0, sound("a", 1.0, noise(1)), g);
        for press in ["play", "cueDown", "cueUp", "bend", "tempo", "keyLock", "quantize", "loop", "loopHalve", "seek"]
            .into_iter()
            .chain(["loopDouble", "jump", "loopExit", "nothing", ""])
        {
            for value in numbers.map(|n| json!(n)).into_iter().chain([Value::Null, json!("1"), json!([]), json!(true)])
            {
                for deck in [json!(0), json!(1), json!(2), json!(-1), Value::Null] {
                    let _ = t.ask("mixPress", json!({"deck": deck, "press": press, "value": value}));
                    let _ = t.ask("mixTurn", json!({"deck": deck, "control": "low", "value": value}));
                    let _ = t.ask("mixListen", json!({"to": value}));
                }
                block(&mut t, 700, false);
                let state = t.desk.state();
                assert!(state["decks"][0]["position"].as_f64().is_some_and(|p| (0.0..=1.01).contains(&p)), "{state}");
            }
        }
    }
}

/// A headphones cable out of a device that then plays through its speakers: it stays the same device for the card. The
/// card of the Mac is told, some time after it happened. This is the worst case, when nobody says anything: the next look
/// ends it, 50 ms later here, and up to 150 with the real thread. What came before that was heard by everybody, and no program can take it
/// back.
#[test]
fn d3_a_change_that_nobody_announces_ends_at_the_next_look() {
    let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
    t.press(0, "play", Value::Null);
    t.hear("phones");
    t.run(0.2);
    // The device goes on asking for sound, under another name, as with another source.
    t.plug(&[("headphones#speakers", 2, 48_000)]);
    let mut heard = 0;
    while let Some((_, out)) = block(&mut t, BLOCK, false) {
        heard += usize::from(loudest(&out) > 0.0) * BLOCK;
        t.desk.tick();
    }
    assert!((1..=60).contains(&(heard / 48)), "{} ms of the headphones mix after the change", heard / 48);
    t.waits(&[("headphones#speakers", 2, 48_000)]);
    t.choose("headphones#speakers");
    t.press(1, "play", Value::Null);
    assert_eq!((t.listen(), loudest(&t.run(0.5)[0])), (Listen::Room, 0.0));
}

/// Another output at any moment, also in the middle of a switch of what is heard, with the room as the first thing.
#[test]
fn d4_the_old_choice_never_comes_back() {
    for seed in 0..30 {
        let mut dice = Dice(seed);
        let mut t = cueing(&[PHONES, OTHER, SPEAKERS], noise(2));
        t.press(0, "play", Value::Null);
        t.run(0.1);
        for _ in 0..20 {
            t.hear(["phones", "split"][dice.next(2)]);
            for _ in 0..dice.next(6) {
                block(&mut t, BLOCK, false);
            }
            let to = (["headphones", "other", "speakers"][dice.next(3)], ["phones", "split"][dice.next(2)]);
            let same = t.desk.state()["output"]["id"] == to.0;
            let _ = t.ask("mixOutput", json!({"id": to.0}));
            let kept = t.listen() != Listen::Room;
            assert_eq!(same, kept, "{to:?}");
            if !kept {
                assert_eq!(loudest(&t.run(0.05)[0]), 0.0, "{to:?}");
            }
        }
    }
}

/// The window's own check, with the real thread in between.
#[test]
fn d5_the_preview_waits_for_a_deck_that_was_asked_first() {
    let mix = crate::mix::Mix::start();
    let mut passed = 0;
    static ANSWERS: AtomicU64 = AtomicU64::new(0);
    fn deliver(_: Value) {
        ANSWERS.fetch_add(1, Ordering::Relaxed);
    }
    let request = |op: &str, args: Value| crate::Request::new(1, 1, op, args, deliver);
    let answers = |n: u64| {
        while ANSWERS.load(Ordering::Relaxed) < n {
            std::thread::yield_now();
        }
    };
    mix.page(request("mixOpen", json!({})));
    answers(1);
    let song = sound("a", 1.0, noise(1)).0;
    let path = write(RATE as u32, 30, 1, true);
    let source = crate::audio::Source::snapshot(&path).unwrap();
    mix.song(request("mixLoad", json!({"deck": 0})), Ok((source, song)));
    answers(2);
    fs::remove_file(path).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    for i in 0..20 {
        // As in `App::request`: the press goes on its way, and then a preview is asked for.
        mix.page(request("mixPress", json!({"deck": 0, "press": "play"})));
        passed += usize::from(!mix.sounding());
        answers(3 + 2 * i);
        std::thread::sleep(std::time::Duration::from_millis(60));
        mix.page(request("mixPress", json!({"deck": 0, "press": "play"})));
        answers(4 + 2 * i);
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    assert_eq!(passed, 0, "of 20 previews may start next to a deck");
}

pub(super) fn write(rate: u32, seconds: u32, seed: u32, loud: bool) -> PathBuf {
    static FILES: AtomicU64 = AtomicU64::new(0);
    let file = format!("decks-attack-{}-{}.wav", std::process::id(), FILES.fetch_add(1, Ordering::Relaxed));
    let path = std::env::temp_dir().join(file);
    let frames = seconds * rate;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + frames * 4).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 4).to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend((frames * 4).to_le_bytes());
    let mut next = noise(seed);
    wav.extend((0..frames as usize * 2).map(|i| if loud { next(i) } else { 0 }).flat_map(i16::to_le_bytes));
    fs::write(&path, wav).unwrap();
    path
}

/// Noise in a file of another rate.
pub(super) fn rated(rate: u32, seconds: u32, seed: u32, loud: bool) -> (Song, Decoding) {
    let path = write(rate, seconds, seed, loud);
    let file = deck_decode::open(&path).unwrap();
    while file.track.len().is_none() {
        std::thread::yield_now();
    }
    fs::remove_file(path).unwrap();
    let song =
        Song { id: "n".into(), title: String::new(), artist: String::new(), seconds: seconds.into(), grid: None };
    (song, file)
}

/// Two fast decks with key lock, files and card at high rates, and a hand on many controls.
#[test]
#[ignore = "measures time, and other work on the machine counts too"]
fn e1_the_slowest_block() {
    let mut t = Trial::new(&[("fast", 8, 192_000)]);
    for deck in 0..2 {
        t.load(deck, rated(96_000, 8, 1 + deck as u32, true), grid(120.0, 0.0));
        t.press(deck, "tempo", json!(0.16));
        t.press(deck, "play", Value::Null);
        t.turn("low", deck, 0.7);
        t.turn("cue", deck, 1.0);
        t.press(deck, "loop", json!(0.25));
    }
    let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    let mut out = vec![0.0; 256 * 8];
    let mut took = Vec::new();
    for i in 0..3000 {
        if i % 50 == 0 {
            t.press(i / 50 % 2, "bend", json!((i % 7) as f64 * 0.01));
        }
        let start = std::time::Instant::now();
        let now = t.bench.now();
        stage.fill(&mut out, 8, false, Some(now + 2_000_000), || now);
        took.push(start.elapsed().as_nanos() as f64 / (256.0 / 192_000.0 * 1e9));
        t.bench.clock.fetch_add(1_333_333, Ordering::Relaxed);
    }
    took.sort_by(f64::total_cmp);
    assert!(
        took[2970] < 1.0,
        "part of the time of a block: half {}, 99% {}, most {}",
        took[1500],
        took[2970],
        took[2999]
    );
}

/// Up to the last song on both decks, only the names count, and nothing comes from a song that was replaced.
#[test]
#[allow(clippy::type_complexity)]
fn e2_wishes_corrections_and_presses_in_any_order() {
    for seed in 0..40 {
        let mut dice = Dice(77 + seed);
        let mut t = Trial::new(&[SPEAKERS]);
        // The library: each song has one grid, and a correction changes it for all.
        let mut grids = [120.0f64; 4];
        let mut waiting: Vec<(usize, u64, usize, f64, (Song, Decoding))> = Vec::new();
        let mut newest = [0u64; 2];
        let mut on = [None; 2];
        for _ in 0..60 {
            match dice.next(5) {
                0 | 1 => {
                    let (deck, which) = (dice.next(2), dice.next(4));
                    let name = ["w", "x", "y", "z"][which];
                    let (mut song, file) = sound(name, 1.0, silence);
                    song.grid = grid(grids[which], 0.0);
                    if let Ok(wish) = t.desk.wish(deck, Some(&song)) {
                        newest[deck] = wish;
                        waiting.push((deck, wish, which, grids[which], (song, file)));
                    }
                }
                2 if !waiting.is_empty() => {
                    let (deck, wish, which, _, ready) = waiting.swap_remove(dice.next(waiting.len()));
                    let done = t.desk.load(deck, wish, Ok(ready)).unwrap();
                    assert_eq!(done, newest[deck] == wish, "seed {seed}");
                    if done {
                        on[deck] = Some(which);
                    }
                }
                3 => {
                    let which = dice.next(4);
                    grids[which] = 60.0 + dice.next(100) as f64;
                    t.desk.regrid(["w", "x", "y", "z"][which], grid(grids[which], 0.0));
                }
                _ => drop(t.run(0.02)),
            }
            for (deck, on) in on.into_iter().enumerate() {
                let state = t.deck(deck);
                let Some(on) = on else { continue };
                assert_eq!(state["id"], ["w", "x", "y", "z"][on], "seed {seed}");
                assert_eq!(state["grid"]["bpm"], grids[on], "seed {seed}");
            }
        }
    }
}
