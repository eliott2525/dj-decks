//! A press can wait in the engine: for the end of a long block, or until the clock of the card can be trusted again. What
//! happens meanwhile must never let it do something else than the hand meant.
use super::attack::{Dice, block, seeds};
use super::*;

/// How a card can make a press wait.
#[derive(Clone, Copy, Debug)]
enum Slow {
    /// Never for longer than usual.
    No,
    /// Long blocks before, and short ones now. macOS does this when another app opens and closes.
    Blocks,
    /// The card says something else about its time with each block.
    Clock,
}

/// One short block, after what `slow` did before the press.
fn short(t: &mut Trial, slow: Slow, number: usize) -> f32 {
    if !matches!(slow, Slow::Clock) {
        return loudest(&block(t, 64, false).unwrap().1);
    }
    let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    let mut out = vec![0.0; 64 * row.channels];
    let now = t.bench.now();
    let leaves = now + 2_000_000 + number as u64 * 7_919 % 11 * 30_000_000;
    stage.fill(&mut out, row.channels, false, Some(leaves), || now);
    // The clock jumps too, so the old one is impossible.
    t.bench.clock.fetch_add(400_000_000, Ordering::Relaxed);
    loudest(&out)
}

/// Deck A has a song that would be heard, and stands still.
fn ready(slow: Slow) -> Trial {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("old", 6.0, noise(1)), grid(120.0, 0.5));
    if matches!(slow, Slow::Blocks) {
        for _ in 0..20 {
            block(&mut t, 5000, false);
        }
    }
    t.desk.tick();
    t
}

#[test]
fn f1_a_song_that_was_replaced_is_never_heard() {
    let mut wrong = Vec::new();
    let mut replaced = 0;
    for slow in [Slow::No, Slow::Blocks, Slow::Clock] {
        for presses in [&["play"][..], &["cueDown"], &["cueDown", "cueUp"], &["play", "play"], &["seek", "play"]] {
            for wait in (0..12).chain((12..100).step_by(8)) {
                let mut t = ready(slow);
                // The file was chosen before the press, and is open after it.
                let (song, file) = sound("new", 1.0, silence);
                let wish = t.desk.wish(0, Some(&song)).unwrap();
                for press in presses {
                    t.press(0, press, json!(2.0));
                }
                let mut before = 0.0f32;
                for number in 0..wait {
                    before = before.max(short(&mut t, slow, number));
                    t.desk.tick();
                }
                let done = t.desk.load(0, wish, Ok((song, file)));
                if done == Ok(true) {
                    replaced += 1;
                    let heard = loudest(&t.run(0.5)[0]);
                    // What had begun before may fall for 10 ms.
                    if heard > 0.0 && before == 0.0 || t.deck(0)["state"] != "paused" {
                        wrong.push(format!("{slow:?}, {presses:?}, {wait} blocks: {heard} of the old song"));
                    }
                } else {
                    assert_eq!(done, Err(playing(0)));
                    assert_eq!(t.deck(0)["id"], "old");
                }
            }
        }
    }
    assert!(replaced > 10, "only {replaced} songs were replaced");
    assert!(wrong.is_empty(), "{} times:\n{}", wrong.len(), wrong.join("\n"));
}

/// Two clicks on the overview, when the first one still waits: the second one counts from where the first one goes.
#[test]
fn f2_two_clicks_go_to_the_last_one_however_long_they_wait() {
    let mut wrong = Vec::new();
    for slow in [Slow::No, Slow::Blocks, Slow::Clock] {
        for between in (0..12).chain((12..100).step_by(8)) {
            let mut t = ready(slow);
            t.press(0, "seek", json!(4.0));
            for number in 0..between {
                short(&mut t, slow, number);
            }
            t.press(0, "seek", json!(2.0));
            t.run(0.3);
            let place = t.place(0) / RATE as f64;
            if (place - 2.0).abs() > 0.01 {
                wrong.push(format!("{slow:?}, {between} blocks apart: {place}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} times:\n{}", wrong.len(), wrong.join("\n"));
}

/// Songs that are one steady number, so each number that comes out says which song it is from. Everything that can make a
/// press wait happens in any order.
#[test]
fn f3_only_the_song_on_the_deck_is_heard_and_only_after_a_press() {
    let mut wrong = Vec::new();
    let mut loads = 0;
    for seed in 0..seeds(60) {
        let mut dice = Dice(4000 + seed);
        let mut t = Trial::new(&[SPEAKERS]);
        // The loudest number that may come out: half of what is in the file.
        let level = |number: i16| f32::from(number) / 65_536.0 + 1e-6;
        let (mut most, mut armed, mut coming) = (0.0f32, false, None);
        // A song that was paused falls for 10 ms, and the mixer makes everything 1.5 ms later. A new one can come meanwhile.
        let (mut old, mut falls) = (0.0f32, 0);
        let mut log = Vec::new();
        for step in 0..400 {
            match dice.next(12) {
                0 | 1 => armed |= t.ask("mixPress", json!({"deck": 0, "press": "play"})).is_ok(),
                2 => armed |= t.ask("mixPress", json!({"deck": 0, "press": "cueDown"})).is_ok(),
                3 => t.press(0, "cueUp", Value::Null),
                4 | 5 => {
                    let number = 1000 + 1000 * dice.next(25) as i16;
                    let (song, file) = sound("n", 0.5, |_| number);
                    if let Ok(wish) = t.desk.wish(0, Some(&song)) {
                        coming = Some((wish, number, song, file));
                    }
                    log.push(format!("{step}: wish {number}"));
                }
                6 | 7 => {
                    if let Some((wish, number, song, file)) = coming.take()
                        && t.desk.load(0, wish, Ok((song, file))) == Ok(true)
                    {
                        (old, falls) = (if falls > 0 { old.max(most) } else { most }, RATE * 12 / 1000);
                        (most, armed) = (level(number), false);
                        loads += 1;
                        log.push(format!("{step}: load {number}"));
                    }
                }
                8 if dice.next(6) == 0 => {
                    t.plug(&[]);
                    wait_for_a_look(&mut t);
                    t.plug(&[SPEAKERS]);
                    t.choose("speakers");
                    (armed, falls) = (false, 0);
                }
                9 if dice.next(4) == 0 => drop(t.sleep()),
                _ => {}
            }
            for number in 0..dice.next(4) {
                let (frames, heard) = match dice.next(8) {
                    0 => (5000, loudest(&block(&mut t, 5000, false).unwrap().1)),
                    1 | 2 => (64, short(&mut t, Slow::Clock, number)),
                    _ => (64, short(&mut t, Slow::Blocks, number)),
                };
                t.desk.tick();
                let may = if armed { most } else { 0.0 }.max(if falls > 0 { old } else { 0.0 });
                falls = falls.saturating_sub(frames);
                if heard > may {
                    let last = log.iter().rev().take(3).cloned().collect::<Vec<_>>().join(" < ");
                    wrong.push(format!("seed {seed}, step {step}: {heard} and not {may}, armed {armed} < {last}"));
                }
            }
            if wrong.len() > 5 {
                panic!("{}", wrong.join("\n"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} times:\n{}", wrong.len(), wrong.join("\n"));
    assert!(loads > 100, "only {loads} songs were loaded");
}

/// Nobody asks for sound any more, and then the desk looks.
fn wait_for_a_look(t: &mut Trial) {
    t.wait(LOOK);
    assert!(t.bench.runs.lock().unwrap().is_none());
}
