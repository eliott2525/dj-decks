//! Tests for `deck-live` using simulated clocks and mock decks. No real time, no sleeping.

// Tests use threads, mutexes and printing only in the test harness.
#![allow(clippy::disallowed_methods, clippy::disallowed_macros, clippy::disallowed_types)]

use deck_core::{
    Beats, Deck, Frame, HAND_ROOM, Hand, Loaded, Loop, Press, SILENCE, Stamped, State, Status, Track, Wheel, frames_in,
};
use deck_live::{Heard, LateEvent, LateKind, Nanos, Player, Remote, connect};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;

const NS_PER_SEC: u64 = 1_000_000_000;
const NS_PER_MS: u64 = 1_000_000;

type PressLog = Arc<Mutex<Vec<RecordedPress>>>;
type RateLog = Arc<Mutex<Vec<(u32, u64)>>>;

/// Controllable mock deck that records every stamped press and simulates simple playback/load/stop rules.
#[derive(Debug)]
struct MockDeck {
    rate: u32,
    frame: u64,
    state: State,
    track_id: u64,
    position: f64,
    cue: u64,
    quantize: bool,
    missing: u64,
    current_loaded: Option<Loaded>,
    track_len: Option<u64>,
    track_rate: u32,
    pending: VecDeque<Stamped>,
    returns: VecDeque<Loaded>,
    max_pending: usize,
    max_returns: usize,
    /// Shared log so tests can inspect every `Stamped` handed to `Deck::press`.
    log: PressLog,
    rate_changes: RateLog,
}

#[derive(Debug, Clone)]
struct RecordedPress {
    kind: PressKind,
    at: u64,
    heard: u64,
    received_at_frame: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressKind {
    Load,
    Beats,
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    Tempo(u64),
    KeyLock(bool),
}

fn kind_of(p: &Press) -> PressKind {
    match p {
        Press::Load(_) => PressKind::Load,
        Press::Beats(_) => PressKind::Beats,
        Press::Play => PressKind::Play,
        Press::CueDown => PressKind::CueDown,
        Press::CueUp => PressKind::CueUp,
        Press::Quantize(b) => PressKind::Quantize(*b),
        Press::LoopIn => PressKind::LoopIn,
        Press::LoopOut => PressKind::LoopOut,
        Press::LoopExit => PressKind::LoopExit,
        Press::Tempo(to) => PressKind::Tempo(to.to_bits()),
        Press::KeyLock(on) => PressKind::KeyLock(*on),
        other => unreachable!("no test here presses {other:?}"),
    }
}

impl MockDeck {
    fn new(rate: u32) -> (Self, PressLog, RateLog) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let rate_changes = Arc::new(Mutex::new(Vec::new()));
        let deck = Self {
            rate,
            frame: 0,
            state: State::Empty,
            track_id: 0,
            position: 0.0,
            cue: 0,
            quantize: false,
            missing: 0,
            current_loaded: None,
            track_len: None,
            track_rate: rate,
            pending: VecDeque::new(),
            returns: VecDeque::new(),
            max_pending: 64,
            max_returns: 16,
            log: Arc::clone(&log),
            rate_changes: Arc::clone(&rate_changes),
        };
        (deck, log, rate_changes)
    }

    fn apply_press(&mut self, press: Press) {
        match press {
            Press::Load(loaded) => {
                if let Some(old) = self.current_loaded.replace(loaded) {
                    self.returns.push_back(old);
                }
                if let Some(cur) = &self.current_loaded {
                    self.track_len = cur.track.len();
                    self.track_rate = cur.track.rate();
                }
                self.track_id += 1;
                self.state = State::Paused;
                self.position = 0.0;
                self.cue = 0;
            }
            Press::Beats(beats) => {
                let track = self.current_loaded.as_ref().map(|loaded| Arc::clone(&loaded.track));
                let track = track.unwrap_or_else(|| Track::from_frames(self.rate, &[]));
                let old =
                    self.current_loaded.as_mut().map(|loaded| std::mem::replace(&mut loaded.beats, beats.clone()));
                self.returns.push_back(Loaded { track, beats: old.unwrap_or(beats) });
            }
            Press::Play => match self.state {
                State::Paused => {
                    if self.track_len.is_none_or(|len| self.position < len as f64) {
                        self.state = State::Playing;
                    }
                }
                State::Playing => self.state = State::Paused,
                State::Previewing => self.state = State::Playing,
                State::Empty => {}
            },
            Press::CueDown => match self.state {
                State::Playing => {
                    self.state = State::Paused;
                    self.position = self.cue as f64;
                }
                State::Paused => {
                    if (self.position - self.cue as f64).abs() < 0.5 {
                        self.state = State::Previewing;
                    } else {
                        self.cue = self.position.round() as u64;
                        self.position = self.cue as f64;
                    }
                }
                State::Previewing | State::Empty => {}
            },
            Press::CueUp => {
                if self.state == State::Previewing {
                    self.state = State::Paused;
                    self.position = self.cue as f64;
                }
            }
            Press::Quantize(on) => self.quantize = on,
            _ => {}
        }
    }
}

impl Deck for MockDeck {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        if self.pending.len() >= self.max_pending {
            return Err(stamped);
        }
        if matches!(stamped.press, Press::Load(_))
            && self.current_loaded.is_some()
            && self.returns.len() >= self.max_returns
        {
            return Err(stamped);
        }
        self.log.lock().unwrap().push(RecordedPress {
            kind: kind_of(&stamped.press),
            at: stamped.at,
            heard: stamped.heard,
            received_at_frame: self.frame,
        });
        self.pending.push_back(stamped);
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        let step = f64::from(self.track_rate) / f64::from(self.rate);
        for slot in out.iter_mut() {
            while let Some(front) = self.pending.front() {
                if front.at <= self.frame {
                    let s = self.pending.pop_front().unwrap();
                    self.apply_press(s.press);
                } else {
                    break;
                }
            }
            *slot = SILENCE;
            if matches!(self.state, State::Playing | State::Previewing) {
                self.position += step;
                if let Some(len) = self.track_len
                    && self.position >= len as f64
                {
                    self.position = len as f64;
                    self.state = State::Paused;
                }
            }
            self.frame += 1;
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: self.state,
            track: self.track_id,
            position: self.position,
            cue: self.cue,
            quantize: self.quantize,
            missing: self.missing,
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.returns.pop_front()
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.rate_changes.lock().unwrap().push((rate, self.frame));
        while let Some(s) = self.pending.pop_front() {
            self.apply_press(s.press);
        }
    }
}

fn make_loaded(rate: u32, frames: usize) -> Loaded {
    Loaded { track: Track::from_frames(rate, &vec![SILENCE; frames]), beats: Arc::new(Beats::default()) }
}

/// Runs one block with exact start and end timestamps, verifying `clock` is called exactly twice.
fn run_block<D: Deck>(player: &mut Player<D>, len: usize, leaves: Option<Nanos>, start: Nanos, took_ns: u64) {
    let mut out = vec![SILENCE; len];
    let calls = Cell::new(0u32);
    player.fill(&mut out, leaves, || {
        let n = calls.get();
        calls.set(n + 1);
        if n == 0 { start } else { start.saturating_add(took_ns) }
    });
    assert_eq!(calls.get(), 2, "fill must call clock exactly twice (start and end)");
}

fn block_ns(len: usize, rate: u32) -> f64 {
    len as f64 * 1e9 / f64::from(rate)
}

