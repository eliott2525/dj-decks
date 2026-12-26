//! Verifies rule 1 of `engine/SPEC.md`: `Player::fill` never reserves or frees memory,
//! including when queues are full, tracks are returned, or `Remote` is dropped.

#![allow(clippy::disallowed_macros)]

use deck_core::{
    Beats, Deck, Engine, Frame, HAND_ROOM, Hand, Loaded, Nudge, Press, SILENCE, Stamped, State, Status, Track, Wheel,
};
use deck_live::{Weight, connect};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Arc;

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

thread_local! {
    static COUNTS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

// SAFETY: Delegates directly to `System` and updates a `const`-initialized thread-local counter.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNTS.try_with(|c| {
            let (a, f) = c.get();
            c.set((a + 1, f));
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _ = COUNTS.try_with(|c| {
            let (a, f) = c.get();
            c.set((a + 1, f));
        });
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = COUNTS.try_with(|c| {
            let (a, f) = c.get();
            c.set((a, f + 1));
        });
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = COUNTS.try_with(|c| {
            let (a, f) = c.get();
            c.set((a + 1, f + 1));
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn assert_no_alloc(label: &str, f: impl FnOnce()) {
    let (a0, f0) = COUNTS.with(Cell::get);
    f();
    let (a1, f1) = COUNTS.with(Cell::get);
    assert_eq!((a1 - a0, f1 - f0), (0, 0), "{label}: allocated {}, freed {}", a1 - a0, f1 - f0);
}

/// Zero-allocation deck for verifying `Player::fill` obeys rule 1 strictly.
struct NoAllocDeck {
    frame: u64,
    track_id: u64,
    state: State,
    position: f64,
    hand_on: bool,
    hand_pending: usize,
    max_hands: usize,
    nudge_pending: usize,
    wheel: Wheel,
    current: Option<Loaded>,
    returns: VecDeque<Loaded>,
    max_returns: usize,
}

impl NoAllocDeck {
    fn new(max_returns: usize) -> Self {
        Self {
            frame: 0,
            track_id: 0,
            state: State::Empty,
            position: 0.0,
            hand_on: false,
            hand_pending: 0,
            max_hands: 64,
            nudge_pending: 0,
            wheel: Wheel::TRACKPAD,
            current: None,
            returns: VecDeque::with_capacity(max_returns),
            max_returns,
        }
    }
}

impl Deck for NoAllocDeck {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        match stamped.press {
            Press::Load(loaded) => {
                if self.current.is_some() && self.returns.len() >= self.max_returns {
                    return Err(Stamped { press: Press::Load(loaded), at: stamped.at, heard: stamped.heard });
                }
                if let Some(old) = self.current.replace(loaded) {
                    self.returns.push_back(old);
                }
                self.track_id += 1;
                self.state = State::Paused;
                self.position = 0.0;
                Ok(())
            }
            Press::Play => {
                if self.state == State::Paused {
                    self.state = State::Playing;
                } else if self.state == State::Playing {
                    self.state = State::Paused;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        if self.hand_pending >= self.max_hands {
            return Err(hand);
        }
        self.hand_pending += 1;
        self.hand_on = hand.on;
        Ok(())
    }

    fn nudge(&mut self, nudge: Nudge) -> Result<(), Nudge> {
        if self.nudge_pending >= self.max_hands {
            return Err(nudge);
        }
        self.nudge_pending += 1;
        Ok(())
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.wheel = wheel;
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.hand_pending = 0;
        self.nudge_pending = 0;
        if self.state == State::Playing {
            self.position += out.len() as f64;
        }
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: self.state,
            track: self.track_id,
            position: self.position,
            hand: self.hand_on,
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.returns.pop_front()
    }

    fn set_rate(&mut self, _rate: u32) {}
}

fn loaded_track(rate: u32) -> Loaded {
    Loaded { track: Track::from_frames(rate, &[SILENCE; 64]), beats: Arc::new(Beats::default()) }
}

#[test]
fn player_fill_never_allocates_or_frees_in_any_scenario() {
    let rate = 48_000;
    let (mut remote, mut player) = connect(NoAllocDeck::new(8), rate);
    let mut out = [SILENCE; 240];
    let block_dur = 5_000_000u64;
    let card_delay = 10_000_000u64;
    let mut now = 0u64;

    // 1. Steady blocks + empty block.
    for _ in 0..10 {
        assert_no_alloc("steady fill", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }
    assert_no_alloc("empty block", || {
        player.fill(&mut [], Some(now + card_delay), || now);
    });

    // 2. Load 80 tracks (overflows deck returns AND return queue) without calling remote.report().
    for _ in 0..80 {
        remote.press(Press::Load(loaded_track(rate)), now);
    }
    for _ in 0..20 {
        assert_no_alloc("fill while return queue fills and deck refuses", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }

    // 3. Window frees returned tracks, then fill drains more tracks without allocating or freeing.
    let _ = remote.report(now);
    for _ in 0..10 {
        assert_no_alloc("fill after window freed returns", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }

    // 4. Clock jump / sleep (4 agreeing blocks) + bad leaves + None leaves.
    now += 10_000_000_000;
    for _ in 0..5 {
        assert_no_alloc("fill during sleep recovery", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }
    assert_no_alloc("fill with bad leaves", || {
        player.fill(&mut out, Some(now - 10), || now);
    });
    now += block_dur;
    assert_no_alloc("fill with None leaves", || {
        player.fill(&mut out, None, || now);
    });
    now += block_dur;

    // 5. set_rate followed by fill (set_rate is outside fill; subsequent fills must not alloc/free).
    player.set_rate(44_100);
    for _ in 0..5 {
        assert_no_alloc("fill after set_rate", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }

    // 5b. Hand reports and nudges (including overflowing HAND_ROOM, deck refusal, set_wheel, and release).
    remote.set_wheel(Wheel::JOG);
    for i in 0..(HAND_ROOM + 200) {
        remote.hand(1, i as f64 * 0.001, true, now);
        remote.nudge(i as f64 * 0.001, now);
    }
    remote.hand(1, 2.0, false, now);
    for _ in 0..30 {
        let _ = remote.report(now);
        assert_no_alloc("fill while delivering and retrying reports", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }

    // 5c. Pushes, with a disc that turns, more reports than there is room, and a deck that refuses some of them.
    for touch in 10..14 {
        remote.hand(touch, 0.0, true, now);
        remote.push(touch, 0.1, 9.0, now, Weight::Light, now);
        remote.press(Press::Play, now + 1_000);
        for i in 0..100 {
            let _ = remote.report(now);
            if i == 10 {
                for k in 0..HAND_ROOM + 200 {
                    remote.hand(touch + 100, k as f64 * 0.001, k % 2 == 0, now + k as u64);
                    remote.push(touch + 200 + k as u64, 0.1, -9.0, now, Weight::Heavy, now + k as u64);
                }
                remote.press(Press::CueDown, now + 5_000_000);
                remote.stop_disc(now + 6_000_000);
            }
            assert_no_alloc("fill while a disc turns", || {
                player.fill(&mut out, Some(now + card_delay), || now);
            });
            now += block_dur;
        }
    }

    // 6. Program ending: Remote is dropped while Player::fill still runs with queued loads, hands and nudges!
    for _ in 0..20 {
        remote.press(Press::Load(loaded_track(44_100)), now);
    }
    for i in 0..50 {
        remote.hand(2, i as f64 * 0.01, i < 49, now);
        remote.nudge(i as f64 * 0.01, now);
    }
    drop(remote);
    for _ in 0..20 {
        assert_no_alloc("fill after Remote dropped", || {
            player.fill(&mut out, Some(now + card_delay), || now);
        });
        now += block_dur;
    }
}

/// Rule 23a: the real deck gives the old beats back, also when nobody takes them for a while, or without a track.
#[test]
fn new_beats_never_reserve_or_free_memory_in_the_real_deck() {
    let rate = 48_000;
    let (mut remote, mut player) = connect(Engine::new(rate), rate);
    let mut out = [SILENCE; 240];
    let mut now = 1_000_000_000;
    for round in 0..6 {
        // The first round has no track.
        if round > 0 {
            remote.press(Press::Load(loaded_track(rate)), now);
            remote.press(Press::Play, now);
        }
        for i in 0..200 {
            remote.press(Press::Beats(Arc::new(Beats::new([f64::from(i), 1000.0]))), now);
        }
        for _ in 0..40 {
            assert_no_alloc("fill with new beats", || player.fill(&mut out, Some(now + 10_000_000), || now));
            now += 5_000_000;
        }
        let _ = remote.report(now);
    }
}

/// Rule 57a: another device takes the record while the first one is still on, or while its way goes to its rest.
#[test]
fn a_second_wheel_never_reserves_or_frees_memory_in_the_real_deck() {
    const RATE: u32 = 48_000;
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let mut now = 1_000_000_000_u64;
    remote.press(Press::Load(loaded_track(RATE)), now);
    remote.press(Press::Slip(true), now);
    let mut out = [SILENCE; 48];
    for touch in 1..=40_u64 {
        let (wheel, every) = if touch % 2 == 0 { (Wheel::JOG, 1) } else { (Wheel::TRACKPAD, 16) };
        remote.set_wheel(wheel);
        for ms in 0..100 {
            if ms % every == 0 {
                let lets_go = touch % 3 == 0 && ms / every == 90 / every;
                remote.hand(touch, ms as f64 * 0.002, !lets_go, now);
            }
            let at = now;
            assert_no_alloc("a second wheel", || player.fill(&mut out, Some(at + 2_000_000), || at));
            now += 1_000_000;
        }
        remote.report(now);
    }
}
