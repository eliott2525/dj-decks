//! Drives the program as a person would: with buttons, a finger and the knob.

use serde_json::Value;
use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

pub const KINDS: [&str; 8] = ["Track", "Artist", "BPM", "Key", "Playlist", "Matching", "History", "Added"];
/// Faint letters and faint keys, as `screen.css` has them.
pub const FAINT: [&str; 2] = ["#3b4246", "#59646a"];
pub const ORANGE: &str = "#ff7f24";
pub const GREEN: &str = "#41dc86";
/// Rows of a list on the screen (L1).
pub const ROWS: i64 = 10;

/// Words of doubt that never show (W3, and the decisions).
const DOUBTS: [&str; 10] =
    ["first beat", "unsure", "not sure", "maybe", "perhaps", "probably", "uncertain", "doubt", "guess", "sure enough"];

/// So many tests may have a robot at the same time. Each program has threads of its own, and more of them at once only take
/// longer.
const AT_ONCE: usize = 4;
static BUSY: Mutex<usize> = Mutex::new(0);
static ONE_LESS: Condvar = Condvar::new();
thread_local! {
    /// The robots of this test. The second one never waits, or tests could wait for each other for ever.
    static MINE: Cell<usize> = const { Cell::new(0) };
}

pub struct Robot {
    child: Child,
    orders: Option<ChildStdin>,
    answers: Receiver<String>,
    log: Vec<String>,
}

/// One word on the screen.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub wide: f64,
    pub high: f64,
    pub size: f64,
    pub colour: String,
}

impl Word {
    pub fn middle(&self) -> (f64, f64) {
        (self.x + self.wide / 2.0, self.y + self.high / 2.0)
    }
    pub fn is_faint(&self) -> bool {
        FAINT.contains(&self.colour.as_str())
    }
}

/// What `state` says, with short names for what the tests ask often.
#[derive(Clone, Debug)]
pub struct Seen(pub Value);