#[test]
fn press_to_frame_and_fixed_delay_across_block_positions() {
    let rate = 44_100;
    let block = 256;
    let card_delay_ns = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut t = 1_000_000_000.0f64;
    let step_ns = block_ns(block, rate);

    // Run 10 warmup blocks so frames are well past card delay.
    for _ in 0..10 {
        let now = t.round() as u64;
        run_block(&mut player, block, Some(now + card_delay_ns), now, 50_000);
        t += step_ns;
    }

    let expected_delay_frames = frames_in(10.0, rate) + block as u64 + frames_in(1.0, rate);
    let rep = remote.report(t.round() as u64);
    assert!((rep.delay - expected_delay_frames as f64 / f64::from(rate)).abs() < 1e-9);
    assert_eq!(rep.late_blocks, 0);
    assert_eq!(rep.late_presses, 0);

    // Press at 10 different offsets inside a block; every press must get the exact same fixed delay.
    for k in 0..10 {
        let now = t.round() as u64;
        let offset = (step_ns * (k as f64 / 10.0)).round() as u64;
        let when = now.saturating_sub(offset);
        remote.press(Press::Quantize(k % 2 == 0), when);
        run_block(&mut player, block, Some(now + card_delay_ns), now, 50_000);
        t += step_ns;
    }

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 10);
    for e in entries.iter() {
        assert_eq!(e.at - e.heard, expected_delay_frames, "delay must stay fixed at {expected_delay_frames} frames");
        assert!(e.at >= e.received_at_frame, "on-time press must not be late");
    }
    assert_eq!(remote.report(t.round() as u64).late_presses, 0);
}

#[test]
fn press_before_first_block_and_from_future_are_sensible() {
    let rate = 48_000;
    let block = 256;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // Way before block 0 (10 seconds early).
    remote.press(Press::Load(make_loaded(rate, 48_000)), 0);
    // At block 0's `now` (before frame 0 leaves at now + 10ms).
    let now0 = 10 * NS_PER_SEC;
    remote.press(Press::Play, now0);
    // Way in the future (1000 seconds ahead).
    remote.press(Press::Quantize(true), now0 + 1000 * NS_PER_SEC);

    run_block(&mut player, block, Some(now0 + card_delay), now0, 10_000);

    // A normal press on block 1 must NOT be blocked by the future press.
    let now1 = now0 + block_ns(block, rate).round() as u64;
    remote.press(Press::Quantize(false), now1);
    run_block(&mut player, block, Some(now1 + card_delay), now1, 10_000);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 4);
    // Load from 10s before block 0 clamps cleanly to frame 0.
    assert_eq!(entries[0].at, 0);
    assert_eq!(entries[0].heard, 0);
    // Play at now0 gets exact press-to-sound delay (block + 1ms after frame 0), heard clamped to 0.
    let expected_at_now0 = block as u64 + frames_in(1.0, rate);
    assert_eq!(entries[1].at, expected_at_now0);
    assert_eq!(entries[1].heard, 0);
    // Future press clamped to now0 -> same `at` as Play, never 1000s ahead.
    assert_eq!(entries[2].at, expected_at_now0);
    // Block 1 press lands just one block later.
    assert!((entries[3].at as i64 - (expected_at_now0 as i64 + block as i64)).abs() <= 1);
}

#[test]
fn leaves_none_uses_one_block_ahead_and_bad_leaves_are_rejected() {
    let rate = 48_000;
    let block = 240; // exactly 5 ms
    let block_dur = 5 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // leaves = None: sound leaves 1 block (5 ms) after asked.
    for i in 0..5u64 {
        let now = i * block_dur;
        run_block(&mut player, block, None, now, 10_000);
    }
    // Delay should be 5 ms (card) + 5 ms (block) + 1 ms = 11 ms = 528 frames.
    let expected = 240 + 240 + 48;
    let rep = remote.report(4 * block_dur);
    assert!((rep.delay - expected as f64 / f64::from(rate)).abs() < 1e-9);

    // Now test rejecting bad `Some(leaves)`: before now, > 0.5 s ahead, or > 10% jump for 1..3 blocks.
    let (deck2, log2, _) = MockDeck::new(rate);
    let (mut remote2, mut player2) = connect(deck2, rate);
    let card_delay = 10 * NS_PER_MS;
    let mut now = 100 * NS_PER_MS;
    for _ in 0..10 {
        run_block(&mut player2, block, Some(now + card_delay), now, 10_000);
        now += block_dur;
    }

    // 1. Before now -> rejected.
    run_block(&mut player2, block, Some(now - 1), now, 10_000);
    now += block_dur;
    // 2. More than 0.5s ahead -> rejected.
    run_block(&mut player2, block, Some(now + 500 * NS_PER_MS + 1), now, 10_000);
    now += block_dur;
    // 3. Three consecutive blocks shifted by +20ms (> 10% of 5ms) -> still NOT believed!
    for _ in 0..3 {
        run_block(&mut player2, block, Some(now + card_delay + 20 * NS_PER_MS), now, 10_000);
        now += block_dur;
    }
    // Press right after the 3 shifted blocks: old timeline must still be active!
    remote2.press(Press::Play, now);
    run_block(&mut player2, block, Some(now + card_delay), now, 10_000);
    let e = log2.lock().unwrap().last().cloned().unwrap();
    // At block index 15 (frame = 15 * 240 = 3600), leaves = now + 10ms, so heard = 3600 - 480 = 3120.
    assert_eq!(e.heard, 3120);
    let _ = log;
}

#[test]
fn four_agreeing_blocks_adopt_new_timeline_after_sleep() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + card_delay), now, 10_000);
        now += block_dur;
    }

    // Computer sleeps for 30 seconds!
    now += 30 * NS_PER_SEC;

    // 4 agreeing blocks after wake-up must switch to the new timeline on block 4.
    for _ in 0..4 {
        run_block(&mut player, block, Some(now + card_delay), now, 10_000);
        now += block_dur;
    }

    // Press on the 5th block after wake-up must match the post-sleep clock.
    remote.press(Press::Play, now);
    run_block(&mut player, block, Some(now + card_delay), now, 10_000);
    let e = log.lock().unwrap().last().cloned().unwrap();
    // Block index is 14 -> frame 14 * 240 = 3360, card_delay = 10ms = 480 frames -> heard = 2880.
    assert_eq!(e.heard, 2880);
    // Sleep did not change card delay (still 10 ms).
    let rep = remote.report(now);
    assert!((rep.delay - (480 + 240 + 48) as f64 / f64::from(rate)).abs() < 1e-9);
}

#[test]
fn microsecond_jitter_moves_press_frames_by_at_most_one_frame() {
    let rate = 96_000; // toughest rate: 1 frame = 10.4 us
    let block = 256;
    let card_delay = 10 * NS_PER_MS;
    let step_ns = block_ns(block, rate);
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // Deterministic pseudo-random jitter in [-15 us, +15 us] (~1.4 frames raw at 96 kHz).
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut next_jitter = || -> i64 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let v = ((seed >> 33) % 30_001) as i64;
        v - 15_000
    };

    let mut true_t = 1_000_000_000.0f64;
    let mut max_err: i64 = 0;
    for i in 0..500u64 {
        let true_now = true_t.round() as u64;
        let jitter = if i == 0 { 0 } else { next_jitter() };
        let leaves = (true_now as i64 + card_delay as i64 + jitter) as u64;
        if i >= 20 && i % 5 == 0 {
            remote.press(Press::Quantize(i % 2 == 0), true_now);
        }
        run_block(&mut player, block, Some(leaves), true_now, 5_000);
        true_t += step_ns;
    }

    let entries = log.lock().unwrap();
    let card_frames = frames_in(10.0, rate) as i64;
    for (idx, e) in entries.iter().enumerate() {
        let block_idx = 20 + idx as u64 * 5;
        let expected_heard = (block_idx * block as u64) as i64 - card_frames;
        let err = (e.heard as i64 - expected_heard).abs();
        max_err = max_err.max(err);
        assert!(err <= 1, "jitter moved frame by {err} at press {idx} (expected {expected_heard}, got {})", e.heard);
    }
    assert!(max_err <= 1);
}

