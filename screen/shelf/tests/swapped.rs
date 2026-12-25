//! Files and sticks that change behind the back of whoever loads them. The beats of the library may only come to the sound
//! that they were found in (rule D7).

mod common;

use common::{Folder, Heard, RATE, pipe, song, stick, wav};
use deck_catalogue::{News, Source};
use deck_shelf::{Opened, Place, Step, Told};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// The bar is only known from the library: the finder never says it.
fn has_bars(heard: &Heard, ticket: u64) -> bool {
    heard.steps(ticket).iter().any(|step| match step {
        Step::Open(open) => open.first.is_some(),
        Step::Beats { first, .. } => first.is_some(),
        _ => false,
    })
}

fn load(heard: &mut Heard, id: u32) -> (u64, Opened) {
    let ticket = heard.shelf.load(id);
    let opened = heard.opened(ticket);
    heard.quiet();
    (ticket, opened)
}

/// Puts these bytes in the place of the file, as another file.
fn put(file: &Path, bytes: &[u8]) {
    let new = file.with_extension("new");
    std::fs::write(&new, bytes).unwrap();
    std::fs::rename(new, file).unwrap();
}

#[test]
fn a_file_that_is_exchanged_while_it_opens_never_gets_the_beats_of_the_other_one() {
    let folder = Folder::new();
    let library = stick(&folder.0, vec![song(0)]);
    let file = decks_store::music(&folder.0, &library.songs[0]);
    let right = std::fs::read(&file).unwrap();
    // The same length, and other music.
    let wrong = wav(40.0, 128.0, 0.5, RATE);
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    let mut wrongs = 0;
    for round in 0..60 {
        put(&file, &wrong);
        // So the last part of the exchange takes no time.
        let new = file.with_extension("ready");
        std::fs::write(&new, &right).unwrap();
        let ticket = heard.shelf.load(0);
        std::thread::sleep(Duration::from_micros(100 * (round % 30)));
        std::fs::rename(&new, &file).unwrap();
        let opened = heard.opened(ticket);
        heard.quiet();
        let is_wrong = decks_wave::draw(&opened.track) != decks_wave::draw(&deck_decode::open(&file).unwrap().wait().0);
        wrongs += u32::from(is_wrong);
        assert_eq!(has_bars(&heard, ticket), !is_wrong, "round {round}");
    }
    println!("{wrongs} of 60 loads had the wrong file");
    assert!(wrongs > 0);
}

#[test]
fn a_file_that_is_exchanged_between_two_choices_is_another_file() {
    let folder = Folder::new();
    let library = stick(&folder.0, vec![song(0)]);
    let file = decks_store::music(&folder.0, &library.songs[0]);
    let right = std::fs::read(&file).unwrap();
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    for (bytes, same) in [(right.clone(), true), (wav(40.0, 128.0, 0.5, RATE), false), (right, true)] {
        put(&file, &bytes);
        let (ticket, _) = load(&mut heard, 0);
        assert_eq!(has_bars(&heard, ticket), same);
    }
}

#[test]
fn a_file_that_grows_or_shrinks_while_it_is_read_never_gets_beats_for_other_sound() {
    let folder = Folder::new();
    let library = stick(&folder.0, vec![song(0)]);
    let file = decks_store::music(&folder.0, &library.songs[0]);
    let right = std::fs::read(&file).unwrap();
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    for round in 0..40 {
        put(&file, &right);
        let ticket = heard.shelf.load(0);
        std::thread::sleep(Duration::from_micros(100 * (round % 20)));
        let mut open = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        if round % 2 == 0 {
            open.write_all(&right[44..500_000]).unwrap();
        } else {
            open.set_len(right.len() as u64 / 2).unwrap();
        }
        heard.wait("open or refused", |told| match told {
            Told::Load { ticket: own, step: Step::Open(_) | Step::Refused { .. } } if *own == ticket => Some(()),
            _ => None,
        });
        heard.quiet();
        let steps = heard.steps(ticket);
        let track =
            steps.iter().find_map(|step| if let Step::Open(open) = step { Some(open.track.clone()) } else { None });
        let Some(track) = track else { continue };
        assert!(steps.iter().any(|step| matches!(step, Step::End { .. })));
        if has_bars(&heard, ticket) {
            // All of the right file was read before.
            assert_eq!(track.decoded(), 40 * u64::from(RATE), "round {round}");
        }
    }
}

#[test]
fn what_is_no_file_any_more_is_refused_and_the_next_song_plays() {
    let folder = Folder::new();
    let library = stick(&folder.0, (0..5).map(song).collect());
    let file = |id: usize| decks_store::music(&folder.0, &library.songs[id]);
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    for id in 0..4 {
        std::fs::remove_file(file(id)).unwrap();
    }
    std::fs::write(file(0), b"").unwrap();
    std::fs::create_dir(file(1)).unwrap();
    pipe(&file(2));
    // Nothing is in the place of the fourth.
    for id in 0..4 {
        let ticket = heard.shelf.load(id);
        println!("{id}: {}", heard.refused(ticket));
    }
    let (ticket, _) = load(&mut heard, 4);
    assert!(has_bars(&heard, ticket));
}

#[test]
fn two_hundred_fast_choices_leave_the_last_one() {
    let folder = Folder::new();
    stick(&folder.0, (0..5).map(song).collect());
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    let mut last = 0;
    for n in 0..200_u32 {
        std::thread::sleep(Duration::from_millis(u64::from(n % 7)));
        last = heard.shelf.load(n % 5);
    }
    assert_eq!(heard.opened(last).song.title, "Song 4");
    heard.quiet();
    assert!(has_bars(&heard, last));
}

#[test]
fn a_stick_that_is_pulled_and_put_back_within_300_ms() {
    let folder = Folder::new();
    let (top, away) = (folder.at("STICK"), folder.at("away"));
    stick(&top, vec![song(0), song(1)]);
    let mut heard = Heard::new(Some(Place::Stick(top.clone())));
    heard.ready();
    for round in 0..12 {
        let ticket = heard.shelf.load(round % 2);
        std::fs::rename(&top, &away).unwrap();
        std::thread::sleep(Duration::from_millis(u64::from(round) * 25));
        // Without a stick, a choice is refused. It never opens later.
        let without = heard.shelf.load((round + 1) % 2);
        std::thread::sleep(Duration::from_millis(5));
        std::fs::rename(&away, &top).unwrap();
        heard.quiet();
        assert!(heard.steps(ticket).len() + heard.steps(without).len() > 0);
        // Then it is there again, whether the shelf has noticed or not.
        std::thread::sleep(Duration::from_millis(700));
        heard.quiet();
        let gone = heard.all.iter().rev().find_map(|told| match told {
            Told::News(News::Source(source)) => Some(matches!(source, Source::Ready { .. })),
            _ => None,
        });
        assert_eq!(gone, Some(true), "round {round}");
        let (ticket, opened) = load(&mut heard, 0);
        assert!(has_bars(&heard, ticket) && opened.song.title == "Song 0");
    }
}
