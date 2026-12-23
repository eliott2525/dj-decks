//! The second attack on slip and hands (rules 81 and 87 to 93 of `engine/SPEC.md`).

use deck_bench::run::{Blocks, Recording, Script, run, run_with};
use deck_core::{Beats, Engine, Frame, Loaded, Press, State, Status, Track, Wheel};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const R: u32 = 48_000;
const MS: u64 = 48;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 ^ (self.0 >> 29)) >> 11 & 0xFFFF_FFFF) as f64 / 4_294_967_296.0
    }

    fn within(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.next()
    }

    fn chance(&mut self, part: f64) -> bool {
        self.next() < part
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[(self.next() * of.len() as f64) as usize]
    }

    /// Milliseconds as frames. Short times come as often as long ones.
    fn wait(&mut self, least: f64, most: f64) -> u64 {
        (self.within(least.ln(), most.ln()).exp() * MS as f64) as u64
    }
}

/// A tone that rises all the time, so that each place sounds different. `low` is where it begins.
fn track(secs: f64, low: f64, beats: Beats) -> Press {
    let mut turn = 0.0;
    let sound: Vec<Frame> = (0..(secs * f64::from(R)) as u64)
        .map(|i| {
            turn += (low + 150.0 * i as f64 / f64::from(R)) / f64::from(R) * TAU;
            [0.4 * turn.sin() as f32, 0.4 * turn.cos() as f32]
        })
        .collect();
    Press::Load(Loaded { track: Track::from_frames(R, &sound), beats: Arc::new(beats) })
}

fn steady(secs: f64) -> Beats {
    Beats::steady(120.0, 0.0, R, (secs * f64::from(R)) as u64)
}

fn play(script: &Script, blocks: &Blocks, lock: bool) -> Recording {
    let mut deck = if lock { Engine::with_key_lock(R, Some(stretch_own::make)) } else { Engine::new(R) };
    run(&mut deck, script, blocks)
}

fn sorted(mut script: Script) -> Script {
    script.presses.sort_by_key(|press| press.at);
    script.hands.sort_by_key(|hand| hand.at);
    script
}