impl Seen {
    pub fn at(&self, path: &str) -> &Value {
        self.0.pointer(path).unwrap_or_else(|| panic!("the state has no {path}: {}", self.0))
    }
    pub fn number(&self, path: &str) -> f64 {
        self.at(path).as_f64().unwrap_or_else(|| panic!("{path} is no number: {}", self.at(path)))
    }
    pub fn text(&self, path: &str) -> &str {
        self.at(path).as_str().unwrap_or_else(|| panic!("{path} is no text: {}", self.at(path)))
    }
    pub fn count(&self, path: &str) -> i64 {
        self.at(path).as_i64().unwrap_or_else(|| panic!("{path} is no whole number: {}", self.at(path)))
    }
    pub fn yes(&self, path: &str) -> bool {
        self.at(path).as_bool().unwrap_or_else(|| panic!("{path} is not yes or no: {}", self.at(path)))
    }
    pub fn screen(&self) -> &str {
        self.text("/screen")
    }
    pub fn place(&self) -> f64 {
        self.number("/deck/place")
    }
    pub fn beat(&self) -> f64 {
        self.number("/deck/beat")
    }
    pub fn time(&self) -> f64 {
        self.number("/time_ms") / 1000.0
    }
    pub fn plays(&self) -> bool {
        self.text("/deck/state") == "playing"
    }
    /// The number of the track on the deck.
    pub fn track(&self) -> Option<i64> {
        self.at("/deck/track").get("id").and_then(Value::as_i64)
    }
    /// The number of the chosen song.
    pub fn song(&self) -> Option<i64> {
        self.at("/list/song").get("id").and_then(Value::as_i64)
    }
    /// The number of beats of the loop, or nothing without a loop. 0 is a loop without a number of beats.
    pub fn loop_beats(&self) -> Option<f64> {
        let on = self.at("/deck/loop");
        (!on.is_null()).then(|| on["beats"].as_f64().unwrap_or(0.0))
    }
    pub fn asks(&self) -> bool {
        !self.at("/question").is_null()
    }
    pub fn words(&self) -> Vec<Word> {
        let said = self.at("/said").as_array().expect("said is a list");
        let word = |w: &Value| {
            let at = |i: usize| w["at"][i].as_f64().expect("a place");
            Word {
                // The screen writes ’, and the SPEC writes '.
                text: w["text"].as_str().expect("a text").replace('’', "'"),
                x: at(0),
                y: at(1),
                wide: at(2),
                high: at(3),
                size: w["size"].as_f64().expect("a size"),
                colour: w["colour"].as_str().expect("a colour").to_owned(),
            }
        };
        said.iter().map(word).collect()
    }
    pub fn find(&self, text: &str) -> Option<Word> {
        self.words().into_iter().find(|w| w.text == text)
    }
    pub fn says(&self, text: &str) -> bool {
        self.find(text).is_some()
    }
    pub fn word(&self, text: &str) -> Word {
        self.find(text).unwrap_or_else(|| panic!("'{text}' is not on the screen: {:?}", self.texts()))
    }
    pub fn texts(&self) -> Vec<String> {
        self.words().into_iter().map(|w| w.text).collect()
    }
    /// The word that begins nearest to this place, at most 12 steps away on each side.
    pub fn word_at(&self, x: f64, y: f64) -> Option<Word> {
        let far = |w: &Word| (w.x - x).abs().max((w.y - y).abs());
        self.words().into_iter().filter(|w| far(w) <= 12.0).min_by(|a, b| far(a).total_cmp(&far(b)))
    }
    /// The names in the first column of a list, from the top row down.
    pub fn first_column(&self) -> Vec<Word> {
        let mut words: Vec<Word> =
            self.words().into_iter().filter(|w| (w.x - 130.0).abs() < 2.0 && (140.0..630.0).contains(&w.y)).collect();
        words.sort_by(|a, b| a.y.total_cmp(&b.y));
        words
    }
    /// The name in the chosen row.
    pub fn chosen_name(&self) -> String {
        let row = (self.count("/list/chosen") - self.count("/list/top")) as usize;
        self.first_column()[row].text.clone()
    }
    /// The big time on the waveform screen, in seconds.
    pub fn clock(&self) -> f64 {
        let whole = self.words().into_iter().find(|w| w.size > 60.0 && w.text.contains(':')).expect("a big time");
        let part =
            self.words().into_iter().find(|w| w.text.starts_with('.') && w.text.len() == 4).expect("thousandths");
        let (minutes, seconds) = whole.text.split_once(':').expect("minutes and seconds");
        let number = |t: &str| t.parse::<f64>().expect("a number in the time");
        number(minutes) * 60.0 + number(seconds) + number(&part.text)
    }
}

impl Robot {
    pub fn start(options: &[&str]) -> Robot {
        if MINE.get() == 0 {
            let busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
            *ONE_LESS.wait_while(busy, |busy| *busy >= AT_ONCE).unwrap_or_else(PoisonError::into_inner) += 1;
        }
        MINE.set(MINE.get() + 1);
        let mut child = Command::new(env!("CARGO_BIN_EXE_deck-screen"))
            .arg("--robot")
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let orders = child.stdin.take();
        let answers = BufReader::new(child.stdout.take().expect("its answers"));
        let (to, from) = channel();
        std::thread::spawn(move || {
            for line in answers.lines().map_while(Result::ok) {
                if to.send(line).is_err() {
                    break;
                }
            }
        });
        let log = vec![format!("deck-screen --robot {}", options.join(" "))];
        Robot { child, orders, answers: from, log }
    }

    /// Made-up songs, ready to use.
    pub fn songs(many: u32) -> Robot {
        let mut robot = Robot::start(&["--songs", &many.to_string()]);
        robot.wait(200);
        robot
    }

