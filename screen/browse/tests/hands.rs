//! What the knob and a finger do in a list, and the question (rules L2 to L8 and Q1 to Q6).
mod rig;

use deck_controls::Button;
use deck_look::{Finger, Go, Input, QuestionSeen};
use rig::*;

#[test]
fn a_push_loads_at_once_on_a_deck_that_does_not_play() {
    let mut r = Rig::new(many(50));
    r.turn(3);
    r.push(60);
    assert_eq!((r.loads(), r.go), (vec![3], Go::Wave));
}

#[test]
fn a_push_right_after_a_list_was_opened_does_not_count() {
    let mut r = Rig::new(many(50));
    r.browse.leave();
    r.browse.open(&r.scene, false);
    r.wait(200);
    r.push(150);
    assert!(r.loads().is_empty());

    r.kind(1);
    r.wait(400);
    r.push(60);
    assert_eq!(r.seen().list.name, "Artist 0");
    r.wait(100);
    r.push(60);
    assert!(r.loads().is_empty());
    r.wait(300);
    r.push(60);
    assert_eq!(r.loads(), [0]);
}

#[test]
fn while_a_track_plays_a_short_push_only_turns_the_key_orange() {
    let mut r = Rig::new(many(50));
    r.play(true);
    let key = |r: &Rig| r.paint.colour_at(900.0, 555.0).unwrap();
    r.push(300);
    assert!(r.loads().is_empty() && r.seen().question.is_none());
    assert_eq!(key(&r), deck_look::theme::MASTER);
    r.wait(1100);
    assert_eq!(key(&r), deck_look::theme::MASTER);
    r.wait(150);
    assert_eq!(key(&r), deck_look::theme::INK);
}

#[test]
fn a_hold_of_350_ms_asks_and_nothing_answers_for_300_ms() {
    let mut r = Rig::new(many(50));
    r.play(true);
    r.turn(2);
    r.knob(true);
    r.wait(340);
    assert!(r.seen().question.is_none());
    r.wait(16);
    assert_eq!(r.seen().question, Some(QuestionSeen { song: 2, load: true }));
    assert!(r.says("Player 1 is playing. Replace the track?"));
    r.knob(false);
    r.wait(50);
    r.push(30);
    r.tap_word("Cancel");
    r.tap(5.0, 5.0);
    r.input(Input::Button(Button::Back, true));
    assert!(r.loads().is_empty() && r.seen().question.is_some());
    r.wait(150);
    r.push(30);
    assert_eq!((r.loads(), r.go), (vec![2], Go::Wave));
}

#[test]
fn a_hold_asks_also_when_no_picture_was_made() {
    let mut r = Rig::new(many(50));
    r.play(true);
    r.knob(true);
    r.scene.now += 500 * MS;
    r.knob(false);
    assert!(r.seen().question.is_some() && r.loads().is_empty());
}

fn asked() -> Rig {
    let mut r = Rig::new(many(50));
    r.play(true);
    r.push(400);
    r.wait(320);
    assert!(r.seen().question.is_some());
    r
}

#[test]
fn the_question_can_be_answered_in_every_way() {
    let mut r = asked();
    r.turn(-1);
    assert!(!r.seen().question.unwrap().load);
    r.push(30);
    assert!(r.seen().question.is_none() && r.loads().is_empty() && r.go == Go::Stay);

    let mut r = asked();
    r.turn(-1);
    r.turn(1);
    r.push(30);
    assert_eq!(r.loads(), [0]);

    let mut r = asked();
    r.input(Input::Button(Button::Back, true));
    assert!(r.seen().question.is_none() && r.go == Go::Stay);

    let mut r = asked();
    r.tap(100.0, 650.0);
    assert!(r.seen().question.is_none() && r.go == Go::Stay, "beside the box, also on the line at the bottom");

    let mut r = asked();
    r.tap(640.0, 230.0);
    assert!(r.seen().question.is_some(), "the box itself");
    r.tap_word("Load");
    assert_eq!((r.loads(), r.go), (vec![0], Go::Wave));

    let mut r = asked();
    r.browse.leave();
    assert!(r.seen().question.is_none());
}

