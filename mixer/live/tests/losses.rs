//! A player that comes late, goes away and comes back, while the other one goes on. Rules 105 to 109.
#![allow(clippy::disallowed_macros)]

use mixer_bench::measure::click;
use mixer_bench::signals::Random;
use mixer_core::{CEILING, Channel, Control, Frame, SILENCE};
use mixer_live::pretend::{Player, Scene, Wires, output, play};
use mixer_live::{Blocks, State, input};
use std::f64::consts::TAU;

const FOREVER: f64 = f64::INFINITY;

/// Numbers that look random, and can be asked for in any order.
fn numbers(seed: u64) -> impl Fn(u64) -> Frame {
    move |i| {
        let mut r = Random::new((seed << 40) ^ i);
        [r.signed() * 0.4, r.signed() * 0.4]
    }
}

/// Everything open: both tracks in the room, and Cue on one of them.
fn open(cue: Channel) -> Vec<(f64, Control, f32)> {
    let one = |c| (0.0, c, 1.0);
    vec![
        one(Control::Slider(Channel::A)),
        one(Control::Slider(Channel::B)),
        one(Control::Cue(cue)),
        one(Control::Phones),
        one(Control::Main),
    ]
}

/// How many numbers of these outputs differ.
fn differ(a: &[f32], b: &[f32], outputs: &[usize]) -> usize {
    assert_eq!(a.len(), b.len());
    outputs
        .iter()
        .map(|&o| output(a, 4, o).iter().zip(output(b, 4, o)).filter(|(a, b)| a.to_bits() != b.to_bits()).count())
        .sum()
}

#[test]
fn the_other_player_keeps_every_bit() {
    let goes = [
        vec![(1.0, FOREVER)],
        vec![(0.0, 1.0)],
        vec![(0.0, 1.0), (1.5, 2.0), (2.003, 2.4), (2.41, FOREVER)],
        // A loose plug.
        (0..60).map(|i| (1.0 + f64::from(i) * 0.03, 1.025 + f64::from(i) * 0.03)).collect(),
    ];
    for wires in [Wires::Own, Wires::Card] {
        for one_that_goes in Channel::ALL {
            let stays = Channel::ALL[usize::from(one_that_goes == Channel::A)];
            let run = |there: &[(f64, f64)], seed| {
                let moving = Player::new(120.0, numbers(seed)).pieces(240, 40).there(there);
                let steady = Player::new(-90.0, numbers(2)).pieces(128, 40);
                let players = if one_that_goes == Channel::A { [moving, steady] } else { [steady, moving] };
                play(&Scene::new(wires, players, 4.0).hands(&open(stays)), |_, _, _| ())
            };
            let never = run(&[], 1);
            assert!(output(&never, 4, 3).iter().filter(|x| **x != 0.0).count() > 150_000, "the steady one plays");
            for there in &goes {
                let real = run(there, 1);
                assert_eq!(differ(&real, &never, &[3, 4]), 0, "{wires:?}, {one_that_goes:?} goes, {there:?}");
                assert!(differ(&real, &never, &[1, 2]) > 1_000, "it was in the room");
                // In the room the two share one limiter, and here it has nothing to do. Half a second after the end of
                // the one, not a bit of the room remembers it.
                if there.last().is_some_and(|last| last.1 <= 1.0) {
                    let end = |all: &[f32]| all[4 * 72_000..].to_vec();
                    assert_eq!(differ(&end(&real), &end(&never), &[1, 2]), 0, "{wires:?}, {one_that_goes:?} has gone");
                }
            }
        }
    }
}

/// A note of one player in the room, at the full volume of 1.0.
fn note(wires: Wires, hz: f64, there: &[(f64, f64)], see: impl FnMut(f64, &mixer_live::View, &[f32])) -> Vec<Frame> {
    let sound = move |i: u64| [(0.5 * (TAU * hz * i as f64 / 48_000.0).sin()) as f32; 2];
    let players = [Player::new(0.0, sound).there(there), Player::new(0.0, |_| SILENCE)];
    let all = play(&Scene::new(wires, players, 2.0).hands(&open(Channel::B)), see);
    all.as_chunks::<4>().0.iter().map(|f| [f[0] * 4.0, f[1] * 4.0]).collect()
}