    /// Made-up songs, and the first of the list plays for a second.
    pub fn playing(many: u32) -> Robot {
        let mut robot = Robot::loaded(many);
        robot.say("tap play");
        robot.wait(1000);
        assert!(robot.state().plays());
        robot
    }

    /// Made-up songs, and the first of the list is on the deck, paused.
    pub fn loaded(many: u32) -> Robot {
        let mut robot = Robot::songs(many);
        robot.load_chosen();
        robot
    }

    /// Loads the chosen song of the list Track. Nothing may play.
    pub fn load_chosen(&mut self) {
        self.lists();
        let song = self.state().song();
        self.say("tap knob");
        self.wait(500);
        let seen = self.state();
        assert_eq!(seen.track(), song, "{}", self.story());
        assert_eq!(seen.screen(), "wave");
    }

    /// Goes to the lists, and waits until a push of the knob counts.
    pub fn lists(&mut self) {
        if self.state().screen() != "browse" {
            self.say("tap browse");
        }
        self.wait(400);
        assert_eq!(self.state().screen(), "browse");
    }

    /// All orders so far, to repeat them by hand.
    pub fn story(&self) -> String {
        self.log.join("\n")
    }

    pub fn ask(&mut self, order: &str) -> Seen {
        self.log.push(order.to_owned());
        let orders = self.orders.as_mut().expect("the program listens");
        writeln!(orders, "{order}")
            .and_then(|()| orders.flush())
            .unwrap_or_else(|e| panic!("{e} at: {}", self.log.join("\n")));
        let answer = self.answers.recv_timeout(Duration::from_secs(40));
        let answer = answer.unwrap_or_else(|e| panic!("no answer ({e}) to: {}", self.story()));
        Seen(serde_json::from_str(&answer).unwrap_or_else(|e| panic!("{e}: {answer}")))
    }

    pub fn say(&mut self, order: &str) -> Seen {
        let answer = self.ask(order);
        assert!(answer.yes("/ok"), "{}\n{}", answer.0, self.story());
        answer
    }

    pub fn all(&mut self, orders: &[&str]) {
        for order in orders {
            self.say(order);
        }
    }

    pub fn wait(&mut self, ms: u32) {
        self.say(&format!("wait {ms}"));
    }

    /// Each look at the screen also checks what must hold on every screen. A drawing that is still busy after 150 ms, with a
    /// long list on a slow computer, answers with the picture before: that isn't the state now, so it is asked again.
    pub fn state(&mut self) -> Seen {
        let mut seen = self.say("state");
        for _ in 0..40 {
            if !seen.yes("/frozen") {
                break;
            }
            self.wait(50);
            seen = self.say("state");
        }
        assert!(!seen.yes("/frozen"), "the drawing stands still for 2 seconds\n{}", self.story());
        assert_eq!(seen.count("/panics"), 0, "a part crashed\n{}", self.story());
        for text in seen.texts() {
            let small = text.to_lowercase();
            assert!(!DOUBTS.iter().any(|d| small.contains(d)), "the screen says '{text}'\n{}", self.story());
        }
        seen
    }

    pub fn deck(&mut self) -> Seen {
        self.say("deck")
    }

    pub fn finger(&mut self, x: f64, y: f64) {
        self.say(&format!("finger {x} {y}"));
        self.wait(50);
    }

    pub fn touch(&mut self, word: &Word) {
        let (x, y) = word.middle();
        self.finger(x, y);
    }

    pub fn touch_text(&mut self, text: &str) {
        let word = self.state().word(text);
        self.touch(&word);
    }

    /// Touches one of the eight kinds on the left.
    pub fn kind(&mut self, kind: &str) {
        let word = self.state().words().into_iter().find(|w| w.text == kind && w.x < 90.0);
        self.touch(&word.unwrap_or_else(|| panic!("no {kind} on the left")));
        assert_eq!(self.state().text("/list/kind"), kind);
    }

