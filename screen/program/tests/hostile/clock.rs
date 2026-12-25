//! Time that jumps: a computer that sleeps, a card that goes and comes back, other rates, and very large blocks.
use crate::robot::Robot;
use deck_board::Top;
use deck_controls::{Act, Button};
use deck_core::{Beats, Engine, Frame, SILENCE, State, Track};
use deck_face::OnDeck;
use deck_live::Player;
use deck_screen::{
    clock::{MS, Nanos, SECOND},
    deck::{self, DeckHandle},
};
use std::sync::Arc;

/// A deck and a card of any rate, with blocks of any size. The time only passes here.
pub struct Card {
    pub deck: DeckHandle,
    player: Player<Engine>,
    rate: u32,
    block: usize,
    pub now: Nanos,
    /// All frames that the card asked for.
    frames: u64,
    /// All that was heard.
    pub out: Vec<Frame>,
}

impl Card {
    /// A track of a minute at 44.1 kHz with a beat each half a second.
    pub fn new(rate: u32, block: usize) -> Card {
        let (remote, player) = deck::engine(rate);
        let deck = DeckHandle::new(remote, SECOND);
        let mut card = Card { deck, player, rate, block, now: SECOND, frames: 0, out: Vec::new() };
        card.wait(200);
        card.load(Track::from_frames(44_100, &vec![[0.1, 0.1]; 60 * 44_100]));
        card.wait(500);
        card
    }

    pub fn load(&mut self, track: Arc<Track>) -> u64 {
        let beats = Beats::new((0..120).map(|n| f64::from(n) * 22_050.0));
        let on = OnDeck { rate: 44_100, frames: 60 * 44_100, ..OnDeck::default() };
        self.deck.load(track, Some(Arc::new(beats)), on, self.now)
    }

    /// The card breaks and keeps the engine. This long later, another one is there.
    pub fn breaks(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        while self.now < end {
            self.now += 10 * MS;
            self.deck.tick(self.now);
        }
        self.player = self.deck.replace(self.rate, self.now);
    }

    pub fn wait(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        let mut out = vec![SILENCE; self.block];
        while self.now < end {
            let lasts = self.block as u64 * SECOND / u64::from(self.rate);
            let now = self.now;
            self.player.fill(&mut out, Some(now + lasts), || now);
            self.frames += self.block as u64;
            self.out.extend(&out);
            self.now += lasts;
            self.deck.tick(self.now);
        }
    }

    pub fn tap(&mut self, button: Button) {
        self.deck.act(Act::Down(button), self.now);
        self.wait(60);
        self.deck.act(Act::Up(button), self.now);
    }

    pub fn place(&self) -> f64 {
        self.deck.deck(self.now).0.place / 44_100.0
    }

    pub fn state(&self) -> State {
        self.deck.deck(self.now).0.state
    }
}

/// G1: each rate that a card can have, and blocks from 32 frames up to 4096. The track runs at its own speed, and a
/// press counts.
#[test]
fn every_rate_and_block_plays_at_the_same_speed() {
    for rate in [44_100, 48_000, 88_200, 96_000, 192_000] {
        for block in [32, 441, 1024, 4096] {
            let mut card = Card::new(rate, block);
            card.tap(Button::Play);
            card.wait(1000);
            let (from, at) = (card.place(), card.now);
            card.wait(8000);
            let far = card.place() - from - (card.now - at) as f64 / SECOND as f64;
            assert!(far.abs() < 0.001, "{rate} Hz, {block} frames: {far} s away after 8 s");
            card.tap(Button::Play);
            card.wait(300);
            let stands = card.place();
            card.wait(500);
            assert_eq!((card.state(), card.place()), (State::Paused, stands), "{rate} Hz, {block} frames");
        }
    }
}

/// G2: a card that comes back plays from where the deck is then. When the card broke and kept the engine
/// (`Playing::Lost`), a new engine goes on.
#[test]
fn a_card_that_broke_doesnt_send_the_track_to_its_start() {
    let mut card = Card::new(48_000, 256);
    card.tap(Button::Play);
    card.wait(20_000);
    let before = card.place();
    assert!(before > 19.0 && card.state() == State::Playing);
    // Twice, the second time before the new card has asked for anything.
    card.breaks(1050);
    card.breaks(1050);
    assert_eq!(card.state(), State::Playing);
    card.wait(500);
    let after = card.place();
    assert!((after - before - 0.5).abs() < 0.03, "it was at {before:.2} s, and is now at {after:.2} s");
}

