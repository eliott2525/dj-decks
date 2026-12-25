//! The drawn controls around the screen in a window.
mod common;
use common::*;
use deck_controls::{Act, Button};
use deck_core::{Loop, State};
use deck_look::{Finger, Input, Scene, theme};
use deck_paint::{Area, HIGH, Paint, WIDE};
use deck_play_view::{BELOW, Body, Do, OVER};

fn drawn(scene: &Scene) -> Paint {
    let mut paint = Paint::new(WIDE, OVER + HIGH + BELOW, 1.0);
    paint.begin();
    Body::new().draw(scene, &mut paint);
    paint
}

fn place(paint: &Paint, words: &str) -> Area {
    paint.said().iter().find(|s| s.text == words).unwrap_or_else(|| panic!("no {words}")).at
}

fn click(body: &mut Body, scene: &Scene, (x, y): (f32, f32)) -> Vec<Do> {
    let mut all = body.mouse(scene, Finger::Down, x, y);
    all.extend(body.mouse(scene, Finger::Up, x, y));
    all
}

#[test]
fn every_word_is_inside_its_row_and_none_lies_on_another() {
    let paint = drawn(&at(&track(), 100.0));
    let all: Vec<Area> = paint.said().iter().map(|s| s.at).collect();
    for (i, a) in all.iter().enumerate() {
        assert!(a.x >= 0.0 && a.right() <= WIDE, "{:?}", paint.said()[i]);
        assert!(a.bottom() <= OVER || a.y >= OVER + HIGH && a.bottom() <= OVER + HIGH + BELOW, "{:?}", paint.said()[i]);
        for b in &all[..i] {
            let apart =
                a.x >= b.right() - 0.5 || b.x >= a.right() - 0.5 || a.y >= b.bottom() - 4.0 || b.y >= a.bottom() - 4.0;
            assert!(apart, "{a:?} {b:?}");
        }
    }
}

#[test]
fn each_button_goes_down_and_up() {
    let scene = at(&track(), 100.0);
    let paint = drawn(&scene);
    let mut body = Body::new();
    for (words, button) in [
        ("Cue", Button::Cue),
        ("Play", Button::Play),
        ("Loop in", Button::LoopIn),
        ("Loop out / Exit", Button::LoopOut),
        ("4 beat  ½×", Button::Four),
        ("8 beat  2×", Button::Eight),
        ("←", Button::JumpBack),
        ("→", Button::JumpAhead),
    ] {
        let done = click(&mut body, &scene, place(&paint, words).middle());
        assert_eq!(done, [Do::Sound(Act::Down(button)), Do::Sound(Act::Up(button))], "{words}");
    }
    for (words, button) in [("Browse", Button::Browse), ("Search", Button::Search)] {
        let done = click(&mut body, &scene, place(&paint, words).middle());
        assert_eq!(done, [true, false].map(|down| Do::Screen(Input::Button(button, down))));
    }
    assert_eq!(click(&mut body, &scene, (3.0, 900.0)), []);
}

#[test]
fn the_middle_of_the_wheel_scratches_and_the_edge_pushes() {
    let scene = at(&track(), 100.0);
    let (x, _) = place(&drawn(&scene), "Wheel").middle();
    let y = OVER + HIGH + BELOW / 2.0;
    let mut body = Body::new();
    // Half a turn with the clock, in eight steps, from the right side of the wheel.
    let spot = |out: f32, i: i32| {
        let angle = i as f32 / 8.0 * std::f32::consts::PI;
        (x + out * angle.cos(), y + out * angle.sin())
    };
    let mut round = |out: f32, finger: Finger, i: i32| {
        let (x, y) = spot(out, i);
        body.mouse(&scene, finger, x, y)
    };
    assert_eq!(round(30.0, Finger::Down, 0), [Do::Hand { gone: 0.0, first: true, on: true }]);
    let mut last = 0.0;
    for i in 1..=8 {
        let [Do::Hand { gone, first: false, on: true }] = round(30.0, Finger::Move, i)[..] else { panic!() };
        assert!(gone > last);
        last = gone;
    }
    assert!((last - 0.9).abs() < 1e-3, "half a turn is 0.9 seconds: {last}");
    let end = round(30.0, Finger::Cancel, 8);
    assert!(matches!(end[..], [Do::Hand { first: false, on: false, .. }]), "{end:?}");

    assert_eq!(round(60.0, Finger::Down, 0), []);
    let pushed: f64 =
        (1..=8).map(|i| if let [Do::Nudge(gone)] = round(60.0, Finger::Move, i)[..] { gone } else { panic!() }).sum();
    assert!((pushed - 0.045).abs() < 1e-4, "{pushed}");
    assert_eq!(round(60.0, Finger::Up, 8), []);

    let [Do::Nudge(gone)] = body.scroll(&scene, x, y, 70.0)[..] else { panic!() };
    assert!(gone > 0.0);
}

