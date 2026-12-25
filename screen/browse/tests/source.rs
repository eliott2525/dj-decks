//! What happens when songs come and go (rules L4, L5, L10, L12, L13, S3 to S6 and N1 to N6).
mod rig;

use deck_catalogue::*;
use deck_look::{Finger, Go, Input, Wish, theme};
use rig::*;
use std::sync::Arc;

fn gone(name: &str) -> News {
    News::Source(Source::Gone { name: name.into(), kind: SourceKind::Prepared })
}

fn reading(name: &str, songs: usize) -> News {
    News::Source(Source::Reading { name: name.into(), kind: SourceKind::Prepared, songs })
}

/// 30 songs, and then the same with others that stand between them.
fn more() -> (Vec<Song>, Vec<Song>) {
    let few: Vec<Song> = many(60).into_iter().step_by(2).collect();
    let mut all = few.clone();
    all.extend(many(60).into_iter().skip(1).step_by(2));
    (few, all)
}

#[test]
fn more_songs_leave_the_chosen_one_in_its_row() {
    let (few, all) = more();
    let mut r = Rig::new(few);
    r.turn(12);
    let (song, row) = (r.seen().list.song, r.row());
    r.browse.tell(songs(all.clone()));
    r.draw();
    assert_eq!((r.seen().list.many, r.seen().list.song, r.row()), (60, song, row));
    r.turn(1);
    assert_eq!(r.title(), "Song 025");
    // And in the middle of a hold.
    r.play(true);
    r.knob(true);
    r.wait(200);
    r.browse.tell(songs(all));
    r.wait(200);
    assert_eq!(r.seen().question.map(|q| q.song), r.seen().list.song);
}

#[test]
fn a_finger_presses_the_song_that_it_came_down_on() {
    let (few, all) = more();
    let mut r = Rig::new(few);
    r.turn(12);
    let y = ROW.0 + ROW.1 * 9.0;
    let wanted = r.seen().list.top as SongId + 9;
    r.finger(Finger::Down, 300.0, y);
    r.browse.tell(songs(all));
    r.draw();
    r.finger(Finger::Up, 300.0, y);
    assert_eq!(r.seen().list.song, Some(wanted));
}

#[test]
fn a_song_that_gets_its_name_stays_chosen() {
    let mut r = Rig::new(many(30));
    r.turn(7);
    let mut named = many(30);
    named[7].title = "Zebra".into();
    r.browse.tell(songs(named));
    r.draw();
    assert_eq!((r.seen().list.song, r.seen().list.chosen), (Some(7), 29));
}

#[test]
fn the_same_stick_comes_back_at_the_same_place() {
    let mut r = Rig::new(many(60));
    r.tap(740.0, 114.0);
    r.turn(20);
    let (title, row) = (r.title(), r.row());
    r.browse.tell(gone("A"));
    r.draw();
    assert!(r.says("The stick was pulled out"));
    r.push(60);
    assert!(r.loads().is_empty());
    r.browse.tell(News::Source(Source::None));
    r.draw();
    assert!(r.says("No USB stick"));
    r.browse.tell(reading("A", 0));
    r.draw();
    assert!(r.says("Reading the stick"));
    // The songs have other numbers now.
    let mut other = many(60);
    other.reverse();
    r.browse.tell(songs(other));
    r.browse.tell(News::Source(stick("A")));
    r.draw();
    assert_eq!((r.title(), r.row()), (title, row));
    r.push(60);
    assert_eq!(r.loads().len(), 1);
}

#[test]
fn a_name_that_was_open_is_open_again() {
    let mut r = Rig::new(many(60));
    r.kind(1);
    r.tap_row(3);
    r.tap_row(3);
    r.turn(4);
    let title = r.title();
    r.browse.tell(gone("A"));
    r.browse.tell(reading("A", 0));
    r.draw();
    r.browse.tell(songs(many(60)));
    r.browse.tell(News::Source(stick("A")));
    r.draw();
    assert_eq!((r.seen().list.name.as_str(), r.title()), ("Artist 3", title));
}

#[test]
fn another_stick_begins_at_the_top() {
    let mut r = Rig::new(many(60));
    r.tap(740.0, 114.0);
    r.turn(20);
    r.browse.tell(gone("A"));
    r.browse.tell(reading("B", 0));
    r.browse.tell(songs(many(40)));
    r.browse.tell(News::Source(stick("B")));
    r.draw();
    assert_eq!((r.seen().list.chosen, r.title()), (0, "Song 000".into()));
}