/// The same with everything set that a DJ would miss. It all stays, and what comes next does the same as without the fault.
#[test]
fn a_card_that_broke_keeps_everything_that_was_set() {
    let run = |breaks: bool| {
        let mut card = Card::new(48_000, 256);
        let mut all = Vec::new();
        let steps: [(&str, &[Act]); 9] = [
            (
                "tempo, quantize, key lock",
                &[Act::Tempo(0.05), Act::Down(Button::Quantize), Act::Down(Button::KeyLock), Act::Down(Button::Play)],
            ),
            ("a cue point", &[Act::Down(Button::Play), Act::Down(Button::Cue), Act::Up(Button::Cue)]),
            ("plays", &[Act::Down(Button::Play)]),
            ("a loop", &[Act::Down(Button::Quantize), Act::LoopSize(4.0)]),
            ("another size", &[Act::LoopSize(2.0)]),
            ("paused in it", &[Act::Down(Button::Play)]),
            ("out of it", &[Act::Down(Button::Play), Act::Down(Button::LoopOut)]),
            ("a loop in slip", &[Act::Down(Button::Slip), Act::LoopSize(4.0)]),
            ("back from it", &[Act::Down(Button::LoopOut)]),
        ];
        for (name, acts) in steps {
            for act in acts {
                card.deck.act(*act, card.now);
                card.wait(100);
            }
            card.wait(2900);
            if breaks {
                card.player = card.deck.replace(48_000, card.now);
            }
            let status = card.deck.deck(card.now).0.status;
            all.push((name, card.deck.tempo(), status));
        }
        all
    };
    for ((name, tempo, was), (_, again, is)) in run(false).into_iter().zip(run(true)) {
        let far = (was.position - is.position).abs().max((was.cue as f64 - is.cue as f64).abs()) / 44_100.0;
        // A start takes 2 ms, and it is one more after each card.
        assert!(far < 0.05, "{name}: {was:?} {is:?}");
        let what = |s: deck_core::Status| (s.state, s.quantize, s.key_lock, s.tempo, s.slip, s.loop_beats, s.mark);
        assert_eq!((tempo, what(was)), (again, what(is)), "{name}");
        assert_eq!(was.looping.map(|l| l.length), is.looping.map(|l| l.length), "{name}");
        assert_eq!(was.ghost.is_some(), is.ghost.is_some(), "{name}");
    }
}

/// What was pressed while the card was dead counts, once, and a hand that is on the record keeps it.
#[test]
fn a_card_that_broke_loses_no_press_and_no_hand() {
    // Play on a deck that stands still, and on one that plays.
    for plays in [false, true] {
        let mut card = Card::new(48_000, 256);
        if plays {
            card.tap(Button::Play);
            card.wait(3000);
        }
        let place = card.place();
        // The card is dead already.
        card.deck.act(Act::Down(Button::Play), card.now);
        card.breaks(900);
        card.wait(1000);
        let (goes, state) = if plays { (0.0, State::Paused) } else { (1.0, State::Playing) };
        assert_eq!(card.state(), state);
        assert!((card.place() - place - goes).abs() < 0.03, "{place} {}", card.place());
    }
    // A new track that the old engine never got.
    let mut card = Card::new(48_000, 256);
    let load = card.load(Track::from_frames(44_100, &vec![[0.2, 0.2]; 10 * 44_100]));
    card.breaks(900);
    card.deck.act(Act::Down(Button::Play), card.now);
    card.wait(1000);
    let on = card.deck.deck(card.now).0.on.expect("a track");
    assert_eq!((on.load, card.state()), (load, State::Playing));
    // Cue is held, and comes up after the new card is there.
    let mut card = Card::new(48_000, 256);
    card.deck.act(Act::Down(Button::Cue), card.now);
    card.wait(1000);
    card.breaks(900);
    card.wait(300);
    assert_eq!(card.state(), State::Previewing);
    card.deck.act(Act::Up(Button::Cue), card.now);
    card.wait(100);
    assert_eq!((card.state(), card.place()), (State::Paused, 0.0));
    // A hand holds the record of a deck that plays. On each wheel.
    for real in [false, true] {
        let mut card = Card::new(48_000, 64);
        card.tap(Button::Play);
        card.wait(5000);
        let hand = |card: &Card, gone: f64, first: bool, on: bool| {
            let top = if first {
                Top::Down
            } else if on {
                Top::Holds
            } else {
                Top::Up
            };
            if real { card.deck.wheel(gone, top, card.now) } else { card.deck.hand(gone, first, on, card.now) }
        };
        let turns = |card: &mut Card, from: f64, to: f64| {
            for n in 0..=300 {
                hand(card, from + (to - from) * f64::from(n) / 300.0, false, true);
                card.wait(2);
            }
            card.wait(200);
        };
        hand(&card, 0.0, true, true);
        card.wait(100);
        let place = card.place();
        turns(&mut card, 0.0, -0.5);
        card.breaks(900);
        card.wait(200);
        assert!((card.place() - place + 0.5).abs() < 0.01, "{place} {}", card.place());
        turns(&mut card, -0.5, 0.25);
        assert!((card.place() - place - 0.25).abs() < 0.01, "{place} {}", card.place());
        hand(&card, 0.25, false, false);
        card.wait(1000);
        assert!((card.place() - place - 1.25).abs() < 0.06, "{place} {}", card.place());
        assert_eq!(card.state(), State::Playing);
    }
}

