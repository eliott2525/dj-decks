//! The card of the mixer: its inputs and outputs by number, four levels, silence, and what happens when it goes away itself.
//! Rules 100 and 110 to 116.
#![allow(clippy::disallowed_macros)]

use mixer_core::{CEILING, Channel, Control, Frame, SILENCE};
use mixer_live::pretend::{Player, Scene, Wires, output, play};
use mixer_live::{Blocks, Card, IN, LiveMixer, OUT, Source, State, View, Watch, input};

fn numbers(seed: u64) -> impl Fn(u64) -> Frame + Copy {
    move |i| {
        let mut r = mixer_bench::signals::Random::new((seed << 40) ^ i);
        [r.signed() * 0.5, r.signed() * 0.5]
    }
}

fn on(controls: &[Control]) -> Vec<(f64, Control, f32)> {
    controls.iter().map(|&c| (0.0, c, 1.0)).collect()
}

const A: Control = Control::Slider(Channel::A);
const B: Control = Control::Slider(Channel::B);
const CUE_A: Control = Control::Cue(Channel::A);
const CUE_B: Control = Control::Cue(Channel::B);

/// Input 1 to output 1, and so on, in every bit. The numbers are the ones of the wiring plan of the first mixer.
#[test]
fn every_number_is_where_the_plan_says() {
    assert_eq!((IN, OUT), ([[1, 2], [3, 4]], [[1, 2], [3, 4]]));
    let players = [1, 2].map(|seed| Player::new(0.0, numbers(seed)));
    for (ins, outs) in [(4, 4), (8, 8), (5, 6)] {
        for (slider, cue, room, ears) in [(A, CUE_B, 1, 2), (B, CUE_A, 2, 1)] {
            let mut scene = Scene::new(Wires::Card, players.clone(), 0.5);
            (scene.ins, scene.outs) = (ins, outs);
            let all = play(&scene.hands(&on(&[slider, cue, Control::Main, Control::Phones])), |_, _, _| ());
            // Everything is open after 30 ms, and the limiter makes the sound 72 frames late.
            for i in 2_000..23_000 {
                let [r, p] = [room, ears].map(|seed| numbers(seed)(i as u64 - 72).map(|x| x * 0.5));
                let frame = &all[i * outs..(i + 1) * outs];
                assert_eq!(frame[..4], [r[0], r[1], p[0], p[1]], "frame {i}, {ins} in and {outs} out");
                assert!(frame[4..].iter().all(|x| *x == 0.0));
            }
        }
    }
}

/// Only one input carries sound at a time. Its light moves and no other one does.
#[test]
fn four_inputs_have_four_levels() {
    for input in 1..=4 {
        let one =
            move |channel: usize| move |_: u64| [channel, channel + 1].map(|c| if c == input { 0.25_f32 } else { 0.0 });
        for wires in [Wires::Card, Wires::Own] {
            let players = [Player::new(0.0, one(1)), Player::new(0.0, one(3))];
            let mut last = None;
            play(&Scene::new(wires, players, 0.2), |_, view, _| last = Some(*view));
            let levels = last.unwrap().levels.unwrap();
            for (i, level) in levels.iter().enumerate() {
                let right = if i + 1 == input { 0.25 } else { 0.0 };
                assert!((level - right).abs() < 1e-4, "{wires:?}, input {input}: {levels:?}");
            }
        }
    }
}

/// A factor for each input makes left and right equal. The light shows what goes into the mixer.
#[test]
fn a_trim_makes_left_and_right_equal() {
    let mut mixer = LiveMixer::new(48_000, Source::card());
    let shared = mixer.shared();
    for (input, factor) in [(1, 0.5), (4, 2.0), (2, f32::NAN), (0, 3.0), (5, 3.0)] {
        shared.trim(input, factor);
    }
    let (sound, mut out) = ([0.4, 0.2, 0.3, 0.15].repeat(128), [0.0; 512]);
    for k in 1..400 {
        mixer.fill(&sound, 4, &mut out, 4, k * 2_666_667);
    }
    let levels = shared.look(&mut Watch::default(), 400 * 2_666_667).levels.unwrap();
    assert!(levels.iter().zip([0.2, 0.2, 0.3, 0.3]).all(|(a, b)| (a - b).abs() < 1e-3), "{levels:?}");
}

