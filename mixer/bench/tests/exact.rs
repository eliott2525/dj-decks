//! The mixer changes no bit when nothing is turned: rules 21, 23, 30, 41 and 52 of `mixer/SPEC.md`.

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{Scene, place};
use mixer_bench::leaks::{arrived, eq_arrived, loudest, restless, same};
use mixer_bench::signals::{Random, impulse, noise, note, silence};
use mixer_bench::{Mix, at};
use mixer_core::{Channel, Control, Frame, Mixer, Move};

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// The room and the headphones both open for one channel. Everything else is where a new mixer has it.
fn neutral(channel: Channel) -> [Move; 4] {
    [Control::Slider(channel), Control::Main, Control::Cue(channel), Control::Phones].map(|c| at(0, c, 1.0))
}

fn alone(rate: u32, channel: Channel, sound: Vec<Frame>) -> Scene {
    let nothing = silence(sound.len());
    let sound = if channel == Channel::A { [sound, nothing] } else { [nothing, sound] };
    Scene { rate, moves: neutral(channel).to_vec(), sound, blocks: vec![256] }
}

/// From the input frame `from` on, `heard` is the input times one half, `delay` frames later, in every bit.
fn exact(name: &str, sound: &[Frame], heard: &[Frame], delay: usize, from: usize) -> Result<(), String> {
    for i in from..sound.len() - delay {
        let (want, got) = (sound[i].map(|x| x * 0.5), heard[i + delay]);
        if want.map(f32::to_bits) != got.map(f32::to_bits) {
            return Err(format!("{name}: frame {i} came in as {:?}, and {got:?} came out, not {want:?}", sound[i]));
        }
    }
    Ok(())
}

fn both_exact<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene, channel: Channel, from: usize) -> Result<(), String> {
    let heard = scene.hear(make).0;
    let sound = &scene.sound[usize::from(channel == Channel::B)];
    let delay = make(scene.rate).delay();
    let name = |side| format!("{side}, {channel:?}, rate {}", scene.rate);
    exact(&name("the room"), sound, &heard.room, delay, from)?;
    exact(&name("the headphones"), sound, &heard.phones, delay, from)
}

/// Noise, notes and impulses that all fit below the ceiling.
fn sounds(rate: u32, frames: usize) -> Vec<(&'static str, Vec<Frame>)> {
    let mut clicks = impulse(1.0, frames / 2, frames);
    clicks[frames / 2 + 1] = [-1.0, 1.0];
    clicks[frames * 3 / 4] = [-0.25, 0.125];
    let mut tiny = noise(3, 1.0, frames);
    // From full volume down to just above the smallest number that the mixer takes.
    tiny.iter_mut().enumerate().for_each(|(i, x)| *x = x.map(|v| v * 10f32.powi(-((i % 19) as i32))));
    tiny.iter_mut().flatten().filter(|x| x.abs() < 2e-20).for_each(|x| *x = 2e-20);
    vec![
        ("noise", noise(1, 1.0, frames)),
        ("a note of 50 Hz", note(50.0, 1.0, rate, frames)),
        ("a note of 997 Hz", note(997.0, 1.0, rate, frames)),
        ("a note of 15 kHz", note(15_000.0, 0.5, rate, frames)),
        ("impulses", clicks),
        ("tiny numbers", tiny),
    ]
}

/// Zeros that the notes begin with, and silence, must come out as 0 and not as -0. So the comparison is by bits.
#[test]
fn one_channel_comes_out_times_one_half_in_every_bit() {
    let mut cases = 0;
    for rate in RATES {
        for channel in Channel::ALL {
            for (name, sound) in sounds(rate, rate as usize / 4) {
                let scene = alone(rate, channel, sound);
                both_exact(&Mixer::new, &scene, channel, arrived(rate)).unwrap_or_else(|f| panic!("{name}: {f}"));
                cases += 1;
            }
        }
    }
    println!("exact: {cases} sounds");
}

