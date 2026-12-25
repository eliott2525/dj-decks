//! The thread that makes the sound: what it does in each block, and what is measured there.
//!
//! Nothing here reserves or frees memory, prints, opens a file, takes a lock or waits.

use crate::os;
use crate::plug::Plug;
use crate::script::Script;
use crate::times::Times;
use deck_bench::guard;
use deck_core::{Engine, Frame, Wheel};
use deck_live::{Nanos, Player, Remote};
use rtrb::Producer;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// The same deck as in the Mac window, with its key lock, and the most memory it needed, in bytes. The hand is on a real
/// wheel, because the scripts report it every millisecond.
pub fn deck(rate: u32) -> (Remote, Player<Engine>, usize) {
    let ((mut remote, player), bytes) = guard::peak(|| {
        let engine = Engine::with_key_lock_state(rate, Some(stretch_own::make), true);
        deck_live::connect(engine, rate)
    });
    remote.set_wheel(Wheel::JOG);
    (remote, player, bytes)
}

/// How long this many frames last, in nanoseconds.
pub fn frames_to_nanos(frames: u64, rate: u32) -> Nanos {
    let nanos = u128::from(frames) * 1_000_000_000 / u128::from(rate.max(1));
    Nanos::try_from(nanos).unwrap_or(Nanos::MAX)
}

/// The deck, and what making its sound has cost. The first block is left out of `allocations` and `page_faults`.
#[derive(Debug)]
pub struct Sound {
    player: Player<Engine>,
    started: bool,
    pub allocations: u64,
    pub page_faults: u64,
    pub cpu_ns: u64,
    /// Silent frames since the last sound.
    pub silent: u64,
    /// Numbers that aren't one. The window plays silence for them, and so do we.
    pub broken: u64,
}

impl Sound {
    pub fn new(player: Player<Engine>) -> Sound {
        Sound { player, started: false, allocations: 0, page_faults: 0, cpu_ns: 0, silent: 0, broken: 0 }
    }

    /// Makes one block. `clock` is what the deck believes, and the real clock measures. `after` gets the sound and how
    /// long it took, still under the count of memory, but not part of the time.
    pub fn make(
        &mut self,
        out: &mut [Frame],
        leaves: Option<Nanos>,
        clock: impl Fn() -> Nanos,
        after: impl FnOnce(&[Frame], Nanos),
    ) {
        let before = os::thread_usage();
        let allocations = memory_used(|| {
            let start = os::now();
            self.player.fill(out, leaves, clock);
            let took = os::now().saturating_sub(start);
            self.broken += protect(out);
            let silent = out.as_flattened().iter().all(|sample| *sample == 0.0);
            self.silent = if silent { self.silent + out.len() as u64 } else { 0 };
            after(out, took);
        });
        let now = os::thread_usage();
        self.cpu_ns += now.cpu_ns.saturating_sub(before.cpu_ns);
        if self.started {
            self.allocations += allocations;
            self.page_faults += now.page_faults.saturating_sub(before.page_faults);
        }
        self.started = true;
    }
}

/// The last thing before the card, as in the window: nothing louder than full volume, and nothing that isn't a number.
/// Returns how many weren't one.
fn protect(out: &mut [Frame]) -> u64 {
    let mut broken = 0;
    for sample in out.as_flattened_mut() {
        if sample.is_finite() {
            *sample = sample.clamp(-1.0, 1.0);
        } else {
            *sample = 0.0;
            broken += 1;
        }
    }
    broken
}

/// What the message of [`guard::forbid`] starts with.
const GUARD: &str = "memory used inside guard::forbid: ";

/// How often `work` reserved or freed memory on this thread.
fn memory_used(work: impl FnOnce()) -> u64 {
    let Err(panic) = catch_unwind(AssertUnwindSafe(|| guard::forbid(work))) else {
        return 0;
    };
    match panic.downcast_ref::<String>().and_then(|text| text.strip_prefix(GUARD)) {
        // "1 allocation(s), 2 deallocation(s)"
        Some(counts) => counts.split(' ').filter_map(|word| word.parse::<u64>().ok()).sum::<u64>().max(1),
        None => resume_unwind(panic),
    }
}

/// The guard says what it found with a panic. That one is counted, and shows no message of its own.
pub fn hide_guard_messages() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !info.payload().downcast_ref::<String>().is_some_and(|text| text.starts_with(GUARD)) {
            usual(info);
        }
    }));
}