#[test]
fn the_question_goes_when_the_track_stops_or_its_song_goes() {
    let mut r = asked();
    r.play(false);
    assert!(r.seen().question.is_none() && r.loads().is_empty());

    let mut r = asked();
    let gone = deck_catalogue::Source::Gone { name: "A".into(), kind: Default::default() };
    r.browse.tell(deck_catalogue::News::Source(gone));
    r.push(30);
    assert!(r.seen().question.is_none() && r.loads().is_empty());

    let mut r = asked();
    r.browse.tell(songs(many(60)));
    r.draw();
    assert!(r.seen().question.is_some(), "more songs came, and this one is still there");
}

#[test]
fn a_finger_that_holds_the_key_on_the_right_gets_the_question_too() {
    let mut r = Rig::new(many(50));
    r.finger(Finger::Down, 1000.0, 580.0);
    r.finger(Finger::Up, 1000.0, 580.0);
    assert_eq!(r.loads(), [0]);

    let mut r = Rig::new(many(50));
    r.play(true);
    r.finger(Finger::Down, 1000.0, 580.0);
    r.wait(400);
    r.finger(Finger::Up, 1000.0, 580.0);
    assert!(r.seen().question.is_some());

    let mut r = Rig::new(many(50));
    r.finger(Finger::Down, 1000.0, 580.0);
    r.finger(Finger::Cancel, 1000.0, 580.0);
    assert!(r.loads().is_empty());
}

#[test]
fn a_finger_chooses_a_row_when_it_leaves_it() {
    let mut r = Rig::new(many(50));
    r.finger(Finger::Down, 300.0, ROW.0 + 4.0 * ROW.1);
    r.wait(100);
    assert_eq!(r.seen().list.chosen, 0);
    r.finger(Finger::Move, 320.0, ROW.0 + 4.0 * ROW.1 + 20.0);
    r.finger(Finger::Up, 320.0, ROW.0 + 4.0 * ROW.1 + 20.0);
    assert_eq!((r.seen().list.chosen, r.seen().list.top), (4, 0));
    assert!(r.loads().is_empty());
}

#[test]
fn a_double_tap_shows_load_and_does_not_load() {
    let mut r = Rig::new(many(50));
    r.tap_word("Info");
    r.tap(1010.0, ROW.0);
    assert!(r.says("Load"));
    r.wait(100);
    r.tap(1010.0, ROW.0);
    assert!(r.loads().is_empty() && r.says("Load"));
    r.wait(350);
    r.tap(1010.0, ROW.0);
    assert_eq!(r.loads(), [0]);
}

#[test]
fn load_in_a_row_asks_while_a_track_plays() {
    let mut r = Rig::new(many(50));
    r.tap_word("Info");
    r.play(true);
    r.tap_row(0);
    r.wait(400);
    r.tap(1010.0, ROW.0);
    assert!(r.loads().is_empty() && r.seen().question.is_some());
    // The knob takes `Load` away.
    let mut r = Rig::new(many(50));
    r.tap_word("Info");
    r.tap_row(0);
    r.turn(1);
    assert!(!r.says("Load"));
}

#[test]
fn a_finger_that_pulls_moves_the_list_and_keeps_the_chosen_row_in_sight() {
    let mut r = Rig::new(many(50));
    r.turn(4);
    r.finger(Finger::Down, 300.0, 500.0);
    r.finger(Finger::Move, 300.0, 480.0);
    assert_eq!(r.seen().list.top, 0);
    r.finger(Finger::Move, 300.0, 500.0 - 3.0 * ROW.1);
    assert_eq!((r.seen().list.top, r.seen().list.chosen), (3, 4));
    r.finger(Finger::Move, 300.0, 500.0 - 8.0 * ROW.1);
    assert_eq!((r.seen().list.top, r.seen().list.chosen), (8, 8));
    r.finger(Finger::Move, 300.0, -9999.0);
    assert_eq!((r.seen().list.top, r.seen().list.chosen), (40, 40));
    r.finger(Finger::Move, 300.0, 9999.0);
    assert_eq!((r.seen().list.top, r.seen().list.chosen), (0, 9));
    r.finger(Finger::Up, 300.0, 9999.0);
    assert_eq!(r.seen().list.chosen, 9, "it pulled, so it chooses nothing");
}

