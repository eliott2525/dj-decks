//! The wrong song: loads, presses and files that overtake each other. Every song is one number, so the output says which
//! one it hears.
use super::*;
use crate::audio::Source;
use crate::mix::{Ask, answer, desk::REPLACED};
use std::collections::VecDeque;
use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::AtomicIsize;
use std::sync::mpsc;

/// What the library says about a song.
type Found = Result<(Source, Song), String>;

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

    fn found(&self, at: usize) -> Found {
        let (song, path) = &self.0[at];
        Ok((Source::snapshot(path).ok_or("This file is gone.")?, song.clone()))
    }
}

impl Shelf {
    /// The song, with all of its sound.
    fn open(&self, at: usize) -> (Song, Decoding) {
        let (song, path) = &self.0[at];
        let sound = deck_decode::open(path).unwrap();
        while sound.track.len().is_none() {
            thread::yield_now();
        }
        (song.clone(), sound)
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
    /// What the library still looks up, in the order in which it was asked.
    library: VecDeque<(crate::Request, Found)>,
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
        let mut evening = Self { asks, rack, work: Some(work), plays, asked, library: VecDeque::new() };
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

    /// As in `Mix::coming`: the deck hears of it at once, and the library looks for the song.
    fn wish(&mut self, deck: usize, found: Found) -> u64 {
        let (number, mut request) = self.request("mixLoad", json!({"deck": deck}));
        let load = Arc::new(());
        let _ = self.asks.send(Ask::Coming(deck, Arc::downgrade(&load)));
        request.coming = Some(load);
        self.library.push_back((request, found));
        number
    }

    /// The library has found the oldest ones of what it was asked for.
    fn find(&mut self, songs: usize) {
        for (request, found) in self.library.drain(..songs.min(self.library.len())) {
            let _ = self.asks.send(Ask::Song(request, found));
        }
    }

    fn load(&mut self, deck: usize, found: Found) -> u64 {
        let number = self.wish(deck, found);
        self.find(usize::MAX);
        number
    }

    fn listen(&mut self, found: Found, start: Option<f64>) -> u64 {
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
    let (mut loads, mut replaced, mut refused, mut plays, mut stolen) = (0, 0, 0, 0, 0);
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
                        (deck, evening.wish(deck, shelf.found(song)), Some(song))
                    }
                    5..=6 => (deck, evening.press(deck, "play"), None),
                    7 => (deck, evening.press(deck, "cueDown"), None),
                    8 => (deck, evening.press(deck, "cueUp"), None),
                    _ => (deck, evening.ask("mixPress", json!({"deck": deck, "press": "seek", "value": 10.0})), None),
                };
                asked.push(one);
                if dice.next(2) == 0 {
                    evening.find(1);
                }
                if dice.next(4) == 0 {
                    evening.rack.pass(0.002);
                }
            }
            evening.find(usize::MAX);
            // Both decks stand still when a round begins. So a load that comes before every Play and Cue has a free deck.
            let mut hands = [false; 2];
            for (deck, number, song) in asked {
                let answer = evening.answer(number);
                let Some(song) = song else {
                    hands[deck] = true;
                    continue;
                };
                loads += 1;
                match answer {
                    Ok(Value::Bool(true)) => on[deck] = Some(song),
                    Ok(_) => replaced += 1,
                    Err(why) => {
                        assert!(why.contains("is playing"), "{why}");
                        refused += 1;
                        stolen += u64::from(!hands[deck]);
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
    assert_eq!(stolen, 0, "loads were refused although every Play came after them");
    assert!(replaced > 20 && refused > 5 && plays > 50, "{replaced} {refused} {plays}");
}

/// Load, and Play before the file is open. A hand needs 200 ms for that, and a disk that has to wake up needs seconds.
#[test]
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

/// The old song waits on deck A. Two loads right after each other, because the first was the wrong row, and then Play. The
/// library has only found the first one, and that one opens.
/// `tests/break_sound.py` does it in the program. A song is open after some milliseconds, and later when a disk wakes up or
/// when the song was written just before the library saw it.
#[test]
fn b7_play_after_two_loads_starts_the_second_song() {
    let mut t = Trial::new(&[SPEAKERS]);
    let (wrong, right) = (level("wrong", 5.0, 9000), level("right", 5.0, 3000));
    let loads = [Arc::new(()), Arc::new(())];
    t.desk.coming(0, Arc::downgrade(&loads[0]));
    let first = t.desk.wish(0, Some(&wrong.0)).unwrap();
    t.desk.coming(0, Arc::downgrade(&loads[1]));
    t.press(0, "play", Value::Null);
    t.desk.load(0, first, Ok(wrong)).unwrap();
    let heard = loudest(&t.run(0.2)[0]);
    let second = t.desk.wish(0, Some(&right.0));
    assert!(heard == 0.0 && second.is_ok(), "{heard} of the wrong song, and then the right one gets {second:?}");
}

/// A disk that has to wake up. Play, and nothing happens for more than a second. So Play again, and then the song is there.
#[test]
fn b8_a_second_play_after_more_than_a_second_counts() {
    for (pause, starts) in [(0.3, false), (1.3, true)] {
        let mut t = Trial::new(&[SPEAKERS]);
        let new = level("new", 5.0, 3000);
        let wish = t.desk.wish(0, Some(&new.0)).unwrap();
        t.press(0, "play", Value::Null);
        t.run(pause);
        t.press(0, "play", Value::Null);
        t.run(0.2);
        t.desk.load(0, wish, Ok(new)).unwrap();
        let heard = loudest(&t.run(0.2)[0]);
        assert_eq!(heard > 0.0, starts, "the second Play came {pause} s after the first one");
    }
}

/// The wrong row is on a disk that has to wake up, and the right one isn't. The right song is on the deck and on the
/// screen, while the other file still opens for seconds. Nobody waits for that one any more.
#[test]
fn b9_a_slow_wrong_row_does_not_hold_the_right_song() {
    let mut t = Trial::new(&[SPEAKERS]);
    let (wrong, right) = (level("wrong", 5.0, 9000), level("right", 5.0, 3000));
    let loads = [Arc::new(()), Arc::new(())];
    t.desk.coming(0, Arc::downgrade(&loads[0]));
    t.desk.wish(0, Some(&wrong.0)).unwrap();
    t.desk.coming(0, Arc::downgrade(&loads[1]));
    let wish = t.desk.wish(0, Some(&right.0)).unwrap();
    assert_eq!(t.desk.load(0, wish, Ok(right)), Ok(true));
    let [_slow, done] = loads;
    drop(done);
    assert_eq!(t.deck(0)["id"], "right");
    let cue = t.ask("mixPress", json!({"deck": 0, "press": "cueDown"}));
    let cued = loudest(&t.run(0.2)[0]);
    let _ = t.ask("mixPress", json!({"deck": 0, "press": "cueUp"}));
    t.run(0.1);
    t.press(0, "play", Value::Null);
    let played = loudest(&t.run(0.2)[0]);
    assert!(cued > 0.0 && played > 0.0, "Cue says {cue:?} and plays {cued}. Play plays {played}");
}

/// What can happen on a deck: the hand chooses a song, the library finds it, its file is open, and the hands on the keys.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Choose(usize),
    Find(usize),
    /// The library doesn't find it: the file is gone.
    Miss(usize),
    Open(usize),
    Play,
    /// Held for a moment.
    Cue,
    /// More than a second, as when a disk wakes up.
    Slow,
}
use Step::{Choose, Cue, Find, Miss, Open, Play, Slow};

/// Every order in which some loads can go. The library finds the songs one after the other, and each file opens when it
/// likes.
fn orders(loads: usize) -> Vec<Vec<Step>> {
    fn grow(loads: usize, done: &mut Vec<Step>, all: &mut Vec<Vec<Step>>) {
        let chosen = done.iter().filter(|step| matches!(step, Choose(_))).count();
        let found = done.iter().filter(|step| matches!(step, Find(_))).count();
        let mut next: Vec<Step> = (0..found).map(Open).filter(|step| !done.contains(step)).collect();
        next.extend((found < chosen).then_some(Find(found)));
        next.extend((chosen < loads).then_some(Choose(chosen)));
        if next.is_empty() {
            all.push(done.clone());
        }
        for step in next {
            done.push(step);
            grow(loads, done, all);
            done.pop();
        }
    }
    let mut all = Vec::new();
    grow(loads, &mut Vec::new(), &mut all);
    all
}

/// All ways to put these steps, in this order, between the others.
fn between(order: &[Step], hands: &[Step]) -> Vec<Vec<Step>> {
    let Some((first, rest)) = hands.split_first() else { return vec![order.to_vec()] };
    let mut all = Vec::new();
    for at in 0..=order.len() {
        for tail in between(&order[at..], rest) {
            all.push([&order[..at], &[*first], &tail].concat());
        }
    }
    all
}

/// One deck of the desk, and what a DJ expects of it. Song 0 is on it at first, and song n + 1 is the load n.
struct Side<'a> {
    at: usize,
    shelf: &'a Shelf,
    loads: Vec<Option<Arc<()>>>,
    wishes: Vec<Option<u64>>,
    song: usize,
    playing: bool,
    /// Cue goes back here first, and makes no sound.
    moved: bool,
    /// The newest load, while its song isn't there.
    pending: Option<usize>,
    wished: Option<usize>,
    /// When Play was pressed for it.
    eager: Option<Nanos>,
}

