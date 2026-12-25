//! All memory is reserved when the mixer is made: at most 20 MB. Nothing is reserved or freed while it plays, and nothing when
//! a control moves. Rules 1 of `engine/SPEC.md`, and "Memory" in the table of `mixer/SPEC.md`.

use deck_bench::guard::{forbid, peak};
use mixer_bench::Mix;
use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{self, Scene};
use mixer_bench::leaks::Instead;
use mixer_bench::signals::silence;
use mixer_core::{Control, Mixer, Move};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Plays the scene inside the guard. It panics when memory was reserved or freed.
fn play_guarded(mix: &mut impl Mix, scene: &Scene) {
    let block = 300;
    let (mut room, mut phones) = (silence(block), silence(block));
    let mut next = 0;
    let [a, b] = &scene.sound;
    for (i, (a, b)) in a.chunks_exact(block).zip(b.chunks_exact(block)).enumerate() {
        let end = ((i + 1) * block) as u64;
        forbid(|| {
            while let Some(&m) = scene.moves.get(next).filter(|m| m.at < end) {
                if mix.turn(m).is_err() {
                    break;
                }
                next += 1;
            }
            mix.render([a, b], &mut room, &mut phones);
            std::hint::black_box(mix.meters());
        });
    }
}

#[test]
fn nothing_is_reserved_or_freed_while_it_plays() {
    for seed in 0..16 {
        let mut scene = hands::scene(seed);
        Instead::ALL[seed as usize % 5].fill(&mut scene.sound[0][2000..4000], seed);
        play_guarded(&mut Mixer::new(scene.rate), &scene);
    }
}

#[test]
fn a_full_queue_reserves_nothing() {
    let mut mix = Mixer::new(48_000);
    let (mut room, mut phones) = (silence(512), silence(512));
    let sound = silence(512);
    let returned = forbid(|| {
        let turn = |mix: &mut Mixer, i: u64| mix.turn(Move { control: Control::Main, value: 1.0, at: i });
        let returned = (0..400).filter(|&i| turn(&mut mix, i).is_err()).count();
        mix.render([&sound, &sound[..9]], &mut room, &mut phones);
        mix.render([&[], &[]], &mut [], &mut []);
        returned
    });
    assert_eq!(returned, 400 - 256);
}

/// The most memory of one mixer, in bytes: made, and while it plays.
fn most<M: Mix>(make: impl Fn(u32) -> M, rate: u32) -> usize {
    let scene = Scene { rate, ..hands::scene(3) };
    let (made, bytes) = peak(|| make(rate));
    let mut mix = made;
    // What the test itself holds while it plays is two blocks.
    let ((), more) = peak(|| play_guarded(&mut mix, &scene));
    bytes + more
}

#[test]
fn a_mixer_takes_less_than_20_mb() {
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let bytes = most(Mixer::new, rate);
        println!("rate {rate}: {:.2} MB", bytes as f64 / 1e6);
        assert!(bytes < 20_000_000, "{bytes} bytes at {rate}");
    }
}

#[test]
fn planted_faults_are_found() {
    let caught = |fault| {
        let scene = hands::scene(1);
        let mut mix = Faulty::new(scene.rate, fault);
        catch_unwind(AssertUnwindSafe(|| play_guarded(&mut mix, &scene))).is_err()
    };
    assert!(!caught(Fault::None));
    assert!(caught(Fault::ReservesInRender));
    assert!(caught(Fault::ReservesInTurn));
    assert!(most(|r| Faulty::new(r, Fault::Heavy), 48_000) >= 20_000_000);
}
