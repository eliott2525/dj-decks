//! An attack on the disc that goes on turning after a push (rule 70a of `engine/SPEC.md`).

use deck_core::{Beats, Engine, Frame, Loaded, Press, SILENCE, State, Status, Track};
use deck_live::{Nanos, Player, Remote, Weight, connect};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const RATE: u32 = 48_000;
/// The biggest block. Each event takes effect `DELAY` output frames after its own frame, whatever the block.
const MOST: u64 = 4_096;
const DELAY: u64 = MOST + 48;
const GAP: u64 = 816;

fn ns(frame: u64) -> Nanos {
    frame * 1_000_000_000 / u64::from(RATE)
}

fn secs(frames: u64) -> f64 {
    frames as f64 / f64::from(RATE)
}

/// A deep note on both sides, so that each click can be heard.
fn track(len: u64) -> Loaded {
    let frames: Vec<Frame> = (0..len)
        .map(|i| {
            let x = i as f64 * 50.0 * std::f64::consts::TAU / f64::from(RATE);
            [0.5 * x.sin() as f32, 0.5 * x.cos() as f32]
        })
        .collect();
    Loaded { track: Track::from_frames(RATE, &frames), beats: Arc::new(Beats::steady(120.0, 0.0, RATE, len)) }
}

fn long_track() -> Loaded {
    track(240 * u64::from(RATE))
}

#[derive(Debug, Clone)]
enum Event {
    Press(Press),
    Hand(u64, f64, bool),
    /// Touch, way, speed, frame of the last report, weight.
    Push(u64, f64, f64, u64, Weight),
}

type Script = Vec<(u64, Event)>;

struct Rig {
    remote: Remote,
    player: Player<Engine>,
    now: u64,
    block: usize,
    sound: Vec<Frame>,
    trace: Vec<Status>,
}

impl Rig {
    /// A deck that stands at `start` seconds, from frame 24,000 on.
    fn new(loaded: Loaded, start: f64, block: usize) -> Rig {
        let (remote, player) = connect(Engine::new(RATE), RATE);
        let mut rig = Rig { remote, player, now: 0, block, sound: Vec::new(), trace: Vec::new() };
        let script = vec![
            (0, Event::Press(Press::Load(loaded))),
            (4_800, Event::Hand(1, 0.0, true)),
            (5_600, Event::Hand(1, start, true)),
            (7_200, Event::Hand(1, start, false)),
        ];
        rig.run(&script, 24_000);
        rig
    }

    fn run(&mut self, script: &Script, until: u64) {
        let mut events = script.iter().peekable();
        let shift = MOST - self.block as u64;
        while self.now < until {
            while let Some((at, event)) = events.next_if(|(at, _)| at + shift <= self.now) {
                self.send(event, *at, shift);
            }
            let len = self.block.min((until - self.now) as usize);
            let mut out = vec![SILENCE; len];
            let (now, leaves) = (ns(self.now), ns(self.now + 2 * MOST - self.block as u64));
            self.player.fill(&mut out, Some(leaves), || now);
            self.sound.extend(out);
            self.now += len as u64;
            self.trace.push(self.remote.report(now).status);
        }
        assert!(events.next().is_none(), "an event came after the end");
    }

    fn send(&mut self, event: &Event, at: u64, shift: u64) {
        let when = ns(at + shift);
        match event {
            Event::Press(press) => self.remote.press(press.clone(), when),
            &Event::Hand(touch, gone, on) => self.remote.hand(touch, gone, on, when),
            &Event::Push(touch, gone, speed, last, weight) => {
                self.remote.push(touch, gone, speed, when - ns(at - last), weight, when);
            }
        }
    }

    fn status(&self) -> Status {
        *self.trace.last().unwrap()
    }
}

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 ^ (self.0 >> 29)) >> 11 & 0xFFFF_FFFF) as f64 / 4_294_967_296.0
    }

    fn within(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.next()
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[(self.next() * of.len() as f64) as usize]
    }

    /// Milliseconds as frames. Short times come as often as long ones.
    fn wait(&mut self, least: f64, most: f64) -> u64 {
        (self.within(least.ln(), most.ln()).exp() * 48.0) as u64
    }
}

