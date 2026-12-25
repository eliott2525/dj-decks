//! Random hands, on everything at once. After each step the player must be in a state that these hands can explain.
use crate::robot::{Robot, Seen};
use crate::sounds::{folder, put, text, wav};

pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x1234_5678_9abc_def1)
    }

    /// From 0 to `sides` - 1.
    pub fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }

    pub fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len() as u64) as usize]
    }

    pub fn often(&mut self, percent: u64) -> bool {
        self.roll(100) < percent
    }
}

/// So many scripts, or only the one of `HOSTILE_SEED`.
pub fn seeds(usual: u64) -> Vec<u64> {
    let number = |name: &str| std::env::var(name).ok().map(|text| text.parse().expect("a number"));
    match number("HOSTILE_SEED") {
        Some(seed) => vec![seed],
        None => (1..=number("HOSTILE_SCRIPTS").unwrap_or(usual)).collect(),
    }
}

const SOUND: [&str; 13] = [
    "play",
    "cue",
    "loop-in",
    "loop-out",
    "four",
    "eight",
    "jump-back",
    "jump-ahead",
    "quantize",
    "key-lock",
    "slip",
    "push-back",
    "push-on",
];
const SCREEN: [&str; 5] = ["browse", "search", "waveform", "back", "knob"];
const BOARD: [&str; 10] =
    ["play", "cue", "loop-in", "loop-out", "four", "eight", "knob", "jump-back", "jump-ahead", "hand"];

/// What the hands did, as far as it explains what the deck does.
struct Hands {
    robot: Robot,
    dice: Dice,
    held: Vec<&'static str>,
    on_board: Vec<&'static str>,
    /// They were down when the board lost its cable. Down when it comes back, they do nothing until they came up.
    stuck: Vec<&'static str>,
    plugged: bool,
    /// Play and Cue can start or stop the music: when they were last touched, in seconds.
    play: f64,
    cue: f64,
    /// How many presses of the board may have come late.
    late: i64,
    /// When a button of the board moved last.
    moved: f64,
    /// Since when a song may be on its way.
    chosen: f64,
    before: Option<Seen>,
    /// How often the deck was seen to play, to know that these hands do something.
    plays: usize,
    /// How high the picture is. With the drawn controls around the screen, a finger can hit Play, Cue and the wheel too.
    high: u64,
    /// How often the edge turned a paused deck while buttons were pressed.
    turns: usize,
    /// The source can go away.
    folder: Option<String>,
    there: bool,
}

fn held_down(hands: &Hands, button: &str) -> bool {
    [&hands.held, &hands.on_board, &hands.stuck].iter().any(|held| held.contains(&button))
}

/// A press has done its work after this time.
const DONE: f64 = 0.25;

impl Hands {
    fn new(robot: Robot, seed: u64) -> Hands {
        let far = -100.0;
        Hands {
            robot,
            dice: Dice::new(seed),
            held: Vec::new(),
            on_board: Vec::new(),
            stuck: Vec::new(),
            plugged: false,
            play: far,
            cue: far,
            late: 0,
            moved: far,
            chosen: far,
            before: None,
            plays: 0,
            turns: 0,
            high: 720,
            folder: None,
            there: true,
        }
    }

    fn say(&mut self, order: &str) {
        let now = self.robot.say(order).time();
        self.stuck.retain(|button| *order != format!("board up {button}") && *order != format!("board tap {button}"));
        if order.ends_with("play") {
            self.play = now;
        }
        if self.high > 720 && ["finger", "touch", "scroll"].iter().any(|name| order.starts_with(name)) {
            (self.play, self.cue) = (now, now);
        }
        if order.starts_with("board") && (order.ends_with("cue") || order.ends_with("plug")) {
            self.late += 1;
        }
        if order.starts_with("board") && ["down", "up", "tap", "plug"].iter().any(|what| order.contains(what)) {
            if now - self.moved < 0.02 {
                self.late += 2;
            }
            self.moved = now;
        }
        // Without its cable, the board lets go of Cue (rule B8).
        if order.ends_with("cue") || order == "board unplug" && self.on_board.contains(&"cue") {
            self.cue = now;
        }
    }

    fn down(&mut self, button: &'static str) {
        if !self.held.contains(&button) {
            self.held.push(button);
            self.say(&format!("down {button}"));
        }
    }

    fn up(&mut self, button: &'static str) {
        self.held.retain(|held| *held != button);
        self.say(&format!("up {button}"));
    }

    fn board_up(&mut self, button: &'static str) {
        self.on_board.retain(|held| *held != button);
        self.say(&format!("board up {button}"));
    }

