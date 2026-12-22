//! Second checks on cue points, streaming and conversion between rates.

use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, ROOM, SILENCE, START_MS, Stamped, State, Track, frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;

fn press(deck: &mut Engine, at: u64, press: Press) {
    deck.press(Stamped { press, at, heard: at }).unwrap();
}

fn start(track: Arc<Track>, beats: Beats, card: u32) -> Engine {
    let mut deck = Engine::new(card);
    press(&mut deck, 0, Press::Load(Loaded { track, beats: Arc::new(beats) }));
    press(&mut deck, 0, Press::Play);
    deck
}

fn play(deck: &mut Engine, frames: usize) -> Vec<Frame> {
    let mut out = vec![SILENCE; frames];
    for block in out.chunks_mut(256) {
        deck.render(block);
    }
    out
}

/// Rule 18 excludes a beat at the end. At 140 BPM seven gaps take exactly three seconds.
/// With 200 ms left we are more than half a beat past the last playable beat.
#[test]
fn quantize_ignores_a_beat_exactly_at_the_end() {
    let track = Track::from_frames(48_000, &vec![[0.5; 2]; 144_000]);
    let mut deck = start(track, Beats::steady(140.0, 0.0, 48_000, 144_000), 48_000);
    press(&mut deck, 0, Press::Quantize(true));
    press(&mut deck, 96 + 134_400, Press::Play);
    press(&mut deck, 144_000, Press::CueDown);
    play(&mut deck, 144_001);
    assert_eq!(deck.status().cue, 134_400);
}

/// Rules 10, 18 and 24. At 44.1 on 48 kHz, 42,480 output frames put us at 39,028.5.
/// Rounding up puts Cue on the later beat. Two gaps must leave that choice unchanged.
#[test]
fn pause_rounds_up_after_two_gaps() {
    let (mut writer, track) = Track::new(44_100, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    let mut deck = start(track, Beats::new([28_003.0, 50_053.0]), 48_000);
    play(&mut deck, 18_688);
    let first_gap = deck.status().missing;
    assert!(first_gap > 0);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    play(&mut deck, 36_352 - 18_688);
    writer.push(&vec![[0.5; 2]; 2 * CHUNK]).unwrap();
    writer.finish();
    assert!(deck.status().missing > first_gap);
    let heard = 96 + 42_480;
    deck.press(Stamped { press: Press::Play, at: heard + 512, heard }).unwrap();
    press(&mut deck, 46_000, Press::Quantize(true));
    press(&mut deck, 48_000, Press::CueDown);
    play(&mut deck, 46_000 - 36_352);
    let paused = deck.status().position;
    play(&mut deck, 2_001);
    assert_eq!((paused, deck.status().cue), (39_029.0, 50_053));
}

/// Rules 12 and 24. When the writer confirms the end during a fall, the last frame
/// of the fall is also the last frame of the file. The next frame is already paused.
#[test]
fn end_during_a_fall_pauses_on_time() {
    let (mut writer, track) = Track::new(192_000, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    let mut deck = Engine::new(44_100);
    press(&mut deck, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }));
    // The start takes 88 frames and the track takes another 3,764, ending on a block boundary.
    press(&mut deck, 244, Press::Play);
    play(&mut deck, 15 * 256);
    writer.finish();
    play(&mut deck, 256);
    let status = deck.status();
    assert_eq!((status.state, status.position), (State::Paused, CHUNK as f64));
}

fn note(rate: u32, hz: f64, n: usize) -> Vec<Frame> {
    (0..n)
        .map(|i| {
            let turn = TAU * hz * i as f64 / f64::from(rate);
            [turn.sin() as f32, turn.cos() as f32]
        })
        .collect()
}

