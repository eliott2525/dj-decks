//! Files that nobody prepared, and what goes wrong while a track is being loaded.

mod common;

use common::{Folder, Heard, RATE, pipe, song, stick, wav};
use deck_catalogue::{Group, News, Source, What};
use deck_shelf::{Place, Step, Told};
use decks_wave::Wave;
use std::sync::Arc;
use std::time::Instant;

fn id3(frames: &[(&str, &str)]) -> Vec<u8> {
    let mut inside = Vec::new();
    for (name, text) in frames {
        inside.extend(name.as_bytes());
        inside.extend((text.len() as u32 + 1).to_be_bytes());
        inside.extend([0, 0, 3]);
        inside.extend(text.as_bytes());
    }
    let size = inside.len() as u32;
    let mut tags = b"ID3\x03\x00\x00".to_vec();
    tags.extend([21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8));
    tags.extend(inside);
    tags
}

fn tagged(mut wav: Vec<u8>, frames: &[(&str, &str)]) -> Vec<u8> {
    let tags = id3(frames);
    wav.extend(b"id3 ");
    wav.extend((tags.len() as u32).to_le_bytes());
    wav.extend(tags);
    wav
}

#[test]
fn a_folder_shows_its_files_first_and_then_their_names() {
    let folder = Folder::new();
    std::fs::create_dir_all(folder.at("b/deep")).unwrap();
    let long = "x".repeat(3_000);
    let short = wav(1.0, 120.0, 0.0, RATE);
    let tags = [("TIT2", "Late\tLight"), ("TPE1", "Ivo"), ("TBPM", "126.5"), ("TKEY", "Am"), ("TCON", "House")];
    std::fs::write(folder.at("01 plain.wav"), &short).unwrap();
    std::fs::write(folder.at("02 tagged.wav"), tagged(short.clone(), &tags)).unwrap();
    std::fs::write(
        folder.at("b/03 long.WAV"),
        tagged(short.clone(), &[("TIT2", &long), ("TBPM", "-3"), ("TKEY", "?")]),
    )
    .unwrap();
    std::fs::write(folder.at("b/deep/04 broken.mp3"), b"this is no music").unwrap();
    std::fs::write(folder.at("notes.txt"), b"hello").unwrap();
    std::fs::write(folder.at("._01 plain.wav"), b"macOS writes these").unwrap();
    pipe(&folder.at("pipe.mp3"));
    std::os::unix::fs::symlink(folder.at("b"), folder.at("link to b")).unwrap();
    std::os::unix::fs::symlink(&folder.0, folder.at("b/round and round")).unwrap();
    std::os::unix::fs::symlink(folder.at("01 plain.wav"), folder.at("05 link.wav")).unwrap();

    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    let first = heard.songs();
    let titles =
        |all: &deck_catalogue::Catalogue| all.songs().iter().map(|song| song.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&first), ["01 plain", "02 tagged", "05 link", "03 long", "04 broken"]);
    heard.quiet();
    let last = heard.all.iter().rev().find_map(|told| match told {
        Told::News(News::Songs(songs)) => Some(songs.clone()),
        _ => None,
    });
    let last = last.unwrap();
    assert_eq!(titles(&last)[..3], ["01 plain", "Late Light", "05 link"]);
    let tagged = &last.songs()[1];
    assert_eq!((tagged.bpm, tagged.key.map(|key| key.wheel())), (Some(126.5), Some((8, 'A'))));
    assert_eq!((tagged.artist.as_str(), tagged.genre.as_str(), tagged.seconds), ("Ivo", "House", 1.0));
    let long = &last.songs()[3];
    assert_eq!((long.title.len(), long.bpm, long.key), (500, None, None));
    assert_eq!(
        last.names(Group::Playlist).iter().map(|name| name.words.as_str()).collect::<Vec<_>>(),
        ["b", "b / deep"]
    );
    assert_eq!(last.list(What::Behind { group: Group::Playlist, name: 1 }, None, false), [4]);

    let ticket = heard.shelf.load(4);
    heard.refused(ticket);
    heard.quiet();
}

