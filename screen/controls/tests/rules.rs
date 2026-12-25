//! The rules C1 to C10 of `screen/SPEC.md`: which presses the deck is told.
use deck_controls::{Act, Button, Controls};
use deck_core::{Beats, Loop, Press, State, Status};

const MS: u64 = 1_000_000;

fn told(presses: Vec<Press>) -> String {
    let words: Vec<String> = presses.iter().map(|p| format!("{p:?}")).collect();
    words.join(" ")
}

fn playing() -> Status {
    Status { state: State::Playing, track: 1, position: 1000.0, ..Status::default() }
}

fn looping(beats: Option<f64>) -> Status {
    Status { looping: Some(Loop { start: 0, length: 1000.0 }), loop_beats: beats, ..playing() }
}

fn down(controls: &mut Controls, button: Button, now: u64, status: &Status) -> String {
    told(controls.act(Act::Down(button), now, status, true))
}

#[test]
fn c1_some_buttons_go_as_they_are() {
    let mut c = Controls::default();
    for (act, press) in [
        (Act::Down(Button::Play), "Play"),
        (Act::Up(Button::Play), ""),
        (Act::Down(Button::Cue), "CueDown"),
        (Act::Up(Button::Cue), "CueUp"),
        (Act::Down(Button::LoopIn), "LoopIn"),
        (Act::Up(Button::LoopIn), ""),
    ] {
        for beats in [true, false] {
            assert_eq!(told(c.act(act, 0, &playing(), beats)), press);
        }
    }
    for button in Button::ALL.into_iter().filter(|b| !b.is_sound()) {
        assert_eq!(down(&mut c, button, 0, &playing()), "");
    }
}

#[test]
fn c2_a_switch_goes_to_the_other_state_also_before_the_deck_answers() {
    for (button, name) in [(Button::Quantize, "Quantize"), (Button::KeyLock, "KeyLock"), (Button::Slip, "Slip")] {
        let mut c = Controls::default();
        let off = playing();
        let on = Status { quantize: true, key_lock: true, slip: true, ..off };
        assert_eq!(down(&mut c, button, 0, &off), format!("{name}(true)"));
        assert_eq!(down(&mut c, button, 5 * MS, &off), format!("{name}(false)"));
        assert_eq!(down(&mut c, button, 300 * MS, &off), format!("{name}(true)"));
        // Later, what the deck says counts.
        assert_eq!(down(&mut c, button, 800 * MS, &off), format!("{name}(true)"));
        assert_eq!(down(&mut c, button, 2000 * MS, &on), format!("{name}(false)"));
    }
}

#[test]
fn c3_loop_out_makes_a_loop_and_leaves_it() {
    let mut c = Controls::default();
    let marked = Status { mark: Some(500), ..playing() };
    assert_eq!(down(&mut c, Button::LoopOut, 0, &marked), "LoopOut");
    // It bounces, before and after the deck has answered.
    assert_eq!(down(&mut c, Button::LoopOut, 3 * MS, &marked), "LoopOut");
    assert_eq!(down(&mut c, Button::LoopOut, 40 * MS, &looping(Some(4.0))), "");
    assert_eq!(down(&mut c, Button::LoopOut, 499 * MS, &looping(Some(4.0))), "");
    assert_eq!(down(&mut c, Button::LoopOut, 504 * MS, &looping(Some(4.0))), "LoopExit");
    // A loop that another button made can be left at once.
    let mut c = Controls::default();
    assert_eq!(down(&mut c, Button::Four, 0, &playing()), "LoopBeats(4.0)");
    assert_eq!(down(&mut c, Button::LoopOut, 50 * MS, &looping(Some(4.0))), "LoopExit");
}

#[test]
fn c4_four_and_eight_start_a_loop_and_change_its_size() {
    let mut c = Controls::default();
    assert_eq!(down(&mut c, Button::Four, 0, &playing()), "LoopBeats(4.0)");
    assert_eq!(down(&mut c, Button::Eight, 0, &playing()), "LoopBeats(8.0)");
    for (beats, half, double) in [
        (Some(4.0), "LoopHalve", "LoopDouble"),
        (Some(1.0 / 32.0), "", "LoopDouble"),
        (Some(1.0 / 16.0), "LoopHalve", "LoopDouble"),
        (Some(64.0), "LoopHalve", ""),
        (Some(33.0), "LoopHalve", ""),
        (Some(0.05), "", "LoopDouble"),
        (None, "LoopHalve", "LoopDouble"),
    ] {
        assert_eq!(down(&mut c, Button::Four, 0, &looping(beats)), half, "{beats:?}");
        assert_eq!(down(&mut c, Button::Eight, 0, &looping(beats)), double, "{beats:?}");
    }
}

#[test]
fn c5_a_key_of_the_row_gives_that_size() {
    let mut c = Controls::default();
    let mut size = |size: f64, status: &Status| told(c.act(Act::LoopSize(size), 0, status, true));
    assert_eq!(size(2.0, &playing()), "LoopBeats(2.0)");
    assert_eq!(size(4.0, &looping(Some(4.0))), "LoopExit");
    assert_eq!(size(1.0, &looping(Some(4.0))), "LoopHalve LoopHalve");
    assert_eq!(size(16.0, &looping(Some(0.25))), ["LoopDouble"; 6].join(" "));
    assert_eq!(size(4.0, &looping(Some(3.0))), "LoopExit LoopBeats(4.0)");
    assert_eq!(size(4.0, &looping(None)), "LoopExit LoopBeats(4.0)");
    for wrong in [f64::NAN, f64::INFINITY, 0.0, -4.0, 1000.0] {
        assert_eq!(size(wrong, &playing()), "");
        assert_eq!(size(wrong, &looping(Some(4.0))), "");
    }
}