/// Loud players that come and go, a card that comes and goes, and every knob at an end. With both sliders closed and no Cue,
/// all four outputs are exactly 0.
#[test]
fn closed_is_closed() {
    let there = [(0.2, 0.9), (1.1, f64::INFINITY)];
    let others = [
        vec![],
        vec![Control::Gain(Channel::A), Control::Low(Channel::B), Control::EchoAmount, Control::Echo(Channel::A)],
        vec![Control::Blend, Control::ReverbAmount, Control::Reverb(Channel::B), Control::Filter(Channel::A)],
    ];
    for wires in [Wires::Card, Wires::Own] {
        let players = [Player::new(90.0, numbers(1)).there(&there), Player::new(-90.0, numbers(2)).pieces(240, 48)];
        let run = |controls: &[Control]| {
            let scene = Scene::new(wires, players.clone(), 2.0).away(&[(1.4, 1.7)]);
            play(&scene.hands(&on(controls)), |_, _, _| ())
        };
        for other in &others {
            let mut controls = vec![Control::Main, Control::Phones];
            controls.extend(other);
            assert!(run(&controls).iter().all(|x| x.to_bits() == 0), "{wires:?} {other:?}");
        }
        // A slider alone reaches only the room, and Cue alone only the headphones.
        let count = |all: &[f32], o| output(all, 4, o).iter().filter(|x| **x != 0.0).count();
        let room = run(&[Control::Main, Control::Phones, A, B]);
        assert!(count(&room, 1) > 50_000 && count(&room, 3) + count(&room, 4) == 0);
        let phones = run(&[Control::Main, Control::Phones, CUE_A, CUE_B]);
        assert!(count(&phones, 3) > 50_000 && count(&phones, 1) + count(&phones, 2) == 0);
    }
}

/// What a window sees: the state of the card, of A and of B, and whether there are levels.
fn seen(view: &View) -> (Card, State, State, bool) {
    let [a, b] = view.players;
    (view.card, a.state, b.state, view.levels.is_some())
}

/// One player away and the whole card away are never the same thing, whether a driver says so or not.
#[test]
fn a_lost_card_is_not_a_lost_player() {
    for told in [true, false] {
        for wires in [Wires::Own, Wires::Card] {
            let players = [Player::new(50.0, numbers(1)).there(&[(0.0, 1.0)]), Player::new(0.0, numbers(2))];
            let mut scene = Scene::new(wires, players, 4.0).away(&[(2.0, 3.0)]);
            scene.told = told;
            scene.hands = on(&[A, B, Control::Main]);
            let mut looks = Vec::new();
            let all = play(&scene, |seconds, view, _| looks.push((seconds, *view)));
            let at = |t: f64| looks.iter().find(|(s, _)| *s >= t).unwrap().1;
            // A player on the card itself only becomes quiet.
            let gone = if wires == Wires::Own { State::Stopped } else { State::Playing };
            assert_eq!(seen(&at(0.9)), (Card::Running, State::Playing, State::Playing, true));
            assert_eq!(seen(&at(1.9)), (Card::Running, gone, State::Playing, true));
            assert_eq!(seen(&at(2.3)), (Card::Gone, State::Unknown, State::Unknown, false), "told: {told}");
            assert_eq!(seen(&at(3.1)), (Card::Running, gone, State::Playing, true));
            // A sends nothing any more, so its light doesn't show the sound from before.
            assert_eq!(at(3.1).levels.unwrap()[..2], [0.0; 2]);
            assert!(at(2.3).says()[0].contains("sound card of the mixer is gone"));
            assert_eq!(at(1.9).says().len(), usize::from(wires == Wires::Own), "{:?}", at(1.9).says());
            // B is back in the room, without a step.
            let room = output(&all, 4, 1);
            let first = (143_000..room.len()).find(|&i| room[i] != 0.0).unwrap();
            // The outputs stay closed for 40 ms.
            assert!((144_000 + 1_700..144_000 + 2_600).contains(&first), "{first}");
            assert_eq!((at(1.9).losses, at(3.1).losses), (0, 1));
            assert!(room[first..first + 48].iter().all(|x| x.abs() < 0.05), "it rises");
            assert!(room[170_000..].iter().any(|x| x.abs() > 0.2));
        }
    }
}

/// A hand closes something while the card is away. When it is back, nothing of it is heard, not even for a moment.
#[test]
fn what_was_closed_meanwhile_is_closed() {
    let close = [vec![A, CUE_A], vec![Control::Main, Control::Phones]];
    for (wires, told, close) in [Wires::Own, Wires::Card]
        .into_iter()
        .flat_map(|w| [(w, true, &close[0]), (w, false, &close[0]), (w, true, &close[1])])
    {
        let players = [Player::new(50.0, numbers(1)), Player::new(0.0, |_| SILENCE)];
        let mut scene = Scene::new(wires, players, 2.5).away(&[(1.0, 2.0)]);
        scene.told = told;
        scene.hands = on(&[A, CUE_A, Control::Main, Control::Phones]);
        scene.hands.extend(close.iter().map(|&c| (1.5, c, 0.0)));
        let all = play(&scene, |_, _, _| ());
        assert!(all[..4 * 47_000].iter().filter(|x| **x != 0.0).count() > 100_000, "it was open before");
        let after = all[4 * 48_000..].iter().filter(|x| **x != 0.0).count();
        assert_eq!(after, 0, "{wires:?}, told: {told}, {close:?}");
    }
}