#[test]
fn a_track_gets_its_waveform_and_its_beats_while_it_is_there() {
    for rate in [RATE, 48_000, 32_000, 22_050] {
        let folder = Folder::new();
        std::fs::write(folder.at("kick.wav"), wav(150.0, 126.0, 0.3, rate)).unwrap();
        let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
        heard.ready();
        let ticket = heard.shelf.load(0);
        let opened = heard.opened(ticket);
        assert!((opened.song.seconds - 150.0).abs() < 0.01 && opened.beats.is_none() && opened.first.is_none());
        heard.quiet();
        let whole = decks_wave::draw(&opened.track);
        let waves: Vec<Arc<Wave>> = heard
            .steps(ticket)
            .iter()
            .filter_map(|step| if let Step::Wave(wave) = step { Some(wave.clone()) } else { None })
            .collect();
        assert_eq!(**waves.last().unwrap(), whole);
        for wave in &waves {
            assert_eq!(wave.columns, whole.columns[..wave.columns.len()], "a piece is another one at {rate}");
            assert_eq!(wave.columns.len() as u64, wave.frames * 150 / u64::from(rate));
        }
        println!("{} pieces at {rate}", waves.len());
        let beats = heard.steps(ticket).into_iter().find_map(|step| match step {
            Step::Beats { bpm, beats, first } => Some((*bpm, beats.places()[0] / f64::from(rate), *first)),
            _ => None,
        });
        let (bpm, first, bar) = beats.unwrap();
        assert!(bpm == 126.0 && (first - 0.3).abs() < 0.01 && bar.is_none(), "{bpm} {first}");
        heard.shelf.small(0);
        heard.quiet();
        assert!(
            matches!(heard.all.last(), Some(Told::News(News::Small { columns: Some(columns), .. })) if columns.len() == 64)
        );
    }
}

/// Rule D8: a doubt of the finder keeps no beats back. Here a fifth of a second is missing near the end, so the last kicks
/// miss the grid of the others.
#[test]
fn a_track_gets_its_beats_also_when_the_finder_has_a_doubt() {
    const HEADER: usize = 44;
    let mut sound = wav(150.0, 126.0, 0.3, RATE);
    let (cut, long) = (HEADER + 130 * RATE as usize * 4, RATE as usize / 5 * 4);
    sound.drain(cut..cut + long);
    sound.resize(sound.len() + long, 0);
    let folder = Folder::new();
    std::fs::write(folder.at("cut.wav"), sound).unwrap();
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    let ticket = heard.shelf.load(0);
    let track = heard.opened(ticket).track;
    heard.quiet();
    let found = beat_finder::find(&track).unwrap();
    assert!(found.sure < 0.8, "this track must be a doubt: {found:?}");
    let beats = heard.steps(ticket).into_iter().find_map(|step| match step {
        Step::Beats { bpm, beats, first } => Some((*bpm, beats.places()[0] / f64::from(RATE), *first)),
        _ => None,
    });
    let (bpm, first, bar) = beats.expect("a doubt keeps no beats back");
    assert!(bpm == 126.0 && (first - 0.3).abs() < 0.01 && bar.is_none(), "{bpm} {first}");
}

#[test]
fn of_fifty_songs_only_the_last_one_counts() {
    let folder = Folder::new();
    stick(&folder.0, (0..5).map(song).collect());
    let mut heard = Heard::new(Some(Place::Stick(folder.0.clone())));
    heard.ready();
    let begun = Instant::now();
    let tickets: Vec<_> = (0..50).map(|n| heard.shelf.load(n % 5)).collect();
    println!("50 loads were asked for in {:?}", begun.elapsed());
    assert!(tickets.windows(2).all(|two| two[0] < two[1]));
    let last = tickets[49];
    assert_eq!(heard.opened(last).song.title, "Song 4");
    println!("the last one was there after {:?}", begun.elapsed());
    heard.quiet();
    let others = |told: &&Told| matches!(told, Told::Load { ticket, .. } if *ticket != last);
    assert_eq!(heard.all.iter().filter(others).count(), 0);

    // With a moment between them, each can come so far that it is on the deck. Nothing of it comes after the next one.
    let tickets: Vec<_> = (0..50)
        .map(|n| {
            std::thread::sleep(std::time::Duration::from_millis(n % 20));
            heard.shelf.load((n % 5) as u32)
        })
        .collect();
    heard.quiet();
    let mut on = 0;
    for told in &heard.all {
        let Told::Load { ticket, step } = told else { continue };
        if matches!(step, Step::Open(_)) {
            assert!(*ticket > on);
            on = *ticket;
        }
        assert_eq!(*ticket, on);
    }
    assert_eq!(on, tickets[49]);
}

