//! What the keys, the knob and the words of the waveform screen do (rules W9 to W15, D2, D3, D11 and N).
mod common;
use common::*;
use deck_catalogue::{Key, Source, SourceKind};
use deck_controls::{Act, Button};
use deck_core::State;
use deck_look::{Finger, Input, Open, Other, Scene, Wish, theme};

fn turn(steps: i32) -> Input {
    Input::Turn { steps, rate: 0.0 }
}

fn sounds(h: &mut Hands) -> Vec<Act> {
    let acts = h.wishes.iter().filter_map(|w| if let Wish::Sound(act) = w { Some(*act) } else { None }).collect();
    h.wishes.clear();
    acts
}

#[test]
fn the_knob_goes_through_ten_widths_and_begins_at_33() {
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    let mut widths = vec![h.seen().width];
    for _ in 0..12 {
        h.input(&scene, turn(1));
        widths.push(h.seen().width);
    }
    assert_eq!(widths, [33.0, 24.0, 16.0, 12.0, 8.0, 6.0, 4.0, 3.0, 2.0, 2.0, 2.0, 2.0, 2.0]);
    h.input(&scene, turn(-100));
    assert_eq!(h.seen().width, 48.0);
}

#[test]
fn one_row_is_open_at_a_time_and_the_same_key_back_and_another_track_close_it() {
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    h.touch(&scene, "loop");
    assert_eq!(h.seen().open, Open::Loops);
    assert!(h.says("1/4") && h.says("32"));
    h.touch(&scene, "jump");
    assert_eq!(h.seen().open, Open::Jumps);
    assert!(!h.says("1/4"));
    h.touch(&scene, "jump");
    assert_eq!(h.seen().open, Open::Nothing);
    h.touch(&scene, "Beat jump");
    assert_eq!(h.seen().open, Open::Jumps);
    h.input(&scene, Input::Button(Button::Back, true));
    assert_eq!(h.seen().open, Open::Nothing);
    h.touch(&scene, "loop");
    h.draw(&with(&scene, |on| on.load = 2));
    assert_eq!(h.seen().open, Open::Nothing);
}

#[test]
fn the_keys_ask_for_the_sound_when_the_finger_comes_down() {
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    h.touch(&scene, "loop");
    let (x, y) = h.find("1/4").unwrap().at.middle();
    h.input(&scene, Input::Touch(Finger::Down, x, y));
    assert_eq!(sounds(&mut h), [Act::LoopSize(0.25)]);
    h.input(&scene, Input::Touch(Finger::Up, x, y));
    assert_eq!(sounds(&mut h), []);
    h.touch(&scene, "jump");
    // Not the number under the waveform.
    let row = |h: &Hands, words: &str| {
        let all = h.paint.said().iter().filter(|s| s.text == words && s.style.size == 30.0);
        all.map(|s| s.at.middle()).next().unwrap()
    };
    let (x, y) = row(&h, "16");
    h.finger(&scene, x - 90.0, y);
    h.finger(&scene, x + 90.0, y);
    // The number between them does nothing.
    h.finger(&scene, x, y);
    assert_eq!(sounds(&mut h), [Act::Jump(-16.0), Act::Jump(16.0)]);
    for (words, button) in [("Slip", Button::Slip), ("Quantize", Button::Quantize), ("MT", Button::KeyLock)] {
        h.touch(&scene, words);
        assert_eq!(sounds(&mut h), [Act::Down(button), Act::Up(button)]);
    }
}

#[test]
fn without_beats_both_rows_and_grid_are_faint_and_do_nothing() {
    let (mut h, scene) = (Hands::new(), with(&at(&track(), 100.0), |on| on.bars = None));
    for (row, key) in [("loop", "1/4"), ("jump", "16")] {
        h.touch(&scene, row);
        assert_eq!(h.find(key).unwrap().style.colour, theme::FAINT);
        let (x, y) = h.find(key).unwrap().at.middle();
        h.finger(&scene, x, y);
        h.finger(&scene, x + 90.0, y);
    }
    hold(&mut h, &scene);
    assert_eq!(h.find("Reset").unwrap().style.colour, theme::FAINT);
    h.input(&scene, turn(1));
    h.touch(&scene, "Reset");
    assert_eq!((h.wishes.len(), h.seen().first, h.seen().width), (0, None, 33.0));
}