    /// A song from the list, as somebody would who wants to hear music.
    fn load(&mut self) {
        let steps = self.dice.roll(7) as i64 - 3;
        for order in ["tap waveform", "tap browse", "wait 350", &format!("turn {steps}"), "down knob", "wait 400"] {
            self.say(order);
        }
        self.up("knob");
        self.robot.wait(330);
        if self.robot.state().asks() {
            self.say("tap knob");
        }
        self.robot.wait(200);
        self.say("tap play");
    }

    fn step(&mut self) {
        if self.dice.often(4) {
            self.load();
        }
        let dice = &mut self.dice;
        match dice.roll(100) {
            0..=29 => {
                let button = dice.one(&SOUND);
                if self.held.contains(&button) {
                    self.up(button);
                } else if self.dice.often(75) {
                    self.say(&format!("tap {button}"));
                } else {
                    self.down(button);
                }
            }
            30..=44 => {
                let button = dice.one(&SCREEN);
                if self.held.contains(&button) {
                    self.up(button);
                } else if self.dice.often(70) {
                    self.say(&format!("tap {button}"));
                } else {
                    self.down(button);
                }
            }
            45..=54 => {
                let (steps, rate) = (dice.roll(41) as i64 - 20, dice.one(&[5, 20, 60, 200]));
                self.say(&format!("turn {steps} {rate}"));
            }
            55..=69 => {
                let (x, y) = (dice.roll(1280), dice.roll(self.high));
                if self.high > 720 && dice.often(20) {
                    let down = dice.roll(400) as i64 - 200;
                    self.say(&format!("scroll {x} {y} {down}"));
                } else if dice.often(70) {
                    self.say(&format!("finger {x} {y}"));
                } else {
                    let (to_x, to_y, ms) = (dice.roll(1280), dice.roll(self.high), dice.one(&[0, 30, 200, 500]));
                    for order in [
                        format!("touch down {x} {y}"),
                        format!("wait {ms}"),
                        format!("touch move {to_x} {to_y}"),
                        "wait 40".into(),
                        format!("touch up {to_x} {to_y}"),
                    ] {
                        self.say(&order);
                    }
                }
            }
            70..=74 => {
                let percent = dice.one(&["0", "3.3", "-4.7", "16", "-16", "99", "NaN", "0.05"]);
                self.say(&format!("tempo {percent}"));
            }
            75..=79 => {
                let beats = dice.one(&["0.03125", "0.25", "1", "4", "16", "64", "3", "128", "-4", "NaN"]);
                let what = dice.one(&["loop", "jump"]);
                self.say(&format!("{what} {beats}"));
            }
            80..=87 => self.board(),
            88..=94 => self.turn_and_press(),
            95..=96 => {
                let ms = dice.one(&[100, 700, 1500]);
                self.say(&format!("freeze {ms}"));
                self.robot.wait(ms + 50);
            }
            97 => {
                let there = dice.one(&["gone", "there"]);
                self.say(&format!("card {there}"));
            }
            _ => self.source(),
        }
        let ms = self.dice.one(&[0, 10, 60, 150, 300, 700, 2000]);
        self.robot.wait(ms);
    }

    fn board(&mut self) {
        if !self.plugged {
            self.plugged = true;
            self.say("board plug");
            return;
        }
        let dice = &mut self.dice;
        match dice.roll(20) {
            0 => {
                self.plugged = false;
                self.say("board unplug");
                self.stuck.append(&mut self.on_board);
            }
            1..=4 => {
                let place = dice.roll(101);
                self.say(&format!("board tempo {place}"));
            }
            5..=9 => {
                let (speed, ms) = (dice.one(&["0", "0.55", "-2", "6", "-15", "0.1", "20"]), dice.one(&[0, 100, 600]));
                self.say(&format!("board wheel {speed} {ms}"));
            }
            10..=11 => {
                let clicks = dice.roll(11) as i64 - 5;
                self.say(&format!("board turn {clicks}"));
            }
            _ => {
                let button = dice.one(&BOARD);
                if self.on_board.contains(&button) {
                    self.board_up(button);
                } else if self.dice.often(60) {
                    self.say(&format!("board tap {button}"));
                } else {
                    self.on_board.push(button);
                    self.say(&format!("board down {button}"));
                }
            }
        }
    }

