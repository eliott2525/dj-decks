//! The numbers about late blocks. They decide what the owner is told about the sound of their Mac, so they must be right.
use super::attack::{Dice, seeds};
use super::*;

const MS: u64 = 1_000_000;

/// A card with its own clock. It wakes the callback two blocks before the block leaves the speaker.
struct Clock {
    frames: usize,
    channels: usize,
    rate: u32,
    /// When the block after `made` others leaves the speaker.
    first: Nanos,
    made: u64,
}

impl Clock {
    fn new(t: &Trial, frames: usize) -> Self {
        let (row, _) = t.bench.runs.lock().unwrap().clone().unwrap();
        Self { frames, channels: row.channels, rate: row.rate, first: t.bench.now(), made: 0 }
    }

    fn length(&self, blocks: u64) -> u64 {
        blocks * self.frames as u64 * 1_000_000_000 / u64::from(self.rate)
    }

    /// The next block. The callback wakes up `late` nanoseconds after its time, and each of its four parts takes a while.
    fn block(&mut self, t: &mut Trial, late: Nanos, parts: [Nanos; 4]) {
        let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
        let woke = self.first + self.length(self.made) + late;
        let leaves = self.first + self.length(self.made + 2);
        t.bench.clock.store(woke, Ordering::Relaxed);
        // One look at the clock when it begins, and one after each part.
        let (looks, now) = (Cell::new(0), Cell::new(woke));
        let clock = || {
            let look = looks.replace(looks.get() + 1);
            if look > 0 && look < 5 {
                now.set(now.get() + parts[look - 1]);
            }
            now.get()
        };
        let mut out = vec![0.0; self.frames * self.channels];
        let before = ASKED.get();
        stage.fill(&mut out, self.channels, false, Some(leaves), clock);
        assert_eq!(ASKED.get(), before, "the callback asked for memory");
        assert_eq!(looks.get(), 1 + 4 * self.frames.div_ceil(4096), "looks at the clock");
        t.bench.clock.store(woke + parts.iter().sum::<u64>(), Ordering::Relaxed);
        self.made += 1;
        t.desk.tick();
    }

    /// Nothing was ready, and the card left out so many blocks.
    fn hole(&mut self, blocks: u64) {
        self.made += blocks;
    }
}

fn near(a: &Value, b: f64) {
    assert!((a.as_f64().unwrap() - b).abs() < 1e-3, "{a} and {b}");
}

