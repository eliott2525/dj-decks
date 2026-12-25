//! The wrong song: loads, presses and files that overtake each other. Every song is one number, so the output says which
//! one it hears.
use super::*;
use crate::audio::Source;
use crate::mix::{Ask, answer};
use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::AtomicIsize;
use std::sync::mpsc;

/// The songs of a small library, each on the disk. Number n is `(n + 1) * 1000`.
struct Shelf(Vec<(Song, PathBuf)>);

fn number(song: usize) -> i16 {
    (song as i16 + 1) * 1000
}

fn wave(path: &std::path::Path, seconds: f64, level: i16) {
    let frames = (seconds * RATE as f64) as usize;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + frames as u32 * 4).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend((RATE as u32).to_le_bytes());
    wav.extend((RATE as u32 * 4).to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend((frames as u32 * 4).to_le_bytes());
    wav.extend(level.to_le_bytes().repeat(frames * 2));
    fs::write(path, wav).unwrap();
}

impl Shelf {
    fn new(seconds: &[f64]) -> Self {
        static SHELVES: AtomicU64 = AtomicU64::new(0);
        let shelf = SHELVES.fetch_add(1, Ordering::Relaxed);
        let song = |(at, seconds): (usize, &f64)| {
            let path = std::env::temp_dir().join(format!("decks-shelf-{}-{shelf}-{at}.wav", std::process::id()));
            wave(&path, *seconds, number(at));
            let song = Song {
                id: at.to_string(),
                title: at.to_string(),
                artist: String::new(),
                seconds: *seconds,
                grid: grid(120.0, 0.25),
            };
            (song, path)
        };
        Self(seconds.iter().enumerate().map(song).collect())
    }

