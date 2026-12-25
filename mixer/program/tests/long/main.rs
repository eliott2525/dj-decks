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
//! LONG_LOST=1 LONG_MINUTES=5 ...    # only those that lose messages right beside a hang or a standstill
//! LONG_FROM=1 LONG_STEP=4 LONG_MINUTES=5 ...    # every fourth number, which are the ones with the clicks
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

/// What is louder than this above 3 kHz is a click ("How we measure"), for a channel that plays one track at full volume. Gain
/// and Low can make it 15 dB louder than that, and then the sound that a control changes is louder by as much, and so is what
/// the change adds. Then the limit is so far below the sound of the channel.
const CLICK: f64 = -80.0;
/// Clicks are looked for in pieces of so many frames, and a bit more at both ends. Each piece has its own limit.
const PIECE: usize = RATE as usize / 10;
const MORE: usize = RATE as usize / 50;

#[derive(Debug, Clone, Copy, Default)]
struct Sums {
    evenings: u64,
    /// Calculated time, in microseconds.
    time: u64,
    /// The same, with each of the runs that go side by side.
    runs: u64,
    /// So long one of the channels had another sound while the room was compared, and while the headphones were. And so long
    /// other hands were on the headphones side.
    others: u64,
    phones: u64,
    hands: u64,
    /// Twin evenings, and those in which a slider opened before both runs were the same again. The rest of these isn't
    /// compared, and doesn't count above.
    twins: u64,
    early: u64,
    stops: u64,
    outs: u64,
    messages: u64,
    worst: Worst,
    /// The fewest frames from a slider at 0 until the other sound was in its channel.
    soonest: u64,
    click: f64,
    /// The same against the limit, which is higher where the channel plays louder than one track.
    over: f64,
}

impl Sums {
    fn new() -> Sums {
        Sums { soonest: u64::MAX, click: f64::NEG_INFINITY, over: f64::NEG_INFINITY, ..Sums::default() }
    }

    fn join(&mut self, other: &Sums) {
        self.evenings += other.evenings;
        self.time += other.time;
        self.runs += other.runs;
        self.others += other.others;
        self.phones += other.phones;
        self.twins += other.twins;
        self.hands += other.hands;
        self.early += other.early;
        self.stops += other.stops;
        self.outs += other.outs;
        self.messages += other.messages;
        self.worst.join(&other.worst);
        self.soonest = self.soonest.min(other.soonest);
        self.click = self.click.max(other.click);
        self.over = self.over.max(other.over);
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
            "{} standstills, {} times without the board, {} messages. A closed channel had another sound for {:.2} hours while \
             the room was compared, and for {:.2} hours while the headphones were. Other hands were on the headphones side \
             for {:.2} hours. {} of {} twin evenings were compared only in part",
            self.stops,
            self.outs,
            self.messages,
            hours(self.others),
            hours(self.phones),
            hours(self.hands),
            self.early,
            self.twins
        );
        println!(
            "Worst: a slider at its end is 0 in the mixer after {:.1} ms, or {:.1} ms when messages are late or lost, and after a \
             failure {:.1} ms after the first message. The \
             other sound came at the soonest {:.1} ms after that 0. After a standstill it opens within {:.1} ms. A control is \
             {:.2}% beside the hand. The fastest move is {:.2} of rule 123, and the fastest walk {:.2} of rule 126. The loudest \
             click {:.1} dB, or {:.1} dB against its limit",
            ms(self.worst.closes),
            ms(self.worst.closes_late),
            ms(self.worst.back),
            if self.soonest == u64::MAX { 0.0 } else { self.soonest as f64 * 1e3 / f64::from(RATE) },
            ms(self.worst.opens),
            self.worst.far * 100.0,
            self.worst.moves,
            self.worst.walks,
            self.click,
            self.over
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

/// The numbers of the room, or of the headphones, that aren't the same in every bit in two blocks: the frame, and both of them.
/// Once a channel is open `again`, its EQ still has a trace of the other sound in it, 1.5 s old and some 600 dB down, or only
/// the sign of a 0. A real sound swallows it, but beside an exact 0 it can be seen.
fn differ<'a>(
    one: &'a [f32],
    two: &'a [f32],
    phones: bool,
    again: bool,
) -> impl Iterator<Item = (usize, f32, f32)> + 'a {
    let from = if phones { 2 } else { 0 };
    let both = one.as_chunks::<4>().0.iter().zip(two.as_chunks::<4>().0).enumerate();
    both.flat_map(move |(frame, (a, b))| (from..from + 2).map(move |out| (frame, a[out], b[out])))
        .filter(move |(_, a, b)| a.to_bits() != b.to_bits() && !(again && (a - b).abs() < NOTHING))
}

