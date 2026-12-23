//! A pretend card with a pretend clock. The deck never sees the real time, so the sound is the same each time, and only
//! the measuring depends on the computer.

use crate::feeder::Feeder;
use crate::os;
use crate::script::Script;
use crate::sound::{Signs, Sound, deck, frames_to_nanos};
use crate::times::{Times, ready_zeros};
use crate::wav::Writer;
use deck_core::{Frame, Loaded, SILENCE};
use deck_live::Nanos;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Each block keeps its time in 4 bytes, so this is half a GB.
const MOST_BLOCKS: u64 = 1 << 27;
/// In the time of a block: it was late in at least one run.
const WAS_LATE: u32 = 1 << 31;
/// The start of the pretend clock. Any moment will do, except those close to 0.
const START: Nanos = 1_000_000_000;

pub struct Plan {
    pub loaded: Loaded,
    pub script: Arc<Script>,
    pub rate: u32,
    pub block: u32,
    /// Frames in one run.
    pub total: u64,
    pub runs: u32,
    pub priority: u32,
    pub signs: Arc<Signs>,
}

/// What all the runs gave.
pub struct Played {
    pub all: Times,
    pub sections: Vec<Times>,
    /// The fastest time of these blocks was too long: when, and how long it took.
    pub late: Vec<(Nanos, Nanos)>,
    /// Blocks that were late in at least one run.
    pub late_once: u64,
    pub late_presses: u64,
    pub late_hands: u64,
    pub missing: u64,
    pub allocations: u64,
    pub page_faults: u64,
    pub cpu_ns: u64,
    pub broken: u64,
    /// Silent frames at the end.
    pub silent: u64,
    pub hash: u64,
    /// Each run made the same sound. Anything else is a mistake in the engine.
    pub same: bool,
    pub deck_bytes: usize,
    pub priority_got: u32,
}

/// How many blocks one run has, or why that is too much.
pub fn blocks(total: u64, block: u32) -> Result<u64, String> {
    Some(total.div_ceil(u64::from(block))).filter(|blocks| *blocks <= MOST_BLOCKS).ok_or_else(|| {
        format!(
            "that makes more than {MOST_BLOCKS} blocks, too many to remember. Use a bigger --block or fewer --seconds"
        )
    })
}

/// Plays it all, on this thread. The first run is saved.
pub fn play(plan: &Plan, mut save: Option<Writer>) -> Result<Played, String> {
    let priority_got = if plan.priority > 0 { os::ask_priority(plan.priority) } else { 0 };
    let count = blocks(plan.total, plan.block)?;
    let length = f64::from(plan.block) * 1e9 / f64::from(plan.rate);
    let at = |block: u64| frames_to_nanos(block * u64::from(plan.block), plan.rate);

    // The fastest time of each block, in nanoseconds.
    let mut fastest: Vec<u32> = ready_zeros(count as usize);
    let mut played = Played {
        all: Times::new(),
        sections: plan.script.names.iter().map(|_| Times::new()).collect(),
        late: Vec::new(),
        late_once: 0,
        late_presses: 0,
        late_hands: 0,
        missing: 0,
        allocations: 0,
        page_faults: 0,
        cpu_ns: 0,
        broken: 0,
        silent: 0,
        hash: 0,
        same: true,
        deck_bytes: 0,
        priority_got,
    };

    for run in 0..plan.runs {
        let (mut remote, player, bytes) = deck(plan.rate);
        let mut sound = Sound::new(player);
        let mut feeder = Feeder::new(Arc::clone(&plan.script), plan.loaded.clone(), START);
        let mut out = vec![SILENCE; plan.block as usize];
        let mut hash = Hash::default();
        let mut left = plan.total;

        for (number, fastest) in fastest.iter_mut().enumerate() {
            let now = START + at(number as u64);
            feeder.feed(&mut remote, now);
            let mut time = 0;
            // One block of sound is still in the card, so this one leaves after it.
            sound.make(&mut out, Some(START + at(number as u64 + 1)), || now, |_, took| time = took);

            let was_late = (if time as f64 >= length { WAS_LATE } else { 0 }) | (*fastest & WAS_LATE);
            let time = u32::try_from(time).unwrap_or(u32::MAX).min(WAS_LATE - 1);
            let before = if run == 0 { time } else { *fastest & !WAS_LATE };
            *fastest = time.min(before) | was_late;

            // The last block can go over the end. What is over isn't part of the sound.
            let counted = &out[..out.len().min(usize::try_from(left).unwrap_or(usize::MAX))];
            left -= counted.len() as u64;
            hash.add(counted);
            if run == 0
                && let Some(file) = &mut save
            {
                file.write(counted).map_err(not_saved)?;
            }
            plan.signs.core.store(os::core(), Ordering::Relaxed);
            plan.signs.blocks.fetch_add(1, Ordering::Relaxed);
        }

        if let Some(file) = save.take() {
            file.finish().map_err(not_saved)?;
        }
        let report = remote.report(START + at(count));
        played.late_presses = played.late_presses.max(report.late_presses);
        played.late_hands = played.late_hands.max(report.late_hands);
        played.missing = played.missing.max(report.status.missing);
        played.allocations += sound.allocations;
        played.page_faults += sound.page_faults;
        played.cpu_ns += sound.cpu_ns;
        played.broken = played.broken.max(sound.broken);
        played.silent = sound.silent;
        played.deck_bytes = bytes;
        played.same &= run == 0 || played.hash == hash.0;
        played.hash = hash.0;
    }

    for (number, time) in fastest.iter().enumerate() {
        let (at, time) = (at(number as u64), *time);
        played.late_once += u64::from(time & WAS_LATE != 0);
        let time = Nanos::from(time & !WAS_LATE);
        played.all.add(time, length, at);
        played.sections[plan.script.section_at(at)].add(time, length, at);
        if time as f64 >= length {
            played.late.push((at, time));
        }
    }
    Ok(played)
}

fn not_saved(err: std::io::Error) -> String {
    format!("the sound couldn't be saved: {err}")
}

/// Changes when any bit of the sound changes. Not made to stop someone who wants to cheat.
struct Hash(u64);

impl Default for Hash {
    fn default() -> Hash {
        Hash(0xCBF2_9CE4_8422_2325)
    }
}

impl Hash {
    fn add(&mut self, sound: &[Frame]) {
        for [left, right] in sound {
            let bits = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
            self.0 = (self.0 ^ bits).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_sees_each_bit_and_the_order() {
        let of = |sound: &[Frame]| {
            let mut hash = Hash::default();
            hash.add(sound);
            hash.0
        };
        let sounds: [&[Frame]; 6] =
            [&[], &[[0.0, 0.0]], &[[-0.0, 0.0]], &[[0.0, -0.0]], &[[0.0, 0.0]; 2], &[[0.0, 0.0], [0.0, 1.0]]];
        let mut all = sounds.map(of).to_vec();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), sounds.len());
    }
}
