//! Long evenings: pretended hands turn every control at random, the cable comes out, the program and its card stand still, and
//! the room and the headphones stay apart. From the noisy voltages of the knobs to the four outputs, in calculated time.
//!
//! Each evening is made from a number. In the first kind, three runs go side by side, with the same hands and failures:
//!
//! 1. the evening as it is;
//! 2. the same, but a channel whose slider is closed gets another sound. Nothing in the room may change. That begins 30 ms
//!    after the mixer has the slider at 0 (rule 5), and it ends 1.5 s before a hand opens it: until then both runs send
//!    silence, so that the EQ and the filter have forgotten the difference;
//! 3. the same, but in the last five seconds other hands are on Cue, Blend and the headphones volume. Nothing in the room may
//!    change. The knobs of the room rest then, and have no noise. The board speaks at another moment when another knob
//!    moves, so a moving slider would be read at another moment too, and that is no leak. For the same reason the program
//!    doesn't stand still in these seconds.
//!
//! `judge.rs` checks everything else, in every block of every run. In the second kind nobody ever opens a slider or presses
//! Cue. In the third kind there is a steady low note, and clicks are measured.
//!
//! ```sh
//! cargo test -p mixer-program --test long                               # some minutes of calculated time
//! LONG_MINUTES=60 cargo test -p mixer-program --test long random -- --nocapture    # for an hour of real time
//! LONG_SEED=1234 cargo test -p mixer-program --test long random -- --nocapture     # one evening again
//! ```
#![cfg(unix)]

#[path = "../../../../board/mixer-watch/tests/bench/mod.rs"]
mod bench;
mod judge;
mod plan;
mod world;

use judge::{Judge, Rule, Worst, failures};
use mixer_bench::measure::click;
use mixer_core::Frame;
use plan::{Kind, MS, Plan, S};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use world::{RATE, World, Wrong};

/// What is louder than this above 3 kHz is a click ("How we measure").
const CLICK: f64 = -80.0;

#[derive(Debug, Clone, Copy, Default)]
struct Sums {
    evenings: u64,
    /// Calculated time, in microseconds.
    time: u64,
    /// The same, with each of the runs that go side by side.
    runs: u64,
    /// So long one of the channels had another sound, and so long other hands were on the headphones side.
    others: u64,
    hands: u64,
    /// Opened before both runs were the same again.
    early: u64,
    stops: u64,
    outs: u64,
    messages: u64,
    worst: Worst,
    /// The fewest frames from a slider at 0 until the other sound was in its channel.
    soonest: u64,
    click: f64,
}

impl Sums {
    fn new() -> Sums {
        Sums { soonest: u64::MAX, click: f64::NEG_INFINITY, ..Sums::default() }
    }

    fn join(&mut self, other: &Sums) {
        self.evenings += other.evenings;
        self.time += other.time;
        self.runs += other.runs;
        self.others += other.others;
        self.hands += other.hands;
        self.early += other.early;
        self.stops += other.stops;
        self.outs += other.outs;
        self.messages += other.messages;
        self.worst.join(&other.worst);
        self.soonest = self.soonest.min(other.soonest);
        self.click = self.click.max(other.click);
    }

    fn tell(&self, real: Duration) {
        let hours = |time: u64| time as f64 / 3.6e9;
        let ms = |time: u64| time as f64 / 1e3;
        println!(
            "{} evenings of {:.2} hours together, played {:.2} hours long in {:.0} s, {:.0} times as fast as real time",
            self.evenings,
            hours(self.time),
            hours(self.runs),
            real.as_secs_f64(),
            self.runs as f64 / 1e6 / real.as_secs_f64().max(0.001)
        );
        println!(
            "{} standstills, {} times without the board, {} messages. A closed channel had another sound for {:.2} hours, \
             other hands were on the headphones side for {:.2} hours. {} evenings were compared only in part",
            self.stops,
            self.outs,
            self.messages,
            hours(self.others),
            hours(self.hands),
            self.early
        );
        println!(
            "Worst: a slider at its end is 0 in the mixer after {:.1} ms, or {:.1} ms when messages are late or lost, and after a \
             failure {:.1} ms after the first message. The \
             other sound came at the soonest {:.1} ms after that 0. After a standstill it opens within {:.1} ms. A control is \
             {:.2}% beside the hand. The loudest click {:.1} dB",
            ms(self.worst.closes),
            ms(self.worst.closes_late),
            ms(self.worst.back),
            if self.soonest == u64::MAX { 0.0 } else { self.soonest as f64 * 1e3 / f64::from(RATE) },
            ms(self.worst.opens),
            self.worst.far * 100.0,
            self.click
        );
    }
}

