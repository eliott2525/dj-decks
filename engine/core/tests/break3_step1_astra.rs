//! Stops, streaming, and changes of card on the real deck.
use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track, frames_in, rise,
};
use std::sync::Arc;

fn load(track: Arc<Track>, beats: Beats) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(beats) })
}

fn press(deck: &mut Engine, at: u64, press: Press) {
    deck.press(Stamped { at, heard: at, press }).unwrap();
}

fn sound(deck: &mut Engine, n: usize, sizes: &[usize]) -> Vec<Frame> {
    let mut out = vec![[f32::NAN; 2]; n];
    let mut left = out.as_mut_slice();
    for &size in sizes.iter().cycle() {
        if left.is_empty() {
            break;
        }
        let (part, rest) = left.split_at_mut(size.min(left.len()));
        deck.render(part);
        left = rest;
    }
    out
}

/// Rules 13, 19 and 24. The listener pressed Play well past the end.
/// Confirming the length while Play is queued should still leave Cue
/// free to return to the start.
#[test]
fn play_after_a_gap_at_the_end_does_not_move_cue() {
    let (mut writer, track) = Track::new(48_000, None);
    writer.push(&vec![[0.75; 2]; CHUNK]).unwrap();
    let mut deck = Engine::new(48_000);
    press(&mut deck, 0, load(track, Beats::default()));
    press(&mut deck, 0, Press::Play);
    // The last frame was at 16,479. Even the press itself is over 60 ms later.
    let out = sound(&mut deck, 19_968, &[256]);
    assert!(out[16_480..].iter().all(|&f| f == SILENCE));
    deck.press(Stamped { heard: 19_744, at: 20_256, press: Press::Play }).unwrap();
    writer.finish();
    sound(&mut deck, 256, &[256]);
    assert_eq!(deck.status().position, CHUNK as f64);
    press(&mut deck, 24_000, Press::CueDown);
    sound(&mut deck, 4096, &[256]);
    assert_eq!((deck.status().position, deck.status().cue), (0.0, 0));
}

/// Rule 18 says "less than a thousandth". With this beat file, four beats
/// after 0.00839 s is 88,569.999 frames, exactly one thousandth before the end.
#[test]
fn the_beat_one_thousandth_before_the_end_counts() {
    let mut deck = Engine::new(44_100);
    let beats = Beats::steady(120.0, 0.00839, 44_100, 88_570);
    assert!(88_570.0 - beats.places()[4] >= 0.001);
    let track = Track::from_frames(44_100, &vec![[0.5; 2]; 88_570]);
    press(&mut deck, 0, load(track, beats));
    press(&mut deck, 0, Press::Quantize(true));
    press(&mut deck, 0, Press::Play);
    press(&mut deck, 80_000 + 88, Press::Play);
    press(&mut deck, 86_000, Press::CueDown);
    sound(&mut deck, 86_016, &[128]);
    assert_eq!(deck.status().cue, 88_569);
}

fn song(file: u32, n: usize) -> Vec<Frame> {
    (0..n)
        .map(|i| {
            let angle = i as f64 * std::f64::consts::TAU / f64::from(file);
            [(angle * 173.0).sin() as f32, (angle * 119.0).cos() as f32]
        })
        .collect()
}

fn run(card: u32, presses: &[(u64, Press)], n: usize, sizes: &[usize]) -> (Vec<Frame>, Status) {
    let mut deck = Engine::new(card);
    for &(at, ref p) in presses {
        press(&mut deck, at, p.clone());
    }
    let out = sound(&mut deck, n, sizes);
    (out, deck.status())
}

fn same(a: &[Frame], b: &[Frame]) {
    assert_eq!(a.len(), b.len());
    for (n, (a, b)) in a.iter().zip(b).enumerate() {
        assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "frame {n}, {a:?} vs {b:?}");
    }
}