impl<'a> Side<'a> {
    fn new(at: usize, shelf: &'a Shelf) -> Self {
        Self {
            at,
            shelf,
            loads: Vec::new(),
            wishes: Vec::new(),
            song: 0,
            playing: false,
            moved: false,
            pending: None,
            wished: None,
            eager: None,
        }
    }

    fn expects(&self) -> Option<usize> {
        self.playing.then_some(self.song)
    }

    fn press(&self, t: &mut Trial, press: &str) -> Result<Value, String> {
        t.ask("mixPress", json!({"deck": self.at, "press": press}))
    }

    /// Does it on the desk and in the mind of the DJ. Gives what is wrong.
    fn step(&mut self, t: &mut Trial, step: Step) -> Result<(), String> {
        let now = t.bench.now();
        let fresh = |eager: Option<Nanos>| eager.is_some_and(|when| now - when < 1_000_000_000);
        match step {
            Choose(n) => {
                let load = Arc::new(());
                t.desk.coming(self.at, Arc::downgrade(&load));
                self.loads.push(Some(load));
                (self.pending, self.wished, self.eager) = (Some(n), None, None);
            }
            // The library sees that there is a newer one, and doesn't look. Or that one came a moment too late for it.
            Find(n) if self.pending != Some(n) && (n + self.at).is_multiple_of(2) => {
                self.wishes.push(None);
                self.loads[n] = None;
            }
            Find(n) => {
                let wish = t.desk.wish(self.at, Some(&self.shelf.0[n + 1].0));
                if wish.is_ok() == self.playing {
                    return Err(format!("{step:?}: {wish:?}"));
                }
                self.wishes.push(wish.ok().filter(|wish| *wish != REPLACED));
                if self.wishes[n].is_none() {
                    self.loads[n] = None;
                }
                if self.playing {
                    self.pending = self.pending.filter(|newest| *newest != n);
                } else if self.pending == Some(n) {
                    self.wished = Some(n);
                }
            }
            Miss(n) => {
                let _ = t.desk.wish(self.at, None);
                self.wishes.push(None);
                self.loads[n] = None;
                if self.pending == Some(n) {
                    // The song before is still there, and nobody has pressed Play for it.
                    (self.pending, self.eager) = (None, None);
                }
            }
            Open(n) => {
                let Some(wish) = self.wishes[n] else { return Ok(()) };
                let loaded = t.desk.load(self.at, wish, Ok(self.shelf.open(n + 1)));
                self.loads[n] = None;
                if self.wished == Some(n) {
                    (self.song, self.moved) = (n + 1, false);
                    if self.pending == Some(n) {
                        self.playing = fresh(self.eager.take());
                        self.pending = None;
                        if loaded != Ok(true) {
                            return Err(format!("{step:?}: {loaded:?}"));
                        }
                    }
                }
            }
            Play => {
                let _ = self.press(t, "play");
                if self.playing {
                    (self.playing, self.moved) = (false, true);
                } else if self.pending.is_some() {
                    self.eager = if fresh(self.eager) { None } else { Some(now) };
                } else {
                    self.playing = true;
                }
            }
            Cue => {
                let said = self.press(t, "cueDown");
                let waits = self.pending.is_some() && !self.playing;
                if said.is_ok() == waits {
                    return Err(format!("{step:?}: {said:?}"));
                }
                let heard = heard(t)[self.at];
                let held = !waits && !self.playing && !self.moved;
                (self.playing, self.moved) = (false, false);
                if heard != held.then_some(self.song) {
                    return Err(format!("Cue is held, and {heard:?} is heard"));
                }
                let _ = self.press(t, "cueUp");
            }
            Slow => drop(t.run(1.2)),
        }
        Ok(())
    }
}

