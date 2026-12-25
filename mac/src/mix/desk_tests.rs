//! The decks, the mixer and the ways out, with a card that only goes on when a test says so. The sounds are ticks and
//! noise, made here.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;

const RATE: usize = 44_100;
const BLOCK: usize = 256;

/// Counts the times that this thread asks for memory.
struct Counting;
thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });

// SAFETY: hands everything to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        let _ = ASKED.try_with(|n| n.set(n.get() + 1));
        unsafe { System.dealloc(at, layout) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: &'static str,
    channels: usize,
    rate: u32,
}

/// The outputs of a pretend computer. The first row is the one of the system.
#[derive(Default)]
struct Bench {
    clock: AtomicU64,
    rows: Mutex<Vec<Row>>,
    runs: Mutex<Option<(Row, Arc<Stage>)>>,
    /// Blocks that the card asks for before `open` returns, as a real one may, and the first channel of them.
    early: AtomicU64,
    first: Mutex<Vec<f32>>,
    /// What the next device turns out to be when it opens, in place of what was asked for.
    becomes: Mutex<Option<&'static str>>,
    /// The last number of the first channel before a card stopped.
    last: AtomicU32,
    opens: AtomicU64,
    /// Blocks that cards asked for in [`Trial::run`], [`Trial::sleep`] and while the sound falls.
    asked: AtomicU64,
    /// Goes up when everything is pulled out and plugged in again. A card from before is dead then, whatever its name.
    plugs: AtomicU64,
}

struct Pulled(Arc<Bench>, u64);

fn place(id: &str) -> Place {
    match id {
        "built-in speakers" => Place::Speakers,
        "all at once" => Place::Several,
        _ => Place::Unknown,
    }
}

impl Outputs for Arc<Bench> {
    fn now(&self) -> Nanos {
        self.clock.load(Ordering::Relaxed)
    }

    fn devices(&self) -> Vec<Device> {
        let row = |(i, r): (usize, &Row)| Device {
            id: r.id.into(),
            name: r.id.into(),
            channels: r.channels,
            default: i == 0,
            place: place(r.id),
        };
        self.rows.lock().unwrap().iter().enumerate().map(row).collect()
    }

    fn rest(&self, time: Duration) {
        let Some((row, stage)) = self.runs.lock().unwrap().clone() else { return };
        let length = BLOCK as u64 * 1_000_000_000 / u64::from(row.rate);
        let mut out = vec![0.0; BLOCK * row.channels];
        for _ in 0..(time.as_nanos() as u64).div_ceil(length) {
            let now = self.now();
            stage.fill(&mut out, row.channels, false, Some(now + length), || now);
            self.clock.fetch_add(length, Ordering::Relaxed);
            self.asked.fetch_add(1, Ordering::Relaxed);
        }
        self.last.store(out[out.len() - row.channels].abs().to_bits(), Ordering::Relaxed);
    }

    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String> {
        let row = self.rows.lock().unwrap().iter().find(|r| id.is_none_or(|id| id == r.id)).cloned();
        let mut row = row.ok_or("No sound output is connected.")?;
        row.id = self.becomes.lock().unwrap().take().unwrap_or(row.id);
        check_rate(row.id, f64::from(row.rate))?;
        stage.restart(row.rate);
        let mut runs = self.runs.lock().unwrap();
        assert!(runs.is_none(), "two cards at the same time");
        *runs = Some((row.clone(), stage.clone()));
        self.opens.fetch_add(1, Ordering::Relaxed);
        let mut first = self.first.lock().unwrap();
        for _ in 0..self.early.load(Ordering::Relaxed) {
            let mut out = vec![0.0; BLOCK * row.channels];
            let now = self.now();
            let length = BLOCK as u64 * 1_000_000_000 / u64::from(row.rate);
            stage.fill(&mut out, row.channels, false, Some(now + length), || now);
            self.clock.fetch_add(length, Ordering::Relaxed);
            first.extend(out.iter().step_by(row.channels));
        }
        let device = Device {
            id: row.id.into(),
            name: row.id.into(),
            channels: row.channels,
            default: true,
            place: place(row.id),
        };
        Ok((
            Opened { device, rate: row.rate, block: BLOCK as u32 },
            Box::new(Pulled(self.clone(), self.plugs.load(Ordering::Relaxed))),
        ))
    }
}

impl Card for Pulled {
    fn look(&mut self) -> Seen {
        if self.1 != self.0.plugs.load(Ordering::Relaxed) {
            return Seen::Lost;
        }
        let runs = self.0.runs.lock().unwrap();
        let now = &runs.as_ref().unwrap().0;
        let rows = self.0.rows.lock().unwrap();
        match rows.iter().find(|r| r.id == now.id) {
            Some(row) if row == now => Seen::Fine,
            Some(row) if row.channels == now.channels => Seen::Again,
            _ => Seen::Lost,
        }
    }
}

impl Drop for Pulled {
    fn drop(&mut self) {
        *self.0.runs.lock().unwrap() = None;
    }
}

struct Trial {
    bench: Arc<Bench>,
    desk: Desk,
    /// When the thread of the desk comes by, for the tests that count that too.
    next: Nanos,
}

/// A stereo file of 16 bits with the same number on both sides.
fn sound(name: &str, seconds: f64, number: impl FnMut(usize) -> i16) -> (Song, Decoding) {
    let frames = (seconds * RATE as f64) as usize;
    let data: Vec<u8> = (0..frames).map(number).flat_map(|n| [n.to_le_bytes(), n.to_le_bytes()]).flatten().collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend((RATE as u32).to_le_bytes());
    wav.extend((RATE as u32 * 4).to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    static FILES: AtomicU64 = AtomicU64::new(0);
    let file = format!("decks-mix-{}-{}.wav", std::process::id(), FILES.fetch_add(1, Ordering::Relaxed));
    let path: PathBuf = std::env::temp_dir().join(file);
    fs::write(&path, wav).unwrap();
    let decoding = deck_decode::open(&path).unwrap();
    while decoding.track.len().is_none() {
        std::thread::yield_now();
    }
    fs::remove_file(path).unwrap();
    let song = Song { id: name.into(), title: name.into(), artist: String::new(), seconds, grid: None };
    (song, decoding)
}

fn noise(mut seed: u32) -> impl FnMut(usize) -> i16 {
    move |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as i16
    }
}

