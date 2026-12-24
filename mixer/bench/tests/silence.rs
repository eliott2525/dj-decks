//! Silence is exactly 0, and every tail ends (rules 42 and 67 of `mixer/SPEC.md`). `MIXER_FULL=1` tries the long tails at
//! every rate.

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::place;
use mixer_bench::leaks::{LASTS_MS, full, loudest, open, other, rates, restless, six_places};
use mixer_bench::signals::{Random, noise, silence};
use mixer_bench::{Mix, at};
use mixer_core::{Channel, Control, Frame, Meters, Mixer, Move};

/// Nothing comes in. Then nothing comes out, wherever the controls are and while they move.
fn silence_in<M: Mix>(make: &impl Fn(u32) -> M) -> Result<usize, String> {
    let mut case = 0;
    let mut try_one = |more: &dyn Fn(u32) -> Vec<Move>, name: &str| {
        case += 1;
        for rate in rates(case) {
            let mut scene = open(rate, Channel::ALL[case % 2], true, 1).with(more(rate));
            scene.sound = scene.sound.map(|s| silence(s.len()));
            let (heard, meters) = scene.hear(make);
            if loudest(&heard.room).max(loudest(&heard.phones)) != 0.0 {
                return Err(format!("{name}, rate {rate}: something comes out"));
            }
            dark(&meters).map_err(|f| format!("{name}, rate {rate}: {f}"))?;
        }
        Ok(())
    };
    for control in Control::ALL {
        for value in six_places(control) {
            try_one(&|_| vec![at(0, control, value)], &format!("{control:?} at {value}"))?;
        }
        let frames = |rate: u32| 0..LASTS_MS * rate as usize / 1000;
        try_one(&|rate| restless(control, rate, frames(rate), 3, 1), &format!("{control:?} moves"))?;
    }
    for seed in 0..20 {
        let mut random = Random::new(seed);
        let moves: Vec<Move> = Control::ALL.map(|c| at(0, c, place(&mut random, c))).to_vec();
        try_one(&|_| moves.clone(), &format!("everything somewhere, seed {seed}"))?;
    }
    Ok(case)
}

/// All lights are off, and no limiter works.
fn dark(m: &Meters) -> Result<(), String> {
    let off =
        [m.channels[0], m.channels[1], m.room, m.phones] == [0.0; 4] && m.room_held == 1.0 && m.phones_held == 1.0;
    if off { Ok(()) } else { Err(format!("a light is on: {m:?}")) }
}

#[test]
fn silence_in_is_silence_out() {
    println!("silence: {} cases", silence_in(&Mixer::new).unwrap());
}

/// Rule 42: with no Cue button pressed and the blend at 0, the headphones are silent, whatever plays.
#[test]
fn the_headphones_are_silent_without_cue() {
    let mut case = 0;
    for control in Control::ALL.into_iter().filter(|c| !matches!(c, Control::Cue(_) | Control::Blend)) {
        for value in six_places(control) {
            case += 1;
            for rate in rates(case) {
                let quiet = [at(0, Control::Cue(Channel::A), 0.0), at(0, Control::Blend, 0.0), at(0, control, value)];
                let heard = open(rate, Channel::A, true, 1).with(quiet).hear(&Mixer::new).0;
                assert_eq!(loudest(&heard.phones), 0.0, "{control:?} at {value}, rate {rate}");
            }
        }
    }
}

/// Plays loud noise for `sound` seconds and then nothing. Gives the seconds from the last sound to the last number that isn't
/// 0. It listens for `limit` seconds and one more. The 1.5 ms by which every sound is late don't count.
fn tail<M: Mix>(make: &impl Fn(u32) -> M, rate: u32, sound: f32, limit: f32, moves: &[Move]) -> Result<f32, String> {
    let mut mix = make(rate);
    moves.iter().for_each(|&m| mix.turn(m).unwrap());
    let second = rate as f32;
    let (loud, all) = ((sound * second) as usize, ((sound + limit + 1.0) * second) as usize);
    let input = [noise(1, 1.0, loud), noise(2, 1.0, loud)];
    // In blocks, because the longest tail would take a lot of memory in one piece.
    let mut out = [silence(4096), silence(4096)];
    let (mut made, mut last) = (0, 0);
    while made < all {
        let [room, phones] = &mut out;
        let part = |s: &[Frame]| -> Vec<Frame> { s.iter().skip(made).take(4096).copied().collect() };
        mix.render([&part(&input[0]), &part(&input[1])], room, phones);
        if let Some(i) = room.iter().zip(phones.iter()).rposition(|(r, p)| *r != [0.0; 2] || *p != [0.0; 2]) {
            last = made + i + 1;
        }
        made += 4096;
    }
    let seconds = (last as f32 - loud as f32 - mix.delay() as f32) / second;
    if seconds > limit {
        return Err(format!("rate {rate}: after {seconds} s, the output still isn't 0"));
    }
    Ok(seconds)
}

/// The lights go out too. They fall by 20 dB in 1.7 s (rule 83), and the specification doesn't say where they end. So this
/// gives them 300 dB.
#[test]
fn the_lights_go_out() {
    let rate = 44_100;
    let (mut mix, second) = (Mixer::new(rate), rate as usize);
    ringing([0.5, 0.5], 0.0, 0.125, 120.0).into_iter().for_each(|m| mix.turn(m).unwrap());
    let (loud, mut room, mut phones) = (noise(1, 8.0, second), silence(second), silence(second));
    mix.render([&loud, &loud], &mut room, &mut phones);
    assert!(dark(&mix.meters()).is_err());
    let nothing = silence(second);
    let dark_after = (1..=26).find(|_| {
        mix.render([&nothing, &nothing], &mut room, &mut phones);
        dark(&mix.meters()).is_ok()
    });
    println!("the lights are out after {dark_after:?} s");
    assert!(dark_after.is_some(), "{:?}", mix.meters());
}

