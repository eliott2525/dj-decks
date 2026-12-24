//! Damage at the entrance: sounds and moves that make no sense, and blocks of odd lengths. Rules 1, 4, 7 and 10 of
//! `mixer/SPEC.md`, and "Damaged input" in its table.

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{Scene, Watched, good_numbers, place};
use mixer_bench::leaks::{Instead, loudest, open, same};
use mixer_bench::signals::{Random, noise, silence};
use mixer_bench::{Heard, Mix, at};
use mixer_core::{Channel, Control, Frame, Mixer, Move, SILENCE};

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// A mixer with one channel open to the room and the headphones, 50 ms old.
fn ready<M: Mix>(make: &impl Fn(u32) -> M) -> M {
    let mut mix = make(48_000);
    for m in open(48_000, Channel::A, true, 1).moves {
        mix.turn(m).unwrap();
    }
    feed(&mut mix, &noise(1, 0.5, 2400), &noise(2, 0.5, 2400), 2400);
    mix
}

/// Renders one block.
fn feed(mix: &mut impl Mix, a: &[Frame], b: &[Frame], frames: usize) -> Heard {
    let mut heard = Heard { room: silence(frames), phones: silence(frames) };
    mix.render([a, b], &mut heard.room, &mut heard.phones);
    heard
}

/// Something else in place of the sound from 40 to 80 ms, in both channels.
fn damaged(scene: &Scene, with: impl Fn(&mut [Frame])) -> Scene {
    let mut scene = scene.clone();
    let ms = |x: usize| x * scene.rate as usize / 1000;
    for sound in &mut scene.sound {
        with(&mut sound[ms(40)..ms(80)]);
    }
    scene
}

/// 1. No bad number comes out, wherever the controls stand.
fn nothing_bad_comes_out<M: Mix>(make: &impl Fn(u32) -> M) -> Result<usize, String> {
    let mut random = Random::new(4);
    let mut cases = 0;
    for rate in RATES {
        for kind in Instead::ALL {
            for _ in 0..4 {
                let mut scene = damaged(&open(rate, Channel::A, true, 1), |s| kind.fill(s, 1));
                for control in Control::ALL {
                    if random.below(3) == 0 {
                        scene = scene.with([at(0, control, place(&mut random, control))]);
                    }
                }
                let mut mix = Watched::new(make(rate));
                let heard = scene.through(&mut mix);
                good_numbers("the room", &heard.room)?;
                good_numbers("the headphones", &heard.phones)?;
                if let Some(fault) = mix.fault {
                    return Err(fault);
                }
                cases += 1;
            }
        }
    }
    Ok(cases)
}

#[test]
fn no_bad_number_comes_out() {
    println!("damaged: {} cases", nothing_bad_comes_out(&Mixer::new).unwrap());
}

/// Rule 10, in every bit: what a damaged number counts as.
#[test]
fn a_damaged_number_counts_as_the_rule_says() {
    let sign = |i: usize| if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    let all =
        |value: f32| move |s: &mut [Frame]| s.iter_mut().enumerate().for_each(|(i, x)| *x = [value * sign(i), value]);
    let equal = |name: &str, one: &Heard, two: &Heard| {
        same(name, &one.room, &two.room, 0..one.room.len())?;
        same(name, &one.phones, &two.phones, 0..one.phones.len())
    };
    for rate in RATES {
        let scene = open(rate, Channel::B, true, 2);
        let play = |value: f32| damaged(&scene, all(value)).hear(&Mixer::new).0;
        let (zero, most) = (play(0.0), play(8.0));
        assert!(equal("0 and 8", &zero, &most).is_err());
        equal("not a number is 0", &zero, &play(f32::NAN)).unwrap();
        for enormous in [8.001, 1e9, f32::MAX] {
            equal(&format!("{enormous:e} is limited to 8"), &most, &play(enormous)).unwrap();
        }
        // The specification doesn't say whether infinite is a number. It must be one of the two, and nothing else.
        let infinite = play(f32::INFINITY);
        let (none, limited) = (equal("", &zero, &infinite).is_ok(), equal("", &most, &infinite).is_ok());
        assert!(none || limited, "infinite is 0 or 8");
        println!("rate {rate}: infinite counts as {}", if none { "0" } else { "8" });

        // Below -400 dB is 0. Nothing else plays, because a louder sound would hide it. Just above, something comes out.
        for (tiny, heard) in
            [(1.1e-20, true), (9e-21, false), (1e-30, false), (f32::MIN_POSITIVE, false), (1e-45, false)]
        {
            let mut scene = scene.clone();
            scene.sound.iter_mut().for_each(|s| all(tiny)(s));
            let out = scene.hear(&Mixer::new).0;
            let loud = [loudest(&out.room), loudest(&out.phones)];
            assert_eq!(loud.map(|x| x > 0.0), [heard; 2], "{tiny:e} at rate {rate}: {loud:?}");
        }
    }
}

