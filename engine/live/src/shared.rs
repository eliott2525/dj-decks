use crate::Nanos;
use deck_core::{Loop, State, Status, Wheel};
use std::sync::atomic::{AtomicU64, Ordering, fence};

/// Power-of-two capacity of the overwriting block history ring shared between `Player` and `Remote`.
/// At 64-frame blocks and 96 kHz, 8192 blocks hold more than 5 seconds of history (~512 KB total).
pub(crate) const HISTORY_RING_CAP: usize = 8192;

/// No track is this long.
const NO_PLACE: u64 = u64::MAX;

const LATEST_READ_TRIES: usize = 16;
const SLOT_READ_TRIES: usize = 4;

/// Latest counters and deck status published after every block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LatestData {
    pub status: Status,
    /// How many presses the deck has done, all of them in `status`.
    pub done: u64,
    pub late_blocks: u64,
    pub slowest: f64,
    pub late_presses: u64,
    pub late_hands: u64,
    pub delay: f64,
}

/// One non-empty block's speaker time span and deck states at its start and end.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BlockEntry {
    pub leaves_start: Nanos,
    pub leaves_end: Nanos,
    pub start_state: State,
    pub start_pos: f64,
    pub start_track: u64,
    pub end_state: State,
    pub end_pos: f64,
    pub end_track: u64,
    /// Active loop when the same loop stayed on across the whole block.
    pub looping: Option<Loop>,
    /// True when the deck was under the hand across the whole block (so `Heard` may move backwards too).
    pub hand: bool,
    /// True when the two ends of this block form one straight forward line of uninterrupted play.
    pub straight: bool,
}

/// Wait-free single-writer seqlock holding the newest [`Wheel`] settings sent from the window.
#[derive(Debug)]
pub(crate) struct WheelSlot {
    seq: AtomicU64,
    gap: AtomicU64,
    smooth: AtomicU64,
}

impl WheelSlot {
    pub(crate) fn new() -> Self {
        Self { seq: AtomicU64::new(0), gap: AtomicU64::new(0), smooth: AtomicU64::new(0) }
    }

    pub(crate) fn store(&self, wheel: Wheel) {
        let prev = self.seq.load(Ordering::Relaxed);
        let odd = prev.wrapping_add(1);
        self.seq.store(odd, Ordering::Release);
        fence(Ordering::Release);
        self.gap.store(wheel.gap.to_bits(), Ordering::Relaxed);
        self.smooth.store(wheel.smooth.to_bits(), Ordering::Relaxed);
        self.seq.store(odd.wrapping_add(1), Ordering::Release);
    }

    pub(crate) fn load_if_newer(&self, last_seq: u64) -> Option<(u64, Wheel)> {
        for _ in 0..LATEST_READ_TRIES {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == last_seq {
                return None;
            }
            if (s1 & 1) != 0 {
                continue;
            }
            let gap = f64::from_bits(self.gap.load(Ordering::Relaxed));
            let smooth = f64::from_bits(self.smooth.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                return Some((s1, Wheel { gap, smooth }));
            }
        }
        None
    }
}

/// Wait-free single-writer seqlock holding the newest report fields.
/// Never fills up, so a window that was hidden for a minute immediately gets the latest state.
#[derive(Debug)]
pub(crate) struct LatestSlot {
    seq: AtomicU64,
    frame: AtomicU64,
    track: AtomicU64,
    position: AtomicU64,
    cue: AtomicU64,
    /// [`NO_PLACE`] when nothing is marked.
    mark: AtomicU64,
    /// [`NO_PLACE`] when no loop is on.
    loop_start: AtomicU64,
    loop_length: AtomicU64,
    /// Not a number when the loop has no number of beats.
    loop_beats: AtomicU64,
    /// Not a number when slip isn't in use.
    ghost: AtomicU64,
    tempo: AtomicU64,
    speed: AtomicU64,
    missing: AtomicU64,
    flags: AtomicU64,
    done: AtomicU64,
    late_blocks: AtomicU64,
    slowest: AtomicU64,
    late_presses: AtomicU64,
    late_hands: AtomicU64,
    delay: AtomicU64,
}

