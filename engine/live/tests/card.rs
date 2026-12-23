#![allow(clippy::disallowed_macros, reason = "The bench allocation counter uses thread_local!")]

use deck_core::{Beats, Deck, Frame, Loaded, Press, Stamped, State, Status, Track};
use deck_live::{Nanos, Player, Remote, Report, connect};
use rtrb::{Consumer, Producer, RingBuffer};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// The live crate has no dependency on the bench. Use its actual allocator here too.
// The counter needs thread-local storage and its own tests create a thread.
#[allow(clippy::disallowed_methods)]
#[path = "../../bench/src/guard.rs"]
mod guard;

const RATE: u64 = 48_000;
const ORIGIN: Nanos = 8_000_000_000;
const CARD: u64 = 960;
const BLOCK: u64 = 240;
const EXTRA: u64 = RATE / 1000;
const DELAY: u64 = CARD + BLOCK + EXTRA;

fn time(frame: u64) -> Nanos {
    ORIGIN + (frame * 1_000_000_000 + RATE / 2) / RATE
}

#[derive(Debug, PartialEq)]
enum Action {
    Play,
    Down,
    Up,
    Quantize(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    Tempo(f64),
    KeyLock(bool),
    Load,
    Beats,
}

#[derive(Debug)]
struct Seen {
    action: Action,
    heard: u64,
    at: u64,
}

struct Recorder {
    log: Producer<Seen>,
    blocked: Arc<AtomicBool>,
    rate: Arc<AtomicU32>,
    frame: u64,
    returned: Option<Loaded>,
    status_at: fn(u64) -> Status,
}

impl Deck for Recorder {
    fn press(&mut self, stamp: Stamped) -> Result<(), Stamped> {
        if self.blocked.load(Ordering::Relaxed) || self.returned.is_some() {
            return Err(stamp);
        }
        let action = match stamp.press {
            Press::Play => Action::Play,
            Press::CueDown => Action::Down,
            Press::CueUp => Action::Up,
            Press::Quantize(on) => Action::Quantize(on),
            Press::LoopIn => Action::LoopIn,
            Press::LoopOut => Action::LoopOut,
            Press::LoopExit => Action::LoopExit,
            Press::Tempo(to) => Action::Tempo(to),
            Press::KeyLock(on) => Action::KeyLock(on),
            other @ (Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_)) => unreachable!("no test here presses {other:?}"),
            Press::Load(track) => {
                self.returned = Some(track);
                Action::Load
            }
            Press::Beats(_) => Action::Beats,
        };
        self.log.push(Seen { action, heard: stamp.heard, at: stamp.at }).unwrap();
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        for frame in out {
            *frame = [self.frame as f32, -0.5];
            self.frame += 1;
        }
    }

    fn status(&self) -> Status {
        (self.status_at)(self.frame)
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.returned.take()
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate.store(rate, Ordering::Relaxed);
    }
}

struct Card {
    remote: Remote,
    player: Player<Recorder>,
    log: Consumer<Seen>,
    blocked: Arc<AtomicBool>,
    rate: Arc<AtomicU32>,
    frame: u64,
}

impl Card {
    fn new() -> Self {
        Self::with_status(|frame| Status { frame, ..Status::default() })
    }

    fn with_status(status_at: fn(u64) -> Status) -> Self {
        let (log, events) = RingBuffer::new(32768);
        let blocked = Arc::new(AtomicBool::new(false));
        let rate = Arc::new(AtomicU32::new(RATE as u32));
        let deck = Recorder { log, blocked: blocked.clone(), rate: rate.clone(), frame: 0, returned: None, status_at };
        let (remote, player) = connect(deck, RATE as u32);
        Self { remote, player, log: events, blocked, rate, frame: 0 }
    }

    fn fill(&mut self, size: u64, now: Nanos, leaves: Option<Nanos>, elapsed: Nanos) {
        let mut out = vec![[f32::NAN; 2]; size as usize];
        let calls = Cell::new(0);
        guard::forbid(|| {
            self.player.fill(&mut out, leaves, || {
                let call = calls.get();
                calls.set(call + 1);
                if call == 0 { now } else { now + elapsed }
            })
        });
        if size > 0 {
            assert_eq!(calls.get(), 2);
        }
        for (i, frame) in out.into_iter().enumerate() {
            assert_eq!(frame, [(self.frame + i as u64) as f32, -0.5]);
        }
        self.frame += size;
    }

