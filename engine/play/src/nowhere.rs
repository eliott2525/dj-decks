//! A pretend card with a pretend clock. The deck never sees the real time, so the sound is the same each time, and only
//! the measuring depends on the computer.

use crate::feeder::{Feeder, Placed};
use crate::hash::Hash;
use crate::os;
use crate::script::Script;
use crate::sound::{Signs, Sound, deck, frames_to_nanos};
use crate::times::{Times, ready_zeros};
use crate::wav::{Writer, not_saved};
use deck_core::{Beats, Loaded, SILENCE};
use deck_live::Nanos;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Each block keeps its time in 4 bytes, so this is half a GB.
const MOST_BLOCKS: u64 = 1 << 27;
/// In the time of a block: it was late in at least one run.
const WAS_LATE: u32 = 1 << 31;
/// The start of the pretend clock. Any moment will do, except those close to 0.
const START: Nanos = 1_000_000_000;

/// The other songs of the script. `None` for one that can't be played.
pub type Ready = Arc<[Option<Loaded>]>;
/// Beats that the deck only gets while it plays, and how long after the start.
pub type Coming = Option<(Nanos, Arc<Beats>)>;

pub struct Plan {
    pub loaded: Loaded,
    pub ready: Ready,
    pub coming: Coming,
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
    /// The longest time of any block in any run.
    pub slowest: Nanos,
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
    /// Why the sound isn't in its file.
    pub not_saved: Option<String>,
    /// When each song was on the deck. The same in each run.
    pub placed: Vec<Placed>,
}

/// How many blocks one run has, or why that is too much.
pub fn blocks(total: u64, block: u32) -> Result<u64, String> {
    Some(total.div_ceil(u64::from(block))).filter(|blocks| *blocks <= MOST_BLOCKS).ok_or_else(|| {
        format!(
            "that makes more than {MOST_BLOCKS} blocks, too many to remember. Use a bigger --block or fewer --seconds"
        )
    })
}

/// When the last block begins, since the start. A press after that never reaches the deck.
pub fn last_press(total: u64, block: u32, rate: u32) -> Nanos {
    frames_to_nanos(total.div_ceil(u64::from(block)).saturating_sub(1) * u64::from(block), rate)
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
        slowest: 0,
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
        not_saved: None,
        placed: Vec::new(),
    };

    for run in 0..plan.runs {
        let (mut remote, player, bytes) = deck(plan.rate);
        let mut sound = Sound::new(player);
        let mut feeder =
            Feeder::new(Arc::clone(&plan.script), plan.loaded.clone(), START).with(Arc::clone(&plan.ready));
        if let Some((after, beats)) = &plan.coming {
            feeder.beats_at(START.saturating_add(*after), &plan.loaded.track, Arc::clone(beats));
        }
        let mut out = vec![SILENCE; plan.block as usize];
        let mut hash = Hash::default();
        let mut left = plan.total;

        for (number, fastest) in fastest.iter_mut().enumerate() {
            let now = START + at(number as u64);
            feeder.feed(&mut remote, now);
            // Also gives what had no room in the queue until now.
            remote.report(now);
            let mut time = 0;
            // One block of sound is still in the card, so this one leaves after it.
            sound.make(&mut out, Some(START + at(number as u64 + 1)), || now, |_, took| time = took);
            played.slowest = played.slowest.max(time);

            let was_late = (if time as f64 >= length { WAS_LATE } else { 0 }) | (*fastest & WAS_LATE);
            let time = u32::try_from(time).unwrap_or(u32::MAX).min(WAS_LATE - 1);
            let before = if run == 0 { time } else { *fastest & !WAS_LATE };
            *fastest = time.min(before) | was_late;

            // The last block can go over the end. What is over isn't part of the sound.
            let counted = &out[..out.len().min(usize::try_from(left).unwrap_or(usize::MAX))];
            left -= counted.len() as u64;
            hash.sound(counted);
            if let Some(file) = &mut save
                && let Err(err) = file.write(counted)
            {
                played.not_saved = Some(not_saved(&err));
                save = None;
            }
            plan.signs.core.store(os::core(), Ordering::Relaxed);
            plan.signs.blocks.fetch_add(1, Ordering::Relaxed);
        }

        // Only the first run has a file.
        if let Some(Err(err)) = save.take().map(Writer::finish) {
            played.not_saved = Some(not_saved(&err));
        }
        played.placed = feeder.placed();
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
        played.same &= run == 0 || played.hash == hash.whole();
        played.hash = hash.whole();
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
