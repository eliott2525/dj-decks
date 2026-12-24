//! The size of a block never changes the sound (rule 3 of `mixer/SPEC.md`).

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{self, Scene};
use mixer_bench::leaks::{open, restless, same};
use mixer_bench::signals::{Random, noise, silence};
use mixer_bench::{Mix, at};
use mixer_core::{Channel, Control, Mixer};

const LARGEST: usize = 4096;

/// Everything moves all the time, and the effects ring.
fn busy(rate: u32, seed: u64) -> Scene {
    let mut scene = open(rate, Channel::ALL[seed as usize % 2], true, seed);
    let frames = scene.frames();
    let more: Vec<_> = Control::ALL
        .iter()
        .enumerate()
        .flat_map(|(i, &c)| restless(c, rate, i * 11..frames, 14, seed + i as u64))
        .collect();
    // The volumes stay open, or there would be nothing to compare.
    let volume = |c| matches!(c, Control::Main | Control::Phones);
    scene = scene.with(more.into_iter().filter(|m| !volume(m.control)));
    hands::thin(&mut scene.moves, LARGEST);
    scene
}

fn sizes(seed: u64) -> Vec<Vec<usize>> {
    let mut random = Random::new(seed);
    let changing = (0..50).map(|_| random.below(700)).collect();
    // Also empty ones in between.
    [1, 7, 64, 127, 256, 512, LARGEST]
        .into_iter()
        .map(|b| vec![b])
        .chain([changing, vec![0, 1, 0, 300, 15, 17]])
        .collect()
}

fn check<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene, seed: u64) -> Result<usize, String> {
    let base = Scene { blocks: vec![16], ..scene.clone() }.hear(make);
    assert!(mixer_bench::leaks::loudest(&base.0.room) > 0.01, "something plays");
    let sizes = sizes(seed);
    for blocks in &sizes {
        let (heard, meters) = Scene { blocks: blocks.clone(), ..scene.clone() }.hear(make);
        let name = |side| format!("{side}, rate {}, blocks of {blocks:?} against 16", scene.rate);
        same(&name("the room"), &base.0.room, &heard.room, 0..scene.frames())?;
        same(&name("the headphones"), &base.0.phones, &heard.phones, 0..scene.frames())?;
        if meters != base.1 {
            return Err(format!("{}: {meters:?} and {:?}", name("the lights at the end"), base.1));
        }
    }
    Ok(sizes.len())
}

#[test]
fn every_block_size_gives_the_same_bits_while_everything_moves() {
    let mut count = 0;
    for rate in [44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
        for seed in 0..4 {
            count += check(&Mixer::new, &busy(rate, seed), seed).unwrap_or_else(|f| panic!("seed {seed}: {f}"));
        }
    }
    println!("blocks: {count} comparisons");
}

/// A move takes effect at the first step that starts at its frame or later: 16, 32 or 64 frames long.
fn steps<M: Mix>(make: &impl Fn(u32) -> M) {
    for (rate, step) in [(44_100, 16), (48_000, 16), (88_200, 32), (96_000, 32), (176_400, 64), (192_000, 64)] {
        let with = |moment: usize| open(rate, Channel::A, true, 1).with([at(moment, Control::Main, 0.3)]).hear(make).0;
        let start = 40 * step;
        let base = with(start);
        assert_eq!(base, with(start - 1), "rate {rate}, one frame before a step");
        assert_eq!(base, with(start - step + 1), "rate {rate}, just after the step before");
        assert_ne!(base, with(start - step), "rate {rate}, at the step before");
        assert_ne!(base, with(start + 1), "rate {rate}, just after the step");
        // The volume moves in a straight line from the start of the step. So nothing changes before it.
        let still = open(rate, Channel::A, true, 1).hear(make).0;
        let first = (0..still.room.len()).find(|&i| still.room[i] != base.room[i]).unwrap();
        let late = start + make(rate).delay();
        assert!((late..late + step).contains(&first), "rate {rate}: the first change is at {first}, not from {late}");
    }
}

#[test]
fn a_move_counts_from_the_first_step_that_starts_at_its_frame_or_later() {
    steps(&Mixer::new);
    let early = std::panic::catch_unwind(|| steps(&|rate| Faulty::new(rate, Fault::MoveEarly)));
    assert!(early.is_err(), "a mixer whose moves come 16 frames early is found");
}

/// The light of the limiter, at a frame that isn't the end of a step, while the limiter comes back.
#[test]
fn the_light_of_the_limiter_does_not_depend_on_the_block() {
    let frames = 4805;
    let moves = [Control::Slider(Channel::A), Control::Main].map(|c| at(0, c, 1.0)).to_vec();
    let mut sound = [noise(1, 8.0, frames), silence(frames)];
    sound[0][3000..].fill([0.0; 2]);
    let light = |block: usize| {
        let scene = Scene { rate: 48_000, moves: moves.clone(), sound: sound.clone(), blocks: vec![block] };
        scene.hear(&Mixer::new).1.room_held
    };
    let lights = [1, 5, 16, 64, 256, 4805].map(|block| (block, light(block)));
    assert!(lights.iter().all(|l| l.1 == lights[0].1), "block and light: {lights:?}");
}

#[test]
fn a_mixer_that_depends_on_the_block_is_found() {
    for rate in [44_100, 192_000] {
        assert!(check(&|r| Faulty::new(r, Fault::BlockSize), &busy(rate, 1), 1).is_err());
        check(&|r| Faulty::new(r, Fault::None), &busy(rate, 1), 1).unwrap();
    }
}
