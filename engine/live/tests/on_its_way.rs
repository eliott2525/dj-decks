//! Rule 22a of `engine/SPEC.md`: a report says whether something that was pressed can still start the deck. With the real
//! deck, pretended cards and a pretended clock. Each track sounds only on the left or only on the right, so what is heard
//! tells which one it is.
#![allow(clippy::disallowed_methods, clippy::disallowed_macros, clippy::disallowed_types)]

use deck_core::{Beats, Engine, Frame, Loaded, Press, SILENCE, State, Track};
use deck_live::{Nanos, Player, Remote, Report, Weight, connect};
use std::sync::Arc;

const MS: Nanos = 1_000_000;
const SECOND: Nanos = 1000 * MS;
const START: Nanos = 10 * SECOND;
const LOUD: f32 = 0.5;

/// What everybody asked before a report could say more.
fn looks_free(report: &Report) -> bool {
    let plays = |state| matches!(state, State::Playing | State::Previewing);
    !plays(report.status.state) && !plays(report.heard.state)
}

/// A card that asks for blocks when it wants to.
struct Card {
    player: Player<Engine>,
    rate: u32,
    /// When it asks for the next block.
    next: Nanos,
    /// The time from there until the block leaves the speaker.
    behind: Nanos,
    /// The sizes of the next blocks, the last one first. Without any, `usual`.
    blocks: Vec<usize>,
    usual: usize,
    /// Everything that it was given.
    out: Vec<Frame>,
}

impl Card {
    fn until(&mut self, now: Nanos) {
        while self.next <= now {
            let at = self.next;
            let len = self.blocks.pop().unwrap_or(self.usual);
            let from = self.out.len();
            self.out.resize(from + len, SILENCE);
            self.player.fill(&mut self.out[from..], Some(at + self.behind), || at);
            self.next += (len as f64 * 1e9 / f64::from(self.rate)).round() as Nanos;
        }
    }
}

fn card(rate: u32, usual: usize, blocks: &[usize]) -> (Remote, Card) {
    let (remote, player) = connect(Engine::new(rate), rate);
    let behind = (usual as f64 * 1e9 / f64::from(rate)) as Nanos;
    let blocks = blocks.iter().rev().copied().collect();
    (remote, Card { player, rate, next: START, behind, blocks, usual, out: Vec::new() })
}

/// A minute with a beat every half second. `side` 0 is the left one.
fn track(rate: u32, side: usize) -> Loaded {
    let mut piece = [0.0; 2];
    piece[side % 2] = LOUD;
    let track = Track::repeating(rate, &[piece; deck_core::CHUNK], 60 * rate as usize / deck_core::CHUNK);
    Loaded { track, beats: Arc::new(Beats::new((0..120).map(|beat| f64::from(beat * rate / 2)))) }
}

/// The cards of the tests by hand: the usual size of a block, those before it, and when the first one comes.
const CARDS: [(&str, usize, &[usize], Nanos); 5] = [
    ("steady", 256, &[], 0),
    ("big blocks", 2048, &[], 0),
    // The one that found it: a card that first asks for a lot, and then for little.
    ("one long block", 128, &[5000, 128, 128, 128], 0),
    ("grows", 256, &[256, 256, 256, 4096, 4096, 256, 4096], 0),
    ("late", 256, &[], 400 * MS),
];

/// Play, and then a new track at each moment that says that the deck is free.
#[test]
fn a_deck_with_a_play_on_its_way_is_never_free() {
    let mut fooled = 0;
    for (name, usual, blocks, late) in CARDS {
        for wait in (0..600).step_by(3) {
            let (mut remote, mut card) = card(48_000, usual, blocks);
            card.next += late;
            remote.press(Press::Load(track(48_000, 0)), START);
            // The deck knows of the track, or not even that.
            let play = START + if wait % 2 == 0 { 2 * MS } else { 300 * MS };
            card.until(play);
            assert!(remote.report(play).is_free(), "{name}: a new track plays nothing");
            remote.press(Press::Play, play);
            let now = play + wait * MS;
            card.until(now);
            let report = remote.report(now);
            assert!(!report.is_free(), "{name}: free {wait} ms after Play: {report:?}");
            // What the states alone say is wrong in the first moments, and then the old track would be heard.
            let from = card.out.len();
            if looks_free(&report) {
                remote.press(Press::Load(track(48_000, 1)), now);
                card.until(now + 2 * SECOND);
                fooled += usize::from(card.out[from..].iter().any(|frame| frame[0] != 0.0));
            }
            // It isn't busy for ever: it plays, and all is done.
            card.until(play + 3 * SECOND);
            let report = remote.report(play + 3 * SECOND);
            assert_eq!((report.done, report.starts), (remote.pressed(), false), "{name} {wait}");
        }
    }
    // So this test would see it.
    assert!(fooled > 50, "{fooled}");
}

