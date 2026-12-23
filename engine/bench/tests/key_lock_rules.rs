//! Key lock: rules 48 to 54 of "Exact rules" in `engine/SPEC.md`, on the real deck with the grain machines of
//! `tests/reference/machines.rs`. All but one of them give back the middle of their material as it is. So on a track whose
//! frames say their own place, the output says which place each grain got.
//!
//! The file and the card run at 44.1 kHz: 2 ms are 88 output frames, 10 ms are 441 and 60 ms are 2646.
//!
//! Readings, where the rules allow two:
//!
//! - A grain machine is only used from the moment where it is needed. At 0% nothing gets ready in advance.
//! - "On the line to half a frame": the middle of a grain is the whole frame nearest to the line. Inside the grain the track
//!   moves at normal speed.
//! - After the end of the track there is nothing left to stretch, so the fall of rule 54 can hold any sound for 10 ms. After
//!   that it is silent.

mod reference;

use deck_bench::run::{Blocks, Recording, Script, run_with};
use deck_bench::{measure, tracks};
use deck_core::{CHUNK, Deck, Engine, Frame, Press, State, Status, Stretch, blend, blend_at};
use reference::machines::{self, MACHINES, Machine, Made};
use reference::tools::*;

/// 60 ms.
const READY: u64 = 2646;
/// How far half a frame can be in the sound of [`soft_low_notes`]. Its steepest slope is 0.0175 in one frame.
const HALF: f64 = 0.01;

const PLACING: [Machine; 3] = [Machine::Tiny, Machine::Small, Machine::Odd];

/// Plays a script on the real deck, with a diary of what its grain machines were given.
fn stretched(machine: Machine, script: &Script, blocks: &Blocks) -> (Recording, Vec<Made>) {
    machines::listen(400_000);
    let mut deck = engine_with(R, machine);
    let recording = run_with(&mut *deck, script, blocks, &mut machines::block_begins);
    assert_eq!(machines::broken(), None, "{machine:?}");
    (recording, machines::grains())
}

fn sound(machine: Machine, script: &Script) -> Vec<Frame> {
    stretched(machine, script, &Blocks::Same(1)).0.sound
}

/// Paused at track frame 2000 with key lock on, and Play at `at`, so that frame sounds at `at + 88`.
fn start(track: &[Frame], tempo: f64, at: u64, more: u64) -> Script {
    longer(paused_at(2000, load(R, track)), at - 3000 + more)
        .press(2500, Press::KeyLock(true))
        .press(2500, Press::Tempo(tempo))
        .press(at, Press::Play)
}

/// From output frame `from` on, `sound` is the track at normal speed from `place`. Returns the first and the last output
/// frame of what comes then and is no single frame of the track: a blend.
#[track_caller]
fn natural_then_blend(sound: &[Frame], track: &[Frame], from: u64, place: u64) -> (u64, u64) {
    let blend = (from..).find(|n| sound[*n as usize] != track[(place + n - from) as usize]).unwrap_or(0);
    let after = (blend..).find(|n| tracks::place(sound[*n as usize]).is_some()).unwrap_or(0);
    // At its edges, one of the two sounds is so quiet that the sum is the other one.
    assert!((300..=441).contains(&(after - blend)), "the blend goes from {blend} to {after}");
    (blend, after)
}

/// Checks that every grain from output frame `from` to `to` is on the line at its middle, to half a frame.
#[track_caller]
fn grains_on(machine: Machine, sound: &[Frame], from: u64, to: u64, line: impl Fn(u64) -> f64) {
    let sizes = machine.sizes();
    let (hop, behind) = (sizes.hop as u64, sizes.behind as u64);
    let places: Vec<u64> = (from..to)
        .map(|n| tracks::place(sound[n as usize]).unwrap_or_else(|| panic!("no single place sounds at {n}")))
        .collect();
    // A new grain begins where the place doesn't go on by one.
    let begins: Vec<u64> =
        (1..places.len()).filter(|i| places[*i] != places[i - 1] + 1).map(|i| from + i as u64).collect();
    let phase = begins.first().map_or(0, |n| n % hop);
    assert!(begins.iter().all(|n| n % hop == phase), "a grain begins between two others: {begins:?}");
    assert!(!begins.is_empty(), "the track plays at normal speed");
    for n in (from..to).filter(|n| (n + hop - phase % hop) % hop == behind % hop) {
        let far = places[(n - from) as usize] as f64 - line(n);
        assert!(far.abs() <= 0.5 + 1e-6, "{machine:?}: the grain at {n} is {far} frames from its line");
    }
}