/// Rules 5, 6 and 21. Each short preview contributes its own rise times
/// its own fall. Loading silence before they finish must preserve their sum
/// even after the eight slots fill. All block sizes must give identical bits.
#[test]
fn replacing_a_track_preserves_overlapping_falls() {
    for (file, card) in [(48_000, 48_000), (96_000, 44_100), (22_050, 48_000), (48_000, 47_999)] {
        let track = Track::from_frames(file, &song(file, file as usize));
        let next = Track::from_frames(card, &[SILENCE; 256]);
        let fall = rise(frames_in(10.0, card) as usize);
        let mut plan = vec![
            (0, load(track, Beats::default())),
            (0, Press::Play),
            (4_096, Press::Play),
            (5_000, Press::CueDown),
            (5_100, Press::CueUp),
            (6_000, Press::CueDown),
        ];
        // One uninterrupted preview gives the source for every overlapping voice.
        let (one, _) = run(card, &plan, 7_500, &[256]);
        plan.pop();
        let mut expected = vec![[0.0_f64; 2]; 1_500];
        for i in 0..10 {
            let offset = 37 * i;
            let hold = 21 + i;
            plan.push((6_000 + offset as u64, Press::CueDown));
            plan.push((6_000 + (offset + hold) as u64, Press::CueUp));
            for j in 0..hold + fall.len() {
                let gain = if j < hold { 1.0 } else { 1.0 - fall[j - hold] };
                for side in 0..2 {
                    expected[offset + j][side] += f64::from(one[6_000 + j][side]) * f64::from(gain);
                }
            }
            if !matches!(i, 2 | 8 | 9) {
                continue;
            }
            plan.push((6_002 + (offset + hold) as u64, load(next.clone(), Beats::default())));
            let (whole, status) = run(card, &plan, 7_500, &[4096]);
            assert_eq!(status.track, 2);
            for (j, frame) in whole[6_000..].iter().enumerate() {
                for (got, want) in frame.iter().zip(expected[j]) {
                    assert!((f64::from(*got) - want).abs() < 2e-6, "{file} on {card}, {i}, frame {j}: {got} vs {want}");
                }
            }
            for sizes in [&[1][..], &[16], &[64], &[1, 16, 64, 127, 128, 255, 509, 4096, 23]] {
                let (out, after) = run(card, &plan, 7_500, sizes);
                same(&whole, &out);
                assert_eq!(after, status);
            }
            plan.pop();
        }
    }
}

/// Rule 8. A fall cannot ring past the file. The cut is the first frame
/// whose exact position is at or beyond the end, also at another rate.
#[test]
fn a_fall_ends_with_the_last_sample() {
    for (file, card) in [(44_100, 48_000), (48_000, 44_100), (8_000, 48_000), (192_000, 44_100)] {
        let n = 7_913;
        let track = Track::from_frames(file, &song(file, n));
        let end = frames_in(2.0, card) as usize + (n * card as usize).div_ceil(file as usize);
        let at = end - 167;
        let mut plan = vec![(0, load(track, Beats::default())), (0, Press::Play)];
        let (mut reference, _) = run(card, &plan, end + 512, &[512]);
        for (frame, gain) in reference[at..end].iter_mut().zip(rise(frames_in(10.0, card) as usize).iter()) {
            for x in frame {
                *x *= 1.0 - gain;
            }
        }
        plan.push((at as u64, Press::Play));
        let (out, _) = run(card, &plan, end + 512, &[16, 1, 128, 4096, 64]);
        same(&out, &reference);
        assert!(out[end..].iter().all(|&x| x == SILENCE));
    }
}

