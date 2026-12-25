//! The robot: a test tells it what to do, one order a line, and it answers each with one line of JSON. It has no screen and
//! no sound card. The orders are in `../../SPEC.md` and in `--help`.
use crate::{
    board::{
        self, Link,
        sim::{Move, Sim},
    },
    clock::{self, MS, Nanos, SECOND},
    deck::{self, DeckHandle},
    drawing::{self, After, Order, Timer, Watch, obey},
    events::Hands,
    music::{self, MakesMusic},
    options::Options,
    show::{Hand, Setup, Show},
    sound::{Pretend, RATE, Steps},
    told,
};
use board_tapes::Tape;
use deck_board::Feel;
use deck_catalogue::Key;
use deck_controls::{Act, Button};
use deck_core::Engine;
use deck_face::{Finger, Other};
use deck_live::Player;
use deck_paint::fonts_of_the_computer;
use deck_shelf::Place;
use serde_json::{Map, Value, json};
use std::{
    io::{BufRead, Write},
    path::PathBuf,
    str::FromStr,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How long a tap holds a button.
const TAP: Nanos = 60 * MS;
/// 60 pictures a second.
const PICTURE: Nanos = SECOND / 60;
/// The start of the pretend clock. Any moment will do, except those close to 0.
const START: Nanos = SECOND;
/// `wait` waits at most this long for a stick, in real time.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where the robot lives: on the pretend clock or on the real one.
trait World {
    fn now(&self) -> Nanos;
    /// Gives an order to the show. It has no answer.
    fn order(&mut self, order: Order);
    /// Lets time pass until this moment.
    fn until(&mut self, end: Nanos) -> Result<(), String>;
    /// What is on the screen, and whether the drawing stands still now.
    fn tell(&mut self) -> (Map<String, Value>, bool);
    fn picture(&mut self, path: PathBuf) -> Result<(), String>;
}

pub struct Robot {
    world: Box<dyn World>,
    hands: Hands,
    deck: Arc<DeckHandle>,
    /// A pretended button board, or a recording of one.
    board: Option<Sim>,
    feel: Feel,
    ended: bool,
}

impl Robot {
    pub fn new(options: &Options) -> Result<Robot, String> {
        let setup = Setup {
            body: options.body,
            scale: options.scale,
            player: 1,
            today: options.today.unwrap_or_else(clock::today),
            can_open: false,
        };
        let feel = board::feel(options.feel.as_deref())?;
        let music = music::from(options, || None);
        let (remote, player) = deck::engine(RATE);
        let start = if options.real { clock::now() } else { START };
        let deck = Arc::new(DeckHandle::new(remote, start));
        let mut world: Box<dyn World> = if options.real {
            let world = Real::new(setup, deck.clone(), player, music);
            Box::new(world.map_err(|err| format!("can't start a thread: {err}"))?)
        } else {
            let show = Show::new(setup, music(), deck.clone());
            Box::new(Stepped::new(show, deck.clone(), player, options.slow))
        };
        if options.fonts {
            world.order(Order::Fonts(fonts_of_the_computer()));
        }
        let hands = Hands::new(deck.clone(), options.body);
        Ok(Robot { world, hands, deck, board: None, feel, ended: false })
    }

    /// Reads orders until there are no more.
    pub fn run(&mut self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.split(b'\n') {
            let line = line?;
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            writeln!(output, "{}", self.answer(line))?;
            output.flush()?;
            if self.ended {
                break;
            }
        }
        Ok(())
    }

    /// Does one order.
    pub fn answer(&mut self, line: &str) -> Value {
        let mut told = Map::new();
        let result = self.obey(line, &mut told);
        told.insert("ok".into(), json!(result.is_ok()));
        told.insert("time_ms".into(), json!(self.world.now() / MS));
        if let Err(why) = result {
            told.insert("why".into(), json!(why));
        }
        Value::Object(told)
    }

    /// Lets time pass. What the button board says meanwhile arrives at its own moments, as on a thread of its own.
    fn pass(&mut self, time: Nanos) -> Result<(), String> {
        let end = self.world.now() + time;
        while let Some(board) = &mut self.board {
            let next = board.next(end);
            self.world.until(next)?;
            board.hear(self.world.now(), next);
            for order in board.link.orders() {
                self.world.order(order);
            }
            if next >= end {
                return Ok(());
            }
        }
        self.world.until(end)
    }

    fn board(&mut self) -> &mut Sim {
        let (deck, feel, now) = (&self.deck, self.feel, self.world.now());
        self.board.get_or_insert_with(|| Sim::new(Link::new(deck.clone(), feel), now))
    }

    /// Hands on the pretended board.
    fn moves(&mut self, what: Move) -> Result<(), String> {
        let now = self.world.now();
        self.board().does(what, now)?;
        self.pass(Sim::lasts(what))
    }

    fn give(&mut self, hands: Vec<Hand>, when: Nanos) {
        for hand in hands {
            self.world.order(Order::Hand(hand, when));
        }
    }

    fn told_board(&self) -> Value {
        let Some(board) = &self.board else { return Value::Null };
        let mut told = board.link.told();
        told["shines"] = json!(board.shines());
        told
    }

    fn button(&mut self, button: Button, down: bool) {
        let now = self.world.now();
        let hands = self.hands.button(button, down, now);
        self.give(hands, now);
    }

    fn pointer(&mut self, finger: Finger, x: f32, y: f32) {
        let now = self.world.now();
        let hands = self.hands.pointer(finger, x, y, now);
        self.give(hands, now);
    }

    fn act(&mut self, act: Act) {
        self.deck.act(act, self.world.now());
    }

    fn obey(&mut self, line: &str, told: &mut Map<String, Value>) -> Result<(), String> {
        let (name, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(name, rest)| (name, rest.trim()));
        let mut words = Words { order: name, words: rest.split_whitespace() };
        match name {
            "down" | "up" => {
                let button = words.button()?;
                words.end()?;
                self.button(button, name == "down");
            }
            "tap" => {
                let button = words.button()?;
                words.end()?;
                self.button(button, true);
                self.pass(TAP)?;
                self.button(button, false);
            }
            "turn" => {
                let steps: i32 = words.number("how many steps")?;
                let rate = words.maybe::<f32>("steps a second")?.map(|rate| rate.clamp(0.1, 1000.0));
                words.end()?;
                if !(-100_000..=100_000).contains(&steps) {
                    return Err("that is too many steps".into());
                }
                for step in 0..steps.unsigned_abs() {
                    if step > 0
                        && let Some(rate) = rate
                    {
                        self.pass((SECOND as f32 / rate) as Nanos)?;
                    }
                    let turn = deck_face::Input::Turn { steps: steps.signum(), rate: rate.unwrap_or(0.0) };
                    self.give(vec![Hand::Turned(steps.signum()), Hand::Input(turn)], self.world.now());
                }
            }
            "touch" => {
                let finger = match words.next("down, move or up")? {
                    "down" => Finger::Down,
                    "move" => Finger::Move,
                    "up" => Finger::Up,
                    "cancel" => Finger::Cancel,
                    other => return Err(format!("touch can be down, move or up, not '{other}'")),
                };
                let (x, y) = (words.number("x")?, words.number("y")?);
                words.end()?;
                self.pointer(finger, x, y);
            }
            "finger" => {
                let (x, y) = (words.number("x")?, words.number("y")?);
                words.end()?;
                self.pointer(Finger::Down, x, y);
                self.pass(TAP)?;
                self.pointer(Finger::Up, x, y);
            }
            "scroll" => {
                let (x, y, down) = (words.number("x")?, words.number("y")?, words.number("how far down")?);
                words.end()?;
                let now = self.world.now();
                let hands = self.hands.scroll(x, y, down, now);
                self.give(hands, now);
            }
            "tempo" => {
                let percent: f64 = words.number("a percentage")?;
                words.end()?;
                self.act(Act::Tempo(percent / 100.0));
            }
            "loop" | "jump" => {
                let beats: f64 = words.number("a number of beats")?;
                words.end()?;
                self.act(if name == "loop" { Act::LoopSize(beats) } else { Act::Jump(beats) });
            }
            "wait" => {
                let ms: f64 = words.number("milliseconds")?;
                words.end()?;
                if !(0.0..=36_000_000.0).contains(&ms) {
                    return Err("wait takes 0 to 36000000 milliseconds".into());
                }
                self.pass((ms * MS as f64) as Nanos)?;
            }
            "board" => {
                for what in on_board(&mut words)? {
                    self.moves(what)?;
                    if matches!(what, Move::Contact(_, true)) && rest.starts_with("tap") {
                        self.pass(TAP)?;
                    }
                }
            }
            // A path can have spaces in it.
            "stick" | "folder" | "picture" | "tape" if rest.is_empty() => {
                return Err(format!("write a path after {name}"));
            }
            "stick" => self.world.order(Order::Open(Place::Stick(rest.into()))),
            "folder" => self.world.order(Order::Open(Place::Folder(rest.into()))),
            "picture" => self.world.picture(rest.into())?,
            "tape" => {
                let text = std::fs::read_to_string(rest).map_err(|err| format!("can't read {rest}: {err}"))?;
                let tape = Tape::read(&text)?;
                let now = self.world.now();
                let long = self.board().tape(&tape, now)?;
                told.insert("title".into(), json!(tape.title));
                told.insert("simulated".into(), json!(tape.simulated));
                self.pass(long)?;
            }
            "pull" => {
                words.end()?;
                self.world.order(Order::Pull);
            }
            "card" => {
                let there = match words.next("gone or there")? {
                    "gone" => false,
                    "there" => true,
                    _ => return Err("write gone or there after card".into()),
                };
                words.end()?;
                self.deck.set_silent(!there);
            }
            "other" => {
                let other = other(&mut words)?;
                words.end()?;
                self.world.order(Order::Other(other));
            }
            "freeze" => {
                let ms: u64 = words.number("milliseconds")?;
                words.end()?;
                self.world.order(Order::Freeze(ms.min(600_000) * MS));
            }
            "state" => {
                words.end()?;
                let (screen, frozen) = self.world.tell();
                let (deck, report) = self.deck.deck(self.world.now());
                told.extend(screen);
                told.extend(told::deck(&deck, &report, self.deck.tempo()));
                told.insert("frozen".into(), json!(frozen));
                told.insert("board".into(), self.told_board());
            }
            // The drawing isn't asked, so the answer comes at once even when that stands still.
            "deck" => {
                words.end()?;
                let (deck, report) = self.deck.deck(self.world.now());
                told.extend(told::deck(&deck, &report, self.deck.tempo()));
                told.insert("board".into(), self.told_board());
            }
            "quit" => {
                words.end()?;
                self.ended = true;
            }
            _ => return Err(format!("'{name}' is no order. 'deck-screen --help' lists them")),
        }
        Ok(())
    }
}

/// What a hand does on the pretended button board, one after the other.
fn on_board(words: &mut Words) -> Result<Vec<Move>, String> {
    let what = words.next("what happens on the button board")?;
    let moves = match what {
        "plug" => vec![Move::Plug],
        "unplug" => vec![Move::Unplug],
        "hang" => vec![Move::Hang],
        "start" => vec![Move::Start],
        "down" | "up" | "tap" => {
            let name = words.next("the name of a button, or hand")?;
            let button = board_message::Button::ALL.into_iter().find(|button| button.name() == name);
            let button = button.ok_or_else(|| format!("the button board has no '{name}'"))?;
            match what {
                "tap" => vec![Move::Contact(button, true), Move::Contact(button, false)],
                _ => vec![Move::Contact(button, what == "down")],
            }
        }
        "turn" => {
            let clicks: i32 = words.number("how many clicks")?;
            let rate = words.maybe::<f64>("clicks a second")?.unwrap_or(25.0);
            if !(-10_000..=10_000).contains(&clicks) {
                return Err("that is too many clicks".into());
            }
            // The contacts of a knob need some time to be seen.
            vec![Move::Browse(clicks, if rate.is_finite() { rate.clamp(1.0, 100.0) } else { 25.0 })]
        }
        "tempo" => {
            let to: f64 = words.number("a place from 0 to 100")?;
            if !(0.0..=100.0).contains(&to) {
                return Err("the slider goes from 0 to 100".into());
            }
            vec![Move::Slide(to)]
        }
        "wheel" => {
            let to = words.next("turns a second, or off, or on")?;
            match to {
                "off" | "on" => vec![Move::Sensor(to == "on")],
                _ => {
                    let speed: Option<f64> = to.parse().ok().filter(|speed: &f64| (-20.0..=20.0).contains(speed));
                    let speed = speed.ok_or("the wheel takes -20 to 20 turns a second")?;
                    let ms: u64 = words.maybe("milliseconds")?.unwrap_or(0);
                    vec![Move::Wheel(speed, ms.min(60_000))]
                }
            }
        }
        other => return Err(format!("the button board can't do '{other}'. 'deck-screen --help' lists it")),
    };
    words.end()?;
    Ok(moves)
}

/// The words of one order.
struct Words<'a> {
    order: &'a str,
    words: std::str::SplitWhitespace<'a>,
}