    fn found(&self, at: usize) -> Result<(Source, Song), String> {
        let (song, path) = &self.0[at];
        Ok((Source::snapshot(path).ok_or("This file is gone.")?, song.clone()))
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        for (_, path) in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// The thread of the decks as in `Mix::start`, with the cards of a [`Rack`].
struct Evening {
    asks: mpsc::Sender<Ask>,
    rack: Arc<Rack>,
    work: Option<JoinHandle<()>>,
    /// The number that each output played last, and for how many blocks.
    plays: Arc<[AtomicU64; 2]>,
    asked: u64,
}

/// What the desk has answered, by number. Each test has numbers of its own.
static SAID: Mutex<std::collections::BTreeMap<u64, Value>> = Mutex::new(std::collections::BTreeMap::new());

fn deliver(value: Value) {
    SAID.lock().unwrap().insert(value["number"].as_u64().unwrap(), value);
}

impl Evening {
    /// Deck A is on outputs 1 and 2, and deck B on 3 and 4.
    fn new() -> Self {
        let plays = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
        let heard = plays.clone();
        let listener: Listener = Arc::new(move |_, out| {
            for (deck, plays) in heard.iter().enumerate() {
                let last = out[out.len() - 4 + 2 * deck];
                plays.store(u64::from(last.to_bits()), Ordering::Release);
            }
        });
        let rack = Rack::new(&[socket("four", 4, 44_100)], 8, listener);
        let (asks, incoming) = mpsc::channel::<Ask>();
        let (again, outputs) = (asks.clone(), rack.clone());
        let work = thread::spawn(move || {
            let mut desk = Desk::new(Box::new(outputs));
            let waiting = AtomicIsize::new(0);
            loop {
                match incoming.recv_timeout(Duration::from_millis(5)) {
                    // Nobody else sends this one.
                    Ok(Ask::Interrupt) => return,
                    Ok(ask) => answer(&mut desk, ask, &again, &waiting),
                    Err(_) => {}
                }
                desk.tick();
            }
        });
        static EVENINGS: AtomicU64 = AtomicU64::new(1);
        let asked = EVENINGS.fetch_add(1, Ordering::Relaxed) << 32;
        let mut evening = Self { asks, rack, work: Some(work), plays, asked };
        for (op, args) in [
            ("mixOpen", json!({})),
            ("mixListen", json!({"to": "separate"})),
            ("mixTurn", json!({"control": "cue", "deck": 1, "value": 1.0})),
            ("mixTurn", json!({"control": "phones", "value": 1.0})),
        ] {
            let number = evening.ask(op, args);
            evening.answer(number).unwrap();
        }
        evening
    }

    fn request(&mut self, op: &str, args: Value) -> (u64, crate::Request) {
        self.asked += 1;
        (self.asked, crate::Request::new(self.asked, 1, op, args, deliver))
    }

    fn ask(&mut self, op: &str, args: Value) -> u64 {
        let (number, request) = self.request(op, args);
        let _ = self.asks.send(Ask::Page(request, self.rack.now()));
        number
    }

    fn press(&mut self, deck: usize, press: &str) -> u64 {
        self.ask("mixPress", json!({"deck": deck, "press": press}))
    }

    fn load(&mut self, deck: usize, found: Result<(Source, Song), String>) -> u64 {
        let (number, request) = self.request("mixLoad", json!({"deck": deck}));
        let _ = self.asks.send(Ask::Song(request, found));
        number
    }

    fn listen(&mut self, found: Result<(Source, Song), String>, start: Option<f64>) -> u64 {
        let (number, request) = self.request("mixHear", json!({"start": start}));
        let _ = self.asks.send(Ask::Song(request, found));
        number
    }

    fn answer(&self, number: u64) -> Result<Value, String> {
        let start = std::time::Instant::now();
        loop {
            if let Some(said) = SAID.lock().unwrap().remove(&number) {
                let error = said["error"].as_str().map(String::from);
                return error.map_or_else(|| Ok(said["result"].clone()), Err);
            }
            assert!(start.elapsed() < Duration::from_secs(20), "no answer");
            thread::sleep(Duration::from_micros(50));
        }
    }

    fn deck(&mut self, deck: usize) -> Value {
        let number = self.ask("mixState", json!({}));
        self.answer(number).unwrap()["decks"][deck].clone()
    }

    /// Waits for the part of the song that this test plays. A deck that stands still may be sent past what is ready, and
    /// then it is silent until the file has caught up.
    fn decoded(&mut self, deck: usize) {
        while self.deck(deck)["decoded"].as_f64().is_some_and(|ready| ready < 40.0) {
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Which song this deck's outputs play. `None` in silence. Half of a number leaves the mixer.
    fn heard(&self, deck: usize) -> Option<usize> {
        self.rack.pass(0.06);
        let number = f32::from_bits(self.plays[deck].load(Ordering::Acquire) as u32) * 65_536.0;
        (number != 0.0).then(|| {
            let song = (number / 1000.0).round();
            assert!((number / 1000.0 - song).abs() < 0.02, "not a song: {number}");
            song as usize - 1
        })
    }
}

impl Drop for Evening {
    fn drop(&mut self) {
        let _ = self.asks.send(Ask::Interrupt);
        let ended = self.work.take().unwrap().join();
        assert!(ended.is_ok() || thread::panicking(), "the thread of the decks stopped");
    }
}

/// Loads, Play and Cue on both decks, as fast as a program can send them, from files that take a different time to open.
/// Whenever everything is answered, the screen, the last wish and the outputs say the same.
#[test]
fn b1_the_last_wish_is_on_the_screen_and_in_the_speaker() {
    let (mut loads, mut replaced, mut refused, mut plays) = (0, 0, 0, 0);
    let shelf = Shelf::new(&[60.0, 90.0, 45.0, 70.0, 50.0, 120.0]);
    for seed in 0..seeds(4) {
        let mut dice = Dice(500 + seed);
        let mut evening = Evening::new();
        let mut on = [None; 2];
        for round in 0..15 {
            let mut asked: Vec<(usize, u64, Option<usize>)> = Vec::new();
            for _ in 0..1 + dice.next(12) {
                let deck = dice.next(2);
                let one = match dice.next(10) {
                    0..=4 => {
                        let song = dice.next(6);
                        (deck, evening.load(deck, shelf.found(song)), Some(song))
                    }
                    5..=6 => (deck, evening.press(deck, "play"), None),
                    7 => (deck, evening.press(deck, "cueDown"), None),
                    8 => (deck, evening.press(deck, "cueUp"), None),
                    _ => (deck, evening.ask("mixPress", json!({"deck": deck, "press": "seek", "value": 10.0})), None),
                };
                asked.push(one);
                if dice.next(4) == 0 {
                    evening.rack.pass(0.002);
                }
            }
            for (deck, number, song) in asked {
                let answer = evening.answer(number);
                let Some(song) = song else { continue };
                loads += 1;
                match answer {
                    Ok(Value::Bool(true)) => on[deck] = Some(song),
                    Ok(_) => replaced += 1,
                    Err(why) => {
                        assert!(why.contains("is playing"), "{why}");
                        refused += 1;
                    }
                }
            }
            // Nothing stays held, and both decks end.
            for (deck, &on) in on.iter().enumerate() {
                let number = evening.press(deck, "cueUp");
                evening.answer(number).unwrap();
                evening.rack.pass(0.06);
                evening.decoded(deck);
                let state = evening.deck(deck);
                assert_eq!(state["id"].as_str().map(|id| id.parse().unwrap()), on, "seed {seed}, round {round}");
                let playing = state["state"] == "playing";
                let heard = evening.heard(deck);
                assert_eq!(heard, on.filter(|_| playing), "seed {seed}, round {round}: {state}");
                if on.is_some() {
                    // Once more, so that it is heard also when it stood still.
                    if !playing {
                        let number = evening.press(deck, "play");
                        evening.answer(number).unwrap();
                    }
                    plays += 1;
                    assert_eq!(evening.heard(deck), on, "seed {seed}, round {round}, after Play");
                    // Cue also goes back, so that no song comes to its end.
                    for press in ["cueDown", "cueUp"] {
                        let number = evening.press(deck, press);
                        evening.answer(number).unwrap();
                    }
                    assert_eq!(evening.heard(deck), None, "seed {seed}, round {round}, after Cue");
                }
            }
        }
    }
    println!("{loads} loads: {replaced} replaced by a newer one, {refused} refused by a playing deck, {plays} heard");
    assert!(replaced > 20 && refused > 5 && plays > 50, "{replaced} {refused} {plays}");
}

/// Load, and Play before the file is open. A hand needs 200 ms for that, and a disk that has to wake up needs seconds.
#[test]
#[ignore = "open: Play right after a load starts the old song in the room, and the new one is refused"]
fn b2_play_right_after_a_load_never_starts_the_old_song() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, level("old", 5.0, 9000), grid(120.0, 0.25));
    let new = level("new", 5.0, 3000);
    let wish = t.desk.wish(0, Some(&new.0)).unwrap();
    // Refusing it, or waiting for the new song, would both be fine.
    let _ = t.ask("mixPress", json!({"deck": 0, "press": "play"}));
    let heard = loudest(&t.run(0.2)[0]);
    let loaded = t.desk.load(0, wish, Ok(new));
    assert!(heard == 0.0 && loaded == Ok(true), "{heard} of the old song, and then the load says {loaded:?}");
}

/// Somebody runs down the list with their headphones on, while deck A plays into the room. Only the last song may stay in
/// the ears, and the room never hears any of them.
#[test]
fn b6_the_last_song_of_the_list_is_in_the_headphones_and_none_in_the_room() {
    let shelf = Shelf::new(&[60.0, 90.0, 45.0, 70.0, 50.0, 120.0]);
    let (mut listens, mut heard, mut replaced) = (0, 0, 0);
    for seed in 0..seeds(3) {
        let mut dice = Dice(800 + seed);
        let mut evening = Evening::new();
        for round in 0..12 {
            // Another song in the room each time.
            let room = dice.next(6);
            let load = evening.load(0, shelf.found(room));
            assert_eq!(evening.answer(load), Ok(Value::Bool(true)), "seed {seed}, round {round}");
            let play = evening.press(0, "play");
            evening.answer(play).unwrap();
            let mut last = None;
            let mut asked = Vec::new();
            for _ in 0..1 + dice.next(10) {
                if dice.next(5) == 0 {
                    asked.push((evening.ask("mixHush", json!({})), None));
                    last = None;
                } else {
                    let song = dice.next(6);
                    let start = [None, Some(0.0), Some(20.5), Some(30.0)][dice.next(4)];
                    asked.push((evening.listen(shelf.found(song), start), Some(song)));
                    last = Some(song);
                    listens += 1;
                }
                if dice.next(3) == 0 {
                    evening.rack.pass(0.03);
                }
            }
            for (number, song) in asked {
                let answer = evening.answer(number).unwrap();
                replaced += u64::from(song.is_some() && answer == false);
            }
            assert_eq!(evening.heard(0), Some(room), "seed {seed}, round {round}: the room");
            assert_eq!(evening.heard(1), last, "seed {seed}, round {round}: the headphones");
            heard += u64::from(last.is_some());
            let number = evening.ask("mixState", json!({}));
            let state = evening.answer(number).unwrap();
            assert_eq!(state["hear"]["speed"], last.map_or(Value::Null, |_| json!(1.0)), "seed {seed}, round {round}");
            // The deck stops, and the song in the headphones goes on.
            for press in ["cueDown", "cueUp"] {
                let number = evening.press(0, press);
                evening.answer(number).unwrap();
            }
            assert_eq!(
                (evening.heard(0), evening.heard(1)),
                (None, last),
                "seed {seed}, round {round}: deck A stopped"
            );
            let number = evening.ask("mixHush", json!({}));
            evening.answer(number).unwrap();
            assert_eq!((evening.heard(0), evening.heard(1)), (None, None), "seed {seed}, round {round}: all stopped");
        }
    }
    println!("{listens} songs of the list, {replaced} replaced by the next one, {heard} stayed in the headphones");
}

/// Another program writes into the file while it is read: a tag editor that moves the sound, or a download that starts
/// again. Gives what was heard at the end of the song, and whether the deck knew.
fn meddle(how: impl FnOnce(&std::path::Path)) -> (Option<usize>, Value) {
    let shelf = Shelf::new(&[400.0, 1.0]);
    let mut evening = Evening::new();
    let number = evening.load(0, shelf.found(0));
    evening.answer(number).unwrap();
    how(&shelf.0[0].1);
    while evening.deck(0)["decoded"].as_f64().unwrap() < 399.0 {
        if evening.deck(0)["damaged"] == true {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let number = evening.ask("mixPress", json!({"deck": 0, "press": "seek", "value": 395.0}));
    evening.answer(number).unwrap();
    let number = evening.press(0, "play");
    evening.answer(number).unwrap();
    let heard = evening.heard(0);
    (heard, evening.deck(0))
}

#[test]
fn b3_a_song_that_is_deleted_or_replaced_while_it_loads_plays_to_its_end() {
    let (heard, deck) = meddle(|path| fs::remove_file(path).unwrap());
    assert_eq!((heard, &deck["damaged"]), (Some(0), &json!(false)), "deleted: {deck}");
    let (heard, deck) = meddle(|path| {
        let other = path.with_extension("new");
        wave(&other, 1.0, number(5));
        fs::rename(other, path).unwrap();
    });
    assert_eq!((heard, &deck["damaged"]), (Some(0), &json!(false)), "replaced: {deck}");
}

#[test]
#[ignore = "open: a file that another program writes into while it loads plays what was written, and nobody says so"]
fn b4_a_song_that_is_overwritten_while_it_loads_is_not_played_as_if_it_were_fine() {
    let (heard, deck) = meddle(|path| {
        let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();
        // The last 10 seconds, long before the decoder comes there.
        file.seek(SeekFrom::End(-(10 * RATE as i64 * 4))).unwrap();
        file.write_all(&number(5).to_le_bytes().repeat(10 * RATE * 2)).unwrap();
    });
    assert!(heard == Some(0) || deck["damaged"] == true, "song {heard:?} is heard: {deck}");
}

/// Pause, and the next song at once. With long blocks the deck still says that it plays.
#[test]
fn b5_how_long_a_paused_deck_refuses_the_next_song() {
    let mut lines = Vec::new();
    for frames in [256usize, 512, 1024, 2048, 4096] {
        let mut t = Trial::new(&[SPEAKERS]);
        t.load(0, level("a", 20.0, 9000), grid(120.0, 0.25));
        t.press(0, "play", Value::Null);
        for _ in 0..12 {
            block(&mut t, frames, false);
        }
        t.press(0, "play", Value::Null);
        let start = t.bench.now();
        while t.desk.wish(0, None).is_err() {
            block(&mut t, frames, false);
            t.desk.tick();
        }
        lines.push((frames, (t.bench.now() - start) / 1_000_000));
    }
    println!("frames in a block, and ms after Pause in which a load is refused: {lines:?}");
    assert!(lines[0].1 < 50, "{lines:?}");
}