/// A script with everything that moves the position: moves, loops, a late jump, an Exit, and presses heard earlier.
fn busy(track: &[Frame]) -> Script {
    Script::new(40_000)
        .press(0, load(R, track))
        .press(10, Press::Tempo(0.08))
        .press(20, Press::Play)
        .press_heard(4000, 3500, Press::LoopIn)
        .press_heard(9000, 8000, Press::LoopOut)
        .press(12_000, Press::Tempo(-0.16))
        .press(15_000, Press::Tempo(0.0))
        .press(16_000, Press::Tempo(0.16))
        .press_heard(20_000, 18_500, Press::LoopExit)
        .press_heard(24_000, 23_000, Press::Play)
        .press(25_000, Press::Play)
        .press(27_000, Press::CueDown)
        .press(28_000, Press::CueDown)
        .press(31_000, Press::Play)
        .press(31_100, Press::CueUp)
        .press(35_000, Press::Tempo(0.03))
}

#[test]
fn rule_48_the_status_is_the_same_with_and_without_key_lock() {
    let track = soft_low_notes(R, 60_000, 0);
    let statuses = |script: &Script, machine| -> Vec<Status> {
        let blocks = stretched(machine, script, &Blocks::Same(1)).0.blocks;
        blocks.iter().map(|block| Status { key_lock: false, ..block.status }).collect()
    };
    let without = statuses(&busy(&track), Machine::Small);
    for machine in MACHINES {
        let always = Script { presses: Vec::new(), ..busy(&track) }.press(0, Press::KeyLock(true));
        let always = Script { presses: [always.presses, busy(&track).presses].concat(), ..always };
        let mut often = always.clone();
        for i in 0..80 {
            often = often.press(100 + 497 * i, Press::KeyLock(i % 2 == 1));
        }
        often.presses.sort_by_key(|press| press.at);
        for script in [always, often] {
            for (with, without) in statuses(&script, machine).iter().zip(&without) {
                assert_eq!(with, without, "{machine:?}");
            }
        }
    }
}

#[test]
fn rule_48_the_status_says_that_key_lock_is_on() {
    let script = Script::new(5000)
        .press(10, Press::KeyLock(true))
        .press(100, load(R, &places(9000)))
        .press(200, Press::Play)
        .press(1000, Press::Play)
        .press(2000, load(R, &places(9000)))
        .press(3000, Press::KeyLock(false))
        .rate(1500, 48_000);
    let recording = play(engine, &script);
    for (n, on) in [(10, false), (11, true), (900, true), (1200, true), (1600, true), (2500, true), (3001, false)] {
        assert_eq!(before(&recording, n).key_lock, on, "just before output frame {n}");
    }
}

#[test]
fn rule_49_a_start_is_the_track_itself_and_then_stretched_on_the_line() {
    let track = places(20_000);
    for machine in PLACING {
        for tempo in [0.16, 0.06, -0.01, -0.16] {
            let sound = sound(machine, &start(&track, tempo, 3000, 12_000));
            for k in 0..88 {
                let n = 3000 + k;
                close(sound[n as usize], times(track[1912 + k as usize], up(k, S)), 1e-6, n);
            }
            let (blend, after) = natural_then_blend(&sound, &track, 3088, 2000);
            assert!(blend + 10 <= 3000 + READY + 80, "{machine:?} needs {} frames to get ready", blend - 3000);
            grains_on(machine, &sound, after + 50, 14_900, |n| 2000.0 + (n - 3088) as f64 * (1.0 + tempo));
        }
    }
}

#[test]
fn rule_49_getting_ready_takes_the_same_time_at_each_start() {
    let track = places(20_000);
    for machine in PLACING {
        let mut first = None;
        let starts = [(3000, 0.06, 1), (3001, -0.06, 64), (3037, 0.16, 512), (3255, -0.16, 127), (3500, 0.002, 256)];
        for (at, tempo, block) in starts {
            let script = start(&track, tempo, at, 6000);
            let sound = stretched(machine, &script, &Blocks::Same(block)).0.sound;
            let (blend, after) = natural_then_blend(&sound, &track, at + 88, 2000);
            // The curve is the same at both ends, so what can't be seen of it is too.
            let middle = (blend + after) / 2 - at;
            let first = *first.get_or_insert(middle);
            assert!(middle.abs_diff(first) <= 6, "{machine:?}: {middle} frames after Play at {at}, and first {first}");
            // The middle of the blend is only known to a few frames.
            assert!(middle - 220 <= READY + 3, "{machine:?}: {middle}");
        }
    }
}

#[test]
fn rule_49_the_blend_goes_from_the_natural_sound_to_the_line() {
    // Every frame of the tiny machine is very close to the line, so the sum can be calculated.
    let track = soft_low_notes(R, 20_000, 0);
    let places_too = sound(Machine::Tiny, &start(&places(20_000), 0.16, 3000, 6000));
    let (first, after) = natural_then_blend(&places_too, &places(20_000), 3088, 2000);
    let from = (first + after).div_ceil(2) - 221;
    let sound = sound(Machine::Tiny, &start(&track, 0.16, 3000, 6000));
    for (i, [old, new]) in (0..).zip(blend(441)) {
        let n = from + i;
        let line = 2000.0 + (n - 3088) as f64 * 1.16;
        let old = times(track[(2000 + n - 3088) as usize], f64::from(old));
        let wanted = plus(old, times(track[line.round() as usize], f64::from(new)));
        close(sound[n as usize], wanted, HALF + 0.02, n);
    }
}