#[test]
fn a_finger_that_is_down_presses_nothing_when_the_source_goes() {
    for x in [300.0, 1000.0] {
        let mut r = Rig::new(many(60));
        r.finger(Finger::Down, x, 580.0);
        r.browse.tell(gone("A"));
        r.draw();
        r.finger(Finger::Up, x, 580.0);
        assert_eq!((r.loads(), r.seen().list.chosen), (vec![], 0));
    }
}

#[test]
fn a_song_that_was_on_the_deck_is_green_and_in_the_history() {
    let mut r = Rig::bare();
    r.browse.tell(News::Source(stick("A")));
    r.browse.tell(songs(many(30)));
    // Before the list was ever opened.
    r.scene.deck.on = None;
    r.land(Some(4), many(30)[4].clone());
    r.open(false);
    let green = |r: &Rig, title: &str| {
        let said = r.paint.said().iter().find(|said| said.text == title && said.at.x < 400.0);
        said.unwrap().style.colour == deck_look::theme::GO
    };
    assert!(green(&r, "Song 004") && !green(&r, "Song 005"));
    r.land(Some(6), many(30)[6].clone());
    r.land(Some(4), many(30)[4].clone());
    r.kind(6);
    assert_eq!((r.seen().list.many, r.seen().list.song), (2, Some(4)));
    // While the list is open, the chosen one stays in its row as far as there is room.
    r.land(Some(9), many(30)[9].clone());
    assert_eq!((r.seen().list.many, r.seen().list.song), (3, Some(4)));
}

#[test]
fn matching_says_what_is_missing_and_leaves_the_own_track_out() {
    let mut r = Rig::new(many(60));
    r.kind(5);
    assert!(r.says("Load a track with a BPM and a key first"));
    r.land(Some(0), many(60)[0].clone());
    assert!(r.seen().list.many > 0);
    let all = many(60);
    for at in 0..r.seen().list.many {
        let song = &all[r.seen().list.song.unwrap() as usize];
        assert!(at == r.seen().list.chosen && song.key.unwrap().goes_with(all[0].key.unwrap()));
        assert!((120.0 / song.bpm.unwrap() - 1.0).abs() <= 0.05 && r.seen().list.song != Some(0));
        r.turn(1);
    }
    r.land(None, song("Far", "Away", 60.0, "8A"));
    assert!(r.says("Nothing goes with 8A at 60.0 BPM"));
}

#[test]
fn the_lists_of_tempos_and_keys_begin_at_what_plays() {
    let mut r = Rig::new(many(60));
    r.land(None, song("Now", "Me", 130.4, "5A"));
    r.kind(2);
    assert_eq!((r.seen().list.chosen, r.row()), (10, 3));
    r.kind(3);
    r.push(60);
    r.wait(400);
    r.push(60);
    assert_eq!(r.seen().list.name, "5A");
}

#[test]
fn the_search_lights_letters_and_keeps_its_text_until_a_load() {
    let mut r = Rig::new(vec![song("Late", "Ann", 128.0, "8A"), song("Lost", "Bo", 90.0, "1A")]);
    r.open(true);
    assert!(r.says("Title, artist or BPM") && r.seen().list.many == 0);
    r.tap_word("Z");
    assert_eq!(r.seen().list.typed, "", "a faint key does nothing");
    r.tap_word("L");
    assert_eq!((r.seen().list.typed.as_str(), r.seen().list.many), ("l", 2));
    r.tap_word("A");
    assert_eq!(r.seen().list.many, 1);
    r.browse.leave();
    r.open(true);
    assert_eq!(r.seen().list.typed, "la");
    r.push(60);
    assert_eq!(r.loads(), [0]);
    r.open(true);
    assert_eq!(r.seen().list.typed, "");
}

#[test]
fn delete_that_is_held_goes_on() {
    let mut r = Rig::new(vec![song("Lateness", "Ann", 128.0, "8A")]);
    r.open(true);
    for c in ["L", "A", "T", "E", "N", "E", "S", "S"] {
        r.tap_word(c);
    }
    let at = (1100.0, 440.0);
    r.finger(Finger::Down, at.0, at.1);
    assert_eq!(r.seen().list.typed.len(), 7);
    r.wait(480);
    assert_eq!(r.seen().list.typed.len(), 7);
    r.wait(40);
    assert_eq!(r.seen().list.typed.len(), 6);
    r.wait(240);
    assert_eq!(r.seen().list.typed.len(), 4);
    r.finger(Finger::Up, at.0, at.1);
    r.wait(500);
    assert_eq!(r.seen().list.typed.len(), 4);
}