/// The same for Cue, and for a start that is taken back before it was heard.
#[test]
fn a_cue_counts_too_and_a_start_that_was_taken_back_is_over() {
    for (name, usual, blocks, late) in CARDS {
        let (mut remote, mut card) = card(44_100, usual, blocks);
        card.next += late;
        remote.press(Press::Load(track(44_100, 0)), START);
        for (step, presses) in [[Press::CueDown, Press::CueUp], [Press::Play, Press::Play]].into_iter().enumerate() {
            let at = START + (1 + step as Nanos) * SECOND;
            card.until(at);
            assert!(remote.report(at).is_free(), "{name}");
            for press in presses {
                remote.press(press, at);
                assert!(!remote.report(at).is_free(), "{name}");
            }
            // As soon as it is free, nothing more is heard.
            let mut now = at;
            while !remote.report(now).is_free() {
                now += MS;
                assert!(now < at + SECOND, "{name}: it is never free again");
                card.until(now);
            }
            let from = card.out.len();
            card.until(at + SECOND);
            assert!(card.out[from..].iter().all(|frame| *frame == SILENCE), "{name}");
        }
    }
}

/// More presses than there is room for wait in the [`Remote`], in the queue and in the deck. Each one is counted once.
#[test]
fn a_play_behind_a_thousand_others_counts() {
    let (mut remote, mut card) = card(48_000, 256, &[]);
    remote.press(Press::Load(track(48_000, 0)), START);
    for press in 0..1000 {
        remote.press(Press::Quantize(press % 2 == 0), START);
    }
    remote.press(Press::Play, START);
    assert_eq!(remote.pressed(), 1002);
    let (mut now, mut before) = (START, 0);
    loop {
        card.until(now);
        let report = remote.report(now);
        assert!(report.done >= before && report.done <= 1002, "from {before} to {}", report.done);
        assert_eq!(report.starts, report.done < 1002);
        assert_eq!(report.status.state == State::Playing, report.done == 1002, "{report:?}");
        before = report.done;
        if report.done == 1002 {
            break;
        }
        now += 5 * MS;
        assert!(now < START + 5 * SECOND, "only {} are done", report.done);
    }
}

/// A load that finds no free place for the old track is refused, and what was pressed behind it waits (rule 23).
#[test]
fn a_refused_press_and_those_behind_it_still_wait() {
    let (mut remote, mut card) = card(48_000, 256, &[]);
    for side in 0..200 {
        remote.press(Press::Load(track(48_000, side)), START);
    }
    remote.press(Press::Play, START);
    // Nobody takes the old tracks back, so the deck is stuck after some of them.
    card.until(START + SECOND);
    // The first look finds them, and frees them. Until the next block, nothing has changed.
    let report = remote.report(START + SECOND);
    assert!(report.starts && report.done < 200 && report.status.state == State::Paused, "{report:?}");
    assert_eq!(report.done, report.status.track, "only loads were done");
    assert!(!report.is_free());
    let mut now = START + SECOND;
    while remote.report(now).starts {
        now += 5 * MS;
        card.until(now);
        assert!(now < START + 3 * SECOND);
    }
    let report = remote.report(now);
    assert_eq!((report.done, report.status.track, report.status.state), (201, 200, State::Playing));
}