impl<'a> Words<'a> {
    fn next(&mut self, what: &str) -> Result<&'a str, String> {
        self.words.next().ok_or_else(|| format!("write {what} after {}", self.order))
    }

    fn number<T: FromStr>(&mut self, what: &str) -> Result<T, String> {
        let word = self.next(what)?;
        word.parse().map_err(|_| format!("{} needs {what}, and '{word}' isn't that", self.order))
    }

    fn maybe<T: FromStr>(&mut self, what: &str) -> Result<Option<T>, String> {
        let Some(word) = self.words.next() else {
            return Ok(None);
        };
        word.parse().map(Some).map_err(|_| format!("{} needs {what}, and '{word}' isn't that", self.order))
    }

    fn button(&mut self) -> Result<Button, String> {
        let name = self.next("the name of a button")?;
        Button::from_name(name).ok_or_else(|| format!("no button is called '{name}'. 'deck-screen --help' lists them"))
    }

    fn end(&mut self) -> Result<(), String> {
        self.words.next().map_or(Ok(()), |word| Err(format!("'{word}' is too much after {}", self.order)))
    }
}

fn other(words: &mut Words) -> Result<Option<Other>, String> {
    let first = words.next("a player, or none")?;
    if first == "none" {
        return Ok(None);
    }
    let player = first.parse().map_err(|_| format!("'{first}' isn't the number of a player"))?;
    let (beat, bpm) = (words.number("a beat")?, words.number("a BPM")?);
    let key = words.next("a key, or -")?;
    let key = if key == "-" { None } else { Some(Key::parse(key).ok_or_else(|| format!("'{key}' isn't a key"))?) };
    let playing = match words.next("playing or paused")? {
        "playing" => true,
        "paused" => false,
        word => return Err(format!("the other player can be playing or paused, not '{word}'")),
    };
    let master = words.maybe::<String>("master")?.is_some_and(|word| word == "master");
    Ok(Some(Other { player, beat, bpm, key, playing, master }))
}

