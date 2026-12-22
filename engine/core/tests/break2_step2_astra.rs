use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, Loaded, Loop, Press, SILENCE, Stamped, State, Track, blend_at, frames_in, rise,
};
use std::sync::Arc;

const R: u32 = 48_000;
const S: u64 = 96;

fn load(track: Arc<Track>, beats: &[f64]) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(Beats::new(beats.iter().copied())) })
}

fn queue(deck: &mut Engine, at: u64, wait: u64, press: Press) {
    deck.press(Stamped { at, heard: at - wait, press }).unwrap();
}

fn render(deck: &mut Engine, n: u64, block: usize) -> Vec<Frame> {
    let mut out = vec![[f32::NAN; 2]; n as usize];
    for part in out.chunks_mut(block) {
        deck.render(part);
    }
    out
}

/// Rule 37. The decoder finishes five ms before the real end, during a blend that ends 35 ms later.
/// That blend goes on as it was planned, with the new lap alone. After it, the loop has its new end.
#[test]
fn a_blend_that_has_begun_goes_on_when_the_real_end_arrives() {
    let (mut writer, track) = Track::new(R, None);
    let data: Vec<_> = (0..36_000).map(|p| [p as f32 / 65536.; 2]).collect();
    writer.push(&data).unwrap();
    let mut deck = Engine::new(R);
    deck.set_loop_blend(40.);
    queue(&mut deck, 0, 0, load(track, &[13_440., 37_440.]));
    queue(&mut deck, 0, 0, Press::Quantize(true));
    queue(&mut deck, 0, 0, Press::Play);
    queue(&mut deck, S + 13_920, 480, Press::LoopIn);
    queue(&mut deck, S + 30_480, 480, Press::LoopOut);
    render(&mut deck, S + 35_760, 256);
    assert_eq!(deck.status().missing, 35_760 - 2 * CHUNK as u64);
    writer.finish();
    render(&mut deck, 240, 64);
    let s = deck.status();
    assert_eq!(s.looping.unwrap().end(), 36_000.);
    let at_end = render(&mut deck, 1, 1)[0][0] * 65536.;
    assert_eq!((s.position, at_end), (36_000., 12_000.));
    let rest = render(&mut deck, 1440 + 22_560, 256);
    assert_eq!(rest[1439][0] * 65536., 13_440.);
    assert_eq!(rest[1439 + 20_000][0] * 65536., 33_440.);
    assert_eq!(rest[1439 + 22_560][0] * 65536., 13_440.);
}

/// The new lap sounds alone after a hole, but Exit should still blend
/// back and a stop or load should multiply that blend (rules 29, 35, 37).
/// No decoder changes happen at any of the extra block boundaries.
#[test]
fn recovering_before_the_jump_then_turning_back_is_independent_of_blocks() {
    let data: Vec<_> = (0..2 * CHUNK).map(|p| [p as f32 / 65536.; 2]).collect();
    let replacement = Track::from_frames(R, &vec![[0.25; 2]; 4000]);
    for stop in [Press::Play, load(replacement, &[]), Press::LoopExit] {
        let run = |block| {
            let (mut writer, track) = Track::new(R, None);
            writer.push(&data[..CHUNK]).unwrap();
            let mut deck = Engine::new(R);
            deck.set_loop_blend(40.);
            queue(&mut deck, 0, 0, load(track, &[4000., 28_000.]));
            queue(&mut deck, 0, 0, Press::Quantize(true));
            queue(&mut deck, 0, 0, Press::Play);
            queue(&mut deck, S + 4480, 480, Press::LoopIn);
            queue(&mut deck, S + 22_480, 480, Press::LoopOut);
            queue(&mut deck, S + 27_040, 480, Press::LoopExit);
            queue(&mut deck, S + 27_400, 480, stop.clone());
            render(&mut deck, S + 26_800, block);
            writer.push(&data[CHUNK..]).unwrap();
            let mut out = render(&mut deck, 300, block);
            deck.set_loop_blend(5.);
            out.extend(render(&mut deck, 1500, block));
            (out, deck.status())
        };
        let (sound, s) = run(512);
        for block in [1, 64, 127, 256] {
            let (other, status) = run(block);
            assert!(sound == other, "{stop:?} blocks of {block}");
            assert_eq!(s, status);
        }
        assert_eq!(s.missing, 26_800 - CHUNK as u64);
        let down = rise(480);
        for i in 96usize..1200 {
            let [new, old] = blend_at(i.saturating_sub(240), 960);
            let gain = if matches!(stop, Press::LoopExit) || i < 600 {
                1.
            } else {
                1. - down.get(i - 600).copied().unwrap_or(1.)
            };
            let want = (data[2800 + i][0] * new + data[26_800 + i][0] * old) * gain;
            assert!((sound[i][0] - want).abs() < 1e-6, "{stop:?} at {i}: {:?}, want {want}", sound[i]);
        }
    }
}