/// Which kind of evening belongs to a number.
fn kind(seed: u64) -> Kind {
    match seed % 8 {
        0 => Kind::Shut,
        1 | 5 => Kind::Notes,
        _ => Kind::Everything,
    }
}

/// The mixer itself takes what is below -400 dB for silence (rule 10).
const NOTHING: f32 = 1e-20;

/// Whether the room, or the headphones, of two blocks are the same in every bit. Once a channel is open `again`, its EQ still
/// has a trace of the other sound in it, 1.5 s old and some 600 dB down. A real sound swallows it, but beside an exact 0 it
/// can be seen.
fn are_same(one: &[f32], two: &[f32], phones: bool, again: bool) -> bool {
    let from = if phones { 2 } else { 0 };
    let mut both = one
        .as_chunks::<4>()
        .0
        .iter()
        .zip(two.as_chunks::<4>().0)
        .flat_map(|(a, b)| a[from..from + 2].iter().zip(&b[from..]));
    both.all(|(a, b)| a.to_bits() == b.to_bits() || again && (a - b).abs() < NOTHING)
}

type Found = Vec<(Rule, u64, String)>;

/// One evening, and everything that was wrong in it. It can end as soon as it breaks a rule.
fn evening(seed: u64, kind: Kind, wrong: Wrong, until: Option<Rule>) -> (Sums, Found) {
    let plan = Plan::new(seed, kind, false);
    let (long, alone) = (plan.long, plan.alone);
    let mut sums = Sums { evenings: 1, ..Sums::new() };
    sums.stops = plan.failures.iter().filter(|f| f.what.stops()).count() as u64;
    sums.outs = plan.failures.len() as u64 - sums.stops;
    let mut worlds = vec![World::new(seed, plan, false, wrong)];
    if kind == Kind::Everything {
        worlds.push(World::new(seed, Plan::new(seed, kind, false), true, wrong));
        worlds.push(World::new(seed, Plan::new(seed, kind, true), false, wrong));
    }
    let mut judges: Vec<Judge> = worlds.iter().map(|_| Judge::new()).collect();
    // How many frames of each channel were the same in both runs since the last ones that weren't.
    let mut same = [u64::MAX / 2; 2];
    let mut differed = [0; 2];
    let mut compared = true;
    let mut uncued = 0;
    // A channel is open again after it had another sound.
    let mut again = false;
    let mut heard: [Vec<Frame>; 2] = Default::default();
    let broken =
        |judges: &[Judge]| until.is_some_and(|rule| judges.iter().any(|j| j.found.iter().any(|(r, ..)| *r == rule)));
    while worlds[0].t < long && !broken(&judges) {
        let mut made = 0;
        for (world, judge) in worlds.iter_mut().zip(&mut judges) {
            let block = world.step();
            judge.step(world);
            if block {
                judge.block(world);
                made += 1;
            }
        }
        if made == 0 {
            continue;
        }
        assert_eq!(made, worlds.len(), "the runs have the same card");
        let (t, block) = (worlds[0].t, worlds[0].plan.block as u64);
        if kind == Kind::Notes {
            for (phones, heard) in heard.iter_mut().enumerate() {
                // 0 dB is one track at full volume, so what comes out is doubled.
                heard.extend(
                    worlds[0].out.as_chunks::<4>().0.iter().map(|f| [f[2 * phones] * 2.0, f[2 * phones + 1] * 2.0]),
                );
            }
        }
        let [one, two, three] = &worlds[..] else { continue };
        assert_eq!((one.t, one.made), (two.t, two.made), "both runs have the same hands");
        for channel in 0..2 {
            let [a, b] = [one, two].map(|w| w.desk.mixer.channels()[channel]);
            let differs =
                a.iter().zip(b).take(block as usize).position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
            if !one.made.open {
                continue;
            }
            let Some(first) = differs else {
                same[channel] += block;
                again |= same[channel] < u64::MAX / 4 && one.shut[channel].is_none();
                // The hand opens it, and the two runs weren't the same for long enough.
                compared &= one.shut[channel].is_some()
                    || same[channel] > World::quiet_frames()
                    || one.stood_open[channel] <= differed[channel];
                continue;
            };
            if same[channel] > block
                && let Some((_, since)) = one.shut[channel]
            {
                sums.soonest = sums.soonest.min(one.frames - block - since + first as u64);
            }
            (same[channel], differed[channel]) = (0, t);
            sums.others += block * S / u64::from(RATE);
            if one.at(mixer_core::Control::Cue(mixer_core::Channel::ALL[channel])) != 0.0 {
                uncued = one.frames + 3 * u64::from(RATE);
            }
        }
        for (same, channel) in same.iter().zip(mixer_core::Channel::ALL) {
            // What is still in the EQ is heard when Cue comes on.
            if *same < World::quiet_frames() && one.at(mixer_core::Control::Cue(channel)) != 0.0 {
                uncued = one.frames + 3 * u64::from(RATE);
            }
        }
        if compared && !are_same(&one.out, &two.out, false, again) {
            judges[0].find(Rule::Room, t, || format!("{:?} are closed", one.shut.map(|s| s.is_some())));
        }
        if compared && one.frames > uncued && !are_same(&one.out, &two.out, true, again) {
            judges[0].find(Rule::Uncued, t, String::new);
        }
        if !are_same(&one.out, &three.out, false, false) {
            judges[0]
                .find(Rule::Headphones, t, || format!("{} ms after the hands differ", (t.saturating_sub(alone)) / MS));
        }
        if t > alone {
            sums.hands += block * S / u64::from(RATE);
        }
    }
    if kind == Kind::Notes {
        for heard in &heard {
            // The first moments belong to the start, where the outputs rise from silence and Cue is pressed.
            let from = heard.len().min(RATE as usize * 3 / 2);
            let measured = click(&heard[from..], RATE);
            sums.click = sums.click.max(measured.db);
            if number("LONG_CLICKS").is_some() && measured.db > -86.0 {
                let at = (from + measured.frame) as u64 * S / u64::from(RATE);
                let p = &worlds[0].plan;
                let moves: Vec<_> = p
                    .moves
                    .iter()
                    .enumerate()
                    .flat_map(|(i, m)| m.iter().map(move |m| (i, *m)))
                    .filter(|(_, m)| m.at < at + 100 * MS && m.at + m.long + 1500 * MS > at)
                    .collect();
                let near: Vec<_> = p
                    .touches
                    .iter()
                    .filter(|(t, k)| *t < at + 50 * MS && *t + 400 * MS > at && !matches!(k, plan::Touch::Pin(..)))
                    .collect();
                println!(
                    "CLICK {seed} {:.1} at {at} block {} note {:?} lost {} late {} {moves:?} {near:?} {:?}",
                    measured.db,
                    p.block,
                    p.note,
                    p.lost,
                    p.late,
                    failures(&worlds[0], at)
                );
            }
            if measured.db > CLICK {
                let at = (from + measured.frame) as u64 * S / u64::from(RATE);
                judges[0].find(Rule::Click, at, || format!("{:.1} dB", measured.db));
            }
        }
    }
    sums.time = long;
    sums.runs = long * worlds.len() as u64;
    sums.early = u64::from(!compared);
    sums.messages = worlds.iter().map(|w| w.messages).sum();
    let mut found = Vec::new();
    for judge in judges {
        sums.worst.join(&judge.worst);
        for (rule, t, what) in judge.found {
            let around = failures(&worlds[0], t);
            found.push((rule, t, format!("{what}. {around:?}")));
        }
    }
    found.sort_by_key(|(_, t, _)| *t);
    (sums, found)
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|n| n.parse().ok())
}