#[test]
fn rule_49_at_0_percent_the_output_is_exactly_the_file() {
    let track = places(30_000);
    for machine in MACHINES {
        let (script, _) = loop_playing(1000, 6000, load(R, &track), 20_000);
        let without = sound(machine, &script);
        let mut with = script.press(0, Press::KeyLock(true));
        with.presses.rotate_right(1);
        let (recording, grains) = stretched(machine, &with, &Blocks::Same(1));
        assert_eq!(measure::first_difference(&without, &recording.sound, 0.0), None, "{machine:?}");
        assert!(grains.is_empty(), "{machine:?} gets ready for nothing");
    }
}

#[test]
fn rule_49_a_tempo_that_leaves_0_percent_makes_a_machine_ready() {
    let track = places(30_000);
    for machine in PLACING {
        for at in [3000, 3017] {
            let script = Script::new(16_000)
                .press(0, load(R, &track))
                .press(0, Press::KeyLock(true))
                .press(0, Press::Play)
                .press(at, Press::Tempo(-0.1));
            let sound = sound(machine, &script);
            // The track itself goes on until the blend, also after the move.
            let (blend, after) = natural_then_blend(&sound, &track, 88, 0);
            assert!(blend >= at && blend <= at + READY + 80, "{machine:?} blends at {blend}");
            // 441 frames at 0.95 on average, and then 0.9.
            let line = |n: u64| (at - 88) as f64 + 418.95 + (n - at - 441) as f64 * 0.9;
            grains_on(machine, &sound, after + 50, 15_900, line);
        }
    }
}

/// Rules 40 and 49: moves around a pause at the same output frame are one, before the pause. So the tempo has left 0%, and the
/// fall is the track itself, because no machine is ready yet.
#[test]
fn rule_49_the_fall_is_natural_when_the_move_comes_at_the_frame_of_the_pause() {
    let track = places(30_000);
    let script = Script::new(4000)
        .press(0, load(R, &track))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Play)
        .press(3000, Press::Tempo(0.0))
        .press(3000, Press::Play)
        .press(3000, Press::Tempo(-0.1));
    for machine in MACHINES {
        let sound = sound(machine, &script);
        for k in 0..F {
            let wanted = times(track[(3000 - S + k) as usize], down(k, F));
            close(sound[(3000 + k) as usize], wanted, 1e-6, 3000 + k);
        }
        silent(&sound, 3000 + F, 4000);
    }
}

#[test]
fn rule_49_once_stretched_it_stays_so() {
    // The slider crosses 0% and then stops there. Each frame of the tiny machine is a frame of the track, so a blend would
    // show.
    let track = places(30_000);
    let script = start(&track, 0.05, 3000, 16_000)
        .press(8000, Press::Tempo(-0.05))
        .press(11_000, Press::Tempo(0.0))
        .press(14_000, Press::Tempo(0.1));
    let (recording, grains) = stretched(Machine::Tiny, &script, &Blocks::Same(1));
    let (_, after) = natural_then_blend(&recording.sound, &track, 3088, 2000);
    for n in after + 50..18_900 {
        let place = tracks::place(recording.sound[n as usize]);
        let line = before(&recording, n).position;
        let near = place.is_some_and(|place| (place as f64 - line).abs() < 1.7);
        assert!(near, "at {n}, {place:?} sounds and the line is at {line}");
    }
    assert_eq!(grains.iter().filter(|made| made.grain == 0).count(), 1, "the machine began again");
}

#[test]
fn rule_49_the_next_start_at_0_percent_is_the_file_again() {
    let track = places(30_000);
    let script = start(&track, 0.05, 3000, 12_000)
        .press(8000, Press::Tempo(0.0))
        .press(10_000, Press::Play)
        .press(11_000, Press::Play);
    let (recording, _) = stretched(Machine::Small, &script, &Blocks::Same(1));
    let place = before(&recording, 10_900).position;
    plays_exactly(&recording.sound, 11_088, &track, place as u64, 3900);
}

#[test]
fn rule_50_switched_on_at_a_tempo_that_always_was_0_changes_nothing() {
    let track = places(30_000);
    let script = Script::new(9000).press(0, load(R, &track)).press(0, Press::Play).press(3000, Press::KeyLock(true));
    for machine in MACHINES {
        plays_exactly(&sound(machine, &script), 88, &track, 0, 8900);
    }
}

