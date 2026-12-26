//! Runs a deck in real time: the window on one side, the sound card on the other.
//!
//! It turns the moment of a press into output frames, hands the presses over without ever waiting, tells the window what
//! the owner is hearing now, and counts what came too late. It knows no window and no sound card: a test can be both.
//!
//! The [`Player`] follows the rules for the code that makes sound in `engine/SPEC.md`: no memory reserved or freed, no
//! lock, no system call, no panic. The clock it is given is the only exception.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod average;
mod clock;
mod delay;
mod disc;
mod done;
mod holes;
mod moments;
mod shared;
#[cfg(test)]
mod tests;
mod turning;

pub use crate::disc::{PUSH, PUSH_MAX, Weight};

use crate::clock::ClockModel;
use crate::delay::DelayTracker;
use crate::done::Done;
use crate::holes::Holes;
use crate::moments::Moments;
use crate::shared::{BlockEntry, HISTORY_RING_CAP, HistoryRing, LatestData, LatestSlot, WheelSlot};
use crate::turning::{DiscDriver, Ends, Kind, Push, Size};
use deck_core::{
    Deck, Frame, HAND_ROOM, HEARD_MAX, Hand, Loaded, Nudge, Old, Press, Stamped, State, Status, Track, Wheel, frames_in,
};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Weak};

/// Capacity of the press queue from window to audio thread.
const PRESS_QUEUE_CAP: usize = 256;

/// Capacity of the hand-report queue from window to audio thread (rule 55).
const HAND_QUEUE_CAP: usize = HAND_ROOM;

/// Capacity of the queue for the edge of the wheel, from window to audio thread (rule 84).
const NUDGE_QUEUE_CAP: usize = HAND_ROOM;

/// The edge still moves as long as its last report is less than this old. Between two reports of one turn there can be a
/// moment in which none waits, and the delay must not change there either.
const EDGE_RESTS_NS: u64 = 100_000_000;

/// Capacity of the queue that returns old tracks from audio thread to window for freeing.
const RETURN_QUEUE_CAP: usize = 64;

/// Capacity of the late-block event ring from audio thread to window.
const LATE_EVENT_CAP: usize = 512;

/// Why a block, or a group of skipped blocks, was counted as late.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateKind {
    /// Making the block took at least as long as the block lasts.
    TookTooLong,
    /// The block was ready after the moment it had to leave the speaker.
    ReadyTooLate,
    /// The sound card jumped ahead because nothing was ready.
    LeftOut,
}

/// One late-block event recorded inside [`Player::fill`], for logging outside the callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LateEvent {
    /// Moment on the computer's clock. For [`LateKind::LeftOut`], when the first block after the hole woke up.
    pub when: Nanos,
    /// How many late blocks this event added to [`Report::late_blocks`].
    pub count: u64,
    /// What made it late.
    pub kind: LateKind,
    /// How long making the block took, in nanoseconds.
    pub took_ns: u64,
    /// Block size in frames.
    pub frames: u64,
}

/// How far back `Remote` keeps block history, in nanoseconds (covers cards with up to 0.5 s delay with margin).
const REMOTE_HISTORY_NS: u64 = 1_000_000_000;

/// A block is cut at most at this many moments, so its work stays small. More presses than that in one block only make the
/// screen less exact, until the next block.
const CUTS: usize = 8;

/// No track moves faster than this by playing, in track frames per second: 192 kHz at twice the normal speed. What goes
/// further inside one piece of a block has jumped without a press of its own at that frame.
const FASTEST: f64 = 400_000.0;

/// Upper bound on blocks kept in `Remote`'s local history (protects against pathological 1-frame blocks).
const MAX_REMOTE_HISTORY: usize = 65_536;

/// A moment on the computer's clock, in nanoseconds. Presses and the sound card use the same clock.
pub type Nanos = u64;

#[derive(Debug)]
struct TimedPress {
    press: Press,
    when: Nanos,
}

#[derive(Debug)]
struct HeldPress {
    press: Press,
    when: Nanos,
    /// Preserved `(at, heard, render_time_of_at)` while retrying after a deck refused the press. Cleared on `set_rate`.
    stamped: Option<(u64, u64, Nanos)>,
}

#[derive(Debug, Clone, Copy)]
struct TimedHand {
    touch: u64,
    gone: f64,
    on: bool,
    when: Nanos,
    kind: Kind,
}

#[derive(Debug, Clone, Copy)]
struct HeldHand {
    item: TimedHand,
    /// Preserved `(at, render_time_of_at)` while retrying after a deck refused the report. Cleared on `set_rate`.
    stamped: Option<(u64, Nanos)>,
}

#[derive(Debug, Clone, Copy)]
struct TimedNudge {
    gone: f64,
    when: Nanos,
}

/// What the audio thread knows about the edge of the wheel.
#[derive(Debug)]
struct Edge {
    rx: Consumer<TimedNudge>,
    /// A report that the deck had no room for, with its `at` and the time at which that frame is made. Without them after
    /// `set_rate`.
    held: Option<(TimedNudge, Option<(u64, Nanos)>)>,
    last_at: Option<u64>,
    /// The edge moves, or a report waits, until this frame and this time.
    until_frame: u64,
    until_time: Nanos,
}

impl Edge {
    fn new(rx: Consumer<TimedNudge>) -> Edge {
        Edge { rx, held: None, last_at: None, until_frame: 0, until_time: 0 }
    }

    fn rests(&self, cur: u64, when: Nanos) -> bool {
        self.held.is_none() && (self.last_at.is_none() || (self.until_frame < cur && self.until_time <= when))
    }

    /// The next report, if there is one: whether it has its `at` already, and its time.
    fn next(&self, hold: bool) -> Option<(bool, Nanos)> {
        match self.held {
            Some((nudge, stamp)) => (stamp.is_some() || !hold).then_some((stamp.is_some(), nudge.when)),
            None if hold => None,
            None => self.rx.peek().ok().map(|nudge| (false, nudge.when)),
        }
    }

    /// Another card or another clock: a report that waits gets a new `at`.
    fn restart(&mut self) {
        if let Some((_, stamp)) = &mut self.held {
            *stamp = None;
        }
        self.last_at = None;
    }
}