#[test]
fn slow_clock_drift_of_0_01_percent_is_followed_over_an_hour() {
    for drift in [1.0001_f64, 0.9999_f64] {
        let rate = 44_100;
        let block = 512;
        let card_delay = 10 * NS_PER_MS;
        let actual_step_ns = block_ns(block, rate) * drift;
        let (deck, log, _) = MockDeck::new(rate);
        let (mut remote, mut player) = connect(deck, rate);

        // Simulate 10 minutes (~51,680 blocks): without drift tracking, 0.01% drift = 60 ms = 2,646 frames!
        let blocks = 52_000u64;
        let mut true_t = 1_000_000_000.0f64;
        let mut sample_blocks = Vec::new();
        for i in 0..blocks {
            let now = true_t.round() as u64;
            if i > 0 && i % 5_000 == 0 {
                remote.press(Press::Quantize(true), now);
                sample_blocks.push(i);
            }
            run_block(&mut player, block, Some(now + card_delay), now, 5_000);
            true_t += actual_step_ns;
        }

        let entries = log.lock().unwrap();
        assert_eq!(entries.len(), sample_blocks.len());
        let expected_card_frames = (card_delay as f64 / (1e9 / f64::from(rate) * drift)).round() as i64;
        for (e, &b) in entries.iter().zip(&sample_blocks) {
            let expected_heard = (b * block as u64) as i64 - expected_card_frames;
            let err = (e.heard as i64 - expected_heard).abs();
            assert!(
                err <= 1,
                "drift {drift}: at block {b} error was {err} frames (expected {expected_heard}, got {})",
                e.heard
            );
        }
    }
}

#[test]
fn fixed_delay_grows_on_two_bigger_blocks_within_one_second_and_never_shrinks() {
    let rate = 48_000;
    let card_delay = 10 * NS_PER_MS;
    let one_ms = frames_in(1.0, rate);
    let card_frames = frames_in(10.0, rate);
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut t = 0.0f64;
    let mut step = |len: usize| -> u64 {
        let now = t.round() as u64;
        run_block(&mut player, len, Some(now + card_delay), now, 5_000);
        t += block_ns(len, rate);
        t.round() as u64
    };

    // Start with 256-frame blocks.
    let mut now = 0;
    for _ in 0..5 {
        now = step(256);
    }
    let d256 = (card_frames + 256 + one_ms) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - d256).abs() < 1e-9);

    // One big outlier (2048) alone must NOT grow the delay.
    now = step(2048);
    assert!((remote.report(now).delay - d256).abs() < 1e-9);

    // Wait > 1 second with 256-frame blocks, then another single 512-frame block -> still NOT grown!
    for _ in 0..200 {
        step(256);
    }
    now = step(512);
    assert!((remote.report(now).delay - d256).abs() < 1e-9);

    // Second 512-frame block within 1 second -> MUST grow to 512!
    step(256);
    now = step(512);
    let d512 = (card_frames + 512 + one_ms) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - d512).abs() < 1e-9);

    // Even after 2 seconds of smaller 128-frame blocks, delay must NEVER shrink!
    for _ in 0..800 {
        now = step(128);
    }
    assert!((remote.report(now).delay - d512).abs() < 1e-9);
}

#[test]
fn card_delay_updates_only_after_off_more_than_1ms_for_whole_second_and_waits_for_idle_presses() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 0u64;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let delay_10ms = (480 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - delay_10ms).abs() < 1e-9);

    // Shift by 0.8 ms (<= 1 ms) for 2 seconds -> delay must NOT change!
    for _ in 0..400 {
        run_block(&mut player, block, Some(now + 10_800_000), now, 5_000);
        now += block_dur;
    }
    assert!((remote.report(now).delay - delay_10ms).abs() < 1e-9);

    // Shift back to 10 ms briefly, then jump to 20 ms (+10 ms > 1 ms).
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let change_start = now;
    // Run for 0.95 seconds (190 blocks) -> must NOT have changed yet!
    for _ in 0..190 {
        run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    assert!(now - change_start < NS_PER_SEC);
    assert!((remote.report(now).delay - delay_10ms).abs() < 1e-9);

    // Place a waiting press before the 1-second mark, then run past the 1-second mark (12 blocks = 60 ms -> total 1010 ms).
    remote.press(Press::Quantize(true), now);
    // At 199 blocks (995 ms), 1 second has NOT elapsed yet -> delay must still be 10 ms!
    for _ in 0..9 {
        run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    assert!((remote.report(now).delay - delay_10ms).abs() < 1e-9);
    // Run 3 more blocks past 1000 ms -> new 20 ms delay becomes active once waiting press is done!
    for _ in 0..3 {
        run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let delay_20ms = (960 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - delay_20ms).abs() < 1e-9);

    // Next press uses the new 20 ms delay; the earlier press kept its old 10 ms delay!
    remote.press(Press::Quantize(false), now);
    run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].at - entries[0].heard, 480 + 240 + 48);
    assert_eq!(entries[1].at - entries[1].heard, 960 + 240 + 48);
}

#[test]
fn waiting_press_holds_delay_constant_for_following_press() {
    let rate = 48_000;
    let card_delay = 20 * NS_PER_MS; // 960 frames
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut t = 0.0f64;
    for _ in 0..10 {
        let now = t.round() as u64;
        run_block(&mut player, 512, Some(now + card_delay), now, 5_000);
        t += block_ns(512, rate);
    }

    // Press 1 arrives: its `at` is 512 + 48 = 560 frames ahead of `cur1`.
    let now1 = t.round() as u64;
    remote.press(Press::Play, now1);
    // First bigger block (520 > 512) advances only 520 frames, so Press 1 is STILL waiting (560 > 520)!
    run_block(&mut player, 520, Some(now1 + card_delay), now1, 5_000);
    t += block_ns(520, rate);
    let now2 = t.round() as u64;
    // Press 2 arrives on the second 520-frame block (which grows `target` to 520),
    // while Press 1 is STILL waiting -> Press 2 MUST keep the old 512-block delay!
    remote.press(Press::CueDown, now2);
    run_block(&mut player, 520, Some(now2 + card_delay), now2, 5_000);
    t += block_ns(520, rate);

    // Wait for both presses to take effect.
    for _ in 0..10 {
        let now = t.round() as u64;
        run_block(&mut player, 520, Some(now + card_delay), now, 5_000);
        t += block_ns(520, rate);
    }

    // Press 3 arrives when no press is waiting -> gets the NEW 520-block delay!
    let now3 = t.round() as u64;
    remote.press(Press::CueUp, now3);
    run_block(&mut player, 520, Some(now3 + card_delay), now3, 5_000);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].at - entries[0].heard, 960 + 512 + 48);
    assert_eq!(entries[1].at - entries[1].heard, 960 + 512 + 48);
    assert_eq!(entries[2].at - entries[2].heard, 960 + 520 + 48);
}