#[test]
fn rule_50_switched_on_it_reads_along_the_line_until_it_is_ready() {
    let track = soft_low_notes(R, 30_000, 0);
    let numbered = places(30_000);
    let script = |track: &[Frame], lock: bool| {
        let script = Script::new(16_000).press(0, load(R, track)).press(0, Press::Tempo(0.12)).press(0, Press::Play);
        if lock { script.press(5000, Press::KeyLock(true)) } else { script }
    };
    for machine in PLACING {
        let (with, without) = (sound(machine, &script(&track, true)), sound(machine, &script(&track, false)));
        let slack = HALF * 2.0 * machine.loose();
        for n in 0..16_000 {
            close(with[n], without[n].map(f64::from), slack, n as u64);
        }
        // Until the blend there is no difference at all, and after it there are whole frames of the track.
        let first = measure::first_difference(&with, &without, 1e-6).unwrap_or(usize::MAX) as u64;
        assert!((5001..=5000 + READY + 80).contains(&first), "{machine:?} blends at {first}");
        let line = |n: u64| (n - 88) as f64 * 1.12;
        grains_on(machine, &sound(machine, &script(&numbered, true)), first + 450, 15_900, line);
    }
}

#[test]
fn rule_50_switched_on_after_the_tempo_came_back_to_0_percent() {
    // The position has a fraction then. The deck reads between two frames until the machine takes over.
    let script = Script::new(12_000)
        .press(0, load(R, &places(30_000)))
        .press(0, Press::Play)
        .press(1000, Press::Tempo(0.1))
        .press(1300, Press::Tempo(0.0))
        .press(3000, Press::KeyLock(true));
    let (recording, _) = stretched(Machine::Tiny, &script, &Blocks::Same(1));
    assert_eq!(tracks::place(recording.sound[2990]), None);
    for n in 3000 + READY + 450..11_900 {
        let place = tracks::place(recording.sound[n as usize]).map(|place| place as f64);
        let line = before(&recording, n).position;
        assert!(place.is_some_and(|place| (place - line).abs() <= 0.67), "{place:?} at {n}, and not {line}");
    }
}

#[test]
fn rule_50_switched_off_it_goes_to_direct_reading_in_10_ms() {
    let track = soft_low_notes(R, 30_000, 0);
    let base = |at| start(&track, 0.12, 3000, 8000).press(at, Press::KeyLock(false));
    let direct = sound(Machine::Tiny, &base(2600));
    // Stretched for a long time, in the blend from natural to stretched, and still natural.
    for (at, machine) in
        [(8000, Machine::Tiny), (8000, Machine::Smooth), (3000 + READY, Machine::Odd), (3500, Machine::Odd)]
    {
        let with = sound(machine, &base(at));
        let without = sound(machine, &start(&track, 0.12, 3000, 8000));
        assert_eq!(measure::first_difference(&with[..at as usize], &without[..at as usize], 0.0), None);
        for n in at as usize + 441..11_000 {
            close(with[n], direct[n].map(f64::from), 1e-6, n as u64);
        }
        assert!(measure::click(&with, R).db < -80.0 || machine != Machine::Smooth);
    }
    // Before the machine is ready, both sounds of the blend are known.
    let with = sound(Machine::Odd, &base(3500));
    for (i, [old, new]) in (0..).zip(blend(441)) {
        let n = 3500 + i;
        let natural = times(track[(2000 + n - 3088) as usize], f64::from(old));
        let wanted = plus(natural, times(direct[n as usize], f64::from(new)));
        close(with[n as usize], wanted, 1e-5, n);
    }
}

#[test]
fn rule_51_the_machine_gets_a_track_whose_laps_are_joined() {
    // A loop of 6000 frames, so a lap lasts 5555.6 output frames.
    let track = soft_low_notes(R, 30_000, 0);
    let numbered = places(30_000);
    let script = |track: &[Frame]| {
        let (script, zero) = loop_playing(2000, 8000, load(R, track), 30_000);
        let mut script = script.press(0, Press::KeyLock(true)).press(8500, Press::Tempo(0.08));
        script.presses.sort_by_key(|press| press.at);
        (script, zero)
    };
    for machine in PLACING {
        let (one, zero) = script(&track);
        let (recording, grains) = stretched(machine, &one, &Blocks::Same(1));
        // One sound from the start to the end: it begins once, and never a second time.
        assert_eq!(grains.iter().filter(|made| made.grain == 0).count(), 1, "{machine:?}");
        assert!(measure::click(&recording.sound, R).db < -80.0 || machine != Machine::Smooth);
        // Between two blends it is on the line, from the first frame after the jump on.
        let sound = sound(machine, &script(&numbered).0);
        for lap in 1..5_u64 {
            let line = |n: u64| 2000.0 + (n - zero) as f64 * 1.08 - (6000 * lap) as f64;
            let jump = zero + (6000.0 * lap as f64 / 1.08).ceil() as u64;
            grains_on(machine, &sound, jump + 120, jump + 5555 - F - 120, line);
        }
    }
}