/// Rules 24 and 31. While Play waits, the last real setting wins.
/// At each jump the new lap reads silence before frame zero. This
/// makes its length measurable without using the deck's loop code.
#[test]
fn every_short_loop_takes_the_last_setting_while_play_waits() {
    let mut deck = Engine::new(R);
    for ms in [5, 10, 15, 20, 40] {
        for duration in (10..=80).step_by(5) {
            let length = duration * 48;
            let (mut writer, track) = Track::new(R, None);
            let base = deck.status().frame;
            deck.set_loop_blend(40.);
            for press in
                [load(track, &[0., length as f64]), Press::Quantize(true), Press::LoopIn, Press::LoopOut, Press::Play]
            {
                queue(&mut deck, base, 0, press);
            }
            // Let the previous track finish its 10 ms fall before the decoder wakes up.
            assert_eq!(render(&mut deck, 600, 127)[599], SILENCE);
            assert_eq!(deck.status().position, 0.);
            deck.set_loop_blend(11.);
            deck.set_loop_blend(match ms {
                5 => -1.,
                40 => 100.,
                _ => ms as f64,
            });
            deck.set_loop_blend(f64::NAN);
            writer.push(&[[0.5; 2]; CHUNK]).unwrap();
            let b = (ms * 48).min(length / 2);
            let out = render(&mut deck, S + 3 * length + 1, 512);
            for p in 0..=3 * length {
                let left = length - p % length;
                let gain = if left > b { 1. } else { blend_at((b - left) as usize, b as usize)[0] };
                assert_eq!(out[(S + p) as usize], [0.5 * gain; 2], "{duration} ms loop at {p}, blend {ms} ms");
            }
            let _ = deck.take_back();
        }
    }
}

