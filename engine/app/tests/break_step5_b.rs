//! An attack on slip in the window (rules 87 to 93 of `engine/SPEC.md`).

use deck_app::helpers::PendingBeats;
use deck_core::{Beats, Engine, Loaded, Press, SILENCE, Track};
use deck_live::connect;
use std::sync::Arc;

const MS: u64 = 1_000_000;

/// Rules 87 and 90: Pause with slip on is an action, and Play brings the deck back to where it would be. New beats that wait
/// for a deck that stands still (`flush_pending_beats` in `mac/ui.rs`) may not come in between: they load the track again, at
/// 0:00, and switch slip off.
#[test]
fn new_beats_do_not_come_in_a_pause_of_slip() {
    let track = Track::from_frames(48_000, &vec![[0.25; 2]; 48_000 * 60]);
    let beats = Arc::new(Beats::steady(120.0, 0.0, 48_000, 48_000 * 60));
    let load = || Press::Load(Loaded { track: track.another(), beats: beats.clone() });
    let (mut remote, mut card) = connect(Engine::new(48_000), 48_000);
    let mut pending = PendingBeats::default();
    // One picture every 10 ms, for 6 seconds.
    for picture in 0..600_u64 {
        let now = (100 + picture) * 10 * MS;
        match picture {
            0 => {
                remote.press(load(), now);
                remote.press(Press::Play, now);
            }
            100 => pending.queue_for_pause(beats.clone()),
            200 => remote.press(Press::Slip(true), now),
            // Pause for a beat, then Play.
            300 | 350 => remote.press(Press::Play, now),
            _ => {}
        }
        card.fill(&mut [SILENCE; 480], Some(now + 10 * MS), || now);
        let report = remote.report(now);
        if pending.take_ready_for_pause(report.status.state).is_some() && picture > 100 {
            remote.press(load(), now);
        }
    }
    let status = remote.report(700 * 10 * MS).status;
    assert!(status.slip && status.position > 5.9 * 48_000.0, "back at the start: {status:?}");
}