#[test]
fn late_blocks_slowest_and_late_presses_are_counted() {
    let rate = 48_000;
    let block = 240; // exactly 5_000_000 ns
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    // Fast block: 0.5 ms -> share 0.1
    run_block(&mut player, block, Some(now + card_delay), now, 500_000);
    now += block_dur;
    // Almost late: 4_999_999 ns -> NOT late
    run_block(&mut player, block, Some(now + card_delay), now, 4_999_999);
    now += block_dur;
    assert_eq!(remote.report(now).late_blocks, 0);
    assert!((remote.report(now).slowest - 4_999_999.0 / 5_000_000.0).abs() < 1e-6);

    // Exactly 1.0 -> LATE!
    run_block(&mut player, block, Some(now + card_delay), now, 5_000_000);
    now += block_dur;
    assert_eq!(remote.report(now).late_blocks, 1);
    assert!((remote.report(now).slowest - 1.0).abs() < 1e-9);

    // 1.5x -> LATE, slowest becomes 1.5!
    run_block(&mut player, block, Some(now + card_delay), now, 7_500_000);
    now += block_dur;
    assert_eq!(remote.report(now).late_blocks, 2);
    assert!((remote.report(now).slowest - 1.5).abs() < 1e-9);

    // Late press: pressed 30 ms ago (way past fixed delay of 16 ms).
    remote.press(Press::Play, now - 30 * NS_PER_MS);
    run_block(&mut player, block, Some(now + card_delay), now, 100_000);
    let rep = remote.report(now);
    assert_eq!(rep.late_presses, 1);
    let e = log.lock().unwrap().last().cloned().unwrap();
    assert!(e.at < e.received_at_frame);
}

#[test]
fn heard_position_moves_only_while_playing_never_past_stop_and_never_shows_unheard_track() {
    let rate = 48_000;
    let block = 480; // 10 ms
    let block_dur = 10 * NS_PER_MS;
    let card_delay = 500 * NS_PER_MS; // full half-second delay!
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // Load a short 1000-frame track (20.83 ms) and press Play.
    let mut now = 1_000 * NS_PER_MS;
    remote.press(Press::Load(make_loaded(rate, 1000)), now);
    run_block(&mut player, block, Some(now + card_delay), now, 10_000);
    let b0_leaves = now + card_delay;
    now += block_dur;

    // Before block 0 leaves speaker, track 1 must NOT be shown as heard!
    let early = remote.report(b0_leaves - 5 * NS_PER_MS);
    assert_eq!(early.heard, Heard { state: State::Empty, position: 0.0, track: 0 });

    // Run until track 1 is loaded (at block 0's at = ~511 ms -> ~52 blocks).
    for _ in 0..60 {
        run_block(&mut player, block, Some(now + card_delay), now, 10_000);
        now += block_dur;
    }
    assert_eq!(remote.report(now).status.track, 1);
    assert_eq!(remote.report(now).status.state, State::Paused);

    // While paused, heard position stays at 0.0 inside blocks.
    let rep_paused = remote.report(now + 250 * NS_PER_MS);
    assert_eq!(rep_paused.heard.state, State::Paused);
    assert_eq!(rep_paused.heard.position, 0.0);
    assert_eq!(rep_paused.heard.track, 1);

    // Press Play now, then run 60 blocks (600 ms, within the 1 s history window, covering the full 500 ms card delay)
    // so track 1 plays to its end (1000 frames) and pauses, AND load track 2 right after it finishes!
    let play_pressed_at = now;
    remote.press(Press::Play, play_pressed_at);
    let mut play_started_leaves = None;
    let mut stop_leaves = None;
    let mut prev_state = State::Paused;
    let mut load2_sent = false;
    let mut load2_leaves = None;
    let mut prev_track = 1u64;

    for _ in 0..60 {
        let leaves = now + card_delay;
        run_block(&mut player, block, Some(leaves), now, 10_000);
        let st = remote.report(now).status;
        if prev_state == State::Paused && st.state == State::Playing {
            play_started_leaves = Some(leaves);
        }
        if prev_state == State::Playing && st.state == State::Paused {
            stop_leaves = Some(leaves + block_dur);
            if !load2_sent {
                load2_sent = true;
                remote.press(Press::Load(make_loaded(rate, 5000)), now);
            }
        }
        if prev_track == 1 && st.track == 2 {
            load2_leaves = Some(leaves);
        }
        prev_state = st.state;
        prev_track = st.track;
        now += block_dur;
    }

    let play_l = play_started_leaves.expect("deck started playing");
    let stop_l = stop_leaves.expect("deck reached end of track and paused");
    let load2_l = load2_leaves.expect("track 2 loaded");

    // Verify heard smoothly interpolates inside a playing block (1 block after play started).
    let mid_playing = play_l + block_dur + block_dur / 2;
    let h_start = remote.report(play_l + block_dur).heard;
    let h_mid = remote.report(mid_playing).heard;
    let h_end = remote.report(play_l + 2 * block_dur).heard;
    assert_eq!(h_start.state, State::Playing);
    assert!(h_mid.position > h_start.position);
    assert!(h_mid.position <= h_end.position);
    assert!(h_end.position <= 1000.0);

    // Check every millisecond around the stop: heard position must NEVER exceed 1000.0!
    for ms in 0..40 {
        let q = stop_l - 20 * NS_PER_MS + ms * NS_PER_MS;
        let h = remote.report(q).heard;
        if h.track == 1 {
            assert!(h.position <= 1000.0, "heard ran past stop: {} at +{ms}ms", h.position);
        }
    }

    // Just before track 2 leaves the speaker, heard MUST still show track 1, even though status already shows track 2!
    let before_track2 = remote.report(load2_l - 1);
    assert_eq!(before_track2.status.track, 2);
    assert_eq!(before_track2.heard.track, 1);

    // After track 2's block finishes leaving, heard shows track 2!
    let after_track2 = remote.report(load2_l + block_dur);
    assert_eq!(after_track2.heard.track, 2);
    assert_eq!(after_track2.heard.position, 0.0);
}

#[test]
fn hidden_window_for_a_minute_immediately_gets_newest_news_and_heard() {
    let rate = 44_100;
    let block = 256; // ~5.8 ms
    let card_delay = 100 * NS_PER_MS;
    let step_ns = block_ns(block, rate);
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut t = 1_000_000_000.0f64;
    remote.press(Press::Load(make_loaded(rate, 44_100 * 120)), t as u64);
    run_block(&mut player, block, Some(t as u64 + card_delay), t as u64, 5_000);
    t += step_ns;
    // Wait a second for Load to apply, then Play.
    for _ in 0..40 {
        let now = t.round() as u64;
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        t += step_ns;
    }
    remote.press(Press::Play, t.round() as u64);

    // Now the window is HIDDEN for 65 seconds (~11,200 blocks) with ZERO calls to remote.report()!
    for _ in 0..11_200 {
        let now = t.round() as u64;
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        t += step_ns;
    }

    // Window wakes up and calls report() ONCE, before any further fill()!
    let wake_now = (t - step_ns).round() as u64;
    let rep = remote.report(wake_now);
    assert_eq!(rep.status.frame, (1 + 40 + 11_200) * block as u64);
    assert_eq!(rep.status.state, State::Playing);
    assert_eq!(rep.heard.state, State::Playing);
    assert_eq!(rep.heard.track, 1);
    // Heard position must be ~100 ms (~4410 frames) behind status.position!
    let lag = rep.status.position - rep.heard.position;
    assert!((lag - 4410.0).abs() < block as f64 + 10.0, "expected ~4410 frames lag, got {lag}");
}