fn silence(_: usize) -> i16 {
    0
}

fn grid(bpm: f64, first: f64) -> Option<Grid> {
    Some(Grid { bpm, first, bar: true })
}

impl Trial {
    fn new(rows: &[(&'static str, usize, u32)]) -> Self {
        let bench = Arc::new(Bench::default());
        bench.clock.store(1_000_000_000, Ordering::Relaxed);
        let mut trial = Self { desk: Desk::new(Box::new(bench.clone())), bench, next: 0 };
        trial.plug(rows);
        trial.ask("mixOpen", json!({})).unwrap();
        trial
    }

    fn plug(&self, rows: &[(&'static str, usize, u32)]) {
        *self.bench.rows.lock().unwrap() =
            rows.iter().map(|&(id, channels, rate)| Row { id, channels, rate }).collect();
    }

    fn ask(&mut self, op: &str, args: Value) -> Result<Value, String> {
        let now = self.bench.now();
        self.desk.request(op, &args, now)
    }

    fn press(&mut self, deck: usize, press: &str, value: Value) {
        self.ask("mixPress", json!({"deck": deck, "press": press, "value": value})).unwrap();
    }

    fn turn(&mut self, control: &str, deck: usize, value: f64) {
        self.ask("mixTurn", json!({"deck": deck, "control": control, "value": value})).unwrap();
    }

    fn load(&mut self, deck: usize, (mut song, sound): (Song, Decoding), grid: Option<Grid>) {
        song.grid = grid;
        let wish = self.desk.wish(deck, Some(&song)).unwrap();
        assert_eq!(self.desk.load(deck, wish, Ok((song, sound))), Ok(true));
        self.run(0.1);
    }

    /// Lets the card ask for so many seconds of sound. Gives each channel.
    fn run(&mut self, seconds: f64) -> Vec<Vec<f32>> {
        let Some((row, stage)) = self.bench.runs.lock().unwrap().clone() else { return Vec::new() };
        let mut out = vec![0.0; BLOCK * row.channels];
        let mut all = vec![Vec::new(); row.channels];
        let length = BLOCK as u64 * 1_000_000_000 / u64::from(row.rate);
        for _ in 0..(seconds * f64::from(row.rate) / BLOCK as f64).ceil() as usize {
            let now = self.bench.now();
            stage.fill(&mut out, row.channels, false, Some(now + length), || now);
            for (channel, all) in all.iter_mut().enumerate() {
                all.extend(out.iter().skip(channel).step_by(row.channels));
            }
            self.bench.clock.fetch_add(length, Ordering::Relaxed);
            self.bench.asked.fetch_add(1, Ordering::Relaxed);
            self.desk.tick();
        }
        all
    }

    fn deck(&mut self, deck: usize) -> Value {
        self.desk.state()["decks"][deck].clone()
    }

    fn place(&mut self, deck: usize) -> f64 {
        // From the engine and not from the speaker, because these tests ask while the deck stands still.
        self.desk.decks[deck].remote.report(0).status.position
    }

    fn listen(&self) -> Listen {
        self.desk.shared.listen()
    }

    /// The owner chooses what to hear, and says that only their headphones are on this output.
    fn hear(&mut self, to: &str) {
        let args = self.said(to);
        self.ask("mixListen", args).unwrap();
    }

    /// The question for this output, with the answer that only headphones play it.
    fn said(&self, to: &str) -> Value {
        json!({"to": to, "alone": self.desk.opened})
    }

    fn choose(&mut self, id: &str) {
        self.ask("mixOutput", json!({"id": id})).unwrap();
    }

    /// Time passes, and the desk looks at the outputs.
    fn wait(&mut self, nanos: u64) {
        self.bench.clock.fetch_add(nanos, Ordering::Relaxed);
        self.desk.tick();
    }

    /// The first block after a sleep.
    fn sleep(&mut self) -> Vec<f32> {
        let (row, stage) = self.bench.runs.lock().unwrap().clone().unwrap();
        let now = self.bench.now();
        let mut out = vec![1.0; BLOCK * row.channels];
        stage.fill(&mut out, row.channels, true, None, || now);
        self.bench.asked.fetch_add(1, Ordering::Relaxed);
        out
    }

    fn opens(&self) -> u64 {
        self.bench.opens.load(Ordering::Relaxed)
    }

    fn note(&mut self) -> String {
        self.desk.state()["note"]["text"].as_str().unwrap().into()
    }

    /// Nothing runs, both decks are paused, and an hour with these outputs changes nothing: it waits for a choice.
    fn waits(&mut self, rows: &[(&'static str, usize, u32)]) {
        let opens = self.opens();
        self.plug(rows);
        for _ in 0..20 {
            self.wait(LOOK);
            self.ask("mixOpen", json!({})).unwrap();
        }
        self.wait(3600 * 1_000_000_000);
        let state = self.desk.state();
        assert!(state["output"].is_null() && self.bench.runs.lock().unwrap().is_none(), "{state}");
        assert_eq!((self.opens(), self.listen()), (opens, Listen::Room));
        for deck in state["decks"].as_array().unwrap().iter().filter(|deck| !deck.is_null()) {
            assert_eq!(deck["state"], "paused");
        }
    }
}

fn loudest(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |m, n| m.max(n.abs()))
}

const PHONES: (&str, usize, u32) = ("headphones", 2, 48_000);
const SPEAKERS: (&str, usize, u32) = ("speakers", 2, 44_100);
const FOUR: (&str, usize, u32) = ("interface", 4, 48_000);

/// Deck A plays noise into the room. Deck B plays `next` behind a closed fader, with Cue on.
fn cueing(rows: &[(&'static str, usize, u32)], next: impl FnMut(usize) -> i16) -> Trial {
    let mut t = Trial::new(rows);
    t.load(0, sound("a", 4.0, noise(1)), grid(120.0, 0.5));
    t.load(1, sound("b", 4.0, next), grid(120.0, 0.5));
    t.turn("phones", 0, 1.0);
    t.turn("cue", 1, 1.0);
    t.press(0, "play", Value::Null);
    t.press(1, "play", Value::Null);
    t.run(0.2);
    t
}

#[test]
fn cue_never_reaches_the_room() {
    // Twins: the same hands, but deck B has noise in one and silence in the other. The room can't tell them apart.
    let twins = |listen: &str, rows| {
        [cueing(rows, noise(2)), cueing(rows, silence)].map(|mut t| {
            t.hear(listen);
            t.run(0.1);
            t.run(0.5)
        })
    };
    let [one, two] = twins("room", &[PHONES]);
    assert!(loudest(&one[0]) > 0.4, "deck A is heard");
    assert_eq!(one, two);

    let [one, two] = twins("separate", &[FOUR]);
    assert_eq!(one[..2], two[..2], "outputs 1 and 2 are the room");
    assert!(loudest(&one[2]) > 0.4 && loudest(&two[2]) == 0.0, "outputs 3 and 4 have only the cued deck");

    let [one, two] = twins("split", &[PHONES]);
    assert_eq!(one[1], two[1], "the right side is the room");
    assert!(loudest(&one[0]) > 0.4 && loudest(&two[0]) == 0.0, "the left side is the cued deck");

    let [one, two] = twins("phones", &[PHONES]);
    assert!(loudest(&one[0]) > 0.4 && loudest(&two[0]) == 0.0);
}

#[test]
fn a_lost_output_waits_for_a_choice() {
    for to in ["room", "phones", "split"] {
        // The headphones are pulled out while both decks play, and the speakers are there.
        let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
        t.hear(to);
        t.run(0.2);
        let place = t.place(1);
        t.plug(&[SPEAKERS]);
        t.run(0.6);
        assert!(t.note().contains("headphones was disconnected"), "{}", t.note());
        assert!((t.place(1) - place) / (RATE as f64) < 0.7);
        t.waits(&[SPEAKERS]);
        // Also when the same headphones come back.
        t.waits(&[PHONES, SPEAKERS]);
        assert!(t.ask("mixPress", json!({"deck": 0, "press": "play"})).is_err());
        let said = t.said(to);
        assert!(t.ask("mixListen", said).is_err());

        // Chosen: the room, and nothing plays before Play. Deck B with Cue on is not on the speakers.
        t.choose("speakers");
        assert_eq!((t.listen(), loudest(&t.run(0.5)[0])), (Listen::Room, 0.0));
        t.press(1, "play", Value::Null);
        assert_eq!(loudest(&t.run(0.5)[0]), 0.0);
        // What was said about the headphones doesn't count here.
        assert_eq!(t.desk.state()["output"]["alone"], false);
        assert!(t.ask("mixListen", json!({"to": "phones"})).is_err());
        assert_eq!(loudest(&t.run(0.3)[0]), 0.0);
        t.press(0, "play", Value::Null);
        assert!(loudest(&t.run(0.3)[0]) > 0.4);
    }
}

#[test]
fn a_card_with_other_channels_is_another_output() {
    // An Aggregate Device that loses its first part still has four outputs, but 3 and 4 are now other wires. More channels
    // can mean the same.
    for channels in [1, 2, 3, 4, 8] {
        let mut t = cueing(&[("interface", 6, 48_000)], noise(2));
        t.hear("separate");
        t.run(0.2);
        t.plug(&[("interface", channels, 48_000)]);
        t.run(0.6);
        t.waits(&[("interface", channels, 48_000)]);
        t.choose("interface");
        assert_eq!(t.listen(), Listen::Room);
        t.press(1, "play", Value::Null);
        assert!(t.run(0.5).iter().all(|heard| loudest(heard) == 0.0), "{channels}");
        assert_eq!(t.ask("mixListen", json!({"to": "separate"})).is_ok(), channels > 3);
    }

    // The blocks before anyone looks have the room alone, also when the card asks for fewer channels from one to the next.
    let mut t = cueing(&[FOUR], noise(2));
    t.hear("separate");
    t.press(0, "play", Value::Null);
    t.run(0.1);
    let (stage, clock) = (t.desk.stage.clone(), t.bench.now());
    for channels in [1, 2, 3] {
        // At full volume on four outputs, and in the next block there are fewer.
        for _ in 0..4 {
            stage.fill(&mut [0.0; 4 * BLOCK], 4, false, None, || clock);
        }
        let mut narrow = vec![1.0; BLOCK * channels];
        stage.fill(&mut narrow, channels, false, None, || clock);
        assert!(narrow.iter().all(|n| *n == 0.0), "{channels}");
    }
}

#[test]
fn a_card_with_four_outputs_never_has_the_headphones_on_one_and_two() {
    let mut t = cueing(&[FOUR], noise(2));
    for to in ["phones", "split"] {
        let said = t.said(to);
        let why = t.ask("mixListen", said).unwrap_err();
        assert!(why.contains("Separate outputs"), "{why}");
        assert!(t.desk.state()["output"]["never"][to].is_string());
    }
    // Even if somebody got past that.
    for listen in [Listen::Phones, Listen::Split] {
        t.desk.shared.set_listen(listen);
        t.press(0, "play", Value::Null);
        t.run(0.1);
        assert!(t.run(0.3).iter().all(|heard| loudest(heard) == 0.0), "{listen:?}");
        t.press(0, "play", Value::Null);
    }
}

#[test]
fn the_headphones_mix_on_a_shared_output_needs_a_yes() {
    let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
    for to in ["phones", "split"] {
        assert!(t.ask("mixListen", json!({"to": to})).is_err());
        for wrong in [json!(true), json!("yes"), json!(0), json!(2)] {
            assert!(t.ask("mixListen", json!({"to": to, "alone": wrong})).is_err());
        }
        assert_eq!(t.listen(), Listen::Room);
    }
    t.hear("phones");
    // Said once, it counts for going back and forth.
    for to in ["split", "room", "phones"] {
        t.ask("mixListen", json!({"to": to})).unwrap();
        t.run(0.1);
    }
    // Another output that the owner chooses, and back: they are asked again.
    for id in ["speakers", "headphones"] {
        t.choose(id);
        assert_eq!((t.listen(), t.desk.state()["output"]["alone"].clone()), (Listen::Room, json!(false)));
        assert!(t.ask("mixListen", json!({"to": "phones"})).is_err());
    }
    assert!(loudest(&t.run(0.2)[0]) > 0.4, "the decks play on when the owner chooses another output");
    // The same output, chosen once more, changes nothing.
    t.hear("phones");
    let opens = t.opens();
    for id in ["headphones", ""] {
        t.choose(id);
        assert_eq!((t.listen(), t.opens()), (Listen::Phones, opens));
    }
}

/// The answer to the question is on its way while another output opens, or the same one opens again.
#[test]
fn a_late_answer_counts_for_no_other_output() {
    for (id, opens) in [("speakers", true), ("call", false)] {
        let mut t = cueing(&[PHONES, SPEAKERS, ("call", 1, 16_000)], noise(2));
        let late = t.said("phones");
        assert_eq!(t.ask("mixOutput", json!({"id": id})).is_ok(), opens);
        assert!(t.ask("mixListen", late).is_err());
        assert_eq!((t.listen(), t.desk.state()["output"]["alone"].clone()), (Listen::Room, json!(false)));
    }
    // The question was open when the computer fell asleep, and nothing but the room was heard.
    let mut t = cueing(&[PHONES], noise(2));
    let late = t.said("phones");
    t.sleep();
    assert!(t.ask("mixListen", late).is_err());
    assert_eq!(t.listen(), Listen::Room);
}

/// The plug moves while the owner reads the question, and nobody has looked since.
#[test]
fn an_answer_counts_only_if_the_output_is_still_the_same() {
    for (rows, plugs) in
        [(&[SPEAKERS][..], 0), (&[("headphones", 2, 96_000), SPEAKERS][..], 0), (&[PHONES, SPEAKERS][..], 1)]
    {
        let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
        t.press(0, "play", Value::Null);
        t.run(0.2);
        let late = t.said("phones");
        t.plug(rows);
        t.bench.plugs.fetch_add(plugs, Ordering::Relaxed);
        assert!(t.ask("mixListen", late).is_err(), "{rows:?}");
        assert_eq!(t.listen(), Listen::Room);
        assert!(t.run(0.3).iter().all(|heard| loudest(heard) == 0.0), "{rows:?}");
    }
}

#[test]
fn known_speakers_never_get_the_headphones_mix() {
    let mut t = Trial::new(&[]);
    for (id, channels, all) in [
        ("built-in speakers", 2, true),
        ("built-in speakers", 6, true),
        ("all at once", 2, false),
        ("all at once", 4, false),
    ] {
        t.plug(&[(id, channels, 48_000)]);
        t.choose(id);
        for to in ["phones", "split", "separate"] {
            let said = t.said(to);
            // Several devices with four outputs together can have headphones on the second one.
            let fits = !all && to == "separate" && channels > 3;
            assert_eq!(t.ask("mixListen", said).is_ok(), fits, "{to} on {id} with {channels}");
            assert_eq!(t.desk.state()["output"]["never"][to].is_null(), fits);
        }
        assert!(t.desk.state()["output"]["never"]["room"].is_null());
        t.plug(&[]);
        t.wait(LOOK);
    }
}

/// Pulled out and replaced in the half second before anybody looked, and then the new one doesn't open. The old one must
/// not go on.
#[test]
fn a_failed_choice_never_brings_back_an_output_that_is_gone() {
    const CALL: (&str, usize, u32) = ("call", 1, 16_000);
    // Gone, or back under the same name. Speakers can be on it now.
    for (rows, plugs) in [(&[SPEAKERS, CALL][..], 0), (&[PHONES, SPEAKERS, CALL][..], 1)] {
        let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
        t.plug(rows);
        t.bench.plugs.fetch_add(plugs, Ordering::Relaxed);
        assert!(t.ask("mixOutput", json!({"id": "call"})).is_err());
        t.waits(&[PHONES, SPEAKERS]);
    }
}

/// The look before a choice finds something. It must not say that the owner still has to choose, or that the sound stays.
#[test]
fn a_choice_before_the_next_look_says_what_is_true() {
    let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
    t.plug(&[SPEAKERS]);
    t.choose("speakers");
    assert_eq!(t.note(), "headphones was disconnected or changed. Both decks are paused.");
    assert_eq!((t.deck(0)["state"].clone(), t.deck(1)["state"].clone()), (json!("paused"), json!("paused")));
    // The Mac takes the speakers, and the owner chooses them too.
    let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
    t.plug(&[SPEAKERS, PHONES]);
    t.choose("speakers");
    assert_eq!((t.note(), t.deck(0)["state"].clone()), (String::new(), json!("playing")));
}

#[test]
fn after_a_sleep_the_headphones_mix_is_gone_from_the_first_number_on() {
    for to in ["phones", "split"] {
        let mut t = cueing(&[PHONES], noise(2));
        t.press(0, "play", Value::Null);
        t.hear(to);
        t.run(0.2);
        let late = t.said(to);
        assert_eq!(loudest(&t.sleep()), 0.0);
        let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
        let now = t.bench.now();
        // The press was on its way when the computer fell asleep, and comes in between.
        t.desk.shared.set_listen(Listen::Phones);
        let mut out = vec![1.0; BLOCK * row.channels];
        stage.fill(&mut out, row.channels, false, None, || now);
        assert_eq!(loudest(&out), 0.0);
        // The owner presses before the desk has looked. They have to say it again.
        // What they said before the sleep comes late, and counts no more.
        assert!(t.ask("mixListen", late).is_err());
        assert!(t.ask("mixListen", json!({"to": to})).is_err());
        assert!(t.note().contains("slept"), "{}", t.note());
        assert_eq!(loudest(&t.run(0.5)[0]), 0.0);
        t.hear(to);
        assert!(loudest(&t.run(0.2)[0]) > 0.4);
    }
    // Outputs of its own can't have become something else.
    let mut t = cueing(&[FOUR], noise(2));
    t.hear("separate");
    t.sleep();
    t.run(0.1);
    assert_eq!(t.listen(), Listen::Separate);
}

#[test]
fn another_rate_opens_the_same_output_again() {
    for (row, to, after) in [
        (PHONES, "room", Listen::Room),
        (PHONES, "phones", Listen::Room),
        (PHONES, "split", Listen::Room),
        (FOUR, "separate", Listen::Separate),
    ] {
        let mut t = cueing(&[row], noise(2));
        t.hear(to);
        t.run(0.1);
        t.plug(&[(row.0, row.1, 96_000)]);
        t.run(0.6);
        let state = t.desk.state();
        assert_eq!((&state["output"]["rate"], &state["decks"][0]["state"]), (&json!(96_000), &json!("playing")));
        assert_eq!((t.listen(), t.opens()), (after, 2));
        assert_eq!(t.note().contains("without Cue"), to != "room" && to != "separate");
        assert!(loudest(&t.run(0.2)[0]) > 0.4, "the room plays on");
    }
    // At a rate that can't be used, it is as good as gone.
    let mut t = cueing(&[PHONES, SPEAKERS], noise(2));
    t.hear("phones");
    t.plug(&[("headphones", 2, 16_000), SPEAKERS]);
    t.run(0.6);
    assert!(t.note().contains("16 kHz"), "{}", t.note());
    t.waits(&[PHONES, SPEAKERS]);
}

/// The system may switch to other headphones, a television or a call at any time. A mix stays where it is.
#[test]
fn another_output_of_the_system_changes_nothing() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 20.0, noise(1)), grid(120.0, 0.5));
    t.press(0, "play", Value::Null);
    let opens = t.opens();
    for rows in [&[PHONES, SPEAKERS][..], &[("call", 1, 16_000), SPEAKERS], &[SPEAKERS], &[SPEAKERS, PHONES]] {
        t.plug(rows);
        t.run(0.6);
        assert_eq!((&t.desk.state()["output"]["id"], t.opens()), (&json!("speakers"), opens));
        assert!(loudest(&t.run(0.3)[0]) > 0.4);
    }
    assert_eq!(t.note(), "Your Mac plays through headphones now. Decks stays on speakers.");
    assert_eq!(t.desk.state()["follows"], false);
    // Until the owner wants it.
    t.plug(&[PHONES, SPEAKERS]);
    t.choose("");
    let state = t.desk.state();
    assert_eq!((&state["output"]["id"], &state["follows"]), (&json!("headphones"), &json!(true)));
}

/// Between the list on the page and the choice, the plug has moved. The card asks for blocks before anybody knows.
#[test]
fn an_output_that_became_another_one_before_it_opens_gets_nothing() {
    for plays in [false, true] {
        let mut t = cueing(&[SPEAKERS, PHONES], noise(2));
        if !plays {
            t.plug(&[]);
            t.run(0.6);
            t.plug(&[SPEAKERS, PHONES]);
        }
        t.bench.early.store(6, Ordering::Relaxed);
        t.bench.becomes.lock().unwrap().replace("headphones#speakers");
        assert!(t.ask("mixOutput", json!({"id": "headphones"})).is_err());
        assert_eq!(loudest(&t.bench.first.lock().unwrap()), 0.0, "not one block with sound");
        if plays {
            assert_eq!(t.desk.state()["output"]["id"], "speakers");
            assert!(loudest(&t.run(0.2)[0]) > 0.4, "the output that played goes on");
        } else {
            t.waits(&[SPEAKERS, PHONES]);
        }
    }
}

#[test]
fn without_any_output_the_decks_pause_and_stay_paused() {
    let mut t = cueing(&[PHONES], noise(2));
    t.plug(&[]);
    t.run(0.6);
    assert!(t.ask("mixPress", json!({"deck": 0, "press": "play"})).is_err());
    assert!(t.ask("mixOutput", json!({"id": ""})).is_err());
    t.waits(&[]);
    t.waits(&[SPEAKERS]);
    t.choose("");
    assert_eq!(loudest(&t.run(0.5)[0]), 0.0);
    t.press(0, "play", Value::Null);
    assert!(loudest(&t.run(0.3)[0]) > 0.4);
}

/// Mix opens without any output, or with one that can't be used. One that comes later doesn't open by itself.
#[test]
fn a_first_output_that_does_not_open_waits_too() {
    for (rows, why) in [(&[][..], "No sound output"), (&[("call", 1, 16_000), SPEAKERS], "16 kHz")] {
        let mut t = Trial::new(rows);
        assert!(t.desk.state()["trouble"].as_str().unwrap().contains(why));
        t.waits(&[SPEAKERS]);
        t.choose("speakers");
        assert_eq!((&t.desk.state()["output"]["id"], &t.desk.state()["trouble"]), (&json!("speakers"), &Value::Null));
    }
    // Chosen earlier, and gone while Mix was closed.
    let mut t = Trial::new(&[SPEAKERS, PHONES]);
    t.choose("headphones");
    t.ask("mixClose", json!({})).unwrap();
    t.plug(&[SPEAKERS]);
    t.ask("mixOpen", json!({})).unwrap();
    t.waits(&[SPEAKERS]);
}

#[test]
fn a_play_on_a_dead_output_does_not_start_later() {
    let mut t = Trial::new(&[PHONES]);
    t.load(0, sound("a", 4.0, noise(1)), grid(120.0, 0.5));
    // The cable is already out, and nobody has noticed yet.
    t.plug(&[]);
    t.press(0, "play", Value::Null);
    t.wait(LOOK);
    assert_eq!((&t.desk.state()["output"], &t.deck(0)["state"]), (&Value::Null, &json!("paused")));
    t.plug(&[SPEAKERS]);
    t.choose("speakers");
    assert_eq!(loudest(&t.run(0.5)[0]), 0.0);
}

#[test]
fn after_closing_no_output_opens_again() {
    for heard in [0.0, 0.2] {
        let mut t = Trial::new(&[SPEAKERS]);
        t.load(0, sound("a", 4.0, noise(1)), grid(120.0, 0.5));
        t.press(0, "play", Value::Null);
        t.run(heard);
        t.ask("mixClose", json!({})).unwrap();
        for _ in 0..30 {
            assert!(t.bench.runs.lock().unwrap().is_none());
            t.bench.clock.fetch_add(100_000_000, Ordering::Relaxed);
            t.desk.tick();
        }
        assert!(!t.desk.tick() && !t.desk.sounding().load(Ordering::Acquire));
        // The decks don't go on by themselves either.
        let state = t.ask("mixOpen", json!({})).unwrap();
        assert_eq!((&state["output"]["id"], &state["decks"][0]["state"]), (&json!("speakers"), &json!("paused")));
        assert_eq!(loudest(&t.run(0.5)[0]), 0.0);
    }
}

#[test]
fn an_output_that_does_not_open_leaves_the_music_alone() {
    let mut t = cueing(&[PHONES, ("call", 1, 16_000)], noise(2));
    let why = t.ask("mixOutput", json!({"id": "call"})).unwrap_err();
    assert!(why.contains("16 kHz"), "{why}");
    let state = t.desk.state();
    assert_eq!((&state["output"]["id"], &state["decks"][0]["state"]), (&json!("headphones"), &json!("playing")));
    assert!(loudest(&t.run(0.2)[0]) > 0.4);
    // With the headphones mix on, the room comes back in its place, and the words say so.
    t.hear("phones");
    let why = t.ask("mixOutput", json!({"id": "call"})).unwrap_err();
    assert!(why.ends_with("You hear the room again, without Cue."), "{why}");
    assert_eq!((t.listen(), t.desk.state()["output"]["alone"].clone()), (Listen::Room, json!(false)));
    // On four outputs the headphones stay on theirs.
    let mut t = cueing(&[FOUR, ("call", 1, 16_000)], noise(2));
    t.hear("separate");
    assert!(t.ask("mixOutput", json!({"id": "call"})).unwrap_err().ends_with("a call."));
    assert_eq!(t.listen(), Listen::Separate);
}

#[test]
fn a_track_waits_on_its_first_beat() {
    let gap = |bpm: f64| 60.0 / bpm;
    // At the start, less than the shortest jump after it, between beats, and more than one long jump away.
    let firsts = [0.0, 0.005, 0.4321, 1.234, 70.3 * gap(174.0), 64.0 * gap(174.0), 64.01 * gap(174.0)];
    for first in firsts {
        let mut t = Trial::new(&[SPEAKERS]);
        t.load(0, sound("a", 40.0, noise(1)), grid(174.0, first));
        let expected = if first < gap(174.0) / 32.0 { 0.0 } else { (first * RATE as f64).round() };
        assert!((t.place(0) - expected).abs() <= 1.0, "{first}: {} and not {expected}", t.place(0));
        let deck = t.deck(0);
        assert_eq!((&deck["cue"], &deck["state"]), (&json!(t.place(0) / RATE as f64), &json!("paused")), "{first}");
        assert_eq!(loudest(&t.run(0.3)[0]), 0.0, "no sound before Play");
    }
}

#[test]
fn a_click_on_the_overview_goes_there_in_time() {
    let beat = 60.0 / 128.0;
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 200.0, noise(1)), grid(128.0, 0.3));
    let on = |t: &mut Trial| (t.place(0) / RATE as f64 - 0.3) / beat;
    // Paused: the nearest beat, also hundreds of beats away, and always inside the track.
    for (to, beats) in [(150.1, None), (0.0, Some(0.0)), (199.99, None), (-5.0, Some(0.0)), (1e9, None), (97.0, None)] {
        t.press(0, "seek", json!(to));
        t.run(0.1);
        let number = on(&mut t);
        assert!((number - number.round()).abs() < 0.001, "{to}: beat {number}");
        let wanted = beats.unwrap_or(((f64::min(to, 199.9) - 0.3) / beat).round());
        assert!((number - wanted).abs() < 1.5, "{to}: beat {number} and not {wanted}");
    }
    // Playing: whole bars, with the same distance to the beat, and a loop is left behind.
    t.press(0, "play", Value::Null);
    t.run(0.217);
    t.press(0, "loop", json!(4.0));
    t.run(0.3);
    assert_eq!(t.deck(0)["loop"]["beats"], 4.0);
    for to in [180.0, 20.0, 0.0, 199.9] {
        // Twins again, because time goes on between the two looks.
        let before = on(&mut t);
        t.press(0, "seek", json!(to));
        let ran = t.run(0.05)[0].len() as f64 / RATE as f64 / beat;
        let bars = (on(&mut t) - before - ran) / 4.0;
        assert!((bars - bars.round()).abs() < 0.001 && bars.round() != 0.0, "{to}: {bars} bars");
        assert!(t.deck(0)["loop"].is_null());
        assert_eq!(t.deck(0)["state"], "playing");
    }
}

#[test]
fn without_a_grid_a_click_still_works_and_a_loop_says_why_not() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 200.0, noise(1)), None);
    assert_eq!(t.place(0), 0.0);
    for to in [150.123, 7.7, 0.0] {
        t.press(0, "seek", json!(to));
        t.run(0.1);
        assert!((t.place(0) / RATE as f64 - to).abs() < 0.001, "{to}: {}", t.place(0));
    }
    let why = t.ask("mixPress", json!({"deck": 0, "press": "loop", "value": 4.0})).unwrap_err();
    assert!(why.contains("no beat grid"));
    assert!(t.ask("mixPress", json!({"deck": 1, "press": "play"})).unwrap_err().contains("no track"));
}