/// The sound of a track at a place between two frames. For low notes a straight line between them is close enough.
fn between(track: &[Frame], place: f64) -> [f64; 2] {
    let at = place.floor() as usize;
    let part = place - place.floor();
    plus(times(track[at], 1.0 - part), times(track[at + 1], part))
}

#[test]
fn rule_51_each_blend_of_a_loop_ends_at_its_jump() {
    let track = soft_low_notes(R, 30_000, 0);
    for tempo in [0.16, -0.16] {
        let speed = 1.0 + tempo;
        let (script, zero) = loop_playing(4000, 12_000, load(R, &track), 26_000);
        let mut script = script.press(0, Press::KeyLock(true)).press(12_500, Press::Tempo(tempo));
        script.presses.sort_by_key(|press| press.at);
        let sound = sound(Machine::Tiny, &script);
        let line = |n: u64| 4000.0 + (n - zero) as f64 * speed;
        let jump = zero + (8000.0 / speed).ceil() as u64;
        for n in jump - 560..jump + 1000 {
            let laps = [between(&track, line(n)), between(&track, line(n) - 8000.0)];
            // The 10 ms are counted in the track or in what is heard. Both are right, and so is anything between them.
            let share = |left: f64| {
                let i = (441.0 - left).clamp(0.0, 441.0);
                f64::from(deck_core::blend_at(i as usize, 441)[1])
            };
            let left = jump.saturating_sub(n) as f64;
            let near = (0..=10).any(|part| {
                let part = f64::from(part) / 10.0;
                let new = share(left) * (1.0 - part) + share(left * speed) * part;
                let wanted: Vec<f64> = (0..2).map(|side| laps[0][side] * (1.0 - new) + laps[1][side] * new).collect();
                (0..2).all(|side| (f64::from(sound[n as usize][side]) - wanted[side]).abs() < 0.03)
            });
            assert!(near, "at {tempo}, output frame {n} with the jump at {jump}: {:?}", sound[n as usize]);
        }
    }
}

#[test]
fn rule_48_a_deck_without_a_grain_machine_remembers_the_button() {
    let track = soft_low_notes(R, 60_000, 0);
    let mut with = busy(&track).press(0, Press::KeyLock(true)).press(30_000, Press::KeyLock(false));
    with.presses.sort_by_key(|press| press.at);
    let (with, without) = (play(engine, &with), play(engine, &busy(&track)));
    assert_eq!(measure::first_difference(&with.sound, &without.sound, 0.0), None);
    for (a, b) in with.blocks.iter().zip(&without.blocks) {
        assert_eq!(a.status.key_lock, a.status.frame <= 30_000);
        assert_eq!(Status { key_lock: false, ..a.status }, b.status);
    }
}

#[test]
fn rule_51_a_jump_that_comes_as_a_surprise_goes_on_with_the_track_itself() {
    // Loop out takes effect 60 ms after the end that was heard. The blend begins at once and lasts 10 ms.
    let track = soft_low_notes(R, 40_000, 0);
    let script =
        start(&track, -0.1, 3000, 25_000).press(8000, Press::LoopIn).press_heard(17_646, 15_000, Press::LoopOut);
    for machine in PLACING {
        let (recording, grains) = stretched(machine, &script, &Blocks::Same(1));
        let after = 17_646 + F;
        let position = before(&recording, after).position;
        // From 6421 to 12,721. At 17,646 the line is at 15,102.2, and one lap of 6300 before that is 8802.2.
        assert!((position - 8802.2 - 441.0 * 0.9).abs() < 1e-6, "the new lap is at {position}");
        // The new lap is on the line where the blend ends, and plays at normal speed.
        for n in after..17_646 + READY - 100 {
            let wanted = between(&track, position + (n - after) as f64);
            close(recording.sound[n as usize], wanted, HALF, n);
        }
        // Then it is stretched, and on the line.
        let slack = HALF * 2.0 * machine.loose();
        for n in after + READY + F..21_500 {
            close(recording.sound[n as usize], between(&track, before(&recording, n).position), slack, n);
        }
        assert_eq!(grains.iter().filter(|made| made.grain == 0).count(), 2, "{machine:?}");
    }
}

/// Short grains that want 16 ms of the track on both sides. So they contain a jump long before it is heard.
struct Far;

impl Stretch for Far {
    fn hop(&self) -> usize {
        64
    }

    fn reach(&self) -> usize {
        700
    }

    fn behind(&self) -> usize {
        32
    }

    fn lead(&self) -> usize {
        2
    }