#[test]
fn i1_each_late_block_counts_once_and_says_why() {
    let mut t = Trial::new(&[FOUR]);
    t.load(0, sound("a", 9.0, noise(1)), grid(120.0, 0.5));
    let usual = [MS, MS, MS / 10, MS / 5];
    let mut clock = Clock::new(&t, 256);
    let (before, first) = (t.desk.state()["blocks"].as_u64().unwrap(), t.bench.now());
    assert_eq!(t.desk.state()["late"], 0);
    for _ in 0..100 {
        clock.block(&mut t, 0, usual);
    }
    let state = t.desk.state();
    assert_eq!((&state["late"], &state["times"]["last"]), (&json!(0), &Value::Null));
    near(&state["slowest"], 2.3 / 5.333_333);
    near(&state["recent"], 2.3 / 5.333_333);
    // The first of these.
    near(&state["times"]["slowest"]["ago"], (t.bench.now() - first) as f64 / 1e9);

    // Deck B alone is in time, and together it isn't.
    t.press(0, "play", Value::Null);
    let begun = clock.first + clock.length(clock.made);
    clock.block(&mut t, 0, [MS, 5 * MS, MS / 10, MS / 5]);
    let state = t.desk.state();
    assert_eq!(state["late"], 1);
    let last = &state["times"]["last"];
    assert_eq!((&last["why"], &last["count"], &last["playing"]), (&json!("tookTooLong"), &json!(1), &json!(1)));
    let slowest = &state["times"]["slowest"];
    for (n, is) in [
        (&slowest["ms"], 6.3),
        (&slowest["share"], 6.3 / 5.333_333),
        (&slowest["decks"][0], 1.0),
        (&slowest["decks"][1], 5.0),
        (&slowest["list"], 0.1),
        (&slowest["mixer"], 0.2),
        (&last["ms"], 6.3),
        (&last["ago"], (t.bench.now() - begun) as f64 / 1e9),
        (&state["recent"], 6.3 / 5.333_333),
    ] {
        near(n, is);
    }
    assert_eq!((&slowest["frames"], &last["frames"]), (&json!(256), &json!(256)));

    // The computer wakes the callback too late, and it is fast.
    for _ in 0..50 {
        clock.block(&mut t, 0, usual);
    }
    clock.block(&mut t, clock.length(5) / 2, usual);
    let state = t.desk.state();
    assert_eq!((&state["late"], &state["times"]["last"]["why"]), (&json!(2), &json!("readyTooLate")));

    // The card leaves out three blocks.
    for _ in 0..50 {
        clock.block(&mut t, 0, usual);
    }
    clock.hole(3);
    for _ in 0..50 {
        clock.block(&mut t, 0, usual);
    }
    let state = t.desk.state();
    let times = &state["times"];
    assert_eq!(
        (&state["late"], &times["last"]["why"], &times["last"]["count"]),
        (&json!(5), &json!("leftOut"), &json!(3))
    );
    assert_eq!([&times["tookTooLong"], &times["readyTooLate"], &times["leftOut"]], [1, 1, 3]);
    assert_eq!(state["blocks"], before + 100 + 1 + 50 + 1 + 50 + 50);

    // The slowest one stays, and the load of the last seconds forgets it.
    for _ in 0..500 {
        clock.block(&mut t, 0, [MS / 10; 4]);
    }
    let state = t.desk.state();
    near(&state["slowest"], 6.3 / 5.333_333);
    near(&state["recent"], 0.4 / 5.333_333);

    // All of these came while the deck played. One in silence is late, and no gap in the music. That is so as well when
    // nobody looked before the next Play.
    assert_eq!((&state["late"], &state["times"]["whilePlaying"]), (&json!(5), &json!(5)));
    t.press(0, "play", Value::Null);
    for _ in 0..50 {
        clock.block(&mut t, 0, usual);
    }
    clock.block(&mut t, 0, [6 * MS, 0, 0, 0]);
    let state = t.desk.state();
    assert_eq!((&state["late"], &state["times"]["whilePlaying"]), (&json!(6), &json!(5)));
    let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    let (looks, now) = (Cell::new(0), t.bench.now());
    let slow = || now + 7 * MS * u64::from(looks.replace(looks.get() + 1) > 0);
    stage.fill(&mut [0.0; 1024], 4, false, None, slow);
    t.press(0, "play", Value::Null);
    let state = t.desk.state();
    assert_eq!((&state["late"], &state["times"]["whilePlaying"]), (&json!(7), &json!(5)));
}

/// Any block, any rate, and faults at any time. The truth is known, because the test makes them.
#[test]
fn i2_the_counts_are_the_truth() {
    for seed in 0..seeds(30) {
        let mut dice = Dice(500 + seed);
        let rate = [44_100, 48_000, 96_000, 192_000][dice.next(4)];
        let mut t = Trial::new(&[("card", [2, 4][dice.next(2)], rate)]);
        let mut clock = Clock::new(&t, [64, 128, 256, 512, 1024, 4096, 5000][dice.next(7)]);
        let length = clock.length(1);
        let mut truth = [0; 3];
        for _ in 0..40 {
            for _ in 0..40 + dice.next(20) {
                // It never wakes up at exactly the same moment.
                let late = length * dice.next(10) as u64 / 100;
                let took = length * dice.next(80) as u64 / 100;
                clock.block(&mut t, late, [took / 4; 4]);
            }
            match dice.next(4) {
                0 => {
                    let took = length * (102 + dice.next(300) as u64) / 100;
                    clock.block(&mut t, 0, [took / 4; 4]);
                    truth[0] += 1;
                }
                1 => {
                    clock.block(&mut t, length * (205 + dice.next(100) as u64) / 100, [length / 10; 4]);
                    truth[1] += 1;
                }
                2 => {
                    let most = (1_500 * MS / length).min(20) as usize;
                    let blocks = 1 + dice.next(most) as u64;
                    clock.hole(blocks);
                    truth[2] += blocks;
                }
                // More than two seconds is a sleep of the computer.
                _ => clock.hole(2_500 * MS / length),
            }
        }
        for _ in 0..10 {
            clock.block(&mut t, 0, [length / 10; 4]);
        }
        let state = t.desk.state();
        let found = ["tookTooLong", "readyTooLate", "leftOut"].map(|name| state["times"][name].as_u64().unwrap());
        assert_eq!(found, truth, "seed {seed}: {} frames at {rate}", clock.frames);
        assert_eq!(state["late"], truth.iter().sum::<u64>(), "seed {seed}");
    }
}