/// Rules 5, 16 and 24. A preview comes back twice in the middle of
/// a note. Release it halfway through the second rise. The original clock,
/// the second rise and the new fall all have to survive until silence.
#[test]
fn release_during_the_second_recovery_keeps_both_curves() {
    let file = 44_100;
    let card = 48_000;
    let source = song(file, 3 * CHUNK);
    let at = 36_864;
    let release = 48;
    let continuous = Track::from_frames(file, &source);
    let (reference, _) = run(card, &[(0, load(continuous, Beats::default())), (0, Press::CueDown)], at + 1024, &[256]);
    let up = rise(96);
    let down = rise(480);
    for sizes in [&[1][..], &[16], &[64], &[4096], &[127, 1, 16, 128, 64, 512]] {
        let mut deck = Engine::new(card);
        let (mut writer, track) = Track::new(file, None);
        press(&mut deck, 0, load(track, Beats::default()));
        press(&mut deck, 0, Press::CueDown);
        for chunk in source.as_chunks::<CHUNK>().0.iter().take(2) {
            writer.push(chunk).unwrap();
            let missing = deck.status().missing;
            sound(&mut deck, at / 2, sizes);
            assert!(deck.status().missing > missing);
        }
        writer.push(&source[2 * CHUNK..]).unwrap();
        writer.finish();
        press(&mut deck, (at + release) as u64, Press::CueUp);
        let out = sound(&mut deck, 1024, sizes);
        for (i, frame) in out.iter().enumerate() {
            let fade = if i < release { 1.0 } else { 1.0 - down.get(i - release).copied().unwrap_or(1.0) };
            let gain = up.get(i).copied().unwrap_or(1.0) * fade;
            for (got, full) in frame.iter().zip(reference[at + i]) {
                assert!((*got - full * gain).abs() < 2e-6, "{sizes:?} frame {i}");
            }
        }
        assert_eq!((deck.status().state, deck.status().position), (State::Paused, 0.0));
    }
}

/// Rule 26 drops both the old track's precomputed fall and the new
/// track's live fall. The last Play in the queue must still take effect.
#[test]
fn changing_cards_drops_both_kinds_of_fall() {
    for card in [48_000, 44_100] {
        let mut deck = Engine::new(48_000);
        let track = |sample| load(Track::from_frames(48_000, &vec![[sample; 2]; 8192]), Beats::default());
        press(&mut deck, 0, track(0.75));
        press(&mut deck, 0, Press::Play);
        press(&mut deck, 4_000, track(-0.25));
        press(&mut deck, 4_032, Press::Play);
        press(&mut deck, 4_174, Press::Play);
        sound(&mut deck, 4_200, &[64]);
        press(&mut deck, 4_360, Press::Play);
        deck.set_rate(card);
        let after = sound(&mut deck, 1_024, &[1, 16, 64, 512]);
        // Start from the same paused position after the natural fall has finished.
        let mut clean = Engine::new(48_000);
        press(&mut clean, 0, track(-0.25));
        press(&mut clean, 0, Press::Play);
        press(&mut clean, 142, Press::Play);
        sound(&mut clean, 1_024, &[256]);
        clean.set_rate(card);
        press(&mut clean, 1_024, Press::Play);
        same(&after, &sound(&mut clean, 1_024, &[256]));
        assert_eq!(deck.status().state, State::Playing);
        assert!(after[..30].iter().all(|&f| f == SILENCE));
        assert!((after[500][0] + 0.25).abs() < 0.0001);
    }
}

/// Rules 10, 15, 17 and 24. Pause during a hole can set a new cue at the
/// unheard position. Cue alone should instead return to the original one.
/// When decoding catches up, both should start at the chosen sample.
#[test]
fn pause_and_cue_during_a_hole_choose_different_starts() {
    let source = song(48_000, 2 * CHUNK);
    for pause in [false, true] {
        let expected = if pause { 18_000 - 96 } else { 0 };
        for sizes in [&[1][..], &[16], &[64], &[4096], &[1, 16, 64, 128, 4096]] {
            let (mut writer, track) = Track::new(48_000, None);
            writer.push(&source[..CHUNK]).unwrap();
            let mut deck = Engine::new(48_000);
            press(&mut deck, 0, load(track, Beats::default()));
            press(&mut deck, 0, Press::Play);
            if pause {
                deck.press(Stamped { heard: 18_000, at: 18_512, press: Press::Play }).unwrap();
            }
            press(&mut deck, 22_000, Press::CueDown);
            press(&mut deck, 26_000, Press::CueUp);
            sound(&mut deck, 28_000, sizes);
            let s = deck.status();
            assert_eq!((s.position, s.cue, s.state), (expected as f64, expected as u64, State::Paused));
            assert_eq!(s.missing, if pause { 18_512 } else { 22_000 } - 96 - CHUNK as u64);
            writer.push(&source[CHUNK..]).unwrap();
            writer.finish();
            press(&mut deck, 28_000, Press::Play);
            same(&sound(&mut deck, 352, sizes)[96..], &source[expected..expected + 256]);
        }
    }
}