/// Another card: what the deck held is done at once (rule 26), and what was still in the queue isn't. A clock that starts
/// again does nothing to either.
#[test]
fn another_card_and_a_clock_that_starts_again() {
    for restarts in [false, true] {
        let (mut remote, mut card) = card(48_000, 256, &[5000]);
        remote.press(Press::Load(track(48_000, 0)), START);
        card.until(START + SECOND);
        let now = START + SECOND;
        remote.press(Press::Play, now);
        // One block, so the deck has the press, and its frame hasn't come.
        card.until(card.next);
        remote.press(Press::Play, now + MS);
        assert_eq!((remote.report(now).done, remote.report(now).starts), (1, true));
        if restarts {
            card.player.restart_clock();
        } else {
            card.player.set_rate(44_100);
            card.rate = 44_100;
        }
        let report = remote.report(now);
        assert_eq!((report.done, report.starts), (if restarts { 1 } else { 2 }, true), "{restarts}");
        assert_eq!(report.status.state == State::Playing, !restarts);
        card.until(now + SECOND);
        let report = remote.report(now + SECOND);
        assert_eq!((report.done, report.starts, report.status.state), (3, false, State::Paused));
    }
}

/// While a disc turns after a push, a Cue that is late waits one frame more, for the release before it (rule 70a).
#[test]
fn a_press_that_waits_for_the_disc_isnt_done() {
    let (mut remote, mut card) = card(48_000, 256, &[]);
    remote.press(Press::Load(track(48_000, 0)), START);
    let mut now = START + SECOND;
    remote.press(Press::Play, now);
    now += 5 * SECOND;
    card.until(now);
    for step in 0..10 {
        remote.hand(1, f64::from(step) * -0.05, true, now + Nanos::from(step as u32) * 8 * MS);
    }
    now += 80 * MS;
    card.until(now);
    remote.push(1, -0.5, -6.0, now, Weight::Heavy, now);
    now += 200 * MS;
    card.until(now);
    assert!(remote.report(now).status.hand, "it turns");
    // So late that its frame was made long ago.
    remote.press(Press::CueDown, now - 200 * MS);
    let mut state = State::Playing;
    while remote.report(now).starts {
        state = remote.report(now).status.state;
        assert_eq!(state, State::Playing);
        now += MS;
        card.until(now);
    }
    assert_eq!((state, remote.report(now).status.state), (State::Playing, State::Paused));
}