/// The song that each deck plays: deck A into the room, and deck B only into the headphones. 9 is something else.
fn heard(t: &mut Trial) -> [Option<usize>; 2] {
    let sound = t.run(0.04);
    [0, 2].map(|channel| {
        let number = sound[channel].last().unwrap() * 65_536.0 / 1000.0;
        (number != 0.0).then(|| if (number - number.round()).abs() < 0.02 { number.round() as usize - 1 } else { 9 })
    })
}

/// Both decks at the same time, each with steps of its own. After each step both must play what the DJ expects.
fn both_decks(shelf: &Shelf, steps: [&[Step]; 2], dice: &mut Dice) -> Result<(), String> {
    let mut t = Trial::new(&[FOUR]);
    t.hear("separate");
    t.turn("phones", 0, 1.0);
    t.turn("cue", 1, 1.0);
    t.turn("fader", 1, 0.0);
    let mut sides = [Side::new(0, shelf), Side::new(1, shelf)];
    for deck in 0..2 {
        t.load(deck, shelf.open(0), None);
    }
    let mut left = steps;
    while left.iter().any(|steps| !steps.is_empty()) {
        let deck = dice.next(2);
        let Some((step, rest)) = left[deck].split_first() else { continue };
        left[deck] = rest;
        let place =
            |why: String| format!("deck {}, {step:?} number {}: {why}", NAMES[deck], steps[deck].len() - rest.len());
        sides[deck].step(&mut t, *step).map_err(place)?;
        let (heard, expected) = (heard(&mut t), [0, 1].map(|deck| sides[deck].expects()));
        if heard != expected {
            return Err(place(format!("{heard:?} is heard and not {expected:?}")));
        }
    }
    // And now Play, on a deck that nobody touches any more.
    for deck in 0..2 {
        if !sides[deck].playing {
            sides[deck].step(&mut t, Play)?;
        }
        let heard = heard(&mut t)[deck];
        if heard != sides[deck].expects() {
            return Err(format!(
                "deck {}, Play at the end: {heard:?} and not {:?}",
                NAMES[deck],
                sides[deck].expects()
            ));
        }
    }
    Ok(())
}