/// Time only passes when an order says so, 1/60 second after 1/60 second.
struct Stepped {
    show: Show,
    deck: Arc<DeckHandle>,
    card: Steps,
    now: Nanos,
    next: Nanos,
    slow: bool,
    /// The drawing stands still until then, and these wait for it.
    frozen: Nanos,
    waiting: Vec<Order>,
}

impl Stepped {
    fn new(show: Show, deck: Arc<DeckHandle>, player: Player<Engine>, slow: bool) -> Stepped {
        let card = Steps::new(player, START);
        Stepped { show, deck, card, now: START, next: START, slow, frozen: 0, waiting: Vec::new() }
    }

    fn is_frozen(&self) -> bool {
        self.now < self.frozen
    }

    fn thaw(&mut self) {
        for order in std::mem::take(&mut self.waiting) {
            self.order(order);
        }
    }

    /// The shelf lives in real time. Without this, the same orders would give another answer each time.
    fn settle(&mut self) -> Result<(), String> {
        let since = Instant::now();
        while !self.slow && !self.show.quiet() {
            if since.elapsed() > PATIENCE {
                return Err("the stick or the folder didn't answer for a minute. Use --slow to go on without it".into());
            }
            self.show.hear(self.now);
            thread::sleep(Duration::from_micros(200));
        }
        Ok(())
    }
}