/// What the thread of the sound tells the others while it plays.
#[derive(Debug, Default)]
pub struct Signs {
    /// All the sound is made, or someone wants to stop.
    pub done: AtomicBool,
    pub blocks: AtomicU64,
    /// The core it ran on last, for the clock of that core.
    pub core: AtomicUsize,
    /// How many frames the last block had.
    pub block: AtomicU32,
}

/// Makes the sound in real time, for the clock and for the card.
#[derive(Debug)]
pub struct Live {
    pub sound: Sound,
    script: Arc<Script>,
    signs: Arc<Signs>,
    rate: u32,
    /// How many frames to make at most. More than that isn't counted or saved.
    total: u64,
    pub frames: u64,
    pub all: Times,
    /// In the order of [`Script::names`].
    pub sections: Vec<Times>,
    /// How late the thread woke up.
    pub wake: Times,
    /// Takes the sound to the thread that saves it.
    tape: Option<Producer<Frame>>,
    pub not_saved: u64,
    /// Takes the sound to the mixer, when that is a program of its own.
    pub plug: Option<Plug>,
    /// How many frames of time the card had nothing to play, without the blocks that were late themselves.
    pub holes: u64,
    /// The last block was late, so `live` counts it for the hole that it makes.
    was_late: bool,
    /// Asked and got.
    pub priority: (u32, u32),
}

impl Live {
    pub fn new(
        player: Player<Engine>,
        script: Arc<Script>,
        signs: Arc<Signs>,
        rate: u32,
        total: u64,
        tape: Option<Producer<Frame>>,
        priority: u32,
    ) -> Live {
        Live {
            sound: Sound::new(player),
            sections: script.names.iter().map(|_| Times::new()).collect(),
            script,
            signs,
            rate,
            total,
            frames: 0,
            all: Times::new(),
            wake: Times::new(),
            tape,
            not_saved: 0,
            plug: None,
            holes: 0,
            was_late: false,
            priority: (priority, 0),
        }
    }

    /// The thread does this once, before its first block.
    pub fn begin(&mut self) {
        if self.priority.0 > 0 {
            self.priority.1 = os::ask_priority(self.priority.0);
        }
    }

    /// The card had nothing to play for this many frames, before the block that comes now.
    pub fn hole(&mut self, frames: u64) {
        let counted = if self.was_late { self.signs.block.load(Ordering::Relaxed) } else { 0 };
        self.holes += frames.saturating_sub(u64::from(counted));
    }

    /// Makes one block, `at` nanoseconds after the start. `late` is how late the thread woke up, if that is known.
    pub fn block(&mut self, out: &mut [Frame], at: Nanos, leaves: Option<Nanos>, late: Option<Nanos>) {
        let length = out.len() as f64 * 1e9 / f64::from(self.rate);
        let counted = usize::try_from(self.total - self.frames).unwrap_or(usize::MAX).min(out.len());
        let Live { sound, script, all, sections, wake, tape, not_saved, plug, was_late, .. } = self;
        sound.make(out, leaves, os::now, |out, took| {
            *was_late = took as f64 >= length || leaves.is_some_and(|leaves| os::now() > leaves);
            all.add(took, length, at);
            if let Some(section) = sections.get_mut(script.section_at(at)) {
                section.add(took, length, at);
            }
            if let Some(late) = late {
                wake.add(late, length, at);
            }
            if let Some(tape) = tape {
                let (_, rest) = tape.push_partial_slice(&out[..counted]);
                *not_saved += rest.len() as u64;
            }
            if let Some(plug) = plug {
                plug.give(out);
            }
        });
        self.frames += counted as u64;
        self.signs.core.store(os::core(), Ordering::Relaxed);
        self.signs.block.store(out.len() as u32, Ordering::Relaxed);
        self.signs.blocks.fetch_add(1, Ordering::Relaxed);
        if self.frames >= self.total {
            self.stop();
        }
    }

    pub fn is_done(&self) -> bool {
        self.signs.done.load(Ordering::Acquire)
    }

    /// Nothing comes any more.
    pub fn stop(&self) {
        self.signs.done.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_counted_and_other_panics_go_on() {
        assert_eq!(memory_used(|| {}), 0);
        assert_eq!(memory_used(|| drop(std::hint::black_box(vec![1_u8; 100]))), 2);
        assert!(catch_unwind(|| memory_used(|| panic!("something else"))).is_err());
    }

    #[test]
    fn broken_numbers_are_counted_and_silent() {
        let mut out = [[0.5, -2.0], [f32::NAN, f32::INFINITY]];
        assert_eq!(protect(&mut out), 2);
        assert_eq!(out, [[0.5, -1.0], [0.0, 0.0]]);
    }
}
