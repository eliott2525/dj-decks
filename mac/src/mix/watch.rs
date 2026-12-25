//! How long each block takes, and which ones came too late, so that the cause of a gap can be found.
//!
//! [`Watch`] runs inside the card's deadline, by the rules of [`rig`](super::rig): no memory, no lock, no system call. It
//! measures the whole block. Each deck measures itself too, but two decks that are both in time can be late together.
use deck_core::{Deck, Frame, Loaded, SILENCE, Stamped, Status};
use deck_live::{LateEvent, LateKind, Nanos, Player, Remote};
use serde_json::{Value, json};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

/// No card asks for more in one block. CoreAudio asks for 4,096 frames at most.
const LONGEST: usize = 1 << 16;

const SECOND: Nanos = 1_000_000_000;

/// What takes time in a block: deck A, deck B, the song of the list, and the mixer.
pub const PARTS: usize = 4;

/// How one block went. Times are in nanoseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Block {
    pub begun: Nanos,
    pub took: Nanos,
    pub frames: u64,
    pub rate: u32,
    pub parts: [Nanos; PARTS],
}

impl Block {
    /// The part of its own length that it took. From 1.0 on, it is late.
    pub fn share(&self) -> f64 {
        self.took as f64 * f64::from(self.rate) / (self.frames.max(1) * SECOND) as f64
    }
}

/// What the callback writes down for the window. Nobody waits for anybody.
#[derive(Debug, Default)]
pub struct Times {
    /// Blocks that stayed silent, because the card was being changed or the code that makes sound had a bug.
    pub silent: AtomicU64,
    /// How long the newest block lasts, in nanoseconds.
    length: AtomicU64,
    /// The highest share of the last second or two.
    recent: AtomicU32,
    /// Odd while the slowest block is being written.
    turn: AtomicU64,
    slowest: [AtomicU64; 4 + PARTS],
}