/// G2: a card that goes and comes back again and again. The deck goes on in silence, and nothing is lost.
#[test]
fn a_card_that_comes_and_goes_changes_nothing() {
    let mut robot = Robot::playing(5);
    let before = robot.deck();
    for ms in [0, 10, 1000, 20_000, 3] {
        robot.all(&["card gone", &format!("wait {ms}"), "card there", &format!("wait {ms}")]);
    }
    let after = robot.deck();
    let far = after.place() - before.place() - (after.time() - before.time());
    assert!(after.plays() && far.abs() < 0.001, "{far}");
}

/// Ten minutes in a loop of 4 beats, and ten minutes on pause. The loop doesn't creep, and the hands work afterwards.
#[test]
fn ten_minutes_in_a_loop_and_ten_on_pause() {
    let mut robot = Robot::start(&["--songs", "5", "--scale", "0.1"]);
    robot.wait(200);
    robot.load_chosen();
    let ten_minutes = |robot: &mut Robot| (0..10).for_each(|_| robot.wait(60_000));
    robot.all(&["tap play", "wait 3000", "tap four", "wait 1000"]);
    let before = robot.deck();
    let long = before.number("/deck/loop/end") - before.number("/deck/loop/start");
    ten_minutes(&mut robot);
    let after = robot.deck();
    assert_eq!(after.at("/deck/loop"), before.at("/deck/loop"));
    let passed = after.time() - before.time() - (after.place() - before.place());
    let turns = passed / long;
    assert!((turns - turns.round()).abs() * long < 0.002, "{turns} turns of {long} s");
    robot.all(&["tap play", "wait 200"]);
    let stands = robot.deck().place();
    ten_minutes(&mut robot);
    assert_eq!(robot.deck().place(), stands);
    robot.all(&["tap play", "wait 500"]);
    let seen = robot.state();
    assert!(seen.plays() && seen.loop_beats() == Some(4.0) && seen.screen() == "wave", "{}", seen.at("/deck"));
}

/// The whole program stands still for some seconds and wakes up, as when a computer sleeps. The music goes on, a press
/// counts at once, and no hand is stuck.
#[cfg(unix)]
#[test]
fn the_program_sleeps_and_wakes_up() {
    use crate::sounds::{folder, put, wav};
    use crate::wired::Wired;
    use std::process::Command;
    use std::time::Duration;
    let dir = folder("sleeps");
    put(&dir, "song.wav", &wav(60.0));
    let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
    program.args(["--robot", "--clock", "real", "--folder"]).arg(&dir);
    let mut robot = Wired::start(program);
    robot.wait(1500);
    robot.lists();
    robot.all(&["tap knob", "wait 1000", "tap play", "wait 1000", "board plug", "wait 300"]);
    let signal = |robot: &Wired, what: &str| {
        // The shell has a `kill` of its own. A small Debian, as on the Pi, has no program with that name.
        let done = Command::new("sh").args(["-c", &format!("kill {what} {}", robot.child.id())]).status();
        assert!(done.expect("sh").success());
    };
    for hand in [false, true] {
        assert!(robot.state().plays());
        if hand {
            robot.all(&["down cue", "wait 300"]);
        }
        let before = robot.deck().place();
        signal(&robot, "-STOP");
        std::thread::sleep(Duration::from_secs(4));
        signal(&robot, "-CONT");
        robot.wait(500);
        let seen = robot.state();
        assert_eq!(seen.screen(), "wave");
        if hand {
            // Cue is held during playback: it went to the cue point and stands there.
            robot.all(&["up cue", "wait 300", "tap play", "wait 300"]);
        } else {
            let place = seen.place();
            assert!(place > before && place < before + 6.0, "from {before} to {place}");
        }
        assert!(robot.state().plays(), "{}", robot.story());
        let from = robot.deck();
        robot.wait(2000);
        let to = robot.deck();
        let far = to.place() - from.place() - (to.time() - from.time());
        // A busy computer can miss a block of the pretended card, of 5.3 ms. The card leaves that out, as a real one does,
        // and the track is that much behind.
        let missed = to.count("/sound/late_blocks") - from.count("/sound/late_blocks");
        if missed > 0 {
            eprintln!("the card missed {missed} blocks, and the track is {far} s behind");
        }
        let left_out = missed as f64 * 256.0 / 48_000.0;
        assert!(far < 0.05 && far > -0.05 - left_out, "it plays at its own speed again: {far}, {missed} blocks missed");
    }
    robot.all(&["tap play", "wait 200"]);
    assert!(!robot.state().plays());
}