    /// The edge turns a deck that stands still, and buttons are pressed meanwhile (rule B13). Then it is known where the deck
    /// must be: on the cue point after Cue, and as many beats further after a jump. The rest of the turn moves nothing.
    fn turn_and_press(&mut self) {
        let drawn = self.high > 720 && self.dice.often(50);
        if !drawn && !self.plugged {
            self.plugged = true;
            self.say("board plug");
            self.robot.wait(150);
        }
        if self.plugged {
            self.say("board wheel 0");
        }
        self.robot.wait(300);
        // A track can have ended by itself meanwhile.
        self.look();
        let Some(seen) = &self.before else { return };
        let busy = !seen.at("/coming").is_null() || seen.yes("/deck/hand") || seen.asks();
        if seen.text("/deck/state") != "paused" || busy || held_down(self, "cue") || held_down(self, "hand") {
            return;
        }
        self.turns += 1;
        // Seconds of the track in a second.
        let speed: f64 = self.dice.one(&[0.1, 0.3, 0.9, 2.0]) * self.dice.one(&[1.0, -1.0]);
        // The middle of the drawn wheel. 700 steps of a scroll are one turn.
        let scroll = format!("scroll 103.6 884 {}", speed / 1.8 * 700.0 * 0.016);
        let ms = 150 + self.dice.roll(150) as u32;
        let wait = |hands: &mut Hands, ms: u32| match drawn {
            true => (0..ms.div_ceil(16)).for_each(|_| {
                hands.say(&scroll);
                hands.robot.wait(16);
            }),
            false => hands.robot.wait(ms),
        };
        if !drawn {
            self.say(&format!("board wheel {}", speed / 1.8));
        }
        wait(self, ms);
        let mut before = self.robot.deck();
        // The first press ends the turn, so after that the place is exactly known.
        let mut turns = true;
        for _ in 0..=self.dice.roll(3) {
            let board = if drawn || self.dice.often(30) { "" } else { "board " };
            let button = self.dice.one(&["cue", "cue", "jump-ahead", "jump-back", "loop-in", "four", "loop-out"]);
            if held_down(self, button) {
                continue;
            }
            self.say(&format!("{board}down {button}"));
            let ms = self.dice.one(&[20, 60, 110]);
            wait(self, ms);
            self.say(&format!("{board}up {button}"));
            let still = self.dice.one(&[0, 5, 30]);
            wait(self, still);
            // The rest of the way until the first press counts: blocks, the delay of a hand, and what runs out.
            let slack = if std::mem::take(&mut turns) && button != "cue" { speed.abs() * 0.15 } else { 0.0 };
            // Nothing is on its way after this.
            wait(self, 150);
            let seen = self.robot.deck();
            let story = |what: &str| {
                let (was, is) = (before.at("/deck"), seen.at("/deck"));
                format!("{what} {speed} {button} {slack}\nwas {was}\nis {is}\n{}", self.robot.story())
            };
            assert_eq!(seen.text("/deck/state"), "paused", "{}", story("it doesn't stand still"));
            let (cue, place) = (seen.number("/deck/cue"), seen.place());
            let far = match button {
                "cue" => {
                    assert_eq!(place, cue, "{}", story("Cue, and the deck isn't on the cue point"));
                    0.0
                }
                "jump-ahead" | "jump-back" if !seen.at("/deck/beat").is_null() => {
                    let by = seen.number("/deck/jump") * if button == "jump-back" { -1.0 } else { 1.0 };
                    let far = seen.beat() - before.beat();
                    let beat = 60.0 / 80.0;
                    // Outside the track, or where it wasn't read yet, it does nothing. A loop must fit too.
                    let more = seen.loop_beats().map_or(1.0, |beats| beats + 1.0);
                    let (low, high) = (before.beat() + by - more, before.beat() + by + more);
                    let end = seen.number("/deck/read").min(seen.number("/deck/length"));
                    let fits = low >= 0.0 && high * beat < end;
                    let near = |a: f64| a.abs() < 0.01 + slack / 0.3;
                    assert!(near(far - by) || !fits && near(far), "{}", story("a jump that doesn't go by its beats"));
                    0.0
                }
                // A loop takes the place along: to its start when it is made, and by whole laps when it gets shorter. Quantize
                // brings it to a beat.
                _ if [&before, &seen].iter().any(|deck| !deck.at("/deck/loop").is_null()) => 0.0,
                _ if seen.yes("/deck/quantize") => 0.0,
                _ => place - before.place(),
            };
            assert!(far.abs() <= slack + 0.0001, "{}", story("the edge moves it after a press"));
            before = seen;
        }
        self.say(if drawn { "wait 0" } else { "board wheel 0" });
        self.robot.wait(200);
        let after = self.robot.deck();
        let story = || format!("{}\n{}\n{}", before.at("/deck"), after.at("/deck"), self.robot.story());
        assert!(turns || after.place() == before.place(), "the rest of a turn moves it\n{}", story());
        // A held Cue plays from there, and goes back to it.
        if after.place() == after.number("/deck/cue") && after.place() < after.number("/deck/length") - 1.0 {
            self.say("down cue");
            self.robot.wait(200);
            let state = self.robot.deck().text("/deck/state").to_string();
            self.say("up cue");
            self.robot.wait(200);
            assert_eq!(state, "previewing", "a held Cue is silent\n{}", self.robot.story());
            assert_eq!(self.robot.deck().place(), after.place());
        }
    }