/// Puts a deck between the window and the sound card. The [`Remote`] stays with the window. The [`Player`] goes into the
/// sound card's callback. They talk through queues that never wait.
pub fn connect<D: Deck>(deck: D, rate: u32) -> (Remote, Player<D>) {
    let rate = rate.max(1);
    let initial_status = deck.status();
    let initial_latest = LatestData {
        status: initial_status,
        done: 0,
        late_blocks: 0,
        slowest: 0.0,
        late_presses: 0,
        late_hands: 0,
        delay: 0.0,
    };

    let (press_tx, press_rx) = RingBuffer::new(PRESS_QUEUE_CAP);
    let (hand_tx, hand_rx) = RingBuffer::new(HAND_QUEUE_CAP);
    let (nudge_tx, nudge_rx) = RingBuffer::new(NUDGE_QUEUE_CAP);
    let (returns_tx, returns_rx) = RingBuffer::new(RETURN_QUEUE_CAP);
    let (late_tx, late_rx) = RingBuffer::new(LATE_EVENT_CAP);
    let latest_slot = Arc::new(LatestSlot::new(initial_latest));
    let history_ring = Arc::new(HistoryRing::new());
    let wheel_slot = Arc::new(WheelSlot::new());
    // Not a number until the window sets it, so the deck keeps what it has.
    let loop_blend = Arc::new(AtomicU64::new(f64::NAN.to_bits()));

    let remote = Remote {
        press_tx,
        hand_tx,
        nudge_tx,
        returns_rx,
        late_rx,
        pending: VecDeque::new(),
        pending_hands: VecDeque::new(),
        pending_nudge: None,
        loaded: None,
        away: frees(),
        pressed: 0,
        last_start: 0,
        latest_slot: Arc::clone(&latest_slot),
        history_ring: Arc::clone(&history_ring),
        wheel_slot: Arc::clone(&wheel_slot),
        loop_blend: Arc::clone(&loop_blend),
        last_latest_seq: 0,
        last_history_id: 0,
        latest: initial_latest,
        history: VecDeque::new(),
    };

    let player = Player {
        deck,
        rate,
        press_rx,
        hand_rx,
        edge: Edge::new(nudge_rx),
        returns_tx,
        late_tx,
        latest_slot,
        history_ring,
        wheel_slot,
        last_wheel_seq: 0,
        loop_blend,
        clock_model: ClockModel::new(rate),
        delay_tracker: DelayTracker::new(rate),
        held: None,
        held_hand: None,
        held_return: None,
        min_frame: initial_status.frame,
        last_stamped_at: None,
        last_hand_at: None,
        last_change: None,
        waiting_until_frame: None,
        waiting_until_time: None,
        hand_waiting_until_frame: None,
        hand_waiting_until_time: None,
        active_hand_touch: None,
        active_hand_at: 0,
        last_hand_touch: 0,
        last_hand_on: false,
        moments: Moments::new(),
        done: Done::new(),
        disc: DiscDriver::new(rate),
        holes: Holes::new(rate),
        late_blocks: 0,
        last_block_late: false,
        slowest: 0.0,
        late_presses: 0,
        late_hands: 0,
    };

    (remote, player)
}

/// Starts the thread that frees the memory of the tracks. It ends when the [`Remote`] and all its tracks are gone. Without
/// it, whoever lets go of a track last frees it.
fn frees() -> Sender<Old> {
    let (away, old) = channel::<Old>();
    let _ = std::thread::Builder::new().name("deck-free".into()).spawn(move || old.into_iter().for_each(drop));
    away
}

/// The sound card's side: turns the times of presses into output frames, runs the deck and watches the clock.
#[derive(Debug)]
pub struct Player<D> {
    deck: D,
    rate: u32,
    press_rx: Consumer<TimedPress>,
    hand_rx: Consumer<TimedHand>,
    edge: Edge,
    returns_tx: Producer<Loaded>,
    late_tx: Producer<LateEvent>,
    latest_slot: Arc<LatestSlot>,
    history_ring: Arc<HistoryRing>,
    wheel_slot: Arc<WheelSlot>,
    last_wheel_seq: u64,
    /// The bits of an `f64`, in milliseconds.
    loop_blend: Arc<AtomicU64>,
    clock_model: ClockModel,
    delay_tracker: DelayTracker,
    held: Option<HeldPress>,
    held_hand: Option<HeldHand>,
    /// Safety slot so a track taken from the deck is never dropped inside `fill`.
    held_return: Option<Loaded>,
    min_frame: u64,
    last_stamped_at: Option<u64>,
    last_hand_at: Option<u64>,
    /// When a hand came down or let go the last time, and the frame at which that counts.
    last_change: Option<(Nanos, u64)>,
    waiting_until_frame: Option<u64>,
    waiting_until_time: Option<Nanos>,
    hand_waiting_until_frame: Option<u64>,
    hand_waiting_until_time: Option<Nanos>,
    /// Highest touch whose `on: true` report was accepted without a matching `on: false` release yet.
    active_hand_touch: Option<u64>,
    /// Output frame `at` of the newest accepted `on: true` report for `active_hand_touch`.
    active_hand_at: u64,
    /// Highest non-ignored touch number accepted by the deck so far.
    last_hand_touch: u64,
    /// Whether `last_hand_touch` is still held on (false after release or track change).
    last_hand_on: bool,
    moments: Moments,
    done: Done,
    /// The disc that goes on turning after a push (rule 70a).
    disc: DiscDriver,
    holes: Holes,
    late_blocks: u64,
    last_block_late: bool,
    slowest: f64,
    late_presses: u64,
    late_hands: u64,
}

