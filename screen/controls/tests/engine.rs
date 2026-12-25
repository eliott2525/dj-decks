//! The same rules on the real engine, in lock-step: what is heard after the presses.
use deck_controls::{Act, Button, Controls};
use deck_core::{Beats, Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use std::sync::Arc;

const RATE: u32 = 48_000;
/// 120 BPM.
const BEAT: f64 = 24_000.0;
const BLOCK: u64 = 256;

struct Hands {
    engine: Engine,
    controls: Controls,
    beats: Arc<Beats>,
    known: bool,
}

impl Hands {
    fn new(beats: bool) -> Hands {
        let frames = vec![[0.25, 0.25]; RATE as usize * 120];
        let track = Track::from_frames(RATE, &frames);
        let grid = if beats { Beats::steady(120.0, 0.0, RATE, frames.len() as u64) } else { Beats::default() };
        let grid = Arc::new(grid);
        let mut hands =
            Hands { engine: Engine::new(RATE), controls: Controls::default(), beats: grid.clone(), known: beats };
        hands.press(Press::Load(Loaded { track, beats: grid }));
        hands.press(Press::Quantize(true));
        hands.wait(10);
        hands
    }

    fn press(&mut self, press: Press) {
        let at = self.engine.status().frame;
        assert!(self.engine.press(Stamped { press, at, heard: at }).is_ok());
    }

    fn now(&self) -> u64 {
        self.engine.status().frame * 1_000_000_000 / u64::from(RATE)
    }

    fn act(&mut self, act: Act) {
        let (now, status) = (self.now(), self.engine.status());
        for press in self.controls.act(act, now, &status, self.known) {
            self.press(press);
        }
        self.wait(30);
    }

    fn tap(&mut self, button: Button) -> Status {
        self.act(Act::Down(button));
        self.act(Act::Up(button));
        self.engine.status()
    }

    fn wait(&mut self, ms: u64) {
        let mut out = [SILENCE; BLOCK as usize];
        for _ in 0..(ms * u64::from(RATE) / 1000).div_ceil(BLOCK) {
            let (now, status) = (self.now(), self.engine.status());
            for press in self.controls.tick(now, &status, Some(&self.beats)) {
                self.press(press);
            }
            self.engine.render(&mut out);
            while self.engine.take_back().is_some() {}
        }
    }

    fn beat(&self) -> f64 {
        self.engine.status().position / BEAT
    }
}

#[test]
fn four_twice_is_a_loop_of_two_beats() {
    let mut hands = Hands::new(true);
    assert_eq!(hands.tap(Button::Play).state, State::Playing);
    hands.wait(1000);
    assert_eq!(hands.tap(Button::Four).loop_beats, Some(4.0));
    let start = hands.engine.status().looping.map(|l| l.start);
    let status = hands.tap(Button::Four);
    assert_eq!((status.loop_beats, status.looping.map(|l| l.start)), (Some(2.0), start));
    assert_eq!(status.looping.map(|l| l.length), Some(2.0 * BEAT));
    assert_eq!(hands.tap(Button::Eight).loop_beats, Some(4.0));
    // It stays inside for a long time.
    hands.wait(9000);
    let from = start.unwrap_or(0) as f64 / BEAT;
    assert!((from..from + 4.0).contains(&hands.beat()));
    let status = hands.tap(Button::LoopOut);
    assert_eq!((status.looping, status.state), (None, State::Playing));
}

#[test]
fn it_never_gets_smaller_than_a_32nd_or_longer_than_64() {
    let mut hands = Hands::new(true);
    hands.tap(Button::Play);
    hands.tap(Button::Four);
    for _ in 0..12 {
        hands.tap(Button::Four);
    }
    assert_eq!(hands.engine.status().loop_beats, Some(1.0 / 32.0));
    for _ in 0..16 {
        hands.tap(Button::Eight);
    }
    assert_eq!(hands.engine.status().loop_beats, Some(64.0));
}

#[test]
fn a_size_from_the_row_keeps_the_start() {
    let mut hands = Hands::new(true);
    hands.tap(Button::Play);
    hands.act(Act::LoopSize(16.0));
    let start = hands.engine.status().looping.map(|l| l.start);
    for size in [0.25, 32.0, 1.0] {
        hands.act(Act::LoopSize(size));
        let status = hands.engine.status();
        assert_eq!((status.loop_beats, status.looping.map(|l| l.start)), (Some(size), start));
    }
    hands.act(Act::LoopSize(1.0));
    assert_eq!(hands.engine.status().looping, None);
}

#[test]
fn loop_in_and_out_and_a_button_that_bounces() {
    let mut hands = Hands::new(true);
    hands.tap(Button::Play);
    hands.tap(Button::LoopIn);
    hands.wait(1500);
    for _ in 0..3 {
        hands.tap(Button::LoopOut);
    }
    assert_eq!(hands.engine.status().loop_beats, Some(3.0));
    // Three beats can't become 4 by doubling, so a new loop begins.
    hands.act(Act::LoopSize(4.0));
    assert_eq!(hands.engine.status().loop_beats, Some(4.0));
}

#[test]
fn switches_pushes_tempo_and_jumps() {
    let mut hands = Hands::new(true);
    assert!(!hands.tap(Button::Quantize).quantize);
    assert!(hands.tap(Button::Slip).slip);
    assert!(!hands.tap(Button::Slip).slip);
    assert!(hands.tap(Button::KeyLock).key_lock);
    hands.act(Act::TempoBy(0.02));
    hands.tap(Button::Play);
    hands.act(Act::Down(Button::PushOn));
    let speed = |hands: &Hands| (hands.engine.status().speed * 1e6).round() / 1e6;
    assert_eq!(speed(&hands), 1.04);
    hands.act(Act::Down(Button::PushBack));
    assert_eq!(speed(&hands), 1.0);
    hands.act(Act::Up(Button::PushBack));
    assert_eq!(speed(&hands), 1.04);
    hands.act(Act::Up(Button::PushOn));
    assert_eq!(speed(&hands), 1.02);

    let before = hands.beat();
    hands.act(Act::Jump(16.0));
    assert!((hands.beat() - before - 16.0).abs() < 0.5);
    hands.tap(Button::JumpBack);
    assert!((hands.beat() - before).abs() < 0.5);
}

#[test]
fn a_loop_in_by_mistake_is_forgotten() {
    let mut hands = Hands::new(true);
    hands.tap(Button::Play);
    hands.tap(Button::LoopIn);
    hands.wait(31_000);
    assert!(hands.engine.status().mark.is_some(), "at {}", hands.beat());
    hands.wait(1_600);
    assert!(hands.engine.status().mark.is_none(), "at {}", hands.beat());
}

#[test]
fn without_beats() {
    let mut hands = Hands::new(false);
    hands.tap(Button::Play);
    let place = hands.beat();
    hands.tap(Button::Four);
    hands.act(Act::LoopSize(4.0));
    hands.act(Act::Jump(16.0));
    assert_eq!(hands.engine.status().looping, None);
    assert!(hands.beat() - place < 1.0);
    // A loop by hand works, and can be halved.
    hands.tap(Button::LoopIn);
    hands.wait(1000);
    let length = hands.tap(Button::LoopOut).looping.map_or(0.0, |l| l.length);
    assert!(length > 0.0);
    assert_eq!(hands.tap(Button::Four).looping.map(|l| l.length), Some(length / 2.0));
}

/// Rule 21 of `engine/SPEC.md`, on which D4 stands: nothing has to be stopped before another track is put on.
#[test]
fn a_track_that_is_put_on_while_another_plays_waits_on_its_first_frame() {
    let mut hands = Hands::new(true);
    hands.tap(Button::Play);
    hands.tap(Button::Four);
    hands.wait(500);
    let track = Track::from_frames(RATE, &vec![[0.1, 0.1]; 480_000]);
    hands.press(Press::Load(Loaded { track, beats: Arc::default() }));
    hands.wait(500);
    let status = hands.engine.status();
    assert_eq!((status.state, status.position, status.looping), (State::Paused, 0.0, None));
}
