//! An attack on slip (rules 87 to 93 of `engine/SPEC.md`).

use deck_bench::run::{Blocks, Recording, Script, run};
use deck_core::{Beats, Engine, Frame, Loaded, Press, State, Status, Track, Wheel};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const R: u32 = 48_000;
const MS: u64 = 48;
const BEAT: u64 = 24_000;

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

/// 50 Hz on both sides, a quarter turn apart.
fn track(secs: u64, beats: Beats) -> Press {
    let sound: Vec<Frame> = (0..secs * u64::from(R))
        .map(|i| {
            let x = i as f64 * 50.0 * TAU / f64::from(R);
            [0.5 * x.sin() as f32, 0.5 * x.cos() as f32]
        })
        .collect();
    Press::Load(Loaded { track: Track::from_frames(R, &sound), beats: Arc::new(beats) })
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

fn both(a: &Script, b: &Script) -> Script {
    let mut all = a.clone();
    all.presses.extend(b.presses.iter().cloned());
    all.hands.extend(b.hands.iter().copied());
    sorted(all)
}

struct Take {
    common: Script,
    actions: Script,
    over: u64,
}

/// What moves both decks, and what only the one in slip gets.
fn take(seed: u64, loops_before: bool) -> Take {
    let mut dice = Dice(seed.wrapping_mul(7_919) + 17);
    let wheel = dice.one(&[Wheel::TRACKPAD, Wheel::JOG]);
    let beats = if dice.chance(0.5) {
        Beats::steady(120.0, 0.0, R, 60 * u64::from(R))
    } else {
        Beats::new((0..118).map(|i| i as f64 * BEAT as f64 + if i % 3 == 1 { 700.3 } else { 0.0 }))
    };
    let mut common = Script::new(0)
        .press(0, track(60, beats))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Play)
        .press(1_000, Press::Jump(32.0));
    if loops_before {
        common = common.press(5_000, Press::LoopBeats(dice.one(&[0.5, 1.0, 2.0])));
    }
    common = common.press(9_000, Press::Slip(true));

    let mut actions = Script::new(0);
    let (mut looping, mut paused, mut hand) = (false, false, None);
    let mut touch = 0;
    let mut at = 14_000;
    // The times at which the track may jump: no hand is on.
    let mut free = Vec::new();
    let (mut gone, mut speed) = (0.0, 0.0);
    let steps = 3 + (dice.next() * 14.0) as usize;
    for step in 0.. {
        let closing = step >= steps;
        if closing && !looping && !paused && hand.is_none() {
            break;
        }
        match (dice.next() * 3.0) as u32 {
            0 if !loops_before => {
                if !looping && !closing && !paused {
                    actions = actions.press(at, Press::LoopBeats(dice.one(&[0.0625, 0.25, 0.5, 1.0, 2.0, 4.0])));
                    looping = true;
                } else if looping && (closing || dice.chance(0.5)) {
                    actions = actions.press(at, Press::LoopExit);
                    looping = false;
                } else if looping {
                    let press = [Press::LoopHalve, Press::LoopDouble, Press::LoopBeats(1.0)];
                    actions = actions.press(at, press[(dice.next() * 3.0) as usize].clone());
                }
            }
            1 if paused || !closing => {
                actions = actions.press(at, Press::Play);
                paused = !paused;
            }
            2 => match hand {
                Some(touch) => {
                    actions = actions.release(at, touch, gone);
                    hand = None;
                }
                None if !closing => {
                    touch += 1;
                    hand = Some(touch);
                    gone = 0.0;
                    speed = if dice.chance(0.3) { 0.0 } else { dice.within(-6.0, 6.0) };
                    actions = actions.hand(at, touch, 0.0);
                }
                None => {}
            },
            _ => {}
        }
        let next = at + dice.wait(0.5, 500.0).max(1);
        match hand {
            Some(touch) => {
                let mut n = at;
                loop {
                    n += dice.wait(0.3 * wheel.gap, wheel.gap).max(1);
                    if n >= next {
                        break;
                    }
                    if dice.chance(0.1) {
                        speed = dice.within(-6.0, 6.0);
                    }
                    gone += speed * 0.6 * wheel.gap / 1_000.0;
                    actions = actions.hand(n, touch, gone);
                }
            }
            None if next > at + 200 => free.push((at + 100, next - 50)),
            None => {}
        }
        at = next;
    }
    let over = at;
    let end = over + 48_000;
    // The tempo, the two nudges and the jumps.
    let mut n = 0;
    loop {
        n += dice.wait(5.0, 900.0);
        if n > end - 10_000 {
            break;
        }
        match (dice.next() * 4.0) as u32 {
            0 | 1 => common = common.press(n, Press::Tempo((dice.within(-0.16, 0.16) * 1e3).round() / 1e3)),
            2 => common = common.press(n, Press::Bend(dice.one(&[0.0, 0.02, -0.04]))),
            _ => {}
        }
    }
    if dice.chance(0.6) {
        let (from, fast) = (dice.wait(300.0, 2_000.0), dice.within(-0.3, 0.3));
        for i in 0..60 {
            common = common.nudge(from + i * 384, fast * (i * 384) as f64 / f64::from(R));
        }
    }
    if !loops_before {
        for &(from, to) in free.iter().filter(|(from, _)| *from > 12_000) {
            if dice.chance(0.4) {
                let when = from + (dice.next() * (to - from) as f64) as u64;
                common = common.press(when, Press::Jump(dice.one(&[1.0, -1.0, 4.0, -4.0, 0.5, 8.0])));
            }
        }
    }
    common.frames = end;
    actions.frames = end;
    Take { common: sorted(common).on_wheel(wheel), actions: sorted(actions), over }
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

fn at(played: &Recording, frame: u64) -> &Status {
    let i = played.blocks.partition_point(|block| block.from + block.frames as u64 <= frame);
    &played.blocks[i.min(played.blocks.len() - 1)].status
}

fn is_it_where_it_would_be(seed: u64, loops_before: bool) -> Result<(), String> {
    let take = take(seed, loops_before);
    let script = both(&take.common, &take.actions);
    let cut = Blocks::Same(64);
    let lock = seed.is_multiple_of(3);
    let slip = play(&script, &cut, lock);
    let other = [Blocks::Same(127), Blocks::Same(512), Blocks::Same(4_096), Blocks::Cycle(vec![1, 700, 3])];
    let again = play(&script, &other[seed as usize % 4], lock);
    if let Some(i) = (0..slip.sound.len()).find(|&i| slip.sound[i] != again.sound[i]) {
        return Err(format!("blocks: another sound from frame {i} on"));
    }
    let plain = play(&take.common, &cut, lock);
    for (a, b) in slip.blocks.iter().zip(&plain.blocks) {
        let n = a.from + a.frames as u64;
        if let Some(ghost) = a.status.ghost {
            let off = ghost - b.status.position;
            if off.abs() > 1.01 && n > take.over.min(14_400) {
                return Err(format!("the ghost is {off:.2} frames off at {n} (over at {})", take.over));
            }
        }
        if n > take.over + 1_500 {
            let off = a.status.position - b.status.position;
            if off.abs() > 1.01 || a.status.hand || a.status.ghost.is_some() || a.status.state != State::Playing {
                return Err(format!("{off:.2} frames off at {n}, over at {}, {:?}", take.over, a.status));
            }
        }
    }
    if !lock {
        for i in take.over as usize + 1_500..slip.sound.len() {
            let off = (slip.sound[i][0] - plain.sound[i][0]).abs();
            if off > 0.01 {
                return Err(format!("the sound is {off} off at {i}, over at {}", take.over));
            }
        }
    }
    Ok(())
}

/// Rules 87 to 91: loops, hands and pauses inside each other, in any order, end where the deck would be without them.
#[test]
fn any_mix_of_actions_ends_where_the_deck_would_be() {
    for_seeds(24, |seed| is_it_where_it_would_be(seed, false));
}

/// Rule 89: the same in a loop that was on before slip.
#[test]
fn any_mix_in_a_loop_from_before_ends_where_the_deck_would_be() {
    for_seeds(24, |seed| is_it_where_it_would_be(seed, true));
}

/// Everything a caller can send, in any order, also numbers that make no sense, near both ends of a short track.
fn chaos(seed: u64) -> (Script, u64) {
    let mut dice = Dice(seed.wrapping_mul(104_729) + 5);
    let short = 2 + (dice.next() * 6.0) as u64;
    let beats = |dice: &mut Dice| match (dice.next() * 4.0) as u32 {
        0 => Beats::new(std::iter::empty::<f64>()),
        1 => Beats::steady(174.0, 0.013, R, short * u64::from(R)),
        _ => Beats::steady(120.0, 0.0, R, short * u64::from(R)),
    };
    let first = beats(&mut dice);
    let mut script = Script::new(0).press(0, track(short, first)).press(100, Press::Slip(true)).press(200, Press::Play);
    let mad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, 1e-300, -0.0, 0.0];
    let (mut at, mut touch, mut on, mut gone) = (300, 0, false, 0.0);
    for _ in 0..120 {
        at += dice.wait(0.05, 250.0);
        let crazy = dice.chance(0.05);
        let press = match (dice.next() * 22.0) as u32 {
            0..=2 => Press::Play,
            3 => Press::CueDown,
            4 => Press::CueUp,
            5 => Press::Slip(dice.chance(0.75)),
            6 => Press::LoopBeats(if crazy { dice.one(&mad) } else { dice.one(&[0.03125, 0.25, 1.0, 4.0, 64.0]) }),
            7 => Press::LoopHalve,
            8 => Press::LoopDouble,
            9 | 10 => Press::LoopExit,
            11 => Press::Jump(if crazy { dice.one(&mad) } else { dice.one(&[-64.0, -4.0, -1.0, 0.03125, 1.0, 8.0]) }),
            12 => Press::Tempo(if crazy { dice.one(&mad) } else { dice.within(-0.16, 0.16) }),
            13 => Press::Bend(if crazy { dice.one(&mad) } else { dice.within(-0.16, 0.16) }),
            14 if dice.chance(0.5) => Press::LoopIn,
            14 => Press::LoopOut,
            15 => Press::Quantize(dice.chance(0.5)),
            16 if dice.chance(0.2) => track(short, beats(&mut dice)),
            16 => Press::KeyLock(dice.chance(0.5)),
            17 => {
                script = script.nudge(at, if crazy { dice.one(&mad) } else { dice.within(-2.0, 2.0) });
                continue;
            }
            _ => {
                if !on {
                    touch += 1;
                    gone = 0.0;
                }
                on = !on || dice.chance(0.5);
                for i in 0..if on { 8 } else { 1 } {
                    gone += dice.within(-0.08, 0.08);
                    let told = if crazy { dice.one(&mad) } else { gone };
                    script = if on { script.hand(at + i * 384, touch, told) } else { script.release(at, touch, told) };
                }
                at += if on { 8 * 384 } else { 0 };
                continue;
            }
        };
        let heard = match (dice.next() * 6.0) as u32 {
            0 => at.saturating_sub(dice.wait(1.0, 3_000.0)),
            1 if crazy => u64::MAX,
            _ => at.saturating_sub(600),
        };
        script = script.press_heard(at, heard, press);
        if dice.chance(0.03) {
            script = script.rate(at + 7, dice.one(&[44_100, 48_000, 96_000, 8_000, 192_000]));
        }
    }
    // Let go of everything.
    at += 5_000;
    script = script.release(at, touch, gone).press(at + 9_600, Press::LoopExit);
    script.frames = at + 200_000;
    (sorted(script), at + 9_600)
}

