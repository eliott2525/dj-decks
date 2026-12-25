//! A whole evening in fast time: 40 transitions with hands that make mistakes and repair them. Deck by deck, one song goes
//! out while the next one comes in.
use super::*;

/// A kick on each beat, and a bass between them.
fn kicks(bpm: f64, first: f64) -> impl FnMut(usize) -> i16 {
    move |i| {
        let beat = (i as f64 / RATE as f64 - first) * bpm / 60.0;
        let since = beat.rem_euclid(1.0) * 60.0 / bpm;
        if beat < -0.001 {
            return 0;
        }
        let kick = (since * 300.0).sin().signum() * (-since * 40.0).exp();
        ((0.8 * kick + 0.05 * (since * 400.0).sin()) * 32_000.0) as i16
    }
}

struct Record {
    bpm: f64,
    first: f64,
    path: PathBuf,
}

fn records(long: f64) -> Vec<Record> {
    static BOXES: AtomicU64 = AtomicU64::new(0);
    let number = BOXES.fetch_add(1, Ordering::Relaxed);
    [(122.0, 0.313), (126.37, 1.02), (128.0, 0.0), (124.991, 7.8), (131.4, 0.21), (63.25, 0.5)]
        .into_iter()
        .map(|(bpm, first)| {
            let path = std::env::temp_dir().join(format!("decks-record-{}-{number}-{bpm}.wav", std::process::id()));
            let mut next = kicks(bpm, first);
            let data: Vec<u8> = (0..(long * RATE as f64) as usize)
                .map(&mut next)
                .flat_map(|n| [n, n])
                .flat_map(i16::to_le_bytes)
                .collect();
            let mut wav = b"RIFF".to_vec();
            wav.extend((36 + data.len() as u32).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
            wav.extend((RATE as u32).to_le_bytes());
            wav.extend((RATE as u32 * 4).to_le_bytes());
            wav.extend(b"\x04\0\x10\0data");
            wav.extend((data.len() as u32).to_le_bytes());
            wav.extend(data);
            fs::write(&path, wav).unwrap();
            Record { bpm, first, path }
        })
        .collect()
}

/// How far the beats of the two decks are apart, in ms, as the engine counts: from half a beat early to half a beat late.
fn apart(t: &mut Trial, on: [&Record; 2]) -> f64 {
    let beats = [0, 1].map(|deck| (t.place(deck) / RATE as f64 - on[deck].first) * on[deck].bpm / 60.0);
    // 63 and 126 BPM go together: then every second beat of one is a beat of the other.
    let speed = |deck: usize, t: &mut Trial| on[deck].bpm * t.deck(deck)["speed"].as_f64().unwrap();
    let (a, b) = (speed(0, t), speed(1, t));
    let (one, two, bpm) = if a > 1.5 * b {
        (beats[0], 2.0 * beats[1], a)
    } else if b > 1.5 * a {
        (2.0 * beats[0], beats[1], b)
    } else {
        (beats[0], beats[1], a)
    };
    let off = (two - one).rem_euclid(1.0);
    (if off > 0.5 { off - 1.0 } else { off }) * 60_000.0 / bpm
}

/// The first number over a tenth after 50 ms of less: where a kick begins, in frames.
fn onsets(sound: &[f32]) -> Vec<usize> {
    let mut all = Vec::new();
    let mut quiet = 0;
    for (at, n) in sound.iter().enumerate() {
        if n.abs() > 0.15 {
            if quiet > 4_000 {
                all.push(at);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    all
}

struct Told {
    transitions: usize,
    seconds: f64,
    /// The most that the beats moved against each other while no hand touched them, and how far apart the kicks were in the
    /// sound itself, in ms.
    drift: f64,
    heard: Vec<f64>,
    /// The memory of the whole program after each transition, in MB.
    memory: Vec<f64>,
}

fn memory() -> f64 {
    let pages =
        fs::read_to_string("/proc/self/statm").ok().and_then(|text| text.split(' ').nth(1)?.parse::<f64>().ok());
    pages.unwrap_or(0.0) * 4096.0 / 1e6
}

/// `solo` is how long each song plays alone, and `long` how long the files are, in seconds.
fn evening(seed: u64, transitions: usize, solo: f64, long: f64) -> Told {
    let records = records(long);
    let mut dice = Dice(seed);
    let mut t = Trial::new(&[FOUR]);
    t.hear("separate");
    t.turn("phones", 0, 1.0);
    let start = t.bench.now();
    let mut told = Told { transitions, seconds: 0.0, drift: 0.0, heard: Vec::new(), memory: Vec::new() };
    let mut on = [0usize, 0];
    let mut old = Vec::new();
    let mut put = |t: &mut Trial, deck: usize, which: usize| {
        let record = &records[which];
        let file = deck_decode::open(&record.path).unwrap();
        old.push(Arc::downgrade(&file.track));
        let song =
            Song { id: which.to_string(), title: String::new(), artist: String::new(), seconds: long, grid: None };
        t.load(deck, (song, file), grid(record.bpm, record.first));
        // The two decks, and one that still fell when the next one came.
        assert!(old.iter().filter(|track| track.upgrade().is_some()).count() <= 3, "old tracks stay in memory");
    };
    on[0] = dice.next(6);
    put(&mut t, 0, on[0]);
    t.press(0, "play", Value::Null);
    t.run(5.0);
    for number in 0..transitions {
        let (playing, next) = (number % 2, 1 - number % 2);
        // Meanwhile somebody looks for the next one in the headphones.
        for _ in 0..1 + dice.next(3) {
            let wish = t.desk.listen().unwrap();
            assert_eq!(t.desk.hear(wish, 0.0, Ok(sound("list", 3.0, noise(number as u32)))), Ok(true));
            t.run(0.2);
        }
        t.run(solo);
        t.ask("mixHush", json!({})).unwrap();
        on[next] = (on[playing] + 1 + dice.next(5)) % 6;
        // Two songs that don't go together don't come together.
        let fits = |a: &Record, b: &Record, tempo: f64| {
            [1.0, 2.0, 0.5]
                .map(|by| by * a.bpm * (1.0 + tempo) / b.bpm - 1.0)
                .into_iter()
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap()
        };
        let tempo = t.deck(playing)["tempo"].as_f64().unwrap();
        put(&mut t, next, on[next]);
        t.turn("fader", next, 0.0);
        t.turn("low", next, -1.0);
        t.turn("cue", next, 1.0);
        t.turn("cue", playing, 0.0);
        // As the window works out "Match tempo".
        t.press(next, "tempo", json!(fits(&records[on[playing]], &records[on[next]], tempo)));
        let pair = [&records[on[0]], &records[on[1]]];
        t.run(1.0 + dice.next(100) as f64 / 50.0);
        // By hand on a beat: up to 40 ms wrong.
        t.press(next, "play", Value::Null);
        t.run(0.4);
        // The ear and two keys, until it is nearly right.
        let sign = if next == 1 { 1.0 } else { -1.0 };
        for _ in 0..40 {
            let off = apart(&mut t, pair) * sign;
            if off.abs() < 1.5 {
                break;
            }
            let bend = if off.abs() > 40.0 { 0.08 } else { 0.02 };
            t.press(next, "bend", json!(-bend * off.signum()));
            t.run((off.abs() / 1000.0 / bend).min(2.0));
            t.press(next, "bend", json!(0.0));
            t.run(0.1);
        }
        let begin = apart(&mut t, pair);
        assert!(begin.abs() < 5.0, "seed {seed}, transition {number}: {begin} ms apart after 40 tries");
        // The sound of both, 8 seconds: the room has one deck and the headphones the other.
        t.turn("low", next, 0.0);
        t.run(0.3);
        let sound = t.run(8.0);
        let kicks = [onsets(&sound[0]), onsets(&sound[2])];
        for kick in &kicks[0] {
            let near = kicks[1]
                .iter()
                .map(|other| (*other as f64 - *kick as f64) / 48.0)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()));
            // At half the tempo, only every second one has a partner.
            if let Some(off) = near.filter(|off| off.abs() < 100.0) {
                told.heard.push(off * sign - begin * sign);
            }
        }
        // The transition: fader, bass, loops and jumps of whole beats, and the hands never touch the tempo.
        t.turn("low", next, -1.0);
        for step in 0..=32 {
            let part = f64::from(step) / 32.0;
            t.turn("fader", next, part.min(0.5) * 2.0);
            if step == 16 {
                t.turn("low", next, 0.0);
                t.turn("low", playing, -1.0);
            }
            t.turn("fader", playing, 1.0 - (part - 0.5).max(0.0) * 2.0);
            t.turn(["mid", "high"][dice.next(2)], dice.next(2), dice.next(100) as f64 / 100.0 - 0.7);
            // The one that goes out, into the echo or the reverb and through the filter.
            match dice.next(6) {
                0 => t.turn(["echo", "reverb"][dice.next(2)], playing, dice.next(2) as f64),
                1 => t.turn(
                    ["echoAmount", "reverbAmount", "reverbLength"][dice.next(3)],
                    0,
                    dice.next(100) as f64 / 100.0,
                ),
                2 => t.turn("filter", playing, dice.next(100) as f64 / 100.0),
                _ => {}
            }
            let deck = dice.next(2);
            let (press, value) = match dice.next(14) {
                0 => ("loop", json!([1.0, 4.0, 8.0][dice.next(3)])),
                1..=3 => ("loopExit", Value::Null),
                4 => ("jump", json!([-4.0, 4.0, 8.0][dice.next(3)])),
                5 => ("keyLock", json!(dice.next(3) > 0)),
                _ => ("quantize", json!(true)),
            };
            t.press(deck, press, value);
            t.run(0.8);
            let now = apart(&mut t, pair);
            told.drift = told.drift.max((now - begin).abs());
            assert!(
                (now - begin).abs() < 1.0,
                "seed {seed}, transition {number}, step {step}: {begin} ms, and now {now} ms after {press}"
            );
        }
        for deck in 0..2 {
            t.press(deck, "loopExit", Value::Null);
            t.press(deck, "keyLock", json!(true));
            for control in ["low", "mid", "high", "filter", "echo", "reverb"] {
                t.turn(control, deck, 0.0);
            }
        }
        t.press(playing, "play", Value::Null);
        t.turn("fader", playing, 0.0);
        t.run(0.3);
        // Slowly back to where the song belongs, or it goes further away with each transition.
        let far = t.deck(next)["tempo"].as_f64().unwrap();
        for step in (0..20).rev() {
            t.press(next, "tempo", json!(far * f64::from(step) / 20.0));
            t.run(0.1);
        }
        let state = t.desk.state();
        for deck in state["decks"].as_array().unwrap() {
            assert_eq!(deck["missing"], 0, "seed {seed}, transition {number}: a hole in the sound");
        }
        assert_eq!(state["decks"][next]["state"], "playing", "seed {seed}, transition {number}: silence in the room");
        assert_eq!(state["late"], 0);
        told.memory.push(memory());
    }
    told.seconds = (t.bench.now() - start) as f64 / 1e9;
    records.iter().for_each(|record| fs::remove_file(&record.path).unwrap());
    told
}

fn tell(told: &mut Told) {
    told.heard.sort_by(f64::total_cmp);
    let heard = &told.heard;
    let at = |part: f64| heard[((heard.len() - 1) as f64 * part) as usize];
    println!(
        "{} transitions in {:.0} minutes. The beats moved by {:.4} ms at most. {} pairs of kicks in the sound, against where \
         the decks say they are: {:.2} to {:.2} ms, half of them from {:.2} to {:.2} ms. Memory after each transition: {:.0?} MB",
        told.transitions,
        told.seconds / 60.0,
        told.drift,
        heard.len(),
        at(0.0),
        at(1.0),
        at(0.25),
        at(0.75),
        told.memory
    );
}

/// Without the long parts in which nothing happens.
#[test]
fn e1_matched_decks_stay_together() {
    let mut all: Vec<Told> = thread::scope(|scope| {
        let work = (0..seeds(2)).map(|seed| scope.spawn(move || evening(seed, 4, 1.0, 120.0)));
        work.collect::<Vec<_>>().into_iter().map(|one| one.join().unwrap()).collect()
    });
    all.iter_mut().for_each(tell);
}

#[test]
#[ignore = "two hours of sound, which take some minutes. Run it alone and with --release"]
fn e2_two_hours() {
    let mut told = evening(77, 40, 140.0, 280.0);
    tell(&mut told);
    let most = |part: &[f64]| part.iter().copied().fold(0.0, f64::max);
    let (early, late) = (most(&told.memory[4..20]), most(&told.memory[20..]));
    assert!(told.seconds > 7200.0 && late < early + 10.0, "{} s, memory {early} and later {late} MB", told.seconds);
}