#[test]
fn long_ways_are_cut_into_jumps_that_the_engine_takes() {
    for beats in [0.04, 1.0, 63.99, 64.0, 64.01, 64.5, 128.0, 128.001, 1234.567, -64.01, -900.0] {
        let all = jumps(beats).unwrap();
        assert!(all.iter().all(|n| (NEAR..=FAR).contains(&n.abs()) && n.signum() == beats.signum()), "{all:?}");
        assert!((all.iter().sum::<f64>() - beats).abs() < 1e-9, "{all:?}");
    }
    for beats in [0.0, 0.03, -0.01, f64::NAN, f64::INFINITY] {
        assert_eq!(jumps(beats), None);
    }
}

#[test]
fn a_playing_deck_keeps_its_track_and_the_newest_wish_wins() {
    let mut t = Trial::new(&[SPEAKERS]);
    let old = t.desk.wish(0, None).unwrap();
    let new = t.desk.wish(0, None).unwrap();
    assert_eq!(t.desk.load(0, new, Ok(sound("new", 2.0, noise(1)))), Ok(true));
    assert_eq!(t.desk.load(0, old, Ok(sound("old", 2.0, noise(2)))), Ok(false));
    assert_eq!(t.desk.load(0, old, Err("late".into())), Ok(false));
    t.run(0.1);
    assert_eq!(t.deck(0)["id"], "new");
    t.press(0, "play", Value::Null);
    // At once, before the engine has seen the press.
    assert!(t.desk.wish(0, None).unwrap_err().contains("Deck A is playing"));
    assert!(t.desk.sounding().load(Ordering::Acquire));
    assert!(t.desk.wish(1, None).is_ok());
    t.run(0.5);
    assert!(t.desk.wish(0, None).is_err());
    t.press(0, "play", Value::Null);
    t.run(0.1);
    assert!(t.desk.wish(0, None).is_ok() && !t.desk.sounding().load(Ordering::Acquire));
}