#[test]
fn covers_are_asked_for_once_and_only_near_the_screen() {
    let mut r = Rig::new(many(200));
    let asked = |r: &Rig| -> Vec<SongId> {
        r.wishes.iter().filter_map(|w| if let Wish::Cover(id) = w { Some(*id) } else { None }).collect()
    };
    let first = asked(&r);
    assert_eq!((first.len(), first.iter().max(), first.last()), (20, Some(&19), Some(&0)));
    assert!(!r.wishes.iter().any(|w| matches!(w, Wish::Small(_))));
    r.wait(5000);
    assert_eq!(asked(&r).len(), 20);
    r.turn(1);
    assert_eq!(asked(&r).len(), 20);
    r.tap_word("Preview");
    assert_eq!(r.wishes.iter().filter(|w| matches!(w, Wish::Small(_))).count(), 20);
    r.browse.tell(News::Cover { song: 0, cover: None });
    r.browse.tell(News::Cover { song: 199, cover: None });
    r.browse.tell(gone("A"));
    r.browse.tell(News::Source(stick("A")));
    r.browse.tell(songs(many(200)));
    r.wishes.clear();
    r.draw();
    assert_eq!(asked(&r).len(), 20, "another source is asked again");
}

#[test]
fn a_player_that_doesnt_answer_keeps_its_songs_as_a_stick_that_was_pulled_out() {
    let kind = SourceKind::Player(1);
    let named = |name: &str| (String::from(name), kind);
    let (name, _) = named("A");
    let mut r = Rig::bare();
    r.browse.tell(News::Source(Source::Ready { name: name.clone(), kind }));
    r.browse.tell(songs(many(60)));
    r.open(false);
    r.turn(20);
    let title = r.title();
    r.browse.tell(News::Source(Source::Silent { name: name.clone(), kind }));
    r.draw();
    assert!(r.says("Player 1 doesn’t answer") && r.says("USB") && r.says("1"));
    assert_eq!(r.title(), title);
    r.push(60);
    assert!(r.loads().is_empty());
    // It answers, and has no stick.
    r.browse.tell(News::Source(Source::Gone { name: name.clone(), kind }));
    r.draw();
    assert!(r.says("No stick in player 1") && !r.says("Player 1 doesn’t answer"));
    r.browse.tell(songs(many(60)));
    r.browse.tell(News::Source(Source::Ready { name, kind }));
    r.draw();
    assert_eq!((r.title(), r.says("No stick in player 1")), (title, false));
}

#[test]
fn an_empty_list_takes_every_input() {
    use deck_controls::Button;
    let sources = [
        (Source::None, "No USB stick"),
        (stick("A"), "No music on this stick"),
        (Source::Ready { name: "F".into(), kind: SourceKind::Folder }, "No music in this folder"),
        (Source::Reading { name: "A".into(), kind: SourceKind::Prepared, songs: 0 }, "Reading the stick"),
        (
            Source::Unreadable { name: "A".into(), kind: SourceKind::Prepared, why: "Because".into() },
            "This stick can’t be read",
        ),
    ];
    for (source, words) in sources {
        for playing in [false, true] {
            let mut r = Rig::bare();
            r.browse.tell(News::Source(source.clone()));
            r.play(playing);
            for search in [false, true] {
                r.open(search);
                assert!(r.says(words), "{words}");
                for kind in 0..8 {
                    r.kind(kind);
                    r.input(Input::Turn { steps: 5, rate: 100.0 });
                    r.push(400);
                    for y in [110.0, 160.0, 400.0, 450.0, 580.0] {
                        for x in [100.0, 300.0, 700.0, 1100.0, 1270.0] {
                            r.tap(x, y);
                        }
                    }
                    r.input(Input::Button(Button::Back, true));
                }
            }
            assert!(r.loads().is_empty() && r.seen().question.is_none());
        }
    }
}

#[test]
fn a_window_can_ask_for_a_folder() {
    let mut r = Rig::bare();
    r.open(false);
    assert!(!r.says("Open a folder of music"));
    r.scene.can_open = true;
    r.draw();
    r.tap_word("Open a folder of music");
    assert_eq!(r.wishes, [Wish::Open]);
}

#[test]
fn a_playlist_keeps_the_order_of_its_owner() {
    let list = Playlist { name: "Tonight".into(), songs: vec![7, 2, 5] };
    let mut r = Rig::new(Vec::new());
    r.browse.tell(News::Songs(Arc::new(Catalogue::new(many(9), vec![list]))));
    r.draw();
    r.kind(4);
    r.tap_row(0);
    r.tap_row(0);
    let order = |r: &mut Rig| {
        let mut ids = Vec::new();
        for step in [0, 1, 1] {
            r.turn(step);
            ids.push(r.seen().list.song.unwrap());
        }
        r.turn(-2);
        ids
    };
    assert_eq!(order(&mut r), [7, 2, 5]);
    r.tap_word("Track");
    assert_eq!(order(&mut r), [2, 5, 7]);
    r.tap_word("Track");
    assert_eq!(order(&mut r), [7, 5, 2]);
    r.tap_word("Track");
    assert_eq!(order(&mut r), [7, 2, 5], "the third touch gives its own order back");
}