impl World for Stepped {
    fn now(&self) -> Nanos {
        self.now
    }

    fn order(&mut self, order: Order) {
        if self.is_frozen() {
            self.waiting.push(order);
            return;
        }
        if let After::Freeze(time) = obey(&mut self.show, order, self.now) {
            self.frozen = self.now + time;
        }
    }

    fn until(&mut self, end: Nanos) -> Result<(), String> {
        while self.next <= end {
            self.now = self.next;
            self.next += PICTURE;
            self.card.until(self.now);
            self.deck.tick(self.now);
            if self.is_frozen() {
                continue;
            }
            self.thaw();
            self.settle()?;
            self.show.picture(self.now);
        }
        self.now = end.max(self.now);
        self.card.until(self.now);
        Ok(())
    }

    fn tell(&mut self) -> (Map<String, Value>, bool) {
        if !self.is_frozen() {
            // What was ordered since the last picture shows, without any time passing.
            self.thaw();
            self.show.picture(self.now);
        }
        (drawing::tell(&self.show), self.is_frozen())
    }

    fn picture(&mut self, path: PathBuf) -> Result<(), String> {
        let _ = self.tell();
        crate::picture::write(&path, self.show.paint().size(), self.show.paint().pixels())
    }
}

/// The real clock, a pretend card on a thread of its own, and the show on another, as in a window.
struct Real {
    orders: Sender<Order>,
    last: Map<String, Value>,
    drawing: Option<JoinHandle<()>>,
    card: Option<Pretend>,
    _watch: Watch,
}