#[test]
fn the_knob_is_pushed_dragged_and_scrolled() {
    let scene = at(&track(), 100.0);
    let word = place(&drawn(&scene), "Zoom, browse").middle();
    let knob = (word.0, word.1 - 50.0);
    let mut body = Body::new();
    let push = |down| Do::Screen(Input::Button(Button::Knob, down));
    assert_eq!(click(&mut body, &scene, knob), [push(true), push(false)]);
    body.mouse(&scene, Finger::Down, knob.0, knob.1);
    // Up is clockwise.
    let done = body.mouse(&scene, Finger::Move, knob.0, knob.1 - 23.0);
    assert!(matches!(done[..], [Do::Screen(Input::Turn { steps: 2, .. })]), "{done:?}");
    assert_eq!(body.mouse(&scene, Finger::Up, knob.0, knob.1 - 23.0), [push(false)]);
    // A scroll over the lists turns it. Less than a step waits for more.
    assert_eq!(body.scroll(&scene, 600.0, 400.0, 20.0), []);
    let done = body.scroll(&scene, 600.0, 400.0, 20.0);
    assert!(matches!(done[..], [Do::Screen(Input::Turn { steps: 1, .. })]), "{done:?}");
    assert_eq!(body.scroll(&scene, 600.0, 400.0, f32::NAN), []);
}

#[test]
fn a_fast_hand_has_a_high_rate_and_a_slow_one_has_none() {
    let mut scene = at(&track(), 100.0);
    let mut body = Body::new();
    let mut rate = 0.0;
    for _ in 0..30 {
        scene.now += 20_000_000;
        let [Do::Screen(Input::Turn { rate: now, .. })] = body.scroll(&scene, 600.0, 400.0, 26.5)[..] else { panic!() };
        rate = now;
    }
    assert!((45.0..56.0).contains(&rate), "{rate}");
    scene.now += 400_000_000;
    let done = body.scroll(&scene, 600.0, 400.0, 26.5);
    assert!(matches!(done[..], [Do::Screen(Input::Turn { rate: 0.0, .. })]), "{done:?}");
}

#[test]
fn the_slider_goes_from_minus_to_plus_ten_percent() {
    let scene = at(&track(), 100.0);
    let word = place(&drawn(&scene), "Tempo 0.0%").middle();
    let mut body = Body::new();
    let at = |x: f32| (word.0 + x, word.1 + 30.0);
    assert_eq!(click(&mut body, &scene, at(0.0))[0], Do::Sound(Act::Tempo(0.0)));
    body.mouse(&scene, Finger::Down, at(0.0).0, at(0.0).1);
    assert_eq!(body.mouse(&scene, Finger::Move, 9999.0, 0.0), [Do::Sound(Act::Tempo(0.1))]);
    assert_eq!(body.mouse(&scene, Finger::Move, -9999.0, 0.0), [Do::Sound(Act::Tempo(-0.1))]);
}

#[test]
fn a_button_that_the_window_takes_away_comes_up() {
    let scene = at(&track(), 100.0);
    let mut body = Body::new();
    let (x, y) = place(&drawn(&scene), "Cue").middle();
    body.mouse(&scene, Finger::Down, x, y);
    assert_eq!(body.mouse(&scene, Finger::Cancel, x, y), [Do::Sound(Act::Up(Button::Cue))]);
    assert_eq!(body.mouse(&scene, Finger::Up, x, y), []);
}

/// Whether this colour is anywhere on the left half or the right half of the row below.
fn has(scene: &Scene, colour: deck_paint::Colour) -> bool {
    let mut paint = drawn(scene);
    paint.finish();
    paint.pixels().as_chunks::<4>().0.iter().any(|p| p[..3] == [colour.r, colour.g, colour.b])
}

#[test]
fn the_lamps_say_what_is_on() {
    let mut scene = at(&track(), 100.0);
    // Away from the cue point both blink, and at it only Play does.
    for (now, on) in [(4_800_000_000, true), (5_200_000_000, false), (5_600_000_000, true)] {
        scene.now = now;
        scene.deck.status.cue = 0;
        assert_eq!((has(&scene, theme::GO), has(&scene, theme::CUE), has(&scene, theme::LOOP)), (on, on, false));
        scene.deck.status.cue = scene.deck.place as u64;
        assert_eq!((has(&scene, theme::GO), has(&scene, theme::CUE)), (on, true));
    }
    let empty = Scene { deck: deck_look::Deck::default(), ..scene.clone() };
    assert!(!has(&empty, theme::GO) && !has(&empty, theme::CUE));
    scene.deck.state = State::Playing;
    assert!(has(&scene, theme::GO) && !has(&scene, theme::CUE));
    scene.deck.status.looping = Some(Loop { start: 0, length: 1000.0 });
    assert!(has(&scene, theme::LOOP));
}
