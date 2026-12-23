use crate::{Nanos, Player, Remote, connect};
use deck_core::{Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use rtrb::{Consumer, Producer, RingBuffer};

const RATE: u32 = 48_000;
const BLOCK: usize = 240;
const CARD_LATENCY: u64 = 240;
const ONE_MS: u64 = 48;

fn ns(frame: u64) -> Nanos {
    (frame * 1_000_000_000 + u64::from(RATE) / 2) / u64::from(RATE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Load,
    Beats,
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    Loop,
    Tempo,
}

#[derive(Debug, Clone, Copy)]
struct Recorded {
    kind: Kind,
    heard: u64,
    at: u64,
}

struct SpyDeck {
    frame: u64,
    tx: Producer<Recorded>,
}

impl Deck for SpyDeck {
    fn press(&mut self, stamp: Stamped) -> Result<(), Stamped> {
        let kind = match stamp.press {
            Press::Load(_) => Kind::Load,
            Press::Beats(_) => Kind::Beats,
            Press::Play => Kind::Play,
            Press::CueDown => Kind::CueDown,
            Press::CueUp => Kind::CueUp,
            Press::Quantize(on) => Kind::Quantize(on),
            Press::LoopIn
            | Press::LoopOut
            | Press::LoopExit
            | Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Slip(_) => Kind::Loop,
            Press::Tempo(_) | Press::KeyLock(_) | Press::Bend(_) => Kind::Tempo,
        };
        let _ = self.tx.push(Recorded { kind, heard: stamp.heard, at: stamp.at });
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

fn spy_card() -> (Remote, Player<SpyDeck>, Consumer<Recorded>) {
    let (tx, rx) = RingBuffer::new(256);
    let (remote, player) = connect(SpyDeck { frame: 0, tx }, RATE);
    (remote, player, rx)
}

fn fill_block<D: Deck>(player: &mut Player<D>, now_frame: u64, size: usize, latency: u64) {
    let mut out = vec![SILENCE; size];
    player.fill(&mut out, Some(ns(now_frame + latency)), || ns(now_frame));
}

#[test]
fn cue_down_before_jump_and_cue_up_after_jump_use_their_own_clocks() {
    let (mut remote, mut player, mut log) = spy_card();
    for i in 0..20u64 {
        fill_block(&mut player, i * 240, BLOCK, CARD_LATENCY);
    }
    // Jump forward by 50 ms (2400 frames) and confirm on 4 blocks.
    let jump = 7200u64;
    for i in 0..4u64 {
        fill_block(&mut player, jump + i * 240, BLOCK, CARD_LATENCY);
    }
    // CueDown was made before the jump (frame 4500), CueUp was made after the jump (frame 8160).
    let before_jump = 4500u64;
    let after_jump = jump + 960;
    remote.press(Press::CueDown, ns(before_jump));
    remote.press(Press::CueUp, ns(after_jump));
    fill_block(&mut player, after_jump, BLOCK, CARD_LATENCY);

    let down = log.pop().expect("CueDown recorded");
    let up = log.pop().expect("CueUp recorded");
    assert_eq!(down.kind, Kind::CueDown);
    assert_eq!(up.kind, Kind::CueUp);
    // Old clock: frame 4500 had output frame 4500 - 240 = 4260 leaving the speaker.
    assert_eq!(down.heard, 4260);
    // New clock: output frame 5760 leaves at `after_jump + 240`, so `after_jump` hears 5760 - 240 = 5520.
    assert_eq!(up.heard, 5520);
    assert_eq!(up.at, 5520 + CARD_LATENCY + BLOCK as u64 + ONE_MS);
    assert_eq!(remote.report(ns(after_jump)).late_presses, 1);
}

#[test]
fn ten_presses_during_clock_recovery_stay_ordered_and_bounded() {
    let (mut remote, mut player, mut log) = spy_card();
    for i in 0..10u64 {
        fill_block(&mut player, i * 240, BLOCK, CARD_LATENCY);
    }
    let wake = 2400 + 30 * u64::from(RATE);
    // Send 10 presses spread across the 3 uncertain wake blocks.
    for k in 0..10u64 {
        let press = Press::Quantize(k % 2 == 0);
        remote.press(press, ns(wake + k * 60));
        if k == 2 {
            fill_block(&mut player, wake, BLOCK, CARD_LATENCY);
        } else if k == 5 {
            fill_block(&mut player, wake + 240, BLOCK, CARD_LATENCY);
        } else if k == 8 {
            fill_block(&mut player, wake + 480, BLOCK, CARD_LATENCY);
        }
    }
    // None of the 10 presses should have been stamped on the stale pre-sleep clock yet.
    assert!(log.is_empty());

    // 4th wake block confirms the clock and stamps all 10 presses in order.
    fill_block(&mut player, wake + 720, BLOCK, CARD_LATENCY);
    let delay = CARD_LATENCY + BLOCK as u64 + ONE_MS;
    let cur_on_confirm = 13 * 240u64;
    let mut prev_at = 0u64;
    for k in 0..10u64 {
        let rec = log.pop().expect("all 10 presses delivered");
        assert_eq!(rec.kind, Kind::Quantize(k % 2 == 0));
        assert!(rec.at >= prev_at, "order broken at {k}: {} < {prev_at}", rec.at);
        assert!(rec.at <= cur_on_confirm + delay, "press {k} jumped too far ahead: {}", rec.at);
        prev_at = rec.at;
    }
    assert!(log.is_empty());
}

#[test]
fn jump_backwards_maps_before_and_after_presses_without_blocking() {
    let (mut remote, mut player, mut log) = spy_card();
    let start = 10 * u64::from(RATE);
    for i in 0..10u64 {
        fill_block(&mut player, start + i * 240, BLOCK, CARD_LATENCY);
    }
    // Wall clock jumps backwards by 2 seconds (96,000 frames).
    let back = start - 2 * u64::from(RATE);
    // Press during the 1st uncertain block after the backward jump.
    remote.press(Press::CueDown, ns(back));
    for i in 0..4u64 {
        fill_block(&mut player, back + i * 240, BLOCK, CARD_LATENCY);
    }
    // Follow-up press after the jump confirmed, plus an older press from before the jump.
    let after = back + 960;
    remote.press(Press::CueUp, ns(after));
    fill_block(&mut player, after, BLOCK, CARD_LATENCY);

    let down = log.pop().expect("CueDown delivered after backward jump");
    let up = log.pop().expect("CueUp delivered after backward jump");
    assert_eq!(down.kind, Kind::CueDown);
    assert_eq!(up.kind, Kind::CueUp);
    assert!(down.at <= up.at);
    // `after` is block index 14 (frame 3360), so `heard` = 3360 - 240 = 3120.
    assert_eq!(up.heard, 3120);
    assert_eq!(up.at, 3120 + CARD_LATENCY + BLOCK as u64 + ONE_MS);
}

#[test]
fn two_delay_growths_in_a_row_with_a_press_between_use_delay_when_made() {
    let (mut remote, mut player, mut log) = spy_card();
    for i in 0..10u64 {
        fill_block(&mut player, i * 240, BLOCK, CARD_LATENCY);
    }
    // Growth 1: two 480-frame blocks -> delay becomes 240 + 480 + 48 = 768 at frame 2880.
    fill_block(&mut player, 2400, 480, CARD_LATENCY);
    fill_block(&mut player, 2880, 480, CARD_LATENCY);
    let delay_480 = CARD_LATENCY + 480 + ONE_MS;

    // Growth 2: two 720-frame blocks -> delay becomes 240 + 720 + 48 = 1008 at frame 4080.
    fill_block(&mut player, 3360, 720, CARD_LATENCY);
    fill_block(&mut player, 4080, 720, CARD_LATENCY);
    let delay_720 = CARD_LATENCY + 720 + ONE_MS;

    // Press 1 was made at frame 3000 (between growth 1 and growth 2), delivered only at frame 4800.
    remote.press(Press::Play, ns(3000));
    fill_block(&mut player, 4800, 720, CARD_LATENCY);
    // Press 2 is made at frame 5520 (after growth 2 and after Press 1 took effect).
    remote.press(Press::CueDown, ns(5520));
    fill_block(&mut player, 5520, 720, CARD_LATENCY);

    let first = log.pop().expect("first press");
    let second = log.pop().expect("second press");
    assert_eq!(first.at - first.heard, delay_480);
    assert_eq!(second.at - second.heard, delay_720);
}

#[test]
fn future_press_is_clamped_to_now_and_never_blocks_following_press() {
    let mut deck = Engine::new(RATE);
    let load = Loaded { track: Track::from_frames(RATE, &vec![[0.5; 2]; 48_000]), beats: Default::default() };
    deck.press(Stamped { press: Press::Load(load), heard: 0, at: 0 }).expect("load");
    deck.press(Stamped { press: Press::Play, heard: 0, at: 0 }).expect("play");
    let (mut remote, mut player) = connect(deck, RATE);

    for i in 0..10u64 {
        fill_block(&mut player, i * 240, BLOCK, CARD_LATENCY);
    }
    // Press with a timestamp 10 minutes in the future.
    remote.press(Press::Quantize(true), ns(2400 + 600 * u64::from(RATE)));
    fill_block(&mut player, 2400, BLOCK, CARD_LATENCY);

    // Pause right after must not be blocked behind the 10-minute future press.
    remote.press(Press::Play, ns(2640));
    for i in 1..6u64 {
        fill_block(&mut player, 2400 + i * 240, BLOCK, CARD_LATENCY);
    }
    let status = remote.report(ns(3600)).status;
    assert!(status.quantize);
    assert_eq!(status.state, State::Paused);
    assert_eq!(status.position, (2640 - CARD_LATENCY - 96) as f64);
}

fn fill_timed<D: Deck>(player: &mut Player<D>, out: &mut [Frame], start: Nanos, leaves: Option<Nanos>, took: Nanos) {
    let calls = std::cell::Cell::new(0u32);
    player.fill(out, leaves, || {
        let n = calls.get();
        calls.set(n + 1);
        if n == 0 { start } else { start.saturating_add(took) }
    });
}

#[test]
fn one_hole_counts_once_when_slow_or_late_block_causes_a_skip() {
    let block_ns = 5_000_000u64;
    let mut out = [SILENCE; BLOCK];

    // 1. Slow block (7 ms on a 5 ms block, also finishes after leaves) causes a 1-block skip -> still 1!
    let (mut remote, mut player, _) = spy_card();
    for i in 0..30u64 {
        let skipped = u64::from(i > 10);
        let asked = (i + skipped) * block_ns;
        let took = if i == 10 { 7_000_000 } else { 200_000 };
        fill_timed(&mut player, &mut out, asked, Some(asked + block_ns), took);
    }
    assert_eq!(remote.report(31 * block_ns).late_blocks, 1);

    // 2. Thread wakes 4.8 ms late (ready 0.3 ms after leaves) and causes a 1-block skip -> still 1!
    let (mut remote, mut player, _) = spy_card();
    for i in 0..30u64 {
        let skipped = u64::from(i > 10);
        let asked = (i + skipped) * block_ns;
        let wake_late = if i == 10 { 4_800_000 } else { 0 };
        fill_timed(&mut player, &mut out, asked + wake_late, Some(asked + block_ns), 500_000);
    }
    assert_eq!(remote.report(31 * block_ns).late_blocks, 1);

    // 3. Very slow block (17 ms) causes a 3-block (15 ms) skip -> total 3 (1 from slow block + 2 remaining skipped).
    let (mut remote, mut player, _) = spy_card();
    for i in 0..30u64 {
        let skipped = if i > 10 { 3 } else { 0 };
        let asked = (i + skipped) * block_ns;
        let took = if i == 10 { 17_000_000 } else { 200_000 };
        fill_timed(&mut player, &mut out, asked, Some(asked + block_ns), took);
    }
    assert_eq!(remote.report(33 * block_ns).late_blocks, 3);

    // 4. Thread wakes 5.2 ms late (past its own trusted leave time) without a skip -> counted once!
    let (mut remote, mut player, _) = spy_card();
    for i in 0..20u64 {
        let asked = i * block_ns;
        let wake_late = if i == 10 { 5_200_000 } else { 0 };
        fill_timed(&mut player, &mut out, asked + wake_late, Some(asked + block_ns), 200_000);
    }
    assert_eq!(remote.report(20 * block_ns).late_blocks, 1);
}

#[test]
fn multi_block_skip_counts_blocks_and_sleep_over_two_seconds_counts_nothing() {
    let block_ns = 5_000_000u64;
    let mut out = [SILENCE; BLOCK];
    let (mut remote, mut player, _) = spy_card();
    let mut now = 1_000_000_000u64;

    for _ in 0..10 {
        fill_timed(&mut player, &mut out, now, Some(now + block_ns), 100_000);
        now += block_ns;
    }
    // 3-block skip (15 ms) -> +3.
    now += 3 * block_ns;
    for _ in 0..10 {
        fill_timed(&mut player, &mut out, now, Some(now + block_ns), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 3);

    // 2.1 s computer sleep (> 2 s) -> +0.
    now += 2_100_000_000;
    for _ in 0..10 {
        fill_timed(&mut player, &mut out, now, Some(now + block_ns), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 3);

    // 60 s computer sleep -> +0.
    now += 60_000_000_000;
    for _ in 0..10 {
        fill_timed(&mut player, &mut out, now, Some(now + block_ns), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 3);

    // 1.9 s stall (<= 2 s, 380 blocks of 5 ms) -> +380.
    now += 1_900_000_000;
    for _ in 0..10 {
        fill_timed(&mut player, &mut out, now, Some(now + block_ns), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 383);
}

#[test]
fn thirty_minutes_with_occasional_wrong_timestamps_has_zero_late_blocks() {
    let block_ns = 5_000_000u64;
    let blocks = 30 * 60 * 200u64; // 30 minutes of 5 ms blocks
    let mut out = [SILENCE; BLOCK];
    let (mut remote, mut player, _) = spy_card();
    let mut now = 10_000_000_000u64;

    for i in 0..blocks {
        let leaves = match i % 2000 {
            500 => now - 10_000,             // before now
            1000 => now + 600_000_000,       // > 0.5 s ahead
            1500..=1502 => now + 80_000_000, // 3 agreeing outliers
            _ => now + 10_000_000,
        };
        fill_timed(&mut player, &mut out, now, Some(leaves), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 0);
}

#[test]
fn thirty_minutes_with_drifting_clock_has_zero_late_blocks() {
    for factor in [1.0002_f64, 0.9998_f64] {
        let step_ns = 5_000_000.0 * factor;
        let blocks = 30 * 60 * 200u64;
        let mut out = [SILENCE; BLOCK];
        let (mut remote, mut player, _) = spy_card();
        let mut t = 1_000_000_000.0f64;

        for _ in 0..blocks {
            let now = t.round() as u64;
            fill_timed(&mut player, &mut out, now, Some(now + 10_000_000), 100_000);
            t += step_ns;
        }
        assert_eq!(remote.report(t.round() as u64).late_blocks, 0, "drift {factor}");
    }
}

#[test]
fn new_delay_after_headphone_change_has_zero_late_blocks() {
    let block_ns = 5_000_000u64;
    let blocks = 30 * 60 * 200u64;
    let mut out = [SILENCE; BLOCK];
    let (mut remote, mut player, _) = spy_card();
    let mut now = 1_000_000_000u64;

    for i in 0..blocks {
        // Switch from 10 ms wired to 200 ms Bluetooth at minute 10 (without set_rate),
        // then switch again via set_rate at minute 20 back to 10 ms wired.
        if i == 20 * 60 * 200 {
            player.set_rate(RATE);
        }
        let delay = if (10 * 60 * 200..20 * 60 * 200).contains(&i) { 200_000_000 } else { 10_000_000 };
        fill_timed(&mut player, &mut out, now, Some(now + delay), 100_000);
        now += block_ns;
    }
    assert_eq!(remote.report(now).late_blocks, 0);
}

#[test]
fn first_block_without_time_and_changing_block_sizes_have_zero_late_blocks() {
    let sizes = [1usize, 64, 127, 240, 512, 1024, 2206];
    let mut buf = [SILENCE; 2206];
    let (mut remote, mut player, _) = spy_card();
    let total_frames = 30 * 60 * u64::from(RATE);
    let mut frame = 0u64;
    let mut idx = 0usize;

    while frame < total_frames {
        let size = sizes[idx % sizes.len()];
        let now = 1_000_000_000 + ns(frame);
        let leaves = if idx == 0 { None } else { Some(now + 20_000_000) };
        // Keep work shorter than the block duration (even for 1-frame blocks = 20.8 us).
        fill_timed(&mut player, &mut buf[..size], now, leaves, 5_000);
        frame += size as u64;
        idx += 1;
    }
    assert_eq!(remote.report(1_000_000_000 + ns(frame)).late_blocks, 0);
}

#[test]
fn thirty_minutes_on_bluetooth_has_zero_late_blocks() {
    let mut buf = [SILENCE; 512];
    let (mut remote, mut player, _) = spy_card();
    let real_ns = 1e9 / (f64::from(RATE) * 1.0003);
    let delay_ns = 200_000_000u64;
    let total_frames = 30 * 60 * u64::from(RATE);
    let mut frame = 0u64;
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;

    while frame < total_frames {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let size = 256 + (rng % 257) as usize;
        let jitter = (rng >> 16) % 40_001;
        let true_leaves = 1_000_000_000 + (frame as f64 * real_ns) as u64;
        let now = true_leaves - delay_ns;
        let leaves = true_leaves + jitter - 20_000;
        fill_timed(&mut player, &mut buf[..size], now, Some(leaves), 10_000);
        frame += size as u64;
    }
    assert_eq!(remote.report(1_000_000_000 + (frame as f64 * real_ns) as u64).late_blocks, 0);
}

/// Random evenings on a card that leaves blocks out, sometimes right after a block for which we woke up late, and on which
/// headphones with another delay come and go. The count must be exactly the number of blocks that were left out.
#[test]
fn random_evenings_count_exactly_the_blocks_that_were_left_out() {
    let mut rng = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % n
    };
    let mut out = [SILENCE; 1024];
    for evening in 0..300 {
        let (mut remote, mut player, _) = spy_card();
        let size = [64, 128, 256, 512, 1024][evening % 5];
        let length = ns(size as u64);
        let real_length = length as f64 * [0.9995, 1.0, 1.0005][evening % 3];
        let (mut asked, mut delay, mut left_out) = (5e9, 10_000_000, 0);
        let mut calm = 0;
        for i in 0..3000 {
            let mut wakes_late = below(length / 5);
            calm += 1;
            if calm > 8 && i < 2900 {
                match below(40) {
                    // The thread wakes up late. Its block is still ready in time, but the card can't ask for the next one.
                    0 => (wakes_late, calm) = (length * (30 + below(65)) / 100, 0),
                    1 => {
                        let blocks = 1 + below(5);
                        (asked, left_out, calm) = (asked + blocks as f64 * real_length, left_out + blocks, 0);
                    }
                    2 => (delay, calm) = (2_000_000 + below(200_000_000), 0),
                    _ => {}
                }
                // Right after a late wake-up, a hole is likely.
                if calm == 0 && wakes_late > length / 4 {
                    let now = asked as u64;
                    fill_timed(&mut player, &mut out[..size], now + wakes_late, Some(now + length + delay), 1000);
                    asked += 2.0 * real_length;
                    left_out += 1;
                    wakes_late = 0;
                }
            }
            let now = asked as u64;
            let wrong = below(60_000);
            fill_timed(&mut player, &mut out[..size], now + wakes_late, Some(now + length + delay + wrong), 1000);
            asked += real_length;
        }
        assert_eq!(remote.report(asked as u64).late_blocks, left_out, "evening {evening}, blocks of {size}");
    }
}

/// The Mac's clock stands still while it sleeps, so a sleep looks like a short gap. The program knows better and says so.
#[test]
fn a_sleep_that_looks_short_counts_nothing_after_restart_clock() {
    let (mut remote, mut player, _) = spy_card();
    let mut out = [SILENCE; BLOCK];
    let mut now = 1_000_000_000;
    for sleep in [0, 700_000_000, 1_900_000_000] {
        now += sleep;
        player.restart_clock();
        for _ in 0..50 {
            fill_timed(&mut player, &mut out, now, Some(now + 10_000_000), 100_000);
            now += 5_000_000;
        }
    }
    assert_eq!(remote.report(now).late_blocks, 0);
}

/// Keeps every length it is given.
#[derive(Default)]
struct LengthDeck {
    lengths: Vec<f64>,
    /// How many lengths were there when each block was made.
    before_block: Vec<usize>,
}

impl Deck for LengthDeck {
    fn press(&mut self, _stamp: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.before_block.push(self.lengths.len());
    }

    fn status(&self) -> Status {
        Status::default()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}

    fn set_loop_blend(&mut self, ms: f64) {
        self.lengths.push(ms);
    }
}

#[test]
fn the_length_of_the_blend_reaches_the_deck_before_the_next_block() {
    let (remote, mut player) = connect(LengthDeck::default(), RATE);
    let mut frame = 0;
    let mut block = |player: &mut Player<LengthDeck>| {
        fill_block(player, frame, BLOCK, CARD_LATENCY);
        frame += BLOCK as u64;
        (*player.deck.lengths.last().unwrap(), player.deck.lengths.len() == *player.deck.before_block.last().unwrap())
    };
    // Until the window sets it, the deck gets no number, which changes nothing.
    assert!(block(&mut player).0.is_nan());
    remote.set_loop_blend(10.0);
    assert_eq!(block(&mut player), (10.0, true));
    remote.set_loop_blend(20.0);
    remote.set_loop_blend(5.0);
    assert_eq!(block(&mut player), (5.0, true));
    assert_eq!(block(&mut player), (5.0, true));
    assert!(!player.deck.lengths.contains(&20.0));
}