/// The knob is held for 600 ms.
fn hold(h: &mut Hands, scene: &Scene) {
    h.input(scene, Input::Button(Button::Knob, true));
    let mut later = scene.clone();
    later.now += 590_000_000;
    h.draw(&later);
    let before = h.seen().open;
    later.now += 20_000_000;
    h.draw(&later);
    assert_ne!(h.seen().open, before);
    h.input(&later, Input::Button(Button::Knob, false));
}

#[test]
fn a_held_knob_opens_grid_and_closes_it_and_there_the_knob_moves_the_red_marks() {
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    h.draw(&scene);
    assert_eq!(h.seen().first, Some(0));
    hold(&mut h, &scene);
    assert_eq!(h.seen().open, Open::Grid);
    h.input(&scene, turn(1));
    assert_eq!(h.seen().first, Some(1));
    h.input(&scene, turn(-2));
    assert_eq!((h.seen().first, h.seen().width), (Some(3), 33.0));
    h.touch(&scene, "Reset");
    assert_eq!(h.seen().first, Some(0));
    h.input(&scene, turn(1));
    hold(&mut h, &scene);
    assert_eq!((h.seen().open, h.seen().first), (Open::Nothing, Some(1)));
    // A short push, and a push while it turns, are no hold.
    h.input(&scene, Input::Button(Button::Knob, true));
    h.input(&scene, turn(1));
    let mut later = scene.clone();
    later.now += 5_000_000_000;
    h.draw(&later);
    assert_eq!(h.seen().open, Open::Nothing);
    // Another track, also the same song again, has its own bars.
    h.draw(&with(&scene, |on| on.load = 2));
    assert_eq!(h.seen().first, Some(0));
}

#[test]
fn when_nobody_knows_the_bars_the_first_turn_marks_the_beat_nearest_to_now() {
    // Beat 201 is at 100.5 seconds.
    let scene = with(&at(&track(), 100.6), |on| on.bars.as_mut().unwrap().first = None);
    let mut h = Hands::new();
    hold(&mut h, &scene);
    assert_eq!(h.seen().first, None);
    h.input(&scene, turn(-1));
    assert_eq!(h.seen().first, Some(1));
    h.input(&scene, turn(-1));
    assert_eq!(h.seen().first, Some(0));
    h.touch(&scene, "Reset");
    assert_eq!(h.seen().first, None);
}

#[test]
fn a_touch_on_the_track_opens_the_details_and_another_screen_closes_them() {
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    h.draw(&scene);
    h.finger(&scene, 700.0, 45.0);
    h.draw(&scene);
    assert_eq!(h.seen().open, Open::Details);
    assert!(h.says("Album") && h.says("Somebody"));
    h.play.leave();
    assert_eq!(h.seen().open, Open::Nothing);
    // A row of keys is still open when you come back.
    h.touch(&scene, "loop");
    h.play.leave();
    assert_eq!(h.seen().open, Open::Loops);
}

#[test]
fn the_time_is_what_is_left_at_this_tempo_and_a_touch_shows_what_has_passed() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.25));
    h.draw(&scene);
    assert!(h.says("02:19") && h.says(".750") && h.says("Remain"));
    scene.deck.status.tempo = 0.1;
    h.touch(&scene, "Remain");
    assert!(h.says("Time") && h.says("01:31") && h.says("+10.00%") && h.says("±10"), "{:?}", h.paint.said());
    scene.deck.status.tempo = -0.12;
    h.draw(&scene);
    assert!(h.says("±16") && h.says("−12.00%"));
}

#[test]
fn the_time_turns_orange_in_the_last_30_seconds_while_the_track_plays() {
    let mut h = Hands::new();
    let mut colour = |seconds: f64, state: State| {
        let mut scene = at(&track(), seconds);
        scene.deck.state = state;
        h.draw(&scene);
        h.paint.said().iter().find(|s| s.style.size == 72.0).unwrap().style.colour
    };
    assert_eq!(colour(209.0, State::Playing), theme::INK);
    assert_eq!(colour(211.0, State::Playing), theme::MASTER);
    assert_eq!(colour(211.0, State::Paused), theme::INK);
}

#[test]
fn without_key_lock_the_key_says_how_far_the_tempo_moved_it() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.0));
    scene.deck.status.tempo = 0.0234;
    h.draw(&scene);
    assert!(!h.says("8A+0.4"));
    scene.deck.status.key_lock = false;
    h.draw(&scene);
    let key = h.find("8A+0.4").unwrap().at;
    assert!(key.right() <= 1280.0 && key.x > 1150.0, "{key:?}");
}

