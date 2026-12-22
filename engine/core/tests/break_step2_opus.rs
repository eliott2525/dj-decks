//! The attack on step 2 (loops), on the engine alone: the edge of the decoded part, and long counts of laps.

use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Loop, MAX_FRAMES, Press, Stamped, State, Track, frames_in};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate. A track started at output frame 0 has its frame `p` at output frame `p + 88`.
const S: u64 = 88;

fn press(deck: &mut Engine, at: u64, heard: u64, press: Press) {
    assert!(deck.press(Stamped { press, at, heard }).is_ok(), "the deck refused a press");
}

fn render(deck: &mut Engine, frames: u64) -> Vec<Frame> {
    let mut out = vec![[f32::NAN; 2]; frames as usize];
    for block in out.chunks_mut(256) {
        deck.render(block);
    }
    out
}

/// A deck that plays a constant sound of 0.5 from output frame 0. Only the first [`CHUNK`] is decoded, and the writer
/// keeps the length unknown.
fn half_decoded() -> (Engine, deck_core::TrackWriter) {
    let (mut writer, track) = Track::new(R, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    let mut deck = Engine::new(R);
    press(&mut deck, 0, 0, Press::Load(Loaded { track, beats: Arc::default() }));
    press(&mut deck, 0, 0, Press::Play);
    (deck, writer)
}

/// Rule 24: "When the decoded part is about to run out, the engine falls to silence over its last 10 ms." The fall may
/// only be cut "when a press leaves less room than its own fall needs". Here Loop out comes 100 frames after the end of
/// the loop, and 484 decoded frames are left for the old lap: more than the 441 of a fall. The old lap must not stop at
/// once, from most of its volume, in the middle of the blend.
#[test]
fn a_late_loop_out_near_the_end_of_the_decoded_part_does_not_cut_the_old_lap() {
    let (mut deck, _writer) = half_decoded();
    press(&mut deck, 5000 + S, 5000 + S, Press::LoopIn);
    press(&mut deck, 15_900 + S, 15_800 + S, Press::LoopOut);
    let sound = render(&mut deck, 20_000);
    assert_eq!(deck.status().looping, Some(Loop { start: 5000, length: 10_800.0 }));
    // The start of the track is a step of its own, so only the sound from the press on counts. The steepest step of a fall
    // from 0.5 in 10 ms is about 0.002.
    let from = (15_900 + S) as usize;
    let steps = sound[from..].windows(2).map(|two| (two[1][0] - two[0][0]).abs());
    let (at, step) = steps.enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let missing = deck.status().missing;
    assert!(step < 0.01, "a step of {step}, {at} frames after the press ({missing} frames counted as missing)");
}

/// Rule 24: after a hole the sound "comes back as soon as 50 ms are decoded ahead of the position", with one rise of 2 ms.
/// Here the deck is silent past the decoded part when Loop out takes it back to a place with 340 ms decoded ahead. From
/// there on nothing new runs out: the old lap was silent already. So the new lap rises once, and never falls again.
#[test]
fn a_loop_out_in_a_hole_brings_the_sound_back_once() {
    let (mut deck, _writer) = half_decoded();
    press(&mut deck, 1000 + S, 1000 + S, Press::LoopIn);
    let at = 17_300 + S;
    press(&mut deck, at, 17_000 + S, Press::LoopOut);
    render(&mut deck, at);
    let sound = render(&mut deck, 2500);
    assert_eq!(deck.status().looping, Some(Loop { start: 1000, length: 16_000.0 }));
    let mut loudest = 0.0_f32;
    let mut drops = 0;
    let mut falling = false;
    for frame in &sound {
        loudest = loudest.max(frame[0]);
        let down = frame[0] < 0.5 * loudest && loudest > 0.01;
        drops += usize::from(down && !falling);
        falling = down;
    }
    assert_eq!(drops, 0, "the sound came back and fell again {drops} times in the first {} frames", sound.len());
}

/// Rule 30, calculated with whole numbers: `length` is in 1024ths of a frame.
fn behind(lap: u64, length: u64) -> u64 {
    (lap * length + 512) / 1024
}

/// Loops for `laps` laps of about `whole` frames, far into a track. Compares the position after each block, and the sound
/// when the rates are the same, with a calculation in whole numbers. `part` is how far the first beat is after `START`, in
/// 1024ths of a frame, so the length isn't whole.
fn long_loop(file: u32, card: u32, whole: u64, part: u64, laps: u64) {
    const START: u64 = 200_000_000;
    // Every frame of the piece says its place in it.
    let piece: Vec<Frame> = (0..CHUNK).map(|i| [(i + 1) as f32 / CHUNK as f32, 0.25]).collect();
    let track = Track::repeating(file, &piece, MAX_FRAMES as usize / CHUNK);
    // Before the first beat, half a beat is half the first gap. So quantize takes a paused deck from 0 to the first beat.
    let first = START as f64 + part as f64 / 1024.0;
    let beats = Arc::new(Beats::new([first, 3.0 * first]));
    let mut deck = Engine::new(card);
    press(&mut deck, 0, 0, Press::Load(Loaded { track, beats }));
    press(&mut deck, 0, 0, Press::Quantize(true));
    press(&mut deck, 0, 0, Press::LoopIn);
    render(&mut deck, 1);
    assert_eq!(deck.status().position, START as f64, "quantize didn't take the deck to the first beat");
    let begin = 1 + frames_in(2.0, card);
    let out = begin + whole * u64::from(card) / u64::from(file) + 1;
    press(&mut deck, 1, 1, Press::Quantize(false));
    press(&mut deck, 1, 1, Press::Play);
    press(&mut deck, out, out, Press::LoopOut);
    let mut n = 1;
    let mut block = [[0.0; 2]; 251];
    while n <= out {
        deck.render(&mut block);
        n += block.len() as u64;
    }
    let on = deck.status().looping.expect("a loop is on");
    let length = (on.length * 1024.0) as u64;
    assert_eq!(length as f64 / 1024.0, on.length);
    assert_ne!(length % 1024, 0, "the length of the loop is whole");
    let until = begin + (on.length * laps as f64 * f64::from(card) / f64::from(file)) as u64;
    let blend = (0.04 * f64::from(card)).min(on.length / 2.0 * f64::from(card) / f64::from(file)) as u64;
    let mut checked = 0;
    while n < until {
        // The straight place, relative to the start, in 1/card of a track frame.
        let straight = u128::from(n - begin) * u128::from(file);
        let whole = (straight / u128::from(card)) as u64;
        let lap = (whole.saturating_sub(2) * 1024 / length..).find(|k| behind(k + 1, length) > whole).unwrap();
        let wanted = (whole - behind(lap, length)) as f64
            + (straight % u128::from(card)) as f64 / f64::from(card)
            + START as f64;
        let status = deck.status();
        assert_eq!((status.frame, status.state), (n, State::Playing));
        assert!((status.position - wanted).abs() < 1e-6, "lap {lap}: at {}, not {wanted}", status.position);
        deck.render(&mut block);
        if file == card && whole + blend < behind(lap + 1, length) && n > out + blend {
            assert_eq!(block[0], piece[wanted as usize % CHUNK], "lap {lap}, output frame {n}");
            checked += 1;
        }
        n += block.len() as u64;
    }
    assert!(file != card || checked > laps / 10, "only {checked} frames were compared");
}

/// Rule 30, with 10,000 laps of 20 ms and a length that isn't whole, more than an hour into the track.
#[test]
fn ten_thousand_short_laps_late_in_a_long_track_stay_on_their_places() {
    long_loop(R, R, 882, 333, 10_000);
}

/// Rule 30, with a file of 192 kHz on a card of 44.1 kHz.
#[test]
fn a_thousand_laps_of_a_192_khz_file_stay_on_their_places() {
    long_loop(192_000, R, 3841, 333, 1000);
}

/// Rule 30, with a file of 8 kHz on a card of 44.1 kHz.
#[test]
fn ten_thousand_laps_of_an_8_khz_file_stay_on_their_places() {
    long_loop(8000, R, 161, 333, 10_000);
}
