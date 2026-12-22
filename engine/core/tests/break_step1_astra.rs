use deck_core::{Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, Track};
use std::f64::consts::TAU;

fn play(input: &[Frame], file_rate: u32, card_rate: u32, count: usize) -> Vec<Frame> {
    let mut deck = Engine::new(card_rate);
    let load = Loaded { track: Track::from_frames(file_rate, input), beats: Default::default() };
    for press in [Press::Load(load), Press::Play] {
        deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
    }
    let mut out = vec![SILENCE; count];
    deck.render(&mut out);
    out
}

/// Rule 8 promises silence before the first track frame, also when the
/// two rates differ. The first click is at frame zero.
#[test]
fn the_first_click_does_not_sound_before_frame_zero() {
    let mut input = [SILENCE; 512];
    input[0] = [1.0; 2];
    let out = play(&input, 44_100, 48_000, 97);
    assert_eq!(out[96], [1.0; 2]);
    assert!(out[..96].iter().all(|&f| f == SILENCE), "frame 95: {:?}", out[95]);
}

/// The spec requires less than -90 dB added noise on pure notes and no
/// false notes when stepping over frames. A 24.5 kHz tone cannot be played
/// on a 44.1 kHz card. It must not turn into a 19.6 kHz tone.
#[test]
fn downsampling_rejects_a_note_above_the_card_limit() {
    let input: Vec<_> = (0..12000).map(|i| [(TAU * 24500.0 * f64::from(i) / 96000.0).sin() as f32; 2]).collect();
    let out = play(&input, 96_000, 44_100, 4851);
    // Measure exactly 1960 cycles, away from either end of the file.
    let mut sin = 0.0;
    let mut cos = 0.0;
    for (i, frame) in out[441..].iter().enumerate() {
        let phase = TAU * 19600.0 * i as f64 / 44100.0;
        sin += f64::from(frame[0]) * phase.sin();
        cos += f64::from(frame[0]) * phase.cos();
    }
    let db = 20.0 * (2.0 * sin.hypot(cos) / 4410.0).log10();
    assert!(db < -90.0, "false note at 19.6 kHz: {db:.2} dB");
}
