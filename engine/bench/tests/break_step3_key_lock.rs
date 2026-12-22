//! Attacks on key lock, step 3. Each test that fails shows one fault. The ones at the end pass, and check something that
//! the other files don't.

use deck_bench::measure::stretch::{Ride, play};
use deck_bench::run::{Blocks, Recording, Script, run, run_with, slowest};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, Track};
use std::cell::RefCell;
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 44_100;
const SECOND: usize = RATE as usize;

fn deck(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::with_key_lock(rate, Some(stretch_own::make)))
}

fn ms(t: f64) -> u64 {
    (t * f64::from(RATE) / 1000.0).round() as u64
}

fn db(power: f64) -> f64 {
    10.0 * power.log10()
}

fn load(rate: u32, sound: &[Frame], beats: Beats) -> Press {
    Press::Load(Loaded { track: Track::from_frames(rate, sound), beats: Arc::new(beats) })
}

/// A deck that plays `sound` from frame 0.
fn playing(sound: &[Frame], beats: Beats, key_lock: bool, tempo: f64, frames: u64) -> Script {
    Script::new(frames)
        .press(0, load(RATE, sound, beats))
        .press(0, Press::KeyLock(key_lock))
        .press(0, Press::Quantize(true))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Play)
}

fn record(script: &Script) -> Recording {
    run(deck(RATE).as_mut(), script, &Blocks::Same(256))
}

/// Low notes that come in slowly, so only the engine can click.
fn low(frames: usize) -> Vec<Frame> {
    let mut sound = tracks::low_notes(RATE, frames);
    for (i, frame) in sound.iter_mut().enumerate() {
        *frame = frame.map(|side| 0.8 * side * (i as f32 / 4410.0).min(1.0).powi(3));
    }
    sound
}

/// The loudest click after the first 150 ms, in dB, and its moment in ms.
fn click(sound: &[Frame]) -> (f64, f64) {
    let from = ms(150.0) as usize;
    let found = measure::click(&sound[from..], RATE);
    (found.db, (from + found.frame) as f64 * 1000.0 / f64::from(RATE))
}

fn random(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

/// Noise that is the same each time.
fn noise(i: usize) -> f64 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
}

fn kick(t: f64) -> f64 {
    let body = 0.68 * (-t / 0.036).exp() * (TAU * (50.0 * t + 2.86 * (1.0 - (-t / 0.022).exp()))).sin();
    let tick = 0.25 * (-t / 0.0025).exp() * (TAU * 2200.0 * t).sin();
    (body + tick) * (t / 0.0005).min(1.0)
}

fn hat(t: f64) -> f64 {
    0.2 * noise((t * f64::from(RATE)).round() as usize + 7) * (-t / 0.01).exp()
}

fn snare(t: f64) -> f64 {
    let rattle = 0.3 * noise((t * f64::from(RATE)).round() as usize + 99) * (-t / 0.045).exp();
    (rattle + 0.25 * (TAU * 190.0 * t).sin() * (-t / 0.05).exp()) * (t / 0.0005).min(1.0)
}

/// Adds the drum `hit` at each place, given in seconds.
fn add(sound: &mut [Frame], places: &[f64], hit: impl Fn(f64) -> f64) {
    let rate = f64::from(RATE);
    for &place in places {
        let first = (place * rate).ceil() as usize;
        for (i, frame) in sound.iter_mut().enumerate().skip(first).take(SECOND * 3 / 10) {
            let v = hit((i as f64 / rate - place).max(0.0)) as f32;
            *frame = frame.map(|side| side + v);
        }
    }
}

