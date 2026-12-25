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
