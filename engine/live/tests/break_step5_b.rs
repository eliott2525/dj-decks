//! An attack on slip (rules 87 to 93 of `engine/SPEC.md`), through the live part: the place on the screen, and a disc that
//! goes on turning after a push.

use deck_core::{Beats, Engine, Frame, Loaded, Press, SILENCE, Status, Track};
use deck_live::{Heard, Nanos, Player, Remote, Weight, connect};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const RATE: u32 = 48_000;
/// The biggest block. Each event takes effect just as late, whatever the block.
const MOST: u64 = 4_096;

fn ns(frame: u64) -> Nanos {
    frame * 1_000_000_000 / u64::from(RATE)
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
    /// The output frame that leaves the speaker, and the place that the window shows for it.
    shown: Vec<(u64, Heard)>,
}

impl Rig {
    /// A deck that stands at `start` seconds, from frame 24,000 on.
    fn new(loaded: Loaded, start: f64, block: usize) -> Rig {
        let (remote, player) = connect(Engine::new(RATE), RATE);
        let mut rig = Rig { remote, player, now: 0, block, sound: Vec::new(), trace: Vec::new(), shown: Vec::new() };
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
            // The window asks at any moment. The first frame of this block leaves 2 * MOST - block frames from now.
            for part in 0..4 {
                let asked = self.now - len as u64 + len as u64 * part / 4;
                if asked + self.block as u64 >= 2 * MOST {
                    let heard = self.remote.report(ns(asked) + 1_000).heard;
                    self.shown.push((asked + self.block as u64 - 2 * MOST, heard));
                }
            }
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

const WEIGHTS: [Weight; 4] = [Weight::Light, Weight::Middle, Weight::Heavy, Weight::Off];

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

const SEEDS: u64 = 40;
const BLOCKS: [usize; 5] = [64, 128, 512, 1_024, 4_096];

/// Loops, pauses and pushes with slip on. Gives back what both decks get, what only the one in slip gets, and when all of it
/// is over.
fn slip_take(seed: u64) -> (Script, Script, u64) {
    let mut dice = Dice(seed * 7_919 + 3);
    let mut common: Script = vec![(26_000, Event::Press(Press::Play)), (26_400, Event::Press(Press::Slip(true)))];
    let mut own: Script = Vec::new();
    let mut at = 30_000;
    let (mut paused, mut looping) = (false, false);
    for touch in 2..2 + 1 + (dice.next() * 5.0) as u64 {
        if dice.next() < 0.3 && !looping && !paused {
            own.push((at, Event::Press(Press::LoopBeats(dice.one(&[0.0625, 0.5, 1.0, 4.0])))));
            looping = true;
            at += dice.wait(1.0, 400.0);
        }
        if dice.next() < 0.25 {
            own.push((at, Event::Press(Press::Play)));
            paused = !paused;
            at += dice.wait(1.0, 400.0);
        }
        if dice.next() < 0.85 {
            let weight = dice.one(&WEIGHTS);
            at = finger(&mut dice, &mut own, touch, at, 8.0, weight);
            at += dice.wait(1.0, 900.0);
        }
        if looping && dice.next() < 0.5 {
            own.push((at, Event::Press(Press::LoopExit)));
            looping = false;
            at += dice.wait(1.0, 400.0);
        }
    }
    if paused {
        own.push((at, Event::Press(Press::Play)));
        at += dice.wait(1.0, 400.0);
    }
    if looping {
        own.push((at, Event::Press(Press::LoopExit)));
    }
    let mut n = 27_000;
    while n < at + 48_000 {
        n += dice.wait(20.0, 900.0);
        common.push((n, Event::Press(Press::Tempo((dice.within(-16.0, 16.0) * 10.0).round() / 1_000.0))));
    }
    (common, own, at + 48_000 * 5)
}

fn both(a: &Script, b: &Script) -> Script {
    let mut all: Script = a.iter().chain(b).cloned().collect();
    all.sort_by_key(|&(at, _)| at);
    all
}

/// Rules 70a and 87 to 91: a push of the disc is one hand from the touch until the disc has slowed down. When it lets go, the
/// deck is where it would be without it.
#[test]
fn a_push_with_slip_on_ends_where_the_deck_would_be() {
    let long = long_track();
    for_seeds(|seed| {
        let (common, own, end) = slip_take(seed);
        let block = BLOCKS[seed as usize % 5];
        let [mut slip, mut plain] = [(); 2].map(|()| Rig::new(long.clone(), 60.0, block));
        slip.run(&both(&common, &own), end);
        plain.run(&common, end);
        let (a, b) = (slip.status(), plain.status());
        if (a.position - b.position).abs() > 1.01 || a.hand || a.ghost.is_some() {
            return Err(format!("at the end {a:?}\n not {b:?}"));
        }
        for (a, b) in slip.trace.iter().zip(&plain.trace) {
            if let Some(ghost) = a.ghost
                && (ghost - b.position).abs() > 1.01
            {
                return Err(format!("ghost {ghost} at {}, not {}", a.frame, b.position));
            }
        }
        Ok(())
    });
}

/// The place on the screen (rule 90, and "Position" in the table of the tests) is the one that is heard, for a card that asks
/// for up to 1,024 frames. It may be off by the way of one block and 2 ms, and by more for 5 ms: a third of a picture.
#[test]
fn the_window_shows_the_place_that_is_heard() {
    let long = long_track();
    for_seeds(|seed| {
        let (common, own, end) = slip_take(seed);
        let script = both(&common, &own);
        let end = end - 48_000 * 3;
        let mut exact = Rig::new(long.clone(), 60.0, 8);
        exact.run(&script, end);
        let block = BLOCKS[seed as usize % 4];
        let mut rig = Rig::new(long.clone(), 60.0, block);
        rig.run(&script, end);
        let mut worst = (0.0, String::new());
        let mut since = 0;
        for &(frame, heard) in rig.shown.iter().filter(|(frame, _)| *frame > 30_000) {
            let near = (block as u64 + 96) / 8 + 1;
            let i = (frame / 8) as usize;
            let around = &exact.trace[i - near as usize..(i + near as usize).min(exact.trace.len())];
            let off = around.iter().map(|s| (s.position - heard.position).abs()).fold(f64::MAX, f64::min);
            if off <= 100.0 {
                since = 0;
                continue;
            }
            if since == 0 {
                since = frame;
            }
            let long = (frame - since) as f64 / 48.0;
            if long > worst.0 {
                worst = (
                    long,
                    format!(
                        "{long:.1} ms wrong at {frame}, {off:.0} frames off: shows {:.0}, real {:?}, blocks of {block}",
                        heard.position, exact.trace[i]
                    ),
                );
            }
        }
        if worst.0 > 5.0 { Err(worst.1) } else { Ok(()) }
    });
}
