use deck_bench::{measure, tracks};
use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, Track};
use std::sync::Arc;

const RATE: u32 = 48_000;
const RISE: u64 = 96;
const WAIT: u64 = 480;

fn play(track: Arc<Track>, beats: Beats) -> Engine {
    let mut deck = Engine::new(RATE);
    let load = Loaded { track, beats: Arc::new(beats) };
    for press in [Press::Load(load), Press::Quantize(true), Press::Play] {
        deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
    }
    deck
}

fn press(deck: &mut Engine, place: u64, press: Press) {
    let heard = RISE + place;
    deck.press(Stamped { press, heard, at: heard + WAIT }).unwrap();
}

fn render(deck: &mut Engine, count: usize) -> Vec<Frame> {
    let mut data = vec![SILENCE; count];
    for block in data.chunks_mut(256) {
        deck.render(block);
    }
    data
}

/// Rule 28 keeps the fractions of both beats. When the last beat is
/// exactly at EOF, rounding the first one up must not shorten every lap.
/// The drift target is under one frame after 100 laps.
#[test]
fn a_quantized_loop_to_the_end_keeps_the_beat_for_a_hundred_laps() {
    let gap = 24_000.4;
    let start = 72_000.0 - gap;
    let beats = Beats::new([start - gap, start, 72_000.0]);
    let data = tracks::kicks(RATE, 72_000, &[start]);
    let mut deck = play(Track::from_frames(RATE, &data), beats);
    press(&mut deck, 48_000, Press::LoopIn);
    press(&mut deck, 68_000, Press::LoopOut);
    let expected = RISE as f64 + start + 100.0 * gap;
    let from = expected.round() as usize - 2_400;
    let _ = render(&mut deck, from);
    let sound = render(&mut deck, 14_400);
    let kicks = measure::kicks(&sound, RATE, 1.0);
    assert_eq!(kicks.len(), 1);
    let actual = from as f64 + kicks[0].at;
    let drift = actual - expected;
    assert!(drift.abs() < 1.0, "lap 100: {drift:.3} frames off, {:?}", deck.status().looping);
}

/// Exit should play straight through the end. Rule 29 finishes a blend
/// even if Exit takes effect 30 ms before the jump. Compare the first kick
/// after this quiet loop with the same kick on the other deck (0.1 dB).
#[test]
fn exit_before_the_drop_keeps_the_downbeat() {
    let data = tracks::kicks(RATE, 96_000, &[48_000.0]);
    let track = Track::from_frames(RATE, &data);
    let beats = Beats::steady(120.0, 0.0, RATE, 96_000);
    let mut straight = play(track.clone(), beats.clone());
    let mut deck = play(track, beats);
    press(&mut deck, 24_000, Press::LoopIn);
    press(&mut deck, 43_200, Press::LoopOut);
    press(&mut deck, 48_000 - 40 * 48, Press::LoopExit);
    let attack_db = |deck: &mut Engine| {
        let sound = render(deck, 62_400);
        let hit = 48_000 + RISE as usize;
        let attack = &sound[hit..hit + 960];
        let energy: f64 = attack.iter().flatten().map(|x| f64::from(*x).powi(2)).sum();
        10.0 * (energy / 1920.0).log10()
    };
    let change = attack_db(&mut deck) - attack_db(&mut straight);
    assert!(change.abs() <= 0.1, "first 20 ms of the kick changed by {change:.2} dB");
}

/// Rule 24 has 20 ms left for a 10 ms fall. Rule 37 still needs the old
/// voice until the late blend ends. Losing it abruptly must not produce
/// a click above -80 dB on a low note.
#[test]
fn the_old_lap_must_not_cut_out_in_a_fully_decoded_loop() {
    let (mut writer, track) = Track::new(RATE, None);
    let tone = tracks::note(RATE, CHUNK, 110.0, 0.9);
    writer.push(&tone).unwrap();
    let mut deck = play(track, Beats::default());
    press(&mut deck, 4_800, Press::LoopIn);
    press(&mut deck, CHUNK as u64 - 960 - WAIT, Press::LoopOut);
    let sound = render(&mut deck, CHUNK + 4_800);
    let from = CHUNK - 4_800;
    let click = measure::click(&sound[from..], RATE);
    assert!(click.db < -80.0, "{:.2} dB at {}, missing {}", click.db, from + click.frame, deck.status().missing);
}

