//! A stick that our Mac app wrote: what is on it, that it goes and comes back, and that it can't be read.

mod common;

use common::{Folder, Heard, RATE, pipe, song, stick, wav};
use deck_catalogue::{Group, News, Source, SourceKind, What};
use deck_shelf::{Place, Step, Told};
use decks_store::Ready;
use decks_types::{Correction, Device, Grid, Key, Stamp};
use std::time::{Duration, Instant};

#[test]
fn a_prepared_song_brings_everything() {
    let folder = Folder::new();
    let top = folder.at("RED STICK");
    let library = stick(&top, vec![song(0), song(5)]);
    // The owner corrected the second song on a player.
    let correction = |what, count| Correction {
        id: library.songs[1].id,
        what,
        stamp: Stamp { count, by: Device(7) },
        replaces: vec![],
        decoder: 1,
    };
    let ready = Ready::test_folder(&top).unwrap();
    let right = Grid { bpm: 125.0, first: 1.25 + 2.0 * 60.0 / 125.0, bar: true };
    decks_store::corrections::add(&ready, &correction(decks_types::What::Grid(Some(right)), 1)).unwrap();
    decks_store::corrections::add(&ready, &correction(decks_types::What::Key(Key::parse("1B")), 2)).unwrap();

    let mut heard = Heard::new(Some(Place::Stick(top.clone())));
    let reading = heard.source("reading", |_| true);
    assert_eq!(reading, Source::Reading { name: "RED STICK".into(), kind: SourceKind::Prepared, songs: 0 });
    let songs = heard.songs();
    heard.ready();
    assert_eq!(songs.songs()[0].title, "Song 0");
    assert_eq!((songs.songs()[1].key, songs.songs()[1].added), (Key::parse("1B"), Some(20_000)));
    assert_eq!(songs.list(What::Behind { group: Group::Playlist, name: 0 }, None, false), [1, 0]);

    for (id, bpm) in [(0, 120.0), (1, 125.0)] {
        let ticket = heard.shelf.load(id);
        let opened = heard.opened(ticket);
        assert_eq!(opened.song, songs.songs()[id as usize]);
        assert_eq!(opened.wave.as_ref().unwrap().columns.len(), 40 * 150);
        heard.quiet();
        let steps = heard.steps(ticket);
        assert!(steps.iter().any(|step| matches!(step, Step::End { whole: true })));
        // On a slow computer, the beats come a moment later.
        let later = steps.iter().find_map(|step| match step {
            Step::Beats { bpm, beats, first } => Some((Some(*bpm), beats.clone(), *first)),
            _ => None,
        });
        let (found, beats, own) =
            later.unwrap_or_else(|| (opened.song.bpm, opened.beats.clone().unwrap(), opened.first));
        assert_eq!(found, Some(bpm));
        // `first` counts from the first beat that is inside the track. It must be a whole number of bars from 1.25 s, or from
        // where the owner moved it.
        let bar = beats.places()[own.unwrap() as usize] / f64::from(RATE);
        let away = ((1.25 + if id == 1 { 0.96 } else { 0.0 }) - bar) / (240.0 / bpm);
        assert!((away - away.round()).abs() < 1e-6, "{id}: {own:?} {bar}");
        assert!(!steps.iter().any(|step| matches!(step, Step::Wave(_))), "the waveform was drawn again");
    }
}

#[test]
fn the_beats_of_another_file_dont_count() {
    let folder = Folder::new();
    let library = stick(&folder.0, vec![song(0), song(1)]);
    // The same length, and other music: 128 in place of 120.
    std::fs::write(decks_store::music(&folder.0, &library.songs[0]), wav(40.0, 128.0, 0.5, RATE)).unwrap();
    // Another length.
    std::fs::write(decks_store::music(&folder.0, &library.songs[1]), wav(30.0, 128.0, 0.5, RATE)).unwrap();
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    for id in [0, 1] {
        let ticket = heard.shelf.load(id);
        let opened = heard.opened(ticket);
        assert!(opened.beats.is_none());
        heard.quiet();
        // Then it is a file that nobody prepared.
        let beats: Vec<(f64, Option<u32>)> = heard
            .steps(ticket)
            .iter()
            .filter_map(|step| if let Step::Beats { bpm, first, .. } = step { Some((*bpm, *first)) } else { None })
            .collect();
        assert_eq!(beats, [(128.0, None)]);
        let wave = heard.steps(ticket).into_iter().rev().find_map(|step| match step {
            Step::Wave(wave) => Some(wave.clone()),
            _ => None,
        });
        assert_eq!(*wave.unwrap(), decks_wave::draw(&opened.track));
    }
}

#[test]
fn it_goes_and_comes_back() {
    let folder = Folder::new();
    let (top, away) = (folder.at("STICK"), folder.at("away"));
    stick(&top, vec![song(0), song(1)]);
    let mut heard = Heard::new(Some(Place::Stick(top.clone())));
    let before = heard.songs();
    heard.ready();
    let ticket = heard.shelf.load(0);
    heard.opened(ticket);
    for _ in 0..2 {
        std::fs::rename(&top, &away).unwrap();
        let pulled = Instant::now();
        heard.source("gone", |source| matches!(source, Source::Gone { name, .. } if name == "STICK"));
        assert!(pulled.elapsed() < Duration::from_secs(1), "{:?}", pulled.elapsed());
        let ticket = heard.shelf.load(1);
        heard.refused(ticket);
        std::fs::rename(&away, &top).unwrap();
        assert_eq!(heard.songs().songs(), before.songs());
        heard.ready();
        let ticket = heard.shelf.load(1);
        heard.opened(ticket);
    }
}