/// The false note target is -90 dB. A low rate output can fold a high note
/// back into the audible range. Measure both channels over whole turns.
#[test]
fn a_headset_does_not_turn_high_notes_into_lower_ones() {
    let mut bad = Vec::new();
    for (file, card) in [(192_000, 8_000), (96_000, 8_000), (192_000, 16_000), (192_000, 22_050), (192_000, 32_000)] {
        let hz = f64::from(card) / 2.0 + 25.0;
        let track = Track::from_frames(file, &note(file, hz, file as usize / 4));
        let mut deck = start(track, Beats::default(), card);
        play(&mut deck, card as usize / 50);
        let sound = play(&mut deck, card as usize / 5);
        let alias = f64::from(card) - hz;
        let mut peak = 0.0_f64;
        for side in 0..2 {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, frame) in sound.iter().enumerate() {
                let (s, c) = (TAU * alias * i as f64 / f64::from(card)).sin_cos();
                re += f64::from(frame[side]) * c;
                im += f64::from(frame[side]) * s;
            }
            peak = peak.max(2.0 * re.hypot(im) / sound.len() as f64);
        }
        let db = 20.0 * peak.log10();
        if db >= -90.0 {
            bad.push(format!("{file} on {card}: {hz} Hz adds {alias} Hz at {:.1} dB", db));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Rules 16 and 22. Cue is still held across the end. Play was pressed while the
/// old track was audible and must not start a new one when it arrives.
#[test]
fn play_during_a_held_cue_belongs_to_the_old_track() {
    let mut deck = Engine::new(48_000);
    let load = |sample| {
        Press::Load(Loaded {
            track: Track::from_frames(48_000, &vec![[sample; 2]; 48_000]),
            beats: Arc::new(Beats::default()),
        })
    };
    press(&mut deck, 0, load(0.5));
    press(&mut deck, 0, Press::CueDown);
    play(&mut deck, 47_872);
    deck.press(Stamped { at: 48_100, heard: 47_332, press: load(-0.5) }).unwrap();
    deck.press(Stamped { at: 48_400, heard: 47_632, press: Press::Play }).unwrap();
    play(&mut deck, 2 * 256);
    deck.press(Stamped { at: 49_000, heard: 48_232, press: Press::CueUp }).unwrap();
    let out = play(&mut deck, 1_536);
    assert_eq!(deck.status().state, State::Paused, "new track at {:?}, last sample {:?}", deck.status(), out.last());
}

/// Rules 4, 8 and 25. Two notes use nearly all the available volume. The lower
/// rate sets the highest test note. File edges must still be silent outside the file.
#[test]
fn two_notes_through_every_rate_pair() {
    for file in [8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
        for card in [44_100, 47_999, 48_000, 88_200, 96_000, 176_400, 192_000] {
            let high = (f64::from(file.min(card)) * 0.45).min(20_000.0);
            let notes = |seconds: f64| {
                let t = TAU * seconds;
                let l = 0.49 * ((t * 440.0).sin() + (t * high).sin());
                let r = 0.49 * ((t * 440.0).cos() - (t * high).cos());
                [l as f32, r as f32]
            };
            let n = file as usize / 10;
            let source: Vec<_> = (0..n).map(|i| notes(i as f64 / f64::from(file))).collect();
            let mut deck = start(Track::from_frames(file, &source), Beats::default(), card);
            let delay = frames_in(START_MS, card) as usize;
            let end = delay + (n * card as usize).div_ceil(file as usize);
            let out = play(&mut deck, end + 32);
            assert!(out[..delay].iter().chain(&out[end..]).all(|&f| f == SILENCE), "{file} on {card}");
            assert_eq!(deck.status().state, State::Paused);
            let pad = card as usize / 50;
            let mut worst = 0.0_f64;
            for (i, frame) in out[delay..end].iter().enumerate().take(end - delay - pad).skip(pad) {
                for (got, want) in frame.iter().zip(notes(i as f64 / f64::from(card))) {
                    worst = worst.max(f64::from((got - want).abs()));
                }
            }
            assert!(worst < 0.000_031_623, "{file} on {card}, peak error {worst}");
        }
    }
}

/// Rules 23 and 26. The card goes away with a full queue. Every accepted track
/// must come back in order and each return must make room for the next load.
#[test]
fn card_change_with_a_full_queue_returns_every_track() {
    let track = Track::from_frames(48_000, &[[0.25; 2]; 512]);
    let mut deck = start(track.clone(), Beats::new([0.0]), 48_000);
    play(&mut deck, 256);
    let load = |i: usize| Press::Load(Loaded { track: track.clone(), beats: Arc::new(Beats::new([i as f64])) });
    for i in 1..=ROOM {
        press(&mut deck, 512, load(i));
    }
    deck.set_rate(44_100);
    assert_eq!(deck.status().track, 1 + ROOM as u64);
    assert_eq!(play(&mut deck, 128), vec![SILENCE; 128]);
    for i in 0..ROOM {
        let next = Stamped { at: 512, heard: 512, press: load(ROOM + i + 1) };
        let back = deck.press(next).unwrap_err();
        assert_eq!(deck.take_back().unwrap().beats.places(), &[i as f64]);
        deck.press(back).unwrap();
    }
    deck.set_rate(44_100);
    for i in ROOM..2 * ROOM {
        assert_eq!(deck.take_back().unwrap().beats.places(), &[i as f64]);
    }
    assert!(deck.take_back().is_none());
}

/// The high note target includes 90% of half the card rate. The two sides
/// are a quarter turn apart so their squared levels should add to one.
#[test]
fn the_highest_promised_note_keeps_its_level() {
    let source = note(192_000, 3_600.0, 48_000);
    let mut deck = start(Track::from_frames(192_000, &source), Beats::default(), 8_000);
    play(&mut deck, 160);
    let out = play(&mut deck, 1_600);
    let power = out.iter().map(|[l, r]| f64::from(*l).powi(2) + f64::from(*r).powi(2)).sum::<f64>();
    let db = 10.0 * (power / out.len() as f64).log10();
    assert!(db.abs() <= 0.1, "3,600 Hz changed by {db:.2} dB");
}