fn for_seeds(seeds: u64, test: impl Fn(u64) -> Result<(), String> + Sync) {
    let next = AtomicU64::new(0);
    let work = || {
        let mut bad = Vec::new();
        loop {
            let seed = next.fetch_add(1, Ordering::Relaxed);
            if seed >= seeds {
                return bad;
            }
            if let Err(what) = test(seed) {
                bad.push((seed, what));
            }
        }
    };
    let mut bad: Vec<_> = std::thread::scope(|scope| {
        let threads = [(); 4].map(|()| scope.spawn(work));
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    bad.sort();
    let text: Vec<_> = bad.iter().map(|(seed, what)| format!("seed {seed}: {what}")).collect();
    assert!(bad.is_empty(), "{} bad takes\n{}", bad.len(), text.join("\n"));
}

/// Many hands, so quick that the sounds of three can be there at once, with everything that can happen to them.
fn quick_hands(seed: u64) -> (Script, bool) {
    let mut dice = Dice(seed.wrapping_mul(15_485_863) + 21);
    let secs = dice.one(&[2.0, 1.2, 6.0]);
    let (lock, cards) = (seed.is_multiple_of(5), dice.chance(0.15));
    let mut script = Script::new(0)
        .on_wheel(dice.one(&[Wheel::TRACKPAD, Wheel::JOG]))
        .press(0, track(secs, 200.0, steady(secs)))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Tempo(dice.one(&[0.0, 0.05, -0.1])))
        .press(0, Press::Play)
        .press(400, Press::Slip(true));
    let (mut at, mut touch, end) = (4_000, 0, 4_000 + dice.wait(100.0, 600.0));
    while at < end {
        // A hand.
        touch += 1;
        let (long, speed) = (dice.wait(0.05, 40.0), dice.within(-8.0, 8.0));
        let mut n = 0;
        while n < long {
            script = script.hand(at + n, touch, speed * n as f64 / f64::from(R));
            n += dice.one(&[48, 200, 384]);
        }
        if !dice.chance(0.05) {
            script = script.release(at + long, touch, speed * long as f64 / f64::from(R));
        }
        at += long + if dice.chance(0.2) { 0 } else { dice.wait(0.03, 12.0) };
        // Something else.
        if dice.chance(0.45) {
            let when = at.saturating_sub(dice.wait(0.03, 6.0));
            let press = match (dice.next() * 12.0) as u32 {
                0..=2 => Press::Play,
                3 => Press::CueDown,
                4 => Press::CueUp,
                5 => Press::LoopBeats(dice.one(&[0.03125, 0.0625, 0.25])),
                6 => Press::LoopExit,
                7 => Press::Jump(dice.one(&[-1.0, 0.25, 1.0])),
                8 => track(secs, 900.0, steady(secs)),
                9 => Press::KeyLock(dice.chance(0.5)),
                10 => Press::Tempo(dice.within(-0.16, 0.16)),
                _ => Press::Slip(dice.chance(0.8)),
            };
            script = script.press(when, press);
            if dice.chance(0.3) {
                script = script.press(when + dice.wait(0.03, 4.0), Press::Play);
            }
        }
        if cards && dice.chance(0.2) {
            script = script.rate(at, dice.one(&[44_100, 48_000, 96_000]));
        }
    }
    script.frames = at + 6_000;
    script.rates.sort_unstable();
    (sorted(script), lock)
}

/// Rule 91: each block size gives the same sound, also when the sizes change from one block to the next.
#[test]
fn quick_hands_sound_the_same_in_all_blocks() {
    for_seeds(50, |seed| {
        let (script, lock) = quick_hands(seed);
        let one = play(&script, &Blocks::Same(64), lock);
        let blocks =
            [Blocks::Same(1), Blocks::Same(127), Blocks::Same(4_096), Blocks::Cycle(vec![1, 700, 3, 0, 48, 255, 257])];
        let other = &blocks[seed as usize % 4];
        let two = play(&script, other, lock);
        match (0..one.sound.len()).find(|&i| one.sound[i].map(f32::to_bits) != two.sound[i].map(f32::to_bits)) {
            Some(i) => Err(format!("{other:?} sound different from {i} on: {:?} {:?}", one.sound[i], two.sound[i])),
            None => Ok(()),
        }
    });
}

/// Kicks on every beat of 120 a minute: a low tone that falls in 60 ms.
fn kicks(secs: u64) -> Press {
    let sound: Vec<Frame> = (0..secs * u64::from(R))
        .map(|i| {
            let t = (i % 24_000) as f64 / f64::from(R);
            let x = 0.8 * (-t / 0.02).exp() * (t * 90.0 * TAU).sin();
            [x as f32; 2]
        })
        .collect();
    Press::Load(Loaded { track: Track::from_frames(R, &sound), beats: Arc::new(steady(secs as f64)) })
}

struct Take {
    /// What both decks get.
    common: Script,
    /// What only the one in slip gets.
    actions: Script,
    over: u64,
}

impl Take {
    fn all(&self) -> Script {
        let mut all = self.common.clone();
        all.presses.extend(self.actions.presses.iter().cloned());
        all.hands.extend(self.actions.hands.iter().copied());
        sorted(all)
    }
}

fn any_list(dice: &mut Dice) -> Beats {
    let gap = dice.one(&[24_000.0, 24_000.0, 17_123.4, 31_000.0]);
    let (first, wild) = (dice.within(0.0, gap), dice.one(&[0.0, 0.0, 900.0]));
    match (dice.next() * 8.0) as u32 {
        0 => Beats::new(std::iter::empty::<f64>()),
        _ => Beats::new((0..100).map(|i| first + f64::from(i) * gap + dice.within(-wild, wild))),
    }
}

/// Loops, pauses and hands inside each other, and the times between them.
fn take(seed: u64, load: Press, new_lists: bool) -> Take {
    let mut dice = Dice(seed.wrapping_mul(32_452_843) + 9);
    let mut common = Script::new(0)
        .on_wheel(dice.one(&[Wheel::TRACKPAD, Wheel::JOG]))
        .press(0, load)
        .press(0, Press::KeyLock(true))
        .press(0, Press::Tempo(dice.one(&[0.0, 0.04, -0.08, 0.16])))
        .press(0, Press::Play)
        .press(1_000, Press::Jump(16.0))
        .press(9_000, Press::Slip(true));
    if new_lists && dice.chance(0.3) {
        common = common.press(5_000, Press::LoopBeats(dice.one(&[0.5, 1.0, 2.0])));
    }
    let old_loop = common.presses.iter().any(|p| matches!(p.press, Press::LoopBeats(_)));
    let mut actions = Script::new(0);
    let (mut looping, mut paused, mut hand) = (false, false, false);
    let (mut at, mut touch) = (14_000, 0);
    let steps = 2 + (dice.next() * 12.0) as u32;
    for step in 0.. {
        let closing = step >= steps;
        if closing && !looping && !paused && !hand {
            break;
        }
        match (dice.next() * 3.0) as u32 {
            0 if looping && (closing || dice.chance(0.4)) => {
                actions = actions.press(at, Press::LoopExit);
                looping = false;
            }
            0 if looping => {
                let new = [Press::LoopHalve, Press::LoopDouble, Press::LoopBeats(1.0)];
                actions = actions.press(at, new[(dice.next() * 3.0) as usize].clone());
            }
            0 if !closing && !paused && !old_loop => {
                actions = actions.press(at, Press::LoopBeats(dice.one(&[0.0625, 0.25, 0.5, 1.0, 4.0])));
                looping = true;
            }
            1 if paused || !closing => {
                actions = actions.press(at, Press::Play);
                paused = !paused;
            }
            2 if hand => hand = false,
            2 if !closing => {
                hand = true;
                touch += 1;
            }
            _ => {}
        }
        let next = at + dice.wait(1.0, 700.0);
        if hand && !actions.hands.iter().any(|h| h.touch == touch) {
            // The whole hand at once: it stays until `gone`, whatever else is pressed.
            let (wide, swing) = (dice.within(0.0, 0.3), dice.within(1.0, 4.0));
            let place = |n: u64| wide * (1.0 - (n as f64 / f64::from(R) * swing * TAU).cos()) / 2.0;
            let long = dice.wait(1.0, 500.0);
            for n in (0..long).step_by(300) {
                actions = actions.hand(at + n, touch, place(n));
            }
            actions = actions.release(at + long, touch, place(long));
            hand = false;
        }
        // Under a hand the loop buttons do nothing.
        let free = actions.hands.last().map_or(0, |h| h.at);
        at = next.max(free + 1);
        if new_lists {
            for _ in 0..(dice.next() * 3.0) as u32 {
                let when = at.saturating_sub(dice.wait(0.05, 300.0)).max(9_100);
                common = common.press(when, Press::Beats(Arc::new(any_list(&mut dice))));
            }
            if !old_loop && next > free + 200 && dice.chance(0.4) {
                common = common.press(at - 90, Press::Jump(dice.one(&[1.0, -1.0, 4.0, 0.5])));
                at += 10;
            }
        }
    }
    common.frames = at + 72_000;
    actions.frames = common.frames;
    Take { common: sorted(common), actions, over: at }
}

fn at(played: &Recording, frame: u64) -> Status {
    let i = played.blocks.partition_point(|block| block.from + block.frames as u64 <= frame);
    played.blocks[i.min(played.blocks.len() - 1)].status
}

/// Rules 23a, 87 and 89: new lists of beats in the middle of the actions of slip. The deck still ends where it would be, and
/// so does each jump of the ghost.
#[test]
fn new_beats_in_the_actions_of_slip_lose_no_place() {
    for_seeds(30, |seed| {
        let take = take(seed, track(50.0, 60.0, steady(50.0)), true);
        let slip = play(&take.all(), &Blocks::Same(64), false);
        let plain = play(&take.common, &Blocks::Same(64), false);
        for (a, b) in slip.blocks.iter().zip(&plain.blocks) {
            let n = a.from + a.frames as u64;
            let off = a.status.ghost.unwrap_or(a.status.position) - b.status.position;
            let off = b.status.looping.map_or(off, |on| off - (off / on.length).round() * on.length);
            if (a.status.ghost.is_some() || n > take.over + 1_500) && off.abs() > 1.01 {
                return Err(format!("{off:.2} off at {n}, over at {}: {:?} {:?}", take.over, a.status, b.status));
            }
        }
        Ok(())
    });
}

/// Rules 23a and 91: the same beats again, at any moment, change nothing.
#[test]
fn the_same_beats_again_change_nothing() {
    for_seeds(30, |seed| {
        let list = steady(50.0);
        let take = take(seed, track(50.0, 60.0, list.clone()), false);
        let lock = seed.is_multiple_of(2);
        let without = play(&take.all(), &Blocks::Same(64), lock);
        let mut script = take.all();
        let mut dice = Dice(seed + 5);
        for _ in 0..30 {
            let when = 9_100 + (dice.next() * (take.over + 9_000) as f64) as u64;
            script = script.press(when, Press::Beats(Arc::new(list.clone())));
        }
        let with = play(&sorted(script), &Blocks::Same(64), lock);
        match (0..with.sound.len()).find(|&i| with.sound[i].map(f32::to_bits) != without.sound[i].map(f32::to_bits)) {
            Some(i) => Err(format!("another sound from {i} on, lock {lock}")),
            None => Ok(()),
        }
    });
}

/// Rules 72 and 90: from 5 ms after each return on (10 ms, when it waits for another blend), one hears only the deck where it
/// would be: no kick twice, no hole and nothing of the old place.
#[test]
fn after_each_return_there_is_only_one_sound() {
    for_seeds(30, |seed| {
        let take = take(seed, kicks(50), false);
        let slip = play(&take.all(), &Blocks::Same(16), false);
        let plain = play(&take.common, &Blocks::Same(16), false);
        let mut since = 0;
        for a in &slip.blocks {
            let s = a.status;
            if s.ghost.is_some() || s.hand || s.state != State::Playing {
                since = a.from + a.frames as u64;
            }
            // 10 ms, and the 2 ms of a start.
            if a.from < since + 600 || a.from < 12_000 {
                continue;
            }
            for i in a.from as usize..(a.from as usize + a.frames).min(slip.sound.len()) {
                let off = (slip.sound[i][0] - plain.sound[i][0]).abs();
                if off > 0.005 {
                    return Err(format!(
                        "{off:.3} off at {i}, {} after the return, over at {}",
                        i as u64 - since,
                        take.over
                    ));
                }
            }
        }
        Ok(())
    });
}

/// The loudest place of each kick, and how loud, from the sound of a deck that plays kicks.
fn louds(sound: &[Frame], from: usize, until: usize) -> (usize, f64) {
    let level = |i: usize| (0..240).map(|k| f64::from(sound[i + k][0]).powi(2)).sum::<f64>();
    let mut best = (from, 0.0);
    for i in (from..until.min(sound.len() - 240)).step_by(12) {
        let l = level(i);
        if l > best.1 {
            best = (i, l);
        }
    }
    (best.0, 10.0 * (best.1 / 240.0).max(1e-12).log10())
}

/// Rules 82 and 90, with key lock: after a return each kick comes once, whole and in time.
#[test]
fn with_key_lock_each_kick_after_a_return_comes_once() {
    for_seeds(30, |seed| {
        let take = take(seed, kicks(50), false);
        let slip = play(&take.all(), &Blocks::Same(512), true);
        let plain = play(&take.common, &Blocks::Same(512), true);
        let ratio = 1.0 + at(&plain, take.over).tempo;
        let mut bad = String::new();
        // The kicks of the plain deck, by its place.
        let first = (at(&plain, take.over).position / 24_000.0).floor() * 24_000.0;
        let ahead = (first - at(&plain, take.over).position) / ratio;
        for k in 0..3 {
            let kick = take.over as f64 + ahead + 24_000.0 * f64::from(k) / ratio;
            if kick < take.over as f64 + 480.0 {
                continue;
            }
            let near = (kick as usize - 1_400).max(take.over as usize + 480)..kick as usize + 2_400;
            let [a, b] = [&slip, &plain].map(|played| louds(&played.sound, near.start, near.end));
            let late = (a.0 as f64 - b.0 as f64) / 48.0;
            if late.abs() > 5.0 || (a.1 - b.1).abs() > 3.0 {
                bad += &format!(
                    "kick {k}, {:.0} ms after the return: {late:.1} ms late, {:.1} dB louder; ",
                    (kick - take.over as f64) / 48.0,
                    a.1 - b.1
                );
            }
            // Between this kick and the next one it is quiet.
            let quiet = kick as usize + 7_000..(kick + 24_000.0 / ratio) as usize - 3_000;
            let extra = louds(&slip.sound, quiet.start, quiet.end);
            if extra.1 > b.1 - 25.0 {
                bad += &format!(
                    "another one {:.1} dB below it, at {} after the return; ",
                    b.1 - extra.1,
                    extra.0 as i64 - take.over as i64
                );
            }
        }
        if bad.is_empty() { Ok(()) } else { Err(format!("over at {}, tempo {:.2}: {bad}", take.over, ratio - 1.0)) }
    });
}

/// Rules 64, 81 and 91: quick hands near the place where the decoder is. The old sounds fall the same in all blocks, and
/// nothing is louder than the sounds that can be there.
#[test]
fn quick_hands_at_the_edge_of_the_decoder() {
    for_seeds(50, |seed| {
        let (script, lock) = quick_hands(seed);
        let mut dice = Dice(seed + 99);
        let Press::Load(whole) = script.presses[0].press.clone() else { unreachable!() };
        let sound: Vec<Frame> =
            (0..R as usize * 3).map(|i| [0.4 * (i as f64 * 200.0 / f64::from(R) * TAU).sin() as f32; 2]).collect();
        // How far the decoder is at each 4,096 output frames. It stands still at times.
        let mut far = 0;
        let steps: Vec<usize> = (0..20)
            .map(|_| {
                far += dice.one(&[0, 0, 1, 1, 2]);
                far.min(sound.len() / deck_core::CHUNK)
            })
            .collect();
        let play = |block: usize| {
            let (mut writer, track) = Track::new(R, Some(sound.len() as u64));
            let mut script = script.clone();
            // Without other tracks and other cards.
            script.rates.clear();
            script.presses.retain(|p| !matches!(p.press, Press::Load(_)));
            script = script.press(0, Press::Load(Loaded { track, beats: whole.beats.clone() }));
            script.presses.rotate_right(1);
            let mut done = 0;
            let mut deck = if lock { Engine::with_key_lock(R, Some(stretch_own::make)) } else { Engine::new(R) };
            run_with(&mut deck, &script, &Blocks::Same(block), &mut |frame| {
                let to = steps[(frame / 4_096) as usize % 20].max(done);
                for chunk in done..to {
                    writer.push(&sound[chunk * deck_core::CHUNK..(chunk + 1) * deck_core::CHUNK]).unwrap();
                }
                done = to;
            })
        };
        let one = play(64);
        for block in [1, 512, 4_096] {
            let two = play(block);
            if let Some(i) = (0..one.sound.len()).find(|&i| (one.sound[i][0] - two.sound[i][0]).abs() > 1e-6) {
                return Err(format!("blocks of {block}: {:?} and not {:?} at {i}", two.sound[i], one.sound[i]));
            }
        }
        match one.sound.iter().position(|f| !f[0].is_finite() || f[0].abs() > 1.3) {
            Some(i) => Err(format!("{:?} at {i}", one.sound[i])),
            None => Ok(()),
        }
    });
}