/// The window's side.
#[derive(Debug)]
pub struct Remote {
    press_tx: Producer<TimedPress>,
    hand_tx: Producer<TimedHand>,
    nudge_tx: Producer<TimedNudge>,
    returns_rx: Consumer<Loaded>,
    late_rx: Consumer<LateEvent>,
    pending: VecDeque<TimedPress>,
    pending_hands: VecDeque<TimedHand>,
    /// The newest report of the edge that found no room. One is enough, because it holds the total.
    pending_nudge: Option<TimedNudge>,
    /// The last track that went to the deck, and its rate. It doesn't keep the track in memory.
    loaded: Option<(Weak<Track>, u32)>,
    /// To the thread that frees the memory of old tracks.
    away: Sender<Old>,
    /// How many presses were made, and the number of the last one that can start the deck.
    pressed: u64,
    last_start: u64,
    latest_slot: Arc<LatestSlot>,
    history_ring: Arc<HistoryRing>,
    wheel_slot: Arc<WheelSlot>,
    loop_blend: Arc<AtomicU64>,
    last_latest_seq: u64,
    last_history_id: u64,
    latest: LatestData,
    history: VecDeque<BlockEntry>,
}

/// What the window can show.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Report {
    /// What the deck said after the newest block.
    pub status: Status,
    /// What was leaving the speaker at the moment asked for. Behind `status` by the delay of the sound card.
    pub heard: Heard,
    /// How many presses `status` knows about: the deck has done all those up to this number of [`Remote::pressed`], and
    /// none after it. A press isn't done while it waits in the [`Remote`], in a queue, or in the deck for its frame.
    pub done: u64,
    /// A Play or a Cue isn't done yet, so the deck may still start, whatever `status` and `heard` say (rule 22a).
    pub starts: bool,
    /// Blocks that were late: it took longer to make the block than it lasts, it was ready after the moment it had to
    /// leave, or the card left it out because nothing was ready. Each hole counts once, also when two of these are true.
    /// A block that was left out counts a few blocks later, when the card's times show that it wasn't an error.
    /// A jump of more than 2 seconds is a sleep of the computer and counts nothing.
    pub late_blocks: u64,
    /// The slowest block so far, against the time it lasts. 1.0 is late.
    pub slowest: f64,
    /// Presses that arrived after the moment they should have taken effect.
    pub late_presses: u64,
    /// Reports of the hand and of the edge that arrived after the moment they should have taken effect, counted apart from
    /// `late_presses`.
    pub late_hands: u64,
    /// The time from a press to its effect in the speaker, in seconds, as it is now.
    pub delay: f64,
    /// The moment on the computer's clock that this report was asked for.
    pub now: Nanos,
}

impl Report {
    /// The track on the deck neither plays nor was asked to: another one can take its place, and nothing of this one is
    /// heard any more, except for the last fall of a stop (rule 5). A hand on the wheel can still move it.
    pub fn is_free(&self) -> bool {
        let plays = |state| matches!(state, State::Playing | State::Previewing);
        !self.starts && !plays(self.status.state) && !plays(self.heard.state)
    }
}

/// What the owner hears, for the screen only: the deck itself knows the exact place for each press. Exact while the track
/// runs straight or stands still, and at the output frame where a press or a release takes effect: a jump shows no place
/// between the two. In a piece of a block in which a loop wraps, a start rises, the track ends, the clock jumps, or a way
/// back had to wait for a blend, it can be off by that piece and the 2 ms of a start, because the deck says where it stands
/// once for each piece. When the two ends of a piece are not one straight line, it shows the end nearer in time. If the
/// window asks after a very long burst of tiny blocks that outran the history ring, it falls back to the newest block.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Heard {
    pub state: State,
    /// In track frames.
    pub position: f64,
    /// Which track it belongs to, as in [`Status::track`].
    pub track: u64,
}

impl<D: Deck> Player<D> {
    /// The sound card asks for the next `out.len()` frames.
    ///
    /// `clock` gives the time now. It is asked once at the beginning, and once at the end to know how long it took.
    /// `leaves` is when the card says the first of these frames will leave the speaker. Cards can be wrong about it:
    /// a time that is more than 10% of the block before away from what the blocks before it announced is not believed
    /// until 4 blocks in a row agree with each other, and until then the old one goes on. A time before now, or more than
    /// half a second ahead, never is. `None` when the card doesn't say. Then the sound is taken to leave one block after
    /// it was asked for.
    ///
    /// Blocks can have any size, and change size at any time.
    pub fn fill(&mut self, out: &mut [Frame], leaves: Option<Nanos>, clock: impl Fn() -> Nanos) {
        let start = clock();
        self.drain_returns();
        if let Some((seq, wheel)) = self.wheel_slot.load_if_newer(self.last_wheel_seq) {
            self.last_wheel_seq = seq;
            self.deck.set_wheel(wheel);
            self.disc.set_wheel(wheel);
        }
        self.deck.set_loop_blend(f64::from_bits(self.loop_blend.load(Ordering::Relaxed)));

        if out.is_empty() {
            if self.clock_model.is_initialized() {
                let status_before = self.deck.status();
                let cur = status_before.frame;
                let hold = self.clock_model.is_holding_presses();
                self.deliver_events(start, cur, hold, status_before.hand);
                self.deck.render(out);
                let status_after = self.deck.status();
                if status_after.track != status_before.track
                    && !status_after.hand
                    && self.active_hand_at <= status_after.frame
                {
                    self.clear_active_hand();
                }
                self.drain_returns();
                if self.can_adopt_delay_at(status_after.frame, start, status_after.hand) {
                    self.delay_tracker.adopt_target();
                }
            }
            let _end = clock();
            let status = self.deck.status();
            self.publish_latest(status);
            return;
        }

        let status_before = self.deck.status();
        let cur = status_before.frame;
        let len = out.len() as u64;
        let step = self.clock_model.update(start, leaves, cur, len);
        let seen = self.holes.block(start, leaves, len, self.last_block_late);

        self.delay_tracker.update(
            start,
            len,
            step.est_delay_ns,
            step.raw_delay_ns,
            step.trusted_reading,
            step.off_start_now,
        );

        self.deliver_events(start, cur, step.hold_presses, status_before.hand);
        let status_after = self.render_pieces(out, status_before, step.leaves_start, step.leaves_end);
        if status_after.track != status_before.track && !status_after.hand && self.active_hand_at < status_after.frame {
            self.clear_active_hand();
        }
        self.drain_returns();

        if self.can_adopt_delay_at(status_after.frame, start, status_after.hand) {
            self.delay_tracker.adopt_target();
        }

        let end = clock();
        let took_ns = end.saturating_sub(start);
        let block_dur_ns = len as f64 * 1e9 / f64::from(self.rate);
        let share = took_ns as f64 / block_dur_ns;
        if share > self.slowest {
            self.slowest = share;
        }
        let took_too_long = u128::from(took_ns) * u128::from(self.rate) >= u128::from(len) * 1_000_000_000;
        let ready_too_late = seen.leaves.is_some_and(|leaves| end > leaves);
        let block_late = took_too_long || ready_too_late;
        let added = u64::from(block_late).saturating_add(seen.left_out);
        self.late_blocks = self.late_blocks.saturating_add(added);
        self.last_block_late = block_late;

        if block_late {
            let kind = if took_too_long { LateKind::TookTooLong } else { LateKind::ReadyTooLate };
            let _ = self.late_tx.push(LateEvent { when: start, count: 1, kind, took_ns, frames: len });
        }
        if seen.left_out > 0 {
            let _ = self.late_tx.push(LateEvent {
                when: seen.hole_at.unwrap_or(start),
                count: seen.left_out,
                kind: LateKind::LeftOut,
                took_ns,
                frames: len,
            });
        }

        self.publish_latest(status_after);
    }

