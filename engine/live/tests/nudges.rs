//! The way in for the edge of the wheel (rules 2, 84 and 85), and what the window is told about loop sizes and slip.
//! A pretend deck, and a clock that the tests move.

use deck_core::{Deck, Frame, HAND_ROOM, Hand, Loaded, Loop, Nudge, Press, SILENCE, Stamped, State, Status};
use deck_live::{Nanos, Player, Remote, connect};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

const RATE: u32 = 48_000;
const MS: u64 = 1_000_000;
/// 5 ms.
const BLOCK: u64 = 240;
/// The card's 10 ms, one block and 1 ms.
const DELAY: u64 = 480 + BLOCK + 48;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Got {
    Press { at: u64 },
    Hand { at: u64 },
    Nudge { at: u64, gone: f64 },
}

/// Tells the test all it gets. It takes `room` nudges in each block and refuses the others.
struct Pretend {
    got: Sender<Got>,
    room: Arc<AtomicUsize>,
    taken: usize,
    frame: u64,
    status_at: fn(u64) -> Status,
}

impl Deck for Pretend {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        self.got.send(Got::Press { at: stamped.at }).unwrap();
        Ok(())
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        self.got.send(Got::Hand { at: hand.at }).unwrap();
        Ok(())
    }

    fn nudge(&mut self, nudge: Nudge) -> Result<(), Nudge> {
        if self.taken >= self.room.load(Ordering::Relaxed) {
            return Err(nudge);
        }
        self.taken += 1;
        self.got.send(Got::Nudge { at: nudge.at, gone: nudge.gone }).unwrap();
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.taken = 0;
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, ..(self.status_at)(self.frame) }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

struct Desk {
    window: Remote,
    card: Player<Pretend>,
    got: Receiver<Got>,
    room: Arc<AtomicUsize>,
    now: Nanos,
    /// The delay of the card, in ms.
    card_ms: u64,
}

impl Desk {
    /// A desk whose clock has run for 10 blocks.
    fn new(status_at: fn(u64) -> Status) -> Desk {
        let (tx, got) = channel();
        let room = Arc::new(AtomicUsize::new(usize::MAX));
        let deck = Pretend { got: tx, room: Arc::clone(&room), taken: 0, frame: 0, status_at };
        let (window, card) = connect(deck, RATE);
        let mut desk = Desk { window, card, got, room, now: 1000 * MS, card_ms: 10 };
        desk.play(10);
        desk
    }

    fn play(&mut self, blocks: u64) {
        for _ in 0..blocks {
            let now = self.now;
            self.card.fill(&mut [SILENCE; BLOCK as usize], Some(now + self.card_ms * MS), || now);
            self.now += 5 * MS;
        }
    }

    fn got(&self) -> Vec<Got> {
        self.got.try_iter().collect()
    }

    fn delay(&mut self) -> u64 {
        (self.window.report(self.now).delay * f64::from(RATE)).round() as u64
    }
}

fn playing(frame: u64) -> Status {
    Status { state: State::Playing, track: 1, position: frame as f64, speed: 1.0, ..Status::default() }
}

#[test]
fn a_nudge_waits_exactly_as_long_as_a_press() {
    let mut desk = Desk::new(playing);
    // Three moments of one block, with a nudge, a hand and a press at each. Presses and hands reach the deck first.
    for ms in [1, 2, 4] {
        let when = desk.now - 5 * MS + ms * MS;
        desk.window.nudge(ms as f64, when);
        desk.window.hand(1, 0.0, true, when);
        desk.window.press(Press::Play, when);
    }
    desk.play(2);
    let expected = [1, 2, 4].map(|ms| {
        let at = 9 * BLOCK - 480 + ms * 48 + DELAY;
        [Got::Press { at }, Got::Hand { at }, Got::Nudge { at, gone: ms as f64 }]
    });
    assert_eq!(desk.got(), expected.concat());
    assert_eq!(desk.window.report(desk.now).late_hands, 0);
}

#[test]
fn the_delay_stays_while_the_edge_moves_and_changes_once_it_rests() {
    let mut desk = Desk::new(playing);
    assert_eq!(desk.delay(), DELAY);
    desk.card_ms = 25;
    // A slow turn: 40 ms between two reports, much longer than each of them waits.
    let start = desk.now;
    for i in 0..60 {
        desk.window.nudge(f64::from(i), desk.now);
        desk.play(8);
        assert_eq!(desk.delay(), DELAY, "report {i}");
    }
    let ats: Vec<u64> = desk
        .got()
        .into_iter()
        .map(|got| if let Got::Nudge { at, .. } = got { at } else { panic!("{got:?}") })
        .collect();
    assert_eq!(ats.len(), 60);
    assert!(desk.now - start > 2000 * MS, "the card was off for long enough");
    // 100 ms after the last report the turn is over.
    desk.play(20);
    assert_eq!(desk.delay(), DELAY + 720);
}