/// The same in words: how much differs, by how much, and the first of it.
fn tell(differ: impl Iterator<Item = (usize, f32, f32)>) -> String {
    let differ: Vec<_> = differ.collect();
    let Some((frame, a, b)) = differ.first() else { return "nothing differs".into() };
    let most = differ.iter().fold(0.0, |most: f32, (_, a, b)| most.max((a - b).abs()));
    let (many, db) = (differ.len(), 20.0 * most.log10());
    format!(
        "{many} numbers of this block differ, by {db:.0} dB at most. The first is {a:e} and {b:e}, in frame {frame}"
    )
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
    // A channel is open again after it had another sound: for the room by its slider, and for the headphones also by its Cue.
    let (mut again, mut cued_again) = (false, false);
    let mut heard: [Vec<Frame>; 2] = Default::default();
    // For each block, how much louder than one track the note was.
    let mut loud = Vec::new();
    // The last frame at which each Cue was on. It fades out as the slider does (rule 6).
    let mut cued = [None::<u64>; 2];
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
            loud.push(louder(&worlds[0]));
            for (phones, heard) in heard.iter_mut().enumerate() {
                // 0 dB is one track at full volume, so what comes out is doubled.
                heard.extend(
                    worlds[0].out.as_chunks::<4>().0.iter().map(|f| [f[2 * phones] * 2.0, f[2 * phones + 1] * 2.0]),
                );
            }
        }
        let [one, two, three] = &worlds[..] else { continue };
        assert_eq!((one.t, one.made), (two.t, two.made), "both runs have the same hands");
        let mut other = false;
        for channel in 0..2 {
            if one.made.open && one.at(mixer_core::Control::Cue(mixer_core::Channel::ALL[channel])) != 0.0 {
                cued[channel] = Some(one.frames);
            }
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
            other = true;
            // The headphones heard it, and their limiter remembers that for up to 2.5 s (rule 73).
            if cued[channel].is_some_and(|last| one.frames <= last + world::FOLLOWS + block) {
                uncued = one.frames + 3 * u64::from(RATE);
            }
        }
        let cues = mixer_core::Channel::ALL.map(|channel| one.at(mixer_core::Control::Cue(channel)) != 0.0);
        for (same, cue) in same.iter().zip(cues) {
            // What is still in the EQ is heard when Cue comes on.
            if *same < World::quiet_frames() && cue {
                uncued = one.frames + 3 * u64::from(RATE);
            }
            cued_again |= *same < u64::MAX / 4 && cue;
        }
        if other && compared {
            sums.others += block * S / u64::from(RATE);
            sums.phones += if one.frames > uncued { block * S / u64::from(RATE) } else { 0 };
        }
        // How long ago each channel last had another sound, for whoever reads the line of a failure.
        let ago = || {
            let ms = |same: u64| same * 1_000 / u64::from(RATE);
            same.map(|same| if same > u64::MAX / 4 { "never".into() } else { format!("{} ms ago", ms(same)) })
        };
        let room = || differ(&one.out, &two.out, false, again);
        if compared && room().next().is_some() {
            judges[0].find(Rule::Room, t, || {
                let shut = one.shut.map(|s| s.is_some());
                format!("{shut:?} are closed. Another sound in A and B: {:?}. {}", ago(), tell(room()))
            });
        }
        let phones = || differ(&one.out, &two.out, true, again || cued_again);
        if compared && one.frames > uncued && phones().next().is_some() {
            judges[0].find(Rule::Uncued, t, || {
                format!("Cue of A and B: {cues:?}. Another sound in them: {:?}. {}", ago(), tell(phones()))
            });
        }
        let hands = || differ(&one.out, &three.out, false, false);
        if hands().next().is_some() {
            judges[0].find(Rule::Headphones, t, || {
                format!("{} ms after the hands differ. {}", (t.saturating_sub(alone)) / MS, tell(hands()))
            });
        }
        if t > alone {
            sums.hands += block * S / u64::from(RATE);
        }
    }
    if kind == Kind::Notes {
        for heard in &heard {
            // The first moments belong to the start, where the outputs rise from silence and Cue is pressed.
            let (over, db, frame) = loudest(heard, &loud, worlds[0].plan.block);
            (sums.click, sums.over) = (sums.click.max(db), sums.over.max(over));
            if over > 0.0 {
                let at = frame as u64 * S / u64::from(RATE);
                judges[0].find(Rule::Click, at, || {
                    format!("{db:.1} dB, {over:.1} over its limit. {}", worlds[0].plan.tell(at))
                });
            }
        }
    }
    sums.time = long;
    sums.runs = long * worlds.len() as u64;
    sums.twins = u64::from(kind == Kind::Everything);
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