#[test]
fn full_press_queue_loses_nothing_and_preserves_order() {
    let rate = 48_000;
    let block = 256;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // Flood 600 presses (more than PRESS_QUEUE_CAP = 256!) before a single block runs!
    for i in 0..600u64 {
        remote.press(Press::Quantize(i % 2 == 0), i * 1_000);
    }

    let mut t = 1_000_000.0f64;
    for _ in 0..40 {
        let now = t.round() as u64;
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        let _ = remote.report(now);
        t += block_ns(block, rate);
    }

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 600, "no press may be lost");
    for (i, e) in entries.iter().enumerate() {
        assert_eq!(e.kind, PressKind::Quantize(i % 2 == 0), "press order must be preserved at {i}");
        if i > 0 {
            assert!(e.at >= entries[i - 1].at, "press `at` must never go backwards");
        }
    }
}

#[test]
fn tracks_are_freed_on_window_side_and_full_return_queue_waits_without_dropping() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (mut deck, _, _) = MockDeck::new(rate);
    deck.max_returns = 4; // Small return queue inside deck to exercise Rule 23 refusal too!
    let (mut remote, mut player) = connect(deck, rate);

    let mut weak_tracks = Vec::new();
    let mut now = 0u64;

    // Load 80 tracks (more than RETURN_QUEUE_CAP = 64 + max_returns = 4) without calling report()!
    // Remember Remote::press() also frees returned tracks, so push them all in one burst first,
    // THEN run player blocks without touching Remote so returns_tx fills completely!
    for _ in 0..80 {
        let loaded = make_loaded(rate, 480);
        weak_tracks.push(Arc::downgrade(&loaded.track));
        remote.press(Press::Load(loaded), now);
    }

    // Run 30 blocks while Remote is completely silent: returns_tx (64) + deck.returns (4) fill up,
    // and remaining Loads wait in order without dropping a single track inside fill()!
    for _ in 0..30 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }

    // Because Remote hasn't called press() or report() yet, NONE of the 80 tracks should have been freed!
    let alive_before: usize = weak_tracks.iter().filter(|w| w.strong_count() > 0).count();
    assert_eq!(alive_before, 80, "Player::fill must never drop tracks");

    // Now Remote calls press() (or report()) and pumps blocks: all old tracks get freed on window side!
    for _ in 0..40 {
        let _ = remote.report(now);
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }
    let _ = remote.report(now);

    let alive_after: usize = weak_tracks.iter().filter(|w| w.strong_count() > 0).count();
    assert_eq!(alive_after, 1, "only the currently loaded track should remain alive");
    assert_eq!(remote.report(now).status.track, 80);
}

#[test]
fn set_rate_applies_held_presses_and_restamps_in_flight_presses() {
    let (deck, log, rate_changes) = MockDeck::new(44_100);
    let (mut remote, mut player) = connect(deck, 44_100);

    let mut t = 0.0f64;
    for _ in 0..5 {
        let now = t.round() as u64;
        run_block(&mut player, 256, Some(now + 20 * NS_PER_MS), now, 5_000);
        t += block_ns(256, 44_100);
    }

    // Press 1 is already in the deck (waiting for its future `at`).
    let now = t.round() as u64;
    remote.press(Press::Quantize(true), now);
    run_block(&mut player, 256, Some(now + 20 * NS_PER_MS), now, 5_000);
    t += block_ns(256, 44_100);
    // Press 1 hasn't taken effect yet because of 20 ms delay.
    assert!(!remote.report(now).status.quantize);

    // Press 2 is still on its way in the queue when the card changes to 96 kHz with 5 ms delay and 128-frame blocks!
    let now_switch = t.round() as u64;
    remote.press(Press::Quantize(false), now_switch);
    player.set_rate(96_000);

    // Press 1 took effect immediately during set_rate!
    assert!(remote.report(now_switch).status.quantize);
    assert_eq!(*rate_changes.lock().unwrap(), vec![(96_000, 6 * 256)]);

    // First block on the new 96 kHz card stamps Press 2 with the new card's delay (5ms + 128 + 1ms = 704 frames).
    let new_now = now_switch + 1_000_000;
    run_block(&mut player, 128, Some(new_now + 5 * NS_PER_MS), new_now, 5_000);
    let expected_new_delay = (frames_in(5.0, 96_000) + 128 + frames_in(1.0, 96_000)) as f64 / 96_000.0;
    assert!((remote.report(new_now).delay - expected_new_delay).abs() < 1e-9);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 2);
    // Press 2's heard must not reach before the rate-change frame (6 * 256 = 1536).
    assert!(entries[1].heard >= 6 * 256);
    assert!(entries[1].at >= 6 * 256);
}

#[test]
fn empty_blocks_and_large_nanos_near_u64_max_work_cleanly() {
    let rate = 48_000;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    // Empty block before any real block must not panic or divide by zero.
    let base = u64::MAX - 20 * NS_PER_SEC;
    run_block(&mut player, 0, Some(base + 10 * NS_PER_MS), base, 5_000);
    assert_eq!(remote.report(base).late_blocks, 0);
    assert_eq!(remote.report(base).slowest, 0.0);

    // Normal blocks near u64::MAX must keep exact precision.
    let mut now = base;
    let block = 240; // 5 ms
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += 5 * NS_PER_MS;
    }
    remote.press(Press::Play, now);
    run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
    let e = log.lock().unwrap().last().cloned().unwrap();
    assert_eq!(e.at - e.heard, 480 + 240 + 48);
    assert_eq!(e.heard, 10 * 240 - 480);

    // Empty block after initialization also works cleanly.
    run_block(&mut player, 0, Some(now + 10 * NS_PER_MS), now, 5_000);
    assert_eq!(remote.report(now).late_blocks, 0);
}

#[test]
fn two_threads_stress_never_loses_presses_or_tears_reports() {
    let rate = 48_000;
    let block = 240;
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let producer = thread::spawn(move || {
        for i in 0..400u64 {
            let t = i * block_dur;
            remote.press(Press::Quantize(i % 2 == 0), t);
            let rep = remote.report(t);
            assert!(rep.slowest.is_finite());
            assert!(rep.delay.is_finite());
            assert!(rep.heard.position.is_finite());
        }
        remote
    });

    let mut now = 0u64;
    for _ in 0..500 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }

    let mut remote: Remote = producer.join().unwrap();
    // Drain any presses left in `remote.pending`.
    for _ in 0..20 {
        let _ = remote.report(now);
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 400);
    for (i, e) in entries.iter().enumerate() {
        assert_eq!(e.kind, PressKind::Quantize(i % 2 == 0));
    }
}