/// How one note came out: its pitch against `hz` in cents, and its lowest level against `level` in dB. It follows the
/// turn of the note in steps of 5 ms, through windows of 80 ms.
fn follow(sound: &[Frame], hz: f64, level: f64) -> (f64, f64) {
    const WINDOW: usize = 3528;
    const STEP: usize = 220;
    let turn = TAU * hz / f64::from(RATE);
    let (mut last, mut turned, mut steps, mut lowest) = (None, 0.0, 0.0, f64::INFINITY);
    for from in (0..sound.len() - WINDOW).step_by(STEP) {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, frame) in sound[from..from + WINDOW].iter().enumerate() {
            let window = 0.5 - 0.5 * (TAU * i as f64 / WINDOW as f64).cos();
            let (s, c) = (turn * (from + i) as f64).sin_cos();
            re += window * c * f64::from(frame[0]);
            im -= window * s * f64::from(frame[0]);
        }
        lowest = lowest.min(4.0 * re.hypot(im) / WINDOW as f64 / level);
        let phase = im.atan2(re);
        if let Some(before) = last {
            let step: f64 = phase - before;
            turned += step - TAU * (step / TAU).round();
            steps += 1.0;
        }
        last = Some(phase);
    }
    let found = hz + turned / steps / TAU * f64::from(RATE) / STEP as f64;
    (1200.0 * (found / hz).log2(), 2.0 * db(lowest))
}

