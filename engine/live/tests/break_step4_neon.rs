//! Attack on step 4 (hand on the wheel) in `deck-live`: delay adoption races, invalid hand reports poisoning
//! `active_hand_touch`, queue overflow, and real-time allocation checks.

#![allow(clippy::disallowed_macros)]

use deck_core::{Beats, Deck, Engine, Frame, HAND_ROOM, Loaded, Press, SILENCE, State, Track, Wheel};
use deck_live::{Nanos, Player, connect};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::TAU;
use std::sync::Arc;

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

thread_local! {
    static COUNTS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

// SAFETY: Delegates to `System` and counts allocations on the current thread.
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

const RATE: u32 = 48_000;

fn sample_track(secs: usize) -> Loaded {
    let frames: Vec<Frame> = (0..RATE as usize * secs)
        .map(|i| {
            let v = 0.5 * (TAU * 220.0 * i as f64 / f64::from(RATE)).sin() as f32;
            [v, v]
        })
        .collect();
    Loaded { track: Track::from_frames(RATE, &frames), beats: Arc::new(Beats::default()) }
}

fn block_ns(frames: u64) -> Nanos {
    (u128::from(frames) * 1_000_000_000 / u128::from(RATE)) as Nanos
}

fn run_block<D: Deck>(player: &mut Player<D>, buf: &mut [Frame], now: Nanos, card_delay_ns: Nanos) {
    let leaves = now + card_delay_ns;
    let called = Cell::new(false);
    player.fill(buf, Some(leaves), || if called.replace(true) { now + 50_000 } else { now });
}

/// SPEC.md rules 2, 55 and 60: a report whose `gone` is NaN, or whose `touch` is 0, or a duplicate `on: true` report
/// for an already-released touch is ignored by the deck. It must not leave `Player` believing a hand is still on and
/// permanently blocking future delay updates when block sizes grow.
#[test]
fn ignored_hand_reports_must_not_freeze_delay_adoption() {
    let mut failures = Vec::new();
    for (case, send_bad) in [
        (
            "nan",
            Box::new(|r: &mut deck_live::Remote, t: Nanos| r.hand(1, f64::NAN, true, t))
                as Box<dyn Fn(&mut deck_live::Remote, Nanos)>,
        ),
        ("touch_zero", Box::new(|r: &mut deck_live::Remote, t: Nanos| r.hand(0, 0.0, true, t))),
        (
            "stale_on_after_release",
            Box::new(|r: &mut deck_live::Remote, t: Nanos| {
                r.hand(1, 0.0, true, t);
                r.hand(1, 0.0, false, t + 100_000);
                r.hand(1, 0.0, true, t + 200_000);
            }),
        ),
    ] {
        let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
        let card_delay = 5_000_000;
        let mut now = 1_000_000_000;
        let mut small = [SILENCE; 128];
        let mut big = [SILENCE; 512];

        remote.press(Press::Load(sample_track(2)), now);
        for _ in 0..10 {
            run_block(&mut player, &mut small, now, card_delay);
            now += block_ns(128);
        }
        let delay_before = remote.report(now).delay;

        send_bad(&mut remote, now);
        for _ in 0..30 {
            run_block(&mut player, &mut small, now, card_delay);
            now += block_ns(128);
        }
        assert!(!remote.report(now).status.hand, "{case}: deck must have no hand active");

        // Two bigger blocks (512 frames) within one second grow the fixed delay (rule 2).
        for _ in 0..10 {
            run_block(&mut player, &mut big, now, card_delay);
            now += block_ns(512);
        }
        let delay_after = remote.report(now).delay;
        let expected_growth = (512.0 - 128.0) / f64::from(RATE);
        if delay_after < delay_before + expected_growth * 0.9 {
            failures.push(format!(
                "{case}: delay stayed frozen at {:.3} ms (was {:.3} ms, expected +{:.3} ms)",
                delay_after * 1000.0,
                delay_before * 1000.0,
                expected_growth * 1000.0
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

/// SPEC.md rules 2 and 55: the delay never changes while a hand is on. If a hand touches before a delay change and a
/// button press happens after that delay change, both arriving before the next block, the press must keep the hand's
/// delay and must not adopt the new delay early.
#[test]
fn press_after_touch_in_same_block_does_not_adopt_new_delay() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let card_delay = 5_000_000;
    let mut now = 1_000_000_000;
    let mut small = [SILENCE; 128];
    let mut big = [SILENCE; 512];

    remote.press(Press::Load(sample_track(3)), now);
    for _ in 0..10 {
        run_block(&mut player, &mut small, now, card_delay);
        now += block_ns(128);
    }
    let delay_small = remote.report(now).delay;

    // One bigger block primes `pending_bigger`; the second bigger block at `now_change` grows `target_delay`.
    run_block(&mut player, &mut big, now, card_delay);
    now += block_ns(512);
    let now_change = now;
    // Touch happened BEFORE the delay change (`now_change - 1 ms`), while Play happened AT `now_change`.
    // Both sit in their queues when `fill()` runs at `now_change`.
    remote.hand(1, 0.0, true, now_change - 1_000_000);
    remote.press(Press::Play, now_change);

    run_block(&mut player, &mut big, now_change, card_delay);
    let delay_during_hand = remote.report(now_change).delay;
    assert!(
        (delay_during_hand - delay_small).abs() < 1e-6,
        "delay changed while a hand touched before the change: {:.3} ms -> {:.3} ms",
        delay_small * 1000.0,
        delay_during_hand * 1000.0
    );
}

/// SPEC.md rules 2, 26, 55 and 68: when a Load was queued while a hand was on and `Player::set_rate` drains that Load,
/// the new track forgets the hand. `Player` must clear `active_hand_touch` too so future delay updates are not blocked.
#[test]
fn set_rate_draining_load_under_hand_must_not_freeze_delay_adoption() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let card_delay = 5_000_000;
    let mut now = 1_000_000_000;
    let mut small = [SILENCE; 128];
    let mut big = [SILENCE; 512];

    remote.press(Press::Load(sample_track(2)), now);
    for _ in 0..10 {
        run_block(&mut player, &mut small, now, card_delay);
        now += block_ns(128);
    }

    // Touch down (active_hand_touch = Some(1)), then queue a Load (takes effect at `at` in the future).
    remote.hand(1, 0.0, true, now);
    run_block(&mut player, &mut small, now, card_delay);
    now += block_ns(128);

    remote.press(Press::Load(sample_track(2)), now);
    run_block(&mut player, &mut small, now, card_delay);
    now += block_ns(128);
    // Load is still waiting inside Engine's queue; now the sound card changes rate, draining that Load.
    player.set_rate(RATE);

    for _ in 0..10 {
        run_block(&mut player, &mut small, now, card_delay);
        now += block_ns(128);
    }
    let rep_before = remote.report(now);
    assert_eq!(rep_before.status.track, 2);
    assert!(!rep_before.status.hand);
    let delay_before = rep_before.delay;

    // Two 512-frame blocks within a second must grow the delay now that no hand is on track 2.
    for _ in 0..10 {
        run_block(&mut player, &mut big, now, card_delay);
        now += block_ns(512);
    }
    let delay_after = remote.report(now).delay;
    let expected_growth = (512.0 - 128.0) / f64::from(RATE);
    assert!(
        delay_after >= delay_before + expected_growth * 0.9,
        "delay stayed frozen at {:.3} ms after set_rate drained Load under hand (expected +{:.3} ms)",
        delay_after * 1000.0,
        expected_growth * 1000.0
    );
}

/// SPEC.md rules 55 and 60 and `Remote::hand` doc: when the hand queue is full, a NaN report must not overwrite a
/// waiting valid movement of the same touch.
#[test]
fn pending_hand_coalescing_does_not_overwrite_valid_report_with_nan() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let card_delay = 5_000_000;
    let mut now = 1_000_000_000;
    let mut buf = [SILENCE; 256];

    remote.press(Press::Load(sample_track(5)), now);
    for _ in 0..5 {
        run_block(&mut player, &mut buf, now, card_delay);
        now += block_ns(256);
    }

    // Fill the SPSC ring (1,000 items) so the next reports go into `Remote::pending_hands`.
    for i in 0..HAND_ROOM {
        remote.hand(1, 0.0, true, now + i as u64);
    }
    remote.hand(1, 0.5, true, now + HAND_ROOM as u64 + 100);
    remote.hand(1, f64::NAN, true, now + HAND_ROOM as u64 + 200);

    // Drain everything through `Player::fill`.
    for _ in 0..40 {
        let _ = remote.report(now);
        run_block(&mut player, &mut buf, now, card_delay);
        now += block_ns(256);
    }
    let st = remote.report(now).status;
    assert!(st.hand);
    assert!(
        (st.position - 0.5 * f64::from(RATE)).abs() < 5.0,
        "valid 0.5 s movement ({}) was overwritten by NaN in pending_hands: position stayed at {}",
        0.5 * f64::from(RATE),
        st.position
    );
}

/// SPEC.md sound rule 1: `Player::fill` with the real `Engine` must never allocate or free during scratching,
/// wheel changes, queue saturation, and track loads under a hand.
#[test]
fn real_engine_fill_never_allocates_or_frees_during_hand_stress() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let track1 = sample_track(4);
    let track2 = sample_track(4);
    let card_delay = 5_000_000;
    let mut now = 1_000_000_000;
    let mut buf = [SILENCE; 256];

    remote.press(Press::Load(track1), now);
    remote.press(Press::Play, now + 100_000);
    for _ in 0..5 {
        assert_no_alloc("warmup", || run_block(&mut player, &mut buf, now, card_delay));
        now += block_ns(256);
    }

    // Saturate with 1,200 hand reports, wheel change, buttons, and a track load mid-scratch.
    remote.set_wheel(Wheel::JOG);
    for i in 0..1200u64 {
        let gone = 0.05 * (i as f64 * 0.03).sin();
        remote.hand(1, gone, true, now + i * 100_000);
    }
    remote.hand(1, 0.02, false, now + 1200 * 100_000);
    remote.press(Press::LoopIn, now + 50_000_000);
    remote.press(Press::Tempo(0.06), now + 60_000_000);
    remote.press(Press::Load(track2), now + 80_000_000);

    for step in 0..80 {
        let _ = remote.report(now);
        assert_no_alloc(&format!("stress block {step}"), || run_block(&mut player, &mut buf, now, card_delay));
        now += block_ns(256);
    }
    assert_eq!(remote.report(now).status.track, 2);
    assert_eq!(remote.report(now).status.state, State::Paused);
}