    fn block(&mut self, size: u64) {
        self.fill(size, time(self.frame), Some(time(self.frame + CARD)), 0);
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.block(BLOCK);
        }
    }

    fn report(&mut self) -> Report {
        self.remote.report(time(self.frame))
    }

    fn press(&mut self, press: Press, when: u64) {
        self.remote.press(press, time(when));
    }

    fn next(&mut self) -> Seen {
        self.log.pop().expect("a press was lost")
    }
}

fn check_stamp(stamp: Seen, heard: u64, delay: u64) {
    assert_eq!(stamp.heard, heard, "{stamp:?}");
    assert_eq!(stamp.at, heard + delay, "{stamp:?}");
}

#[test]
fn the_same_moments_give_the_same_frames_in_every_size_of_block() {
    // All cards start with the same maximum. Smaller blocks must never shorten the delay.
    for size in [1, 64, 127, 256, 512] {
        let mut card = Card::new();
        card.block(512);
        for i in 0..512 {
            let when = 2048 + i * 1025;
            while card.frame < when {
                card.block(size);
            }
            card.press(Press::Play, when);
            card.block(size);
            check_stamp(card.next(), when - CARD, CARD + 512 + EXTRA);
        }
        assert_eq!(card.report().late_presses, 0);
    }
}

#[test]
fn one_large_request_does_not_change_the_delay_but_two_nearby_do() {
    let mut card = Card::new();
    card.run(8);
    card.block(512);
    card.run(4);
    card.press(Press::CueDown, card.frame);
    card.block(BLOCK);
    let first = card.next();
    assert_eq!(first.at - first.heard, DELAY);
    card.run(4);
    card.block(512);
    card.run(240);
    card.press(Press::CueUp, card.frame);
    card.block(BLOCK);
    let second = card.next();
    assert_eq!(second.at - second.heard, CARD + 512 + EXTRA);
}

#[test]
fn two_large_requests_more_than_a_second_apart_do_not_change_the_delay() {
    let mut card = Card::new();
    card.run(8);
    card.block(512);
    card.run(210);
    card.block(512);
    card.run(8);
    card.press(Press::Play, card.frame);
    card.block(BLOCK);
    let stamp = card.next();
    assert_eq!(stamp.at - stamp.heard, DELAY);
}

#[test]
fn a_new_delay_waits_for_the_presses_already_on_their_way() {
    let mut card = Card::new();
    card.run(8);
    card.block(256);
    card.run(2);
    let when = card.frame;
    card.press(Press::CueDown, when);
    card.block(BLOCK);
    card.press(Press::CueUp, when + BLOCK);
    card.block(256);
    let down = card.next();
    let up = card.next();
    check_stamp(down, when - CARD, DELAY);
    check_stamp(up, when + BLOCK - CARD, DELAY);
    card.run(8);
    card.press(Press::Play, card.frame);
    card.block(BLOCK);
    let later = card.next();
    assert_eq!(later.at - later.heard, CARD + 256 + EXTRA);
}

#[test]
fn missing_card_times_mean_one_block_of_card_delay() {
    let mut card = Card::new();
    for _ in 0..8 {
        card.fill(BLOCK, time(card.frame), None, 0);
    }
    let when = card.frame - 73;
    card.press(Press::Play, when);
    card.fill(BLOCK, time(card.frame), None, 0);
    check_stamp(card.next(), when - BLOCK, 2 * BLOCK + EXTRA);
}

#[test]
fn impossible_card_times_and_three_agreeing_outliers_cannot_move_a_press() {
    let mut card = Card::new();
    card.run(20);
    for offset in [-1, 24001, 720, 1440] {
        for _ in 0..if offset == -1 || offset > 24000 { 6 } else { 3 } {
            let now = card.frame;
            card.press(Press::Play, now - 7);
            card.fill(BLOCK, time(now), Some(time(now.checked_add_signed(offset).unwrap())), 0);
            check_stamp(card.next(), now - 7 - CARD, DELAY);
        }
        card.run(6);
    }
}

#[test]
fn a_confirmed_clock_jump_changes_the_heard_frame_before_it_changes_the_delay() {
    let mut card = Card::new();
    card.run(10);
    let new_card = CARD + 144;
    for block in 0..230 {
        let now = card.frame;
        if [5, 180, 229].contains(&block) {
            card.press(Press::Play, now);
        }
        card.fill(BLOCK, time(now), Some(time(now + new_card)), 0);
        if [5, 180, 229].contains(&block) {
            let delay = if block < 200 { DELAY } else { new_card + BLOCK + EXTRA };
            check_stamp(card.next(), now - new_card, delay);
        }
    }
}