/// Both channels open and in the effects, at the loudest.
fn ringing(amounts: [f32; 2], length: f32, beats: f32, tempo: f32) -> Vec<Move> {
    let mut moves = vec![
        at(0, Control::Main, 1.0),
        at(0, Control::Phones, 1.0),
        at(0, Control::Blend, 0.5),
        at(0, Control::EchoAmount, amounts[0]),
        at(0, Control::ReverbAmount, amounts[1]),
        at(0, Control::ReverbLength, length),
        at(0, Control::EchoBeats, beats),
        at(0, Control::Tempo, tempo),
    ];
    for c in Channel::ALL {
        let channel = [Control::Slider(c), Control::Gain(c), Control::Echo(c), Control::Reverb(c), Control::Low(c)];
        moves.extend(channel.map(|k| at(0, k, 1.0)));
    }
    moves
}

fn long_rates(case: usize) -> Vec<u32> {
    if full() { vec![44_100, 48_000, 96_000, 192_000] } else { vec![[44_100, 48_000][case % 2]] }
}

#[test]
fn the_reverb_ends() {
    // The longest one in 40 s. The specification gives no number for the others, so they get as many times their length.
    for (case, (length, seconds)) in [(1.0, 8.0), (0.5, 1.8), (0.0, 0.4)].into_iter().enumerate() {
        for rate in long_rates(case) {
            let limit = seconds * 5.0;
            let took = tail(&Mixer::new, rate, 0.5, limit, &ringing([0.0, 1.0], length, 0.5, 120.0)).unwrap();
            println!("reverb of {seconds} s, rate {rate}: exactly 0 after {took:.2} s, {limit} s are allowed");
            assert!(took > seconds, "it rings at least for its length, or this test is empty");
        }
    }
}

#[test]
fn the_echo_ends() {
    // The time of one echo, and the time in which rule 67 wants the end of all of them.
    let echoes = [(0.5, 120.0, 0.25, 8.5), (4.0, 60.0, 4.0, 128.0), (0.0625, 250.0, 0.015, 0.51)];
    for (case, (beats, tempo, time, limit)) in echoes.into_iter().enumerate() {
        for rate in long_rates(case) {
            // 10 ms more, because "about 32 echoes" is a rounded number, and the last one rings a little in its own filter.
            let limit = limit + 0.01;
            let took = tail(&Mixer::new, rate, 0.2, limit, &ringing([1.0, 0.0], 0.5, beats, tempo)).unwrap();
            println!("echo of {time} s, rate {rate}: exactly 0 after {took:.2} s, {limit} s are allowed");
            assert!(took > 5.0 * time, "it repeats, or this test is empty");
        }
    }
}

/// Both effects at once, and buttons that were let go while it still played: what is inside rings out.
#[test]
fn both_effects_end_also_after_their_buttons_are_off() {
    for rate in long_rates(0) {
        let mut moves = ringing([1.0, 1.0], 0.5, 0.5, 120.0);
        for c in Channel::ALL {
            moves.extend([Control::Echo(c), Control::Reverb(c)].map(|k| at(4410, k, 0.0)));
        }
        let took = tail(&Mixer::new, rate, 0.3, 9.0, &moves).unwrap();
        println!("both, rate {rate}: exactly 0 after {took:.2} s");
        assert!(took > 1.0);
    }
}

/// The EQ and the filter ring too, and end. With the filter at its deepest edges and the largest lift it takes longest.
#[test]
fn the_eq_and_the_filter_end() {
    let mut longest = (0.0, String::new());
    for (case, filter) in [-1.0f32, -0.5, -0.05, 0.0, 0.03, 0.1, 0.5, 1.0].into_iter().enumerate() {
        for eq in [-1.0, 0.3, 1.0] {
            for rate in rates(case) {
                let mut moves =
                    vec![at(0, Control::Resonance, 1.0), at(0, Control::Main, 1.0), at(0, Control::Phones, 1.0)];
                for c in Channel::ALL {
                    let high = if c == Channel::A { eq } else { -eq };
                    moves.extend([at(0, Control::Slider(c), 1.0), at(0, Control::Cue(other(c)), 1.0)]);
                    moves.extend([
                        at(0, Control::Filter(c), filter),
                        at(0, Control::Low(c), eq),
                        at(0, Control::High(c), high),
                    ]);
                }
                let took = tail(&Mixer::new, rate, 0.1, 9.0, &moves).unwrap();
                if took > longest.0 {
                    longest = (took, format!("filter at {filter}, EQ at {eq}, rate {rate}"));
                }
            }
        }
    }
    println!("EQ and filter: exactly 0 after {:.2} s at most, {}", longest.0, longest.1);
}

#[test]
fn a_mixer_that_is_never_silent_is_found() {
    let make = |rate| Faulty::new(rate, Fault::NeverSilent);
    assert!(silence_in(&make).is_err());
    assert!(tail(&make, 44_100, 0.1, 1.0, &[at(0, Control::Main, 1.0)]).is_err());
    let good = |rate| Faulty::new(rate, Fault::None);
    assert!(tail(&good, 44_100, 0.1, 1.0, &[at(0, Control::Main, 1.0)]).is_ok());
}
