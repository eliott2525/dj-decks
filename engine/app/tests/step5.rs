//! The keys, buttons and fingers of step 5, all the way to a pretend deck.

use deck_app::buttons::Key;
use deck_app::fingers::{FingerEvent, FingerPhase, FingerReport, Fingers};
use deck_app::helpers::{
    ButtonRects, DeckInput, MouseTarget, Rect2, WheelDrag, format_loop_size, format_nudge, format_size,
    presses_for_new_deck, slip_label, slip_was_on, smoke_track, steady_beats_for_track,
};
use deck_app::make_engine;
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
        let event = FingerEvent { phase, points, up_down: 0.0, when: self.now };
        for report in self.fingers.handle(event, plays, &mut self.drag) {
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
fn a_repeat_keeps_the_key_that_it_began_with() {
    // The physical key stays the same, and Shift changes what the Mac calls it.
    let mut window = Window::new();
    let mut key = |key, is_down, is_repeat| {
        let report = window.report();
        let (consumed, press) = window.input.handle_key_with_report(7, Some(key), is_down, is_repeat, true, &report);
        assert!(consumed);
        window.send(press)
    };
    assert_eq!(key(Key::JumpForward, true, false), ["Jump(4.0)"]);
    for _ in 0..3 {
        assert_eq!(key(Key::JumpDouble, true, true), ["Jump(4.0)"]);
    }
    key(Key::JumpDouble, false, false);
    // The other way round: the repeats don't become jumps.
    assert!(key(Key::JumpHalve, true, false).is_empty());
    assert!(key(Key::JumpBack, true, true).is_empty());
    key(Key::JumpBack, false, false);
    assert_eq!(key(Key::TempoUp, true, false), ["Tempo(0.001)"]);
    assert_eq!(key(Key::TempoUpBig, true, true), ["Tempo(0.002)"]);
    assert_eq!(window.input.buttons().jump_size(), 1.0);
}

#[test]
fn half_and_double_right_after_an_exit_change_the_next_loop() {
    for (key, press, size, next) in
        [(Key::H, "LoopHalve", 2.0, "LoopBeats(2.0)"), (Key::D, "LoopDouble", 8.0, "LoopBeats(8.0)")]
    {
        let mut window = Window::new();
        window.tap(Key::L);
        // Both keys, before the deck has made any sound: the report still shows the loop.
        let report = window.report();
        let mut presses = Vec::new();
        for key in [Key::O, key] {
            presses.extend(window.input.buttons_mut().down_for(key, &report));
            window.input.buttons_mut().follow(&report);
            window.input.buttons_mut().up(key);
        }
        assert_eq!(window.input.buttons().loop_size(), size);
        assert_eq!(window.send(presses), ["LoopExit", press]);
        assert_eq!(window.input.buttons().loop_size(), size);
        assert_eq!(window.tap(Key::L), [next]);
        // From here on the size follows the new loop again.
        window.tap(Key::H);
        assert_eq!(window.input.buttons().loop_size(), size / 2.0);
    }

    // The next loop can come before the Exit counts too.
    let mut window = Window::new();
    window.tap(Key::L);
    let report = window.report();
    let presses = [Key::O, Key::H, Key::L].map(|key| window.input.buttons_mut().down_for(key, &report).unwrap());
    assert_eq!(window.send(presses), ["LoopExit", "LoopHalve", "LoopBeats(2.0)"]);
    assert_eq!(window.input.buttons().loop_size(), 2.0);
}

#[test]
fn a_new_deck_gets_the_settings_of_the_old_one() {
    let restart = |slip: bool, with_track: bool| {
        let (mut remote, mut card) = connect(make_engine(48_000), 48_000);
        let (track, beats) = smoke_track(48_000);
        let beats = steady_beats_for_track(beats, &track);
        let track = with_track.then_some(Loaded { track, beats });
        for press in presses_for_new_deck(true, 0.04, slip, track) {
            remote.press(press, 1000 * MS);
        }
        for block in 0..10 {
            let now = (1000 + 10 * block) * MS;
            card.fill(&mut [SILENCE; 480], Some(now + 10 * MS), || now);
        }
        remote.report(1100 * MS).status
    };
    for (slip, with_track) in [(true, true), (false, true), (true, false)] {
        let status = restart(slip, with_track);
        assert_eq!((status.slip, status.ghost), (slip, None));
        assert_eq!((status.quantize, status.tempo, status.track), (true, 0.04, u64::from(with_track)));
    }
}

/// While no sound card opens, the window makes one new deck after the other, and most of them never report anything.
#[test]
fn slip_comes_back_also_when_the_card_does_not_open_at_once() {
    let status = |track: u64, slip: bool| Status { track, slip, ..make_engine(48_000).status() };
    for on in [false, true] {
        // The fourth track of the window. After the error, the new deck has it as its first one.
        let mut asked = slip_was_on(&status(4, on), 4, false);
        for _ in 0..3 {
            asked = slip_was_on(&status(0, false), 1, asked);
        }
        assert_eq!(asked, on);
        // Once the new deck plays, only its own switch counts.
        assert!(!slip_was_on(&status(1, false), 1, asked));
    }
    // A new track is on its way, and it switches slip off.
    assert!(!slip_was_on(&status(4, true), 5, false));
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
    assert!(window.finger(FingerPhase::Begin, 0.0).is_empty());
    assert_eq!(window.finger(FingerPhase::Move, -40.0), ["nudge 0.00900"]);
    window.tap(Key::Space);
    // The deck has stopped, and the movement is still a nudge.
    assert_eq!(window.finger(FingerPhase::Move, -40.0), ["nudge 0.01800"]);
    assert!(window.finger(FingerPhase::Gone, 0.0).is_empty());

    assert!(window.finger(FingerPhase::Begin, 0.0).is_empty());
    assert_eq!(window.finger(FingerPhase::Move, 40.0), ["hand 1 0.000 true", "hand 1 -0.180 true"]);
    window.tap(Key::Space);
    assert_eq!(window.finger(FingerPhase::Move, 40.0), ["hand 1 -0.360 true"]);
    assert_eq!(window.finger(FingerPhase::Gone, 0.0), ["hand 1 -0.360 false"]);
    assert_eq!(window.finger(FingerPhase::Begin, -40.0), ["nudge 0.02700"]);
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

    assert_eq!(format_nudge(&status, 0.02, false), "Nudge: +2.0%");
    assert_eq!(format_nudge(&status, 0.0, false), "Nudge: 0.0%");
    status.speed = 0.54;
    assert_eq!(format_nudge(&status, 0.0, true), "Nudge: -50.0%");
    // Under a hand and in a pause a nudge does nothing, unless slip is in use. Then it moves the ghost.
    for (state, hand) in [(State::Playing, true), (State::Paused, false)] {
        (status.state, status.hand, status.ghost) = (state, hand, None);
        assert_eq!(format_nudge(&status, -0.04, true), "Nudge: 0.0%");
        status.ghost = Some(0.0);
        assert_eq!(format_nudge(&status, -0.04, false), "Nudge: -4.0% (slip)");
        assert_eq!(format_nudge(&status, 0.0, true), "Nudge: moves slip");
        assert_eq!(format_nudge(&status, 0.0, false), "Nudge: 0.0%");
    }
    status.ghost = None;

    assert_eq!(slip_label(&status), "Slip: Off");
    status.slip = true;
    assert_eq!(slip_label(&status), "Slip: On");
    status.ghost = Some(0.0);
    assert_eq!(slip_label(&status), "Slip: in use");
}