/// The rule 30 tie goes to the higher frame. Compare straight positions
/// with integer arithmetic in half frames for every pair of rates.
#[test]
fn half_frame_laps_at_every_pair_of_rates() {
    let rates = [8000, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
    for card in rates {
        let mut deck = Engine::new(card);
        for file in rates {
            let base = deck.status().frame;
            let length2 = 2 * u64::from(file) / 50 + 1;
            let track = Track::from_frames(file, &vec![[0.5; 2]; file as usize / 10]);
            for press in [
                load(track, &[0., length2 as f64 / 2.]),
                Press::Quantize(true),
                Press::LoopIn,
                Press::LoopOut,
                Press::Play,
            ] {
                queue(&mut deck, base, 0, press);
            }
            deck.set_loop_blend(40.);
            let mut n = 0;
            let origin = frames_in(2., card);
            for k in 1u64..=7 {
                let behind = (k * length2).div_ceil(2);
                let jump = origin + (behind * u64::from(card)).div_ceil(u64::from(file));
                for at in [jump - 1, jump] {
                    render(&mut deck, at - n, 127);
                    n = at;
                    let done = if at == jump { k } else { k - 1 };
                    let want = ((at - origin) * u64::from(file) - (done * length2).div_ceil(2) * u64::from(card))
                        as f64
                        / f64::from(card);
                    let got = deck.status();
                    assert_eq!(got.state, State::Playing);
                    assert!((got.position - want).abs() < 1e-6, "{file} to {card}, jump {k}: {got:?}, want {want}");
                }
            }
            let _ = deck.take_back();
        }
    }
}

/// A start nearly three hours in, and another three hours of laps.
/// Compare O(k) with exact fractions without rendering hours of audio.
#[test]
fn offsets_keep_half_frames_after_hours() {
    for file in [8000, 44_100, 48_000, 96_000] {
        let start = 10_799 * file;
        for gap in [file / 100, file / 2] {
            let length = gap as f64 + 0.125;
            let on = Loop { start, length };
            let laps = 10_800 * file / gap;
            for k in laps - 8..=laps {
                assert_eq!(on.behind(k), k * gap + (k + 4) / 8);
            }
        }
    }
}

/// Rules 25 and 30. A beat half a frame before the three-hour mark
/// rounds up for In, but the length keeps the half. Read a 32 kHz
/// recording on a 48 kHz card. The right side also checks the gain.
#[test]
fn short_laps_three_hours_into_a_recording() {
    let start = 32_000 * 10_800u64;
    let first = start as f64 - 0.5;
    let track = Track::repeating(32_000, &[[0.5; 2]; CHUNK], 64_000);
    let mut deck = Engine::new(R);
    for press in
        [load(track, &[first, 3. * first]), Press::Quantize(true), Press::LoopIn, Press::Quantize(false), Press::Play]
    {
        queue(&mut deck, 0, 0, press);
    }
    queue(&mut deck, S + 960, 480, Press::LoopOut);
    deck.set_loop_blend(40.);
    render(&mut deck, S + 1200, 256);
    assert_eq!(deck.status().looping, Some(Loop { start, length: 320.5 }));
    for k in 4u64..=1024 {
        let offset = (641 * k).div_ceil(2);
        let jump = S + (3 * offset).div_ceil(2);
        let left = jump - deck.status().frame;
        render(&mut deck, left, 127);
        let expected = start as f64 + ((jump - S) * 2 - 3 * offset) as f64 / 3.;
        let got = deck.status().position;
        assert!((got - expected).abs() < 1e-6, "lap {k}: {got} vs {expected}");
        assert!((render(&mut deck, 1, 1)[0][1] - 0.5).abs() < 1e-5);
    }
}

/// Rules 29, 31, 35, 38 and 39. Exit reverses a 40 ms blend with
/// 25 ms left. A new setting and a second Exit must leave its gains
/// intact. A new loop can then be set before the old blend ends.
#[test]
fn a_new_loop_and_another_card_during_a_turn_back() {
    let data: Vec<_> = (0..96_000).map(|p| [p as f32 / 131_072.; 2]).collect();
    let track = Track::from_frames(R, &data);
    for change in [false, true] {
        let mut deck = Engine::new(R);
        deck.set_loop_blend(40.);
        queue(&mut deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000., 72_000.]));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        for (place, press) in [
            (24_480, Press::LoopIn),
            (43_680, Press::LoopOut),
            (46_800, Press::LoopExit),
            (47_000, Press::LoopExit),
            (47_160, Press::LoopIn),
            (47_760, Press::LoopOut),
        ] {
            queue(&mut deck, S + place, 480, press);
        }
        render(&mut deck, S + 46_200, 127);
        deck.set_loop_blend(15.);
        render(&mut deck, 720, 127);
        deck.set_loop_blend(5.);
        let rest = render(&mut deck, 980, 127);
        for (i, sample) in rest.iter().enumerate() {
            let p = 46_920 + i;
            let share = blend_at(p - 46_080, 1920)[1] * blend_at(p - 46_800, 1200)[0];
            assert_eq!(sample[0], data[p][0] * (1. - share) + data[p - 24_000][0] * share);
        }
        assert_eq!(deck.status().looping, Some(Loop { start: 48_000, length: 24_000. }));
        if change {
            deck.set_rate(24_000);
            assert_eq!(deck.status().position, 47_900.);
            render(&mut deck, 48 + 12_050, 127);
        } else {
            render(&mut deck, 24_100, 127);
        }
        assert_eq!(deck.status().position, 48_000.);
    }
}

/// Rules 24 and 37. After the new lap rises alone the next jump must
/// still blend normally. Hold the decoder fixed from Out to the jump,
/// then let the next chunk arrive at a fixed frame on every card.
#[test]
fn a_hole_at_the_jump_then_a_complete_lap() {
    let data: Vec<_> = (0..2 * CHUNK).map(|p| [p as f32 / 65536.; 2]).collect();
    for ms in [5, 10, 15, 20, 40] {
        let run = |block| {
            let (mut writer, track) = Track::new(R, None);
            writer.push(&data[..CHUNK]).unwrap();
            let mut deck = Engine::new(R);
            deck.set_loop_blend(ms as f64);
            queue(&mut deck, 0, 0, load(track, &[4000., 18_000.]));
            queue(&mut deck, 0, 0, Press::Quantize(true));
            queue(&mut deck, 0, 0, Press::Play);
            queue(&mut deck, S + 4480, 480, Press::LoopIn);
            queue(&mut deck, S + 17_900, 480, Press::LoopOut);
            let mut out = render(&mut deck, S + 18_400, block);
            writer.push(&data[CHUNK..]).unwrap();
            out.extend(render(&mut deck, 14_400, block));
            (out, deck.status())
        };
        let (sound, status) = run(512);
        for size in [1, 64, 127, 256] {
            let (other, s) = run(size);
            assert_eq!(status, s);
            assert!(sound == other, "{ms} ms, blocks of {size}");
        }
        assert_eq!(status.missing, 18_000 - CHUNK as u64);
        let b = ms * 48;
        assert_eq!(sound[18_096 + 96], data[4096]);
        for i in 0..b {
            let p = 18_000 - b + i;
            let [old, new] = blend_at(i, b);
            assert_eq!(sound[32_096 - b + i][0], data[p][0] * old + data[p - 14_000][0] * new);
        }
    }
}