/// After a while without sound, a mixer that was damaged is the same as one that never was, in every bit.
fn after_a_silence<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    for (i, kind) in Instead::ALL.into_iter().enumerate() {
        let rate = RATES[i % 2];
        let (second, quiet) = (rate as usize, 8 * rate as usize);
        let mut good = silence(quiet + second / 2);
        good[quiet..].copy_from_slice(&noise(1, 0.5, second / 2));
        let mut bad = good.clone();
        kind.fill(&mut bad[second / 10..second / 5], 1);
        // The shortest reverb, and an echo of 62 ms. Both are gone long before.
        let mut scene = open(rate, Channel::A, true, 1).with([
            at(0, Control::ReverbLength, 0.0),
            at(0, Control::Filter(Channel::A), 0.3),
            at(0, Control::Low(Channel::B), -1.0),
        ]);
        scene.sound = [good.clone(), good];
        let never = scene.hear(make).0;
        scene.sound = [bad.clone(), bad];
        let once = scene.hear(make).0;
        for (name, one, two) in [("room", &never.room, &once.room), ("headphones", &never.phones, &once.phones)] {
            same(name, one, two, quiet..scene.frames()).map_err(|f| format!("{kind:?}: {f}"))?;
        }
    }
    Ok(())
}

#[test]
fn after_a_silence_the_damage_is_gone_in_every_bit() {
    after_a_silence(&Mixer::new).unwrap();
}

/// When the sound goes on, the damage is below -120 dB after 40 seconds, also with the longest reverb.
fn after_40_seconds<M: Mix>(make: &impl Fn(u32) -> M) -> [f32; 2] {
    let rate = 44_100;
    let second = rate as usize;
    let mut scene = open(rate, Channel::A, false, 1).with([at(0, Control::ReverbLength, 1.0)]);
    scene.sound = [noise(1, 0.2, 41 * second), silence(41 * second)];
    let never = scene.hear(make).0;
    Instead::Enormous.fill(&mut scene.sound[0][second / 2..second * 3 / 5], 1);
    let once = scene.hear(make).0;
    let from = second * 3 / 5 + 40 * second;
    let apart = |one: &[Frame], two: &[Frame]| -> f32 {
        one[from..].iter().flatten().zip(two[from..].iter().flatten()).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
    };
    [apart(&never.room, &once.room), apart(&never.phones, &once.phones)]
}

#[test]
fn after_40_seconds_of_sound_the_damage_is_below_120_db() {
    let left = after_40_seconds(&Mixer::new);
    println!("after 40 s, the room and the headphones differ by {left:?}");
    assert!(left.iter().all(|&x| x <= 1e-6));
    let planted = after_40_seconds(&|rate| Faulty::new(rate, Fault::DamageStays));
    assert!(planted[0] > 1e-6, "{planted:?}");
}

/// Rule 1: what isn't a number is ignored, and what is out of range counts as the nearest place.
fn damaged_moves<M: Mix>(make: &impl Fn(u32) -> M) -> Result<usize, String> {
    let mut cases = 0;
    for (i, control) in Control::ALL.into_iter().enumerate() {
        let rate = RATES[i % 4];
        let (low, _, high) = control.range();
        let odd = low + (high - low) * 0.7;
        let scene = open(rate, Channel::ALL[i / 4 % 2], true, 1).with([at(0, control, odd)]);
        let turned = |value: f32| scene.clone().with([at(3000, control, value)]).hear(make).0;
        let still = scene.hear(make).0;
        let pairs = [
            (turned(f32::NAN), &still, "not a number"),
            (turned(f32::INFINITY), &turned(high), "infinite"),
            (turned(1e30), &turned(high), "far above"),
            (turned(high + 0.01), &turned(high), "just above"),
            (turned(f32::NEG_INFINITY), &turned(low), "infinite, below 0"),
            (turned(low - 7.0), &turned(low), "below"),
        ];
        for (one, two, name) in pairs {
            let name = format!("{control:?}, {name}, rate {rate}");
            same(&name, &one.room, &two.room, 0..scene.frames())?;
            same(&name, &one.phones, &two.phones, 0..scene.frames())?;
            cases += 1;
        }
    }
    Ok(cases)
}

#[test]
fn a_damaged_move_counts_as_the_rule_says() {
    println!("damaged moves: {} cases", damaged_moves(&Mixer::new).unwrap());
}