    fn source(&mut self) {
        let Some(folder) = self.folder.clone() else { return };
        if self.there {
            self.say("pull");
        } else {
            self.say(&format!("folder {folder}"));
        }
        self.there ^= true;
    }

    /// What must hold after each step.
    fn look(&mut self) {
        let seen = self.robot.state();
        let now = seen.time();
        let story = |what: &str| format!("{what}\n{}\n{}", seen.at("/deck"), self.robot.story());
        let deck = seen.at("/deck");
        // The place is inside the track, and is always known.
        if !deck["track"].is_null() {
            let (place, length) = (seen.place(), seen.number("/deck/length"));
            assert!((-0.001..=length + 0.001).contains(&place), "{}", story("the place is outside the track"));
            let cue = seen.number("/deck/cue");
            assert!((0.0..=length).contains(&cue), "{}", story("the cue point is outside the track"));
        }
        // The board waits 3 to 5 ms before it believes a release, and also a press right after another button (rules B1 and
        // B2 of its SPEC). So these come late.
        assert!(seen.count("/sound/late_presses") <= self.late, "{}", story("a press came late"));
        assert_eq!(seen.count("/sound/late_blocks"), 0, "{}", story("a block came late"));
        assert_eq!(seen.count("/sound/missing_frames"), 0, "{}", story("sound is missing"));
        let bend = seen.number("/deck/tempo");
        assert!((-0.1601..=0.1601).contains(&bend), "{}", story("the tempo is outside its range"));
        if let Some(beats) = deck["loop"]["beats"].as_f64() {
            assert!((0.03..=64.6).contains(&beats), "{}", story("a loop that is too long or too short"));
        }
        self.words(&seen);

        let coming = !seen.at("/coming").is_null();
        if coming {
            self.chosen = now;
        }
        if let Some(before) = &self.before {
            let since = before.time() - DONE;
            let same = before.at("/deck/load") == seen.at("/deck/load");
            let on = |state: &Seen| matches!(state.text("/deck/state"), "playing" | "previewing");
            let touched = |at: f64| at >= since;
            // A new track starts only for a Play since it was chosen, and an old one only for Play or Cue.
            if on(&seen) && (!on(before) || !same) {
                assert!(touched(self.play) || touched(self.cue), "{}", story("it plays, and nobody started it"));
            }
            if on(before) && !on(&seen) && same {
                let end = seen.place() >= seen.number("/deck/length") - 0.02;
                let cue = self.held.contains(&"cue") || self.on_board.contains(&"cue") || touched(self.cue);
                assert!(touched(self.play) || cue || end, "{}", story("it stopped, and nobody stopped it"));
            }
            // The deck changes its track only when a song was chosen, and a playing one only after the question.
            if !same && !before.at("/deck/load").is_null() {
                assert!(seen.count("/deck/load") > before.count("/deck/load"), "{}", story("an older track came back"));
            }
        }
        self.plays += usize::from(seen.plays());
        self.before = Some(seen);
    }

    /// The words on the screen fit what the deck does.
    fn words(&self, seen: &Seen) {
        let story = |what: &str| format!("{what}\n{:?}\n{}\n{}", seen.texts(), seen.at("/deck"), self.robot.story());
        let deck = seen.at("/deck");
        assert!(
            seen.texts().iter().all(|text| !text.contains("NaN") && !text.contains("inf")),
            "{}",
            story("a number")
        );
        if seen.screen() != "wave" || seen.text("/open") == "details" {
            return;
        }
        let (coming, refused) = (seen.at("/coming"), seen.at("/refused"));
        let title = [coming, refused, &deck["track"]].into_iter().find(|song| !song.is_null());
        if let Some(title) = title {
            let title = title["title"].as_str().expect("a title").replace('’', "'");
            // A long one ends in …
            let begins = |text: &String| match text.strip_suffix('…') {
                Some(part) => title.starts_with(part.trim_end()),
                None => *text == title,
            };
            assert!(seen.texts().iter().any(begins), "{}", story("the title isn't there"));
        }
        assert_eq!(seen.says("Loading"), !coming.is_null() && seen.at("/fault").is_null(), "{}", story("Loading"));
        if !deck["track"].is_null() {
            let speed = 1.0 + seen.number("/deck/tempo");
            let left = (seen.number("/deck/length") - seen.place()) / speed;
            let passed = seen.place() / speed;
            let clock = seen.clock();
            let near = |time: f64| (clock - time.max(0.0)).abs() < 0.02;
            assert!(near(left) || near(passed), "{}", story("the time is wrong"));
        }
    }