    fn begin(&mut self) {}

    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        out.copy_from_slice(&material[668..732]);
    }
}

/// A loop from 4000 to 10,000 at +10% on a deck with [`Far`]. Then
/// `press`, `sooner` output frames before the first jump. Gives the sound, that jump, and the places without it.
fn long_before_a_jump(track: &[Frame], sooner: u64, press: Press) -> (Vec<Frame>, u64, impl Fn(u64) -> f64) {
    let (script, zero) = loop_playing(4000, 10_000, load(R, track), 12_000);
    let jump = zero + 5455;
    let mut script = script.press(0, Press::KeyLock(true)).press(10_500, Press::Tempo(0.1)).press(jump - sooner, press);
    script.presses.sort_by_key(|press| press.at);
    let mut deck: Box<dyn Deck> = Box::new(Engine::with_key_lock(R, Some(|_| Box::new(Far))));
    let sound = run_with(&mut *deck, &script, &Blocks::Same(1), &mut |_| {}).sound;
    (sound, jump, move |n| 4000.0 + (n - zero) as f64 * 1.1)
}

/// The ends of a grain of [`Far`] are 32 frames from its middle, and the line moves by a tenth of that meanwhile.
const FAR: f64 = HALF * 2.0 * 4.0;

#[test]
fn rule_51_an_exit_cancels_a_jump_that_the_grains_already_contain() {
    let track = soft_low_notes(R, 40_000, 0);
    for sooner in (430..1200).step_by(35).filter(|sooner| *sooner > F) {
        let (sound, jump, line) = long_before_a_jump(&track, sooner, Press::LoopExit);
        // Nothing changes at the press.
        for n in jump - 1300..jump - F {
            close(sound[n as usize], between(&track, line(n)), FAR, n);
        }
        // Either no grain contained the jump, and the sound stays on the line. Or it is the track itself, that is on the line
        // where the jump would have been.
        let far = |n: u64, place: f64| {
            let wanted = between(&track, place);
            (0..2).map(|side| (f64::from(sound[n as usize][side]) - wanted[side]).abs()).fold(0.0, f64::max)
        };
        let natural = (jump..jump + 1500).all(|n| far(n, line(jump) + (n - jump) as f64) < HALF);
        let stays = (jump..jump + 1500).all(|n| far(n, line(n)) < FAR);
        assert!(natural || stays, "an Exit {sooner} frames before the jump");
        for n in jump + READY + 2 * F..jump + 6000 {
            close(sound[n as usize], between(&track, line(n)), FAR, n);
        }
    }
}

#[test]
fn rule_51_a_stop_leaves_a_jump_that_the_grains_already_contain() {
    let track = soft_low_notes(R, 40_000, 0);
    for sooner in (F..1000).step_by(35) {
        let (sound, jump, line) = long_before_a_jump(&track, sooner, Press::Play);
        let stop = jump - sooner;
        let far = |n: u64, jumps: bool| {
            // The blend lasts its 10 ms in the track or in what is heard, so here it can be up to a tenth further.
            let i = if jumps { (n + F).saturating_sub(jump).min(F) } else { 0 };
            let [old, new] = blend_at(i as usize, F as usize).map(f64::from);
            let laps = plus(times_of(between(&track, line(n)), old), times_of(between(&track, line(n) - 6000.0), new));
            let wanted = times_of(laps, down(n - stop, F));
            (0..2).map(|side| (f64::from(sound[n as usize][side]) - wanted[side]).abs()).fold(0.0, f64::max)
        };
        let fits = [false, true].map(|jumps| (stop..stop + F).all(|n| far(n, jumps) < FAR));
        assert!(fits[0] || fits[1], "a pause {sooner} frames before the jump");
        silent(&sound, stop + F, stop + 2000);
    }
}

fn times_of(sound: [f64; 2], volume: f64) -> [f64; 2] {
    sound.map(|side| side * volume)
}

#[test]
fn rule_52_nothing_depends_on_the_blocks() {
    let track = soft_low_notes(R, 60_000, 0);
    let mut script = busy(&track).press(0, Press::KeyLock(true)).press(33_000, Press::KeyLock(false));
    script = script.press(33_300, Press::KeyLock(true));
    script.presses.sort_by_key(|press| press.at);
    for machine in MACHINES {
        let (wanted, made) = stretched(machine, &script, &Blocks::Same(1));
        // Which of its machines the deck takes is its own business.
        let given = |made: &[Made]| -> Vec<_> { made.iter().map(|m| (m.grain, m.moved, m.material)).collect() };
        for blocks in [Blocks::Same(64), Blocks::Same(127), Blocks::Same(512), Blocks::Cycle(vec![700, 1, 0, 33, 2206])]
        {
            let (got, grains) = stretched(machine, &script, &blocks);
            let first = measure::first_difference(&wanted.sound, &got.sound, 0.0);
            assert_eq!(first, None, "{machine:?} with {blocks:?}");
            let (mut a, mut b) = (given(&made), given(&grains));
            // Two machines at work can take turns in another order.
            a.sort_unstable();
            b.sort_unstable();
            assert!(a == b, "{machine:?} with {blocks:?} gets {} grains and not {}", b.len(), a.len());
        }
    }
}

