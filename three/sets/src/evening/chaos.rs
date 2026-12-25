//! A set that no DJ plays: the hands and the failures do anything at any moment, also many things at once. It finds what
//! nobody thought of. The sets of a real DJ are in [`crate::plan`].

use crate::dice::Dice;
use crate::plan::{Failure, Life, Plan, Turn, What, Who};
use mixer_core::{Channel, Control};

/// How much goes wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// Nothing.
    Calm,
    /// So many failures an hour, of every kind.
    Often(f64),
    /// Only this, every ten seconds or so.
    Only(What),
}

const FAILURES: [What; 13] = [
    What::Crash(Who::Player(Channel::A)),
    What::Crash(Who::Player(Channel::B)),
    What::Crash(Who::Mixer),
    What::Freeze(Who::Player(Channel::A)),
    What::Freeze(Who::Player(Channel::B)),
    What::Freeze(Who::Mixer),
    What::Cable(Channel::A),
    What::Cable(Channel::B),
    What::Card,
    What::CardStalls,
    What::Hands,
    What::Busy,
    What::Disk,
];

/// How long it lasts: mostly around the times at which the mixer changes its mind, sometimes long.
fn lasts(dice: &mut Dice, what: What) -> f64 {
    match (what, dice.below(6)) {
        (What::Busy, _) => dice.between(0.5, 5.0),
        (What::Crash(_), 0..=3) => dice.between(0.3, 3.0),
        (_, 0) => dice.between(0.001, 0.02),
        (_, 1) => dice.between(0.02, 0.09),
        (_, 2) => dice.between(0.09, 0.3),
        (_, 3) => *dice.one_of(&[0.05, 0.1, 0.15, 0.2, 0.25]),
        (_, 4) => dice.between(0.3, 3.0),
        _ => dice.between(3.0, 12.0),
    }
}

fn failures(dice: &mut Dice, seconds: f64, how: How) -> Vec<Failure> {
    let between = match how {
        How::Calm => return Vec::new(),
        How::Often(per_hour) => 3600.0 / per_hour.max(0.01),
        How::Only(_) => 25.0,
    };
    let (mut all, mut at) = (Vec::new(), between * dice.between(0.2, 1.0));
    while at < seconds {
        let what = if let How::Only(what) = how { what } else { *dice.one_of(&FAILURES) };
        // A loose plug, and two things at once.
        let times = if dice.chance(0.1) { 8 } else { 1 };
        for _ in 0..times {
            let lasts = lasts(dice, what);
            let lasts = if times > 1 { lasts.min(0.3) } else { lasts };
            all.push(Failure { at, lasts, what, moment: "any".into() });
            at += lasts + dice.between(0.0, 0.3);
        }
        if let (How::Often(_), true) = (how, dice.chance(0.3)) {
            continue;
        }
        at += between * 2.0 * dice.unit();
    }
    all
}

/// One player, from each crash to the next start.
fn lives(failures: &mut Vec<Failure>, channel: Channel, seconds: f64) -> Vec<Life> {
    let (mut lives, mut at) = (Vec::new(), 0.5);
    let life = |at, until| Life { at, until, first: 0, steps: Vec::new() };
    failures.retain(|failure| {
        if failure.what != What::Crash(Who::Player(channel)) {
            return true;
        }
        // A program that isn't there can't crash.
        if failure.at < at + 0.1 {
            return false;
        }
        lives.push(life(at, failure.at));
        at = failure.at + failure.lasts;
        true
    });
    if at < seconds {
        lives.push(life(at, seconds));
    }
    lives
}

/// Slow and fast hands on everything. Sliders are closed for as long as they are open.
fn turns(dice: &mut Dice, seconds: f64) -> Vec<Turn> {
    use Channel::{A, B};
    let mut turns = vec![
        Turn { at: 0.2, control: Control::Main, value: 1.0 },
        Turn { at: 0.2, control: Control::Phones, value: 0.8 },
        Turn { at: 0.3, control: Control::Slider(A), value: 1.0 },
    ];
    let mut now = [0.0_f32; Control::ALL.len()];
    let mut at = 1.0;
    while at < seconds {
        let often = [
            Control::Slider(A),
            Control::Slider(B),
            Control::Slider(A),
            Control::Slider(B),
            Control::Slider(A),
            Control::Slider(B),
            Control::Cue(A),
            Control::Cue(B),
            Control::Blend,
            Control::Echo(A),
            Control::Echo(B),
        ];
        let control = if dice.chance(0.6) { *dice.one_of(&often) } else { *dice.one_of(&Control::ALL) };
        // The main volume goes down only for a moment, because otherwise nothing could be heard.
        let (low, middle, high) = control.range();
        let anywhere = dice.between(f64::from(low), f64::from(high)) as f32;
        let to = match control {
            Control::Main => *dice.one_of(&[1.0, 1.0, 1.0, 0.5, 0.0]),
            Control::Blend => *dice.one_of(&[0.0, 0.0, 0.0, 0.5, 1.0]),
            Control::Slider(_) => *dice.one_of(&[0.0, 0.0, 0.0, 1.0, 1.0, anywhere]),
            _ => *dice.one_of(&[low, middle, middle, high, anywhere]),
        };
        let place = Control::ALL.iter().position(|one| *one == control).unwrap_or(0);
        let steps = if control.is_switch() || dice.chance(0.4) { 1 } else { dice.below(200) + 2 };
        for step in 1..=steps {
            let value = if step == steps { to } else { now[place] + (to - now[place]) * step as f32 / steps as f32 };
            turns.push(Turn { at, control, value });
            at += 0.01;
        }
        now[place] = to;
        at += dice.between(0.0, 1.0) * dice.between(0.0, 6.0);
    }
    turns
}

pub fn plan(seed: u64, seconds: f64, how: How) -> Plan {
    let mut dice = Dice::of(seed, "chaos");
    let mut failures = failures(&mut dice, seconds, how);
    let lives = Channel::ALL.map(|channel| lives(&mut failures, channel, seconds));
    // What a clock of a computer does: some hundredths of a thousandth apart, and slowly warmer.
    let drifts = [0, 1, 2].map(|_| {
        let (mut at, mut ppm) = (0.0, dice.between(-120.0, 120.0));
        let mut drift = vec![(0.0, ppm)];
        while at + 60.0 < seconds {
            at += dice.between(60.0, 900.0);
            ppm = (ppm + dice.between(-15.0, 15.0)).clamp(-150.0, 150.0);
            drift.push((at, ppm));
        }
        drift
    });
    let turns = turns(&mut dice, seconds);
    Plan { seed, seconds, songs: Vec::new(), lives, turns, failures, drifts, diary: Vec::new() }
}
