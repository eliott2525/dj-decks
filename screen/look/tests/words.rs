use deck_catalogue::{Key, Source, SourceKind};
use deck_core::{Beats, Loop, Status};
use deck_look::{Bars, OnDeck, Scene, card::day, parts::*};
use std::sync::Arc;

#[test]
fn numbers_are_written_as_on_the_prototype() {
    assert_eq!((clock(227.9, false), clock(227.9, true)), ("3:47".into(), "03:47".into()));
    assert_eq!((clock(-3.0, true), clock(f64::NAN, true)), ("00:00".into(), "00:00".into()));
    assert_eq!([percent(0.011, 2), percent(-0.06, 2), percent(0.0, 2)], ["+1.10%", "−6.00%", "0.00%"]);
    assert_eq!([0.25, 0.5, 1.0, 32.0, 1.0 / 32.0].map(beats_text), ["1/4", "1/2", "1", "32", "1/32"]);
    assert_eq!(bpm_text(Some(127.96)), ("128".into(), ".0".into()));
    assert_eq!(bpm_text(None), ("–".into(), String::new()));
}

#[test]
fn days_are_the_days_of_the_calendar() {
    assert_eq!([day(0), day(59), day(11_016), day(20_654)], ["1 Jan 1970", "1 Mar 1970", "29 Feb 2000", "20 Jul 2026"]);
}

#[test]
fn the_key_that_is_heard_moves_with_the_tempo_without_key_lock() {
    let key = Key::parse("8A");
    let heard = |tempo: f64, key_lock: bool| key_heard(key, &Status { tempo, key_lock, ..Status::default() });
    assert_eq!([heard(0.0234, true), heard(0.0234, false), heard(-0.06, false)], ["8A", "8A+0.4", "8A−1.1"]);
    // Less than half of a tenth is not a change, and a tempo that makes no sense says nothing.
    assert_eq!([heard(0.001, false), heard(-1.0, false), heard(f64::NAN, false)], ["8A", "8A", "8A"]);
    assert_eq!(key_heard(None, &Status { tempo: 0.1, ..Status::default() }), "–");
    assert_eq!([0.0, 0.1, -0.1, 0.12, -0.16].map(range_text), ["±10", "±10", "±10", "±16", "±16"]);
}

#[test]
fn a_source_without_songs_says_why() {
    let reading = |songs| Source::Reading { name: "X".into(), kind: SourceKind::Prepared, songs };
    let found = |source: &Source, songs| source_says(source, songs).map(|(_, second)| second);
    assert_eq!([0, 1, 5000].map(|n| found(&reading(n), 0).unwrap()), ["", "1 song", "5,000 songs"]);
    // As soon as there are songs, they are shown and nothing is said. A stick that went away always says so.
    assert_eq!(found(&reading(5), 5), None);
    assert!(source_says(&Source::Gone { name: "X".into(), kind: SourceKind::Prepared }, 5).is_some());
    // A player that doesn't answer isn't a stick that was pulled out.
    let first = |source: Source| source_says(&source, 5).unwrap().0;
    let (name, kind) = (|| String::from("X"), SourceKind::Player(1));
    assert_eq!(first(Source::Silent { name: name(), kind }), "Player 1 doesn’t answer");
    assert_eq!(first(Source::Gone { name: name(), kind }), "No stick in player 1");
    assert_eq!(
        first(Source::Unreadable { name: name(), kind, why: "Y".into() }),
        "The stick in player 1 can’t be read"
    );
    assert_eq!(source_says(&Source::Ready { name: name(), kind }, 0).unwrap().0, "No music on the stick in player 1");
    assert_eq!([0, 999, 1000, 1_234_567].map(thousands), ["0", "999", "1,000", "1,234,567"]);
}

#[test]
fn the_loop_that_loop_out_would_make_is_the_one_the_deck_makes() {
    let frames = 441_000;
    let mut scene = Scene::default();
    assert_eq!(loop_shown(&scene), None);
    let beats = Arc::new(Beats::steady(120.0, 0.0, 44_100, frames));
    let on = OnDeck { rate: 44_100, frames, bars: Some(Bars { beats, first: None }), ..OnDeck::default() };
    scene.deck.on = Some(Arc::new(on));
    assert_eq!(loop_shown(&scene), None);
    scene.deck.status.mark = Some(88_200);
    scene.deck.status.quantize = true;
    // The place in beats after the mark, and how many beats the loop would have. It never ends after the track.
    for (now, long) in [(-3.0, 1.0), (0.2, 1.0), (1.4, 1.0), (1.6, 2.0), (4.4, 4.0), (90.0, 16.0)] {
        scene.deck.place = 88_200.0 + now * 22_050.0;
        let zone = loop_shown(&scene).unwrap();
        assert_eq!((zone.on, zone.beats, zone.start), (false, Some(long), 88_200.0), "{now}");
        assert!((zone.end - zone.start - long * 22_050.0).abs() < 1.0);
    }
    scene.deck.status.quantize = false;
    scene.deck.place = 100_000.0;
    assert_eq!(loop_shown(&scene).map(|zone| (zone.end, zone.beats)), Some((100_000.0, None)));
    scene.deck.status.looping = Some(Loop { start: 1000, length: 500.0 });
    assert_eq!(loop_shown(&scene).map(|zone| (zone.on, zone.start, zone.end)), Some((true, 1000.0, 1500.0)));
    scene.deck.status.looping = Some(Loop { start: 1000, length: f64::NAN });
    assert_eq!(loop_shown(&scene), None);
}