#[test]
fn rule_52_the_next_grain_puts_a_sudden_move_right() {
    let track = places(40_000);
    for machine in PLACING {
        let script = start(&track, -0.16, 3000, 20_000).press(9000, Press::Tempo(0.16));
        let (recording, _) = stretched(machine, &script, &Blocks::Same(1));
        let line = |n: u64| before(&recording, n).position;
        // While the speed changes, no grain is further away than what its neighbour moved.
        for n in 9000..9500 {
            let Some(place) = tracks::place(recording.sound[n as usize]) else { panic!("no single place at {n}") };
            assert!((place as f64 - line(n)).abs() <= machine.loose() + 0.7, "{machine:?} at {n}: {place}");
        }
        let hop = machine.sizes().hop as u64;
        grains_on(machine, &recording.sound, 9441 + 4 * hop, 22_900, line);
    }
}

/// A machine with grains of 12 ms, as long as those of a good one. It gives back the middle of its material.
struct Long;

impl Stretch for Long {
    fn hop(&self) -> usize {
        512
    }

    fn reach(&self) -> usize {
        700
    }

    fn behind(&self) -> usize {
        300
    }

    fn lead(&self) -> usize {
        2
    }

    fn begin(&mut self) {}

    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        out.copy_from_slice(&material[400..912]);
    }
}

#[test]
fn rule_52_a_move_while_the_machine_gets_ready_is_right_after_the_blend() {
    let track = places(40_000);
    // The slider goes from end to end at each moment of the 60 ms.
    for wait in (100..2646).step_by(77) {
        let script = start(&track, -0.16, 3000, 6000).press(3000 + wait, Press::Tempo(0.16));
        let mut deck: Box<dyn Deck> = Box::new(Engine::with_key_lock(R, Some(|_| Box::new(Long))));
        let recording = run_with(&mut *deck, &script, &Blocks::Same(1), &mut |_| {});
        for n in 3000 + READY + 450..8900 {
            let place = tracks::place(recording.sound[n as usize]).map(|place| place as f64);
            let line = before(&recording, n).position;
            // The middle is on the line, and the ends of a grain are up to 300 frames of 0.16 beside it.
            let near = place.is_some_and(|place| (place - line).abs() <= 0.16 * 300.0 + 0.6);
            assert!(near, "a move {wait} frames after Play: {place:?} sounds at {n} and not {line}");
        }
    }
}

/// The most machines that work at the same time, when one works from its first grain to its last one before `begin`.
fn at_work(grains: &[Made]) -> usize {
    let mut spans: Vec<(usize, u64, u64)> = Vec::new();
    for made in grains {
        match spans.iter_mut().rev().find(|span| span.0 == made.machine) {
            Some(span) if made.grain > 0 => span.2 = made.block,
            _ => spans.push((made.machine, made.block, made.block)),
        }
    }
    let working = |n: u64| spans.iter().filter(|span| span.1 <= n && n <= span.2).count();
    spans.iter().map(|span| working(span.1)).max().unwrap_or(0)
}

#[test]
fn never_more_than_two_machines_work_and_none_works_much_in_one_block() {
    let track = soft_low_notes(R, 60_000, 0);
    // Key lock 50 times in a second, starts every 10 ms, and late jumps.
    let mut switches = start(&track, 0.08, 3000, 30_000);
    let mut starts = switches.clone();
    for i in 0..50 {
        switches = switches.press(6000 + 441 * i, Press::KeyLock(i % 2 == 1));
        starts = starts.press(6000 + 441 * i, Press::Play);
    }
    let mut busy = busy(&track).press(0, Press::KeyLock(true));
    busy.presses.sort_by_key(|press| press.at);
    for machine in MACHINES {
        let hop = machine.sizes().hop;
        for script in [&switches, &starts, &busy] {
            let (_, grains) = stretched(machine, script, &Blocks::Same(1));
            assert!(at_work(&grains) <= 2, "{} of {machine:?}", at_work(&grains));
            let (_, grains) = stretched(machine, script, &Blocks::Same(256));
            let mut most = 0;
            for block in grains.chunk_by(|a, b| a.block == b.block) {
                most = most.max(block.len());
            }
            // Two machines that keep up need 256 / hop each. One that gets ready may need a few more.
            println!("{machine:?}: at most {most} grains in a block of 256");
            assert!(most <= 2 * (256_usize.div_ceil(hop) + 1), "{machine:?} makes {most} grains in one block");
        }
    }
}

