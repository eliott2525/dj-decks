//! Two fingers sideways on the trackpad are the edge of the wheel, and on a paused deck a hand on the wheel (rule 84).

use crate::buttons::WheelMode;
use crate::helpers::{HandSample, WheelDrag};
use deck_core::NUDGE;
use deck_live::Nanos;

/// A mouse wheel tells no beginning and no end. Steps with less than this between two of them are one movement.
pub const RUN_NS: u64 = 100_000_000;

/// Two fingers must go at least this many points sideways before they count. Less than that also happens by accident.
pub const SIDEWAYS_POINTS: f64 = 4.0;

/// How many points one step of a mouse wheel counts for, when the mouse only says "one step".
pub const STEP_POINTS: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FingerPhase {
    /// The fingers began to move.
    Begin,
    Move,
    /// The fingers have gone, or only rest. What the Mac still sends as momentum counts for nothing.
    Gone,
    /// From a device that knows no phases, like a mouse wheel.
    Step,
}

impl FingerPhase {
    /// From the two phases of a scroll event on the Mac, as numbers (`NSEventPhase`).
    pub fn from_mac(phase: usize, momentum: usize) -> FingerPhase {
        const BEGAN: usize = 1;
        const STATIONARY: usize = 2;
        const CHANGED: usize = 4;
        match (phase, momentum) {
            (0, 0) => FingerPhase::Step,
            (BEGAN, 0) => FingerPhase::Begin,
            (STATIONARY | CHANGED, 0) => FingerPhase::Move,
            _ => FingerPhase::Gone,
        }
    }
}

/// One report of the trackpad or of a mouse wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FingerEvent {
    pub phase: FingerPhase,
    /// How far the fingers went to the right since the last report, in points of the screen.
    pub points: f64,
    /// How far they went up or down. The sign doesn't matter.
    pub up_down: f64,
    pub when: Nanos,
}

/// What goes to the deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FingerReport {
    Hand(HandSample, Nanos),
    /// The whole way of the edge so far, in seconds of music.
    Nudge(f64, Nanos),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Movement {
    #[default]
    None,
    /// The fingers are there, but have not gone sideways yet. Nothing has begun for the deck. How far they went so far, and
    /// how far up or down.
    Waiting {
        points: f64,
        up_down: f64,
    },
    Edge,
    Hand {
        touch: u64,
        gone: f64,
    },
    /// It began under a drag, or was stopped. Its rest counts for nothing.
    Ignored,
}

/// Turns the reports of two fingers into reports for the deck. What a movement is, is decided when it first goes sideways.
#[derive(Debug, Default)]
pub struct Fingers {
    movement: Movement,
    /// The whole way of the edge, for the life of the deck.
    total: f64,
    /// When the last step came, in a movement of a mouse wheel.
    last_step: Option<Nanos>,
}

impl Fingers {
    pub fn new() -> Fingers {
        Fingers::default()
    }

    /// Whether the edge moves now.
    pub fn on_edge(&self) -> bool {
        self.movement == Movement::Edge
    }

    /// Whether the fingers are a hand on the wheel now.
    pub fn on_hand(&self) -> bool {
        matches!(self.movement, Movement::Hand { .. })
    }

