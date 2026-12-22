//! The keys, buttons and fingers of step 5, all the way to a pretend deck.

use deck_app::buttons::Key;
use deck_app::fingers::{FingerEvent, FingerPhase, FingerReport, Fingers};
use deck_app::helpers::{
    ButtonRects, DeckInput, MouseTarget, Rect2, WheelDrag, format_loop_size, format_nudge, format_size, slip_label,
};
use deck_core::{Deck, Frame, Hand, Loaded, Loop, Nudge, Press, SILENCE, Stamped, State, Status};
use deck_live::{Player, Remote, Report, connect};
use std::sync::mpsc::{Receiver, Sender, channel};

const MS: u64 = 1_000_000;

/// Does what the presses of step 5 say, as far as the window can see it, and tells the test what it got.
struct Pretend {
    status: Status,
    got: Sender<String>,
}

impl Deck for Pretend {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        let status = &mut self.status;
        match stamped.press {
            Press::Play => {
                status.state = if status.state == State::Playing { State::Paused } else { State::Playing };
            }
            Press::LoopBeats(beats) => {
                status.looping = Some(Loop { start: 0, length: beats * 24_000.0 });
                status.loop_beats = Some(beats);
            }
            Press::LoopHalve => status.loop_beats = status.loop_beats.map(|beats| beats / 2.0),
            Press::LoopDouble => status.loop_beats = status.loop_beats.map(|beats| beats * 2.0),
            Press::LoopExit => (status.looping, status.loop_beats) = (None, None),
            Press::Slip(on) => status.slip = on,
            _ => {}
        }
        self.got.send(format!("{:?}", stamped.press)).unwrap();
        Ok(())
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        self.got.send(format!("hand {} {:.3} {}", hand.touch, hand.gone, hand.on)).unwrap();
        Ok(())
    }

    fn nudge(&mut self, nudge: Nudge) -> Result<(), Nudge> {
        self.got.send(format!("nudge {:.5}", nudge.gone)).unwrap();
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.status.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        self.status
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

/// The window without its drawing, on a pretend deck. Each action is followed by three blocks of 10 ms.
struct Window {
    input: DeckInput<u32>,
    fingers: Fingers,
    drag: WheelDrag,
    remote: Remote,
    card: Player<Pretend>,
    got: Receiver<String>,
    now: u64,
}

impl Window {
    fn new() -> Window {
        let (tx, got) = channel();
        let status = Status { state: State::Playing, track: 1, speed: 1.0, ..Status::default() };
        let (remote, card) = connect(Pretend { status, got: tx }, 48_000);
        let mut window = Window {
            input: DeckInput::new(),
            fingers: Fingers::new(),
            drag: WheelDrag::new(),
            remote,
            card,
            got,
            now: 1000 * MS,
        };
        window.go_on();
        window
    }

    /// What the deck got.
    fn go_on(&mut self) -> Vec<String> {
        for _ in 0..3 {
            let now = self.now;
            self.card.fill(&mut [SILENCE; 480], Some(now + 10 * MS), || now);
            self.now += 10 * MS;
        }
        let report = self.report();
        self.input.buttons_mut().follow(&report);
        self.got.try_iter().collect()
    }

    fn report(&mut self) -> Report {
        self.remote.report(self.now)
    }

    fn send(&mut self, presses: impl IntoIterator<Item = Press>) -> Vec<String> {
        for press in presses {
            self.remote.press(press, self.now);
        }
        self.go_on()
    }

    fn key(&mut self, key: Key, is_down: bool, is_repeat: bool) -> Vec<String> {
        let report = self.report();
        let (consumed, press) =
            self.input.handle_key_with_report(key as u32, Some(key), is_down, is_repeat, true, &report);
        assert!(consumed);
        self.send(press)
    }

    fn tap(&mut self, key: Key) -> Vec<String> {
        let got = self.key(key, true, false);
        assert!(self.key(key, false, false).is_empty());
        got
    }

    fn mouse(&mut self, is_down: bool, key: Key) -> Vec<String> {
        let report = self.report();
        let press = self.input.handle_left_mouse_with_report(is_down, Some(MouseTarget::Key(key)), &report);
        self.send(press)
    }

    fn finger(&mut self, phase: FingerPhase, points: f64) -> Vec<String> {
        let plays = self.report().status.state == State::Playing;
        for report in self.fingers.handle(FingerEvent { phase, points, when: self.now }, plays, &mut self.drag) {
            match report {
                FingerReport::Hand(hand, when) => self.remote.hand(hand.touch, hand.gone, hand.on, when),
                FingerReport::Nudge(gone, when) => self.remote.nudge(gone, when),
            }
        }
        self.go_on()
    }
}

#[test]
fn keys_and_buttons_send_the_same_presses() {
    let keys = [Key::JumpForward, Key::JumpBack, Key::L, Key::H, Key::D, Key::S, Key::S];
    let presses = ["Jump(4.0)", "Jump(-4.0)", "LoopBeats(4.0)", "LoopHalve", "LoopDouble", "Slip(true)", "Slip(false)"];
    let (mut by_key, mut by_mouse) = (Window::new(), Window::new());
    for (key, press) in keys.into_iter().zip(presses) {
        assert_eq!(by_key.tap(key), [press]);
        assert_eq!(by_mouse.mouse(true, key), [press]);
        assert!(by_mouse.mouse(false, key).is_empty());
    }
    for window in [&mut by_key, &mut by_mouse] {
        assert!(window.tap(Key::JumpHalve).is_empty());
        assert!(window.mouse(true, Key::JumpHalve).is_empty());
        assert_eq!(window.tap(Key::JumpForward), ["Jump(1.0)"]);
    }
}

#[test]
fn the_size_follows_the_loop_and_stays_after_it() {
    let mut window = Window::new();
    window.tap(Key::L);
    window.tap(Key::H);
    window.tap(Key::H);
    let status = window.report().status;
    assert_eq!(format_loop_size(&status, window.input.buttons().loop_size(), 48_000), "1");
    assert_eq!(window.tap(Key::O), ["LoopExit"]);
    assert_eq!(window.input.buttons().loop_size(), 1.0);
    window.tap(Key::H);
    assert_eq!(window.input.buttons().loop_size(), 0.5);
    assert_eq!(window.tap(Key::L), ["LoopBeats(0.5)"]);
}

#[test]
fn held_arrows_repeat_and_the_others_do_not() {
    let mut window = Window::new();
    for (key, press) in [(Key::JumpBack, "Jump(-4.0)"), (Key::JumpForward, "Jump(4.0)")] {
        assert_eq!(window.key(key, true, false), [press]);
        assert_eq!(window.key(key, true, true), [press]);
        assert!(window.key(key, false, false).is_empty());
    }
    for key in [Key::L, Key::H, Key::D, Key::M, Key::S] {
        assert_eq!(window.key(key, true, false).len(), 1, "{key:?}");
        assert!(window.key(key, true, true).is_empty(), "{key:?}");
        window.key(key, false, false);
    }
}

#[test]
fn a_nudge_never_outlives_the_focus() {
    let mut window = Window::new();
    assert_eq!(window.key(Key::M, true, false), ["Bend(0.02)"]);
    let shift = window.input.buttons_mut().set_shift(true);
    assert_eq!(window.send(shift), ["Bend(0.04)"]);
    window.key(Key::C, true, false);
    let presses = window.input.let_go();
    assert_eq!(window.send(presses), ["CueUp", "Bend(0.0)"]);
    // Also when nothing is held, and the key that comes up later does nothing.
    let presses = window.input.let_go();
    assert_eq!(window.send(presses), ["Bend(0.0)"]);
    let (consumed, press) = window.input.handle_key(Key::M as u32, Some(Key::M), false, false, true);
    assert!(!consumed && press.is_none());

    // With the mouse, the same.
    assert_eq!(window.mouse(true, Key::N), ["Bend(-0.04)"]);
    let presses = window.input.let_go();
    assert_eq!(window.send(presses), ["Bend(0.0)"]);
    assert!(window.mouse(false, Key::N).is_empty());

    // A text field takes the keys, and leaves the mouse alone.
    window.mouse(true, Key::N);
    assert!(window.input.let_go_keys().is_empty());
    assert_eq!(window.mouse(false, Key::N), ["Bend(0.0)"]);
    window.key(Key::N, true, false);
    let presses = window.input.let_go_keys();
    assert_eq!(window.send(presses), ["Bend(0.0)"]);
}

#[test]
fn two_fingers_nudge_a_playing_deck_and_hold_a_paused_one() {
    let mut window = Window::new();
    assert_eq!(window.finger(FingerPhase::Begin, 0.0), ["nudge 0.00000"]);
    assert_eq!(window.finger(FingerPhase::Move, -40.0), ["nudge 0.00900"]);
    window.tap(Key::Space);
    // The deck has stopped, and the movement is still a nudge.
    assert_eq!(window.finger(FingerPhase::Move, -40.0), ["nudge 0.01800"]);
    assert!(window.finger(FingerPhase::Gone, 0.0).is_empty());

    assert_eq!(window.finger(FingerPhase::Begin, 0.0), ["hand 1 0.000 true", "hand 1 0.000 true"]);
    assert_eq!(window.finger(FingerPhase::Move, 40.0), ["hand 1 -0.180 true"]);
    window.tap(Key::Space);
    assert_eq!(window.finger(FingerPhase::Move, 40.0), ["hand 1 -0.360 true"]);
    assert_eq!(window.finger(FingerPhase::Gone, 0.0), ["hand 1 -0.360 false"]);
    assert_eq!(window.finger(FingerPhase::Begin, 0.0), ["nudge 0.01800"]);
    assert_eq!(window.report().late_hands, 0);
}

#[test]
fn the_new_buttons_are_found_by_their_place() {
    let mut rects = ButtonRects::default();
    let keys = [
        Key::L,
        Key::H,
        Key::D,
        Key::JumpBack,
        Key::JumpForward,
        Key::JumpHalve,
        Key::JumpDouble,
        Key::N,
        Key::M,
        Key::S,
    ];
    for (i, key) in keys.into_iter().enumerate() {
        let x = i as f32 * 20.0;
        rects.add(key, Rect2 { min_x: x, min_y: 0.0, max_x: x + 10.0, max_y: 10.0 });
    }
    for (i, key) in keys.into_iter().enumerate() {
        assert_eq!(rects.hit_test(i as f32 * 20.0 + 5.0, 5.0), Some(MouseTarget::Key(key)));
        assert!(rects.of_key(key).is_some());
    }
    assert_eq!(rects.hit_test(15.0, 5.0), None);
}

#[test]
fn what_the_screen_says() {
    let sizes = [1.0 / 32.0, 1.0 / 16.0, 0.125, 0.25, 0.5, 1.0, 2.0, 64.0, 3.0, 0.75, 1.5, 100.0];
    let texts = ["1/32", "1/16", "1/8", "1/4", "1/2", "1", "2", "64", "3", "0.75", "1.5", "100"];
    assert_eq!(sizes.map(format_size), texts);

    let mut status = Status { state: State::Playing, tempo: 0.04, speed: 1.06, ..Status::default() };
    assert_eq!(format_loop_size(&status, 8.0, 48_000), "8");
    status.looping = Some(Loop { start: 0, length: 18_000.0 });
    assert_eq!(format_loop_size(&status, 8.0, 48_000), "375 ms");
    status.loop_beats = Some(0.5);
    assert_eq!(format_loop_size(&status, 8.0, 48_000), "1/2");

    assert_eq!(format_nudge(&status, true), "Nudge: +2.0%");
    assert_eq!(format_nudge(&status, false), "Nudge: 0.0%");
    status.speed = 0.54;
    assert_eq!(format_nudge(&status, true), "Nudge: -50.0%");
    status.state = State::Paused;
    assert_eq!(format_nudge(&status, true), "Nudge: 0.0%");

    assert_eq!(slip_label(&status), "Slip: Off");
    status.slip = true;
    assert_eq!(slip_label(&status), "Slip: On");
    status.ghost = Some(0.0);
    assert_eq!(slip_label(&status), "Slip: in use");
}