#[test]
fn tracks_are_freed_by_remote_press_even_without_report() {
    let rate = 48_000;
    let block = 240;
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut weak = Vec::new();
    let mut now = 0u64;
    for _ in 0..10 {
        let loaded = make_loaded(rate, 480);
        weak.push(Arc::downgrade(&loaded.track));
        remote.press(Press::Load(loaded), now);
        // Run enough blocks for the load to take effect and be pushed to returns_tx.
        for _ in 0..6 {
            run_block(&mut player, block, Some(now + card_delay), now, 5_000);
            now += block_dur;
        }
    }
    // One more `press()` (no `report()` ever called!) must free all previous tracks.
    remote.press(Press::Quantize(true), now);
    let alive = weak.iter().filter(|w| w.strong_count() > 0).count();
    assert_eq!(alive, 1, "Remote::press must free returned tracks even if report is never called");
}

#[test]
fn card_delay_shrinks_after_whole_second_and_resets_if_brief() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 0u64;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let delay_20ms = (960 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - delay_20ms).abs() < 1e-9);

    // Drop to 10 ms for 0.5 seconds (100 blocks), then return to 20 ms -> must NOT change.
    for _ in 0..100 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    assert!((remote.report(now).delay - delay_20ms).abs() < 1e-9);

    // Drop to 10 ms for 1.05 seconds (210 blocks) -> MUST update to 10 ms!
    for _ in 0..210 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let delay_10ms = (480 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - delay_10ms).abs() < 1e-9);
}

#[test]
fn changing_block_sizes_and_mismatched_track_rate_keep_heard_and_presses_accurate() {
    let card_rate = 44_100;
    let track_rate = 96_000;
    let card_delay = 15 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(card_rate);
    let (mut remote, mut player) = connect(deck, card_rate);

    let sizes = [1usize, 64, 127, 256, 512, 33, 192];
    let mut t = 1_000_000_000.0f64;
    let mut frames_done = 0u64;

    // Load a 96 kHz track and start playing on a 44.1 kHz card with varying block sizes.
    remote.press(Press::Load(make_loaded(track_rate, 96_000 * 10)), t as u64);
    for i in 0..40 {
        let len = sizes[i % sizes.len()];
        let now = t.round() as u64;
        run_block(&mut player, len, Some(now + card_delay), now, 1_000);
        frames_done += len as u64;
        t += block_ns(len, card_rate);
    }
    remote.press(Press::Play, t.round() as u64);
    for i in 0..60 {
        let len = sizes[i % sizes.len()];
        let now = t.round() as u64;
        run_block(&mut player, len, Some(now + card_delay), now, 1_000);
        frames_done += len as u64;
        t += block_ns(len, card_rate);
    }

    // Query a 512-frame block halfway through: position should advance at 96_000 / 44_100 track frames per output frame!
    let now_before = t.round() as u64;
    let leaves_start = now_before + card_delay;
    let big = 512;
    run_block(&mut player, big, Some(leaves_start), now_before, 1_000);
    let dur = block_ns(big, card_rate).round() as u64;

    let h0 = remote.report(leaves_start).heard;
    let h_mid = remote.report(leaves_start + dur / 2).heard;
    let h1 = remote.report(leaves_start + dur).heard;
    let expected_step = big as f64 * (f64::from(track_rate) / f64::from(card_rate));
    assert!((h1.position - h0.position - expected_step).abs() < 1e-3);
    assert!((h_mid.position - (h0.position + expected_step * 0.5)).abs() < 0.5);

    // Check a press at the end gets exact heard frame despite changing block sizes.
    let now_after = (t + block_ns(big, card_rate)).round() as u64;
    remote.press(Press::Quantize(true), now_after);
    run_block(&mut player, 256, Some(now_after + card_delay), now_after, 1_000);
    let e = log.lock().unwrap().last().cloned().unwrap();
    let expected_heard = (frames_done + big as u64) - frames_in(15.0, card_rate);
    assert!((e.heard as i64 - expected_heard as i64).abs() <= 1);
}

#[test]
fn out_of_order_when_and_heard_max_and_bad_first_block() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 10 * NS_PER_SEC;
    // Block 0 has an impossible `leaves < now`, followed by valid `leaves` on block 1.
    run_block(&mut player, block, Some(now - 5_000), now, 5_000);
    now += block_dur;
    for _ in 0..20 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }
    // Block 1's valid 10 ms card delay should have been adopted right away!
    let expected_delay = (480 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - expected_delay).abs() < 1e-9);

    // Press 1 at `now`, followed by Press 2 with `when` 5 seconds OLDER (out of order + > HEARD_MAX!).
    remote.press(Press::Quantize(true), now);
    remote.press(Press::Quantize(false), now - 5 * NS_PER_SEC);
    run_block(&mut player, block, Some(now + card_delay), now, 5_000);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 2);
    // Rule 3: Press 2's `at` cannot precede Press 1's `at`.
    assert_eq!(entries[1].at, entries[0].at);
    // Rule 3: `heard` is at most 1 second (`rate` frames) before `at`.
    assert!(entries[1].at - entries[1].heard <= u64::from(rate));
}

#[test]
fn set_rate_restamps_press_held_due_to_full_deck() {
    let rate = 48_000;
    let block = 240;
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 20 * NS_PER_MS;
    let (mut deck, log, _) = MockDeck::new(rate);
    deck.max_pending = 2; // Tiny deck queue so press 3 is refused and held in `Player::held`!
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 0u64;
    for _ in 0..5 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }

    // Send 3 presses: 2 accepted into deck, 3rd refused and stored in `Player::held`!
    remote.press(Press::Quantize(true), now);
    remote.press(Press::Quantize(false), now);
    remote.press(Press::Quantize(true), now);
    run_block(&mut player, block, Some(now + card_delay), now, 5_000);
    assert_eq!(log.lock().unwrap().len(), 2);

    // Change card/rate while press 3 is in `Player::held`: presses 1 and 2 take effect in deck.set_rate,
    // and press 3 gets restamped on the new 96 kHz card's first block!
    player.set_rate(96_000);
    let new_now = now + block_dur;
    run_block(&mut player, 128, Some(new_now + 5 * NS_PER_MS), new_now, 5_000);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 3);
    // Press 3 must be stamped at or after the frame where set_rate occurred (6 * 240 = 1440).
    assert!(entries[2].at >= 6 * 240);
    assert!(entries[2].heard >= 6 * 240);
}