#[test]
fn small_clock_errors_and_slow_drift_do_not_change_the_fixed_delay() {
    let mut card = Card::new();
    card.run(10);
    for i in 0..600 {
        let now = card.frame;
        let error = if i % 2 == 0 { 3 } else { -3 };
        let drift = i / 20;
        let leaves = (now + CARD + drift).checked_add_signed(error).unwrap();
        card.press(Press::Play, now);
        card.fill(BLOCK, time(now), Some(time(leaves)), 0);
        let stamp = card.next();
        assert_eq!(stamp.at - stamp.heard, DELAY);
        assert!(stamp.heard.abs_diff(now - CARD - drift) <= 8, "{stamp:?} at {now}");
    }
}

#[test]
fn late_callbacks_that_come_together_still_use_the_speaker_clock() {
    let mut card = Card::new();
    card.run(10);
    let now = card.frame + 2 * BLOCK;
    card.press(Press::Play, now);
    for _ in 0..3 {
        card.fill(BLOCK, time(now), Some(time(card.frame + CARD)), 0);
    }
    check_stamp(card.next(), now - CARD, DELAY);
    assert_eq!(card.report().late_presses, 0);
}

#[test]
fn the_slowest_block_and_the_count_of_late_blocks_survive_a_fast_block() {
    let mut card = Card::new();
    for elapsed in [2_500_000, 6_000_000, 12_500_000, 100] {
        card.fill(BLOCK, time(card.frame), Some(time(card.frame + CARD)), elapsed);
    }
    let report = card.report();
    assert_eq!(report.late_blocks, 2);
    assert!((report.slowest - 2.5).abs() < 1e-6);
    assert!((report.delay * RATE as f64 - DELAY as f64).abs() < 0.5, "{report:?}");
}

#[test]
fn very_large_empty_and_changing_blocks_pass_every_frame_through() {
    let mut card = Card::new();
    for size in [127, 0, 1, 64, 2206, 512, 0, 65537, 127, 1, 0, 512] {
        card.block(size);
        let report = card.report();
        assert_eq!(report.status.frame, card.frame);
        assert!(report.slowest.is_finite() && report.delay.is_finite());
    }
}

#[test]
fn old_presses_count_as_late_once_each_and_newer_ones_cannot_overtake() {
    let mut card = Card::new();
    card.run(250);
    let now = card.frame;
    card.press(Press::CueDown, 1);
    card.press(Press::CueUp, now - 1000);
    card.press(Press::Play, now);
    card.press(Press::Quantize(true), now - 20);
    card.run(4);
    let down = card.next();
    let up = card.next();
    let play = card.next();
    let quantize = card.next();
    assert_eq!(
        [down.action, up.action, play.action, quantize.action],
        [Action::Down, Action::Up, Action::Play, Action::Quantize(true)]
    );
    // The deck can itself apply the lower bound on late stamps (rule 3).
    assert_eq!(down.at.max(now), now);
    assert_eq!(up.at.max(now), now);
    assert!(down.heard <= down.at && down.at - down.heard <= RATE);
    assert_eq!(play.at, now + BLOCK + EXTRA);
    assert_eq!(quantize.at, play.at);
    assert_eq!(card.report().late_presses, 2);
}

#[test]
fn a_refused_press_keeps_its_place_and_its_original_heard_frame() {
    let mut card = Card::new();
    card.run(10);
    let when = card.frame;
    card.blocked.store(true, Ordering::Relaxed);
    card.press(Press::CueDown, when);
    card.run(1);
    card.press(Press::CueUp, when + 12);
    card.run(12);
    assert!(card.log.is_empty());
    card.blocked.store(false, Ordering::Relaxed);
    card.run(4);
    for (offset, action) in [(0, Action::Down), (12, Action::Up)] {
        let stamp = card.next();
        assert_eq!(stamp.action, action);
        assert_eq!(stamp.heard, when + offset - CARD);
        assert!(stamp.at <= when + 14 * BLOCK);
    }
    assert_eq!(card.report().late_presses, 2);
}