/// One touch of a finger: it holds the track, goes with one or two speeds, and leaves with a push. Gives back the frame
/// after it. A finger turns round in 12 ms at best.
fn finger(dice: &mut Dice, script: &mut Script, touch: u64, from: u64, fast: f64, weight: Weight) -> u64 {
    script.push((from, Event::Hand(touch, 0.0, true)));
    let tap = dice.next() < 0.25;
    let lasts = if tap { dice.wait(1.0, 5.0) } else { dice.wait(20.0, 300.0) };
    let (mut gone, mut speed, mut last, mut at) = (0.0, 0.0, from, from);
    let mut wants = if tap { 0.0 } else { dice.within(-fast, fast) };
    let turns = from + (lasts as f64 * dice.within(0.3, 1.5)) as u64;
    let mut trail = vec![(from, 0.0)];
    let mut next = from + dice.wait(8.0, 17.0);
    while at < from + lasts {
        at += 1;
        if at == turns {
            wants = dice.within(-fast, fast);
        }
        let most = 2.0 * fast / (0.012 * f64::from(RATE));
        speed += f64::clamp(wants - speed, -most, most);
        gone += speed / f64::from(RATE);
        if at >= next {
            script.push((at, Event::Hand(touch, gone, true)));
            trail.push((at, gone));
            last = at;
            next = at + dice.wait(8.0, 17.0);
        }
    }
    let (_, way) = trail[trail.len() - 1];
    let before = trail.iter().rev().find(|&&(at, _)| at + 1_920 <= last).map_or(0.0, |&(_, gone)| gone);
    let push = if at - last > 1_200 { 0.0 } else { (way - before) / 0.04 };
    script.push((at.max(from + 1), Event::Push(touch, way, push, last, weight)));
    at.max(from + 1)
}

/// The same script as a real wheel would send it: here the test turns the disc, and the deck only gets reports.
fn as_a_wheel(script: &Script, mut plays: bool, until: u64) -> Script {
    let mut tempo = 0.0;
    let mut out: Script = Vec::new();
    for (i, (at, event)) in script.iter().enumerate() {
        out.push((*at, event.clone()));
        match event {
            Event::Press(Press::Play) => plays = !plays,
            Event::Press(Press::Tempo(to)) => tempo = *to,
            &Event::Push(touch, way, speed, last, weight) => {
                out.pop();
                let goes_to = |plays: bool, tempo: f64| if plays { 1.0 + tempo } else { 0.0 };
                let slowing = match weight {
                    Weight::Off => f64::INFINITY,
                    Weight::Light => 12.5,
                    Weight::Middle => 5.0,
                    Weight::Heavy => 2.5,
                };
                let mut to = goes_to(plays, tempo);
                if weight == Weight::Off || (speed - to).abs() < 1.5 || speed.abs() < 1.5 {
                    out.push((*at, Event::Hand(touch, way, false)));
                    continue;
                }
                let (mut now_plays, mut now_tempo) = (plays, tempo);
                let mut v = speed.clamp(-12.0, 12.0);
                let mut gone = way;
                let mut frame = last.max(at.saturating_sub(GAP));
                let mut rest = script[i + 1..].iter().peekable();
                let mut at_speed = 0;
                loop {
                    while let Some((_, event)) =
                        rest.next_if(|(at, event)| *at < frame && matches!(event, Event::Press(_)))
                    {
                        match event {
                            Event::Press(Press::Play) => now_plays = !now_plays,
                            Event::Press(Press::Tempo(to)) => now_tempo = *to,
                            _ => {}
                        }
                    }
                    let goes = goes_to(now_plays, now_tempo);
                    if goes != to {
                        (to, at_speed) = (goes, 0);
                    }
                    let caught =
                        rest.peek().is_some_and(|(at, event)| *at <= frame && !matches!(event, Event::Press(_)));
                    if frame >= *at && (caught || at_speed >= GAP || frame >= until) {
                        out.push((frame, Event::Hand(touch, gone, caught)));
                        break;
                    }
                    if frame >= *at && (frame - at) % 96 == 0 {
                        out.push((frame, Event::Hand(touch, gone, true)));
                    }
                    let most = slowing / f64::from(RATE);
                    let was = v;
                    v += f64::clamp(to - v, -most, most);
                    at_speed += u64::from(v == to);
                    gone += (was + v) / 2.0 / f64::from(RATE);
                    frame += 1;
                }
            }
            _ => {}
        }
    }
    // In the order of time. At the same frame, what the disc did comes before the hand that catches it.
    out.sort_by_key(|&(at, _)| at);
    out
}

const WEIGHTS: [Weight; 4] = [Weight::Light, Weight::Middle, Weight::Heavy, Weight::Off];