#[test]
fn candidate_streak_resets_when_fourth_block_disagrees_or_returns_to_old_timeline() {
    let rate = 48_000;
    let block = 240; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, log, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }

    // 2 blocks at +20 ms, then 3 blocks at +40 ms (streak restarted at 1 on the +40 ms shift, so 3 isn't 4 yet!).
    for _ in 0..2 {
        run_block(&mut player, block, Some(now + card_delay + 20 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    for _ in 0..3 {
        run_block(&mut player, block, Some(now + card_delay + 40 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    // Still on old timeline!
    remote.press(Press::Quantize(true), now);
    // 4th consecutive block at +40 ms switches right now!
    run_block(&mut player, block, Some(now + card_delay + 40 * NS_PER_MS), now, 5_000);
    let e = log.lock().unwrap().last().cloned().unwrap();
    // At block 15 (frame = 15 * 240 = 3600), leaves is now + 50ms (2400 frames ahead) -> heard = 3600 - 2400 = 1200!
    assert_eq!(e.heard, 1200);
}

#[test]
fn heard_goes_back_to_the_cue_point_at_the_frame_of_the_press() {
    let rate = 48_000;
    let block = 480; // 10 ms
    let block_dur = 10 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    remote.press(Press::Load(make_loaded(rate, 48_000)), now);
    for _ in 0..5 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }
    remote.press(Press::Play, now);
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + card_delay), now, 5_000);
        now += block_dur;
    }
    // Press Cue while playing so it jumps back to 0 and pauses mid-block!
    remote.press(Press::CueDown, now);
    let mut jump_leaves = None;
    let mut prev_pos = 0.0f64;
    for _ in 0..10 {
        let leaves = now + card_delay;
        run_block(&mut player, block, Some(leaves), now, 5_000);
        let st = remote.report(now).status;
        if prev_pos > 100.0 && st.state == State::Paused && st.position == 0.0 {
            jump_leaves = Some((leaves, prev_pos));
        }
        prev_pos = st.position;
        now += block_dur;
    }
    let (jump_l, start_pos) = jump_leaves.expect("cue jumped back to 0");
    // The press came at the beginning of a block, and waits for the card, one block and 1 ms: 48 frames into the block.
    let h_before = remote.report(jump_l + NS_PER_MS / 2).heard;
    assert_eq!(h_before.state, State::Playing);
    assert!((h_before.position - (start_pos + 24.0)).abs() < 0.01, "{}", h_before.position);
    let h_after = remote.report(jump_l + NS_PER_MS).heard;
    assert_eq!((h_after.state, h_after.position), (State::Paused, 0.0));
    // At the next block, heard is cleanly paused at 0.
    let h_next = remote.report(jump_l + block_dur).heard;
    assert_eq!(h_next.state, State::Paused);
    assert_eq!(h_next.position, 0.0);
}

/// Mock deck that loops continuously with exact rule-30 lap offsets, to test `Heard` across mid-block loop jumps.
struct LoopingDeck {
    frame: u64,
    start: u64,
    length: f64,
    lap: u64,
    straight: u64,
}

impl LoopingDeck {
    fn new(start: u64, length: f64) -> Self {
        Self { frame: 0, start, length, lap: 0, straight: start }
    }

    fn looping(&self) -> Loop {
        Loop { start: self.start, length: self.length }
    }

    fn current_pos(&self) -> f64 {
        (self.straight - self.looping().behind(self.lap)) as f64
    }
}

impl Deck for LoopingDeck {
    fn press(&mut self, _stamped: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        let on = self.looping();
        for slot in out.iter_mut() {
            *slot = SILENCE;
            self.straight += 1;
            self.frame += 1;
            while self.straight >= self.start + on.behind(self.lap + 1) {
                self.lap += 1;
            }
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: State::Playing,
            track: 1,
            position: self.current_pos(),
            looping: Some(self.looping()),
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

#[test]
fn heard_stays_inside_loop_and_wraps_forward_across_mid_block_jumps() {
    let rate = 48_000;
    let start = 48_000_u64;
    // Fractional length (~125 ms) so laps alternate between 6000 and 6001 frames, exercising rule 30 rounding too.
    let length = 6_000.4_f64;
    let end = start as f64 + length;
    let card_delay = 10 * NS_PER_MS;

    for block in [128usize, 240, 512] {
        let step_ns = block_ns(block, rate);
        let deck = LoopingDeck::new(start, length);
        let (mut remote, mut player) = connect(deck, rate);

        let mut t = 1_000_000_000.0_f64;
        let mut saw_jump_block = 0u32;
        let mut prev_heard = start as f64;

        // Run ~12 full laps.
        let total_blocks = (12 * 6000) / block + 10;
        for b in 0..total_blocks {
            let now = t.round() as u64;
            let leaves = now + card_delay;
            let pos_before = remote.report(now).status.position;
            run_block(&mut player, block, Some(leaves), now, 5_000);
            let pos_after = remote.report(now).status.position;

            // Sample 10 points inside this block's speaker window.
            let next_leaves = (t + step_ns).round() as u64 + card_delay;
            let is_jump = b > 0 && pos_after < pos_before;
            if is_jump {
                saw_jump_block += 1;
            }
            for step in 0..=10u64 {
                let sample_t = leaves + (next_leaves - leaves) * step / 10;
                let h = remote.report(sample_t).heard;
                assert!(
                    h.position >= start as f64 && h.position <= end + 1.0,
                    "block={block} b={b} step={step}: position {} outside [{start}, {end}]",
                    h.position
                );
                if b > 0 && step > 0 {
                    // Either moved forward, or wrapped cleanly from near `end` back to near `start` (never sliding
                    // backwards through the middle of the loop).
                    let moved_forward = h.position >= prev_heard - 1e-6;
                    let wrapped =
                        prev_heard > end - (block as f64 + 2.0) && h.position < start as f64 + (block as f64 + 2.0);
                    assert!(
                        moved_forward || wrapped,
                        "block={block} b={b} step={step}: slid backwards from {prev_heard} to {}",
                        h.position
                    );
                }
                prev_heard = h.position;
            }
            t += step_ns;
        }
        assert!(saw_jump_block >= 10, "expected at least 10 jump blocks, saw {saw_jump_block}");
    }
}

#[test]
fn late_events_record_all_three_kinds_with_exact_counts() {
    let rate = 48_000;
    let block = 240usize; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (deck, _, _) = MockDeck::new(rate);
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + card_delay), now, 100_000);
        now += block_dur;
    }

    // 1. TookTooLong: work lasts 6 ms for a 5 ms block.
    let took_long_at = now;
    run_block(&mut player, block, Some(now + card_delay), now, 6 * NS_PER_MS);
    now += block_dur;

    // 2. ReadyTooLate: short work (0.5 ms), but woke up 9.8 ms after `asked`, finishing 0.3 ms past `leaves`.
    let ready_late_at = now + 9_800_000;
    run_block(&mut player, block, Some(now + card_delay), ready_late_at, 500_000);
    now += block_dur;

    // Settle back for 6 healthy blocks so the next jump is clean.
    for _ in 0..6 {
        run_block(&mut player, block, Some(now + card_delay), now, 100_000);
        now += block_dur;
    }

    // 3. LeftOut: card skips 3 blocks (15 ms) and then runs 5 healthy blocks to confirm.
    now += 3 * block_dur;
    let hole_woke_at = now;
    for _ in 0..5 {
        run_block(&mut player, block, Some(now + card_delay), now, 100_000);
        now += block_dur;
    }

    let report = remote.report(now);
    let mut events: Vec<LateEvent> = Vec::new();
    remote.take_late_events(&mut events);

    let total_from_events: u64 = events.iter().map(|e| e.count).sum();
    assert_eq!(total_from_events, report.late_blocks);
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events[0].kind, LateKind::TookTooLong);
    assert_eq!(events[0].when, took_long_at);
    assert_eq!(events[0].count, 1);

    assert_eq!(events[1].kind, LateKind::ReadyTooLate);
    assert_eq!(events[1].when, ready_late_at);
    assert_eq!(events[1].count, 1);

    assert_eq!(events[2].kind, LateKind::LeftOut);
    assert_eq!(events[2].when, hole_woke_at);
    assert_eq!(events[2].count, 3);
}

type HandLog = Arc<Mutex<Vec<Hand>>>;
type WheelLog = Arc<Mutex<Vec<Wheel>>>;

/// Mock deck that records hands, wheel updates, and simulates backward/forward position movement under the hand.
struct HandDeck {
    frame: u64,
    state: State,
    position: f64,
    hand_on: bool,
    rate: u32,
    speed: f64,
    max_hands: usize,
    hands_in_block: usize,
    hands: HandLog,
    wheels: WheelLog,
}