/// Two loads in every order with hands at every point in between, and some of the many more with three. Files open at once
/// or after more than a second, or are gone. The other deck does something else at the same time. DECKS_SEEDS=7 takes the
/// whole list.
#[test]
fn b10_loads_and_hands_in_every_order() {
    let hands: [&[Step]; 8] =
        [&[Play], &[Cue], &[Play, Play], &[Play, Cue], &[Cue, Play], &[Play, Slow], &[Slow, Play], &[Play, Slow, Play]];
    let every = |loads: usize| -> Vec<Vec<Step>> {
        let all = orders(loads);
        hands.iter().flat_map(|hands| all.iter().flat_map(|order| between(order, hands))).collect()
    };
    let (two, three) = (every(2), every(3));
    let mut dice = Dice(4_000);
    let mut all = two.clone();
    all.extend((0..1_500).map(|_| three[dice.next(three.len())].clone()));
    // Each deck takes an order of its own from the list, and no two runs have the same ones together.
    for at in (1..all.len()).rev() {
        all.swap(at, dice.next(at + 1));
    }
    let list = all.len();
    // In each fourth one, a file is gone. More often than not the newest one, because that could wake an older one.
    for steps in all.iter_mut().step_by(4) {
        let loads = steps.iter().filter(|step| matches!(step, Choose(_))).count();
        let gone = if dice.next(3) > 0 { loads - 1 } else { dice.next(loads) };
        steps.retain(|step| *step != Open(gone));
        steps.iter_mut().filter(|step| **step == Find(gone)).for_each(|step| *step = Miss(gone));
    }
    all.truncate(seeds(1) as usize * 500);
    let shelf = Shelf::new(&[4.0; 4]);
    let next = AtomicU64::new(0);
    let wrong = Mutex::new(Vec::new());
    let work = || {
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some([a, b]) = all.as_chunks::<2>().0.get(n as usize) else { return };
            let pair: [&[Step]; 2] = [a, b];
            if let Err(why) = both_decks(&shelf, pair, &mut Dice(7_000 + n)) {
                wrong.lock().unwrap().push((pair[0].len() + pair[1].len(), format!("{why}\n      {pair:?}")));
            }
        }
    };
    let start = std::time::Instant::now();
    thread::scope(|scope| (0..4).for_each(|_| drop(scope.spawn(work))));
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort();
    println!(
        "{} of {list} orders, in pairs, in {:.0} s. The list has all {} with two loads, and some of the {} with three. {} \
         pairs go wrong",
        all.len(),
        start.elapsed().as_secs_f64(),
        two.len(),
        three.len(),
        wrong.len()
    );
    wrong.iter().take(8).for_each(|(_, why)| println!("  {why}"));
    assert!(wrong.is_empty(), "{} wrong", wrong.len());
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