#[test]
fn a_full_queue_keeps_the_newest_total_and_all_of_them_arrive_in_order() {
    let mut desk = Desk::new(playing);
    desk.room.store(300, Ordering::Relaxed);
    let last = HAND_ROOM + 500;
    for i in 0..=last {
        desk.window.nudge(i as f64, desk.now);
    }
    // A press and a hand don't wait behind them.
    desk.window.press(Press::Play, desk.now);
    desk.window.hand(1, 0.0, true, desk.now);
    desk.play(1);
    let first = desk.got();
    assert_eq!(first.len(), 302);
    assert!(matches!(first[..2], [Got::Press { .. }, Got::Hand { .. }]));

    for _ in 0..6 {
        let _ = desk.window.report(desk.now);
        desk.play(1);
    }
    let gone: Vec<f64> = first
        .into_iter()
        .chain(desk.got())
        .filter_map(|got| if let Got::Nudge { gone, .. } = got { Some(gone) } else { None })
        .collect();
    let expected: Vec<f64> = (0..HAND_ROOM).chain([last]).map(|i| i as f64).collect();
    assert_eq!(gone, expected);
}

#[test]
fn a_refused_nudge_keeps_its_frame_and_a_new_card_gives_it_another() {
    let mut desk = Desk::new(playing);
    desk.room.store(0, Ordering::Relaxed);
    desk.window.nudge(1.0, desk.now);
    let at = 10 * BLOCK - 480 + DELAY;
    desk.play(4);
    desk.room.store(1, Ordering::Relaxed);
    desk.play(1);
    assert_eq!(desk.got(), [Got::Nudge { at, gone: 1.0 }]);
    // It came after its frame, so it counts with the late reports of the hand.
    let report = desk.window.report(desk.now);
    assert_eq!((report.late_hands, report.late_presses), (1, 0));

    desk.room.store(0, Ordering::Relaxed);
    desk.window.nudge(2.0, desk.now);
    desk.play(1);
    desk.card.set_rate(RATE);
    desk.room.store(1, Ordering::Relaxed);
    desk.play(1);
    let [Got::Nudge { at, gone: 2.0 }] = desk.got()[..] else { panic!("one nudge") };
    assert!(at >= 16 * BLOCK, "{at}");
}

#[test]
fn a_nudge_that_is_no_number_is_refused_at_the_door() {
    let mut desk = Desk::new(playing);
    for _ in 0..=HAND_ROOM {
        desk.window.nudge(1.0, desk.now);
    }
    // It doesn't replace the last one that waits.
    desk.window.nudge(f64::NAN, desk.now);
    for _ in 0..3 {
        let _ = desk.window.report(desk.now);
        desk.play(1);
    }
    assert_eq!(desk.got().len(), HAND_ROOM + 1);
}

#[test]
fn the_window_is_told_about_the_loop_size_slip_and_the_ghost() {
    fn status(frame: u64) -> Status {
        let on = frame.is_multiple_of(2 * BLOCK);
        Status {
            looping: Some(Loop { start: 100, length: 0.5 }),
            loop_beats: on.then_some(0.03125),
            slip: on,
            ghost: (!on).then_some(0.0),
            ..playing(frame)
        }
    }
    let mut desk = Desk::new(status);
    for _ in 0..4 {
        desk.play(1);
        let told = desk.window.report(desk.now).status;
        assert_eq!(told, Status { frame: told.frame, ..status(told.frame) });
    }
}

#[test]
fn a_beat_jump_never_shows_a_place_halfway() {
    fn status(frame: u64) -> Status {
        // Two seconds forwards inside one block.
        let jumped = if frame > 20 * BLOCK { 96_000.0 } else { 0.0 };
        Status { position: frame as f64 + jumped, ..playing(frame) }
    }
    let mut desk = Desk::new(status);
    let start = desk.now;
    desk.play(30);
    for step in 0..600 {
        let position = desk.window.report(start + step * MS / 4).heard.position;
        assert!(!(4900.0..=100_000.0).contains(&position), "{position}");
    }
}
