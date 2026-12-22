//! Attacks on the deck of step 1: the rate converter, and a card that changes its rate. The attacks on the time of a block
//! are in the file of the same name in `bench`, because nothing here may look at a clock.

use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, START_MS, Stamped, State, Track, frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;

fn load(deck: &mut Engine, track: &Arc<Track>) {
    press(deck, Press::Load(Loaded { track: track.clone(), beats: Arc::new(Beats::default()) }), 0);
}

/// Presses `after` frames after the next frame to be made.
fn press(deck: &mut Engine, press: Press, after: u64) {
    let at = deck.status().frame + after;
    deck.press(Stamped { press, at, heard: at }).unwrap();
}

fn play(deck: &mut Engine, frames: usize) -> Vec<Frame> {
    let mut out = vec![[f32::NAN; 2]; frames];
    deck.render(&mut out);
    out
}

fn note(rate: u32, frames: usize, hz: f64, level: f64) -> Vec<Frame> {
    let turn = |i: usize| TAU * hz * i as f64 / f64::from(rate);
    (0..frames).map(|i| [(level * turn(i).sin()) as f32, (level * turn(i).cos()) as f32]).collect()
}

/// How loud the note `hz` is on the left side, in dB. 0 is full volume. Other notes are kept out by a window.
fn loudness(sound: &[Frame], rate: u32, hz: f64) -> f64 {
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for (i, frame) in sound.iter().enumerate() {
        let w = (std::f64::consts::PI * i as f64 / sound.len() as f64).sin().powi(6);
        let turn = TAU * hz * i as f64 / f64::from(rate);
        re += w * f64::from(frame[0]) * turn.cos();
        im += w * f64::from(frame[0]) * turn.sin();
        all += w;
    }
    20.0 * (2.0 * re.hypot(im) / all).log10()
}

/// Half a second of a file, played on a card with another rate, without the first 50 ms.
fn converted(track: &Arc<Track>, card: u32) -> Vec<Frame> {
    let mut deck = Engine::new(card);
    load(&mut deck, track);
    press(&mut deck, Press::Play, 0);
    play(&mut deck, frames_in(50.0, card) as usize);
    play(&mut deck, frames_in(500.0, card) as usize)
}

/// Pairs of file and card, from the usual ones to a 192 kHz card.
const PAIRS: [(u32, u32); 6] =
    [(96_000, 44_100), (192_000, 48_000), (44_100, 96_000), (192_000, 96_000), (44_100, 192_000), (96_000, 192_000)];

/// "At normal speed with nothing pressed, the output is exactly the file, bit for bit." A track of 44.1 kHz plays on a
/// 48 kHz card, and then the owner goes to a 44.1 kHz card. The position is between two frames at that moment, and it
/// stays there: from then on every frame goes through the converter, until the next Pause.
#[test]
fn a_card_at_the_rate_of_the_file_plays_exactly_the_file_after_a_change() {
    let sound = note(44_100, 88_200, 20_000.0, 0.9);
    let track = Track::from_frames(44_100, &sound);
    let mut deck = Engine::new(48_000);
    load(&mut deck, &track);
    press(&mut deck, Press::Play, 0);
    play(&mut deck, 5_001);
    deck.set_rate(44_100);
    let place = deck.status().position;

    let out = play(&mut deck, 44_100);
    let out = &out[frames_in(START_MS, 44_100) as usize..];
    // Whichever way the place is rounded, all of the output should be the file from there.
    let wrong = |from: usize| out.iter().zip(&sound[from..]).filter(|(a, b)| a != b).count();
    let wrong = wrong(place.floor() as usize).min(wrong(place.ceil() as usize));
    let lost = loudness(out, 44_100, 20_000.0) - loudness(&sound[..out.len()], 44_100, 20_000.0);
    assert_eq!(
        wrong,
        0,
        "from {place}: {wrong} of {} frames are not in the file, 20 kHz changed by {lost:.2} dB",
        out.len()
    );
}

/// Plays each note of a file of `file` Hz on a card of `card` Hz, and names those that add a false note of -90 dB or more.
fn false_notes(file: u32, card: u32, notes: &[f64]) -> Vec<String> {
    let mut bad = Vec::new();
    for &hz in notes {
        let sound = converted(&Track::from_frames(file, &note(file, file as usize, hz, 1.0)), card);
        // Mirrored at half the lower rate of the two.
        let ghost = f64::from(file.min(card)) - hz;
        // The spec's target goes up to 20 kHz.
        if ghost > 20_000.0 {
            continue;
        }
        let level = loudness(&sound, card, ghost);
        if level >= -90.0 {
            bad.push(format!("{file} on {card}: {hz} Hz adds {ghost} Hz at {level:.1} dB"));
        }
    }
    bad
}

