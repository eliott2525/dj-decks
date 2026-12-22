//! Third attack on step 1: the rate converter, for every pair of rates that a file and a sound card can have.

use deck_core::{Deck, Engine, Frame, Loaded, Press, SILENCE, START_MS, Stamped, Track, frames_in};
use std::f64::consts::TAU;
use std::sync::Arc;

/// The usual rates, the low ones, and 24 kHz: wireless headphones use it while their microphone is on.
const RATES: [u32; 12] =
    [8000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// Plays `track` from its start on a card that had another rate before. The first frame given back is track frame 0.
fn play(track: Arc<Track>, card: u32, frames: usize) -> Vec<Frame> {
    let mut deck = Engine::new(if card == 48_000 { 44_100 } else { 48_000 });
    deck.set_rate(card);
    for press in [Press::Load(Loaded { track, beats: Default::default() }), Press::Play] {
        deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
    }
    let start = frames_in(START_MS, card) as usize;
    let mut out = vec![SILENCE; start + frames];
    // An odd size, so that the blocks end at any place between two frames of the file.
    out.chunks_mut(251).for_each(|block| deck.render(block));
    out.split_off(start)
}

/// SPEC.md: loudness within 0.1 dB, false notes and noise below -90 dB, and the places are exact. The sound is a click
/// without any note above the highest one that must pass, so its right value at each moment is known from its formula, without a
/// converter. A click that is a hundredth of a frame off, 0.1 dB too loud, or followed by an echo is found with the same
/// comparison. The left side has it between two frames of the file, and the right side has it upside down and later.
#[test]
fn a_click_comes_out_exactly_for_every_two_rates() {
    let mut bad = Vec::new();
    for file in RATES {
        for card in RATES {
            let (file_rate, card_rate) = (f64::from(file), f64::from(card));
            let top = (0.45 * file_rate.min(card_rate)).min(20_000.0);
            // At `top` this click is 108 dB below its low notes.
            let click = |seconds: f64| 0.9 * (-0.5 * (seconds * TAU * top / 5.0).powi(2)).exp();
            let place = [200.37, 300.81].map(|n| n / file_rate.min(card_rate));
            let right = |t: f64| [click(t - place[0]), -click(t - place[1])];
            let length = 600.0 / file_rate.min(card_rate);
            let sound: Vec<Frame> =
                (0..(length * file_rate) as usize).map(|i| right(i as f64 / file_rate).map(|x| x as f32)).collect();
            let out = play(Track::from_frames(file, &sound), card, (length * card_rate) as usize - 1);
            let worst = out
                .iter()
                .enumerate()
                .flat_map(|(i, got)| {
                    let want = right(i as f64 / card_rate);
                    [0, 1].map(|side| (f64::from(got[side]) - want[side]).abs())
                })
                .fold(0.0, f64::max);
            let worst = 20.0 * (worst / 0.9).max(1e-9).log10();
            if worst > -90.0 {
                bad.push(format!("{file} on {card}: {worst:.1} dB"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// SPEC.md: a note that is too high for the card may not come back as a wrong, lower note above -90 dB, up to 20 kHz. Here
/// are notes above half the rate of each slower card, from just above it to the highest note of the file.
#[test]
fn a_note_too_high_for_the_card_stays_away() {
    let mut bad = Vec::new();
    for file in RATES {
        for card in RATES.into_iter().filter(|&card| card < file) {
            let (file_rate, card_rate) = (f64::from(file), f64::from(card));
            let (half, highest) = (card_rate / 2.0, file_rate / 2.0);
            for part in [0.02, 0.1, 0.3, 0.6, 0.9] {
                let note = half + (highest - half) * part;
                let folded = (note / card_rate - (note / card_rate).round()).abs() * card_rate;
                // Above 20 kHz nobody hears it, and the lowest ones are no notes in so short a time.
                if !(100.0..=20_000.0).contains(&folded) {
                    continue;
                }
                let seconds = 0.15;
                let sound: Vec<Frame> = (0..(seconds * file_rate) as usize)
                    .map(|i| [(0.9 * (TAU * note * i as f64 / file_rate).sin()) as f32; 2])
                    .collect();
                let out = play(Track::from_frames(file, &sound), card, (seconds * card_rate) as usize);
                // Without the two ends, where the note itself begins and stops at once.
                let middle = &out[out.len() / 4..out.len() * 3 / 4];
                let loudest = middle.iter().map(|frame| f64::from(frame[0].abs())).fold(0.0, f64::max);
                let loudest = 20.0 * (loudest / 0.9).max(1e-9).log10();
                if loudest > -90.0 {
                    bad.push(format!("{note:.0} Hz from {file} on {card}: {loudest:.1} dB at {folded:.0} Hz"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
