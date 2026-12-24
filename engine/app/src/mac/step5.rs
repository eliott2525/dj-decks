//! The last part of `--smoke`: loop sizes, beat jump, nudge and slip, with real keys, buttons and pretend fingers.

use crate::mac::clock;
use crate::mac::ui::DeckController;
use deck_app::buttons::Key;
use deck_app::fingers::{FingerEvent, FingerPhase};
use deck_app::helpers::ButtonRects;
use deck_core::State;
use deck_live::Report;
use std::time::{Duration, Instant};

/// The checks that need an engine that knows the presses of step 5 (rules 71 to 94). Without it they are only written
/// down as not checked yet.
const SMOKE_CHECK_STEP_5: bool = true;

/// How many checks [`Step5::take_checks`] gives.
pub const STEP_5_CHECKS: usize = 5 + if SMOKE_CHECK_STEP_5 { 10 } else { 0 };

/// Long enough for a press to reach the deck and come back in a report.
const WAIT_MS: u64 = 140;

/// Moves of the pretend fingers, one for each picture.
const FINGER_MOVES: usize = 8;

pub enum Next {
    Wait,
    /// Give the deck other beats while a loop and slip are on.
    NewBeats,
    /// Take the picture, and go on once it is saved.
    Picture,
    Done,
}

pub struct Step5 {
    step: usize,
    ready_at: Instant,
    /// The place before the last press, in track frames.
    place: f64,
    loop_start: u64,
    moves: usize,
    /// How many reports had been sent before the fingers began: hands and nudges.
    sent: (u64, u64),
    saw_hand: bool,
    checks: Vec<(String, bool, String)>,
    not_checked: Vec<String>,
}

impl Step5 {
    pub fn new() -> Step5 {
        Step5 {
            step: 0,
            ready_at: Instant::now(),
            place: 0.0,
            loop_start: 0,
            moves: 0,
            sent: (0, 0),
            saw_hand: false,
            checks: Vec::new(),
            not_checked: Vec::new(),
        }
    }

    pub fn take_checks(&mut self) -> Vec<(String, bool, String)> {
        std::mem::take(&mut self.checks)
    }

    pub fn not_checked(&self) -> &[String] {
        &self.not_checked
    }

    fn check(&mut self, name: &str, ok: bool, detail: String) {
        self.checks.push((format!("check {name}"), ok, detail));
    }

    fn check_engine(&mut self, name: &str, ok: bool, detail: String) {
        if SMOKE_CHECK_STEP_5 {
            self.check(name, ok, detail);
        } else {
            self.not_checked.push(format!("{name} ({detail})"));
        }
    }