    /// `plays` tells if the deck plays now. `drag` is the one finger on the waveform, which goes first.
    pub fn handle(&mut self, event: FingerEvent, plays: bool, drag: &mut WheelDrag) -> Vec<FingerReport> {
        let mut out = Vec::new();
        if !event.points.is_finite() {
            return out;
        }
        out.extend(self.tick(event.when));
        match event.phase {
            FingerPhase::Gone => {
                out.extend(self.end(event.when));
                return out;
            }
            // Up and down on a mouse wheel mean nothing here.
            FingerPhase::Step if event.points == 0.0 => return out,
            FingerPhase::Step => {
                if self.last_step.is_none() {
                    out.extend(self.end(event.when));
                }
                self.last_step = Some(event.when);
            }
            FingerPhase::Begin => out.extend(self.end(event.when)),
            FingerPhase::Move => {}
        }

        let mut points = event.points;
        let before = match self.movement {
            Movement::None => Some((0.0, 0.0)),
            Movement::Waiting { points, up_down } => Some((points, up_down)),
            _ => None,
        };
        if let Some(before) = before {
            points += before.0;
            // Up and then down again is still not sideways.
            let up_down = before.1 + event.up_down.abs();
            // A swipe up or down also goes a little sideways, and must not hold a paused deck. So the whole way so far
            // decides. One step of a mouse wheel is meant, however small it is.
            let enough = event.phase == FingerPhase::Step || points.abs() >= SIDEWAYS_POINTS;
            let sideways = enough && points.abs() >= up_down;
            self.movement = if drag.is_active() {
                Movement::Ignored
            } else if !sideways {
                Movement::Waiting { points, up_down }
            } else if plays {
                Movement::Edge
            } else {
                let touch = drag.next_touch();
                out.push(FingerReport::Hand(HandSample { touch, gone: 0.0, on: true, push: None }, event.when));
                Movement::Hand { touch, gone: 0.0 }
            };
        }

        // To the right is backwards, as in a drag of the waveform.
        let way = -points * WheelMode::FixedCdj.seconds_per_point(1.0);
        match &mut self.movement {
            Movement::Edge => {
                self.total += way * NUDGE;
                out.push(FingerReport::Nudge(self.total, event.when));
            }
            Movement::Hand { touch, gone } => {
                *gone += way;
                out.push(FingerReport::Hand(
                    HandSample { touch: *touch, gone: *gone, on: true, push: None },
                    event.when,
                ));
            }
            Movement::None | Movement::Waiting { .. } | Movement::Ignored => {}
        }
        out
    }

    /// Ends the movement of a mouse wheel that has stopped. The window calls it each time it draws.
    pub fn tick(&mut self, now: Nanos) -> Option<FingerReport> {
        let over = self.last_step?.saturating_add(RUN_NS);
        if now >= over { self.end(over) } else { None }
    }

    /// A drag begins, or the window lost the focus or closes. A hand lets go, and the rest of this movement counts for
    /// nothing.
    pub fn stop(&mut self, when: Nanos) -> Option<FingerReport> {
        if self.movement == Movement::None {
            return None;
        }
        let run = self.last_step;
        let report = self.end(when);
        self.movement = Movement::Ignored;
        self.last_step = run;
        report
    }

    /// The window has a new deck, which has counted nothing yet.
    pub fn new_deck(&mut self) {
        let _ = self.stop(0);
        self.total = 0.0;
    }