/// Two threads: a report never says that a press is done beside a state from before it.
#[test]
fn a_report_never_goes_ahead_of_the_deck() {
    let (mut remote, player) = connect(Engine::new(48_000), 48_000);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stop.clone();
    let sound = std::thread::spawn(move || {
        let (mut player, mut out, mut now) = (player, [SILENCE; 32], START);
        while !stopped.load(std::sync::atomic::Ordering::Relaxed) {
            player.fill(&mut out, Some(now + MS), || now);
            now += 666_667;
        }
    });
    remote.press(Press::Load(track(48_000, 0)), START);
    while remote.report(START).done == 0 {
        std::hint::spin_loop();
    }
    for round in 0..3000_u64 {
        // The switch says how many of these were done.
        remote.press(Press::Quantize(round % 2 == 0), 0);
        loop {
            let report = remote.report(START);
            if report.done == remote.pressed() {
                assert_eq!((report.status.quantize, report.status.track), (round % 2 == 0, 1));
                break;
            }
            assert_eq!(report.done, remote.pressed() - 1);
            assert_eq!(report.status.quantize, round % 2 == 1, "the state is newer than the count");
            std::hint::spin_loop();
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    sound.join().unwrap();
}

struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.throw() % n
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// What one script found out.
#[derive(Default)]
struct Counts {
    /// Loads on a deck that said it was free, and how many of them were made while the states alone said so too early.
    loads: u64,
    fooled: u64,
}

/// Random hands on a random card. While the deck says that it is free, nothing begins to sound until somebody starts it.
fn script(seed: u64) -> Counts {
    let mut dice = Dice(seed);
    let rate = dice.one(&[44_100, 48_000, 96_000]);
    let (mut remote, mut card) = card(rate, dice.one(&[32, 64, 256, 441, 1024]), &[]);
    card.next += dice.one(&[0, 0, 300, 2000]) * MS;
    let (mut now, mut side, mut counts) = (START, 0, Counts::default());
    // Since when the deck is free, in frames of the output. `None`: somebody started it, or a hand moves it.
    let mut free: Option<usize> = None;
    let (mut looked, mut touch, mut hand_until) = (0, 0_u64, 0);
    remote.press(Press::Load(track(rate, 0)), now);
    for step in 0..400 {
        now += dice.one(&[0, 1, 1, 2, 3, 5, 10, 20, 50, 200]) * MS + dice.below(MS);
        card.until(now);
        // What came since the last look. The last fall takes 10 ms, and in its first 2 ms a start can still rise.
        let short = (card.rate / 80) as usize;
        for at in looked..card.out.len() {
            let Some(since) = free else { break };
            let loud = |at: usize| card.out[at][0].abs().max(card.out[at][1].abs());
            let rises = at > since + short / 5 && at > 0 && loud(at) > loud(at - 1) + 1e-3;
            assert!(!rises && (at < since + short || loud(at) == 0.0), "seed {seed}, step {step}: frame {at} sounds");
        }
        looked = card.out.len();
        let report = remote.report(now);
        assert!(report.done <= remote.pressed());
        assert!(!(report.is_free() && report.starts));
        if report.is_free() && now > hand_until {
            free = free.or(Some(looked));
        }
        match dice.below(20) {
            0..=3 => {
                if report.is_free() {
                    counts.loads += 1;
                } else if looks_free(&report) {
                    counts.fooled += 1;
                }
                // Over a deck that plays only sometimes: the screen asks first.
                if report.is_free() || dice.below(4) == 0 {
                    side += 1;
                    remote.press(Press::Load(track(rate, side)), now);
                }
            }
            4..=8 => {
                free = None;
                remote.press(Press::Play, now - dice.below(3 * MS));
            }
            9 | 10 => {
                free = None;
                remote.press(Press::CueDown, now);
            }
            11 | 12 => remote.press(Press::CueUp, now),
            13 => {
                let press = [
                    Press::LoopBeats(1.0),
                    Press::LoopExit,
                    Press::Jump(4.0),
                    Press::Jump(-1.0),
                    Press::Tempo(0.08),
                    Press::Tempo(0.0),
                    Press::Slip(true),
                    Press::Slip(false),
                    Press::LoopIn,
                    Press::LoopOut,
                    Press::Quantize(true),
                ];
                remote.press(press[dice.below(press.len() as u64) as usize].clone(), now);
            }
            14 => {
                // A pull, and sometimes a push that goes on for some seconds.
                (free, touch) = (None, touch + 1);
                let speed = dice.one(&[-8.0, -2.0, 0.0, 3.0, 9.0]);
                for ms in [0, 8, 16, 24] {
                    remote.hand(touch, speed * ms as f64 / 1000.0, true, now + ms * MS);
                }
                now += 24 * MS;
                remote.push(touch, speed * 0.024, speed, now, dice.one(&[Weight::Off, Weight::Light]), now);
                hand_until = now + 3 * SECOND;
            }
            15 => card.usual = dice.one(&[32, 64, 256, 441, 1024, 4096]),
            16 => card.blocks.extend([dice.one(&[64, 5000, 5000, 9000]); 1]),
            17 if dice.below(3) == 0 => {
                // The card asks for nothing for a while, or the computer sleeps.
                let hole = dice.one(&[10, 20, 20, 50, 50, 100, 100, 300, 5000]) * MS;
                card.next += hole;
                if dice.below(2) == 0 {
                    card.player.restart_clock();
                }
            }
            18 if dice.below(4) == 0 => {
                card.rate = dice.one(&[44_100, 48_000, 96_000]);
                card.player.set_rate(card.rate);
                // What the old card still held is gone, and a start that was on its way begins at once.
                free = free.map(|_| looked);
            }
            _ => {}
        }
    }
    // At the end, all is done.
    now = now.max(card.next) + 3 * SECOND;
    remote.press(Press::CueUp, now);
    for _ in 0..200 {
        now += 10 * MS;
        card.until(now);
        let _ = remote.report(now);
    }
    let report = remote.report(now);
    assert_eq!((report.done, report.starts), (remote.pressed(), false), "seed {seed}");
    counts
}

/// `DECK_SCRIPTS=2000` plays that many, and `DECK_SEED=7` begins with that one.
#[test]
fn random_hands_never_hear_a_track_that_was_free() {
    let number = |name: &str, usual: u64| std::env::var(name).ok().map_or(usual, |n| n.parse().expect("a number"));
    let (scripts, first) = (number("DECK_SCRIPTS", 12), number("DECK_SEED", 0));
    let mut all = Counts::default();
    for seed in first..first + scripts {
        let counts = script(seed);
        all.loads += counts.loads;
        all.fooled += counts.fooled;
    }
    println!("{scripts} scripts: {} loads on a free deck, {} moments that only looked free", all.loads, all.fooled);
    assert!(all.loads > scripts, "{}", all.loads);
}