#[test]
fn two_loud_tracks_fit_and_one_leaves_at_half() {
    let mut t = Trial::new(&[SPEAKERS]);
    let square = |i: usize| if (i / 100).is_multiple_of(2) { i16::MAX } else { -i16::MAX };
    for deck in 0..2 {
        t.load(deck, sound("loud", 5.0, square), None);
        t.turn("fader", deck, 1.0);
    }
    t.press(0, "play", Value::Null);
    let one = loudest(&t.run(0.5)[0]);
    assert!((one - 0.5).abs() < 0.001, "{one}");
    t.press(1, "play", Value::Null);
    for deck in 0..2 {
        t.turn("gain", deck, 1.0);
        t.turn("low", deck, 1.0);
    }
    let both = loudest(&t.run(1.0)[0]);
    assert!(both > 0.8 && both < 0.9, "{both}");
    assert!(t.desk.state()["meters"]["roomHeld"].as_f64().unwrap() < 0.9, "the limiter works");
}

#[test]
fn a_correction_in_the_library_changes_the_next_loop_and_nothing_else() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 30.0, noise(1)), grid(120.0, 0.5));
    t.press(0, "play", Value::Null);
    t.run(0.4);
    t.desk.regrid("another", grid(100.0, 0.0));
    let twin = t.deck(0);
    t.desk.regrid("a", grid(60.0, 0.5));
    assert_eq!(t.deck(0)["position"], twin["position"]);
    assert_eq!(t.deck(0)["cue"], twin["cue"]);
    t.run(0.05);
    t.press(0, "loop", json!(1.0));
    t.run(0.1);
    let on = t.deck(0)["loop"].clone();
    assert!((on["end"].as_f64().unwrap() - on["start"].as_f64().unwrap() - 1.0).abs() < 0.001, "{on}");
}

