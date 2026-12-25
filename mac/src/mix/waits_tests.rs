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
fn short(t: &mut Trial, slow: Slow, number: usize) -> Vec<f32> {
    if !matches!(slow, Slow::Clock) {
        return block(t, 64, false).unwrap().1;
    }
    let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    let mut out = vec![0.0; 64 * row.channels];
    let now = t.bench.now();
    let leaves = now + 2_000_000 + number as u64 * 7_919 % 11 * 30_000_000;
    stage.fill(&mut out, row.channels, false, Some(leaves), || now);
    // The clock jumps too, so the old one is impossible.
    t.bench.clock.fetch_add(400_000_000, Ordering::Relaxed);
    out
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
                    before = before.max(loudest(&short(&mut t, slow, number)));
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

/// Each song is one steady number, one above 0 and the next one below. A deck only turns it up and down, so each number that
/// comes out says which song it is from. Everything that can make a press wait happens in any order.
#[test]
fn f3_only_the_song_on_the_deck_is_heard_and_only_after_a_press() {
    let mut loads = 0;
    for seed in 0..seeds(60) {
        let mut dice = Dice(4000 + seed);
        let mut t = Trial::new(&[SPEAKERS]);
        let (mut armed, mut coming) = (false, None);
        // A song that was paused falls for 10 ms, and the mixer makes everything 1.5 ms later. A new one can come meanwhile.
        let mut falls = 0;
        // Which side of 0 the song on the deck is on.
        let mut side = -1.0;
        let mut log = Vec::new();
        for step in 0..400 {
            match dice.next(12) {
                0 | 1 => armed |= t.ask("mixPress", json!({"deck": 0, "press": "play"})).is_ok(),
                2 => armed |= t.ask("mixPress", json!({"deck": 0, "press": "cueDown"})).is_ok(),
                3 => t.press(0, "cueUp", Value::Null),
                4 | 5 => {
                    let new = -side;
                    let (song, file) = sound("n", 0.2, |_| (new * 20_000.0) as i16);
                    if let Ok(wish) = t.desk.wish(0, Some(&song)) {
                        coming = Some((wish, song, file));
                    }
                }
                6 | 7 => {
                    if let Some((wish, song, file)) = coming.take()
                        && t.desk.load(0, wish, Ok((song, file))) == Ok(true)
                    {
                        (side, falls, armed) = (-side, RATE * 12 / 1000, false);
                        loads += 1;
                        log.push(format!("{step}: load"));
                    }
                }
                8 if dice.next(6) == 0 => {
                    t.plug(&[]);
                    wait_for_a_look(&mut t);
                    t.plug(&[SPEAKERS]);
                    t.choose("speakers");
                    (armed, falls) = (false, 0);
                    log.push(format!("{step}: lost"));
                }
                9 if dice.next(4) == 0 => drop(t.sleep()),
                _ => {}
            }
            for number in 0..dice.next(4) {
                let out = match dice.next(8) {
                    0 => block(&mut t, 5000, false).unwrap().1,
                    1 | 2 => short(&mut t, Slow::Clock, number),
                    _ => short(&mut t, Slow::Blocks, number),
                };
                t.desk.tick();
                for (i, n) in out.iter().enumerate() {
                    assert!(
                        i / 2 < falls || *n == 0.0 || armed && n * side > 0.0,
                        "seed {seed}, step {step}: {n} from side {side}, armed {armed}, after {log:?}"
                    );
                }
                falls = falls.saturating_sub(out.len() / 2);
            }
        }
    }
    assert!(loads > 100, "only {loads} songs were loaded");
}

/// More than 34 minutes in one click is too long to count in seconds.
#[test]
fn f4_a_click_far_into_a_long_song_without_beats() {
    let mut t = Trial::new(&[SPEAKERS]);
    let (mut song, sound) = super::attack::rated(8_000, 2400, 1, false);
    song.grid = None;
    let wish = t.desk.wish(0, Some(&song)).unwrap();
    assert_eq!(t.desk.load(0, wish, Ok((song, sound))), Ok(true));
    t.run(0.1);
    for to in [2300.5, 1.25, 2399.0] {
        t.press(0, "seek", json!(to));
        t.run(0.1);
        assert!((t.place(0) / 8000.0 - to).abs() < 0.001, "{to}: {}", t.place(0) / 8000.0);
    }
}

/// Nobody asks for sound any more, and then the desk looks.
fn wait_for_a_look(t: &mut Trial) {
    t.wait(LOOK);
    assert!(t.bench.runs.lock().unwrap().is_none());
}