/// Evenings from this number on, as many as there are or for as long as somebody wants.
fn many(first: u64, count: u64, minutes: Option<u64>) -> Sums {
    let (next, sums, start) = (AtomicU64::new(first), Mutex::new((Sums::new(), Vec::new())), Instant::now());
    let threads = number("LONG_THREADS").unwrap_or(2);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let mut seed = next.fetch_add(1, Ordering::Relaxed);
                    if number("LONG_CLICKS").is_some() {
                        seed = seed * 4 + 1;
                    }
                    let over = minutes.map_or(seed >= first + count, |m| start.elapsed() > Duration::from_secs(m * 60));
                    if over || sums.lock().is_ok_and(|sums| sums.1.len() > 10) {
                        return;
                    }
                    let (one, found) = evening(seed, kind(seed), Wrong::Nothing, None);
                    let mut sums = sums.lock().expect("no thread died with it");
                    sums.0.join(&one);
                    for (rule, t, what) in found {
                        println!("LONG_SEED={seed} at {} ms: {rule:?}: {what}", t / MS);
                        sums.1.push(seed);
                    }
                }
            });
        }
    });
    let (sums, found) = sums.into_inner().expect("no thread died with it");
    sums.tell(start.elapsed());
    assert!(found.is_empty(), "the evenings {found:?} break a rule. LONG_SEED=... plays one of them again");
    sums
}