/// Rule 4: a move that comes too late counts from the next step.
fn late_moves<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    // 2400 + 1000 frames are in the middle of a step. The next one starts at 3408.
    let run = |moment: u64| {
        let mut mix = ready(make);
        let (a, b) = (noise(3, 0.5, 3000), noise(4, 0.5, 3000));
        feed(&mut mix, &a[..1000], &b[..1000], 1000);
        mix.turn(Move { control: Control::Main, value: 0.2, at: moment }).unwrap();
        feed(&mut mix, &a[1000..], &b[1000..], 2000).room
    };
    for moment in [0, 3000, 3399, 3400] {
        same(&format!("a move for {moment}, sent at 3400"), &run(3408), &run(moment), 0..2000)?;
    }
    if run(3408) == run(3409) {
        return Err("a move one step later sounds the same, so this test sees nothing".into());
    }
    Ok(())
}

#[test]
fn a_late_move_counts_from_the_next_step() {
    late_moves(&Mixer::new).unwrap();
}

/// Rule 4: a move waits for one second at most. A move with a wrong moment would otherwise stop all later ones, and the slider
/// that closes after it would stay open.
fn far_moves<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let run = |moment: u64| {
        let mut mix = ready(make);
        mix.turn(Move { control: Control::Main, value: 0.9, at: moment }).unwrap();
        for channel in Channel::ALL {
            mix.turn(Move { control: Control::Slider(channel), value: 0.0, at: 2500 }).unwrap();
        }
        mix.turn(Move { control: Control::EchoAmount, value: 0.0, at: 2500 }).unwrap();
        mix.turn(Move { control: Control::ReverbAmount, value: 0.0, at: 2500 }).unwrap();
        feed(&mut mix, &noise(3, 0.5, 60_000), &noise(4, 0.5, 60_000), 60_000).room
    };
    let last = run(2400 + 48_000);
    for moment in [2400 + 48_001, 10_000_000, u64::MAX] {
        same(&format!("a move for {moment}"), &last, &run(moment), 0..60_000)?;
    }
    if loudest(&last[..48_000]) == 0.0 || loudest(&last[52_000..]) != 0.0 {
        return Err("both sliders close after one second".into());
    }
    Ok(())
}

#[test]
fn a_move_for_a_far_moment_waits_one_second() {
    far_moves(&Mixer::new).unwrap();
}

/// Rule 4: moves act in the order in which they were sent.
fn order<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let run = |moves: [(Control, f32, u64); 3]| {
        let mut mix = ready(make);
        for (control, value, at) in moves {
            mix.turn(Move { control, value, at }).unwrap();
        }
        feed(&mut mix, &noise(3, 0.5, 4000), &noise(4, 0.5, 4000), 4000).room
    };
    let (main, slider) = (Control::Main, Control::Slider(Channel::A));
    // The second one is for an earlier moment. It waits for the first one, and it is the last word about the main volume.
    let sent = run([(main, 0.2, 4400), (main, 0.7, 3000), (slider, 0.3, 2500)]);
    let same_moment = run([(main, 0.2, 4400), (main, 0.7, 4400), (slider, 0.3, 4400)]);
    same("moves out of order", &sent, &same_moment, 0..4000)
}

#[test]
fn moves_act_in_the_order_in_which_they_were_sent() {
    order(&Mixer::new).unwrap();
}

/// Rule 7: the queue holds 256 moves. One more comes back, and nothing is lost.
fn full_queue<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let mut mix = ready(make);
    let one = |i: u64| Move { control: Control::Main, value: i as f32 / 300.0, at: 3000 };
    for i in 0..256 {
        mix.turn(one(i)).map_err(|m| format!("move {i} came back: {m:?}"))?;
    }
    for i in 256..260 {
        if mix.turn(one(i)) != Err(one(i)) {
            return Err(format!("the queue is full, and move {i} didn't come back as it was"));
        }
    }
    // The sender tries again, when there is room.
    let (a, b) = (noise(3, 0.5, 3000), noise(4, 0.5, 3000));
    let mut room = feed(&mut mix, &a[..640], &b[..640], 640).room;
    mix.turn(Move { at: 3500, ..one(150) }).map_err(|_| "there is room again")?;
    room.extend(feed(&mut mix, &a[640..], &b[640..], 2360).room);

    // Only the last one of a step counts. So one move does the same as all of them.
    let mut mix = ready(make);
    mix.turn(one(255)).unwrap();
    mix.turn(Move { at: 3500, ..one(150) }).unwrap();
    same("256 moves in one step", &room, &feed(&mut mix, &a, &b, 3000).room, 0..3000)
}

#[test]
fn a_full_queue_gives_the_move_back_and_loses_nothing() {
    full_queue(&Mixer::new).unwrap();
}