#[test]
fn a_song_can_stand_in_a_playlist_twice() {
    let playlist = |name: &str, songs: &[SongId]| Playlist { name: name.into(), songs: songs.to_vec() };
    let all = || {
        let lists = vec![playlist("Same", &[1]), playlist("Same", &[2, 5, 2, 5]), playlist("Empty", &[])];
        News::Songs(Arc::new(Catalogue::new(many(9), lists)))
    };
    let mut r = Rig::new(Vec::new());
    r.browse.tell(all());
    r.draw();
    r.kind(4);
    r.tap_row(2);
    r.tap_row(2);
    assert!(r.says("Nothing in this list"));
    r.tap(130.0, 45.0);
    r.tap_row(1);
    r.tap_row(1);
    assert_eq!(r.seen().list.many, 4, "the second one with this name");
    for _ in 0..4 {
        let at = r.seen().list.chosen;
        r.browse.tell(all());
        r.draw();
        assert_eq!(r.seen().list.chosen, at);
        r.turn(1);
    }
    assert_eq!(r.go, Go::Stay);
}

#[test]
fn matching_begins_at_the_tempo_that_plays() {
    // Each of 40 songs a little faster than the last, and all go with the key.
    let all = (0..40).map(|i| song(&format!("Song {i:02}"), "Me", 121.0 + 0.25 * f64::from(i), "8A")).collect();
    let mut r = Rig::new(all);
    r.land(None, song("Now", "Me", 126.0, "8A"));
    r.kind(5);
    assert_eq!((r.seen().list.song, r.row()), (Some(20), 3));
    // Sorted by title it begins at the top.
    r.tap(300.0, 114.0);
    assert_eq!(r.seen().list.chosen, 0);
    r.kind(0);
    r.land(None, song("Now", "Me", 125.0, "9A"));
    r.kind(5);
    assert_eq!(r.seen().list.top, 0);
}

#[test]
fn a_finger_on_a_name_presses_nothing_when_the_knob_opens_it_first() {
    let mut r = Rig::new((0..9).map(|i| song("One", &format!("Artist {i}"), 120.0, "8A")).collect());
    r.kind(1);
    r.wait(400);
    let (x, y) = (300.0, ROW.0 + ROW.1 * 7.0);
    r.finger(Finger::Down, x, y);
    r.push(60);
    let seen = r.seen().list;
    assert!(!seen.naming && seen.many == 1);
    r.finger(Finger::Up, x, y);
    assert!(r.seen().list.chosen < seen.many);
    assert_eq!(r.seen().list.chosen, seen.chosen);
}

#[test]
fn what_was_played_and_a_key_that_fits_are_green_in_the_chosen_row_too() {
    let mut r =
        Rig::new(vec![song("A", "Me", 120.0, "8A"), song("B", "Me", 120.0, "9A"), song("C", "Me", 120.0, "3B")]);
    r.land(Some(0), song("A", "Me", 120.0, "8A"));
    let of = |r: &Rig, words: &str, x: f32| {
        r.paint.said().iter().find(|said| said.text == words && said.at.x < x).unwrap().style.colour
    };
    let green = [theme::GO, theme::GO_ON_PICK];
    assert_eq!((of(&r, "A", 400.0), of(&r, "9A", 860.0), of(&r, "3B", 860.0)), (green[1], green[0], theme::INK));
    r.turn(1);
    assert_eq!((of(&r, "A", 400.0), of(&r, "9A", 860.0), of(&r, "3B", 860.0)), (green[0], green[1], theme::INK));
}

#[test]
fn the_line_at_the_bottom_has_no_dash_before_the_tempo_and_turns_orange_at_the_end() {
    let mut r = Rig::new(many(9));
    let dash = |r: &Rig| r.paint.said().iter().any(|said| said.text == "–" && said.at.y > 626.0 && said.at.x < 1130.0);
    assert!(!dash(&r) && r.says("0.00%"));
    r.land(Some(0), many(9)[0].clone());
    let time = |r: &Rig| r.paint.said().iter().find(|said| said.style.size == 50.0).unwrap().style.colour;
    r.play(true);
    assert_eq!(time(&r), theme::INK);
    // 200 seconds are on the deck.
    r.scene.deck.place = 171.0 * 44_100.0;
    r.draw();
    assert_eq!(time(&r), theme::MASTER);
    r.play(false);
    assert_eq!(time(&r), theme::INK);
}