/// The card and a player go together, and only the card comes back, after more than an hour. The moments are counted in 32
/// bits of microseconds, and those begin again after 71.6 minutes. The old sound must not look new then.
#[test]
fn an_hour_later_nothing_old_looks_new() {
    for phase in 0..32 {
        let (mut feed, inlet) = input(48_000, Blocks::default());
        feed.start(48_000).unwrap();
        let mut mixer = LiveMixer::new(48_000, [Source::Own(Box::new(inlet)), Source::Card { first: 3 }]);
        let shared = mixer.shared();
        for c in [A, Control::Main] {
            shared.turn(c, 1.0);
        }
        let (mut out, mut last) = ([0.0; 512], 0);
        for k in 1..100 {
            last = k * 128 * 1_000_000 / 48;
            feed.push(&[[0.5; 2]; 128], last);
            mixer.fill(&[], 0, &mut out, 4, last + 1_000);
        }
        assert!(out[0] > 0.2);
        shared.card_gone();
        // 80 ms before that moment, until 30 ms after it.
        let begin = last + (1 << 32) * 1_000 - 80_000_000 + phase * 83_333;
        for k in 0..42 {
            mixer.fill(&[], 0, &mut out, 4, begin + k * 128 * 1_000_000 / 48);
            assert!(out.iter().all(|x| *x == 0.0), "phase {phase}, block {k}");
        }
    }
}

/// Every sentence fits what really happened.
#[test]
fn the_sentences_are_true() {
    let steady = || Player::new(0.0, |_| [0.25; 2]);
    let goes = || steady().there(&[(0.0, 1.0)]);
    let at_the_end = |wires, players: [Player; 2]| {
        let mut says = Vec::new();
        play(&Scene::new(wires, players, 7.0), |_, view, _| says = view.says());
        says
    };
    assert_eq!(at_the_end(Wires::Own, [steady(), steady()]), Vec::<String>::new());
    let one = at_the_end(Wires::Own, [steady(), goes()]);
    assert_eq!(one, ["Player B sends nothing any more. Player A isn't touched by it."]);
    let both = at_the_end(Wires::Own, [goes(), goes()]);
    assert_eq!(both, ["Neither player sends anything any more. The mixer and its sound card still run."]);
    let never = at_the_end(Wires::Own, [goes(), steady().there(&[])]);
    assert_eq!(never, ["Player A sends nothing any more.", "Player B hasn't come yet."]);
    let cable = at_the_end(Wires::Card, [steady(), goes()]);
    assert!(cable.len() == 1 && cable[0].starts_with("Nothing comes in on inputs 3 and 4 (player B)."), "{cable:?}");
    let plug = at_the_end(Wires::Card, [Player::new(0.0, |_| [0.25, 0.0]), steady()]);
    assert!(plug.len() == 1 && plug[0].starts_with("Nothing comes in on input 2, and input 1 has sound"), "{plug:?}");

    // The card runs and brings nothing. That is not the fault of a player.
    let mut mixer = LiveMixer::new(48_000, Source::card());
    let shared = mixer.shared();
    let (mut watch, mut out) = (Watch::default(), [0.0; 512]);
    for k in 1..2_500 {
        mixer.fill(&[], 4, &mut out, 4, k * 2_666_667);
    }
    let says = shared.look(&mut watch, 2_500 * 2_666_667).says();
    assert!(says.len() == 1 && says[0].starts_with("The sound card runs, but it brings too little"), "{says:?}");
    assert_eq!(shared.short(), 2_499 * 128, "each frame counts once");

    // A player at another rate.
    let (mut feed, inlet) = input(48_000, Blocks::default());
    let mut mixer = LiveMixer::new(48_000, [Source::Own(Box::new(inlet)), Source::Card { first: 1 }]);
    let shared = mixer.shared();
    assert!(feed.start(44_100).is_err());
    mixer.fill(&[0.25; 512], 4, &mut out, 4, 1);
    let says = shared.look(&mut Watch::default(), 1).says();
    assert_eq!(says, ["Player A sends 44100 frames per second, and the mixer needs 48000. It can't be heard."]);
    feed.start(48_000).unwrap();
    feed.push(&[[0.25; 2]; 128], 2);
    mixer.fill(&[0.25; 512], 4, &mut out, 4, 3);
    assert_eq!(shared.look(&mut Watch::default(), 3).players[0].state, State::Filling);
}