impl Times {
    fn write(&self, block: Block) {
        let turn = self.turn.load(Ordering::Relaxed);
        self.turn.store(turn + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        let Block { begun, took, frames, rate, parts: [a, b, list, mixer] } = block;
        for (to, n) in self.slowest.iter().zip([begun, took, frames, rate.into(), a, b, list, mixer]) {
            to.store(n, Ordering::Relaxed);
        }
        self.turn.store(turn + 2, Ordering::Release);
    }

    /// The slowest block since the start. `None` before the first one.
    pub fn slowest(&self) -> Option<Block> {
        loop {
            let turn = self.turn.load(Ordering::Acquire);
            if turn == 0 {
                return None;
            }
            let [begun, took, frames, rate, a, b, list, mixer] =
                self.slowest.each_ref().map(|n| n.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            // The callback writes for some nanoseconds, and seldom.
            if turn.is_multiple_of(2) && self.turn.load(Ordering::Relaxed) == turn {
                return Some(Block { begun, took, frames, rate: rate as u32, parts: [a, b, list, mixer] });
            }
            std::hint::spin_loop();
        }
    }

    pub fn length(&self) -> Nanos {
        self.length.load(Ordering::Relaxed)
    }

    pub fn recent(&self) -> f32 {
        f32::from_bits(self.recent.load(Ordering::Relaxed))
    }
}

/// A deck that does nothing. The [`Player`] around it knows all ways in which a block can be late, also the ones that the
/// card left out. That needs the times of many blocks, and it is tested in `engine/live`.
#[derive(Debug, Default)]
struct Nothing(Status);

impl Deck for Nothing {
    fn press(&mut self, _: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.0.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        self.0
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _: u32) {}

    fn set_loop_blend(&mut self, _: f64) {}
}

/// The callback's side.
#[derive(Debug)]
pub struct Watch {
    player: Player<Nothing>,
    /// Nobody writes into it, so it takes no memory from the computer.
    nothing: Vec<Frame>,
    slowest: f64,
    /// When this second began, the highest share in it, and the one of the second before.
    second: (Nanos, f64, f64),
}

/// The window's side.
pub struct Lates {
    remote: Remote,
    news: Vec<LateEvent>,
    /// How many of each kind, in the order of [`KINDS`].
    counts: [u64; 3],
    /// How many of them came while a deck played. The others are gaps in silence.
    playing: u64,
    /// The last one, and how many decks played then.
    last: Option<(LateEvent, usize)>,
}

/// The names for the page.
const KINDS: [(LateKind, &str); 3] =
    [(LateKind::TookTooLong, "tookTooLong"), (LateKind::ReadyTooLate, "readyTooLate"), (LateKind::LeftOut, "leftOut")];

pub fn watch(rate: u32) -> (Lates, Watch) {
    let (remote, player) = deck_live::connect(Nothing::default(), rate);
    let watch = Watch { player, nothing: vec![SILENCE; LONGEST], slowest: 0.0, second: (0, 0.0, 0.0) };
    (Lates { remote, news: Vec::new(), counts: [0; 3], playing: 0, last: None }, watch)
}

impl Watch {
    /// Another card, or the same one after a pause. The time in between isn't late.
    pub fn set_rate(&mut self, rate: u32) {
        self.player.set_rate(rate);
    }

    /// The same after a sleep.
    pub fn restart_clock(&mut self) {
        self.player.restart_clock();
    }

    /// A block is ready. `leaves` is when the card says that it leaves the speaker.
    pub fn block(&mut self, block: Block, leaves: Option<Nanos>, times: &Times) {
        if let Some(out) = self.nothing.get_mut(..block.frames as usize) {
            let first = Cell::new(true);
            self.player.fill(out, leaves, || block.begun + if first.replace(false) { 0 } else { block.took });
        }
        times.length.store(block.frames * SECOND / u64::from(block.rate.max(1)), Ordering::Relaxed);
        let share = block.share();
        if share > self.slowest || times.turn.load(Ordering::Relaxed) == 0 {
            self.slowest = share;
            times.write(block);
        }
        let (since, now, _) = self.second;
        if block.begun.saturating_sub(since) >= SECOND {
            self.second = (block.begun, 0.0, now);
        }
        self.second.1 = self.second.1.max(share);
        times.recent.store((self.second.1.max(self.second.2) as f32).to_bits(), Ordering::Relaxed);
    }
}

impl Lates {
    /// Takes the news from the callback. `playing` is how many decks play now.
    pub fn look(&mut self, playing: usize) {
        self.remote.take_late_events(&mut self.news);
        for event in self.news.drain(..) {
            if let Some(at) = KINDS.iter().position(|(kind, _)| *kind == event.kind) {
                self.counts[at] += event.count;
            }
            if playing > 0 {
                self.playing += event.count;
            }
            self.last = Some((event, playing));
        }
    }

    /// Blocks that came too late, since the start. Each gap counts once.
    pub fn count(&mut self, now: Nanos) -> u64 {
        self.remote.report(now).late_blocks
    }

    /// Everything that helps to find a cause.
    pub fn show(&self, times: &Times, now: Nanos) -> Value {
        let ms = |nanos: Nanos| nanos as f64 / 1e6;
        let ago = |when: Nanos| now.saturating_sub(when) as f64 / 1e9;
        let slowest = times.slowest().map(|block| {
            let [a, b, list, mixer] = block.parts.map(ms);
            json!({
                "share": block.share(), "ms": ms(block.took), "frames": block.frames, "ago": ago(block.begun),
                "decks": [a, b], "list": list, "mixer": mixer,
            })
        });
        let last = self.last.map(|(event, playing)| {
            let why = KINDS.iter().find(|(kind, _)| *kind == event.kind).map(|(_, name)| *name);
            json!({
                "why": why, "count": event.count, "ms": ms(event.took_ns), "frames": event.frames, "ago": ago(event.when),
                "playing": playing,
            })
        });
        let [long, ready, out] = self.counts;
        json!({
            "slowest": slowest, "last": last, "whilePlaying": self.playing, "tookTooLong": long, "readyTooLate": ready, "leftOut": out,
            "silent": times.silent.load(Ordering::Relaxed),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// While the callback writes as fast as it can, the window never sees half of one block and half of another.
    #[test]
    fn the_window_never_reads_two_blocks_at_once() {
        const LAST: u64 = 2_000_000;
        let times = Times::default();
        assert_eq!(times.slowest(), None);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 1..=LAST {
                    times.write(Block { begun: n, took: n, frames: n, rate: n as u32, parts: [n; PARTS] });
                }
            });
            let mut last = 0;
            while last < LAST {
                let Some(block) = times.slowest() else { continue };
                let n = block.begun;
                assert_eq!(block, Block { begun: n, took: n, frames: n, rate: n as u32, parts: [n; PARTS] });
                assert!(n >= last);
                last = n;
            }
        });
    }

    /// The shortest block that a card asks for is 64 frames at 192 kHz: 333 microseconds. Measuring takes less than a
    /// hundredth of it, also when each block is slower than the one before.
    #[test]
    fn measuring_costs_next_to_nothing() {
        const BLOCKS: u64 = 200_000;
        let (_lates, mut watch) = watch(192_000);
        let times = Times::default();
        let length = 64 * SECOND / 192_000;
        let begun = Instant::now();
        for n in 1..=BLOCKS {
            let block = Block { begun: n * length, took: n, frames: 64, rate: 192_000, parts: [n / 4; PARTS] };
            watch.block(block, Some(n * length + 2 * length), &times);
        }
        let each = begun.elapsed().as_nanos() as u64 / BLOCKS;
        println!("times: {each} ns to measure a block");
        assert!(each * 100 < length, "{each} ns");
        assert_eq!(times.slowest().unwrap().took, BLOCKS);
    }
}
