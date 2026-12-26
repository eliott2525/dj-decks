//! Late blocks. A card gives 5 ms for a block, and when it isn't ready, the room hears a hole. On a busy machine, times say
//! little. So first what must never happen at all: memory, locks and system calls in the callback. Then how much work the
//! worst block is.
use super::*;

/// Everything that a window can ask for, as fast as a program can send it, while files are decoded and tracks come and go.
/// The kernel ends the card at its first system call, and each request for memory is counted.
#[test]
fn d1_no_memory_and_no_system_call_in_the_callback() {
    let blocks = Arc::new(AtomicU64::new(0));
    let counted = blocks.clone();
    let count = move |_: &Running, _: &[f32]| {
        counted.fetch_add(1, Ordering::Relaxed);
    };
    let rack = Rack::new(&[socket("four", 4, 48_000)], 0, Arc::new(count));
    let mut desk = Desk::new(Box::new(rack.clone()));
    desk.request("mixOpen", &json!({}), rack.now()).unwrap();
    desk.request("mixListen", &json!({"to": "separate"}), rack.now()).unwrap();
    // Two minutes each. They are decoded while others play.
    let paths: Vec<PathBuf> = (0..4u32)
        .map(|n| {
            let path = std::env::temp_dir().join(format!("decks-late-{}-{n}.wav", std::process::id()));
            fs::write(&path, wav([8_000, 44_100, 48_000, 96_000][n as usize], 120, n + 1)).unwrap();
            path
        })
        .collect();
    let mut dice = Dice(4);
    let (mut loads, mut presses, mut listened) = (0, 0, 0);
    for _ in 0..seeds(1) * 6_000 {
        let deck = dice.next(2);
        let value = dice.next(1001) as f64 / 1000.0;
        let press = |press: &str, value: Value| ("mixPress", json!({"deck": deck, "press": press, "value": value}));
        let (op, args) = match dice.next(48) {
            0 => {
                if desk.wish(deck, None).is_ok() {
                    let file = deck_decode::open(&paths[dice.next(4)]).unwrap();
                    let song = Song {
                        id: "x".into(),
                        title: String::new(),
                        artist: String::new(),
                        seconds: 120.0,
                        grid: grid(128.0, 0.4),
                    };
                    let wish = desk.wish(deck, Some(&song)).unwrap();
                    loads += u64::from(desk.load(deck, wish, Ok((song, file))) == Ok(true));
                }
                continue;
            }
            1 => {
                desk.regrid("x", grid(100.0 + value * 50.0, value));
                continue;
            }
            2 => {
                rack.running().unwrap().sleeps.store(true, Ordering::Release);
                continue;
            }
            40..=41 => {
                let song = Song {
                    id: "s".into(),
                    title: String::new(),
                    artist: String::new(),
                    seconds: 120.0,
                    grid: grid(128.0, 0.4),
                };
                let file = deck_decode::open(&paths[dice.next(4)]).unwrap();
                listened +=
                    u64::from(desk.listen().and_then(|wish| desk.hear(wish, value, Ok((song, file)))) == Ok(true));
                continue;
            }
            42 => ("mixHush", json!({})),
            43..=47 => {
                let name = ["filter", "echo", "reverb", "echoAmount", "echoBeats", "reverbAmount", "reverbLength"]
                    [dice.next(7)];
                let value = if matches!(name, "echo" | "reverb") { value.round() } else { value };
                ("mixTurn", json!({"control": name, "deck": deck, "value": value}))
            }
            3..=9 => press("play", Value::Null),
            10..=11 => press("cueDown", Value::Null),
            12..=13 => press("cueUp", Value::Null),
            14..=17 => press("loop", json!([1.0 / 32.0, 0.25, 1.0, 64.0][dice.next(4)])),
            18..=19 => press(["loopHalve", "loopDouble"][dice.next(2)], Value::Null),
            20..=21 => press("loopExit", Value::Null),
            22..=24 => press("jump", json!([-64.0, -0.25, 1.0, 16.0][dice.next(4)])),
            25..=27 => press("seek", json!(value * 120.0)),
            28..=30 => press("tempo", json!((value - 0.5) * 0.32)),
            31 => press("keyLock", json!(value > 0.3)),
            32 => press("bend", json!((value - 0.5) * 0.3)),
            _ => {
                let control = ["gain", "low", "mid", "high", "fader", "cue", "blend", "phones", "main"][dice.next(9)];
                ("mixTurn", json!({"control": control, "deck": deck, "value": value}))
            }
        };
        presses += u64::from(desk.request(op, &args, rack.now()).is_ok());
        desk.tick();
        if dice.next(3) == 0 {
            rack.pass(value * 0.03);
        }
    }
    let late = desk.state()["late"].clone();
    drop(desk);
    paths.iter().for_each(|path| fs::remove_file(path).unwrap());
    let blocks = blocks.load(Ordering::Relaxed);
    println!("{blocks} blocks, {loads} loads, {presses} presses and turns, {listened} songs of the list, {late} late");
    assert!(blocks > 5_000 && loads > 5 && presses > 3_000, "{blocks} {loads} {presses}");
}