const SEEDS: u64 = 40;

/// Runs `test` for each seed, on all processors.
fn for_seeds(test: impl Fn(u64) -> Result<(), String> + Sync) {
    let next = AtomicU64::new(0);
    let work = || {
        let seeds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&seed| seed < SEEDS));
        seeds.filter_map(|seed| test(seed).err().map(|what| format!("seed {seed}: {what}"))).collect::<Vec<_>>()
    };
    let bad: Vec<_> = std::thread::scope(|scope| {
        let threads = [(); 4].map(|()| scope.spawn(work));
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    assert!(
        bad.is_empty(),
        "{} bad takes
{}",
        bad.len(),
        bad.join(
            "
"
        )
    );
}

const BLOCKS: [usize; 8] = [32, 64, 128, 441, 1_000, 1_024, 2_048, 4_096];

/// Rules 55 to 60 and 70a: many pushes and short taps one after another, with Play, Tempo and Key lock in between, give
/// the same places as a real wheel that turns by the same maths, and the same sound in blocks of any size.
fn quick_pushes(loops: bool) {
    let long = long_track();
    for_seeds(|seed| {
        let mut dice = Dice(seed * 7_919 + 3);
        let mut script: Script = Vec::new();
        let mut at = 26_000;
        let plays = dice.next() < 0.5;
        if plays {
            script.push((at, Event::Press(Press::Play)));
        }
        at += 4_800;
        let start = at;
        for touch in 2..8 {
            let weight = dice.one(&WEIGHTS);
            at = finger(&mut dice, &mut script, touch, at, 13.0, weight);
            at += dice.wait(1.0, 1_200.0);
        }
        let end = at + 48_000 * 7;
        let mut press_at = start;
        while press_at < at {
            press_at += dice.wait(5.0, 1_500.0);
            let press = match (dice.next() * 6.0) as u32 {
                0 | 1 => Press::Play,
                2 | 3 => Press::Tempo((dice.within(-16.0, 16.0) * 10.0).round() / 1_000.0),
                4 => Press::KeyLock(dice.next() < 0.5),
                _ => Press::Quantize(dice.next() < 0.5),
            };
            script.push((press_at, Event::Press(press.clone())));
            if dice.next() < 0.3 {
                script.push((press_at, Event::Press(Press::Play)));
            }
        }
        let mut loop_at = start;
        while loops && loop_at < at {
            for press in [Press::LoopIn, Press::LoopOut, Press::LoopExit] {
                loop_at += dice.wait(20.0, 900.0);
                if dice.next() < 0.8 {
                    script.push((loop_at, Event::Press(press)));
                }
            }
        }
        script.sort_by_key(|&(at, _)| at);
        let blocks = [dice.one(&BLOCKS), dice.one(&BLOCKS)];
        let mut rigs = blocks.map(|block| {
            let mut rig = Rig::new(long.clone(), 120.0, block);
            rig.run(&script, end);
            rig
        });
        let [rig, other] = &mut rigs;
        if let Some(i) = (0..rig.sound.len()).find(|&i| rig.sound[i] != other.sound[i]) {
            return Err(format!("blocks of {blocks:?} sound different from frame {i} on"));
        }
        let mut wheel = Rig::new(long.clone(), 120.0, blocks[0]);
        let mut same = as_a_wheel(&script, false, end - 9_600);
        same.sort_by_key(|&(at, _)| at);
        wheel.run(&same, end);
        for (a, b) in rig.trace.iter().zip(&wheel.trace) {
            let off = (a.position - b.position) / f64::from(RATE);
            if off.abs() > 0.004 {
                return Err(format!("{off:.4} s away from the wheel at frame {}, {} s", a.frame, secs(a.frame)));
            }
        }
        let status = rig.status();
        let to = if status.state == State::Playing { 1.0 + status.tempo } else { 0.0 };
        if status.hand || status.speed != to {
            return Err(format!("at the end: {status:?}"));
        }
        Ok(())
    });
}

#[test]
fn many_quick_pushes_turn_the_track_like_a_real_wheel() {
    quick_pushes(false);
}

#[test]
fn loops_that_come_and_go_during_the_turn_are_those_of_a_real_wheel() {
    quick_pushes(true);
}

/// Rules 63, 69 and 70a: near both edges, on tracks that are shorter than a turn, with loops, Cue and new tracks, no disc
/// turns for ever, and the deck has the right speed afterwards.
#[test]
fn edges_loops_and_cue_leave_a_deck_that_works() {
    for_seeds(|seed| {
        let mut dice = Dice(seed * 104_729 + 11);
        let len = dice.one(&[2_400, 14_400, 48_000, 144_000, 480_000]);
        let loaded = track(len);
        let mut script: Script = Vec::new();
        let mut at = 26_000;
        for touch in 2..9 {
            if dice.next() < 0.4 {
                script.push((at, Event::Press(Press::Play)));
                at += dice.wait(1.0, 300.0);
            }
            let weight = dice.one(&WEIGHTS);
            let fast = dice.one(&[2.0, 6.0, 13.0]);
            at = finger(&mut dice, &mut script, touch, at, fast, weight);
            at += dice.wait(1.0, 1_200.0);
        }
        let mut press_at = 26_000;
        let mut cue = false;
        while press_at < at {
            press_at += dice.wait(5.0, 900.0);
            for _ in 0..if dice.next() < 0.3 { 2 } else { 1 } {
                let press = match (dice.next() * 10.0) as u32 {
                    0 => Press::Play,
                    1..=3 => {
                        cue = !cue;
                        if cue { Press::CueDown } else { Press::CueUp }
                    }
                    4 => Press::Tempo(dice.within(-0.16, 0.16)),
                    5 => Press::KeyLock(dice.next() < 0.5),
                    6 => Press::LoopIn,
                    7 => Press::LoopOut,
                    8 => Press::LoopExit,
                    _ if dice.next() < 0.3 => Press::Load(loaded.clone()),
                    _ => Press::Quantize(dice.next() < 0.5),
                };
                script.push((press_at, Event::Press(press)));
            }
        }
        at = at.max(press_at);
        if cue {
            script.push((at + 48, Event::Press(Press::CueUp)));
        }
        script.sort_by_key(|&(at, _)| at);
        let mut rig = Rig::new(loaded, secs(len) * 0.5, dice.one(&BLOCKS));
        rig.run(&script, at + 48_000 * 7);
        if rig.sound.iter().flatten().any(|x| !x.is_finite() || x.abs() > 2.0) {
            return Err("too loud, or no number".into());
        }
        let status = rig.status();
        let to = if matches!(status.state, State::Playing | State::Previewing) { 1.0 + status.tempo } else { 0.0 };
        if status.hand || status.speed != to {
            return Err(format!("at the end: {status:?}"));
        }
        Ok(())
    });
}

/// Rules 2, 26, 60 and 70a: a window that sleeps, reports in clumps, blocks that change and come late, a clock that jumps
/// and another sound card leave a deck that works.
#[test]
fn chaos_leaves_a_deck_that_works() {
    for_seeds(|seed| {
        let mut dice = Dice(seed * 15_485_863 + 5);
        let loaded = track(dice.one(&[48_000, 960_000]));
        let mut script: Script = Vec::new();
        let mut at = 26_000;
        for touch in 2..9 {
            if dice.next() < 0.5 {
                script.push((at + 100, Event::Press(Press::Play)));
            }
            let weight = dice.one(&WEIGHTS);
            at = finger(&mut dice, &mut script, touch, at, 13.0, weight);
            if dice.next() < 0.3 {
                script.push((
                    at + dice.wait(1.0, 300.0),
                    Event::Press(if dice.next() < 0.5 { Press::CueDown } else { Press::CueUp }),
                ));
            }
            at += dice.wait(1.0, 1_200.0);
        }
        script.push((at + 9_000, Event::Press(Press::CueUp)));
        script.sort_by_key(|&(at, _)| at);
        let (remote, player) = connect(Engine::new(RATE), RATE);
        let mut rig = Rig { remote, player, now: 0, block: 512, sound: Vec::new(), trace: Vec::new() };
        rig.remote.press(Press::Load(loaded), 0);
        let (mut next, mut rate) = (0, RATE);
        // `clock` is the time in frames of 48,000 a second.
        let (mut clock, mut wakes, mut jumped) = (0_u64, 0_u64, 0_u64);
        let until = at + 48_000 * 8;
        while clock < until {
            if clock >= wakes {
                while next < script.len() && script[next].0 <= clock {
                    let (at, event) = script[next].clone();
                    rig.send(&event, at + jumped, 0);
                    next += 1;
                }
                if dice.next() < 0.03 {
                    wakes = clock + 14_400;
                }
            }
            if dice.next() < 0.005 && clock < at {
                jumped += dice.wait(5.0, 60_000.0);
                if dice.next() < 0.5 {
                    rig.player.restart_clock();
                }
            }
            if dice.next() < 0.004 && clock < at {
                rate = dice.one(&[44_100, 48_000, 96_000]);
                rig.player.set_rate(rate);
            }
            let len = if clock < at { dice.one(&BLOCKS) } else { 512 };
            let late = if dice.next() < 0.05 { dice.wait(1.0, 30.0) } else { 0 };
            let mut out = vec![SILENCE; len];
            let now = ns(clock + jumped + late);
            rig.player.fill(&mut out, Some(ns(clock + jumped + 5_000)), || now);
            if out.iter().flatten().any(|x| !x.is_finite() || x.abs() > 2.0) {
                return Err(format!("too loud, or no number, at {clock}"));
            }
            clock += (len as u64 * u64::from(RATE)).div_ceil(u64::from(rate));
            let mut status = rig.remote.report(now).status;
            status.frame = clock;
            rig.trace.push(status);
        }
        let end = rig.status();
        let to = if matches!(end.state, State::Playing | State::Previewing) { 1.0 + end.tempo } else { 0.0 };
        if end.hand || end.speed != to {
            return Err(format!("at the end: {end:?}"));
        }
        let before = rig.trace[rig.trace.len() - 40];
        let moved = (end.position - before.position) / f64::from(RATE);
        if (moved - to * secs(end.frame - before.frame)).abs() > 0.002 {
            return Err(format!("moved {moved} s: {before:?} {end:?}"));
        }
        Ok(())
    });
}

/// How long the deck stays silent before its track begins again, in seconds after the disc was heard to get to the edge. A
/// deck plays, is touched `inside` seconds after the start of the track, and is pulled back at `speed` for `pulls` ms.
/// Then the finger pushes on in the same direction. With `first` above 0, a stroke before that has already pulled it back by
/// so many seconds, without a push.
fn silent_after_push(track: &Loaded, first: f64, inside: f64, speed: f64, pulls: u64, block: usize) -> f64 {
    let mut touch = 26_000 + (inside * f64::from(RATE)) as u64;
    let mut script: Script = vec![(26_000, Event::Press(Press::Play))];
    if first > 0.0 {
        // A stroke before that: it pulls the track further back, stands still, and leaves without a push.
        for i in 0..=20 {
            script.push((touch + i * 384, Event::Hand(2, -first * i as f64 / 20.0, true)));
        }
        script.push((touch + 14_400, Event::Hand(2, -first, false)));
        touch += 19_200;
    }
    script.push((touch, Event::Hand(3, 0.0, true)));
    let (mut last, mut gone) = (touch, 0.0);
    for i in 1..=pulls / 8 {
        last = touch + i * 384;
        gone = speed * secs(i * 384);
        script.push((last, Event::Hand(3, gone, true)));
    }
    let lets_go = last + 240;
    script.push((lets_go, Event::Push(3, gone, speed, last, Weight::Middle)));
    let mut rig = Rig::new(track.clone(), 0.0, block);
    rig.run(&script, lets_go + 96_000);
    let end = rig.status();
    assert_eq!((end.state, end.hand, end.speed), (State::Playing, false, 1.0));
    secs(end.frame - (lets_go + DELAY)) - end.position / f64::from(RATE)
}

/// Rule 70a, the edges of the track: if a hand that holds the disc before the start pushes further out, the disc goes to the
/// edge at once, and a deck that plays begins at the first frame. Here the track was already before its start when the
/// finger came for the second stroke.
#[test]
fn a_rewind_in_two_strokes_begins_the_track_at_once() {
    let track = long_track();
    for (first, speed) in [(0.6, -5.0), (0.8, -3.0), (1.2, -8.0)] {
        let silent = silent_after_push(&track, first, 0.1, speed, 96, 128);
        assert!(silent < 0.03, "a pull of {first} s and a push at {speed}: silent for {silent:.3} s");
    }
}

/// The same rule, with one stroke that begins just after the start. The size of the blocks must not change what is heard.
#[test]
fn a_push_just_after_the_start_begins_the_track_at_once_in_all_blocks() {
    let track = long_track();
    let silent = [128, 512, 1_024, 2_048].map(|block| silent_after_push(&track, 0.0, 0.05, -5.0, 96, block));
    assert!(silent.iter().all(|&silent| silent < 0.03), "silent for {silent:.3?} s in blocks of 128 to 2048");
}