#[test]
fn c6_the_jump_buttons_jump_as_far_as_the_last_key() {
    let mut c = Controls::default();
    assert_eq!(c.jump(), 4.0);
    assert_eq!(down(&mut c, Button::JumpBack, 0, &playing()), "Jump(-4.0)");
    assert_eq!(told(c.act(Act::Jump(-16.0), 0, &playing(), true)), "Jump(-16.0)");
    assert_eq!(c.jump(), 16.0);
    assert_eq!(down(&mut c, Button::JumpAhead, 0, &playing()), "Jump(16.0)");
    assert_eq!(told(c.act(Act::Jump(f64::NAN), 0, &playing(), true)), "");
    assert_eq!(c.jump(), 16.0);
}

#[test]
fn c7_the_last_push_counts() {
    let mut c = Controls::default();
    let mut go = |act| told(c.act(act, 0, &playing(), false));
    assert_eq!(go(Act::Down(Button::PushBack)), "Bend(-0.02)");
    assert_eq!(go(Act::Down(Button::PushOn)), "Bend(0.02)");
    assert_eq!(go(Act::Up(Button::PushOn)), "Bend(-0.02)");
    assert_eq!(go(Act::Down(Button::PushOn)), "Bend(0.02)");
    // The one that doesn't count comes up.
    assert_eq!(go(Act::Up(Button::PushBack)), "");
    assert_eq!(go(Act::Up(Button::PushOn)), "Bend(0.0)");
    // A release without a press.
    assert_eq!(go(Act::Up(Button::PushOn)), "");
}

#[test]
fn c8_the_tempo_stays_inside_and_lands_on_tenths() {
    let mut c = Controls::default();
    let mut go = |act| told(c.act(act, 0, &playing(), false));
    assert_eq!(go(Act::Tempo(0.5)), "Tempo(0.16)");
    assert_eq!(go(Act::TempoBy(0.01)), "Tempo(0.16)");
    assert_eq!(go(Act::Tempo(-9.0)), "Tempo(-0.16)");
    assert_eq!(go(Act::Tempo(0.01234)), "Tempo(0.01234)");
    assert_eq!(go(Act::TempoBy(0.001)), "Tempo(0.013)");
    assert_eq!(go(Act::TempoBy(-0.01)), "Tempo(0.003)");
    assert_eq!(go(Act::TempoBy(-0.003)), "Tempo(0.0)");
    assert_eq!(go(Act::Tempo(f64::NAN)), "");
    assert_eq!(go(Act::TempoBy(f64::NAN)), "");
    assert_eq!(go(Act::Tempo(-0.0)), "Tempo(0.0)");
    // It counts from where it was put, not from what the deck says.
    let behind = Status { tempo: -0.1, ..playing() };
    assert_eq!(told(c.act(Act::TempoBy(0.001), 0, &behind, true)), "Tempo(0.001)");
    assert_eq!(c.tempo(), 0.001);
}

#[test]
fn c9_a_loop_in_that_waits_too_long_is_forgotten() {
    let beats = Beats::new((0..200).map(|i| f64::from(i) * 100.0));
    let mut c = Controls::default();
    let at = |beat: f64| Status { mark: Some(1000), position: 1000.0 + beat * 100.0, ..playing() };
    let mut tick = |now: u64, status: Status, beats: Option<&Beats>| told(c.tick(now * MS, &status, beats));
    assert_eq!(tick(0, at(64.0), Some(&beats)), "");
    assert_eq!(tick(100, at(66.0), None), "");
    assert_eq!(tick(200, at(66.0), Some(&beats)), "LoopExit");
    // The deck hasn't answered yet.
    assert_eq!(tick(300, at(66.1), Some(&beats)), "");
    assert_eq!(tick(1100, at(67.0), Some(&beats)), "");
    assert_eq!(tick(1200, at(67.0), Some(&beats)), "LoopExit");
    assert_eq!(tick(9000, Status { mark: None, ..at(70.0) }, Some(&beats)), "");
    assert_eq!(tick(9000, Status { mark: None, ..looping(Some(128.0)) }, Some(&beats)), "");
}

#[test]
fn c10_without_beats_some_buttons_do_nothing() {
    let mut c = Controls::default();
    for act in [
        Act::Down(Button::Four),
        Act::Down(Button::Eight),
        Act::Down(Button::JumpBack),
        Act::Down(Button::JumpAhead),
        Act::LoopSize(4.0),
        Act::Jump(16.0),
    ] {
        assert_eq!(told(c.act(act, 0, &playing(), false)), "", "{act:?}");
    }
    assert_eq!(c.jump(), 4.0);
    assert_eq!(told(c.act(Act::LoopSize(4.0), 0, &looping(None), false)), "");
    assert_eq!(told(c.act(Act::Down(Button::Four), 0, &looping(None), false)), "LoopHalve");
}
