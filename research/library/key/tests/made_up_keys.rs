//! Rules 1 to 4 of `../../SPEC.md` on made-up music. Real music is in `../examples/exam.rs`.

mod made_up;

use deck_core::{Frame, SILENCE, Track};
use library_key::{SURE, find};
use library_types::Key;
use made_up::{Noise, Song};

fn key_of(song: Song) -> Option<Key> {
    find(&song.track()).map(|found| found.key)
}

/// Fails with the whole list, because one wrong song says little.
fn all_right(songs: impl Iterator<Item = Song>) {
    let wrong: Vec<String> = songs
        .filter_map(|song| {
            let found = key_of(song);
            (found != Some(song.key)).then(|| format!("{song:?} gave {found:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn all_24_keys_with_drums() {
    all_right(Key::all().zip(0..).map(|(key, seed)| Song::new(key, seed)));
}

#[test]
fn a_tuning_up_to_40_cents_off_changes_nothing() {
    all_right(Key::all().zip(0..).flat_map(|(key, seed)| {
        [-40.0, -25.0, 25.0, 40.0].map(|cents| Song { cents, seconds: 8.0, ..Song::new(key, seed) })
    }));
}

#[test]
fn three_rates_give_the_same() {
    for (key, seed) in Key::all().zip(0..).step_by(3) {
        let found = [44_100, 48_000, 96_000].map(|rate| {
            find(&Song { rate, seconds: 16.0, ..Song::new(key, seed) }.track()).expect("a key at each rate")
        });
        assert!(found.iter().all(|f| f.key == key), "{key}: {found:?}");
        assert!(found.iter().all(|f| (f.sure - found[0].sure).abs() < 0.05), "{key}: {found:?}");
    }
}

#[test]
fn volume_and_silence_before_change_nothing() {
    for (key, seed) in Key::all().zip(0..).step_by(5) {
        let song = Song { seconds: 16.0, ..Song::new(key, seed) }.frames();
        let first = find(&Track::from_frames(44_100, &song)).expect("a key");
        let quiet: Vec<Frame> = song.iter().map(|f| f.map(|x| 0.5 * x)).collect();
        assert_eq!(find(&Track::from_frames(44_100, &quiet)), Some(first), "half the volume");
        for silent in [1, 12_345, 200_000] {
            let mut later = vec![SILENCE; silent];
            later.extend(&song);
            assert_eq!(find(&Track::from_frames(44_100, &later)), Some(first), "{silent} silent frames");
        }
    }
}

#[test]
fn some_noise_does_no_harm() {
    all_right(Key::all().zip(0..).map(|(key, seed)| Song { noise: 0.1, ..Song::new(key, seed) }));
}

#[test]
fn no_notes_no_key() {
    let none = |what: &str, frames: &[Frame]| {
        assert_eq!(find(&Track::from_frames(44_100, frames)), None, "{what}");
    };
    none("nothing", &[]);
    none("silence", &vec![SILENCE; 441_000]);
    let key = Key::new(9, true);
    none("less than 2 seconds", &Song { seconds: 1.95, ..Song::new(key, 0) }.frames());
    for seed in 0..10 {
        let song = Song { notes: 0.0, ..Song::new(key, seed) };
        none("only drums", &song.frames());
        none("only noise", &Song { drums: 0.0, noise: 0.5, seconds: 5.0 + 5.0 * seed as f64, ..song }.frames());
        // Each number leans on the one before, so the low sounds are the loudest.
        let (mut noise, mut low) = (Noise(seed), 0.0);
        let brown: Vec<Frame> = (0..882_000)
            .map(|_| {
                low = 0.99 * low + 0.03 * noise.next();
                [low as f32; 2]
            })
            .collect();
        none("only low noise", &brown);
    }
}

#[test]
fn two_seconds_are_enough() {
    let song = Song { seconds: 2.0, drums: 0.0, ..Song::new(Key::new(9, true), 0) };
    assert!(find(&song.track()).is_some());
}

/// One note alone has no major or minor. We say its minor key, because most of the real tracks are in minor. We aren't
/// sure of a pure tone. A low note with overtones can still pass for a chord: with four of them, 24 of 84 notes were
/// "sure".
#[test]
fn one_note_alone_gives_its_minor_key() {
    for semitone in 0..12 {
        let hz = 110.0 * (f64::from(semitone) / 12.0).exp2();
        let frames: Vec<Frame> = (0..441_000)
            .map(|i| [(0.3 * (std::f64::consts::TAU * hz * f64::from(i) / 44_100.0).sin()) as f32; 2])
            .collect();
        let found = find(&Track::from_frames(44_100, &frames)).expect("a note");
        assert_eq!(found.key, Key::new(9 + semitone, true), "{hz} Hz");
        assert!(found.sure < SURE, "{hz} Hz: {found:?}");
    }
}
