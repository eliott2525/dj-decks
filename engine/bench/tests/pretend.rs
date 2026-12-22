//! Is the right deck right, and is each wrong one wrong in the way it says and in no other?

mod sounds;

use deck_bench::measure::{Run, cents, click, kicks, pitch, runs};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::run::{Blocks, Recording, Script, run, slowest};
use deck_bench::tracks::{self, low_notes, places};
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Track};
use sounds::{CLICK, RATES, above_3k, low, ms, tone};
use std::sync::Arc;

fn deck(rate: u32, frames: &[Frame], jumps: &[(u64, u64)], fault: Fault) -> Pretend {
    Pretend::new(Track::from_frames(rate, frames), rate, jumps, fault)
}

fn play(rate: u32, track: &[Frame], jumps: &[(u64, u64)], fault: Fault, frames: usize) -> Vec<Frame> {
    run(&mut deck(rate, track, jumps, fault), &Script::new(frames as u64), &Blocks::Same(256)).sound
}

fn bits(sound: &[Frame]) -> Vec<[u32; 2]> {
    sound.iter().map(|f| f.map(f32::to_bits)).collect()
}

#[test]
fn without_a_jump_the_sound_is_the_track() {
    for rate in RATES {
        for fault in [Fault::None, Fault::Click, Fault::Late(5.0), Fault::Slow(0.1)] {
            let track = places(0, 20_000);
            assert!(play(rate, &track, &[], fault, 20_000) == track, "{fault:?} at {rate} Hz");
        }
    }
}

#[test]
fn the_right_deck_plays_the_track_exactly_outside_the_blends() {
    let track = places(0, 100_000);
    for rate in RATES {
        let blend = ms(rate, 10.0);
        let jumps = [(10_000, 50_000), (20_000, 3000), (30_000, 80_000)];
        let sound = play(rate, &track, &jumps, Fault::None, 40_000);
        let mut out = 0;
        let mut from = 0;
        for (jump, to) in jumps.map(|(jump, to)| (jump as usize, to as usize)).into_iter().chain([(40_000 + blend, 0)])
        {
            let exact = jump - blend - out;
            assert!(sound[out..out + exact] == track[from..from + exact], "wrong between {out} and the jump at {jump}");
            (out, from) = (jump, to);
        }
    }
}

#[test]
fn the_right_deck_blends_in_the_10_ms_before_the_jump() {
    let track = places(0, 100_000);
    for rate in RATES {
        let blend = ms(rate, 10.0);
        let sound = play(rate, &track, &[(10_000, 50_000)], Fault::None, 15_000);
        // In the middle half of the blend, the sound is neither the old place nor the new one, but lies between them.
        for i in 10_000 - 3 * blend / 4..10_000 - blend / 4 {
            let (old, new) = (track[i], track[50_000 + i - 10_000]);
            assert!(sound[i] != old && sound[i] != new, "no blend at frame {i}");
            for side in 0..2 {
                let (low, high) = (old[side].min(new[side]), old[side].max(new[side]));
                assert!((low - 1e-6..=high + 1e-6).contains(&sound[i][side]), "frame {i} is outside of both places");
            }
        }
    }
}

#[test]
fn the_blend_adds_nothing_above_3_khz() {
    for rate in RATES {
        let second = rate as usize;
        let jumps = [(second as u64 / 2, second as u64 * 3 / 2 + 77), (second as u64, 1234)];
        // Our own music and our own filter first, then the ones of the bench.
        let own = above_3k(&play(rate, &low(rate, 3 * second), &jumps, Fault::None, second * 3 / 2), rate);
        assert!(own < CLICK, "{own} dB at {rate} Hz");
        let found = click(&play(rate, &low_notes(rate, 3 * second), &jumps, Fault::None, second * 3 / 2), rate);
        assert!(found.db < CLICK, "{} dB at {rate} Hz", found.db);
    }
}

#[test]
fn a_cut_is_a_cut_on_the_exact_frame() {
    let track = places(0, 100_000);
    let sound = play(44_100, &track, &[(10_000, 50_000), (20_000, 3000)], Fault::Click, 30_000);
    let wanted = [
        Run { out: 0, place: 0, frames: 10_000 },
        Run { out: 10_000, place: 50_000, frames: 10_000 },
        Run { out: 20_000, place: 3000, frames: 10_000 },
    ];
    assert_eq!(runs(&sound), wanted);
}