#[test]
fn the_other_player_can_be_the_master_and_a_key_that_goes_well_with_it_is_green() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.0));
    h.draw(&scene);
    assert!(h.says("Master"));
    let other = |master, key| Other { player: 2, beat: 3.5, bpm: 121.0, key: Key::parse(key), playing: true, master };
    let key = |h: &Hands| h.paint.said().iter().rfind(|s| s.text == "8A").unwrap().style.colour;
    for (master, with, colour) in
        [(true, "9A", theme::GO), (true, "3B", theme::INK), (false, "9A", theme::INK), (true, "8B", theme::GO)]
    {
        scene.other = Some(other(master, with));
        h.draw(&scene);
        assert_eq!((h.says("Master"), key(&h)), (!master, colour), "{with}");
        let name = |player: &str| h.find(player).unwrap();
        assert_eq!(name("Player 2").style.colour == theme::MASTER, master);
        assert_eq!(name("Player 1").style.colour == theme::MASTER, !master);
        assert!(name("Player 2").at.y < name("Player 1").at.y);
    }
}

#[test]
fn a_song_that_comes_shows_its_title_and_the_old_track_stays() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.0));
    let new = deck_catalogue::Song { title: "Another".into(), ..Default::default() };
    scene.deck.coming = Some(new.clone());
    h.draw(&scene);
    assert!(h.says("Another") && h.says("Loading") && !h.says("A Name") && h.says("02:20"));
    scene.deck.coming = None;
    scene.deck.refused = Some((new, "This file can’t be played".into()));
    h.draw(&scene);
    assert!(h.says("Another") && h.says("This file can’t be played") && h.says("02:20"));
}

#[test]
fn what_is_wrong_stands_beside_the_word_that_a_song_is_coming() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.0));
    scene.deck.coming = Some(deck_catalogue::Song { title: "Another".into(), ..Default::default() });
    // The longest that there is.
    let words = "Buttons and player don’t have the same version";
    scene.fault = Some(words.into());
    h.draw(&scene);
    let (loading, wrong) = (h.find("Loading").unwrap(), h.find(words).unwrap());
    assert!(loading.at.right() + 20.0 < wrong.at.x && wrong.at.right() < 1006.0, "{loading:?} {wrong:?}");
    assert_eq!(wrong.style.colour, theme::MASTER);
}

#[test]
fn an_empty_deck_says_what_to_do() {
    let stick = |kind| (String::from("X"), kind);
    let none = Scene { now: 1, player: 1, ..Scene::default() };
    let mut h = Hands::new();
    h.draw(&none);
    assert!(h.says("Press Browse and choose a track") && h.says("Player") && h.says("Remain"));
    let (name, kind) = stick(SourceKind::Prepared);
    for (source, words) in [
        (Source::None, "No USB stick"),
        (Source::Reading { name: name.clone(), kind, songs: 12 }, "Reading the stick"),
        (Source::Ready { name: name.clone(), kind }, "No music on this stick"),
        (Source::Ready { name: "Y".into(), kind: SourceKind::Folder }, "No music in this folder"),
        (Source::Gone { name: name.clone(), kind }, "The stick was pulled out"),
        (Source::Silent { name: name.clone(), kind: SourceKind::Player(1) }, "Player 1 doesn’t answer"),
        (Source::Gone { name: name.clone(), kind: SourceKind::Player(1) }, "No stick in player 1"),
        (Source::Unreadable { name, kind, why: "Because".into() }, "This stick can’t be read"),
    ] {
        let reading = matches!(source, Source::Reading { .. });
        let broken = matches!(source, Source::Unreadable { .. });
        h.source(source, 0);
        h.draw(&none);
        assert!(h.says(words), "{words}");
        assert_eq!((h.says("12 songs"), h.says("Because")), (reading, broken));
        assert!(!h.says("Open a folder of music"));
    }
    // Without a sound card, that stands above it (N11).
    assert!(!h.says("No sound card"));
    let silent = Scene { silent: true, ..none.clone() };
    h.draw(&silent);
    assert!(h.says("No sound card") && h.says("This stick can’t be read") && h.says("Because"));
    // In a window, the owner can open a folder, with the key and with the tile.
    let window = Scene { can_open: true, ..none.clone() };
    h.touch(&window, "Open a folder of music");
    h.finger(&window, 45.0, 45.0);
    assert_eq!(h.wishes, [Wish::Open, Wish::Open]);
    h.wishes.clear();
    h.draw(&none);
    h.finger(&none, 45.0, 45.0);
    assert_eq!(h.wishes, []);
}