#[test]
fn a_correction_while_the_file_opens_comes_with_the_track() {
    let mut t = Trial::new(&[SPEAKERS]);
    let song = |name| {
        let (mut song, file) = sound(name, 30.0, noise(1));
        song.grid = grid(120.0, 0.5);
        (song, file)
    };
    let (a, file) = song("a");
    let wish = t.desk.wish(0, Some(&a)).unwrap();
    t.desk.regrid("a", grid(100.0, 0.1));
    t.desk.regrid("a", grid(100.0, 0.25));
    t.desk.regrid("b", grid(90.0, 0.7));
    assert_eq!(t.desk.load(0, wish, Ok((a, file))), Ok(true));
    t.run(0.1);
    let deck = t.deck(0);
    assert_eq!((&deck["grid"]["bpm"], &deck["grid"]["first"]), (&json!(100.0), &json!(0.25)));
    assert!((deck["cue"].as_f64().unwrap() - 0.25).abs() < 0.001, "{deck}");

    // Another wish takes the place of the first one, and doesn't get the correction of its song.
    let (a, old) = song("a");
    let (b, new) = song("b");
    let first = t.desk.wish(0, Some(&a)).unwrap();
    t.desk.regrid("a", grid(70.0, 0.3));
    let second = t.desk.wish(0, Some(&b)).unwrap();
    t.desk.regrid("a", grid(80.0, 0.4));
    assert_eq!(t.desk.load(0, first, Ok((a, old))), Ok(false));
    assert_eq!(t.desk.load(0, second, Ok((b, new))), Ok(true));
    t.run(0.1);
    let deck = t.deck(0);
    assert_eq!((&deck["id"], &deck["grid"]["bpm"]), (&json!("b"), &json!(120.0)));
}

