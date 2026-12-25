//! Between two blocks of the card nothing is reserved or freed: rule 1 of `engine/SPEC.md`.
#![allow(clippy::disallowed_macros)]

use deck_bench::guard::forbid;
use mixer_card::card::{Card, Facts, Fault, Format};
use mixer_card::guard::Quiet;
use mixer_card::worker::{Event, Order, TRACKS, Worker};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Brings silence.
struct Silent(Facts, u64);

impl Card for Silent {
    fn facts(&self) -> &Facts {
        &self.0
    }
    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        self.1 += 1;
        input.fill(0.0);
        // A gap now and then belongs to it.
        if self.1.is_multiple_of(5_000) { Err(Fault::Gap) } else { Ok(self.0.block) }
    }
    fn write(&mut self, _: Quiet<'_>) -> Result<(), Fault> {
        Ok(())
    }
    fn again(&mut self) -> bool {
        true
    }
    fn gaps(&self) -> [u64; 2] {
        [self.1 / 5_000; 2]
    }
    fn now(&self) -> u64 {
        self.1 * 128 * 1_000_000 / 48
    }
}

#[test]
fn nothing_is_reserved_between_two_blocks() {
    let facts = Facts {
        name: "silence".into(),
        usb: String::new(),
        ins: 4,
        outs: 4,
        block: 128,
        blocks: 3,
        format: Format::S32,
        volumes: vec![],
        other: true,
    };
    let (mut worker, link) = Worker::new(Box::new(Silent(facts, 0)), Arc::default());
    let send = |order| link.orders.send(order).unwrap();
    for _ in 0..3 {
        send(Order::Room(Vec::with_capacity(TRACKS * 24_000)));
    }
    let (mut windows, mut patterns, mut tracks) = (0, 0, 0);
    for k in 1..12_000 {
        match k {
            100 | 5_600 => send(Order::Note { output: 1, frames: 48_000 }),
            1_500 => send(Order::Mixer),
            3_000 | 6_800 => send(Order::Silence),
            4_000 => send(Order::Pattern { output: 2, into: vec![0.0; 4 * 9_600].into() }),
            _ => (),
        }
        assert!(forbid(|| worker.step()));
        while let Ok(event) = link.events.try_recv() {
            match event {
                Event::Window(_) => windows += 1,
                Event::Pattern(_) => patterns += 1,
                Event::Tracks(mut room) => {
                    tracks += 1;
                    room.clear();
                    send(Order::Room(room));
                }
                Event::Back(_) => (),
            }
        }
    }
    println!("{windows} windows, {patterns} patterns, {tracks} pieces of sound");
    assert!(windows > 60 && patterns == 1 && tracks > 60);
    link.stop.store(true, Ordering::Release);
    while forbid(|| worker.step()) {}
}