impl HandDeck {
    fn new(rate: u32, start_pos: f64) -> (Self, HandLog, WheelLog) {
        let hands = Arc::new(Mutex::new(Vec::new()));
        let wheels = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                frame: 0,
                state: State::Paused,
                position: start_pos,
                hand_on: false,
                rate,
                speed: 0.0,
                max_hands: usize::MAX,
                hands_in_block: 0,
                hands: Arc::clone(&hands),
                wheels: Arc::clone(&wheels),
            },
            hands,
            wheels,
        )
    }
}

impl Deck for HandDeck {
    fn press(&mut self, _stamped: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        if self.hands_in_block >= self.max_hands {
            return Err(hand);
        }
        self.hands_in_block += 1;
        self.hand_on = hand.on;
        self.hands.lock().unwrap().push(hand);
        Ok(())
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.wheels.lock().unwrap().push(wheel);
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.hands_in_block = 0;
        out.fill(SILENCE);
        if self.hand_on {
            self.position += out.len() as f64 * self.speed;
        }
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: self.state,
            track: 1,
            position: self.position,
            speed: self.speed,
            hand: self.hand_on,
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
    }
}

#[test]
fn hand_queue_holds_fixed_delay_while_on_coalesces_waiting_never_loses_release_and_counts_late_apart() {
    let rate = 48_000;
    let block = 240usize; // 5 ms
    let block_dur = 5 * NS_PER_MS;
    let (deck, hands, wheels) = HandDeck::new(rate, 48_000.0);
    let (mut remote, mut player) = connect(deck, rate);

    // 1. Set wheel and warm up clock at 10 ms card delay (fixed delay = 480 + 240 + 48 = 768 frames).
    remote.set_wheel(Wheel::JOG);
    let mut now = 100 * NS_PER_MS;
    for _ in 0..10 {
        run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    assert_eq!(*wheels.lock().unwrap(), vec![Wheel::JOG]);
    let initial_delay = remote.report(now).delay;
    assert!((initial_delay - 768.0 / f64::from(rate)).abs() < 1e-9);

    // 2. Touch down on touch 1, then shift card delay to 25 ms for 1.5 seconds while hand stays ON.
    // Rule 55: fixed delay MUST NOT change while a hand is on!
    remote.hand(1, 0.0, true, now);
    run_block(&mut player, block, Some(now + 10 * NS_PER_MS), now, 5_000);
    now += block_dur;
    let first_hand = hands.lock().unwrap()[0];
    assert_eq!(first_hand.touch, 1);
    assert!(first_hand.on);
    let expected_at_0 = (10 * block as u64) + 240 + 48;
    assert_eq!(first_hand.at, expected_at_0);

    // 300 blocks = 1.5 s at 25 ms card delay while touch 1 is still on.
    for i in 0..300 {
        if i % 50 == 0 {
            remote.hand(1, (i as f64) * 0.01, true, now);
        }
        run_block(&mut player, block, Some(now + 25 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    assert!((remote.report(now).delay - initial_delay).abs() < 1e-9, "delay changed while hand was on!");

    // Release touch 1 -> after release passes `at`, the new 25 ms delay is adopted.
    remote.hand(1, 3.0, false, now);
    for _ in 0..20 {
        run_block(&mut player, block, Some(now + 25 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let expected_new = (1200 + 240 + 48) as f64 / f64::from(rate);
    assert!((remote.report(now).delay - expected_new).abs() < 1e-9);

    // 3. Overflow the 1,000-slot hand queue while Player is not called:
    //    - 1000 fill the ring
    //    - 50 more `on: true` for touch 2 coalesce into 1 waiting report with the latest total (50.0)
    //    - release (`on: false`) for touch 2 is NEVER overwritten even if touch 3 follows!
    hands.lock().unwrap().clear();
    for i in 0..HAND_ROOM {
        remote.hand(2, i as f64 * 0.001, true, now);
    }
    for i in 1..=50 {
        remote.hand(2, i as f64, true, now);
    }
    remote.hand(2, 50.5, false, now);
    remote.hand(3, 0.0, true, now);
    remote.hand(3, 1.25, true, now);
    remote.hand(3, 1.25, false, now);

    for _ in 0..5 {
        let _ = remote.report(now);
        run_block(&mut player, block, Some(now + 25 * NS_PER_MS), now, 5_000);
        now += block_dur;
    }
    let delivered = hands.lock().unwrap();
    // 1000 from ring + 1 coalesced touch-2 on + 1 touch-2 release + 1 coalesced touch-3 on + 1 touch-3 release = 1004.
    assert_eq!(delivered.len(), HAND_ROOM + 4);
    assert_eq!(delivered[HAND_ROOM].touch, 2);
    assert_eq!(delivered[HAND_ROOM].gone, 50.0);
    assert!(delivered[HAND_ROOM].on);
    assert_eq!(delivered[HAND_ROOM + 1].touch, 2);
    assert_eq!(delivered[HAND_ROOM + 1].gone, 50.5);
    assert!(!delivered[HAND_ROOM + 1].on);
    assert_eq!(delivered[HAND_ROOM + 2].touch, 3);
    assert_eq!(delivered[HAND_ROOM + 2].gone, 1.25);
    assert!(delivered[HAND_ROOM + 2].on);
    assert_eq!(delivered[HAND_ROOM + 3].touch, 3);
    assert_eq!(delivered[HAND_ROOM + 3].gone, 1.25);
    assert!(!delivered[HAND_ROOM + 3].on);
    drop(delivered);

    // 4. Late hand report is counted in `late_hands` and NOT in `late_presses`.
    let before = remote.report(now);
    remote.hand(4, 0.0, false, now - 200 * NS_PER_MS);
    run_block(&mut player, block, Some(now + 25 * NS_PER_MS), now, 5_000);
    let after = remote.report(now);
    assert_eq!(after.late_hands, before.late_hands + 1);
    assert_eq!(after.late_presses, before.late_presses);
}

#[test]
fn heard_interpolates_backwards_inside_block_under_the_hand_even_when_paused() {
    let rate = 48_000;
    let block = 480usize; // 10 ms
    let block_dur = 10 * NS_PER_MS;
    let card_delay = 10 * NS_PER_MS;
    let (mut deck, _, _) = HandDeck::new(rate, 96_000.0);
    // Deck is Paused, moving backwards at -2x speed under the hand!
    deck.speed = -2.0;
    let (mut remote, mut player) = connect(deck, rate);

    let mut now = 100 * NS_PER_MS;
    remote.hand(1, 0.0, true, now);
    run_block(&mut player, block, Some(now + card_delay), now, 5_000);
    now += block_dur;
    // Second block has `status_before.hand == true` and `status_after.hand == true`:
    // starts at 95040.0 and moves backwards by 960 frames to 94080.0.
    let leaves = now + card_delay;
    run_block(&mut player, block, Some(leaves), now, 5_000);

    let h0 = remote.report(leaves).heard;
    let h_mid = remote.report(leaves + block_dur / 2).heard;
    let h_end = remote.report(leaves + block_dur).heard;
    assert_eq!(h0.state, State::Paused);
    assert!((h0.position - 95_040.0).abs() < 1e-6);
    // The block is cut at the frame of the touch, and the time of that frame is a whole number of nanoseconds.
    assert!((h_mid.position - 94_560.0).abs() < 1e-3, "got {}", h_mid.position);
    assert!((h_end.position - 94_080.0).abs() < 1e-6);
}