/// Rule 10: an input that is too short is silent for the rest, and the missing frames are counted.
fn short_input<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let (a, b) = (noise(3, 0.5, 512), noise(4, 0.5, 512));
    for (long_a, long_b) in [(0, 512), (512, 0), (0, 0), (100, 33), (511, 512)] {
        let (mut one, mut two) = (ready(make), ready(make));
        let short = feed(&mut one, &a[..long_a], &b[..long_b], 512);
        let fill = |x: &[Frame], long: usize| -> Vec<Frame> {
            x.iter().enumerate().map(|(i, &x)| if i < long { x } else { SILENCE }).collect()
        };
        let full = feed(&mut two, &fill(&a, long_a), &fill(&b, long_b), 512);
        let name = format!("inputs of {long_a} and {long_b}");
        same(&name, &short.room, &full.room, 0..512)?;
        same(&name, &short.phones, &full.phones, 0..512)?;
        let after = |mix: &mut M| feed(mix, &a, &b, 512).room;
        same(&format!("{name}, the block after"), &after(&mut one), &after(&mut two), 0..512)?;
        let missing = (1024 - long_a - long_b) as u64;
        if (one.meters().missing, two.meters().missing) != (missing, 0) {
            return Err(format!("{name}: {} frames counted, and {missing} are missing", one.meters().missing));
        }
    }
    Ok(())
}

#[test]
fn a_short_input_is_silent_for_the_rest_and_counted() {
    short_input(&Mixer::new).unwrap();
}

/// Outputs of two lengths, inputs that are too long, and empty blocks. The room gets all its frames and the same bits, and
/// so do the headphones, as far as they go.
fn odd_lengths<M: Mix>(make: &impl Fn(u32) -> M) -> Result<(), String> {
    let (a, b) = (noise(3, 0.5, 2000), noise(4, 0.5, 2000));
    let mut mix = ready(make);
    let mut base = feed(&mut mix, &a[..700], &b[..700], 700);
    let rest = feed(&mut mix, &a[700..1500], &b[700..1500], 800);
    base.room.extend(rest.room);
    base.phones.extend(rest.phones);
    for long in [0, 1, 300, 699, 701, 1500] {
        let mut mix = ready(make);
        let mut heard = Heard { room: silence(700), phones: silence(long) };
        // Empty blocks change nothing.
        mix.render([&[], &[]], &mut [], &mut []);
        mix.render([&a, &b], &mut [], &mut []);
        // The inputs are longer than the block. What is too much is ignored.
        mix.render([&a, &b], &mut heard.room, &mut heard.phones);
        mix.render([&[], &[]], &mut [], &mut []);
        let name = format!("headphones of {long} frames in a block of 700");
        same(&name, &base.room, &heard.room, 0..700)?;
        same(&name, &base.phones, &heard.phones, 0..long.min(700))?;
        good_numbers(&name, &heard.phones)?;
        let rest = feed(&mut mix, &a[700..1500], &b[700..1500], 800);
        same(&format!("{name}, the block after"), &base.room[700..], &rest.room, 0..800)?;
        same(&format!("{name}, the block after"), &base.phones[700..], &rest.phones, 0..800)?;
        if mix.meters().missing != 0 {
            return Err(format!("{name}: no input was missing"));
        }
    }
    Ok(())
}

#[test]
fn outputs_of_two_lengths_and_empty_blocks_do_no_harm() {
    odd_lengths(&Mixer::new).unwrap();
}

#[test]
fn planted_damage_is_found() {
    type Test = fn(Fault) -> Result<(), String>;
    let tests: [(Test, &[Fault]); 8] = [
        (|f| after_a_silence(&|r| Faulty::new(r, f)), &[Fault::DamageStays]),
        (
            |f| nothing_bad_comes_out(&|r| Faulty::new(r, f)).map(drop),
            &[Fault::PassesBadNumbers, Fault::TooLoud, Fault::BadLight],
        ),
        (|f| damaged_moves(&|r| Faulty::new(r, f)).map(drop), &[Fault::BadMoveCounts, Fault::FarMoveForgotten]),
        (|f| late_moves(&|r| Faulty::new(r, f)), &[Fault::LateMoveForgotten]),
        (|f| order(&|r| Faulty::new(r, f)), &[Fault::MovesOvertake]),
        (|f| full_queue(&|r| Faulty::new(r, f)), &[Fault::FullQueueSilent]),
        (|f| short_input(&|r| Faulty::new(r, f)), &[Fault::ShortInputHolds, Fault::MissingNotCounted]),
        (|f| odd_lengths(&|r| Faulty::new(r, f)), &[Fault::ShortPhonesCutRoom, Fault::EmptyBlockCounts]),
    ];
    for (test, faults) in tests {
        test(Fault::None).unwrap();
        for &fault in faults {
            assert!(test(fault).is_err(), "{fault:?} wasn't found");
        }
    }
}