/// Rules 87 to 93: whatever comes, all block sizes give the same sound, no number breaks the deck, and a ghost is only there
/// while slip is on and one of its actions lasts.
#[test]
fn nothing_breaks_slip() {
    for_seeds(24, |seed| {
        let (script, over) = chaos(seed);
        let lock = seed.is_multiple_of(4);
        let one = play(&script, &Blocks::Same(64), lock);
        let other = [Blocks::Same(1), Blocks::Same(127), Blocks::Same(512), Blocks::Same(4_096)];
        let two = play(&script, &other[seed as usize % 4], lock);
        if let Some(i) =
            (0..one.sound.len()).find(|&i| one.sound[i].map(f32::to_bits) != two.sound[i].map(f32::to_bits))
        {
            return Err(format!(
                "another sound from {i} on with {:?}: {:?} {:?}",
                other[seed as usize % 4],
                one.sound[i],
                two.sound[i]
            ));
        }
        if let Some(i) = one.sound.iter().position(|f| !f.iter().all(|x| x.is_finite() && x.abs() < 1.5)) {
            return Err(format!("{:?} at {i}", one.sound[i]));
        }
        for block in &one.blocks {
            let s = block.status;
            let end = block.from + block.frames as u64;
            let why = if !s.position.is_finite() || s.ghost.is_some_and(|g| !g.is_finite()) {
                "no number"
            } else if s.ghost.is_some() && !s.slip {
                "a ghost without slip"
            } else if s.ghost.is_some() && s.state == State::Playing && !s.hand && s.looping.is_none() {
                "a ghost without an action"
            } else if end > over + 64 && s.ghost.is_some() && s.state != State::Paused {
                "a ghost that stays"
            } else {
                continue;
            };
            return Err(format!("{why} at {end}: {s:?}"));
        }
        Ok(())
    });
}