#[test]
fn a_cut_makes_a_click_where_it_is() {
    for rate in RATES {
        let music = low(rate, 2 * rate as usize);
        let at = rate as usize / 2;
        // The place that is the furthest from where the music would have gone.
        let far = |i: &usize| ((music[*i][0] - music[at][0]).abs() * 1000.0) as u32;
        let to = (at..at + 2000).max_by_key(far).unwrap();
        let sound = play(rate, &music, &[(at as u64, to as u64)], Fault::Click, rate as usize);
        assert!(above_3k(&sound, rate) > CLICK + 20.0);
        let found = click(&sound, rate);
        assert!(found.db > CLICK + 20.0, "{} dB at {rate} Hz", found.db);
        assert!(found.frame.abs_diff(at) <= ms(rate, 1.0));
    }
}

/// A track with a kick 100 ms after each half second, and jumps from half second to half second, where it is silent.
struct Beat {
    rate: u32,
    track: Vec<Frame>,
    jumps: [(u64, u64); 2],
}

impl Beat {
    fn new(rate: u32) -> Beat {
        let half = rate as usize / 2;
        let at: Vec<f64> = (0..10).map(|i| (i * half + rate as usize / 10) as f64).collect();
        let half = half as u64;
        let jumps = [(2 * half, 6 * half), (4 * half, half)];
        Beat { rate, track: tracks::kicks(rate, 5 * rate as usize, &at), jumps }
    }

    /// How late each of the 6 kicks is, in milliseconds.
    fn lates(&self, fault: Fault) -> Vec<f64> {
        let rate = f64::from(self.rate);
        let sound = play(self.rate, &self.track, &self.jumps, fault, 3 * self.rate as usize);
        let found = kicks(&sound, self.rate, 1.0);
        assert_eq!(found.len(), 6, "{found:?} with {fault:?}");
        found.iter().enumerate().map(|(i, k)| (k.at / rate - i as f64 * 0.5 - 0.1) * 1000.0).collect()
    }
}

#[test]
fn the_right_deck_and_a_cut_keep_every_kick_in_time() {
    for rate in RATES {
        for fault in [Fault::None, Fault::Click, Fault::Slow(0.1)] {
            let lates = Beat::new(rate).lates(fault);
            assert!(lates.iter().all(|late| late.abs() < 0.02), "{lates:?} ms with {fault:?} at {rate} Hz");
        }
    }
}

#[test]
fn a_late_deck_is_late_by_what_we_asked_and_only_after_the_first_jump() {
    for rate in RATES {
        for wanted in [0.05, 0.15, 1.0, 20.0] {
            let lates = Beat::new(rate).lates(Fault::Late(wanted));
            assert!(lates[..2].iter().all(|late| late.abs() < 0.02), "late before the first jump: {lates:?}");
            // It may move by whole frames only, so half a frame is allowed on top of what we measure.
            let apart = 500.0 / f64::from(rate) + 0.02;
            assert!(lates[2..].iter().all(|late| (late - wanted).abs() < apart), "{lates:?} instead of {wanted} ms");
        }
    }
}

#[test]
fn a_deck_with_a_wrong_pitch_is_wrong_by_what_we_asked() {
    for rate in RATES {
        let track = tone(rate, 6 * rate as usize, 440.0, 0.5);
        for wanted in [0.0, 0.7, 1.3, 50.0, -1.3] {
            let sound = play(rate, &track, &[], Fault::Pitch(wanted), 5 * rate as usize);
            let found = cents(pitch(&sound, rate).expect("a clear note"), 440.0);
            assert!((found - wanted).abs() < 0.02, "{found} cents instead of {wanted} at {rate} Hz");
        }
    }
}

#[test]
fn a_deck_with_a_higher_pitch_is_faster_by_as_much() {
    let rate = 48_000;
    let at = [4800.0, 100_000.0, 200_000.0];
    let track = tracks::kicks(rate, 300_000, &at);
    for cents in [1.3, 100.0] {
        let speed = 2.0_f64.powf(cents / 1200.0);
        let found = kicks(&play(rate, &track, &[], Fault::Pitch(cents), 240_000), rate, speed);
        assert_eq!(found.len(), 3);
        for (kick, at) in found.iter().zip(at) {
            let late = (kick.at - at / speed) * 1000.0 / f64::from(rate);
            assert!(late.abs() < 0.05, "{late} ms late at {cents} cents");
        }
    }
}

#[test]
fn a_slow_deck_makes_the_right_sound() {
    let track = places(0, 50_000);
    let of = |fault| bits(&play(44_100, &track, &[(10_000, 30_000)], fault, 15_000));
    assert!(of(Fault::Slow(0.5)) == of(Fault::None));
}

