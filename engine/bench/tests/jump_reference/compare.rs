//! Plays a plan on the reference deck and on another one, and finds the first difference.

use super::tools::{load_track, soft_low_notes};
use super::{Event, Reference};
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_core::{Beats, Deck, Frame, Nudge, Press, State, Status, Track, Wheel};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

/// A script that can be printed, made shorter and played again.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub rate: u32,
    pub wheel: Wheel,
    /// The length of the blend of a loop, in milliseconds. `None` leaves it as it is (rule 31).
    pub blend: Option<f64>,
    pub tracks: Vec<TrackPlan>,
    pub presses: Vec<PressPlan>,
    pub nudges: Vec<Nudge>,
    pub rates: Vec<(u64, u32)>,
    pub frames: u64,
}

/// Low notes that start and stop softly.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackPlan {
    pub rate: u32,
    pub frames: usize,
    /// Two tracks with another number here sound different.
    pub skip: usize,
    pub beats: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressPlan {
    pub what: What,
    pub at: u64,
    pub heard: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    Load(usize),
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    Tempo(f64),
    KeyLock(bool),
    LoopBeats(f64),
    LoopHalve,
    LoopDouble,
    Jump(f64),
    Bend(f64),
}

/// The sound of each track of a plan. Making it takes longer than playing it, so it is made once.
pub struct Sounds {
    tracks: Vec<Arc<Track>>,
}

impl Sounds {
    pub fn of(plan: &Plan) -> Sounds {
        let make = |one: &TrackPlan| Track::from_frames(one.rate, &soft_low_notes(one.rate, one.frames, one.skip));
        Sounds { tracks: plan.tracks.iter().map(make).collect() }
    }
}

fn script(plan: &Plan, sounds: &Sounds) -> Script {
    let mut script = Script::new(plan.frames).on_wheel(plan.wheel);
    for press in &plan.presses {
        let what = match press.what {
            What::Load(i) => load_track(sounds.tracks[i].clone(), Beats::new(plan.tracks[i].beats.iter().copied())),
            What::Play => Press::Play,
            What::CueDown => Press::CueDown,
            What::CueUp => Press::CueUp,
            What::Quantize(on) => Press::Quantize(on),
            What::LoopIn => Press::LoopIn,
            What::LoopOut => Press::LoopOut,
            What::LoopExit => Press::LoopExit,
            What::Tempo(to) => Press::Tempo(to),
            What::KeyLock(on) => Press::KeyLock(on),
            What::LoopBeats(beats) => Press::LoopBeats(beats),
            What::LoopHalve => Press::LoopHalve,
            What::LoopDouble => Press::LoopDouble,
            What::Jump(beats) => Press::Jump(beats),
            What::Bend(to) => Press::Bend(to),
        };
        script = script.press_heard(press.at, press.heard, what);
    }
    script.nudges = plan.nudges.clone();
    script.rates = plan.rates.clone();
    script
}

/// What the reference deck says about a plan.
pub struct Wanted {
    /// Each output frame, and how close another right deck must be.
    pub sound: Vec<(Frame, f32)>,
    /// Just before each output frame, and after the last one.
    pub statuses: Vec<Status>,
    pub deck: Reference,
}

impl Wanted {
    pub fn reached(&self) -> impl Iterator<Item = Event> {
        Event::ALL.into_iter().filter(|event| self.deck.reached(*event))
    }
}