impl Real {
    fn new(setup: Setup, deck: Arc<DeckHandle>, player: Player<Engine>, music: MakesMusic) -> std::io::Result<Real> {
        let (orders, taken) = channel();
        let card = Some(Pretend::start(player)?);
        let watch = Watch::start(deck.clone())?;
        let drawing = drawing::start(setup, deck, music, taken, Box::new(Timer::new(60.0)), |_, _| {})?;
        Ok(Real { orders, last: Map::new(), drawing: Some(drawing), card, _watch: watch })
    }

    fn answer<T>(from: &Receiver<T>, time: Duration) -> Result<Option<T>, String> {
        match from.recv_timeout(time) {
            Ok(answer) => Ok(Some(answer)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err("the drawing has ended".into()),
        }
    }
}

impl World for Real {
    fn now(&self) -> Nanos {
        clock::now()
    }

    fn order(&mut self, order: Order) {
        let _ = self.orders.send(order);
    }

    fn until(&mut self, end: Nanos) -> Result<(), String> {
        clock::sleep_until(end);
        Ok(())
    }

    fn tell(&mut self) -> (Map<String, Value>, bool) {
        let (to, from) = channel();
        self.order(Order::Tell(to));
        // A drawing that stands still doesn't hold up the test either.
        match Real::answer(&from, Duration::from_millis(150)) {
            Ok(Some(told)) => {
                self.last = told.clone();
                (told, false)
            }
            _ => (self.last.clone(), true),
        }
    }

    fn picture(&mut self, path: PathBuf) -> Result<(), String> {
        let (to, from) = channel();
        self.order(Order::Picture(path, to));
        Real::answer(&from, Duration::from_secs(30))?.unwrap_or_else(|| Err("the drawing stands still".into()))
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
        if let Some(drawing) = self.drawing.take() {
            let _ = drawing.join();
        }
        if let Some(card) = self.card.take() {
            card.finish();
        }
    }
}