    /// Makes the block, and writes down for the screen where the deck was. The deck says where it stands only between two
    /// calls, and it can jump at the frame of a press. So the block is cut there: one piece up to the press, then the
    /// frame of the press alone, then the rest. The sound is the same, because it doesn't depend on the size of blocks.
    fn render_pieces(&mut self, out: &mut [Frame], before: Status, leaves_start: Nanos, leaves_end: Nanos) -> Status {
        let first = before.frame;
        let len = out.len() as u64;
        let end = first.saturating_add(len);
        let span = leaves_end.saturating_sub(leaves_start);
        let leaves = |frame: u64| {
            let part = u128::from(span) * u128::from(frame.saturating_sub(first)) / u128::from(len.max(1));
            leaves_start.saturating_add(u64::try_from(part).unwrap_or(span))
        };

        let mut rest = out;
        let mut from = first;
        let mut status = before;
        for _ in 0..CUTS {
            let Some(at) = self.moments.first_in(from, end) else {
                break;
            };
            if at > from {
                let (piece, after) = split(rest, at - from);
                rest = after;
                self.render_piece(piece, status, leaves(from), leaves(at));
            }
            let (one, after) = split(rest, 1);
            rest = after;
            self.disc.render(&mut self.deck, one);
            status = self.deck.status();
            // Both ends are the new place, so nothing before it is shown from this frame on.
            self.remember(status, status, leaves(at), leaves(at + 1));
            from = at + 1;
        }
        if !rest.is_empty() {
            status = self.render_piece(rest, status, leaves(from), leaves_end);
        }
        self.moments.forget_before(end);
        status
    }

    fn render_piece(&mut self, out: &mut [Frame], before: Status, leaves_start: Nanos, leaves_end: Nanos) -> Status {
        self.disc.render(&mut self.deck, out);
        let after = self.deck.status();
        self.remember(before, after, leaves_start, leaves_end);
        after
    }

    fn remember(&self, before: Status, after: Status, leaves_start: Nanos, leaves_end: Nanos) {
        let same_looping = before.looping == after.looping;
        // Under a hand there are no laps (rule 69), also in the piece in which the hand comes or goes.
        let no_hand = !before.hand && !after.hand;
        let span = leaves_end.saturating_sub(leaves_start);
        let furthest = before.position + span as f64 * FASTEST / 1e9 + 1.0;
        let straight = same_looping
            && before.track == after.track
            && before.state == after.state
            && matches!(before.state, State::Playing | State::Previewing)
            && (before.position..=furthest).contains(&after.position);
        self.history_ring.push(BlockEntry {
            leaves_start,
            leaves_end,
            start_state: before.state,
            start_pos: before.position,
            start_track: before.track,
            end_state: after.state,
            end_pos: after.position,
            end_track: after.track,
            looping: if same_looping && no_hand { before.looping } else { None },
            hand: before.hand && after.hand,
            straight,
        });
    }

    /// The sound card changed, or its rate. Never called during a block. Presses the deck still holds take effect
    /// at once. Presses that are still on their way carry a time and not a frame, so they get their frame with the new card.
    pub fn set_rate(&mut self, rate: u32) {
        let status_before = self.deck.status();
        self.rate = rate.max(1);
        self.disc.set_rate(&mut self.deck, self.rate);
        self.deck.set_rate(self.rate);
        self.done.all();
        self.moments = Moments::new();
        let status_after = self.deck.status();
        if status_after.track != status_before.track || !status_after.hand {
            self.clear_active_hand();
        }
        self.drain_returns();
        self.restart_clock();
    }

    /// The computer has slept, so the card's times from before and after don't belong together. The deck goes on from
    /// where it was, and the sleep doesn't count as late. Never called during a block.
    pub fn restart_clock(&mut self) {
        if let Some(held) = &mut self.held {
            held.stamped = None;
        }
        if let Some(held) = &mut self.held_hand {
            held.stamped = None;
        }
        self.edge.restart();
        let status = self.deck.status();
        self.min_frame = status.frame;
        self.last_stamped_at = None;
        self.last_hand_at = None;
        self.last_change = None;
        self.waiting_until_frame = None;
        self.waiting_until_time = None;
        self.hand_waiting_until_frame = None;
        self.hand_waiting_until_time = None;
        self.clock_model = ClockModel::new(self.rate);
        self.delay_tracker = DelayTracker::new(self.rate);
        self.holes = Holes::new(self.rate);
        self.last_block_late = false;
        self.publish_latest(status);
    }

    fn can_adopt_delay_at(&self, cur: u64, when: Nanos, deck_hand: bool) -> bool {
        self.held.is_none()
            && self.held_hand.is_none()
            && self.active_hand_touch.is_none()
            && !self.disc.is_busy()
            && !deck_hand
            && self.waiting_until_frame.is_none_or(|until| until < cur)
            && self.waiting_until_time.is_none_or(|until| when >= until)
            && self.hand_waiting_until_frame.is_none_or(|until| until < cur)
            && self.hand_waiting_until_time.is_none_or(|until| when >= until)
            && self.edge.rests(cur, when)
    }