impl LatestSlot {
    pub(crate) fn new(initial: LatestData) -> Self {
        let slot = Self {
            seq: AtomicU64::new(0),
            frame: AtomicU64::new(0),
            track: AtomicU64::new(0),
            position: AtomicU64::new(0),
            cue: AtomicU64::new(0),
            mark: AtomicU64::new(NO_PLACE),
            loop_start: AtomicU64::new(NO_PLACE),
            loop_length: AtomicU64::new(0),
            loop_beats: AtomicU64::new(f64::NAN.to_bits()),
            ghost: AtomicU64::new(f64::NAN.to_bits()),
            tempo: AtomicU64::new(0),
            speed: AtomicU64::new(0),
            missing: AtomicU64::new(0),
            flags: AtomicU64::new(0),
            done: AtomicU64::new(0),
            late_blocks: AtomicU64::new(0),
            slowest: AtomicU64::new(0),
            late_presses: AtomicU64::new(0),
            late_hands: AtomicU64::new(0),
            delay: AtomicU64::new(0),
        };
        slot.store(initial);
        slot
    }

    pub(crate) fn store(&self, data: LatestData) {
        let prev = self.seq.load(Ordering::Relaxed);
        let odd = prev.wrapping_add(1);
        self.seq.store(odd, Ordering::Release);
        fence(Ordering::Release);
        self.frame.store(data.status.frame, Ordering::Relaxed);
        self.track.store(data.status.track, Ordering::Relaxed);
        self.position.store(data.status.position.to_bits(), Ordering::Relaxed);
        self.cue.store(data.status.cue, Ordering::Relaxed);
        self.mark.store(data.status.mark.unwrap_or(NO_PLACE), Ordering::Relaxed);
        let (start, length) = data.status.looping.map_or((NO_PLACE, 0.0), |on| (on.start, on.length));
        self.loop_start.store(start, Ordering::Relaxed);
        self.loop_length.store(length.to_bits(), Ordering::Relaxed);
        self.loop_beats.store(data.status.loop_beats.unwrap_or(f64::NAN).to_bits(), Ordering::Relaxed);
        self.ghost.store(data.status.ghost.unwrap_or(f64::NAN).to_bits(), Ordering::Relaxed);
        self.tempo.store(data.status.tempo.to_bits(), Ordering::Relaxed);
        self.speed.store(data.status.speed.to_bits(), Ordering::Relaxed);
        self.missing.store(data.status.missing, Ordering::Relaxed);
        self.flags.store(pack_status_flags(&data.status), Ordering::Relaxed);
        self.done.store(data.done, Ordering::Relaxed);
        self.late_blocks.store(data.late_blocks, Ordering::Relaxed);
        self.slowest.store(data.slowest.to_bits(), Ordering::Relaxed);
        self.late_presses.store(data.late_presses, Ordering::Relaxed);
        self.late_hands.store(data.late_hands, Ordering::Relaxed);
        self.delay.store(data.delay.to_bits(), Ordering::Relaxed);
        self.seq.store(odd.wrapping_add(1), Ordering::Release);
    }