#[test]
fn the_sound_is_one_and_a_half_milliseconds_late() {
    for rate in RATES {
        let (delay, asked) = (Mixer::new(rate).delay() as f64, f64::from(rate) * 0.0015);
        assert!((delay - asked).abs() < 1.0, "{delay} frames at {rate}, and 1.5 ms are {asked}");
    }
}

/// Long enough for a fault that comes once in a million frames.
fn a_million<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let scene = alone(44_100, Channel::A, noise(5, 1.0, 1_100_000));
    both_exact(make, &scene, Channel::A, arrived(44_100))
}

#[test]
fn a_million_frames_are_exact() {
    a_million(&Mixer::new).unwrap();
}

/// The controls that are moved away. The ones that say how loud the channel is stay, or are checked elsewhere.
fn away(scene: &Scene, channel: Channel, from: usize, back: usize, seed: u64) -> Vec<Move> {
    let mut moves = Vec::new();
    let mut random = Random::new(seed);
    for control in Control::ALL {
        let home = neutral(channel).iter().find(|m| m.control == control).map_or(control.range().1, |m| m.value);
        moves.push(at(from, control, place(&mut random, control)));
        moves.extend(restless(control, scene.rate, from + 1..back, 40, seed + 1));
        moves.push(at(back, control, home));
    }
    moves
}

/// 45 ms after everything came back, the mixer is exact again. The EQ and the filter remember nothing that can be heard, and
/// effects with an amount of 0 add nothing. The sound is quiet, so that the limiter has nothing to do.
fn back_in_the_middle<M: Mix>(make: &impl Fn(u32) -> M, rate: u32, channel: Channel, seed: u64) -> Result<(), String> {
    let ms = |x: usize| x * rate as usize / 1000;
    let mut scene = alone(rate, channel, noise(seed, 0.001, ms(400)));
    let more = away(&scene, channel, ms(40), ms(250), seed);
    scene = scene.with(more);
    let heard = scene.hear(make).0;
    assert!(loudest(&heard.room).max(loudest(&heard.phones)) < 0.5, "the limiter had nothing to do");
    both_exact(make, &scene, channel, ms(250) + eq_arrived(rate) + 64)
}

#[test]
fn everything_was_turned_and_is_back_and_the_sound_is_exact_again() {
    for rate in RATES {
        for seed in 0..8 {
            back_in_the_middle(&Mixer::new, rate, Channel::ALL[seed as usize % 2], seed)
                .unwrap_or_else(|f| panic!("seed {seed}: {f}"));
        }
    }
}

/// The same with a sound that makes the limiter work. It comes back in about 150 ms (rule 73). The specification doesn't say
/// when it is all the way back, so this gives it 5 seconds.
#[test]
fn after_the_limiter_worked_the_sound_is_exact_again() {
    for rate in [44_100, 192_000] {
        let ms = |x: usize| x * rate as usize / 1000;
        let mut sound = noise(1, 0.8, ms(5500));
        sound[ms(100)..ms(200)].iter_mut().flatten().for_each(|x| *x *= 8.0);
        let scene = alone(rate, Channel::B, sound);
        let heard = scene.hear(&Mixer::new).0;
        let delay = Mixer::new(rate).delay();
        let wrong = (ms(200)..ms(5400)).rfind(|&i| heard.room[i + delay] != scene.sound[1][i].map(|x| x * 0.5));
        let after = wrong.map_or(0.0, |i| (i - ms(200)) as f64 / f64::from(rate));
        println!("rate {rate}: exact again {after:.3} s after the last peak");
        both_exact(&Mixer::new, &scene, Channel::B, ms(5200)).unwrap();
    }
}