    fn drain_returns(&mut self) {
        if let Some(loaded) = self.held_return.take()
            && let Err(PushError::Full(loaded)) = self.returns_tx.push(loaded)
        {
            self.held_return = Some(loaded);
            return;
        }
        for _ in 0..RETURN_QUEUE_CAP {
            if self.returns_tx.is_full() {
                break;
            }
            let Some(loaded) = self.deck.take_back() else {
                break;
            };
            if let Err(PushError::Full(loaded)) = self.returns_tx.push(loaded) {
                self.held_return = Some(loaded);
                break;
            }
        }
    }

    fn is_ignored_hand(&self, touch: u64, gone: f64) -> bool {
        gone.is_nan()
            || touch == 0
            || touch < self.last_hand_touch
            || (touch == self.last_hand_touch && !self.last_hand_on)
    }

    fn clear_active_hand(&mut self) {
        self.active_hand_touch = None;
        self.last_hand_on = false;
    }

    /// Stamps and delivers the queued presses, hand reports and nudges in the order of their timestamps. With the same
    /// timestamp, presses go first, then hands (rules 55 and 84). Ignored hand reports are dropped without affecting delay
    /// adoption.
    fn deliver_events(&mut self, now: Nanos, cur: u64, hold_presses: bool, deck_hand: bool) {
        // Presses, hands, nudges: a kind that the deck refused waits for the next block.
        let mut blocked = [false; 3];

        for _ in 0..(PRESS_QUEUE_CAP + HAND_QUEUE_CAP + NUDGE_QUEUE_CAP + 6) {
            let next_press = if let Some(held) = &self.held {
                (held.stamped.is_some() || !hold_presses).then_some((held.stamped.is_some(), held.when))
            } else if !hold_presses {
                self.press_rx.peek().ok().map(|item| (false, item.when))
            } else {
                None
            };

            let next_hand = if let Some(held) = &self.held_hand {
                (held.stamped.is_some() || !hold_presses).then_some((held.stamped.is_some(), held.item.when))
            } else if !hold_presses {
                self.hand_rx.peek().ok().map(|item| (false, item.when))
            } else {
                None
            };

            // What has its frame already goes before what still needs one.
            let first = [next_press, next_hand, self.edge.next(hold_presses)]
                .into_iter()
                .zip(blocked)
                .enumerate()
                .filter_map(|(kind, (next, blocked))| next.filter(|_| !blocked).map(|(done, when)| (!done, when, kind)))
                .min();
            let Some((_, _, kind)) = first else {
                break;
            };
            let accepted = match kind {
                0 => self.deliver_one_press(now, cur, deck_hand),
                1 => self.deliver_one_hand(now, cur, deck_hand),
                _ => self.deliver_one_nudge(now, cur, deck_hand),
            };
            if !accepted && let Some(blocked) = blocked.get_mut(kind) {
                *blocked = true;
            }
        }
    }

    fn deliver_one_nudge(&mut self, now: Nanos, cur: u64, deck_hand: bool) -> bool {
        let (nudge, stamp) = match self.edge.held.take() {
            Some(held) => held,
            None => match self.edge.rx.pop() {
                Ok(nudge) => (nudge, None),
                Err(_) => return false,
            },
        };
        let (at, render_time) =
            stamp.unwrap_or_else(|| self.stamp_report_when(nudge.when, now, cur, deck_hand, self.edge.last_at));
        if self.deck.nudge(Nudge { at, gone: nudge.gone }).is_err() {
            self.edge.held = Some((nudge, Some((at, render_time))));
            return false;
        }
        if at < cur {
            self.late_hands = self.late_hands.saturating_add(1);
        }
        self.edge.last_at = Some(at);
        self.edge.until_frame = at.max(cur);
        self.edge.until_time = render_time.max(nudge.when.min(now).saturating_add(EDGE_RESTS_NS));
        true
    }

    fn deliver_one_press(&mut self, now: Nanos, cur: u64, deck_hand: bool) -> bool {
        let (press, when, stamped) = match self.held.take() {
            Some(held) => (held.press, held.when, held.stamped),
            None => match self.press_rx.pop() {
                Ok(item) => (item.press, item.when, None),
                Err(_) => return false,
            },
        };
        let (at, heard, render_time) = stamped.unwrap_or_else(|| self.stamp_when(when, now, cur, deck_hand));
        let ends = Ends::of(&press);
        let takes_effect = self.disc.press_at(ends, at, cur);
        match self.deck.press(Stamped { press, at: takes_effect, heard }) {
            Ok(()) => {
                self.disc.pressed(ends, takes_effect, cur);
                self.done.took(takes_effect.max(cur));
                self.record_accepted(at, cur, render_time);
                self.moments.add(takes_effect.max(cur));
                true
            }
            Err(refused) => {
                self.held = Some(HeldPress { press: refused.press, when, stamped: Some((at, heard, render_time)) });
                false
            }
        }
    }

    fn deliver_one_hand(&mut self, now: Nanos, cur: u64, deck_hand: bool) -> bool {
        let HeldHand { item, stamped } = match self.held_hand.take() {
            Some(held) => held,
            None => match self.hand_rx.pop() {
                Ok(item) => HeldHand { item, stamped: None },
                Err(_) => return false,
            },
        };
        let stops = matches!(item.kind, Kind::Stop);
        let ignored = if stops { !self.disc.is_busy() } else { self.is_ignored_hand(item.touch, item.gone) };
        if ignored {
            return true;
        }
        let (at, render_time) = match stamped {
            Some(pair) => pair,
            None => self.stamp_report_when(item.when, now, cur, deck_hand, self.last_hand_at),
        };
        let hand = Hand { touch: item.touch, at, gone: item.gone, on: item.on };
        let accepted = if self.disc.is_busy() || matches!(item.kind, Kind::Push(_)) {
            self.disc.wait(hand, item.kind)
        } else {
            self.disc.hand(&mut self.deck, hand)
        };
        if !accepted {
            self.held_hand = Some(HeldHand { item, stamped: Some((at, render_time)) });
        } else if stops {
            self.last_hand_at = Some(at);
        } else {
            if !item.on || item.touch != self.last_hand_touch {
                self.last_change = Some((item.when, at.max(cur)));
            }
            self.record_hand_accepted(item.touch, item.on, at, cur, render_time);
        }
        accepted
    }