#[test]
fn a_touch_on_the_chosen_name_opens_it_and_back_returns_to_it() {
    let mut r = Rig::new(many(50));
    r.kind(1);
    assert!(r.seen().list.naming);
    r.tap_row(2);
    assert!(r.seen().list.naming && r.seen().list.chosen == 2);
    r.tap_row(2);
    assert_eq!((r.seen().list.name.as_str(), r.seen().list.many), ("Artist 2", 7));
    r.turn(3);
    r.tap(130.0, 45.0);
    assert_eq!((r.seen().list.naming, r.seen().list.chosen), (true, 2));
    r.tap_row(2);
    assert_eq!(r.seen().list.chosen, 3, "each list keeps its place");
    r.input(Input::Button(Button::Back, true));
    r.input(Input::Button(Button::Back, true));
    assert_eq!(r.go, Go::Wave);
}

#[test]
fn the_knob_keeps_two_rows_around_the_chosen_one() {
    let mut r = Rig::new(many(50));
    for _ in 0..60 {
        r.turn(1);
        let list = r.seen().list;
        assert!(list.chosen >= 48 || list.chosen + 2 < list.top + 10, "{list:?}");
    }
    assert_eq!((r.seen().list.chosen, r.seen().list.top), (49, 40));
    for _ in 0..60 {
        r.turn(-1);
        let list = r.seen().list;
        assert!(list.chosen < 2 || list.chosen >= list.top + 2, "{list:?}");
    }
    assert_eq!((r.seen().list.chosen, r.seen().list.top), (0, 0));
}

#[test]
fn a_fast_turn_goes_further_and_shows_a_letter_for_450_ms() {
    let mut names = many(1000);
    names[0].title = "Before".into();
    let mut r = Rig::new(names);
    r.input(Input::Turn { steps: 1, rate: 13.0 });
    assert_eq!(r.seen().list.chosen, 1);
    r.input(Input::Turn { steps: 1, rate: 40.0 });
    assert_eq!(r.seen().list.chosen, 1 + 10);
    assert!(r.says("S"));
    r.wait(430);
    assert!(r.says("S"));
    r.wait(30);
    assert!(!r.says("S"));
}

#[test]
fn sorting_goes_both_ways_and_each_list_keeps_its_own() {
    let mut r = Rig::new(many(50));
    r.turn(5);
    r.tap(740.0, 114.0);
    let bpm = |r: &Rig| r.scene_song().bpm.unwrap();
    assert_eq!((r.seen().list.chosen, bpm(&r)), (0, 120.0));
    r.tap(740.0, 114.0);
    assert_eq!((r.seen().list.chosen, bpm(&r)), (0, 139.0));
    r.turn(2);
    let song = r.seen().list.song;
    r.kind(7);
    r.kind(0);
    assert_eq!((r.seen().list.chosen, r.seen().list.song), (2, song));
}

impl Rig {
    fn scene_song(&self) -> deck_catalogue::Song {
        many(50)[self.seen().list.song.unwrap() as usize].clone()
    }
}

#[test]
fn a_short_push_says_that_it_needs_a_hold_also_without_the_right_side() {
    for search in [false, true] {
        let mut r = Rig::new(many(50));
        if search {
            r.open(true);
            r.tap_word("S");
        } else {
            r.tap_word("Info");
        }
        r.play(true);
        assert!(!r.says("Hold to load"));
        r.push(100);
        assert!(r.says("Hold to load") && r.loads().is_empty(), "{search}");
        r.wait(1300);
        assert!(!r.says("Hold to load"));
    }
}