/// Serious. The target "Clicks" is -80 dB, and rule 51 says that a loop out early joins the laps before the stretching.
/// When Loop out comes 40 to 50 ms before the jump, the deck goes to a natural sound for 10 ms. The jump begins inside
/// these 10 ms, and the natural sound changes its place at once, without the blend of rule 31.
#[test]
fn loop_out_just_before_the_jump_makes_no_click() {
    let sound = low(SECOND * 5);
    let mut bad = Vec::new();
    for tempo in [0.06, -0.06] {
        for early in [30, 40, 42, 44, 46, 48, 52, 80] {
            let beat = |n: f64| ms(2.0 + n * 500.0 / (1.0 + tempo));
            let press = beat(3.0) - ms(f64::from(early));
            let [with, without] = [true, false].map(|key_lock| {
                let script =
                    playing(&sound, Beats::steady(120.0, 0.0, RATE, sound.len() as u64), key_lock, tempo, ms(2500.0))
                        .press(beat(2.0), Press::LoopIn)
                        .press(press, Press::LoopOut);
                click(&record(&script).sound).0
            });
            assert!(without < -80.0, "without key lock: {without:.0} dB");
            if with >= -80.0 {
                bad.push(format!("{early} ms early at {tempo}: {with:.0} dB"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Serious. The target "Clicks", and rule 51: "a blend from the old sound to a new natural one". The old sound is a blend
/// itself while the stretched sound comes in, 60 to 70 ms after a start or after a late Loop out. The deck takes the
/// stretched part of it at full volume from one frame to the next.
#[test]
fn a_loop_press_while_the_stretched_sound_comes_in_makes_no_click() {
    let sound = low(SECOND * 4);
    let mut bad = Vec::new();
    for tempo in [0.08, -0.08] {
        for after in [58.0, 61.0, 63.0, 65.0, 72.0] {
            for exit in [false, true] {
                let [with, without] = [true, false].map(|key_lock| {
                    let start = ms(1000.0);
                    let script = playing(&sound, Beats::default(), key_lock, tempo, ms(1800.0))
                        .press(0, Press::Quantize(false))
                        .press(ms(700.0), Press::LoopIn);
                    let script = if exit {
                        // A late Loop out makes a new stretched sound too. The owner still heard the first lap at Exit.
                        script.press_heard(start, start - ms(20.0), Press::LoopOut).press_heard(
                            start + ms(after),
                            start - ms(1.0),
                            Press::LoopExit,
                        )
                    } else {
                        script
                            .press(start - ms(30.0), Press::Play)
                            .press(start, Press::Play)
                            .press(start + ms(after), Press::LoopOut)
                    };
                    click(&record(&script).sound).0
                });
                assert!(without < -80.0, "without key lock: {without:.0} dB");
                if with >= -80.0 {
                    let name = if exit { "Exit" } else { "Loop out" };
                    bad.push(format!("{name} {after} ms after, at {tempo}: {with:.0} dB"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Serious. Rule 31: "So the first kick of the loop is whole", and the target "Beat": within 1 ms with key lock. Loop out
/// 45 to 64 ms before the jump makes a new natural sound. It has left its line when the first kick of the loop comes, and
/// the blend to the stretched sound lies on that kick.
#[test]
fn the_first_kick_of_a_loop_is_whole_when_loop_out_comes_early() {
    let gap = 60.0 / 128.0;
    let beats: Vec<f64> = (0..9).map(|i| (0.1 + f64::from(i) * gap) * f64::from(RATE)).collect();
    let sound = tracks::kicks(RATE, SECOND * 5, &beats);
    let mut bad = Vec::new();
    for tempo in [0.04, 0.08, -0.08] {
        for early in [30.0, 45.0, 52.0, 56.0, 60.0, 75.0, 100.0] {
            let beat = |n: f64| 2.0 + (0.1 + n * gap) * 1000.0 / (1.0 + tempo);
            let script = playing(&sound, Beats::new(beats.iter().copied()), true, tempo, ms(3500.0))
                .press(ms(beat(3.0)), Press::LoopIn)
                .press(ms(beat(4.0) - early), Press::LoopOut);
            let heard = record(&script).sound;
            // The same kick one lap later is the measure, because nothing happens near it.
            let start = |n: f64| {
                let from = ms(beat(n)) as usize;
                heard[from..from + ms(5.0) as usize].iter().map(|f| f64::from(f[0]).powi(2)).sum::<f64>()
            };
            let level = db(start(4.0) / start(5.0));
            if level < -3.0 {
                bad.push(format!("{early} ms early at {tempo}: the first 5 ms of the kick are {level:.1} dB"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Serious. Rule 48: "Key lock keeps the pitch that the track was recorded with", and the target "Pitch": within 1 cent.
/// A house pattern at 125 BPM with a hat on each 16th. Each hat holds the memory of clean pitches for ten more grains,
/// about 116 ms, and the next one comes after 120 ms. So no new pitch is ever learned: after the bass changes its note,
/// it stays out of tune. At 4% it is off by 69 cents, as if key lock was off. Without the hats it is right.
#[test]
fn a_bass_that_changes_under_16th_hats_stays_in_tune() {
    let mut bad = Vec::new();
    for hats in [false, true] {
        let notes = [55.0, 73.42];
        let mut turned = 0.0;
        let mut sound: Vec<Frame> = (0..SECOND * 6)
            .map(|i| {
                turned += TAU * notes[usize::from(i >= SECOND * 2)] / f64::from(RATE);
                [(0.3 * f64::sin(turned) + 0.12 * f64::sin(2.0 * turned)) as f32; 2]
            })
            .collect();
        if hats {
            add(&mut sound, &(0..50).map(|i| f64::from(i) * 0.12).collect::<Vec<_>>(), hat);
        }
        for tempo in [0.02, 0.04, -0.04, 0.08] {
            let heard = record(&playing(&sound, Beats::default(), true, tempo, ms(5000.0))).sound;
            for (part, hz, level) in [("note", 73.42, 0.3), ("overtone", 146.84, 0.12)] {
                let (cents, lowest) = follow(&heard[SECOND * 3..SECOND * 5], hz, level);
                if hats {
                    if cents.abs() > 1.0 {
                        bad.push(format!("{part} at {tempo}: {cents:.1} cents, level down to {lowest:.1} dB"));
                    }
                } else {
                    assert!(cents.abs() < 1.0, "without hats: {cents:.1} cents at {tempo}");
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Serious. The target "Beat": within 1 ms with key lock. After an attack the machine copies the track at normal speed
/// for two more grains. A kick that comes 15 to 26 ms after another drum keeps its distance to it, so it leaves the beat.
#[test]
fn a_kick_just_after_another_drum_lands_on_the_beat() {
    let mut bad = Vec::new();
    for (name, first) in [("kick", kick as fn(f64) -> f64), ("hat", hat)] {
        for gap in [0.018, 0.022, 0.060] {
            for tempo in [8.0, -8.0] {
                let speed = 1.0 + tempo / 100.0;
                let beats: Vec<f64> = (1..9).map(|i| f64::from(i) * 0.48).collect();
                let mut sound = vec![[0.0; 2]; SECOND * 5];
                add(&mut sound, &beats, kick);
                add(&mut sound, &beats.iter().map(|beat| beat - gap).collect::<Vec<_>>(), first);
                let frames = (4.3 * f64::from(RATE) / speed) as usize;
                let heard = play(stretch_own::make(RATE).as_mut(), &sound, &Ride::steady(0.0, tempo), frames);
                // What a perfect key lock gives: the same two drums at their new moments.
                let mut wanted = vec![[0.0; 2]; frames];
                add(&mut wanted, &beats.iter().map(|beat| beat / speed).collect::<Vec<_>>(), kick);
                add(&mut wanted, &beats.iter().map(|beat| (beat - gap) / speed).collect::<Vec<_>>(), first);
                let off = beats.iter().map(|beat| shift(&heard, &wanted, beat / speed));
                let late = off.filter(|off| off.abs() > 1.0).collect::<Vec<_>>();
                if !late.is_empty() {
                    let worst = late.iter().copied().fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
                    let gap = gap * 1000.0;
                    let count = late.len();
                    bad.push(format!(
                        "kick {gap:.0} ms after a {name}, {tempo}%: {count} of 8 off, worst {worst:.1} ms"
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// How many ms later the 20 ms from `moment` on (in seconds) come in `heard` than in `wanted`: where both look most alike.
fn shift(heard: &[Frame], wanted: &[Frame], moment: f64) -> f64 {
    let from = (moment * f64::from(RATE)) as usize;
    let wanted = &wanted[from..from + ms(20.0) as usize];
    let alike = |lag: i64| {
        let (mut product, mut power) = (0.0, 1e-9);
        for (a, b) in heard[(from as i64 + lag) as usize..].iter().zip(wanted) {
            product += f64::from(a[0]) * f64::from(b[0]);
            power += f64::from(a[0]).powi(2);
        }
        product / f64::sqrt(power)
    };
    let best = (-350..=350).max_by(|&a, &b| alike(a).total_cmp(&alike(b))).unwrap_or(0);
    best as f64 * 1000.0 / f64::from(RATE)
}

/// Medium. `lib.rs` promises "direct playback of attacks". In a snare roll, a hit is found only when the one before is
/// 60 to 90 ms away. The others go through the long window, and their attacks are gone. Compared is the step in the high
/// sounds from the 4 ms before each hit to the 4 ms after it.
#[test]
fn each_hit_of_a_roll_keeps_its_attack() {
    let mut bad = Vec::new();
    for gap in [0.045, 0.060, 0.080, 0.125] {
        for tempo in [4.0, -8.0] {
            let speed = 1.0 + tempo / 100.0;
            let hits: Vec<f64> = (4..(4.0 / gap) as usize).map(|i| i as f64 * gap).collect();
            let after: Vec<f64> = hits.iter().map(|hit| hit / speed).collect();
            let [mut sound, mut wanted] = [(); 2].map(|()| vec![[0.0; 2]; SECOND * 5]);
            add(&mut sound, &hits, snare);
            add(&mut wanted, &after, snare);
            let heard = play(stretch_own::make(RATE).as_mut(), &sound, &Ride::steady(0.0, tempo), SECOND * 5);
            let step = |sound: &[Frame]| {
                let high = |i: usize| f64::from(sound[i][0] - 2.0 * sound[i - 1][0] + sound[i - 2][0]).powi(2);
                let steps = after[1..].iter().map(|hit| {
                    let at = (hit * f64::from(RATE)).ceil() as usize;
                    db((at..at + 176).map(high).sum::<f64>() / (at - 176..at).map(high).sum::<f64>())
                });
                steps.sum::<f64>() / (after.len() - 1) as f64
            };
            let (now, perfect) = (step(&heard), step(&wanted));
            if now < perfect - 3.0 {
                bad.push(format!("a hit each {:.0} ms at {tempo}%: {now:.1} dB, not {perfect:.1} dB", gap * 1000.0));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Medium. The target "Time per block": below 10% of the deadline. The grain is twice as long on a card of 96 kHz and
/// four times on one of 192 kHz, and all of it is made in one block, which is shorter there. Nothing but Play and a
/// tempo. Without key lock, a loop at the same tempo takes 2 to 4%.
#[test]
fn a_fast_card_keeps_the_time_target() {
    // GitHub's machines are shared, so their times mean nothing. The target is for the release build.
    if std::env::var_os("CI").is_some() || cfg!(debug_assertions) {
        return;
    }
    let sound = tracks::low_notes(RATE, SECOND * 2);
    let mut bad = Vec::new();
    for card in [44_100, 48_000, 96_000, 192_000] {
        let script = Script::new(u64::from(card).next_multiple_of(256))
            .press(0, load(RATE, &sound, Beats::default()))
            .press(0, Press::KeyLock(true))
            .press(0, Press::Tempo(0.08))
            .press(0, Press::Play);
        let share = slowest(&|| deck(card), &script, 256, card, 9).share * 100.0;
        if share >= 10.0 {
            bad.push(format!("a card of {card}: {share:.0}%"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ---------------------------------------------------------------------------------------------------------------------
// These pass.

/// Rule 48: the position, the laps and the moments of all presses are the same with key lock and without it, to the last
/// number. And rule 52: the blocks change nothing.
#[test]
fn random_presses_give_the_same_places_with_key_lock_and_the_same_sound_in_any_blocks() {
    let sound = low(SECOND * 5);
    for seed in 1..=60_u64 {
        let script = |key_lock: bool| {
            let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let beats = Beats::steady(140.0, 0.1, RATE, sound.len() as u64);
            let mut script = playing(&sound, beats, key_lock, 0.08, ms(2000.0));
            let mut at = ms(150.0);
            while at < ms(1900.0) {
                at += 1 + random(&mut x) % ms([20.0, 80.0, 200.0][(random(&mut x) % 3) as usize]);
                let heard = at - random(&mut x) % 900;
                let tempo = (random(&mut x) % 33) as f64 / 100.0 - 0.16;
                let press = match random(&mut x) % 20 {
                    0 | 1 => Press::Play,
                    2 => Press::CueDown,
                    3 => Press::CueUp,
                    4 => Press::Quantize(tempo > 0.0),
                    5..=7 => Press::LoopIn,
                    8..=11 => Press::LoopOut,
                    12 | 13 => Press::LoopExit,
                    14..=16 => Press::Tempo(tempo),
                    _ => Press::KeyLock(key_lock && tempo > 0.0),
                };
                script = script.press_heard(at, heard, press);
            }
            script
        };
        let with = record(&script(true));
        for (a, b) in with.blocks.iter().zip(&record(&script(false)).blocks) {
            let (a, b) = (a.status, b.status);
            assert_eq!(
                (a.position, a.speed, a.state),
                (b.position, b.speed, b.state),
                "seed {seed}, frame {}",
                a.frame
            );
            assert_eq!((a.looping, a.mark, a.cue), (b.looping, b.mark, b.cue), "seed {seed}, frame {}", a.frame);
        }
        assert!(with.sound.iter().flatten().all(|side| side.abs() < 4.0), "seed {seed}");
        let other = run(deck(RATE).as_mut(), &script(true), &Blocks::Cycle(vec![1, 127, 512, 33, 64]));
        assert!(with.sound == other.sound, "seed {seed}: the blocks change the sound");
    }
}

/// Rules 24 and 53: a decoder that is too slow and stops now and then makes holes, and no click.
#[test]
fn holes_in_the_decoded_part_make_no_click_with_key_lock() {
    let sound = low(SECOND * 3);
    let mut holes = 0;
    for seed in 1..=60_u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let (writer, track) = Track::new(RATE, Some(sound.len() as u64));
        let writer = RefCell::new(writer);
        let tempo = (random(&mut x) % 33) as f64 / 100.0 - 0.16;
        let script = Script::new(ms(2500.0))
            .press(0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))
            .press(0, Press::KeyLock(true))
            .press(0, Press::Tempo(tempo))
            .press(0, Press::Play)
            .press(ms(700.0) + random(&mut x) % ms(900.0), Press::KeyLock(seed % 2 == 0));
        let (mut speed, mut decoded, mut pushed) = (0.9, ms(300.0) as f64, 0);
        let heard = run_with(deck(RATE).as_mut(), &script, &Blocks::Same(256), &mut |_| {
            if random(&mut x).is_multiple_of(60) {
                speed = [0.0, 0.5, 0.9, 1.5, 4.0][(random(&mut x) % 5) as usize];
            }
            decoded += 256.0 * speed;
            let to = (decoded as usize).min(sound.len());
            writer.borrow_mut().push(&sound[pushed..to]).expect("the track has room");
            pushed = to;
        });
        holes += usize::from(heard.blocks.last().is_some_and(|block| block.status.missing > ms(100.0)));
        let found = measure::click(&heard.sound, RATE);
        assert!(found.db < -75.0, "seed {seed}: {:.0} dB at frame {}", found.db, found.frame);
    }
    assert!(holes > 20, "only {holes} of 60 had a hole");
}