pub fn wanted(plan: &Plan, sounds: &Sounds) -> Wanted {
    let script = script(plan, sounds);
    let mut deck = Reference::new(plan.rate);
    deck.set_wheel(plan.wheel);
    if let Some(ms) = plan.blend {
        deck.set_loop_blend(ms);
    }
    let mut presses = script.presses.into_iter().peekable();
    let mut nudges = script.nudges.into_iter().peekable();
    let mut rates = script.rates.into_iter().peekable();
    let mut sound = Vec::with_capacity(plan.frames as usize);
    let mut statuses = vec![deck.told()];
    for n in 0..plan.frames {
        while let Some((_, rate)) = rates.next_if(|rate| rate.0 <= n) {
            deck.set_rate(rate);
        }
        while let Some(press) = presses.next_if(|press| press.at <= n) {
            assert!(deck.press(press).is_ok(), "the reference deck refused a press");
        }
        while let Some(nudge) = nudges.next_if(|nudge| nudge.at <= n) {
            assert!(deck.nudge(nudge).is_ok(), "the reference deck refused a report");
        }
        sound.push(deck.step_frame());
        statuses.push(deck.told());
    }
    for (from, until) in deck.open_parts().to_vec() {
        for n in from..until.min(plan.frames) {
            sound[n as usize].1 = f32::INFINITY;
        }
    }
    Wanted { sound, statuses, deck }
}

pub fn record(plan: &Plan, sounds: &Sounds, make: &dyn Fn(u32) -> Box<dyn Deck>, blocks: &Blocks) -> Recording {
    let mut deck = make(plan.rate);
    if let Some(ms) = plan.blend {
        deck.set_loop_blend(ms);
    }
    run(&mut *deck, &script(plan, sounds), blocks)
}

fn status_differs(got: &Status, wanted: &Status, nudged: bool) -> Option<String> {
    let exact = |s: &Status| (s.frame, s.state, s.track, s.cue, s.quantize, s.tempo, s.key_lock, s.mark);
    let rest = |s: &Status| (s.hand, s.slip, s.ghost, s.missing, s.looping.map(|on| on.start));
    // Written so that a number that isn't one is different.
    let near = |a: f64, b: f64, most: f64| (a - b).abs() <= most;
    let both = |a: Option<f64>, b: Option<f64>, most: f64| match (a, b) {
        (Some(a), Some(b)) => near(a, b, most),
        (a, b) => a.is_none() && b.is_none(),
    };
    let length = |s: &Status| s.looping.map(|on| on.length);
    let (place, speed) = if nudged { (5e-3, 5e-3) } else { (1e-4, 1e-6) };
    let empty = wanted.state == State::Empty && got.state == State::Empty;
    let same = exact(got) == exact(wanted)
        && rest(got) == rest(wanted)
        && both(length(got), length(wanted), 1e-6)
        && both(got.loop_beats, wanted.loop_beats, 1e-9)
        && near(got.position, wanted.position, place)
        && near(got.speed, wanted.speed, speed);
    // Rule 9: a paused place is a whole frame.
    let whole = wanted.state != State::Paused || got.position == wanted.position;
    (!empty && !(same && whole)).then(|| format!("the status is\n  {got:?}\nand should be\n  {wanted:?}"))
}

/// The first thing that a recording does in another way than the reference deck.
fn first_difference(plan: &Plan, sounds: &Sounds, wanted: &Wanted, got: &Recording) -> Option<String> {
    let mut found: Option<(u64, String)> = None;
    for (n, (one, (right, tolerance))) in got.sound.iter().zip(&wanted.sound).enumerate() {
        let sane = one.iter().all(|side| side.is_finite() && side.abs() < 8.0);
        let near = (0..2).all(|side| (one[side] - right[side]).abs() <= tolerance.max(1e-20));
        if !sane || !near {
            found = Some((n as u64, format!("output frame {n} is {one:?}, and should be {right:?} to {tolerance}")));
            break;
        }
    }
    for block in &got.blocks {
        let end = block.status.frame;
        if found.as_ref().is_some_and(|found| found.0 < end) {
            break;
        }
        if let Some(what) = status_differs(&block.status, &wanted.statuses[end as usize], !plan.nudges.is_empty()) {
            found = Some((end, what));
            break;
        }
    }
    if let Some((_, what)) = found {
        return Some(what);
    }
    // Rule 23: every track but the last one comes back once, in order, when its last fall is over.
    let loads: Vec<(usize, u64)> = plan
        .presses
        .iter()
        .filter(|press| press.at < plan.frames)
        .filter_map(|press| if let What::Load(i) = press.what { Some((i, press.at)) } else { None })
        .collect();
    let old = &loads[..loads.len().saturating_sub(1)];
    let least = loads.iter().skip(1).filter(|next| next.1 + u64::from(plan.rate) / 20 < plan.frames).count();
    let back = (least..=old.len()).contains(&got.returned.len())
        && got.returned.iter().zip(old).all(|(loaded, load)| loaded.track.same(&sounds.tracks[load.0]));
    (!back).then(|| format!("{} tracks came back, and {} should have, in order", got.returned.len(), old.len()))
}