#[test]
fn a_track_on_the_deck_goes_on_when_the_next_one_cant_be_played() {
    let folder = Folder::new();
    std::fs::write(folder.at("a.wav"), wav(300.0, 126.0, 0.3, RATE)).unwrap();
    std::fs::write(folder.at("b.wav"), b"no music").unwrap();
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    let good = heard.shelf.load(0);
    heard.opened(good);
    let bad = heard.shelf.load(1);
    heard.refused(bad);
    heard.quiet();
    let steps = heard.steps(good);
    assert!(steps.iter().any(|step| matches!(step, Step::End { whole: true })));
    assert!(steps.iter().any(|step| matches!(step, Step::Beats { .. })));
}

#[test]
fn a_file_that_is_cut_plays_as_far_as_it_goes() {
    let folder = Folder::new();
    let mut half = wav(40.0, 126.0, 0.3, RATE);
    half.truncate(half.len() / 2);
    std::fs::write(folder.at("half.wav"), half).unwrap();
    std::fs::write(folder.at("empty.wav"), b"").unwrap();
    std::fs::write(folder.at("short.wav"), wav(0.01, 120.0, 0.0, RATE)).unwrap();
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    let ticket = heard.shelf.load(1);
    let opened = heard.opened(ticket);
    heard.quiet();
    let ends: Vec<bool> = heard
        .steps(ticket)
        .iter()
        .filter_map(|step| if let Step::End { whole } = step { Some(*whole) } else { None })
        .collect();
    assert_eq!(ends, [false]);
    assert!((19.0..21.0).contains(&(opened.track.decoded() as f64 / f64::from(RATE))));
    let ticket = heard.shelf.load(0);
    heard.refused(ticket);
    let ticket = heard.shelf.load(2);
    heard.opened(ticket);
    let ticket = heard.shelf.load(77);
    heard.refused(ticket);
}

#[test]
fn the_folder_goes_while_a_track_loads() {
    let folder = Folder::new();
    let top = folder.at("music");
    std::fs::create_dir_all(&top).unwrap();
    for n in 0..20 {
        std::fs::write(top.join(format!("{n}.wav")), wav(60.0, 126.0, 0.3, RATE)).unwrap();
    }
    let mut heard = Heard::new(Some(Place::Folder(top.clone())));
    heard.songs();
    let ticket = heard.shelf.load(3);
    heard.opened(ticket);
    std::fs::remove_dir_all(&top).unwrap();
    heard.source("gone", |source| matches!(source, Source::Gone { .. }));
    heard.quiet();
    assert!(heard.steps(ticket).iter().any(|step| matches!(step, Step::End { .. })));
    let ticket = heard.shelf.load(4);
    heard.refused(ticket);
}

#[test]
fn an_empty_folder_is_ready_with_nothing() {
    let folder = Folder::new();
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    heard.quiet();
    heard.shelf.cover(0);
    heard.shelf.small(0);
    heard.quiet();
}

#[test]
fn the_list_takes_the_tempo_that_was_found() {
    let folder = Folder::new();
    std::fs::create_dir(folder.at("Set")).unwrap();
    std::fs::write(folder.at("Set/a.wav"), wav(60.0, 126.0, 0.3, RATE)).unwrap();
    std::fs::write(folder.at("Set/b.wav"), wav(5.0, 126.0, 0.3, RATE)).unwrap();
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    let ticket = heard.shelf.load(0);
    heard.opened(ticket);
    heard.quiet();
    let last = heard.all.iter().rev().find_map(|told| match told {
        Told::News(News::Songs(songs)) => Some(songs.clone()),
        _ => None,
    });
    let last = last.unwrap();
    assert_eq!((last.songs()[0].bpm, last.songs()[1].bpm), (Some(126.0), None));
    let sets = last.names(Group::Playlist);
    assert_eq!((sets.len(), sets[0].words.as_str(), sets[0].many), (1, "Set", 2));
}

#[test]
fn a_file_that_says_something_impossible_takes_no_memory() {
    let folder = Folder::new();
    // Where the header says how many samples a second there are.
    for (i, rate) in [0_u32, 1, 3_999, 768_001, 10_000_000, u32::MAX].into_iter().enumerate() {
        let mut sound = wav(3.0, 126.0, 0.3, RATE);
        sound[24..28].copy_from_slice(&rate.to_le_bytes());
        std::fs::write(folder.at(&format!("{i}.wav")), sound).unwrap();
    }
    let mut heard = Heard::new(Some(Place::Folder(folder.0.clone())));
    heard.ready();
    for id in 0..6 {
        let ticket = heard.shelf.load(id);
        heard.refused(ticket);
    }
}