/// The beat target also covers Out on the beat. In the blend of a loop
/// whose length has a fraction, two laps are up to half a frame apart
/// (rule 30 keeps whole frames so the file stays exact), so the limit
/// there is -45 dB while the straight deck stays below -60 dB.
#[test]
fn out_on_a_fractional_beat_preserves_the_kick() {
    let beats = Beats::new([24_000.0, 48_000.5, 72_001.0]);
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, beats.places()));
    let mut straight = play(track.clone(), beats.clone());
    let mut deck = play(track, beats);
    press(&mut deck, 24_000, Press::LoopIn);
    press(&mut deck, 48_001, Press::LoopOut);
    let hit = |deck: &mut Engine| {
        let sound = render(deck, 62_400);
        let found = measure::kicks(&sound[45_600..], RATE, 1.0);
        assert_eq!(found.len(), 1);
        found[0]
    };
    let original = hit(&mut straight);
    let looped = hit(&mut deck);
    assert!(original.rest < -60.0);
    assert!(looped.rest < -45.0, "straight {original:?}, looped {looped:?}");
}

/// Identical kicks should stay together on both decks, through held Cue,
/// bouncing Out, Play taking over, Exit and another Out by mistake.
/// Check the waveform on both sides, including the beats after Exit.
#[test]
fn the_other_deck_stays_in_time_through_a_cue_handoff_and_exit() {
    let beats = Beats::steady(120.0, 0.0, RATE, 192_000);
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 192_000, beats.places()));
    let mut straight = play(track.clone(), beats.clone());
    let reference = render(&mut straight, 168_000);
    for out in [43_200, 48_000, 50_880, 57_600] {
        for exit in [95_999, 96_000, 96_001] {
            let loaded = Loaded { track: track.clone(), beats: Arc::new(beats.clone()) };
            let mut deck = Engine::new(RATE);
            for press in [Press::Load(loaded), Press::Quantize(true), Press::CueDown] {
                deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
            }
            press(&mut deck, 24_000, Press::LoopIn);
            press(&mut deck, out, Press::LoopOut);
            press(&mut deck, out + 240, Press::LoopOut);
            press(&mut deck, 70_000, Press::Play);
            press(&mut deck, 70_001, Press::CueUp);
            press(&mut deck, exit, Press::LoopExit);
            press(&mut deck, 110_000, Press::LoopOut);
            let mixed = render(&mut deck, reference.len());
            assert_eq!(measure::first_difference(&reference, &mixed, 1e-6), None, "Out {out}, Exit {exit}");
            let s = deck.status();
            assert!(s.mark.is_none() && s.looping.is_none());
            let laps = if exit < 96_000 { 2 } else { 3 };
            assert_eq!(s.position, (s.frame - RISE - laps * 24_000) as f64);
        }
    }
}

/// Rule 29: Exit at any frame of the first blend (including a 5 ms way back
/// right before the jump) must stay below the -80 dB click target.
#[test]
fn exit_during_the_first_blend_never_clicks() {
    let mut low = tracks::low_notes(RATE, 96_000);
    for (i, f) in low.iter_mut().take(2400).enumerate() {
        let g = (i as f32) / 2400.0;
        f[0] *= g;
        f[1] *= g;
    }
    let track = Track::from_frames(RATE, &low);
    let beats = Beats::steady(120.0, 0.0, RATE, 96_000);
    let jump = RISE + 48_000;
    let b = 1920u64;
    let mut offsets: Vec<u64> = (1..=b).step_by(37).collect();
    for extra in [1, 2, 5, 10, 48, 100, 238, 239, 240, 241, 242, 480, 960, 1440, 1918, 1919, 1920] {
        offsets.push(extra);
    }
    for before in offsets {
        let mut deck = play(track.clone(), beats.clone());
        press(&mut deck, 24_000, Press::LoopIn);
        press(&mut deck, 43_200, Press::LoopOut);
        let at = jump - before;
        deck.press(Stamped { press: Press::LoopExit, at, heard: jump - b }).unwrap();
        let sound = render(&mut deck, 64_000);
        let click = measure::click(&sound[20_000..60_000], RATE);
        assert!(click.db < -80.0, "Exit {before} frames before jump: {:.2} dB at {}", click.db, 20_000 + click.frame);
    }
}
