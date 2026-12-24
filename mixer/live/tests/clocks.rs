//! Two clocks that differ, pieces that come late, and what the sound between two frames is worth. Rules 101 to 104.
#![allow(clippy::disallowed_macros)]

use mixer_core::{Channel, Control, SILENCE};
use mixer_live::pretend::{Player, Scene, Wires, delay, play};
use mixer_live::{Blocks, State, input};

const RATE: f64 = 48_000.0;

/// A in the room and B in the headphones. With a steady 0.25 from both, every number that comes out is 0.125 as long as
/// neither fades.
fn open() -> Vec<(f64, Control, f32)> {
    [Control::Slider(Channel::A), Control::Cue(Channel::B), Control::Main, Control::Phones]
        .map(|c| (0.0, c, 1.0))
        .to_vec()
}

fn steady(out: &[f32]) -> bool {
    out.iter().all(|x| (x - 0.125).abs() < 1e-5)
}

/// The reserve stays near its line and never runs out, and the speed settles at the difference of the clocks.
#[test]
fn a_reserve_stays_at_its_line() {
    // Millionths of A and B, their pieces, the block of the card, and how late a piece may be.
    let cases = [
        ([0.0, 50.0], [128, 128], 128, 0),
        ([300.0, -300.0], [128, 128], 128, 48),
        ([-300.0, 200.0], [240, 64], 128, 48),
        ([100.0, -100.0], [480, 128], 256, 48),
        ([150.0, -20.0], [128, 32], 64, 24),
    ];
    for (ppm, piece, block, late) in cases {
        let player = |i: usize| Player::new(ppm[i], |_| [0.25; 2]).pieces(piece[i], late);
        let mut scene = Scene::new(Wires::Own, [player(0), player(1)], 60.0).hands(&open());
        scene.block = block;
        let (mut far, mut sum, mut count) = ([0.0_f64; 2], [0.0; 2], 0.0);
        play(&scene, |seconds, view, out| {
            if seconds < 0.5 {
                return;
            }
            assert!(steady(out), "it fades at {seconds} s, {ppm:?} {piece:?}");
            for (i, p) in view.players.iter().enumerate() {
                assert_eq!((p.state, p.stops), (State::Playing, 0), "player {i} at {seconds} s, {ppm:?} {piece:?}");
                far[i] = far[i].max(f64::from((p.reserve - p.line as f32).abs()));
                if seconds > 30.0 {
                    sum[i] += f64::from(p.ppm);
                }
            }
            count += f64::from(u8::from(seconds > 30.0));
        });
        for ((sum, far), ppm) in sum.iter().zip(far).zip(ppm) {
            let mean = sum / count;
            println!("{ppm} millionths, {piece:?}, block {block}: at most {far:.0} frames off, {mean:.1} millionths");
            assert!((mean - ppm).abs() < 8.0, "{mean} instead of {ppm}");
            // A piece that comes late looks like a smaller reserve until it is there.
            assert!(far < 30.0 + late as f64, "{far} frames off");
        }
    }
}

/// The card stands still for a moment and says nothing. A short one makes the reserve a little too full, a longer one much too
/// full. Neither may be heard again seconds later.
#[test]
fn a_card_that_stands_still_for_a_moment() {
    for (ppm, blocks) in [(-300.0, 1), (-300.0, 2), (-300.0, 3), (100.0, 2), (0.0, 20), (-100.0, 60)] {
        let player = |ppm| Player::new(ppm, |_| [0.25; 2]).pieces(128, 48);
        let mut scene = Scene::new(Wires::Own, [player(ppm), player(-ppm)], 30.0).hands(&open());
        scene.told = false;
        scene.away = vec![(15.0, 15.0 + (f64::from(blocks) - 0.5) * 128.0 / RATE)];
        let (mut last, mut quiet) = (None, 0);
        play(&scene, |seconds, view, out| {
            quiet += usize::from(seconds > 15.3 && !steady(out));
            last = Some(*view);
        });
        let players = last.unwrap().players;
        println!("{ppm} millionths, {blocks} blocks: {quiet} quiet blocks, {:?} gaps", players.map(|p| p.stops));
        assert_eq!(quiet, 0, "{ppm} millionths, {blocks} blocks");
        for p in players {
            // Three blocks are just at the border.
            let gaps = if blocks == 3 { 0..=1 } else { u64::from(blocks > 3)..=u64::from(blocks > 3) };
            assert!((p.reserve - p.line as f32).abs() < 78.0 && gaps.contains(&p.stops), "{p:?}");
        }
    }
}