/// What the reference deck says, and what `make` does in another way.
pub fn difference(
    plan: &Plan,
    sounds: &Sounds,
    make: &dyn Fn(u32) -> Box<dyn Deck>,
    block: usize,
) -> (Wanted, Option<String>) {
    let wanted = wanted(plan, sounds);
    let recording = record(plan, sounds, make, &Blocks::Same(block));
    let found = first_difference(plan, sounds, &wanted, &recording);
    (wanted, found)
}

/// Like [`difference`], and a deck that stops with an error is different too. `None` when the plan is open.
pub fn fault(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> Option<String> {
    let sounds = Sounds::of(plan);
    match catch_unwind(AssertUnwindSafe(|| difference(plan, &sounds, make, block))) {
        Ok((wanted, found)) => found.filter(|_| wanted.deck.unsure().is_none()),
        Err(why) => {
            let text = why.downcast_ref::<String>().cloned();
            let text = text.or_else(|| why.downcast_ref::<&str>().map(|s| (*s).to_string()));
            Some(format!("it stopped: {}", text.unwrap_or_default()))
        }
    }
}

/// The first status that differs, with the sound left out: key lock changes the sound and nothing else (rule 48).
pub fn status_fault(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> Option<String> {
    let sounds = Sounds::of(plan);
    let mut wanted = wanted(plan, &sounds);
    if wanted.deck.unsure().is_some() {
        return None;
    }
    wanted.sound.iter_mut().for_each(|one| one.1 = f32::INFINITY);
    let recording = record(plan, &sounds, make, &Blocks::Same(block));
    first_difference(plan, &sounds, &wanted, &recording)
}

/// Makes a plan shorter as long as it still fails. After 400 tries it is short enough to read.
pub fn smallest(mut plan: Plan, fails: &dyn Fn(&Plan) -> bool) -> Plan {
    let mut tries = 400;
    let mut keep = |plan: &mut Plan, less: Plan| {
        if tries == 0 {
            return false;
        }
        tries -= 1;
        let still = fails(&less);
        if still {
            *plan = less;
        }
        still
    };
    loop {
        let before = plan.clone();
        for frames in [plan.frames / 2, plan.frames * 3 / 4, plan.frames * 19 / 20] {
            let less = Plan { frames, ..plan.clone() };
            if keep(&mut plan, less) {
                break;
            }
        }
        for i in (1..plan.presses.len()).rev() {
            let mut less = plan.clone();
            less.presses.remove(i);
            keep(&mut plan, less);
        }
        // Turns have many reports, so first large parts of them go.
        let mut part = plan.nudges.len();
        while part > 0 {
            for from in (0..plan.nudges.len()).step_by(part).rev() {
                let mut less = plan.clone();
                less.nudges.drain(from..(from + part).min(plan.nudges.len()));
                keep(&mut plan, less);
            }
            part /= 2;
        }
        if plan == before {
            return plan;
        }
    }
}

/// Stops the test when `make` differs from the reference deck. Says whether the rules give one answer for this plan.
#[track_caller]
pub fn same(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize, what: &str) -> bool {
    same_with(plan, &Sounds::of(plan), make, block, what)
}

/// [`same`], for many plans on the same tracks.
#[track_caller]
pub fn same_with(plan: &Plan, sounds: &Sounds, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize, what: &str) -> bool {
    let (wanted, found) = difference(plan, sounds, make, block);
    if wanted.deck.unsure().is_some() {
        return false;
    }
    if let Some(found) = found {
        panic!("{what}: {found}\n{:?}\n{:?}", plan.presses, plan.nudges);
    }
    true
}
