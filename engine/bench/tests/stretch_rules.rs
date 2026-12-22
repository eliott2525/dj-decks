//! The rules that every grain machine must keep, from `core/src/stretch.rs`. They say nothing about how good it sounds:
//! `stretch_lab` does that. A candidate that isn't written yet is left out.

#[path = "../examples/stretch_lab/memory.rs"]
mod memory;

use deck_bench::measure::stretch::{Piece, Ride, Windows, play};
use deck_core::{Frame, SILENCE, Stretch};
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

type Make = fn(u32) -> Box<dyn Stretch>;

const MACHINES: [(&str, Make); 4] = [
    ("simple", |rate| Box::new(Windows::new(rate))),
    ("own", stretch_own::make),
    ("bungee", stretch_bungee::make),
    ("signalsmith", stretch_signalsmith::make),
];

/// Runs a check on every machine at the usual rates.
fn each(check: impl Fn(&str, u32, Make)) {
    for (name, make) in MACHINES {
        for rate in [44_100, 48_000, 96_000] {
            if let Err(problem) = catch_unwind(AssertUnwindSafe(|| drop(make(rate)))) {
                let unwritten = problem.downcast_ref::<String>().is_some_and(|text| text.starts_with("not yet"));
                if !unwritten {
                    resume_unwind(problem);
                }
                eprintln!("{name} isn't written yet");
                break;
            }
            check(name, rate, make);
        }
    }
}

/// Loud music, then silence, then numbers so small that a processor calculates them slowly.
fn track(rate: u32) -> Vec<Frame> {
    let mut track = Piece::Mix.material(rate, rate as usize);
    let quiet: Vec<Frame> = track.iter().map(|frame| frame.map(|side| side * 1e-38)).collect();
    track.extend(vec![SILENCE; rate as usize / 4]);
    track.extend(quiet);
    track
}

#[test]
fn sizes_make_sense_and_never_change() {
    each(|name, rate, make| {
        let mut machine = make(rate);
        let sizes = |m: &dyn Stretch| (m.hop(), m.reach(), m.behind(), m.lead());
        let first = sizes(machine.as_ref());
        assert!(first.0 > 0 && first.1 > 0, "{name}: {first:?}");
        play(machine.as_mut(), &track(rate), &Ride::steady(0.0, 5.0), 20_000);
        assert_eq!(sizes(machine.as_ref()), first, "{name} at {rate} Hz");
    });
}

#[test]
fn the_sound_depends_only_on_what_came_since_begin() {
    each(|name, rate, make| {
        let track = track(rate);
        let ride = Ride::steady(3000.0, -7.0);
        let fresh = play(make(rate).as_mut(), &track, &ride, 20_000);
        let mut used = make(rate);
        play(used.as_mut(), &track, &Ride::steady(9000.4, 13.0), 30_000);
        assert!(play(used.as_mut(), &track, &ride, 20_000) == fresh, "{name} at {rate} Hz remembers the sound before");
    });
}

#[test]
fn the_first_moved_and_the_old_content_of_out_mean_nothing() {
    each(|name, rate, make| {
        let track = track(rate);
        let run = |first: usize, dirt: f32| {
            let mut machine = make(rate);
            machine.begin();
            let (hop, reach) = (machine.hop(), machine.reach());
            let mut sound = Vec::new();
            for i in 0..machine.lead() + 6 {
                let mut out = vec![[dirt, -dirt]; hop];
                let moved = if i == 0 { first } else { hop + 3 };
                machine.grain(&track[i * (hop + 3)..][..2 * reach], moved, &mut out);
                sound.extend(out);
            }
            sound
        };
        assert!(run(0, 0.0) == run(1_000_000, 0.9), "{name} at {rate} Hz");
    });
}

#[test]
fn every_allowed_move_gives_a_sound_without_a_bad_number() {
    each(|name, rate, make| {
        let mut machine = make(rate);
        machine.begin();
        let (hop, reach) = (machine.hop(), machine.reach());
        let mut track = track(rate);
        // A square wave at full volume is the worst that a file can hold.
        track.extend((0..rate as usize).map(|n| if n / 50 % 2 == 0 { [1.0, -1.0] } else { [-1.0, 1.0] }));
        let mut place = 0;
        let mut out = vec![SILENCE; hop];
        for i in 0.. {
            let moved = [hop, 0, 2 * hop, hop - 1, 0, 0, hop + 1, 2 * hop, 2 * hop, 1][i % 10];
            place += moved;
            let Some(material) = track.get(place..place + 2 * reach) else { break };
            machine.grain(material, moved, &mut out);
            assert!(out.iter().flatten().all(|side| side.abs() < 20.0), "{name} at {rate} Hz, grain {i}");
        }
    });
}

#[test]
fn silence_stays_silent() {
    each(|name, rate, make| {
        let sound = play(make(rate).as_mut(), &vec![SILENCE; 50_000], &Ride::steady(0.0, 6.0), 30_000);
        assert!(sound.iter().flatten().all(|side| side.abs() < 1e-7), "{name} at {rate} Hz");
    });
}

#[test]
fn no_memory_is_reserved_or_freed_while_it_runs() {
    each(|name, rate, make| {
        let track = track(rate);
        let mut machine = make(rate);
        let (hop, reach) = (machine.hop(), machine.reach());
        let mut out = vec![SILENCE; hop];
        let mut times = 0;
        for round in 0..3 {
            times += memory::count(|| machine.begin());
            for (i, start) in (0..track.len() - 2 * reach).step_by(hop + round).enumerate() {
                let moved = if i % 50 == 49 { 0 } else { hop + round };
                times += memory::count(|| machine.grain(&track[start..start + 2 * reach], moved, &mut out));
            }
        }
        assert_eq!(times, 0, "{name} at {rate} Hz");
    });
}

/// The counter must see what the C library and C++ reserve, and not only Rust.
#[test]
fn the_memory_counter_sees_other_languages() {
    unsafe extern "C" {
        fn strdup(text: *const std::ffi::c_char) -> *mut std::ffi::c_char;
        fn free(old: *mut std::ffi::c_void);
    }
    let rust = memory::count(|| drop(black_box(vec![1_u8; 100])));
    // SAFETY: the text ends with a 0, and what `strdup` gives is freed once.
    let c = memory::count(|| unsafe { free(black_box(strdup(c"some text".as_ptr())).cast()) });
    if memory::SEES_ALL {
        assert_eq!((rust, c), (2, 2));
    }
}