#[test]
fn a_full_queue_delivers_every_press_and_release_once_in_order() {
    let mut card = Card::new();
    card.run(12);
    card.blocked.store(true, Ordering::Relaxed);
    let count = 16384;
    let mut expected = Vec::new();
    for i in 0..count {
        let (press, action) = match i % 4 {
            0 => (Press::CueDown, Action::Down),
            1 => (Press::Play, Action::Play),
            2 => (Press::CueUp, Action::Up),
            _ => (Press::Quantize(i % 12 == 3), Action::Quantize(i % 12 == 3)),
        };
        expected.push(action);
        card.press(press, card.frame);
    }
    card.run(5);
    assert!(card.log.is_empty());
    card.blocked.store(false, Ordering::Relaxed);
    for _ in 0..=count {
        card.report();
        card.block(BLOCK);
        if card.log.slots() >= count {
            break;
        }
    }
    card.report();
    card.run(3);
    for action in expected {
        assert_eq!(card.next().action, action);
    }
    assert!(card.log.is_empty());
}

#[test]
fn both_press_and_report_free_returned_tracks_and_beats() {
    let mut card = Card::new();
    card.run(6);
    let mut references = Vec::new();
    for i in 0..3 {
        let track = Track::from_frames(44100, &[[0.5, 0.25]]);
        let beats = Arc::new(Beats::new([i as f64]));
        references.push((Arc::downgrade(&track), Arc::downgrade(&beats)));
        card.press(Press::Load(Loaded { track, beats }), card.frame);
        card.block(BLOCK);
        assert_eq!(card.next().action, Action::Load);
        let (sound, grid) = references.last().unwrap();
        assert!(sound.upgrade().is_some() && grid.upgrade().is_some());
        // A press on its own must collect the previous return.
        if i > 0 {
            let (sound, grid) = &references[i - 1];
            assert!(sound.upgrade().is_none() && grid.upgrade().is_none());
        }
    }
    card.report();
    for (sound, grid) in references {
        assert!(sound.upgrade().is_none() && grid.upgrade().is_none());
    }
}

#[test]
fn returned_tracks_wait_for_the_window_even_when_the_queues_fill() {
    let mut card = Card::new();
    card.run(6);
    let sound = Track::from_frames(44100, &[[0.25, 0.125]]);
    let mut references = Vec::new();
    // Independent handles let the test check thousands of returns with one copy of the sound.
    for _ in 0..4096 {
        let track = sound.another();
        let beats = Arc::new(Beats::new([1.0, 2.0]));
        references.push((Arc::downgrade(&track), Arc::downgrade(&beats)));
        card.press(Press::Load(Loaded { track, beats }), card.frame);
    }
    card.press(Press::CueUp, card.frame);
    card.run(12000);
    for (track, beats) in &references {
        assert!(track.upgrade().is_some() && beats.upgrade().is_some());
    }
    for _ in 0..references.len() + 10 {
        card.report();
        card.block(BLOCK);
        if card.log.slots() > references.len() {
            break;
        }
    }
    card.report();
    for (track, beats) in references {
        assert_eq!(card.next().action, Action::Load);
        assert!(track.upgrade().is_none() && beats.upgrade().is_none());
    }
    assert_eq!(card.next().action, Action::Up);
    assert!(card.log.is_empty());
}

#[test]
fn a_new_card_sets_its_own_delay_and_rate_without_resetting_the_frame_count() {
    let mut card = Card::new();
    card.run(12);
    let start = card.frame;
    let now = time(start);
    card.remote.press(Press::CueDown, now);
    card.player.set_rate(96000);
    assert_eq!(card.rate.load(Ordering::Relaxed), 96000);
    // 1 ms blocks, 2 ms of card delay. The press was in the window queue at the change.
    for i in 0..10 {
        let at = now + i * 1_000_000;
        if i == 6 {
            card.remote.press(Press::CueUp, at);
        }
        card.fill(96, at, Some(at + 2_000_000), 0);
    }
    let down = card.next();
    let up = card.next();
    assert_eq!([down.action, up.action], [Action::Down, Action::Up]);
    assert!(down.at <= up.at);
    assert_eq!(up.heard, start + 4 * 96);
    assert_eq!(up.at - up.heard, 4 * 96);
    assert_eq!(card.remote.report(now + 10_000_000).status.frame, start + 960);
}

// A deck with a script already queued. Track one runs at twice the card rate.
// Each change has happened by the time the next block begins.
fn script(frame: u64) -> Status {
    let (state, track, position) = match frame / BLOCK {
        0..=1 => (State::Empty, 0, 0),
        2..=3 => (State::Paused, 1, 0),
        4..=9 => (State::Playing, 1, 2 * (frame - 4 * BLOCK)),
        10..=12 => (State::Paused, 1, 5 * BLOCK),
        13..=15 => (State::Previewing, 1, 2 * (frame - 13 * BLOCK)),
        16..=17 => (State::Paused, 2, 0),
        18..=23 => (State::Playing, 2, frame - 18 * BLOCK),
        _ => (State::Paused, 2, 6 * BLOCK),
    };
    Status { frame, state, track, position: position as f64, missing: frame / 120, ..Status::default() }
}