#[test]
fn a_slow_deck_is_slow_in_the_block_of_the_first_jump() {
    let track = Track::from_frames(44_100, &places(0, 50_000));
    // With blocks of 512, block 10 goes from 5120 to 5632. The whole blend is inside it.
    for wasted in [0.3, 0.6] {
        let make = || -> Box<dyn Deck> {
            Box::new(Pretend::new(track.clone(), 44_100, &[(5600, 30_000), (9000, 1000)], Fault::Slow(wasted)))
        };
        let found = slowest(&make, &Script::new(12_000), 512, 44_100, 5);
        assert_eq!(found.block, 10);
        // The upper limit is wide, because it depends on the computer.
        assert!((wasted..wasted + 0.3).contains(&found.share), "{} instead of {wasted}", found.share);
    }
}

#[test]
fn the_sound_does_not_depend_on_the_blocks() {
    let track = places(0, 50_000);
    let jumps = [(3000, 20_000), (6001, 20_000), (9000, 1000)];
    for fault in [Fault::None, Fault::Click, Fault::Late(0.15), Fault::Pitch(1.3)] {
        let play = |blocks| run(&mut deck(44_100, &track, &jumps, fault), &Script::new(12_000), &blocks).sound;
        let wanted = bits(&play(Blocks::Same(256)));
        for size in [1, 64, 127, 512, 12_000] {
            assert!(bits(&play(Blocks::Same(size))) == wanted, "{fault:?} with blocks of {size}");
        }
        assert!(bits(&play(Blocks::Cycle(vec![512, 0, 1, 127]))) == wanted, "{fault:?} with changing blocks");
    }
}

#[test]
fn what_is_already_in_the_output_does_not_matter() {
    let track = places(0, 10_000);
    let mut out = vec![[f32::NAN, 9.0]; 5000];
    deck(44_100, &track, &[(2000, 7000)], Fault::None).render(&mut out);
    let wanted = play(44_100, &track, &[(2000, 7000)], Fault::None, 5000);
    assert!(bits(&out) == bits(&wanted));
}

#[test]
fn after_the_end_of_the_track_there_is_silence() {
    for fault in [Fault::None, Fault::Click, Fault::Late(1.0), Fault::Pitch(1.3), Fault::Slow(0.1)] {
        let sound = play(44_100, &places(0, 1000), &[], fault, 3000);
        // Reading between two frames needs a filter, which goes on for a few frames after the end.
        assert!(sound[1050..].iter().all(|f| *f == SILENCE), "{fault:?}");
    }
}

#[test]
fn a_jump_to_the_start_of_the_track_is_exact() {
    let track = places(0, 50_000);
    let earliest = ms(44_100, 10.0);
    let sound = play(44_100, &track, &[(10_000, earliest as u64)], Fault::None, 20_000);
    assert!(sound[10_000..] == track[earliest..earliest + 10_000]);
    assert!(sound.iter().flatten().all(|n| n.is_finite()));
}

#[test]
fn it_ignores_every_press_and_gives_the_track_back() {
    let track = places(0, 20_000);
    let other = Loaded { track: Track::from_frames(44_100, &[SILENCE; 10]), beats: Arc::new(Beats::default()) };
    let script = Script::new(10_000)
        .press(0, Press::Load(other))
        .press(1000, Press::Play)
        .press(2000, Press::CueDown)
        .press(3000, Press::CueUp)
        .press(4000, Press::Quantize(true));
    let recording = run(&mut deck(44_100, &track, &[], Fault::None), &script, &Blocks::Same(256));
    assert!(recording.sound == track[..10_000]);
    assert_eq!(recording.returned.len(), 1);
    let mut deck = deck(44_100, &track, &[], Fault::None);
    assert!(deck.press(Stamped { press: Press::Play, at: 0, heard: 0 }).is_ok());
    assert!(deck.take_back().is_none());
}

#[test]
fn the_status_says_where_the_right_deck_is() {
    let track = places(0, 50_000);
    let mut deck = deck(44_100, &track, &[(5120, 30_000)], Fault::None);
    assert_eq!((deck.status().frame, deck.status().position), (0, 0.0));
    let recording: Recording = run(&mut deck, &Script::new(10_240), &Blocks::Same(512));
    for (i, block) in recording.blocks.iter().enumerate() {
        let next = 512 * (i as u64 + 1);
        assert_eq!(block.status.frame, next);
        assert_eq!(block.status.state, State::Playing);
        assert_eq!(block.status.missing, 0);
        // Which of the two places counts during the blend isn't said. Block 8 ends before it, block 9 at the jump.
        let position = if next < 5120 { next } else { next - 5120 + 30_000 };
        assert_eq!(block.status.position, position as f64, "after block {i}");
    }
}