#[test]
fn what_nobody_knows_is_a_dash_and_a_long_name_pushes_nothing_away() {
    let scene = with(&at(&track(), 100.0), |on| {
        on.song.bpm = None;
        on.song.key = None;
        on.song.title = "Long ".repeat(60);
    });
    let mut h = Hands::new();
    h.draw(&scene);
    // At the top, and in the boxes for the BPM and the key.
    assert_eq!(h.paint.said().iter().filter(|s| s.text == "–").count(), 4);
    let title = h.paint.said().iter().find(|s| s.text.starts_with("Long")).unwrap();
    assert!(title.text.ends_with('…') && title.at.right() <= 1007.0, "{title:?}");
}

#[test]
fn nothing_that_belongs_to_a_beat_or_a_first_beat_is_said() {
    let mut h = Hands::new();
    let scene = with(&at(&track(), 100.0), |on| on.bars.as_mut().unwrap().first = None);
    hold(&mut h, &scene);
    for said in h.paint.said() {
        let text = said.text.to_lowercase();
        assert!(!text.contains("first") && !text.contains("sure") && !text.contains("check") && !text.contains('?'));
    }
}

#[test]
fn a_finger_on_the_whole_track_goes_there_only_on_a_deck_that_stands_still() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 100.0));
    h.draw(&scene);
    for (x, part) in [(128.0, 0.0), (639.0, 0.5), (1150.0, 1.0)] {
        h.input(&scene, Input::Touch(Finger::Down, x, 650.0));
        assert_eq!(sounds(&mut h), [Act::Place(part)]);
    }
    // It slides, and past the end it stays at the end.
    h.input(&scene, Input::Touch(Finger::Move, 383.5, 300.0));
    h.input(&scene, Input::Touch(Finger::Move, 1279.0, 650.0));
    h.input(&scene, Input::Touch(Finger::Up, 1279.0, 650.0));
    h.input(&scene, Input::Touch(Finger::Move, 383.5, 650.0));
    assert_eq!(sounds(&mut h), [Act::Place(0.25), Act::Place(1.0)]);
    // The time above it has its own key.
    h.finger(&scene, 540.0, 592.0);
    assert!(sounds(&mut h).is_empty());
    // Another track lands under the finger that slides.
    h.input(&scene, Input::Touch(Finger::Down, 639.0, 650.0));
    scene = with(&scene, |on| on.load += 1);
    h.input(&scene, Input::Touch(Finger::Move, 300.0, 650.0));
    assert_eq!(sounds(&mut h), [Act::Place(0.5)]);
    scene.deck.state = State::Playing;
    h.finger(&scene, 639.0, 650.0);
    h.finger(&at_nothing(), 639.0, 650.0);
    assert!(sounds(&mut h).is_empty());
}

fn at_nothing() -> Scene {
    Scene { deck: deck_look::Deck::default(), ..at(&track(), 0.0) }
}

#[test]
fn the_minutes_under_the_whole_track_go_with_the_tempo_as_the_time_does() {
    let (mut h, mut scene) = (Hands::new(), at(&track(), 0.0));
    let mut minute = |tempo: f64| {
        scene.deck.status.tempo = tempo;
        h.draw(&scene);
        1150.0 - (h.find("-1:00").unwrap().at.x - 6.0)
    };
    // 4 minutes, and at 10% faster one of them is more of the track.
    assert!((minute(0.0) - 1022.0 / 4.0).abs() < 0.5);
    assert!((minute(0.1) - 1022.0 / 4.0 * 1.1).abs() < 0.5);
    assert!((minute(-0.1) - 1022.0 / 4.0 * 0.9).abs() < 0.5);
}

#[test]
fn a_key_is_big_enough_for_a_finger() {
    // 9 mm on a screen of 7 inches are 74 steps. Two keys that stand over each other share what is there.
    let (mut h, scene) = (Hands::new(), at(&track(), 100.0));
    h.draw(&scene);
    for (x, y) in [(125.0, 490.0), (320.0, 580.0)] {
        h.finger(&scene, x, y);
        assert_eq!(sounds(&mut h).first(), Some(&Act::Down(Button::Slip)));
    }
    for (x, y, button) in
        [(2.0, 587.0, Button::Quantize), (118.0, 649.0, Button::Quantize), (1270.0, 660.0, Button::KeyLock)]
    {
        h.finger(&scene, x, y);
        assert_eq!(sounds(&mut h).first(), Some(&Act::Down(button)));
    }
}