    /// Reads a consistent snapshot if one is newer than `last_seq`.
    pub(crate) fn load_if_newer(&self, last_seq: u64) -> Option<(u64, LatestData)> {
        for _ in 0..LATEST_READ_TRIES {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == last_seq {
                return None;
            }
            if (s1 & 1) != 0 {
                continue;
            }
            let frame = self.frame.load(Ordering::Relaxed);
            let track = self.track.load(Ordering::Relaxed);
            let position = f64::from_bits(self.position.load(Ordering::Relaxed));
            let cue = self.cue.load(Ordering::Relaxed);
            let mark = self.mark.load(Ordering::Relaxed);
            let start = self.loop_start.load(Ordering::Relaxed);
            let length = f64::from_bits(self.loop_length.load(Ordering::Relaxed));
            let loop_beats = f64::from_bits(self.loop_beats.load(Ordering::Relaxed));
            let ghost = f64::from_bits(self.ghost.load(Ordering::Relaxed));
            let tempo = f64::from_bits(self.tempo.load(Ordering::Relaxed));
            let speed = f64::from_bits(self.speed.load(Ordering::Relaxed));
            let missing = self.missing.load(Ordering::Relaxed);
            let flags = self.flags.load(Ordering::Relaxed);
            let done = self.done.load(Ordering::Relaxed);
            let late_blocks = self.late_blocks.load(Ordering::Relaxed);
            let slowest = f64::from_bits(self.slowest.load(Ordering::Relaxed));
            let late_presses = self.late_presses.load(Ordering::Relaxed);
            let late_hands = self.late_hands.load(Ordering::Relaxed);
            let delay = f64::from_bits(self.delay.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                let (state, [quantize, key_lock, hand, slip]) = unpack_status_flags(flags);
                let data = LatestData {
                    status: Status {
                        frame,
                        state,
                        track,
                        position,
                        cue,
                        quantize,
                        tempo,
                        speed,
                        key_lock,
                        hand,
                        mark: (mark != NO_PLACE).then_some(mark),
                        looping: (start != NO_PLACE).then_some(Loop { start, length }),
                        loop_beats: (!loop_beats.is_nan()).then_some(loop_beats),
                        slip,
                        ghost: (!ghost.is_nan()).then_some(ghost),
                        missing,
                    },
                    done,
                    late_blocks,
                    slowest,
                    late_presses,
                    late_hands,
                    delay,
                };
                return Some((s1, data));
            }
        }
        None
    }
}

#[derive(Debug)]
struct HistorySlot {
    seq: AtomicU64,
    leaves_start: AtomicU64,
    leaves_end: AtomicU64,
    start_pos: AtomicU64,
    end_pos: AtomicU64,
    start_track: AtomicU64,
    end_track: AtomicU64,
    states: AtomicU64,
    loop_start: AtomicU64,
    loop_length: AtomicU64,
}

impl HistorySlot {
    fn empty() -> Self {
        Self {
            seq: AtomicU64::new(0),
            leaves_start: AtomicU64::new(0),
            leaves_end: AtomicU64::new(0),
            start_pos: AtomicU64::new(0),
            end_pos: AtomicU64::new(0),
            start_track: AtomicU64::new(0),
            end_track: AtomicU64::new(0),
            states: AtomicU64::new(0),
            loop_start: AtomicU64::new(NO_PLACE),
            loop_length: AtomicU64::new(0),
        }
    }
}

/// Wait-free overwriting SPSC ring buffer of recent block snapshots.
/// The audio thread always overwrites the oldest slot and never waits.
#[derive(Debug)]
pub(crate) struct HistoryRing {
    written: AtomicU64,
    slots: Box<[HistorySlot]>,
}

impl HistoryRing {
    pub(crate) fn new() -> Self {
        let slots = (0..HISTORY_RING_CAP).map(|_| HistorySlot::empty()).collect();
        Self { written: AtomicU64::new(0), slots }
    }

    pub(crate) fn push(&self, entry: BlockEntry) {
        let next_id = self.written.load(Ordering::Relaxed).wrapping_add(1);
        if next_id == 0 {
            return;
        }
        let idx = ((next_id - 1) as usize) & (HISTORY_RING_CAP - 1);
        let Some(slot) = self.slots.get(idx) else {
            return;
        };
        let odd = next_id.wrapping_mul(2).wrapping_sub(1);
        slot.seq.store(odd, Ordering::Release);
        fence(Ordering::Release);
        slot.leaves_start.store(entry.leaves_start, Ordering::Relaxed);
        slot.leaves_end.store(entry.leaves_end, Ordering::Relaxed);
        slot.start_pos.store(entry.start_pos.to_bits(), Ordering::Relaxed);
        slot.end_pos.store(entry.end_pos.to_bits(), Ordering::Relaxed);
        slot.start_track.store(entry.start_track, Ordering::Relaxed);
        slot.end_track.store(entry.end_track, Ordering::Relaxed);
        slot.states
            .store(pack_states(entry.start_state, entry.end_state, entry.hand, entry.straight), Ordering::Relaxed);
        let (loop_start, loop_length) = entry.looping.map_or((NO_PLACE, 0.0), |on| (on.start, on.length));
        slot.loop_start.store(loop_start, Ordering::Relaxed);
        slot.loop_length.store(loop_length.to_bits(), Ordering::Relaxed);
        slot.seq.store(odd.wrapping_add(1), Ordering::Release);
        self.written.store(next_id, Ordering::Release);
    }