/// How many dB the note in this channel is louder than one track, after Gain and the EQ, as rules 11 and 22 have it. The note
/// lies below 200 Hz, so only Low counts. Never below 0.
fn louder(world: &World) -> f64 {
    let channel = mixer_core::Channel::ALL[world.plan.note.0];
    let way = |control| {
        let place = f64::from(world.at(control));
        ((place.abs() - 0.02) / 0.97).clamp(0.0, 1.0).copysign(place)
    };
    let [gain, low] = [mixer_core::Control::Gain(channel), mixer_core::Control::Low(channel)].map(way);
    let db = |way: f64, most: f64, least: f64| if way > 0.0 { way * most } else { way * -least };
    (db(gain, 9.0, -26.0) + db(low, 6.0, -24.0)).max(0.0)
}

/// The loudest click against its limit: how far it is over it, how loud it is, and its frame.
fn loudest(heard: &[Frame], louder: &[f64], block: usize) -> (f64, f64, usize) {
    let from = RATE as usize * 3 / 2;
    let mut worst = (f64::NEG_INFINITY, f64::NEG_INFINITY, 0);
    for piece in (from..heard.len()).step_by(PIECE) {
        let (first, last) = (piece.max(from + MORE) - MORE, (piece + PIECE + MORE).min(heard.len()));
        let found = click(&heard[first..last], RATE);
        let allowed = louder[first / block..last.div_ceil(block)].iter().fold(0.0, |a: f64, b| a.max(*b));
        let over = found.db - CLICK - allowed;
        if over > worst.0 {
            worst = (over, found.db, first + found.frame);
        }
    }
    worst
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|n| n.parse().ok())
}

/// Evenings from this number on, as many as there are or for as long as somebody wants.
fn many(first: u64, count: u64, minutes: Option<u64>) -> Sums {
    let (next, sums, start) = (AtomicU64::new(first), Mutex::new((Sums::new(), Vec::new())), Instant::now());
    let lost = number("LONG_LOST").is_some();
    let (threads, step) = (number("LONG_THREADS").unwrap_or(2), number("LONG_STEP").unwrap_or(1).max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(step, Ordering::Relaxed);
                    let over =
                        minutes.map_or(seed >= first + count * step, |m| start.elapsed() > Duration::from_secs(m * 60));
                    if over || sums.lock().is_ok_and(|sums| sums.1.len() > 10) {
                        return;
                    }
                    if lost && !Plan::new(seed, kind(seed), false).loses_at_a_stop() {
                        continue;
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
    // A few evenings that somebody asked for prove less, and don't need to.
    if sums.twins >= 10 {
        let each = |time: u64| time as f64 / 1e6 / sums.twins as f64;
        assert!(each(sums.others) > 6.0, "the room was compared with another sound for {:.1} s", each(sums.others));
        assert!(each(sums.phones) > 1.0, "the headphones were compared for {:.1} s", each(sums.phones));
        assert!(each(sums.hands) > 4.0, "other hands were there for {:.1} s", each(sums.hands));
        assert!(sums.early * 20 <= sums.twins, "{} of {} twins stopped comparing", sums.early, sums.twins);
    }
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
        (Wrong::OldFirst, Rule::Old, Kind::Everything),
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
        (Wrong::Leaps, Rule::Faster, Kind::Everything),
        (Wrong::NoWalk, Rule::Walk, Kind::Everything),
    ];
    let next = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..number("LONG_THREADS").unwrap_or(2) {
            s.spawn(|| {
                while let Some((wrong, rule, kind)) = faults.get(next.fetch_add(1, Ordering::Relaxed) as usize).copied()
                {
                    // This one needs a slider that is open only while the program stands still. 1 evening in 120 has that.
                    let first = if wrong == Wrong::OldFirst { 90 } else { 0 };
                    let found = (first..first + 30).find_map(|seed| {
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