/// The card asks for more at once than somebody promised. The reserve grows, and the player isn't silent forever.
#[test]
fn a_block_that_is_longer_than_promised() {
    for block in [305, 512, 1024, 4096] {
        let (mut feed, mut inlet) = input(48_000, Blocks::default());
        feed.start(48_000).unwrap();
        let (mut made, mut out, mut waits) = (0_usize, vec![SILENCE; block], Vec::new());
        // First as promised for a second, then longer.
        let (mut at, mut stops) = (0, 0);
        while at < 480_000 {
            let n = if at < 48_000 { 128 } else { block };
            at += n;
            while made + 128 <= at {
                made += 128;
                feed.push(&[[0.25; 2]; 128], made as u64 * 1_000_000 / 48);
            }
            inlet.read(&mut out[..n], at as u64 * 1_000_000 / 48 + 1_000);
            waits.push(at as f64 - inlet.place());
            if at > 96_000 {
                assert_eq!(inlet.state(0), State::Playing, "block {block}");
                assert!(out[..n].iter().all(|x| (x[0] - 0.25).abs() < 2e-5), "block {block}");
            } else {
                stops = inlet.stops();
            }
        }
        assert_eq!((inlet.stops(), inlet.line()), (stops, 128 + block + 24 + 96 + 48));
        assert!((waits[waits.len() - 1] - (inlet.line() - block) as f64).abs() < 3.0, "block {block}: {waits:?}");
    }
}

/// Without the correction the same clocks run out of sound. So the test above can fail.
#[test]
fn a_clock_that_is_too_far_off_is_noticed() {
    let far_off = Player::new(-5_000.0, |_| SILENCE);
    let good = Player::new(0.0, |_| SILENCE);
    let mut last = None;
    play(&Scene::new(Wires::Own, [far_off, good], 20.0), |_, view, _| last = Some(*view));
    let players = last.unwrap().players;
    assert!(players[0].stops > 2, "{players:?}");
    assert_eq!(players[1].stops, 0);
}

/// Every frame that comes out is the wave of the player at the place that was read. One frame at a time, so the place of
/// each is known.
#[test]
fn the_wave_stays_the_wave() {
    for (hz, most) in [(50.0, -95.0), (1_000.0, -95.0), (10_000.0, -95.0), (18_000.0, -90.0)] {
        let turn = std::f64::consts::TAU * hz / RATE;
        let blocks = Blocks { piece: 128, card: 1, late: 48 };
        let (mut feed, mut inlet) = input(48_000, blocks);
        feed.start(48_000).unwrap();
        let (mut made, mut worst, mut heard) = (0_u64, 0.0_f64, 0);
        for i in 0..96_000_u64 {
            let seconds = i as f64 / RATE + 1e-6;
            while (made + 128) as f64 / (RATE * 1.0002) <= seconds {
                let piece: Vec<_> = (made..made + 128).map(|k| [(turn * k as f64).sin() as f32, 0.5]).collect();
                made += 128;
                feed.push(&piece, (made as f64 / (RATE * 1.0002) * 1e9) as u64);
            }
            let (place, playing) = (inlet.place(), inlet.state(0) == State::Playing);
            let mut out = [SILENCE];
            inlet.read(&mut out, (seconds * 1e9) as u64);
            // It is open 10 ms after it began.
            heard += usize::from(playing);
            if heard > 500 {
                worst = worst.max((f64::from(out[0][0]) - (turn * place).sin()).abs());
                worst = worst.max(f64::from(out[0][1] - 0.5).abs());
            }
        }
        let db = 20.0 * worst.log10();
        println!("{hz} Hz: {db:.1} dB");
        assert!(heard > 90_000 && db < most, "{hz} Hz: {db:.1} dB, {heard} frames");
    }
}

#[test]
fn the_delay_is_what_the_line_says() {
    for (piece, block) in [(64, 64), (128, 128), (256, 128), (128, 256), (480, 256)] {
        let line = Blocks { piece, card: block, late: 48 }.line(48_000);
        assert_eq!(line, piece + block + 24 + 96 + 48);
        // The limiter of the mixer needs 72 frames.
        assert_eq!(delay(Wires::Own, piece, block), line + 72, "piece {piece}, block {block}");
        assert_eq!(delay(Wires::Card, piece, block), block + 72);
    }
}
