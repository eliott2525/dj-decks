//! Time that jumps: a computer that sleeps, a card that goes and comes back, other rates, and very large blocks.
use crate::robot::Robot;
use deck_controls::{Act, Button};
use deck_core::{Beats, Engine, SILENCE, State, Track};
use deck_face::OnDeck;
use deck_live::Player;
use deck_screen::{
    clock::{MS, Nanos, SECOND},
    deck::{self, DeckHandle},
};
use std::sync::Arc;

/// A deck and a card of any rate, with blocks of any size. The time only passes here.
struct Card {
    deck: DeckHandle,
    player: Player<Engine>,
    rate: u32,
    block: usize,
    now: Nanos,
    /// All frames that the card asked for.
    frames: u64,
}

impl Card {
    /// A track of a minute at 44.1 kHz with a beat each half a second.
    fn new(rate: u32, block: usize) -> Card {
        let (remote, player) = deck::engine(rate);
        let deck = DeckHandle::new(remote, SECOND);
        let mut card = Card { deck, player, rate, block, now: SECOND, frames: 0 };
        card.wait(200);
        let track = Track::from_frames(44_100, &vec![[0.1, 0.1]; 60 * 44_100]);
        let beats = Beats::new((0..120).map(|n| f64::from(n) * 22_050.0));
        card.deck.load(track, Some(Arc::new(beats)), OnDeck { rate: 44_100, ..OnDeck::default() }, card.now);
        card.wait(500);
        card
    }

    fn wait(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        let mut out = vec![SILENCE; self.block];
        while self.now < end {
            let lasts = self.block as u64 * SECOND / u64::from(self.rate);
            let now = self.now;
            self.player.fill(&mut out, Some(now + lasts), || now);
            self.frames += self.block as u64;
            self.now += lasts;
            self.deck.tick(self.now);
        }
    }

    fn tap(&mut self, button: Button) {
        self.deck.act(Act::Down(button), self.now);
        self.wait(60);
        self.deck.act(Act::Up(button), self.now);
    }

    fn place(&self) -> f64 {
        self.deck.deck(self.now).0.place / 44_100.0
    }

    fn state(&self) -> State {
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
/// (`Playing::Lost`), a new engine gets the track.
#[test]
#[ignore = "shows a fault: after a card that broke, the track stands paused at its start"]
fn a_card_that_broke_doesnt_send_the_track_to_its_start() {
    let mut card = Card::new(48_000, 256);
    card.tap(Button::Play);
    card.wait(20_000);
    let before = card.place();
    assert!(before > 19.0 && card.state() == State::Playing);
    let (remote, player) = deck::engine(48_000);
    card.deck.replace(remote, card.now);
    card.player = player;
    card.wait(500);
    let after = card.place();
    assert!((after - before).abs() < 1.0, "it was at {before:.2} s, and is now at {after:.2} s, {:?}", card.state());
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
        let done = Command::new("kill").args([what, &robot.child.id().to_string()]).status();
        assert!(done.expect("kill").success());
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
        assert!(far.abs() < 0.05, "it plays at its own speed again: {far}");
    }
    robot.all(&["tap play", "wait 200"]);
    assert!(!robot.state().plays());
}