/// "Reading between two numbers uses a filter good enough to add no audible noise", and the target for noise on pure
/// notes is -90 dB. A file with a low rate gets false notes where the ear hears them.
#[test]
fn a_file_with_a_low_rate_gets_no_false_note() {
    let mut bad = false_notes(22_050, 44_100, &[8_000.0, 9_500.0, 10_000.0, 10_500.0]);
    bad.extend(false_notes(32_000, 44_100, &[13_000.0, 14_000.0, 15_000.0]));
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The filter "avoids false high notes when the step is bigger than 1", and the target for noise is -90 dB.
#[test]
fn a_note_just_too_high_for_the_card_makes_no_false_note() {
    let mut bad = false_notes(48_000, 44_100, &[22_500.0, 23_000.0, 23_900.0]);
    bad.extend(false_notes(96_000, 44_100, &[24_100.0, 24_500.0, 25_000.0, 30_000.0]));
    bad.extend(false_notes(88_200, 48_000, &[28_000.0, 30_000.0, 40_000.0]));
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Far into a long track a place has fewer digits left behind the point. The converter must stay as clean there. A card
/// of 1 Hz brings the deck 3 hours further in 10,800 frames, and then a usual card comes back.
#[test]
fn three_hours_into_a_track_the_converter_is_as_clean() {
    // A whole number of turns fits into the piece, so the note goes on without a seam.
    let turns = 171.0;
    let file = 96_000;
    let hz = turns * f64::from(file) / CHUNK as f64;
    let track = Track::repeating(file, &note(file, CHUNK, hz, 0.9), 65_000);
    let mut deck = Engine::new(44_100);
    load(&mut deck, &track);
    press(&mut deck, Press::Play, 0);
    play(&mut deck, 1_001);
    deck.set_rate(1);
    play(&mut deck, 3 * 3600);
    deck.set_rate(44_100);
    let from = deck.status().position;
    assert!(from > 3.0 * 3600.0 * f64::from(file));

    let out = play(&mut deck, 20_088);
    let rest = out[88..].iter().enumerate().map(|(i, frame)| {
        let place = from + i as f64 * f64::from(file) / 44_100.0;
        let turn = TAU * (place * turns / CHUNK as f64).fract();
        (f64::from(frame[0]) - 0.9 * turn.sin()).abs()
    });
    let rest = 20.0 * rest.fold(0.0, f64::max).log10();
    assert!(rest < -90.0, "{rest:.1} dB away from the note");
}

/// Silence must be exactly 0 through the converter, and a level that never moves must stay where it is.
#[test]
fn the_converter_keeps_silence_and_a_steady_level() {
    for (file, card) in PAIRS {
        let silent = converted(&Track::from_frames(file, &vec![SILENCE; file as usize]), card);
        assert!(silent.iter().all(|f| *f == SILENCE), "{file} on {card}");
        let steady = converted(&Track::from_frames(file, &vec![[1.0, -0.5]; file as usize]), card);
        let off = steady.iter().map(|f| (f[0] - 1.0).abs().max((f[1] + 0.5).abs())).fold(0.0, f32::max);
        assert!(off < 1e-6, "{file} on {card}: {off} off");
    }
}

/// A card can say it runs at any rate. The deck goes on, and never makes a bad number.
#[test]
fn strange_rates_make_no_bad_number() {
    for file in [1, 8_000, 192_000, u32::MAX] {
        let track = Track::from_frames(file, &note(48_000, 30_000, 440.0, 1.0));
        let mut deck = Engine::new(48_000);
        load(&mut deck, &track);
        for card in [0, 1, 7, 49, 50, 499, 8_000, 192_000, u32::MAX, 44_100] {
            deck.set_rate(card);
            for (n, size) in [1, 64, 513].into_iter().enumerate() {
                press(&mut deck, if n % 2 == 0 { Press::Play } else { Press::CueDown }, 0);
                press(&mut deck, Press::CueUp, 3);
                let out = play(&mut deck, size);
                assert!(out.iter().flatten().all(|v| v.is_finite() && v.abs() < 100.0), "{file} on {card}");
                let status = deck.status();
                assert!((0.0..=30_000.0).contains(&status.position), "{file} on {card}: {status:?}");
                assert_ne!(status.state, State::Empty);
            }
        }
    }
}