/// Rules 87 to 93 with rule 26: another sound card in the middle of the actions moves nothing for good.
#[test]
fn another_card_in_the_middle_of_an_action_moves_nothing() {
    for_seeds(24, |seed| {
        let mut take = take(seed, seed.is_multiple_of(2));
        let mut dice = Dice(seed + 77);
        for _ in 0..1 + (dice.next() * 3.0) as u32 {
            let when = 12_000 + (dice.next() * (take.over - 12_000) as f64) as u64;
            // In the first 2 ms of a start, a new card costs up to those 2 ms.
            if !take.actions.presses.iter().any(|p| matches!(p.press, Press::Play) && p.at <= when && when < p.at + 200)
            {
                take.common.rates.push((when, dice.one(&[44_100, 48_000, 96_000])));
            }
        }
        take.common.rates.sort_unstable();
        let slip = play(&both(&take.common, &take.actions), &Blocks::Same(64), false);
        let plain = play(&take.common, &Blocks::Same(64), false);
        for (a, b) in slip.blocks.iter().zip(&plain.blocks) {
            let n = a.from + a.frames as u64;
            let off = a.status.ghost.unwrap_or(a.status.position) - b.status.position;
            // At the frame where a lap begins, one of the two can be a frame earlier.
            let off = b.status.looping.map_or(off, |on| off - (off / on.length).round() * on.length);
            if (n > take.over + 4_000 || a.status.ghost.is_some()) && off.abs() > 2.51 {
                return Err(format!("{:.2} off at {n}, over at {}, cards {:?}", off, take.over, take.common.rates));
            }
        }
        Ok(())
    });
}