/// What appears above 3 kHz when a low note stops and comes back. 0 dB is the note itself.
#[test]
fn a_loss_fades_when_the_player_has_a_connection_of_its_own() {
    let part = |all: &[Frame], from: f64, to: f64| all[(from * 48e3) as usize..(to * 48e3) as usize].to_vec();
    for hz in [50.0, 100.0] {
        // The moment is not at a zero of the note.
        let there = [(0.0, 1.0061), (1.5, FOREVER)];
        let own = note(Wires::Own, hz, &there, |_, _, _| ());
        let card = note(Wires::Card, hz, &there, |_, _, _| ());
        let db = |all: &[Frame], from, to| click(&part(all, from, to), 48_000).db;
        let (still, goes, comes) = (db(&own, 0.5, 0.9), db(&own, 0.9, 1.2), db(&own, 1.4, 1.8));
        let cable = db(&card, 0.9, 1.2);
        println!("{hz} Hz: still {still:.0} dB, goes {goes:.0} dB, comes {comes:.0} dB. Card: cut {cable:.0} dB");
        assert!(still < -90.0 && goes < -50.0 && comes < -70.0);
        // A cable that comes out of the card itself is a hard cut. Nobody announces it, so nothing can fade.
        assert!(cable > -30.0, "the measure finds a cut");
    }
}

/// It comes back with the same delay as before, so the beats lie where they lay.
#[test]
fn a_return_has_the_same_delay() {
    const AT: [u64; 2] = [43_200, 86_400];
    let one = |i: u64| if AT.contains(&i) { [0.5; 2] } else { SILENCE };
    let players = [Player::new(0.0, one).there(&[(0.0, 1.2), (1.3, FOREVER)]), Player::new(0.0, |_| SILENCE)];
    let all = play(&Scene::new(Wires::Own, players, 2.0).hands(&open(Channel::B)), |_, _, _| ());
    let room = output(&all, 4, 1);
    let found: Vec<u64> = (0..room.len()).filter(|&i| room[i].abs() > 0.2).map(|i| i as u64).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[1] - found[0], AT[1] - AT[0]);
}

#[test]
fn the_states_tell_the_story() {
    let mut story: Vec<(State, f64)> = Vec::new();
    note(Wires::Own, 100.0, &[(0.3, 0.8), (1.4, FOREVER)], |seconds, view, _| {
        let state = view.players[0].state;
        if story.last().is_none_or(|(s, _)| *s != state) {
            story.push((state, seconds));
        }
        assert!(seconds < 0.02 || view.players[1].state == State::Playing, "B at {seconds}");
        let levels = view.levels.unwrap();
        // The light falls by 20 dB in 1.7 seconds, as every light of the mixer.
        if state == State::Stopped && seconds > 1.3 {
            assert!(levels[0] < 0.27 && levels[1] < 0.27, "{levels:?}");
        }
    });
    println!("{story:?}");
    use State::*;
    let states: Vec<State> = story.iter().map(|s| s.0).collect();
    assert_eq!(states, [Never, Filling, Playing, Late, Stopped, Filling, Playing]);
    // 100 ms after the last piece it counts as gone.
    assert!((0.89..0.91).contains(&story[4].1), "{story:?}");
    // It can be heard within 20 ms after it came, and is gone within 20 ms after it went.
    assert!(story[2].1 < 0.32 && story[3].1 < 0.82 && story[6].1 < 1.42, "{story:?}");
}

/// A piece that comes later than planned costs one short gap, and the sound comes back by itself.
#[test]
fn one_very_late_piece() {
    let (mut feed, mut inlet) = input(48_000, Blocks::default());
    feed.start(48_000).unwrap();
    let mut out = [SILENCE; 128];
    let (mut silent, mut stops, mut waits) = (0, Vec::new(), Vec::new());
    for k in 1..1_000_u64 {
        let now = k * 128 * 1_000_000 / 48;
        // For 20 ms nothing comes. Then everything comes at once.
        let pieces = match k {
            500..508 => 0,
            508 => 9,
            _ => 1,
        };
        for _ in 0..pieces {
            feed.push(&[[0.25; 2]; 128], now);
        }
        inlet.read(&mut out, now + 1_000);
        if k > 100 {
            silent += out.iter().filter(|x| x[0] < 0.24).count();
        }
        stops.push(inlet.stops());
        waits.push((k * 128) as f64 - inlet.place());
        assert!(out.iter().all(|x| (0.0..0.2501).contains(&x[0])));
    }
    println!("{silent} frames too quiet");
    assert_eq!(*stops.last().unwrap(), 1);
    assert!((500..2_500).contains(&silent), "{silent} frames too quiet");
    assert_eq!(inlet.state(0), State::Playing);
    assert!((waits[400] - waits[998]).abs() < 1.0, "the delay was {} and is {}", waits[400], waits[998]);
}

