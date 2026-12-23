//! The rows "Clicks" and "Nudge, clicks" of `engine/SPEC.md`: low notes under slow and fast turns of the edge and both
//! nudge keys, with and without key lock, at 44.1, 48 and 96 kHz. What appears above 3 kHz was made by the deck. The
//! target is below -80 dB. With key lock it is -75 dB on cards up to 48 kHz, and -70 dB on faster ones. Around a start
//! that comes during a nudge, and only there, it is -60 dB.
//!
//! Each test first checks that the deck was really nudged: a deck that ignores the keys has no clicks either.

mod jump_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_core::{Press, Wheel};
use jump_reference::tools::*;

const CARDS: [u32; 3] = [44_100, 48_000, 96_000];

/// Seconds as output frames.
fn at(rate: u32, seconds: f64) -> u64 {
    (seconds * f64::from(rate)).round() as u64
}

fn notes(rate: u32, lock: bool, tempo: f64, seconds: f64) -> Script {
    let frames = rate as usize * 6;
    let track = load(rate, &soft_low_notes(rate, frames, 0), &steady(f64::from(rate) * 0.484, frames));
    Script::new(at(rate, seconds))
        .on_wheel(Wheel::JOG)
        .press(0, track)
        .press(0, Press::KeyLock(lock))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Play)
}

/// Turns the edge there and back: `wide` seconds of music each way, `often` times a second.
fn there_and_back(mut script: Script, rate: u32, wide: f64, often: f64, from: f64, to: f64) -> Script {
    let steps = ((to - from) * 1000.0) as u32;
    for k in 0..=steps {
        let t = f64::from(k) / 1000.0;
        let gone = wide * (1.0 - (std::f64::consts::TAU * often * t).cos()) / 2.0;
        script = script.nudge(at(rate, from + t), gone);
    }
    script
}

/// The start of [`together`], in seconds. Cuts must stay 10 ms away from it (see [`measure::click`]).
const START: f64 = 1.45;
const AROUND: f64 = 0.03;

/// The row "Nudge, clicks", away from a start.
fn limit(rate: u32, lock: bool) -> f64 {
    match (lock, rate) {
        (false, _) => -80.0,
        (true, ..=48_000) => -75.0,
        (true, _) => -70.0,
    }
}

/// Every wrong thing is printed, and then the test stops: one run tells all of it.
struct Found(Vec<String>);

impl Found {
    /// `start` is a start during a nudge, in seconds. The sound around it is judged alone, with its own limit.
    fn look(&mut self, what: &str, rate: u32, limit: f64, start: Option<f64>, recording: &Recording) {
        let (low, high) = recording.blocks.iter().fold((9.0_f64, 0.0_f64), |(low, high), block| {
            let speed = block.status.speed;
            (if speed > 0.0 { low.min(speed) } else { low }, high.max(speed))
        });
        if high - low < 0.01 {
            self.0.push(format!("{what}: the speed stays between {low} and {high}, so there was no nudge"));
        }
        let all = recording.sound.len();
        let parts = match start.map(|start| [start - AROUND, start + AROUND].map(|cut| at(rate, cut) as usize)) {
            Some([from, to]) => vec![(0, from, limit), (from, to, -60.0), (to, all, limit)],
            None => vec![(0, all, limit)],
        };
        for (from, to, limit) in parts {
            let click = measure::click(&recording.sound[from..to], rate);
            let when = (from + click.frame) as f64 / f64::from(rate);
            println!("{what}: {:.1} dB at {when:.3} s, limit {limit}, speeds {low:.3} to {high:.3}", click.db);
            if click.db >= limit {
                self.0.push(format!("{what}: {:.1} dB at {when:.3} s, and the limit is {limit}", click.db));
            }
        }
    }

    fn stop(self) {
        assert!(self.0.is_empty(), "\n{}", self.0.join("\n"));
    }
}

fn each(make: Make, tell: &str, start: Option<f64>, scripts: &dyn Fn(u32, bool, f64) -> Vec<(String, Script)>) {
    let mut found = Found(Vec::new());
    for rate in CARDS {
        for lock in [false, true] {
            // The reference deck has no key lock.
            if lock && tell == "reference" {
                continue;
            }
            for tempo in [0.0, 0.06] {
                for (what, script) in scripts(rate, lock, tempo) {
                    let recording = run(&mut *make(rate), &script, &Blocks::Same(256));
                    let name = if lock { "key lock" } else { "no key lock" };
                    let what = format!("{what}, {rate} Hz, {name}, tempo {tempo}");
                    found.look(&what, rate, limit(rate, lock), start, &recording);
                }
            }
        }
    }
    found.stop();
}

/// 2%, 4% and the most, down and up again, and one key straight after the other.
fn keys(rate: u32, lock: bool, tempo: f64) -> Vec<(String, Script)> {
    let mut script = notes(rate, lock, tempo, 2.2);
    for (i, bend) in [0.02, 0.0, -0.04, 0.0, 0.16, -0.16, 0.0, 0.02, -0.02, 0.0].into_iter().enumerate() {
        script = script.press(at(rate, 0.2 + 0.19 * i as f64), Press::Bend(bend));
    }
    vec![("keys".into(), script)]
}

fn turns(rate: u32, lock: bool, tempo: f64) -> Vec<(String, Script)> {
    // Slow, usual, quick, and more than the limit of half the speed: 40 ms of music 5 times a second is 0.63.
    [(0.02, 0.5), (0.03, 2.0), (0.01, 6.0), (0.04, 5.0)]
        .into_iter()
        .map(|(wide, often)| {
            let script = there_and_back(notes(rate, lock, tempo, 1.6), rate, wide, often, 0.2, 1.4);
            (format!("a turn of {wide} s, {often} times a second"), script)
        })
        .collect()
}

/// With a loop, both kinds of nudge together, and a start and a stop.
fn together(rate: u32, lock: bool, tempo: f64) -> Vec<(String, Script)> {
    let script = notes(rate, lock, tempo, 2.4)
        .press(0, Press::Quantize(true))
        .press(at(rate, 0.3), Press::LoopBeats(0.5))
        .press(at(rate, 0.5), Press::Bend(0.04))
        .press(at(rate, 1.1), Press::Tempo(-0.02))
        .press(at(rate, 1.3), Press::Play)
        .press(at(rate, START), Press::Play)
        .press(at(rate, 1.7), Press::Bend(0.0));
    vec![("a loop, a key, a turn, a stop and a start".into(), there_and_back(script, rate, 0.02, 1.5, 0.4, 2.2))]
}

#[test]
fn reference_deck_keys_make_no_click() {
    each(reference, "reference", None, &keys);
}

#[test]
fn reference_deck_turns_make_no_click() {
    each(reference, "reference", None, &|rate, lock, tempo| {
        if rate == 44_100 { turns(rate, lock, tempo) } else { Vec::new() }
    });
}

#[test]
fn real_deck_keys_make_no_click() {
    each(with_key_lock, "engine", None, &keys);
}

#[test]
fn real_deck_turns_make_no_click() {
    each(with_key_lock, "engine", None, &turns);
}

#[test]
fn real_deck_everything_together_makes_no_click() {
    each(with_key_lock, "engine", Some(START), &together);
}