    /// One picture further. `rate` is that of the track.
    pub fn step(&mut self, ctrl: &mut DeckController, report: &Report, rects: &ButtonRects, rate: f64) -> Next {
        if Instant::now() < self.ready_at {
            return Next::Wait;
        }
        let status = report.status;
        let beat = 0.5 * rate;
        let mut wait = WAIT_MS;
        self.step += 1;
        match self.step {
            1 => {
                self.place = status.position;
                // The loop of the checks before this one had one beat, and its size is still there. Back to 4.
                tap(ctrl, Key::D);
                tap(ctrl, Key::D);
                tap(ctrl, Key::JumpBack);
            }
            2 => {
                let moved = (status.position - self.place) / beat;
                self.check_engine("beat jump", (-4.0..-3.0).contains(&moved), format!("moved {moved:.2} beats"));
                click(ctrl, rects, Key::L);
            }
            3 => {
                let ok = status.loop_beats == Some(4.0);
                self.check_engine("automatic loop", ok, format!("loop_beats={:?}", status.loop_beats));
                tap(ctrl, Key::H);
            }
            4 => {
                let ok = status.loop_beats == Some(2.0);
                self.check_engine("loop halve", ok, format!("loop_beats={:?}", status.loop_beats));
                self.check("loop size on screen", ctrl.loop_size() == 2.0, format!("{} beats", ctrl.loop_size()));
                click(ctrl, rects, Key::D);
            }
            5 => {
                let ok = status.loop_beats == Some(4.0);
                self.check_engine("loop double", ok, format!("loop_beats={:?}", status.loop_beats));
                self.loop_start = status.looping.map_or(0, |on| on.start);
                // Forwards: on a slow machine the loop begins before the fourth beat, and a jump back does nothing there
                // (rule 80).
                tap(ctrl, Key::JumpForward);
            }
            6 => {
                let start = status.looping.map_or(0, |on| on.start);
                let moved = (start as f64 - self.loop_start as f64) / beat;
                self.check_engine("beat jump of a loop", (moved - 4.0).abs() < 0.01, format!("moved {moved:.2} beats"));
                if status.looping.is_some() {
                    tap(ctrl, Key::O);
                }
                // Back again, or the track ends before the last checks.
                tap(ctrl, Key::JumpBack);
            }
            7 => {
                let ok = ctrl.loop_size() == 4.0 && ctrl.jump_size() == 4.0;
                let detail = format!("loop {}, jump {}", ctrl.loop_size(), ctrl.jump_size());
                self.check("sizes stay after the loop", ok, detail);
                tap(ctrl, Key::S);
            }
            8 => tap(ctrl, Key::L),
            9 => {
                let ok = status.slip && status.ghost.is_some();
                self.check_engine("slip", ok, format!("slip={}, ghost={:?}", status.slip, status.ghost));
                self.ready_at = Instant::now() + Duration::from_millis(WAIT_MS);
                return Next::NewBeats;
            }
            10 => {
                let ok = status.slip && status.ghost.is_some() && status.loop_beats == Some(4.0);
                let detail = format!("ghost={:?}, loop_beats={:?}", status.ghost, status.loop_beats);
                self.check_engine("new beats in slip", ok, detail);
                return Next::Picture;
            }
            11 => {
                if status.looping.is_some() {
                    tap(ctrl, Key::O);
                }
            }
            12 => {
                let ok = status.slip && status.ghost.is_none() && status.looping.is_none();
                self.check_engine("return of slip", ok, format!("slip={}, ghost={:?}", status.slip, status.ghost));
                if status.slip {
                    tap(ctrl, Key::S);
                }
                ctrl.handle_key_event(Key::M, true, clock::now_nanos());
            }
            13 => {
                let change = status.speed - 1.0 - status.tempo;
                self.check_engine("nudge key", (change - 0.02).abs() < 1e-4, format!("speed changed by {change:.4}"));
                let held = ctrl.bend();
                ctrl.handle_focus_lost(clock::now_nanos());
                let ok = held == 0.02 && ctrl.bend() == 0.0;
                self.check("nudge key ends with the focus", ok, format!("held {held}, then {}", ctrl.bend()));
            }
            14 => {
                let change = status.speed - 1.0 - status.tempo;
                self.check_engine("end of nudge key", change.abs() < 1e-4, format!("speed changed by {change:.4}"));
                self.fingers(ctrl, FingerPhase::Begin, 0.0);
                wait = 0;
            }
            15 => {
                self.moves += 1;
                self.fingers(ctrl, FingerPhase::Move, 5.0);
                if self.moves < FINGER_MOVES {
                    self.step -= 1;
                    wait = 0;
                }
            }
            16 => {
                self.fingers(ctrl, FingerPhase::Gone, 0.0);
                let (hands, nudges) = self.sent_since(ctrl);
                let ok = status.state == State::Playing
                    && (hands, nudges) == (0, FINGER_MOVES as u64)
                    && report.late_hands == 0;
                let detail = format!("nudges={nudges}, hands={hands}, late_hands={}", report.late_hands);
                self.check("two fingers while playing", ok, detail);
                tap(ctrl, Key::Space);
            }
            17 => {
                self.place = status.position;
                self.moves = 0;
                self.fingers(ctrl, FingerPhase::Begin, 0.0);
                wait = 0;
            }
            18 => {
                self.moves += 1;
                self.saw_hand |= status.hand;
                self.fingers(ctrl, FingerPhase::Move, 5.0);
                if self.moves < FINGER_MOVES {
                    self.step -= 1;
                    wait = 0;
                }
            }
            19 => {
                self.saw_hand |= status.hand;
                self.fingers(ctrl, FingerPhase::Gone, 0.0);
            }
            20 => {
                // To the right is backwards: 40 points of 400 are a tenth of a turn of 1.8 s.
                let moved = (status.position - self.place) / rate * 1000.0;
                let ok = self.saw_hand
                    && !status.hand
                    && status.state == State::Paused
                    && (moved + 180.0).abs() < 5.0
                    && report.late_hands == 0;
                let (hands, nudges) = self.sent_since(ctrl);
                let detail = format!(
                    "moved {moved:.1} ms, saw_hand={}, hands={hands}, nudges={nudges}, late_hands={}",
                    self.saw_hand, report.late_hands
                );
                self.check("two fingers while paused", ok, detail);
            }
            _ => return Next::Done,
        }
        self.ready_at = Instant::now() + Duration::from_millis(wait);
        Next::Wait
    }

    fn fingers(&mut self, ctrl: &mut DeckController, phase: FingerPhase, points: f64) {
        if phase == FingerPhase::Begin {
            self.sent = (ctrl.hand_reports_sent(), ctrl.nudge_reports_sent());
        }
        ctrl.handle_fingers(FingerEvent { phase, points, up_down: 0.0, when: clock::now_nanos() });
    }

    fn sent_since(&self, ctrl: &DeckController) -> (u64, u64) {
        (ctrl.hand_reports_sent() - self.sent.0, ctrl.nudge_reports_sent() - self.sent.1)
    }
}

fn tap(ctrl: &mut DeckController, key: Key) {
    let now = clock::now_nanos();
    ctrl.handle_key_event(key, true, now);
    ctrl.handle_key_event(key, false, now + 10_000);
}

fn click(ctrl: &mut DeckController, rects: &ButtonRects, key: Key) {
    let place = rects.of_key(key).map(|rect| {
        let (x, y) = rect.center();
        (f64::from(x), f64::from(y))
    });
    let now = clock::now_nanos();
    ctrl.handle_left_mouse_at(true, place, now);
    ctrl.handle_left_mouse_at(false, place, now + 10_000);
}