fn wav(rate: u32, seconds: u32, seed: u32) -> Vec<u8> {
    let frames = seconds * rate;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + frames * 4).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 4).to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend((frames * 4).to_le_bytes());
    let mut next = noise(seed);
    wav.extend((0..frames as usize * 2).map(&mut next).flat_map(i16::to_le_bytes));
    wav
}

/// One way to make the callback slow.
struct Load {
    what: &'static str,
    rate: u32,
    frames: usize,
    before: fn(&mut Trial),
    each: fn(&mut Trial, usize),
}

fn both(t: &mut Trial, press: &str, value: Value) {
    (0..2).for_each(|deck| t.press(deck, press, value.clone()));
}

/// Each block five times, and the best one counts: another program disturbs another block each time. Gives half of them, 99
/// of 100, and the slowest one, as parts of the time that a block lasts.
fn work(load: &Load) -> [f64; 3] {
    let mut best = vec![f64::MAX; 1500];
    for _ in 0..5 {
        let mut t = Trial::new(&[("four", 4, load.rate)]);
        for deck in 0..2 {
            t.load(deck, sound("n", 20.0, noise(deck as u32 + 1)), grid(124.0, 0.2));
            t.turn("cue", deck, 1.0);
        }
        t.hear("separate");
        (load.before)(&mut t);
        let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
        let mut out = vec![0.0; load.frames * row.channels];
        let length = load.frames as u64 * 1_000_000_000 / u64::from(load.rate);
        for (number, best) in best.iter_mut().enumerate() {
            (load.each)(&mut t, number);
            let now = t.bench.now();
            let start = std::time::Instant::now();
            stage.fill(&mut out, row.channels, false, Some(now + length), || now);
            *best = best.min(start.elapsed().as_nanos() as f64 / length as f64);
            t.bench.clock.fetch_add(length, Ordering::Relaxed);
            t.desk.tick();
        }
    }
    best.sort_by(f64::total_cmp);
    [best[750], best[1485], best[1499]]
}

const EFFECTS: [&str; 5] = ["filter", "echoAmount", "echoBeats", "reverbAmount", "reverbLength"];

fn effects(t: &mut Trial) {
    for deck in 0..2 {
        t.turn("filter", deck, 0.4);
        t.turn("echo", deck, 1.0);
        t.turn("reverb", deck, 1.0);
    }
    both(t, "tempo", json!(0.06));
    both(t, "play", Value::Null);
}

fn everything(t: &mut Trial) {
    effects(t);
    let wish = t.desk.listen().unwrap();
    t.desk.hear(wish, 0.0, Ok(sound("s", 20.0, noise(5)))).unwrap();
}