    fn end(&mut self, when: Nanos) -> Option<FingerReport> {
        self.last_step = None;
        match std::mem::take(&mut self.movement) {
            Movement::Hand { touch, gone } => {
                Some(FingerReport::Hand(HandSample { touch, gone, on: false, push: None }, when))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FingerPhase::{Begin, Gone, Move, Step};

    const MS: u64 = 1_000_000;

    struct Pad {
        fingers: Fingers,
        drag: WheelDrag,
        now: Nanos,
    }

    impl Pad {
        fn new() -> Pad {
            Pad { fingers: Fingers::new(), drag: WheelDrag::new(), now: 1000 * MS }
        }

        /// One report, 10 ms after the one before it.
        fn send(&mut self, phase: FingerPhase, points: f64, plays: bool) -> Vec<FingerReport> {
            self.swipe(phase, points, 0.0, plays)
        }

        fn swipe(&mut self, phase: FingerPhase, points: f64, up_down: f64, plays: bool) -> Vec<FingerReport> {
            self.now += 10 * MS;
            self.fingers.handle(FingerEvent { phase, points, up_down, when: self.now }, plays, &mut self.drag)
        }

        fn hand(&self, touch: u64, gone: f64, on: bool) -> FingerReport {
            FingerReport::Hand(HandSample { touch, gone, on, push: None }, self.now)
        }
    }

    /// The way of so many points to the left, in seconds.
    fn turn(points: f64) -> f64 {
        points * (1.8 / 400.0)
    }

    fn nudged(reports: &[FingerReport]) -> f64 {
        match reports {
            [FingerReport::Nudge(gone, _)] => *gone,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_phases_of_the_mac() {
        assert_eq!(FingerPhase::from_mac(1, 0), Begin);
        assert_eq!(FingerPhase::from_mac(2, 0), Move);
        assert_eq!(FingerPhase::from_mac(4, 0), Move);
        // Ended, cancelled, and fingers that only rest.
        for phase in [8, 16, 32] {
            assert_eq!(FingerPhase::from_mac(phase, 0), Gone);
        }
        for momentum in [1, 4, 8] {
            assert_eq!(FingerPhase::from_mac(0, momentum), Gone);
        }
        assert_eq!(FingerPhase::from_mac(0, 0), Step);
    }

    #[test]
    fn on_a_playing_deck_the_edge_keeps_one_total() {
        let mut pad = Pad::new();
        assert_eq!(pad.send(Begin, 0.0, true), []);
        // One turn to the left is 1.8 s of a drag, and 5% of that here.
        assert!((nudged(&pad.send(Move, -400.0, true)) - 0.09).abs() < 1e-12);
        assert!(pad.fingers.on_edge());
        assert_eq!(pad.send(Gone, 0.0, true), []);
        assert!(!pad.fingers.on_edge());
        // Momentum.
        assert_eq!(pad.send(Gone, -300.0, true), []);
        // The next movement goes on from there, and to the right is backwards.
        assert!((nudged(&pad.send(Begin, 200.0, true)) - 0.045).abs() < 1e-12);
    }

    #[test]
    fn on_a_paused_deck_they_are_a_hand() {
        let mut pad = Pad::new();
        assert_eq!(pad.send(Begin, 0.0, false), []);
        assert!(!pad.fingers.on_hand());
        assert_eq!(pad.send(Move, -60.0, false), [pad.hand(1, 0.0, true), pad.hand(1, turn(60.0), true)]);
        assert!(pad.fingers.on_hand());
        assert_eq!(pad.send(Move, -40.0, false), [pad.hand(1, turn(100.0), true)]);
        assert_eq!(pad.send(Gone, 0.0, false), [pad.hand(1, turn(100.0), false)]);
        assert_eq!(pad.send(Gone, -50.0, false), []);
        // A new touch begins at 0.
        assert_eq!(pad.send(Begin, 40.0, false), [pad.hand(2, 0.0, true), pad.hand(2, turn(-40.0), true)]);
    }

    #[test]
    fn a_swipe_up_or_down_is_no_touch() {
        for plays in [false, true] {
            let mut pad = Pad::new();
            assert_eq!(pad.swipe(Begin, 0.0, 3.0, plays), []);
            // Fingers never go straight up.
            for sideways in [0.0, 1.0, -2.0] {
                assert_eq!(pad.swipe(Move, sideways, -12.0, plays), []);
            }
            assert!(!pad.fingers.on_hand() && !pad.fingers.on_edge());
            assert_eq!(pad.swipe(Gone, 0.0, 0.0, plays), []);
        }
        // Once it goes sideways it is a touch, and then up and down don't matter any more.
        let mut pad = Pad::new();
        assert_eq!(pad.swipe(Begin, 1.0, 5.0, false), []);
        assert_eq!(pad.swipe(Move, -9.0, 5.0, false), []);
        // Nothing of the way is lost: 1 back and 12 forwards.
        assert_eq!(pad.swipe(Move, -3.0, 0.0, false), [pad.hand(1, 0.0, true), pad.hand(1, turn(11.0), true)]);
        assert_eq!(pad.swipe(Move, -1.0, 20.0, false), [pad.hand(1, turn(12.0), true)]);
        assert_eq!(pad.swipe(Gone, 0.0, 0.0, false), [pad.hand(1, turn(12.0), false)]);
        // Fingers that only tremble are no touch, but one small step of a mouse wheel counts.
        for points in [-1.0, 1.0, -2.0, 0.5, -2.0] {
            assert_eq!(pad.swipe(if points == -1.0 { Begin } else { Move }, points, 0.0, false), []);
        }
        assert_eq!(pad.swipe(Gone, 0.0, 0.0, false), []);
        assert_eq!(pad.swipe(Step, -1.0, 0.0, false).len(), 2);
        assert!(pad.fingers.stop(pad.now).is_some());
        pad.fingers = Fingers::new();
        // After a stop, also a movement that had not gone sideways yet counts for nothing.
        assert_eq!(pad.swipe(Begin, 0.0, 5.0, false), []);
        assert_eq!(pad.fingers.stop(pad.now), None);
        assert_eq!(pad.swipe(Move, -10.0, 0.0, false), []);
    }

    #[test]
    fn a_movement_stays_what_it_was() {
        let mut pad = Pad::new();
        pad.send(Begin, -10.0, true);
        assert!(nudged(&pad.send(Move, -10.0, false)) > 0.0);
        pad.send(Gone, 0.0, false);
        pad.send(Begin, -5.0, false);
        assert_eq!(pad.send(Move, -5.0, true), [pad.hand(1, turn(10.0), true)]);
        assert_eq!(pad.send(Gone, 0.0, true), [pad.hand(1, turn(10.0), false)]);
    }

    #[test]
    fn a_drag_goes_first() {
        let mut pad = Pad::new();
        pad.drag.start(0.0, 800.0, WheelMode::Waveform);
        assert_eq!(pad.send(Begin, 0.0, true), []);
        pad.drag.release();
        // It began under the drag, so its rest counts for nothing either.
        assert_eq!(pad.send(Move, -10.0, true), []);
        assert_eq!(pad.send(Gone, 0.0, true), []);

        // A drag that begins lets go of the fingers, and its touch has a higher number.
        pad.send(Begin, -10.0, false);
        assert_eq!(pad.fingers.stop(pad.now), Some(pad.hand(2, turn(10.0), false)));
        assert_eq!(pad.drag.start(0.0, 800.0, WheelMode::Waveform).touch, 3);
        assert_eq!(pad.send(Move, -10.0, false), []);
        pad.drag.release();
        assert_eq!(pad.send(Move, -10.0, false), []);
        assert_eq!(pad.send(Begin, -10.0, false).len(), 2);
    }

    #[test]
    fn the_steps_of_a_mouse_wheel_are_one_movement_until_a_pause() {
        let mut pad = Pad::new();
        assert_eq!(pad.send(Step, 0.0, false), []);
        assert_eq!(pad.send(Step, -10.0, false).len(), 2);
        // The deck plays by now, but the wheel has not stopped.
        assert_eq!(pad.send(Step, -10.0, true), [pad.hand(1, turn(20.0), true)]);
        assert_eq!(pad.fingers.tick(pad.now + RUN_NS - 1), None);
        let last = pad.now;
        let release = HandSample { touch: 1, gone: turn(20.0), on: false, push: None };
        assert_eq!(pad.fingers.tick(last + 2 * RUN_NS), Some(FingerReport::Hand(release, last + RUN_NS)));
        assert_eq!(pad.fingers.tick(last + 3 * RUN_NS), None);

        // Without a picture in between, the next step ends the movement before it.
        pad.send(Step, -10.0, false);
        pad.now += RUN_NS;
        let reports = pad.send(Step, -10.0, true);
        assert!(matches!(reports[..], [FingerReport::Hand(HandSample { on: false, .. }, _), FingerReport::Nudge(..)]));
    }

    #[test]
    fn after_a_stop_nothing_moves_until_the_next_movement() {
        let mut pad = Pad::new();
        assert_eq!(pad.fingers.stop(pad.now), None);
        pad.send(Begin, -10.0, true);
        assert_eq!(pad.fingers.stop(pad.now), None);
        assert_eq!(pad.send(Move, -10.0, true), []);
        pad.send(Gone, 0.0, true);
        assert!((nudged(&pad.send(Begin, -10.0, true)) - turn(20.0) * NUDGE).abs() < 1e-12);

        // The same with a mouse wheel, that only stops by a pause.
        pad.send(Gone, 0.0, true);
        pad.send(Step, -10.0, true);
        pad.fingers.stop(pad.now);
        assert_eq!(pad.send(Step, -10.0, true), []);
        pad.now += RUN_NS;
        assert_eq!(pad.send(Step, -10.0, true).len(), 1);

        // A new deck counts from 0.
        pad.fingers.new_deck();
        pad.now += RUN_NS;
        assert!((nudged(&pad.send(Step, -10.0, true)) - turn(10.0) * NUDGE).abs() < 1e-12);
        assert_eq!(pad.send(Step, f64::NAN, true), []);
    }
}