    fn stamp_when(&mut self, when: Nanos, now: Nanos, cur: u64, deck_hand: bool) -> (u64, u64, Nanos) {
        // A press already in the queue cannot legitimately come from the future.
        let effective_when = when.min(now);

        // Rule 2 & rule 55: adopt the delay in force at `effective_when` only when no press or hand is waiting/on.
        if self.can_adopt_delay_at(cur, effective_when, deck_hand) {
            let delay_then = self.delay_tracker.delay_at(effective_when);
            self.delay_tracker.set_active(delay_then);
        }

        let mapping = self.clock_model.map_when(effective_when, cur);
        let delay_frames = self.delay_tracker.active_delay_frames();
        let raw_at_f = mapping.raw_frame + delay_frames as f64;
        // A press can never land further ahead than the fixed delay from `cur`, plus any already-waiting press.
        let max_ahead = cur.saturating_add(delay_frames);

        let mut at = clamp_frame(raw_at_f, self.min_frame).min(max_ahead);
        if let Some(prev_at) = self.last_stamped_at
            && at < prev_at
        {
            at = prev_at;
        }
        // Rule 55: at the same frame the deck would do the press first, and under a hand it means something else.
        if let Some((_, frame)) = self.last_change.filter(|(then, frame)| when > *then && at.max(cur) <= *frame) {
            at = frame.saturating_add(1);
            // A hand that comes down after this press stays after it.
            self.last_hand_at = self.last_hand_at.max(Some(at));
        }

        let max_heard_gap = frames_in(HEARD_MAX * 1000.0, self.rate);
        let heard_raw = clamp_frame(mapping.raw_frame, self.min_frame);
        let heard = heard_raw.max(at.saturating_sub(max_heard_gap)).min(at);
        let render_time = mapping.render_time_of_frame(at);
        (at, heard, render_time)
    }

    /// The frame of a report of the hand or of the edge, and when that frame is made. Never before `last_at`, the frame of
    /// the report of the same kind before it.
    fn stamp_report_when(
        &mut self,
        when: Nanos,
        now: Nanos,
        cur: u64,
        deck_hand: bool,
        last_at: Option<u64>,
    ) -> (u64, Nanos) {
        let effective_when = when.min(now);

        // Rule 55: reports use the same fixed delay as presses, and it never changes while a hand is on or the edge moves.
        if self.can_adopt_delay_at(cur, effective_when, deck_hand) {
            let delay_then = self.delay_tracker.delay_at(effective_when);
            self.delay_tracker.set_active(delay_then);
        }

        let mapping = self.clock_model.map_when(effective_when, cur);
        let delay_frames = self.delay_tracker.active_delay_frames();
        let raw_at_f = mapping.raw_frame + delay_frames as f64;
        let max_ahead = cur.saturating_add(delay_frames);

        let mut at = clamp_frame(raw_at_f, self.min_frame).min(max_ahead);
        if let Some(prev_at) = last_at
            && at < prev_at
        {
            at = prev_at;
        }
        let render_time = mapping.render_time_of_frame(at);
        (at, render_time)
    }

    fn record_accepted(&mut self, at: u64, cur: u64, render_time: Nanos) {
        if at < cur {
            self.late_presses = self.late_presses.saturating_add(1);
        }
        self.last_stamped_at = Some(at);
        let effective = at.max(cur);
        self.waiting_until_frame = Some(self.waiting_until_frame.map_or(effective, |prev| prev.max(effective)));
        self.waiting_until_time = Some(self.waiting_until_time.map_or(render_time, |prev| prev.max(render_time)));
    }

    fn record_hand_accepted(&mut self, touch: u64, on: bool, at: u64, cur: u64, render_time: Nanos) {
        if at < cur {
            self.late_hands = self.late_hands.saturating_add(1);
        }
        self.last_hand_at = Some(at);
        let effective = at.max(cur);
        self.hand_waiting_until_frame =
            Some(self.hand_waiting_until_frame.map_or(effective, |prev| prev.max(effective)));
        self.hand_waiting_until_time =
            Some(self.hand_waiting_until_time.map_or(render_time, |prev| prev.max(render_time)));
        if !on || touch != self.last_hand_touch {
            self.moments.add(effective);
        }
        self.last_hand_touch = touch;
        self.last_hand_on = on;
        if on {
            self.active_hand_touch = Some(touch);
            self.active_hand_at = at;
        } else {
            self.active_hand_touch = None;
        }
    }

    /// The state of the deck and what it has done go out together. So a report never says that nothing waits beside a
    /// state from before that.
    fn publish_latest(&mut self, status: Status) {
        self.done.made(status.frame);
        self.latest_slot.store(LatestData {
            status,
            done: self.done.count(),
            late_blocks: self.late_blocks,
            slowest: self.slowest,
            late_presses: self.late_presses,
            late_hands: self.late_hands,
            delay: self.delay_tracker.active_delay_secs(),
        });
    }
}

impl Remote {
    /// The owner pressed something at the moment `when`. Nothing is ever lost: when the queue is full, the press waits
    /// here, in order, and goes with the next call of [`Remote::press`] or [`Remote::report`]. Both also let go
    /// of the tracks that came back, so a window that isn't drawn doesn't keep them. A thread of its own frees the memory of
    /// a track, whoever holds it last (rule 23b of `engine/SPEC.md`).
    pub fn press(&mut self, press: Press, when: Nanos) {
        self.free_returns();
        self.flush();
        if let Press::Load(loaded) = &press {
            self.has(&loaded.track);
        }
        self.pressed += 1;
        if matches!(press, Press::Play | Press::CueDown) {
            self.last_start = self.pressed;
        }
        let item = TimedPress { press, when };
        if self.pending.is_empty() {
            if let Err(PushError::Full(item)) = self.press_tx.push(item) {
                self.pending.push_back(item);
            }
        } else {
            self.pending.push_back(item);
        }
    }