/// What a player sent before is never heard after the card is back. The left side is always equally loud, and the right side
/// says when it was sent. So the two together tell the time of each frame, also while the sound still rises.
#[test]
fn nothing_old_comes_out_of_a_card_that_is_back() {
    for away in [0.01, 0.05, 0.15, 0.3, 1.0, 10.0] {
        let (mut feed, inlet) = input(48_000, Blocks::default());
        feed.start(48_000).unwrap();
        let mut mixer = LiveMixer::new(48_000, [Source::Own(Box::new(inlet)), Source::Card { first: 1 }]);
        let shared = mixer.shared();
        for c in [A, Control::Main] {
            shared.turn(c, 1.0);
        }
        let (mut made, mut out, mut heard) = (0, [0.0; 512], 0);
        for k in 1..(48_000 * 12 / 128) as u64 {
            let now = k * 128 * 1_000_000 / 48;
            let piece: Vec<Frame> = (made..made + 128).map(|i| [0.25, i as f32 / 960_000.0]).collect();
            made += 128;
            feed.push(&piece, now);
            let seconds = now as f64 / 1e9;
            if (1.0..1.0 + away).contains(&seconds) {
                shared.card_gone();
                continue;
            }
            mixer.fill(&[], 0, &mut out, 4, now + 1_000);
            for (j, x) in out.as_chunks::<4>().0.iter().enumerate().filter(|(_, x)| seconds > 1.0 && x[0] > 1e-3) {
                // The reserve of 424 frames and the 72 of the limiter.
                let sent = f64::from(x[1] / x[0]) * 0.25 * 960_000.0;
                let right = (made + j as u64) as f64 - 496.0;
                assert!((sent - right).abs() < 10.0, "away {away}, at {seconds}: {sent} instead of {right}");
                heard += 1;
            }
        }
        assert!(heard > 40_000, "{heard}");
    }
}

/// Fewer inputs or outputs than the plan needs. Nothing takes the place of what is missing.
#[test]
fn a_card_that_is_too_small_says_so() {
    let mut mixer = LiveMixer::new(48_000, Source::card());
    let shared = mixer.shared();
    for c in [A, B, CUE_A, CUE_B, Control::Main, Control::Phones] {
        shared.turn(c, 1.0);
    }
    let mut out = [0.0; 256];
    let mut view = None;
    for k in 1..200 {
        mixer.fill(&[0.25; 256], 2, &mut out, 2, k * 2_666_667);
        view = Some(shared.look(&mut Watch::default(), k * 2_666_667));
    }
    let view = view.unwrap();
    assert_eq!(view.players.map(|p| p.state), [State::Playing, State::NoInput]);
    assert_eq!(view.levels.unwrap()[2..], [0.0, 0.0]);
    assert_eq!(view.says().len(), 2, "{:?}", view.says());
    // Only the room, and only A in it: a quarter times one half.
    assert!(out.iter().all(|x| *x == 0.125), "{out:?}");
    // Odd sizes.
    for (input, ins, out, outs) in
        [(0, 0, 7, 4), (9, 4, 64, 4), (64, 1, 64, 1), (64, 4, 0, 4), (64, 4, 64, 0), (5, 3, 4096 * 9, 3)]
    {
        let (input, mut out) = (vec![0.3; input], vec![9.0; out]);
        mixer.fill(&input, ins, &mut out, outs, 600_000_000);
        assert!(out.iter().all(|x| x.abs() <= CEILING));
    }
    assert!(shared.short() > 0);
}

/// Numbers that aren't numbers, and enormous ones, from both kinds of players.
#[test]
fn damaged_numbers_stay_harmless() {
    let bad = |i: u64| match i % 5 {
        0 => [f32::NAN, 1.0],
        1 => [f32::INFINITY, f32::NEG_INFINITY],
        2 => [f32::MAX, f32::MIN],
        3 => [1e-40, -1e-40],
        _ => [0.1, -0.1],
    };
    for wires in [Wires::Card, Wires::Own] {
        let sound = move |i: u64| if (20_000..30_000).contains(&i) { bad(i) } else { [0.125; 2] };
        let players = [Player::new(0.0, sound), Player::new(0.0, |_| SILENCE)];
        let all = play(&Scene::new(wires, players, 10.0).hands(&on(&[A, Control::Main])), |_, view, _| {
            assert!(view.levels.unwrap().iter().all(|x| x.is_finite()));
        });
        assert!(all.iter().all(|x| x.is_finite() && x.abs() <= CEILING));
        // The limiter has let go again, and the sound is what it was.
        assert!((all[all.len() - 4] - 0.0625).abs() < 1e-6, "{wires:?}: {}", all[all.len() - 4]);
    }
}