/// Between two cards, and after a pause of any length, nothing is late. Only blocks that a card asked for count.
#[test]
fn i3_a_change_of_the_output_is_not_late() {
    let mut t = Trial::new(&[SPEAKERS, FOUR]);
    t.load(0, sound("a", 60.0, noise(1)), grid(120.0, 0.5));
    let changes: [fn(&mut Trial); 6] = [
        |t| t.choose("interface"),
        |t| t.choose("speakers"),
        |t| {
            t.plug(&[FOUR]);
            t.wait(LOOK);
            t.choose("interface");
        },
        |t| {
            t.ask("mixClose", json!({})).unwrap();
            t.bench.clock.fetch_add(3_600_000 * MS, Ordering::Relaxed);
            t.ask("mixOpen", json!({})).unwrap();
        },
        |t| {
            // The card goes on until the desk sees it, and then the next one does.
            t.plug(&[("interface", 4, 96_000)]);
            (0..60).for_each(|_| drop(t.run(0.01)));
        },
        |t| {
            t.bench.clock.fetch_add(3_600_000 * MS, Ordering::Relaxed);
            t.sleep();
        },
    ];
    for (i, change) in changes.into_iter().enumerate() {
        t.press(0, "play", Value::Null);
        t.run(0.5);
        change(&mut t);
        t.run(0.5);
        let state = t.desk.state();
        let asked = t.bench.asked.load(Ordering::Relaxed);
        assert_eq!((&state["late"], &state["blocks"]), (&json!(0), &json!(asked)), "change {i}");
        if state["decks"][0]["busy"] == true {
            t.press(0, "play", Value::Null);
            t.run(0.1);
        }
    }
    t.ask("mixClose", json!({})).unwrap();
    assert_eq!(t.desk.state()["recent"], 0.0);
}

/// Blocks that nobody could make are gaps too.
#[test]
fn i4_a_block_that_stays_silent_is_late() {
    let mut t = Trial::new(&[SPEAKERS]);
    let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    let mut out = [1.0; 512];
    let bug = || stage.fill(&mut out, 2, false, None, || panic!("a bug"));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(bug)).is_err());
    t.run(0.1);
    let state = t.desk.state();
    let blocks = (0.1f64 * 44_100.0 / BLOCK as f64).ceil();
    assert_eq!((state["late"].as_f64(), state["times"]["silent"].as_f64()), (Some(blocks), Some(blocks)));
}