    /// This track is on the deck, or on its way. Only a deck that was made with a track on it needs to be told
    /// (rule 26a of `engine/SPEC.md`).
    pub fn has(&mut self, track: &Arc<Track>) {
        self.loaded = Some((Arc::downgrade(track), track.rate()));
        track.freed_by(&self.away);
    }

    /// How many presses were made so far. Right after a press, this is its number, and the deck has done it as soon as
    /// [`Report::done`] is that high.
    pub fn pressed(&self) -> u64 {
        self.pressed
    }

    /// Reports where the hand on the wheel is at `when` (rules 55 to 60). Goes through a queue of its own (`HAND_ROOM`)
    /// that never waits. Refuses reports with `touch == 0` or `gone.is_nan()` at the door so they cannot overwrite valid
    /// waiting reports or hold the delay. When full, reports wait here in order: newer `on: true` reports of the same
    /// touch replace a waiting `on: true` report (because they hold totals), while releases (`on: false`) are never
    /// replaced or lost.
    pub fn hand(&mut self, touch: u64, gone: f64, on: bool, when: Nanos) {
        self.send_hand(TimedHand { touch, gone, on, when, kind: Kind::Hand });
    }

    /// The hand lets go at `when`, like [`Remote::hand`] with `on: false`, and the disc goes on turning if the hand was
    /// fast enough (rule 70a). For a trackpad and a mouse only: a real wheel turns by itself and reports it.
    ///
    /// `speed` is the speed of the hand, in normal speeds, below 0 backwards. `last_report` is the time of the last report
    /// of this touch: the finger left between that and `when`. The disc keeps this `weight` until it stops.
    ///
    /// The turning also ends at the start of the track, and at its end if the track was fully decoded at the push.
    pub fn push(&mut self, touch: u64, gone: f64, speed: f64, last_report: Nanos, weight: Weight, when: Nanos) {
        let since = when.saturating_sub(last_report) as f64 / 1e9;
        let kind = if weight == Weight::Off || speed.is_nan() {
            Kind::Hand
        } else {
            let size = self
                .loaded
                .as_ref()
                .map(|(track, rate)| Size { rate: *rate, len: track.upgrade().and_then(|track| track.len()) });
            Kind::Push(Push { speed, since, weight, size })
        };
        self.send_hand(TimedHand { touch, gone, on: false, when, kind });
    }

    /// Ends the turning after a push, when the window closes or loses its focus. Without a turning disc, nothing happens.
    pub fn stop_disc(&mut self, when: Nanos) {
        // A touch of its own that nobody uses, so it never looks like a report without a number.
        self.send_hand(TimedHand { touch: u64::MAX, gone: 0.0, on: false, when, kind: Kind::Stop });
    }

    fn send_hand(&mut self, item: TimedHand) {
        self.free_returns();
        self.flush();
        if item.gone.is_nan() || item.touch == 0 {
            return;
        }
        if self.pending_hands.is_empty() {
            if let Err(PushError::Full(item)) = self.hand_tx.push(item) {
                self.push_pending_hand(item);
            }
        } else {
            self.push_pending_hand(item);
        }
    }

    /// Reports how far the edge of the wheel wants the track moved at `when`: `gone` is the whole way since [`connect`], in
    /// seconds of music (rule 84). It goes through a queue of its own (`HAND_ROOM`) that never waits. When that one is full,
    /// the newest report waits here and replaces the one before it, because each holds the total. So the last one always
    /// arrives. A value that isn't a number is refused at the door.
    pub fn nudge(&mut self, gone: f64, when: Nanos) {
        self.free_returns();
        self.flush();
        if gone.is_nan() {
            return;
        }
        self.pending_nudge = Some(TimedNudge { gone, when });
        self.flush_nudge();
    }

    /// Sets the wheel's timing parameters (`gap` and `smooth`) on the deck.
    pub fn set_wheel(&mut self, wheel: Wheel) {
        self.free_returns();
        self.flush();
        self.wheel_slot.store(wheel);
    }

    /// How long the blend at the jump of a loop lasts at most, as in [`Deck::set_loop_blend`]. It counts from the next
    /// block. When it is set twice before that, only the last one counts.
    pub fn set_loop_blend(&self, ms: f64) {
        self.loop_blend.store(ms.to_bits(), Ordering::Relaxed);
    }

    /// The newest report, for what is heard at the moment `now`. Also sends the presses and the reports that wait and
    /// lets go of the tracks that came back, so the window calls it each time it draws.
    pub fn report(&mut self, now: Nanos) -> Report {
        self.free_returns();
        self.flush();
        self.sync_from_player();

        Report {
            status: self.latest.status,
            heard: self.heard_at(now),
            done: self.latest.done,
            starts: self.latest.done < self.last_start,
            late_blocks: self.latest.late_blocks,
            slowest: self.latest.slowest,
            late_presses: self.latest.late_presses,
            late_hands: self.latest.late_hands,
            delay: self.latest.delay,
            now,
        }
    }

    /// Drains recorded late-block events into `out`, in the order they were recorded.
    pub fn take_late_events(&mut self, out: &mut Vec<LateEvent>) {
        while let Ok(event) = self.late_rx.pop() {
            out.push(event);
        }
    }

    fn free_returns(&mut self) {
        while let Ok(loaded) = self.returns_rx.pop() {
            drop(loaded);
        }
    }

    fn flush(&mut self) {
        self.flush_presses();
        self.flush_hands();
        self.flush_nudge();
    }

    fn flush_nudge(&mut self) {
        if let Some(nudge) = self.pending_nudge.take()
            && let Err(PushError::Full(nudge)) = self.nudge_tx.push(nudge)
        {
            self.pending_nudge = Some(nudge);
        }
    }

    fn flush_presses(&mut self) {
        while let Some(item) = self.pending.pop_front() {
            if let Err(PushError::Full(item)) = self.press_tx.push(item) {
                self.pending.push_front(item);
                break;
            }
        }
    }