#[test]
fn when_the_page_goes_nothing_stays_held() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 30.0, noise(1)), grid(120.0, 0.5));
    let cue = t.place(0);
    t.press(0, "cueDown", Value::Null);
    t.press(0, "bend", json!(0.02));
    t.run(0.3);
    assert_eq!(t.deck(0)["state"], "cueing");
    t.desk.release();
    t.run(0.1);
    assert_eq!((t.deck(0)["state"].clone(), t.place(0)), (json!("paused"), cue));
    t.press(0, "play", Value::Null);
    t.run(0.2);
    assert_eq!(t.deck(0)["speed"], 1.0);
}

#[test]
fn outside_the_mix_view_the_card_stops_after_the_music() {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, sound("a", 1.0, noise(1)), grid(120.0, 0.5));
    t.press(0, "play", Value::Null);
    t.run(0.2);
    t.ask("mixRest", json!({})).unwrap();
    assert!(loudest(&t.run(0.2)[0]) > 0.4, "the music goes on");
    t.run(2.0);
    assert!(t.bench.runs.lock().unwrap().is_none());
    // Back again: the same track at the same place, silent.
    let state = t.ask("mixOpen", json!({})).unwrap();
    assert_eq!((&state["decks"][0]["id"], &state["decks"][0]["state"]), (&json!("a"), &json!("paused")));
    assert_eq!(loudest(&t.run(0.2)[0]), 0.0);
}

