//! What is built twice must be alike: channel A and channel B, the left and the right side, and the way to the room and to the
//! headphones. Most other tests turn the controls of one channel only, so a fault in the other one would pass them.

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{Scene, channels_alike, place, scene};
use mixer_bench::leaks::{self, arrived, eq_arrived, loudest, restless, same, six_places};
use mixer_bench::signals::{Random, noise};
use mixer_bench::{Mix, at};
use mixer_core::{Channel, Control, Frame, Mixer, Move};

const B: Channel = Channel::B;

fn of(channel: Channel) -> [Control; 9] {
    use Control::*;
    [Gain, Low, Mid, High, Filter, Slider, Cue, Echo, Reverb].map(|make: fn(Channel) -> Control| make(channel))
}

/// Everything open, 200 ms long.
fn open(rate: u32, channel: Channel, seed: u64) -> Scene {
    let mut scene = leaks::open(rate, channel, true, seed);
    let frames = rate as usize / 5;
    scene.sound = [noise(seed, 0.5, frames), noise(seed + 1, 0.5, frames)];
    scene
}

/// `hands::check` asks the same of every random script. Here each control has its turn.
fn channels<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    for (i, control) in of(B).into_iter().enumerate() {
        for value in six_places(control) {
            let scene = open(48_000, B, i as u64).with([at(0, control, value)]);
            let base = scene.hear(make);
            channels_alike(make, &scene, &base).map_err(|f| format!("{control:?} at {value}: {f}"))?;
        }
    }
    Ok(())
}

#[test]
fn a_and_b_are_alike() {
    channels(&Mixer::new).unwrap();
}

/// No control of a channel turns something of the other one: while a channel is silent, all of its controls move, and nobody
/// hears it.
fn silent_channel<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    for channel in Channel::ALL {
        for (i, control) in of(channel).into_iter().enumerate() {
            for rate in [44_100, 48_000, 192_000] {
                let mut scene = open(rate, leaks::other(channel), 3);
                scene.sound[usize::from(channel == B)].fill([0.0; 2]);
                let still = scene.hear(make).0;
                let frames = scene.frames();
                let moved = scene.with(restless(control, rate, 0..frames, 5, i as u64)).hear(make).0;
                let name = format!("{control:?} of a silent channel, rate {rate}");
                assert!(loudest(&still.room) > 0.1);
                same(&name, &still.room, &moved.room, 0..frames)?;
                same(&name, &still.phones, &moved.phones, 0..frames)?;
            }
        }
    }
    Ok(())
}

#[test]
fn the_controls_of_a_silent_channel_change_nothing() {
    silent_channel(&Mixer::new).unwrap();
}

/// Left and right change places, and so does what comes out. Not with the reverb: its two sides differ on purpose (rule 66).
fn sides<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let mut heard = 0;
    for seed in 0..30 {
        let mut scene = scene(seed);
        scene.moves.retain(|m| !matches!(m.control, Control::Reverb(_)));
        let mirror = |sound: &mut Vec<Frame>| sound.iter_mut().for_each(|x| x.swap(0, 1));
        // What came from noise or from damage differs between the sides. The notes are the same on both, so they get louder on
        // one side.
        scene.sound.iter_mut().flatten().for_each(|x| x[1] *= 0.7);
        let one = scene.hear(make).0;
        scene.sound.iter_mut().for_each(mirror);
        let mut two = scene.hear(make).0;
        mirror(&mut two.room);
        mirror(&mut two.phones);
        same(&format!("the room of seed {seed}"), &one.room, &two.room, 0..scene.frames())?;
        same(&format!("the headphones of seed {seed}"), &one.phones, &two.phones, 0..scene.frames())?;
        heard += usize::from(one.room.iter().any(|x| x[0] != x[1]));
    }
    println!("{heard} of 30 scripts have two different sides");
    assert!(heard >= 20);
    Ok(())
}

#[test]
fn left_and_right_are_alike() {
    sides(&Mixer::new).unwrap();
}

/// Cue comes after the gain, the EQ and the filter. So with every volume at the top, a cued channel sounds in the headphones
/// as it does in the room, wherever those knobs stand, in every bit.
fn cue_is_the_room<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let mut random = Random::new(21);
    let mut turned = 0;
    for case in 0..40 {
        let (rate, channel) = ([44_100, 48_000, 96_000, 192_000][case % 4], Channel::ALL[case / 4 % 2]);
        let start = [
            (Control::Slider(channel), 1.0),
            (Control::Cue(channel), 1.0),
            (Control::Main, 1.0),
            (Control::Phones, 1.0),
            (Control::Blend, 0.0),
        ];
        let knobs = of(channel).into_iter().take(5).map(|c| at(0, c, place(&mut random, c)));
        let moves: Vec<Move> = start.map(|(c, v)| at(0, c, v)).into_iter().chain(knobs).collect();
        let frames = rate as usize / 5;
        let sound = [noise(1, 0.3, frames), noise(2, 0.3, frames)];
        let heard = Scene { rate, moves, sound, blocks: vec![256] }.hear(make).0;
        // The limiter still remembers how the volumes came up, so both sides are compared after they have arrived. Nothing
        // here is loud enough for it.
        let from = eq_arrived(rate) + arrived(rate);
        if loudest(&heard.room) < 0.8 {
            turned += 1;
            same(&format!("case {case}"), &heard.room, &heard.phones, from..frames)?;
        }
    }
    println!("{turned} of 40 cases compared");
    assert!(turned >= 20);
    Ok(())
}

#[test]
fn cue_plays_what_the_room_would_get() {
    cue_is_the_room(&Mixer::new).unwrap();
}

#[test]
fn planted_faults_are_found() {
    let found = |fault| {
        let make = |rate| Faulty::new(rate, fault);
        [channels(&make), silent_channel(&make), sides(&make), cue_is_the_room(&make)].map(|r| r.is_err())
    };
    assert_eq!(found(Fault::None), [false; 4]);
    assert_eq!(found(Fault::FilterBackwards), [true, false, false, false]);
    assert_eq!(found(Fault::MiddleTurnsBoth), [true, true, false, false]);
    assert_eq!(found(Fault::RightLouder), [false, false, true, true]);
    assert_eq!(found(Fault::PhonesLouder), [false, false, false, true]);
}