#[test]
fn the_window_sees_the_audible_track_and_position_at_each_block_boundary() {
    let mut card = Card::with_status(script);
    for i in 0..32 {
        card.block(BLOCK);
        let report = card.report();
        assert_eq!(report.status, script(card.frame));
        if card.frame >= CARD {
            let audible = script(card.frame - CARD);
            assert_eq!(report.heard.state, audible.state, "block {i}");
            assert_eq!(report.heard.track, audible.track, "block {i}");
            assert_eq!(report.heard.position, audible.position, "block {i}");
        }
    }
}

#[test]
fn the_position_between_blocks_moves_at_the_track_rate_and_holds_while_paused() {
    let mut card = Card::with_status(script);
    for _ in 0..32 {
        card.block(BLOCK);
        let heard = card.frame.saturating_sub(CARD);
        if [5, 6, 11, 14, 19, 25].contains(&(heard / BLOCK)) {
            for offset in [1, 55, 119, 239] {
                let report = card.remote.report(time(card.frame + offset));
                let expected = script(heard + offset);
                assert_eq!(report.heard.track, expected.track);
                assert_eq!(report.heard.state, expected.state);
                assert!((report.heard.position - expected.position).abs() < 1.0, "{report:?} vs {expected:?}");
            }
        }
    }
}

#[test]
fn after_a_minute_without_drawing_the_first_report_is_current() {
    let mut card = Card::with_status(|frame| Status {
        frame,
        track: 1,
        state: State::Playing,
        position: frame as f64,
        ..Status::default()
    });
    card.run(12000);
    assert_eq!(card.frame, 60 * RATE);
    let report = card.report();
    assert_eq!(report.status.frame, card.frame);
    assert_eq!(report.heard.position, (card.frame - CARD) as f64);
}

#[test]
fn forty_four_point_one_khz_keeps_the_same_stamp_after_many_short_blocks() {
    let mut card = Card::new();
    card.player.set_rate(44100);
    let at = |frame: u64| ORIGIN + (frame * 1_000_000_000 + 22050) / 44100;
    for block in 0..3000 {
        let start = card.frame;
        if block > 10 {
            card.remote.press(Press::Play, at(start - block % 127));
        }
        card.fill(127, at(start), Some(at(start + 441)), 0);
        if block > 10 {
            check_stamp(card.next(), start - block % 127 - 441, 441 + 127 + 44);
        }
    }
}

#[test]
fn a_replacement_card_at_the_same_rate_can_have_a_shorter_delay() {
    let mut card = Card::new();
    card.run(12);
    card.player.set_rate(RATE as u32);
    let start = card.frame;
    // The device was unplugged for five seconds. The output frame count did not advance.
    let resume = time(start + 5 * RATE);
    for i in 0..10 {
        let now = resume + i * 2_000_000;
        if i == 6 {
            card.remote.press(Press::Play, now);
        }
        card.fill(96, now, Some(now + 2_000_000), 0);
    }
    check_stamp(card.next(), start + 5 * 96, 96 + 96 + EXTRA);
}

#[test]
fn play_and_release_in_the_same_frame_arrive_together_in_the_original_order() {
    let mut card = Card::new();
    card.run(12);
    let when = card.frame - 10;
    card.press(Press::CueDown, when);
    card.press(Press::Play, when);
    card.press(Press::CueUp, when);
    card.run(3);
    for action in [Action::Down, Action::Play, Action::Up] {
        let stamp = card.next();
        assert_eq!(stamp.action, action);
        check_stamp(stamp, when - CARD, DELAY);
    }
    assert!(card.log.is_empty());
}

#[test]
fn a_press_exactly_at_the_next_frame_is_on_time_and_one_frame_before_is_late() {
    let mut card = Card::new();
    card.run(12);
    let when = card.frame - BLOCK - EXTRA;
    card.press(Press::CueDown, when - 1);
    card.press(Press::CueUp, when);
    card.run(3);
    let down = card.next();
    assert_eq!(down.heard, when - 1 - CARD);
    check_stamp(card.next(), when - CARD, DELAY);
    assert_eq!(card.report().late_presses, 1);
}