#[test]
fn the_callback_never_asks_for_memory() {
    let mut t = cueing(&[FOUR], noise(2));
    t.press(1, "tempo", json!(0.03));
    t.press(0, "loop", json!(1.0));
    t.hear("separate");
    let (row, stage) = t.bench.runs.lock().unwrap().clone().unwrap();
    // Longer than a piece too.
    for frames in [1, 64, 256, 5000] {
        let mut out = vec![0.0; frames * row.channels];
        for i in 0..200 {
            t.desk.shared.turn(Control::Low(Channel::A), (i as f32 / 30.0).sin());
            let now = t.bench.now();
            let before = ASKED.get();
            stage.fill(&mut out, row.channels, i == 100, Some(now + 5_000_000), || now);
            assert_eq!(ASKED.get(), before, "{frames} frames, block {i}");
            t.bench.clock.fetch_add(frames as u64 * 1_000_000_000 / 48_000, Ordering::Relaxed);
        }
    }
}

#[test]
fn a_panic_in_the_callback_ends_with_the_next_card() {
    let (_decks, _lates, rig) = rig(48_000);
    let shared = rig.shared();
    let stage = Stage::new(rig);
    let mut out = [1.0; 512];
    let bug = || stage.fill(&mut out, 2, false, None, || panic!("a bug"));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(bug)).is_err());
    let before = shared.blocks.load(Ordering::Relaxed);
    let clock = || 0;
    stage.fill(&mut out, 2, false, None, clock);
    assert_eq!((shared.blocks.load(Ordering::Relaxed), out), (before, [0.0; 512]), "silent until then");
    stage.restart(48_000);
    stage.fill(&mut out, 2, false, None, clock);
    assert_eq!(shared.blocks.load(Ordering::Relaxed), before + 1);
}

