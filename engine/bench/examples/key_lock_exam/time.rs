//! How long the slowest block takes in a deck, and what memory a machine asks for.

use crate::{Player, Way, memory};
use deck_bench::measure::stretch::second::{Case, LINES, Observation, Part, Zone, line};
use deck_bench::measure::stretch::{Driver, Ride};
use deck_bench::run::{Script, slowest};
use deck_core::{Beats, Engine, Frame, Loaded, MakeStretch, Press, SILENCE, Stretch, Track};
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TRACK: u32 = 44_100;

/// The loudest and fullest song, because a machine may need more time where more happens.
fn track() -> Vec<Frame> {
    Case { part: Part::Loud, seed: 1, which: 0, percent: Some(0.0), rate: TRACK }.prepare().track
}

fn observed(name: &str, value: f64, what: String) -> Observation {
    Observation { line: line(name), zone: Zone::Near, value, what }
}

/// The slowest block with this machine, in percent of its time. Without one, the deck plays like a record.
fn blocks(make: Option<MakeStretch>, track: &[Frame], card: u32, block: usize) -> f64 {
    let at = |seconds: f64| (seconds * f64::from(card)) as u64;
    let script = Script::new(at(1.2).next_multiple_of(block as u64))
        .press(0, Press::Load(Loaded { track: Track::from_frames(TRACK, track), beats: Arc::new(Beats::default()) }))
        .press(0, Press::KeyLock(make.is_some()))
        .press(0, Press::Tempo(0.08))
        .press(0, Press::Play)
        .press(at(0.7), Press::Tempo(-0.05));
    slowest(&|| Box::new(Engine::with_key_lock(card, make)), &script, block, card, 5).share * 100.0
}

pub fn measure(player: &Player) -> Vec<Observation> {
    let make = match player.way {
        Way::Machine(make) => Some(make),
        Way::Record => None,
        Way::Perfect => return Vec::new(),
    };
    let track = track();
    let mut found = Vec::new();
    for card in [44_100, 48_000, 96_000, 192_000] {
        let name = if card < 50_000 { "time: slowest block, normal cards" } else { "time: slowest block, fast cards" };
        for block in [64, 256] {
            found.push(observed(name, blocks(make, &track, card, block), format!("{card} Hz, blocks of {block}")));
        }
        // What a C++ library reserves is only seen on Linux.
        if let Some(make) = make.filter(|_| memory::SEES_ALL) {
            found.extend(memory_of(make, &track, card));
        }
    }
    // The table shows only the slowest one.
    let times = found.iter().filter(|o| LINES[o.line].unit == "%").map(|o| format!("{}: {:.1}%", o.what, o.value));
    println!("{}: {}", player.name, times.collect::<Vec<_>>().join(", "));
    found
}

fn memory_of(make: MakeStretch, track: &Vec<Frame>, card: u32) -> [Observation; 2] {
    let mut machine = None;
    let bytes = memory::bytes(|| machine = Some(make(card)));
    let mut machine = machine.expect("it was just made");
    let ride = Ride::steady(0.0, 5.0);
    let mut driver = Driver::new(machine.as_mut(), track, &ride);
    let mut asked = 0;
    for _ in 0..400 {
        driver.next(&mut |grain| asked += memory::count(grain));
    }
    [
        observed("memory: reserved", bytes as f64 / 1e6, format!("{card} Hz")),
        observed("memory: asked for while it plays", asked as f64, format!("{card} Hz")),
    ]
}

/// A machine with two planted faults: it is slow, and it asks for memory while it plays.
struct Slow(Vec<u8>);

impl Stretch for Slow {
    fn hop(&self) -> usize {
        256
    }
    fn reach(&self) -> usize {
        256
    }
    fn behind(&self) -> usize {
        0
    }
    fn lead(&self) -> usize {
        0
    }
    fn begin(&mut self) {}
    fn grain(&mut self, _: &[Frame], _: usize, out: &mut [Frame]) {
        // Longer than a block of 64 lasts at any rate.
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_micros(1500) {
            std::hint::spin_loop();
        }
        black_box(&self.0);
        out.fill(SILENCE);
    }
}

/// Whether the exam finds a machine that is slow and one that holds too much memory.
pub fn check() -> bool {
    let make: MakeStretch = |_| Box::new(Slow(vec![1; 30_000_000]));
    let track = track();
    let [reserved, asked] = memory_of(
        |_| {
            struct Asks(Slow);
            impl Stretch for Asks {
                fn hop(&self) -> usize {
                    self.0.hop()
                }
                fn reach(&self) -> usize {
                    self.0.reach()
                }
                fn behind(&self) -> usize {
                    0
                }
                fn lead(&self) -> usize {
                    0
                }
                fn begin(&mut self) {}
                fn grain(&mut self, _: &[Frame], _: usize, out: &mut [Frame]) {
                    black_box(vec![0_u8; 100]);
                    out.fill(SILENCE);
                }
            }
            Box::new(Asks(Slow(vec![1; 30_000_000])))
        },
        &track,
        48_000,
    );
    let time = |card, block, name| observed(name, blocks(Some(make), &track, card, block), String::new());
    let found = [
        time(44_100, 256, "time: slowest block, normal cards"),
        time(192_000, 256, "time: slowest block, fast cards"),
        reserved,
        asked,
    ];
    let mut right = true;
    for o in found {
        let line = &LINES[o.line];
        let fails = o.value > line.limit;
        right &= fails;
        println!(
            "{:14} a slow machine that takes 30 MB: {} {:.1}",
            if fails { "found" } else { "NOT FOUND" },
            line.name,
            o.value
        );
    }
    right
}