/// Everything that a block can hold, all of it at work: two fast decks with key lock, the effects of both, a song of the
/// list in the headphones, and a hand on the knobs. Each block is made five times and the best one counts, because
/// another program disturbs another one each time. Half of them must leave a slow computer time to spare.
#[test]
fn i5_everything_at_once_fits_into_a_block() {
    const BLOCKS: usize = 1000;
    println!("% of the time of a block:         half     99%  slowest");
    for (frames, rate, full) in [(256, 48_000, false), (256, 48_000, true), (64, 48_000, true), (256, 192_000, true)] {
        let mut best = vec![f64::MAX; BLOCKS];
        for _ in 0..5 {
            let mut t = Trial::new(&[("four", 4, rate)]);
            for deck in 0..2 {
                t.load(deck, sound("n", 20.0, noise(deck as u32 + 1)), grid(124.0, 0.2));
                t.press(deck, "tempo", json!(0.06));
                t.turn("cue", deck, 1.0);
                if full {
                    t.turn("echo", deck, 1.0);
                    t.turn("reverb", deck, 1.0);
                }
            }
            t.hear("separate");
            (0..2).for_each(|deck| t.press(deck, "play", Value::Null));
            if full {
                let wish = t.desk.listen().unwrap();
                assert_eq!(t.desk.hear(wish, 0.0, Ok(sound("list", 20.0, noise(3)))), Ok(true));
            }
            t.run(0.3);
            let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
            let mut out = vec![0.0; frames * row.channels];
            let length = frames as u64 * 1_000_000_000 / u64::from(rate);
            for (n, best) in best.iter_mut().enumerate() {
                if full {
                    let turn = (n as f64 / 40.0).sin();
                    (0..2).for_each(|deck| ["filter", "low"].into_iter().for_each(|knob| t.turn(knob, deck, turn)));
                }
                let now = t.bench.now();
                let start = std::time::Instant::now();
                stage.fill(&mut out, row.channels, false, Some(now + 2 * length), || now);
                *best = best.min(start.elapsed().as_nanos() as f64 / length as f64);
                t.bench.clock.fetch_add(length, Ordering::Relaxed);
            }
            let state = t.desk.state();
            assert_eq!((&state["decks"][0]["missing"], &state["decks"][1]["missing"]), (&json!(0), &json!(0)));
            assert_eq!(state["hear"].is_null(), !full, "the song is still there");
        }
        best.sort_by(f64::total_cmp);
        let [half, most, all] = [BLOCKS / 2, BLOCKS * 99 / 100, BLOCKS - 1].map(|n| best[n] * 100.0);
        let what = if full { "everything" } else { "two decks" };
        println!("{frames:4} at {rate:6}, {what:<10} {half:13.1} {most:7.1} {all:8.1}");
        assert!(half < 50.0, "{half} % of a block of {frames} at {rate}");
    }
}

/// A card with many outputs. Everything after the fourth is silence, and that costs next to nothing.
#[test]
fn i6_sixteen_outputs_cost_no_more_than_four() {
    const BLOCKS: usize = 1000;
    let mut half = Vec::new();
    for channels in [4, 16] {
        let mut best = vec![u128::MAX; BLOCKS];
        for _ in 0..7 {
            let mut t = Trial::new(&[("card", channels, 48_000)]);
            for deck in 0..2 {
                t.load(deck, sound("n", 9.0, noise(deck as u32 + 1)), grid(124.0, 0.2));
                t.turn("cue", deck, 1.0);
            }
            t.hear("separate");
            (0..2).for_each(|deck| t.press(deck, "play", Value::Null));
            t.run(0.3);
            let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
            let mut out = vec![1.0; 256 * channels];
            for best in &mut best {
                let now = t.bench.now();
                let start = std::time::Instant::now();
                stage.fill(&mut out, channels, false, Some(now + 2 * 5_333_333), || now);
                *best = (*best).min(start.elapsed().as_nanos());
                t.bench.clock.fetch_add(5_333_333, Ordering::Relaxed);
            }
            assert!(out.chunks(channels).any(|frame| frame[0] != 0.0 && frame[2] != 0.0));
            assert!(out.chunks(channels).all(|frame| frame[4..].iter().all(|n| *n == 0.0)));
        }
        best.sort_unstable();
        half.push(best[BLOCKS / 2] as f64 / 1000.0);
    }
    println!("a block of 256 with two decks: {:.1} us on 4 outputs, {:.1} us on 16", half[0], half[1]);
    assert!(half[1] - half[0] < 53.0, "more than a hundredth of the block: {half:?}");
}