/// Written by somebody who didn't build the desk, to break it.
#[path = "desk_attack.rs"]
mod attack;

#[path = "pull_the_cable.rs"]
mod pull_the_cable;

#[path = "waits_tests.rs"]
mod waits;

#[path = "effects_tests.rs"]
mod effects;

#[path = "list_tests.rs"]
mod list;

#[path = "times_tests.rs"]
mod times;

#[path = "next_tests.rs"]
mod next;

/// The outputs of the Mac, with a pretend CoreAudio below them.
#[cfg(target_os = "linux")]
#[path = "sound_tests.rs"]
mod coreaudio;

/// What the Mac's outputs decide without a Mac.
mod cards {
    use crate::mix::output::{SleepWatch, block, device_id, same_device};

    #[test]
    fn a_block_lasts_as_long_at_every_rate_if_the_card_takes_it() {
        let at = |rate| block(rate, 15, 4096);
        assert_eq!([44_100, 48_000, 88_200, 96_000, 176_400, 192_000].map(at), [256, 256, 512, 512, 1024, 1024]);
        assert_eq!([block(48_000, 512, 4096), block(192_000, 32, 512), block(48_000, 0, 0)], [512, 512, 256]);
    }

    #[test]
    fn another_plug_is_another_output_but_the_same_device() {
        let (speakers, phones) = (device_id("a:1", 0x6973_706b), device_id("a:1", 0x6864_706e));
        assert_ne!(speakers, phones);
        assert!(same_device(&speakers, "a:1") && same_device("a:1", "a:1"));
        assert!(!same_device("a:12", "a:1") && !same_device("a:1#2", "a:1") && !same_device("b", "a:1"));
        assert_eq!(device_id("a:1", 0), "a:1");
    }

    #[test]
    fn a_sleep_counts_once() {
        const MS: u64 = 1_000_000;
        let watch = SleepWatch::default();
        // Asleep for an hour before the first block, which says nothing.
        let hour = 3_600_000 * MS;
        assert!(!watch.slept(hour + 10 * MS, 10 * MS));
        // The thread waited between the two clocks, and then not.
        assert!(!watch.slept(hour + 15 * MS, 35 * MS) && !watch.slept(hour + 40 * MS, 40 * MS));
        assert!(watch.slept(hour + 2_050 * MS, 50 * MS));
        assert!(!watch.slept(hour + 2_055 * MS, 55 * MS));
        // Never slept since the start: both clocks say the same.
        let fresh = SleepWatch::default();
        assert!(!fresh.slept(5 * MS, 5 * MS) && !fresh.slept(10 * MS, 10 * MS) && fresh.slept(215 * MS, 15 * MS));
    }
}

#[path = "break_all.rs"]
mod break_all;
