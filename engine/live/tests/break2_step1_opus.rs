//! Second attack on step 1: the real-time side. A test here fails only when a promise of `engine/SPEC.md` or of a
//! comment in `live` is broken.

use deck_core::{Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Status};
use deck_live::{Nanos, Player, Remote, connect};
use rtrb::{Consumer, Producer, RingBuffer};

const RATE: u32 = 48_000;
const BLOCK: u64 = 240;
/// 5 ms, the length of one block here.
const BLOCK_NS: Nanos = 5_000_000;

/// Writes down each press, in the order the deck gets them.
struct Notes {
    frame: u64,
    log: Producer<Stamped>,
}

impl Deck for Notes {
    fn press(&mut self, stamp: Stamped) -> Result<(), Stamped> {
        self.log.push(stamp).map_err(|rtrb::PushError::Full(stamp)| stamp)
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, state: State::Playing, position: self.frame as f64, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

fn card() -> (Remote, Player<Notes>, Consumer<Stamped>) {
    let (log, seen) = RingBuffer::new(4096);
    let (remote, player) = connect(Notes { frame: 0, log }, RATE);
    (remote, player, seen)
}

/// One block: when the card asked, when it says the block leaves, and how long the work took.
fn block(player: &mut Player<Notes>, size: usize, now: Nanos, leaves: Nanos, took: Nanos) {
    let mut out = [SILENCE; 2048];
    let calls = std::cell::Cell::new(0);
    player.fill(&mut out[..size], Some(leaves), || now + if calls.replace(calls.get() + 1) == 0 { 0 } else { took });
}

/// A small generator, so that each run is the same.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// The test of chapter 2 is "no late block in 30 minutes", and SPEC.md says that `live` counts what is late.
/// Here the computer wakes the sound thread 4.8 ms too late. The work is short, but it ends 0.3 ms after the moment
/// at which the card had to play the block. The owner hears a hole, so the count can't stay at 0.
#[test]
fn a_block_that_is_ready_after_its_moment_is_late() {
    let (mut remote, mut player, _seen) = card();
    for i in 0..20 {
        let asked = i * BLOCK_NS;
        let wakes_late = if i == 10 { 4_800_000 } else { 0 };
        block(&mut player, BLOCK as usize, asked + wakes_late, asked + BLOCK_NS, 500_000);
    }
    assert_eq!(remote.report(20 * BLOCK_NS).late_blocks, 1);
}

/// The same promise when the thread slept through a whole block. The card played nothing for 5 ms and went on, so its
/// own times make a step of one block. `live` sees that step and moves its clock, so it can count the hole too.
#[test]
fn a_block_that_the_card_had_to_skip_is_late() {
    let (mut remote, mut player, _seen) = card();
    for i in 0..40 {
        let asked = (i + u64::from(i >= 10)) * BLOCK_NS;
        block(&mut player, BLOCK as usize, asked, asked + BLOCK_NS, 500_000);
    }
    assert!(remote.report(41 * BLOCK_NS).late_blocks >= 1);
}

/// Rule 2 gives each press the same delay, and rule 10 needs the frame that was heard. Three hours on bluetooth
/// headphones: 200 ms of delay, a card that runs 0.03% fast, a new block size at each call, and times that are up
/// to 20 us wrong.
#[test]
fn three_hours_on_bluetooth_keep_each_press_in_place() {
    let (mut remote, mut player, mut seen) = card();
    let mut dice = Dice(7);
    let real_ns = 1e9 / (f64::from(RATE) * 1.0003);
    let delay_ns = 200_000_000;
    let leaves_at = |frame: u64| 1_000_000_000 + (frame as f64 * real_ns) as Nanos;
    let (mut frame, mut count, mut delay) = (0, 0, None);
    while frame < 3 * 3600 * u64::from(RATE) {
        let size = 256 + dice.below(257);
        let leaves = leaves_at(frame) + dice.below(40_000) - 20_000;
        let now = leaves_at(frame) - delay_ns;
        // About one press each second, once the first seconds have shown the usual blocks.
        let when = (frame > 480_000 && dice.below(125) == 0).then(|| now - dice.below(2_000_000));
        if let Some(when) = when {
            remote.press(Press::Play, when);
        }
        block(&mut player, size as usize, now, leaves, 10_000);
        if let Some(when) = when {
            let stamp = seen.pop().expect("the press arrives in the next block");
            let heard = (when - 1_000_000_000) as f64 / real_ns;
            assert!((stamp.heard as f64 - heard).abs() < 3.0, "at {frame}: {} and not {heard}", stamp.heard);
            // The two frames are rounded apart, so their distance can change by one.
            let wait = stamp.at - stamp.heard;
            assert!(wait.abs_diff(*delay.get_or_insert(wait)) <= 1, "at {frame}: {wait} and not {delay:?}");
            count += 1;
        }
        frame += size;
    }
    let report = remote.report(leaves_at(frame));
    assert!(count > 3000);
    assert_eq!((report.late_presses, report.late_blocks), (0, 0));
}

/// SPEC.md: a release is never lost, and rule 3: presses take effect in the order they were made. Random nights: sleeps,
/// sleeps during the first blocks after a sleep, skipped blocks, other delays, times that make no sense, and
/// blocks of any size. No press may wait for longer than the 16 blocks after which the clock is taken as it is, and
/// after ten quiet blocks each press is at its place again.
#[test]
fn no_disturbance_loses_or_reorders_or_keeps_a_press() {
    for seed in 1..400 {
        let mut dice = Dice(seed);
        let (mut remote, mut player, mut seen) = card();
        let (mut now, mut card_delay, mut frame) = (3_000_000_000, 5_000_000, 0);
        let (mut made, mut got, mut last_at) = (0_u64, 0, 0);
        let mut made_at = std::collections::VecDeque::new();
        for i in 0..600_u64 {
            let calm = i > 560;
            match dice.below(12) {
                0 if !calm => now += dice.below(3_600) * 1_000_000_000,
                1 if !calm => now += dice.below(4) * BLOCK_NS,
                2 if !calm => card_delay = dice.below(210_000_000),
                _ => {}
            }
            for _ in 0..dice.below(3) {
                // On and off in turn, so that a change of order shows.
                let ago = dice.below(3_000_000);
                remote.press(Press::Quantize(made.is_multiple_of(2)), now - ago);
                // The frame that leaves the speaker at the moment of the press.
                let true_place = frame as f64 - (card_delay + ago) as f64 * f64::from(RATE) / 1e9;
                made_at.push_back((i, true_place));
                made += 1;
            }
            let wild = !calm && dice.below(20) == 0;
            let leaves = if wild { dice.below(now * 2) } else { now + card_delay };
            let size = [64, 127, 240, 512, 1024][dice.below(5) as usize];
            block(&mut player, size, now, leaves, 1000);
            while let Ok(stamp) = seen.pop() {
                assert!(matches!(stamp.press, Press::Quantize(on) if on == (got % 2 == 0)), "seed {seed}: order");
                assert!(stamp.at >= last_at && stamp.heard <= stamp.at, "seed {seed}: {stamp:?} after {last_at}");
                assert!(stamp.at <= frame + 48_000, "seed {seed}: {stamp:?} is far away from {frame}");
                let (pressed, true_place) = made_at.pop_front().unwrap();
                let waited = i - pressed;
                assert!(waited <= 17, "seed {seed}: press {got} waited {waited} blocks");
                // After ten quiet blocks the clock is known again to within 1 ms, whatever came before.
                let off = stamp.heard as f64 - true_place;
                assert!(pressed < 571 || off.abs() < 48.0, "seed {seed}: press {got} is {off} frames off");
                last_at = stamp.at;
                got += 1;
            }
            frame += size as u64;
            now += size as u64 * 1_000_000_000 / u64::from(RATE);
        }
        assert_eq!(got, made, "seed {seed}");
    }
}