    /// Touches the head of a column.
    pub fn head(&mut self, column: &str) {
        let heads = |w: &Word| w.text == column && w.x > 5.0 && (95.0..115.0).contains(&w.y) && w.x != 1080.0;
        // On the right side stands another BPM, above the number of the chosen song.
        let word = self.state().words().into_iter().rfind(|w| heads(w) && !(w.x > 870.0 && w.x < 1100.0));
        self.touch(&word.unwrap_or_else(|| panic!("no head {column}")));
    }

    /// The middle of a row of the list, counted from 0.
    pub fn row(row: i64) -> f64 {
        163.0 + 48.8 * row as f64
    }

    /// Goes through the whole list from the top, and says each song.
    pub fn walk(&mut self) -> Vec<Value> {
        let many = self.state().count("/list/many");
        self.say(&format!("turn {}", -many - 5));
        self.wait(500);
        let mut songs = Vec::new();
        for at in 0..many {
            let seen = self.state();
            assert_eq!(seen.count("/list/chosen"), at);
            songs.push(seen.at("/list/song").clone());
            self.say("turn 1");
        }
        songs
    }

    /// Opens the search and types this on the keyboard of the screen.
    pub fn search(&mut self, text: &str) {
        if self.state().screen() != "search" {
            self.say("tap search");
            self.wait(50);
        }
        for c in text.chars() {
            self.type_one(c);
        }
    }

    pub fn type_one(&mut self, c: char) {
        let key = self.key(c);
        self.touch(&key);
    }

    /// A key of the keyboard on the screen.
    pub fn key(&mut self, c: char) -> Word {
        let name = if c == ' ' { "Space".to_owned() } else { c.to_uppercase().to_string() };
        let keys = |w: &Word| w.text == name && (415.0..620.0).contains(&w.y);
        self.state().words().into_iter().find(keys).unwrap_or_else(|| panic!("no key {name}"))
    }

    /// Holds the knob until the screen asks, and waits until it takes an answer.
    pub fn make_it_ask(&mut self) {
        self.all(&["down knob", "wait 400", "up knob", "wait 320"]);
        assert!(self.state().asks(), "no question\n{}", self.story());
    }
}

impl Drop for Robot {
    fn drop(&mut self) {
        // The end of its orders is the end of the program.
        drop(self.orders.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        MINE.set(MINE.get() - 1);
        if MINE.get() == 0 {
            *BUSY.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
            ONE_LESS.notify_one();
        }
        if std::thread::panicking() {
            eprintln!("What the robot was told:\n{}", self.story());
        }
    }
}

/// Watches that the music goes on: the same track, playing, at its tempo, without a jump.
pub struct Music {
    track: Option<i64>,
    load: Value,
    place: f64,
    time: f64,
}

impl Music {
    pub fn listen(robot: &mut Robot) -> Music {
        let deck = robot.deck();
        assert!(deck.plays(), "{}", robot.story());
        Music { track: deck.track(), load: deck.at("/deck/load").clone(), place: deck.place(), time: deck.time() }
    }

    pub fn goes_on(&mut self, robot: &mut Robot) {
        let deck = robot.deck();
        let story = || robot.story();
        assert!(deck.plays(), "the music stopped\n{}", story());
        assert_eq!((deck.track(), deck.at("/deck/load")), (self.track, &self.load), "another track\n{}", story());
        let speed = 1.0 + deck.number("/deck/tempo");
        let far = (deck.place() - self.place) - (deck.time() - self.time) * speed;
        assert!(far.abs() < 0.003, "the music jumped by {far} s\n{}", story());
        assert_eq!((deck.count("/sound/late_blocks"), deck.count("/sound/missing_frames")), (0, 0), "{}", story());
        (self.place, self.time) = (deck.place(), deck.time());
    }

    /// Says these orders, and looks at the music after each one.
    pub fn during(&mut self, robot: &mut Robot, orders: &[&str]) {
        for order in orders {
            robot.say(order);
            self.goes_on(robot);
        }
    }
}