#[test]
fn random_hands_and_failures_keep_every_rule() {
    if let Some(seed) = number("LONG_SEED") {
        many(seed, 1, None);
        return;
    }
    let sums = many(number("LONG_FROM").unwrap_or(0), number("LONG_EVENINGS").unwrap_or(24), number("LONG_MINUTES"));
    assert!(sums.others > 10 * S && sums.hands > 10 * S, "the twins had something to hear");
    assert!(sums.soonest >= world::FOLLOWS, "the other sound came before the slider had closed, so the test is wrong");
}

/// Each fault is in every evening until its rule finds it.
#[test]
fn every_fault_on_purpose_is_found() {
    let faults = [
        (Wrong::BlendIsMain, Rule::Headphones, Kind::Everything),
        (Wrong::BlendIsMain, Rule::Place, Kind::Everything),
        (Wrong::TurnsTwice, Rule::Button, Kind::Everything),
        (Wrong::OldPresses, Rule::Button, Kind::Everything),
        (Wrong::ClosesSlowly, Rule::Louder, Kind::Everything),
        (Wrong::OldPlaces, Rule::Gate, Kind::Everything),
        (Wrong::OpensAlone, Rule::Alone, Kind::Everything),
        (Wrong::OpensAlone, Rule::Silence, Kind::Shut),
        (Wrong::Ajar, Rule::Louder, Kind::Everything),
        (Wrong::Leaks, Rule::Room, Kind::Everything),
        (Wrong::PhonesOpen, Rule::Uncued, Kind::Everything),
        (Wrong::PhonesOpen, Rule::Silence, Kind::Shut),
        (Wrong::Loud, Rule::Ceiling, Kind::Everything),
        (Wrong::Broken, Rule::Number, Kind::Everything),
        (Wrong::Hole, Rule::Click, Kind::Notes),
        (Wrong::Light, Rule::Light, Kind::Everything),
    ];
    let next = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..number("LONG_THREADS").unwrap_or(2) {
            s.spawn(|| {
                while let Some((wrong, rule, kind)) = faults.get(next.fetch_add(1, Ordering::Relaxed) as usize).copied()
                {
                    let found = (0..30).find_map(|seed| {
                        let (_, found) = evening(seed, kind, wrong, Some(rule));
                        found.into_iter().find(|(r, ..)| *r == rule).map(|(_, t, what)| (seed, t / MS, what))
                    });
                    let Some((seed, ms, what)) = found else { panic!("{wrong:?} breaks {rule:?}, and nobody noticed") };
                    println!("{wrong:?} breaks {rule:?} in evening {seed} at {ms} ms: {what:.200}");
                }
            });
        }
    });
}