/// Rule 23: the three EQ knobs at the same place are one volume. The outputs are numbers of 32 bits, so each may be rounded
/// by one part in 16 million, and so may the volume that is read from one of them.
fn equal_knobs<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    for rate in RATES {
        for kill in [0.0, 1.0] {
            for value in [-1.0, -0.99, -0.7, -0.5, -0.1, 0.0, 0.1, 0.5, 1.0] {
                let frames = rate as usize / 10;
                let c = Channel::A;
                let eq = [Control::Low(c), Control::Mid(c), Control::High(c)].map(|k| at(0, k, value));
                let scene = alone(rate, c, noise(9, 0.4, frames)).with(eq).with([at(0, Control::Kill, kill)]);
                let (heard, delay) = (scene.hear(make).0.room, make(rate).delay());
                let from = eq_arrived(rate);
                if kill == 1.0 && value <= -0.99 {
                    if loudest(&heard[from + delay..]) != 0.0 {
                        return Err(format!("all three at the left end, rate {rate}: not silent"));
                    }
                    continue;
                }
                let pairs: Vec<(f64, f64)> = (from..frames - delay)
                    .flat_map(|i| [0, 1].map(|s| (scene.sound[0][i][s].into(), heard[i + delay][s].into())))
                    .collect();
                let loud = pairs.iter().copied().fold((0.0f64, 0.0), |m, p| if p.0.abs() > m.0.abs() { p } else { m });
                let volume = loud.1 / loud.0;
                if volume <= 0.0 {
                    return Err(format!("{value}, kill {kill}, rate {rate}: the sound is gone or upside down"));
                }
                let worst = pairs.iter().map(|(x, y)| (y - x * volume).abs()).fold(0.0, f64::max);
                // Against the loudest number: what is left is the rounding of 32 bits.
                let error = worst / loud.1.abs();
                if error >= 1.3e-7 {
                    return Err(format!("{value}, kill {kill}, rate {rate}: {error:e} is more than rounding"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn three_equal_eq_knobs_are_one_volume() {
    equal_knobs(&Mixer::new).unwrap();
}

/// Rules 3 and 41: at blend 1 the headphones play the mix before the main volume. So with the main volume at the top, they
/// are the room, in every bit, and they don't change when the main volume is closed.
fn blend_one<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    for rate in RATES {
        let frames = rate as usize / 4;
        let effects = [Control::Echo(Channel::A), Control::Reverb(Channel::B), Control::Blend, Control::EchoAmount];
        let scene = Scene {
            rate,
            moves: neutral(Channel::A).into_iter().chain(neutral(Channel::B)).collect(),
            sound: [noise(1, 0.3, frames), noise(2, 0.3, frames)],
            blocks: vec![256],
        }
        .with(effects.map(|c| at(0, c, 1.0)))
        .with([at(0, Control::Filter(Channel::B), 0.4), at(0, Control::ReverbAmount, 0.3)]);
        let from = arrived(rate) + make(rate).delay();
        let open = scene.hear(make).0;
        same(&format!("the room and the headphones, rate {rate}"), &open.room, &open.phones, from..frames)?;
        let closed = scene.with([at(0, Control::Main, 0.0)]).hear(make).0;
        same(
            &format!("the headphones with the main volume closed, rate {rate}"),
            &open.phones,
            &closed.phones,
            0..frames,
        )?;
    }
    Ok(())
}

#[test]
fn at_blend_one_the_headphones_are_the_room_before_the_main_volume() {
    blend_one(&Mixer::new).unwrap();
}

#[test]
fn planted_faults_are_found() {
    let make = |fault| move |rate| Faulty::new(rate, fault);
    for fault in [Fault::OneBit, Fault::OneFrameLate, Fault::Leak(Channel::B, -120.0), Fault::TooLoud] {
        let found = a_million(&make(fault)).is_err();
        // The other channel is silent here, so its leak can't be seen. That is the work of the twin tests.
        assert_eq!(found, !matches!(fault, Fault::Leak(..)), "{fault:?}");
    }
    a_million(&make(Fault::None)).unwrap();
    back_in_the_middle(&make(Fault::None), 48_000, Channel::A, 0).unwrap();
    assert!(back_in_the_middle(&make(Fault::KnobLeavesTrace), 48_000, Channel::A, 0).is_err());
    equal_knobs(&make(Fault::None)).unwrap();
    assert!(equal_knobs(&make(Fault::OneFrameLate)).is_err());
    assert!(equal_knobs(&make(Fault::NeverSilent)).is_err());
    blend_one(&make(Fault::None)).unwrap();
    assert!(blend_one(&make(Fault::CueAtBlendOne)).is_err());
}