/// Nothing comes for 20 ms, and then the missing pieces come one after the other, a little faster than the sound. So the sound
/// may begin while some are still missing. The delay must not stay too long because of that.
#[test]
fn late_pieces_that_come_one_by_one() {
    for apart in [0.02, 0.3, 0.7, 1.0, 1.5, 2.0] {
        let (mut feed, mut inlet) = input(48_000, Blocks::default());
        feed.start(48_000).unwrap();
        let (mut made, mut next, mut out, mut most) = (0_u64, 0.0_f64, [SILENCE; 128], 0.0_f64);
        for k in 1..=3_000_u64 {
            let seconds = (k * 128) as f64 / 48e3 + 1e-6;
            loop {
                let ready = (made + 1) as f64 * 128.0 / 48e3;
                let comes =
                    if (2.0..2.02).contains(&ready) { 2.02 } else { ready }.max(if ready > 2.0 { next } else { 0.0 });
                if comes > seconds {
                    break;
                }
                feed.push(&[[0.25; 2]; 128], (comes * 1e9) as u64);
                (made, next) = (made + 1, comes + apart / 1e3);
            }
            inlet.read(&mut out, (seconds * 1e9) as u64);
            if seconds > 2.12 {
                most = most.max(((k * 128) as f64 - inlet.place() - (inlet.line() - 128) as f64).abs());
            }
        }
        println!("{apart} ms apart: at most {most:.0} frames off, {} gaps", inlet.stops());
        assert!(most < 150.0 && (1..=5).contains(&inlet.stops()), "{apart} ms: {most} frames, {} gaps", inlet.stops());
    }
}

/// The driver says that the player is gone, and the connection starts again at once. Nothing of the old stream comes after
/// something of the new one, and what was lost in between makes no jump in the sound.
#[test]
fn a_connection_that_starts_again_at_once() {
    let (mut feed, mut inlet) = input(48_000, Blocks::default());
    feed.start(48_000).unwrap();
    let (mut out, mut all) = ([SILENCE; 128], Vec::new());
    for k in 1..400_u64 {
        let now = k * 128 * 1_000_000 / 48;
        if k == 200 {
            feed.stop();
            feed.start(48_000).unwrap();
        }
        let x = if k < 200 { 0.25 } else { -0.25 };
        feed.push(&[[x; 2]; 128], now);
        inlet.read(&mut out, now + 1_000);
        all.extend(out.map(|x| x[0]));
    }
    assert_eq!(inlet.stops(), 1);
    let turn = all.iter().position(|x| *x < 0.0).unwrap();
    assert!(all[turn..].iter().all(|x| *x <= 0.0), "nothing old after something new");
    // The fastest thing in it is the fade of 2 ms.
    assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.25 * 1.9 / 96.0));
    assert_eq!(all[all.len() - 1], -0.25);
}

/// Players that come and go at any time, with any clock, piece and block.
#[test]
fn random_evenings() {
    for seed in 0..60 {
        let mut r = Random::new(seed);
        let times = |r: &mut Random| {
            let (mut at, mut there) = (f64::from(r.unit()) * 0.5, Vec::new());
            while at < 2.0 {
                let (long, pause) = (f64::from(r.unit()).powi(2), f64::from(r.unit()).powi(3) * 0.6);
                there.push((at, at + long));
                at += long + pause;
            }
            there
        };
        let (moving, away) = (times(&mut r), times(&mut r));
        let wires = [Wires::Own, Wires::Own, Wires::Card][r.below(3)];
        let sizes = [32, 64, 128, 240, 256, 480];
        let mut scene = Scene::new(wires, [Player::new(0.0, |_| SILENCE), Player::new(0.0, |_| SILENCE)], 2.5);
        scene.block = sizes[r.below(6)];
        scene.told = r.below(2) == 0;
        // In every third one the card goes away too.
        scene.away = if seed % 3 == 0 { away } else { Vec::new() };
        scene.hands = open(Channel::B);
        let ppm = [f64::from(r.signed()) * 300.0, f64::from(r.signed()) * 300.0];
        let piece = [sizes[r.below(6)], sizes[r.below(6)]];
        let run = |there: &[(f64, f64)]| {
            let mut scene = scene.clone();
            let make = |i: usize| Player::new(ppm[i], numbers(i as u64 + 10)).pieces(piece[i], 48);
            scene.players = [make(0).there(there), make(1)];
            play(&scene, |_, _, _| ())
        };
        let (real, never) = (run(&moving), run(&[]));
        assert_eq!(differ(&real, &never, &[3, 4]), 0, "seed {seed}");
        assert!(real.iter().all(|x| x.abs() <= CEILING), "seed {seed}: louder than the limiter allows");
    }
}
