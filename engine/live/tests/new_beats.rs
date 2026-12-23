//! `Press::Beats` on its way from the window to the real deck (rule 23a).

use deck_core::{Beats, Engine, Loaded, Press, SILENCE, State, Track};
use deck_live::{Player, Remote, Report, connect};
use std::sync::{Arc, Weak};

const RATE: u32 = 48_000;
const BLOCK: usize = 240;
const BLOCK_NS: u64 = 5_000_000;

struct Rig {
    remote: Remote,
    player: Player<Engine>,
    now: u64,
}

impl Rig {
    /// A deck that plays a track with a beat each 30,000 frames.
    fn playing() -> Rig {
        let (remote, player) = connect(Engine::new(RATE), RATE);
        let mut rig = Rig { remote, player, now: 1_000_000_000 };
        rig.blocks(4);
        let track = Track::from_frames(RATE, &vec![[0.1; 2]; 20 * RATE as usize]);
        rig.press(Press::Load(Loaded { track, beats: grid(0.0) }));
        rig.press(Press::Quantize(true));
        rig.press(Press::Play);
        rig.blocks(300);
        rig
    }

    fn press(&mut self, press: Press) {
        self.remote.press(press, self.now);
    }

    fn blocks(&mut self, count: usize) {
        for _ in 0..count {
            let now = self.now;
            self.player.fill(&mut [SILENCE; BLOCK], Some(now + 2 * BLOCK_NS), || now);
            self.now += BLOCK_NS;
        }
    }

    fn report(&mut self) -> Report {
        self.remote.report(self.now)
    }
}

fn grid(first: f64) -> Arc<Beats> {
    Arc::new(Beats::new((0..30).map(|i| first + f64::from(i) * 30_000.0)))
}

#[test]
fn new_beats_count_for_the_next_press_and_the_old_ones_are_freed_in_the_window() {
    let mut rig = Rig::playing();
    let before = rig.report().status;
    let new = grid(12_000.0);
    let watch = Arc::downgrade(&new);
    rig.press(Press::Beats(new));
    rig.press(Press::LoopIn);
    rig.blocks(10);
    let after = rig.report().status;
    assert_eq!((after.state, after.track), (State::Playing, before.track));
    assert_eq!(after.position, before.position + (10 * BLOCK) as f64);
    assert_eq!(after.cue % 30_000, 12_000);
    assert_eq!(watch.strong_count(), 1);
    rig.press(Press::Beats(grid(0.0)));
    rig.blocks(10);
    assert_eq!(watch.strong_count(), 1, "the sound thread must not free it");
    rig.report();
    assert_eq!(watch.strong_count(), 0);
}

/// More than fit in the queue, in the deck and on the way back, and the window looks only now and then.
#[test]
fn nothing_is_lost_when_all_queues_are_full() {
    let mut rig = Rig::playing();
    let start = rig.report().status;
    let mut sent: Vec<Weak<Beats>> = Vec::new();
    for i in 0..3000 {
        let new = grid(f64::from(i % 25) * 1000.0);
        sent.push(Arc::downgrade(&new));
        rig.press(Press::Beats(new));
    }
    rig.press(Press::LoopIn);
    let mut blocks = 0;
    while rig.report().status.mark.is_none() {
        rig.blocks(7);
        blocks += 7;
        assert!(blocks < 2500, "the presses never came through");
    }
    let end = rig.report().status;
    assert_eq!(end.position, start.position + (blocks * BLOCK) as f64);
    // The last ones count, which is only so when all came in order.
    assert_eq!(end.cue % 30_000, 2999 % 25 * 1000);
    rig.blocks(20);
    rig.report();
    let last = sent.pop().expect("the last ones");
    assert_eq!(last.strong_count(), 1);
    assert_eq!(sent.iter().filter(|one| one.strong_count() > 0).count(), 0);
}

/// A press that waits for its moment takes effect at a change of the card, as all others.
#[test]
fn new_beats_that_wait_survive_another_card() {
    let mut rig = Rig::playing();
    rig.press(Press::Beats(grid(12_000.0)));
    rig.blocks(1);
    rig.player.set_rate(44_100);
    rig.blocks(10);
    rig.press(Press::LoopIn);
    rig.blocks(10);
    let after = rig.report().status;
    assert_eq!((after.state, after.cue % 30_000), (State::Playing, 12_000));
}