    pub(crate) fn latest_id(&self) -> u64 {
        self.written.load(Ordering::Acquire)
    }

    pub(crate) fn read(&self, id: u64) -> Option<BlockEntry> {
        if id == 0 {
            return None;
        }
        let expected = id.wrapping_mul(2);
        let idx = ((id - 1) as usize) & (HISTORY_RING_CAP - 1);
        let slot = self.slots.get(idx)?;
        for _ in 0..SLOT_READ_TRIES {
            let s1 = slot.seq.load(Ordering::Acquire);
            if s1 != expected {
                if s1 > expected {
                    return None;
                }
                continue;
            }
            let leaves_start = slot.leaves_start.load(Ordering::Relaxed);
            let leaves_end = slot.leaves_end.load(Ordering::Relaxed);
            let start_pos = f64::from_bits(slot.start_pos.load(Ordering::Relaxed));
            let end_pos = f64::from_bits(slot.end_pos.load(Ordering::Relaxed));
            let start_track = slot.start_track.load(Ordering::Relaxed);
            let end_track = slot.end_track.load(Ordering::Relaxed);
            let states = slot.states.load(Ordering::Relaxed);
            let loop_start = slot.loop_start.load(Ordering::Relaxed);
            let loop_length = f64::from_bits(slot.loop_length.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            let s2 = slot.seq.load(Ordering::Acquire);
            if s1 == s2 {
                let (start_state, end_state, hand, straight) = unpack_states(states);
                let looping = (loop_start != NO_PLACE).then_some(Loop { start: loop_start, length: loop_length });
                return Some(BlockEntry {
                    leaves_start,
                    leaves_end,
                    start_state,
                    start_pos,
                    start_track,
                    end_state,
                    end_pos,
                    end_track,
                    looping,
                    hand,
                    straight,
                });
            }
        }
        None
    }
}

fn encode_state(state: State) -> u64 {
    match state {
        State::Empty => 0,
        State::Paused => 1,
        State::Playing => 2,
        State::Previewing => 3,
    }
}

fn decode_state(bits: u64) -> State {
    match bits & 0x3 {
        1 => State::Paused,
        2 => State::Playing,
        3 => State::Previewing,
        _ => State::Empty,
    }
}

fn pack_status_flags(status: &Status) -> u64 {
    encode_state(status.state)
        | (u64::from(status.quantize) << 8)
        | (u64::from(status.key_lock) << 9)
        | (u64::from(status.hand) << 10)
        | (u64::from(status.slip) << 11)
}

/// The state, then quantize, key lock, hand and slip.
fn unpack_status_flags(flags: u64) -> (State, [bool; 4]) {
    (decode_state(flags), [8, 9, 10, 11].map(|bit| (flags >> bit) & 1 != 0))
}

fn pack_states(start: State, end: State, hand: bool, straight: bool) -> u64 {
    encode_state(start) | (encode_state(end) << 8) | (u64::from(hand) << 16) | (u64::from(straight) << 17)
}

fn unpack_states(packed: u64) -> (State, State, bool, bool) {
    (decode_state(packed), decode_state(packed >> 8), (packed >> 16) & 1 != 0, (packed >> 17) & 1 != 0)
}