/// The loudest thing above 5 kHz, in dB. Nothing in the track is above 600 Hz.
fn click(sound: &[Frame], from: usize) -> (f64, usize) {
    const HALF: usize = 200;
    let fir: Vec<f64> = (0..=2 * HALF)
        .map(|i| {
            let x = i as f64 - HALF as f64;
            let part = i as f64 / (2 * HALF) as f64 * TAU;
            let window = 0.35875 - 0.48829 * part.cos() + 0.14128 * (2.0 * part).cos() - 0.01168 * (3.0 * part).cos();
            let edge = 5_000.0 / f64::from(R) * TAU;
            let low = if x == 0.0 { edge / (TAU / 2.0) } else { (edge * x).sin() / (TAU / 2.0 * x) };
            window * (if x == 0.0 { 1.0 - low } else { -low })
        })
        .collect();
    let mut worst = (0.0, 0);
    for at in from.max(HALF)..sound.len() - HALF {
        let sum: f64 = fir.iter().zip(&sound[at - HALF..]).map(|(f, x)| f * f64::from(x[0])).sum();
        if sum.abs() > worst.0 {
            worst = (sum.abs(), at);
        }
    }
    (20.0 * worst.0.max(1e-9).log10(), worst.1)
}

/// One to three actions inside each other, with a hand that moves without corners.
fn smooth(seed: u64, slip: bool) -> (Script, String) {
    let mut dice = Dice(seed.wrapping_mul(611_953) + 11);
    let wheel = dice.one(&[Wheel::TRACKPAD, Wheel::JOG]);
    let tempo = dice.one(&[0.0, 0.08, -0.13]);
    let mut script = Script::new(0)
        .press(0, track(20, Beats::steady(120.0, 0.0, R, 20 * u64::from(R))))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Play)
        .press(1_000, Press::Jump(8.0))
        .press(9_000, Press::Slip(slip))
        .on_wheel(wheel);
    let start = 14_000 + (dice.next() * 960.0) as u64;
    let mut at = start;
    let kind = (dice.next() * 6.0) as u32;
    let size = dice.one(&[0.03125, 0.0625, 0.25, 1.0]);
    let (with_loop, with_pause, with_hand) = (matches!(kind, 0 | 3 | 5), matches!(kind, 1 | 4), kind >= 2 && kind != 1);
    let mut said = format!("tempo {tempo} from {start}");
    if with_loop {
        script = script.press(at, Press::LoopBeats(size));
        said += &format!(", loop {size}");
        at += dice.wait(1.0, 300.0);
    }
    if with_pause {
        script = script.press(at, Press::Play);
        said += &format!(", pause at {at}");
        at += dice.wait(1.0, 300.0);
    }
    if with_hand {
        let long = dice.wait(1.0, 600.0);
        let (wide, swing) = (dice.within(0.0, 0.25), dice.within(1.0, 4.0));
        let step = (wheel.gap * f64::from(R) / 1_000.0 * 0.5) as u64;
        let place = |n: u64| wide * (1.0 - (n as f64 / f64::from(R) * swing * TAU).cos()) / 2.0;
        for n in (0..long).step_by(step as usize) {
            script = script.hand(at + n, 1, place(n));
        }
        script = script.release(at + long, 1, place(long));
        said += &format!(", hand {at} to {}, {wide:.3} s wide, {swing:.1} a second, step {step}", at + long);
        at += long;
    }
    if with_pause {
        at += dice.wait(1.0, 300.0);
        script = script.press(at, Press::Play);
        said += &format!(", play at {at}");
    }
    if with_loop {
        at += dice.wait(1.0, 300.0);
        script = script.press(at, Press::LoopExit);
        said += &format!(", exit at {at}");
    }
    script.frames = at + 6_000;
    (script, said)
}