    fn flush_hands(&mut self) {
        while let Some(item) = self.pending_hands.pop_front() {
            if let Err(PushError::Full(item)) = self.hand_tx.push(item) {
                self.pending_hands.push_front(item);
                break;
            }
        }
    }

    fn push_pending_hand(&mut self, item: TimedHand) {
        // Newer on-wheel reports of the same touch replace a waiting one because they hold totals, never a release.
        if item.on
            && let Some(last) = self.pending_hands.back_mut()
            && last.on
            && last.touch == item.touch
        {
            *last = item;
            return;
        }
        self.pending_hands.push_back(item);
    }

    fn sync_from_player(&mut self) {
        if let Some((seq, data)) = self.latest_slot.load_if_newer(self.last_latest_seq) {
            self.last_latest_seq = seq;
            self.latest = data;
        }

        let latest_id = self.history_ring.latest_id();
        if latest_id > self.last_history_id {
            let min_id = latest_id.saturating_sub(HISTORY_RING_CAP as u64 - 1).max(1);
            let start_id = self.last_history_id.saturating_add(1).max(min_id);
            if start_id > self.last_history_id.saturating_add(1) {
                self.history.clear();
            }
            for id in start_id..=latest_id {
                if let Some(entry) = self.history_ring.read(id) {
                    self.push_history_entry(entry);
                }
            }
            self.last_history_id = latest_id;
        }
    }

    fn push_history_entry(&mut self, entry: BlockEntry) {
        // Keep history strictly ordered in speaker time, dropping skipped old-card entries after `set_rate` or clock jumps.
        while let Some(back) = self.history.back() {
            if back.leaves_start >= entry.leaves_start {
                self.history.pop_back();
            } else {
                break;
            }
        }
        if let Some(back) = self.history.back_mut()
            && back.leaves_end > entry.leaves_start
        {
            back.leaves_end = entry.leaves_start;
        }
        self.history.push_back(entry);

        let cutoff = entry.leaves_end.saturating_sub(REMOTE_HISTORY_NS);
        while self.history.len() > 2 {
            let drop_front = self.history.get(1).is_some_and(|second| second.leaves_start <= cutoff)
                || self.history.len() > MAX_REMOTE_HISTORY;
            if drop_front {
                self.history.pop_front();
            } else {
                break;
            }
        }
    }

    fn heard_at(&self, now: Nanos) -> Heard {
        let Some(first) = self.history.front() else {
            return Heard {
                state: self.latest.status.state,
                position: self.latest.status.position,
                track: self.latest.status.track,
            };
        };
        if now < first.leaves_start {
            return Heard { state: first.start_state, position: first.start_pos, track: first.start_track };
        }
        if let Some(last) = self.history.back()
            && now >= last.leaves_end
        {
            return Heard { state: last.end_state, position: last.end_pos, track: last.end_track };
        }

        let idx = self.history.partition_point(|e| e.leaves_start <= now).saturating_sub(1);
        let Some(entry) = self.history.get(idx) else {
            return Heard::default();
        };
        if now >= entry.leaves_end {
            return Heard { state: entry.end_state, position: entry.end_pos, track: entry.end_track };
        }

        let span = entry.leaves_end.saturating_sub(entry.leaves_start);
        let frac =
            if span == 0 { 0.0 } else { (now.saturating_sub(entry.leaves_start) as f64 / span as f64).clamp(0.0, 1.0) };

        // Under the hand, the track can move forwards or backwards even when the deck is paused.
        if entry.hand && entry.end_track == entry.start_track && now > entry.leaves_start {
            let position = entry.start_pos + frac * (entry.end_pos - entry.start_pos);
            return Heard { state: entry.start_state, position, track: entry.start_track };
        }

        // Advance smoothly inside the piece when its two ends form one straight forward line of play.
        if entry.straight {
            let position = entry.start_pos + frac * (entry.end_pos - entry.start_pos);
            return Heard { state: entry.start_state, position, track: entry.start_track };
        }

        // When a loop jumped back inside this block, move forward and wrap at the loop end so the playhead
        // never slides backwards through the loop.
        if entry.end_track == entry.start_track
            && entry.end_state == entry.start_state
            && matches!(entry.start_state, State::Playing | State::Previewing)
            && entry.end_pos < entry.start_pos
            && let Some(on) = entry.looping
            && on.length > 0.0
        {
            let start = on.start as f64;
            let end = on.end();
            // A lap can run up to half a frame past `end` when `O(k)` rounds up (rule 30).
            if entry.start_pos >= start
                && entry.start_pos <= end + 1.0
                && entry.end_pos >= start
                && entry.end_pos <= end + 1.0
            {
                let wrap_end = end.max(entry.start_pos);
                let step = (entry.end_pos - entry.start_pos) + (wrap_end - start);
                if step > 0.0 && step <= wrap_end - start {
                    let raw = entry.start_pos + frac * step;
                    let position = if raw >= wrap_end {
                        (start + (raw - wrap_end)).clamp(start, wrap_end)
                    } else {
                        raw.clamp(start, wrap_end)
                    };
                    return Heard { state: entry.start_state, position, track: entry.start_track };
                }
            }
        }

        // When the two ends of a block are not one straight line, show the end nearer in time rather than a place between.
        if now.saturating_sub(entry.leaves_start) <= entry.leaves_end.saturating_sub(now) {
            Heard { state: entry.start_state, position: entry.start_pos, track: entry.start_track }
        } else {
            Heard { state: entry.end_state, position: entry.end_pos, track: entry.end_track }
        }
    }
}

/// The first `at` frames, and the rest. All of them when there are fewer.
fn split(out: &mut [Frame], at: u64) -> (&mut [Frame], &mut [Frame]) {
    let at = usize::try_from(at).unwrap_or(usize::MAX).min(out.len());
    out.split_at_mut(at)
}

fn clamp_frame(raw: f64, min_frame: u64) -> u64 {
    if !raw.is_finite() || raw <= min_frame as f64 {
        min_frame
    } else if raw >= u64::MAX as f64 {
        u64::MAX
    } else {
        raw.round() as u64
    }
}
