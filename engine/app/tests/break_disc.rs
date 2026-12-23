//! An attack on how the window measures a push (rule 70a of `engine/SPEC.md`), with the paths of a real finger.

use deck_app::buttons::WheelMode;
use deck_app::helpers::{PointerMoveKind, WheelDrag, WheelPointerEvent};

const MS: f64 = 1e6;

/// The speed of the push after a drag on a waveform of 800 points that shows 8 s. `speed` is the speed of the finger at each
/// moment, in normal speeds. It leaves after `leaves` ms. The trackpad reports each `every` ms, the first time after
/// `first` ms, whole points, and only when the finger has moved.
fn push(speed: impl Fn(f64) -> f64, leaves: f64, every: f64, first: f64) -> f64 {
    let mut drag = WheelDrag::new();
    drag.handle_event(WheelPointerEvent::Down { x: 400.0, width: 800.0, mode: WheelMode::Waveform, when: 0 });
    let (mut gone, mut shown, mut next) = (0.0, 0.0, first);
    for step in 1..=(leaves * 10.0) as u64 {
        let ms = step as f64 / 10.0;
        gone += speed(ms) * 0.0001;
        if ms >= next {
            next += every;
            let points = f64::round(gone * 100.0);
            if points != shown {
                shown = points;
                let when = (ms * MS) as u64;
                drag.handle_event(WheelPointerEvent::Moved {
                    x: 400.0 - points,
                    kind: PointerMoveKind::DragOrMove,
                    when,
                });
            }
        }
    }
    let up = WheelPointerEvent::Up { x: None, when: (leaves * MS) as u64 };
    drag.handle_event(up).unwrap().0.push.unwrap().speed
}

/// The lowest and the highest speed, for trackpads that report each 8 ms and each 16.7 ms, from any moment on.
fn pushes(speed: impl Fn(f64) -> f64, leaves: f64) -> (f64, f64) {
    let all = [8.0, 16.7].into_iter().flat_map(|every| (0..8).map(move |i| (every, every * f64::from(i) / 8.0)));
    all.map(|(every, first)| push(&speed, leaves, every, first))
        .fold((f64::MAX, f64::MIN), |(low, high), speed| (low.min(speed), high.max(speed)))
}

/// Rule 70a: the disc goes on as the hand left it. A finger that turns round in 12 ms and leaves 15 ms later goes backwards
/// at the end, so the disc must not turn forwards. The push counts from 1.5 on.
#[test]
fn a_finger_that_has_just_turned_round_does_not_push_the_other_way() {
    for fast in [6.0, 10.0] {
        let speed = |ms: f64| fast * f64::clamp((206.0 - ms) / 6.0, -1.0, 1.0);
        let (_, high) = pushes(speed, 212.0 + 15.0);
        assert!(high < 1.5, "the finger leaves at {} times, and the disc turns at {high:.1}", -fast);
    }
}

/// Rule 70a: a hand that stands still pushes nothing. This finger brings the track to its place in 40 ms, stands there for
/// 10 ms and leaves.
#[test]
fn a_finger_that_has_stopped_does_not_push() {
    for fast in [3.0, 6.0, 10.0] {
        let speed = |ms: f64| fast * f64::clamp((240.0 - ms) / 40.0, 0.0, 1.0);
        let (_, high) = pushes(speed, 250.0);
        assert!(high < 1.5, "the finger stands after a drag at {fast}, and the disc turns at {high:.1}");
    }
}