/// Rules 72, 90 and 91: no return clicks more than the same buttons with slip off.
#[test]
fn no_return_clicks() {
    for_seeds(60, |seed| {
        let lock = seed.is_multiple_of(4);
        let [with, without] = [true, false].map(|slip| {
            let (script, said) = smooth(seed, slip);
            (click(&play(&script, &Blocks::Same(512), lock).sound, 12_000), said)
        });
        let ((loud, at), said) = with;
        if loud > (without.0.0 + 6.0).max(-60.0) {
            return Err(format!(
                "{loud:.1} dB at {at}, slip off {:.1} at {}, lock {lock}, {said}",
                without.0.0, without.0.1
            ));
        }
        Ok(())
    });
}

/// Rules 88 and 92: the track ends while the actions go on. The ghost goes past the end, and the deck stands at the end after
/// them.
#[test]
fn the_track_ends_in_the_middle_of_the_actions() {
    let tried = AtomicU64::new(0);
    for_seeds(120, |seed| {
        let mut take = take(seed, false);
        take.common.presses.retain(|p| !matches!(p.press, Press::Jump(beats) if beats != 32.0));
        take.common.nudges.clear();
        let script = both(&take.common, &take.actions);
        let long = play(&script, &Blocks::Same(64), false);
        let plain = play(&take.common, &Blocks::Same(64), false);
        // From the last moment without an action on, the ghost is on its way until the end of the actions.
        let Some(alone) = long.blocks.iter().rposition(|b| b.status.ghost.is_none() && b.from < take.over - 200) else {
            return Ok(());
        };
        // A loop that would end past the end of the track is another one there.
        let loops = long.blocks[alone..].iter().filter_map(|b| b.status.looping).map(|on| on.end());
        let from = loops.fold(plain.blocks[alone].status.position, f64::max);
        let to = at(&plain, take.over).position;
        if to - from < 3_000.0 {
            return Ok(());
        }
        tried.fetch_add(1, Ordering::Relaxed);
        let mut dice = Dice(seed + 3);
        let end = dice.within(from + 500.0, to - 500.0) as usize;
        let sound: Vec<Frame> = (0..end).map(|i| [0.5 * (i as f64 / 960.0 * TAU).sin() as f32, 0.5]).collect();
        let Press::Load(whole) = script.presses[0].press.clone() else { unreachable!() };
        let mut script = script;
        script.presses[0].press = Press::Load(Loaded { track: Track::from_frames(R, &sound), beats: whole.beats });
        let played = play(&script, &Blocks::Same(64), false);
        let last = played.blocks.last().unwrap().status;
        if last.state != State::Paused || last.position != end as f64 || last.ghost.is_some() || last.hand {
            return Err(format!(
                "not at the end {end}: {last:?}, over at {}, alone until {}",
                take.over, long.blocks[alone].from
            ));
        }
        let quiet = take.over as usize + 1_500;
        if let Some(i) = played.sound[quiet..].iter().position(|f| f[0].abs().max(f[1].abs()) > 1e-6) {
            return Err(format!("still sounds at {}", quiet + i));
        }
        Ok(())
    });
    let tried = tried.into_inner();
    assert!(tried > 5, "{tried} tried");
}
