//! A pretend card on the real clock. It has room for two blocks: while one plays, the thread wakes up to make the next,
//! and has as long as one block lasts.

use crate::os;
use crate::sound::{Live, frames_to_nanos};
use deck_core::SILENCE;
use deck_live::Nanos;

/// Runs on the thread of the sound until `total` frames of time are over, or someone wants to stop. `start` is the moment
/// of the first block.
pub fn play(mut live: Live, start: Nanos, rate: u32, block: u32, total: u64) -> Live {
    let mut out = vec![SILENCE; block as usize];
    let block = u64::from(block);
    let moment = |frame: u64| start.saturating_add(frames_to_nanos(frame, rate));
    os::wake_exactly();
    live.begin();

    let mut frame = 0;
    while frame < total && !live.is_done() {
        os::sleep_until(moment(frame));
        let now = os::now();
        let late = now.saturating_sub(moment(frame));
        // The block before has played to its end, and the card has nothing left. It goes on with the first block that
        // can still be in time, as a real card would after such a hole.
        if now >= moment(frame + block) {
            let next = frame + late / frames_to_nanos(block, rate).max(1) * block;
            live.hole(next.min(total) - frame);
            frame = next;
        }
        live.block(&mut out, moment(frame) - start, Some(moment(frame + block)), Some(late));
        frame += block;
    }
    live
}