#[test]
fn rule_53_the_machine_never_gets_a_part_that_is_not_decoded() {
    let track = soft_low_notes(R, 60_000, 0);
    for machine in MACHINES {
        for tempo in [0.16, -0.16] {
            let script =
                Script::new(34_000).press(0, Press::KeyLock(true)).press(0, Press::Tempo(tempo)).press(0, Press::Play);
            machines::listen(400_000);
            let fed = |steps: &[(u64, usize)]| {
                let make = |machine: Machine| -> Make {
                    match machine {
                        Machine::Tiny => |rate| engine_with(rate, Machine::Tiny),
                        Machine::Small => |rate| engine_with(rate, Machine::Small),
                        Machine::Odd => |rate| engine_with(rate, Machine::Odd),
                        Machine::Smooth => |rate| engine_with(rate, Machine::Smooth),
                    }
                };
                play_fed(make(machine), &track, &[], steps, true, script.clone())
            };
            let (hole, whole) = (fed(&[(0, CHUNK), (24_000, 60_000)]), fed(&[(0, 60_000)]));
            assert_eq!(machines::broken(), None);
            // Until it falls, the sound is the one of a track that is all there. Silence in a grain would show.
            let last = (0..24_000).rev().find(|n| hole.sound[*n] != [0.0; 2]).unwrap_or(0);
            let differs = measure::first_difference(&hole.sound, &whole.sound, 0.0).unwrap_or(0);
            assert!(
                differs + 441 >= last,
                "{machine:?} at {tempo}: other sound from {differs} on, silent after {last}"
            );
            let place = (last as f64 - 88.0) * (1.0 + tempo);
            assert!(place < CHUNK as f64 && place > CHUNK as f64 - 6000.0, "{machine:?} stops at {place}");
            // It comes back as after a start, and is on the line again 70 ms later.
            let slack = HALF * 2.0 * machine.loose();
            for n in 24_000 + READY as usize + 530..33_900 {
                if slack.is_finite() {
                    close(hole.sound[n], whole.sound[n].map(f64::from), 2.0 * slack, n as u64);
                }
            }
            for (a, b) in hole.blocks.iter().zip(&whole.blocks) {
                assert_eq!(a.status.position, b.status.position);
            }
            if machine == Machine::Smooth {
                let click = measure::click(&hole.sound, R);
                assert!(click.db < -80.0, "{click:?}");
            }
        }
    }
}

#[test]
fn rule_53_after_a_part_that_was_not_decoded_the_sound_is_at_its_place() {
    // Rule 24: "every frame sounds where it would have without the hole, so the beat stays in time". At 0% the natural
    // sound is on the line, and it stays there.
    let track = places(60_000);
    for tempo in [0.0, 0.1] {
        let script =
            Script::new(30_000).press(0, Press::KeyLock(true)).press(0, Press::Tempo(tempo)).press(0, Press::Play);
        let steps = [(0, CHUNK), (20_000, 60_000)];
        let recording = play_fed(|rate| engine_with(rate, Machine::Tiny), &track, &[], &steps, true, script);
        assert_eq!(recording.sound[19_990], [0.0; 2]);
        for n in 20_000 + READY + 600..29_990 {
            let (place, line) = (tracks::place(recording.sound[n as usize]), before(&recording, n).position);
            let near = place.is_some_and(|place| (place as f64 - line).abs() <= 1.7);
            assert!(near, "at {tempo}, {place:?} sounds at output frame {n} and not {line}");
        }
    }
}

#[test]
fn rule_54_a_stretched_sound_falls_like_any_other() {
    let track = soft_low_notes(R, 30_000, 0);
    let script = start(&track, 0.1, 3000, 7000).press(8000, Press::Play).press(8100, Press::Tempo(-0.16));
    let sound = sound(Machine::Tiny, &script);
    for k in 0..441 {
        let line = 2000.0 + (4912 + k) as f64 * 1.1;
        close(sound[8000 + k as usize], times(track[line.round() as usize], down(k, F)), HALF + 0.01, 8000 + k);
    }
    silent(&sound, 8441, 10_000);
}

#[test]
fn rule_54_at_the_end_of_the_track_a_stretched_sound_falls_too() {
    // From 2000 to 12,000 at +10% takes 9090.9 output frames.
    let track = soft_low_notes(R, 12_000, 0);
    let end = 3088 + 9091;
    for machine in MACHINES {
        let (recording, _) = stretched(machine, &start(&track, 0.1, 3000, 11_000), &Blocks::Same(1));
        stands(&recording, end, State::Paused, 12_000.0);
        assert_eq!(before(&recording, end - 1).state, State::Playing);
        silent(&recording.sound, end + 441, 14_000);
        assert!(measure::click(&recording.sound, R).db < -80.0 || machine != Machine::Smooth);
    }
}