    /// All hands go away. Then nothing is held, and the player listens as if nothing had happened.
    fn end(&mut self) {
        while let Some(button) = self.held.pop() {
            self.up(button);
        }
        while let Some(button) = self.on_board.pop() {
            self.board_up(button);
        }
        if self.plugged {
            self.say("board wheel 0");
        }
        self.robot.wait(4500);
        self.look();
        let seen = self.robot.state();
        let story = || format!("{}\n{}", seen.at("/deck"), self.robot.story());
        assert_ne!(seen.text("/deck/state"), "previewing", "Cue is still held\n{}", story());
        assert!(!seen.yes("/deck/hand"), "a hand is still on the wheel\n{}", story());
        if seen.plays() {
            let bend = (1.0 + seen.number("/deck/tempo")) - seen.number("/deck/speed");
            assert!(bend.abs() < 0.0005, "it is still pushed by {bend}\n{}", story());
        }
        self.say("tap waveform");
        self.robot.wait(50);
        let seen = self.robot.state();
        assert_eq!(seen.screen(), "wave", "the waveform is one press away\n{}", self.robot.story());
        assert!(!seen.asks());
        self.play_works();
        let loads = self.robot.deck().at("/deck/load").clone();
        eprintln!(
            "  {loads} songs, and it played after {} steps, and the edge turned {} times",
            self.plays, self.turns
        );
    }

    /// Play plays, and pauses.
    fn play_works(&mut self) {
        let seen = self.robot.state();
        let at_the_end = |seen: &Seen| seen.place() > seen.number("/deck/length") - 1.0;
        if seen.at("/deck/track").is_null() || at_the_end(&seen) {
            return;
        }
        let before = seen.plays();
        self.say("tap play");
        self.robot.wait(200);
        let after = self.robot.state();
        assert!(at_the_end(&after) || after.plays() != before, "Play does nothing\n{}", self.robot.story());
    }

    fn script(&mut self, steps: usize) {
        for _ in 0..steps {
            self.step();
            self.look();
            if self.dice.often(10) {
                self.say("tap waveform");
                let seen = self.robot.state();
                assert_eq!(seen.screen(), "wave", "the waveform is one press away\n{}", self.robot.story());
            }
        }
        self.end();
    }
}

#[test]
fn random_hands_on_made_up_songs() {
    for seed in seeds(12) {
        let many = ["1", "3", "40", "700"][seed as usize % 4];
        let mut robot = Robot::start(&["--songs", many, "--scale", "0.1"]);
        robot.wait(100);
        eprintln!("seed {seed}");
        Hands::new(robot, seed).script(120);
    }
}

/// The same with the controls that the window draws: its wheel, its slider and its buttons.
#[test]
fn random_hands_on_the_drawn_controls() {
    for seed in seeds(12) {
        let mut robot = Robot::start(&["--songs", "40", "--scale", "0.1", "--body"]);
        robot.wait(100);
        eprintln!("seed {seed}");
        let mut hands = Hands::new(robot, 2000 + seed);
        hands.high = (deck_face::OVER + 720.0 + deck_face::BELOW) as u64;
        hands.script(120);
    }
}

#[test]
fn random_hands_on_a_folder_that_comes_and_goes() {
    let dir = folder("hands");
    for (name, seconds) in [("a", 30.0), ("b", 12.0), ("c", 3.0), ("d", 0.4), ("in/e", 65.0)] {
        put(&dir, &format!("{name}.wav"), &wav(seconds));
    }
    put(&dir, "broken.wav", b"RIFF");
    put(&dir, "empty.mp3", b"");
    let path = text(&dir);
    for seed in seeds(12) {
        let mut robot = Robot::start(&["--folder", &path, "--scale", "0.1"]);
        robot.wait(300);
        eprintln!("seed {seed}");
        let mut hands = Hands::new(robot, 1000 + seed);
        hands.folder = Some(path.clone());
        hands.script(120);
    }
}