#[test]
fn it_counts_as_gone_when_reading_gives_errors() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    stick(&folder.0, vec![song(0)]);
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    let decks = folder.at("DECKS");
    let may = |mode| std::fs::set_permissions(&decks, std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o000);
    if std::fs::read_dir(&decks).is_ok() {
        // The person who runs this may read everything.
        return may(0o755);
    }
    heard.source("gone", |source| matches!(source, Source::Gone { .. }));
    may(0o755);
    heard.ready();
}

#[test]
fn what_cant_be_read_says_why() {
    let folder = Folder::new();
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    let why = heard.source("unreadable", |source| matches!(source, Source::Unreadable { .. }));
    assert!(matches!(why, Source::Unreadable { why, .. } if why == "There is no library on this stick."));
    heard.quiet();
    // The Mac was still writing it.
    stick(&folder.0, vec![song(0)]);
    heard.ready();

    let mut nothing = Heard::new(Some(Place::Stick(folder.at("nowhere"))));
    nothing.source("none", |source| *source == Source::None);
    nothing.quiet();
}

#[test]
fn a_stick_is_found_where_the_computer_puts_it() {
    let folder = Folder::new();
    let (media, first, second) = (folder.at("media"), folder.at("media/me/B"), folder.at("media/me/C"));
    std::fs::create_dir_all(folder.at("media/me/A camera/DCIM")).unwrap();
    let mut heard = Heard::new(Some(Place::Watch(vec![folder.at("nowhere"), media])));
    heard.source("none", |source| *source == Source::None);
    heard.quiet();
    stick(&folder.at("made"), vec![song(0)]);
    std::fs::rename(folder.at("made"), &first).unwrap();
    assert_eq!(heard.songs().songs()[0].title, "Song 0");
    heard.source("ready", |source| matches!(source, Source::Ready { name, .. } if name == "B"));
    stick(&folder.at("made"), vec![song(1)]);
    std::fs::rename(folder.at("made"), &second).unwrap();
    std::fs::remove_dir_all(&first).unwrap();
    heard.source("gone", |source| matches!(source, Source::Gone { name, .. } if name == "B"));
    assert_eq!(heard.songs().songs()[0].title, "Song 1");
    heard.source("ready", |source| matches!(source, Source::Ready { name, .. } if name == "C"));
}

#[test]
fn another_source_doesnt_stop_the_track() {
    let folder = Folder::new();
    stick(&folder.at("one"), vec![song(0)]);
    stick(&folder.at("two"), vec![song(1)]);
    let mut heard = Heard::new(Some(Place::Stick(folder.at("one"))));
    heard.ready();
    let ticket = heard.shelf.load(0);
    heard.shelf.cover(0);
    heard.shelf.open(Some(Place::Stick(folder.at("two"))));
    assert_eq!(heard.songs().songs()[0].title, "Song 1");
    heard.quiet();
    assert!(heard.steps(ticket).iter().any(|step| matches!(step, Step::End { whole: true })));
    heard.shelf.open(None);
    heard.quiet();
    let last = heard.all.iter().rev().find_map(|told| match told {
        Told::News(News::Source(source)) => Some(source.clone()),
        _ => None,
    });
    assert_eq!(last, Some(Source::None));
    let ticket = heard.shelf.load(0);
    heard.refused(ticket);
}

#[test]
fn small_waveforms_come_from_the_stick() {
    let folder = Folder::new();
    stick(&folder.0, vec![song(0), song(1)]);
    std::fs::remove_dir_all(folder.at("DECKS/WAVES/01")).unwrap();
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    for (id, there) in [(0, false), (1, true)] {
        heard.shelf.small(id);
        let columns = heard.wait("small", |told| match told {
            Told::News(News::Small { song, columns }) if *song == id => Some(columns.clone()),
            _ => None,
        });
        assert_eq!(columns.map(|columns| columns.len()), there.then_some(64));
    }
}

#[test]
fn a_stick_that_never_answers_stops_nobody() {
    let folder = Folder::new();
    let library = stick(&folder.0, vec![song(0), song(1)]);
    let stuck = decks_store::music(&folder.0, &library.songs[0]);
    std::fs::remove_file(&stuck).unwrap();
    pipe(&stuck);
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    let quick = |begun: Instant| assert!(begun.elapsed() < Duration::from_millis(50), "{:?}", begun.elapsed());
    let begun = Instant::now();
    let ticket = heard.shelf.load(0);
    quick(begun);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!heard.shelf.quiet() && heard.steps(ticket).is_empty());
    let begun = Instant::now();
    heard.shelf.told();
    heard.shelf.cover(0);
    heard.shelf.small(0);
    let other = heard.shelf.load(1);
    quick(begun);
    heard.opened(other);
    heard.quiet();
    heard.shelf.load(0);
    let begun = Instant::now();
    heard.shelf.open(None);
    drop(heard);
    quick(begun);
}