#[test]
#[ignore = "measures time, so it needs a quiet machine and --release"]
fn d2_what_makes_a_block_slow() {
    const LOAD: Load = Load {
        what: "both decks play",
        rate: 48_000,
        frames: 256,
        before: |t| both(t, "play", Value::Null),
        each: |_, _| {},
    };
    let fast: fn(&mut Trial) = |t| {
        both(t, "tempo", json!(0.06));
        both(t, "play", Value::Null);
    };
    let loads = [
        Load { what: "nothing plays", before: |_| {}, ..LOAD },
        LOAD,
        Load { what: "with key lock, 6% faster", before: fast, ..LOAD },
        Load { what: "the same, blocks of 64", before: fast, frames: 64, ..LOAD },
        Load { what: "the same, at 96 kHz", before: fast, frames: 512, rate: 96_000, ..LOAD },
        Load {
            what: "the tempo moves in each block",
            before: fast,
            each: |t, n| both(t, "tempo", json!((n as f64 / 40.0).sin() * 0.1)),
            ..LOAD
        },
        Load {
            what: "50 presses a second",
            before: fast,
            each: |t, n| {
                if n % 4 == 0 {
                    t.press(n / 4 % 2, "play", Value::Null)
                }
            },
            ..LOAD
        },
        Load {
            what: "a jump on both decks in each block",
            before: fast,
            each: |t, n| both(t, "jump", json!(if n % 2 == 0 { 1.0 } else { -1.0 })),
            ..LOAD
        },
        Load {
            what: "the shortest loop on both decks",
            before: |t| {
                both(t, "tempo", json!(0.06));
                both(t, "play", Value::Null);
                both(t, "loop", json!(1.0 / 32.0));
            },
            ..LOAD
        },
        Load {
            what: "64 presses at once",
            before: fast,
            each: |t, n| {
                if n % 100 == 50 {
                    (0..32).for_each(|_| both(t, "play", Value::Null))
                }
            },
            ..LOAD
        },
        Load {
            what: "all knobs move",
            before: fast,
            each: |t, n| {
                for (at, control) in ["gain", "low", "mid", "high", "fader", "blend", "main"].into_iter().enumerate() {
                    (0..2).for_each(|deck| t.turn(control, deck, ((n + at) as f64 / 9.0).sin().abs()));
                }
            },
            ..LOAD
        },
        Load { what: "filter, echo and reverb on both", before: effects, ..LOAD },
        Load {
            what: "the same, and their knobs move",
            before: effects,
            each: |t, n| {
                for (at, control) in EFFECTS.into_iter().enumerate() {
                    (0..2).for_each(|deck| t.turn(control, deck, ((n + at) as f64 / 9.0).sin().abs()));
                }
            },
            ..LOAD
        },
        Load { what: "the same, and a song of the list", before: everything, ..LOAD },
        Load { what: "the same, blocks of 64", before: everything, frames: 64, ..LOAD },
    ];
    println!("{:<40}{:>8}{:>8}{:>8}   % of the time of a block", "", "half", "99%", "slowest");
    let mut most = 0.0f64;
    for load in &loads {
        let [half, nearly, all] = work(load).map(|part| part * 100.0);
        println!("{:<40}{half:>8.1}{nearly:>8.1}{all:>8.1}", load.what);
        most = most.max(all);
    }
    assert!(most < 50.0, "{most}");
}

/// 50 minutes on each deck, close to the longest file that a deck takes. It needs 2 GB of memory.
#[test]
#[ignore = "needs 2 GB of memory"]
fn d3_a_very_long_song_is_as_fast_as_a_short_one() {
    let path = std::env::temp_dir().join(format!("decks-long-{}.wav", std::process::id()));
    fs::write(&path, wav(44_100, 50 * 60, 3)).unwrap();
    let mut t = Trial::new(&[SPEAKERS]);
    let mut places = Vec::new();
    for deck in 0..2 {
        let file = deck_decode::open(&path).unwrap();
        while file.track.len().is_none() {
            thread::sleep(Duration::from_millis(5));
        }
        let song = Song {
            id: "long".into(),
            title: String::new(),
            artist: String::new(),
            seconds: 3000.0,
            grid: grid(127.3, 0.1),
        };
        t.load(deck, (song, file), grid(127.3, 0.1));
    }
    fs::remove_file(path).unwrap();
    both(&mut t, "tempo", json!(0.05));
    both(&mut t, "play", Value::Null);
    for to in [10.0, 1500.0, 2900.0, 30.0] {
        both(&mut t, "seek", json!(to));
        t.run(0.2);
        let (_, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
        let mut out = [0.0; 512];
        let mut took: Vec<_> = (0..500)
            .map(|_| {
                let now = t.bench.now();
                let start = std::time::Instant::now();
                stage.fill(&mut out, 2, false, Some(now + 5_800_000), || now);
                t.bench.clock.fetch_add(5_800_000, Ordering::Relaxed);
                start.elapsed().as_nanos() as f64 / 58_000.0
            })
            .collect();
        took.sort_by(f64::total_cmp);
        let place = t.place(0) / RATE as f64;
        assert!((place - to).abs() < 5.0, "{place} and not {to}");
        assert_eq!(t.place(0), t.place(1));
        places.push((to, took[250], took[499]));
    }
    println!("at which second, half of the blocks and the slowest one in % of their time: {places:.1?}");
}
