use crate::sinc::{SincScratch, SincTable, track_pos, track_pos_forward};
use crate::{Deck, Frame, HEARD_MAX, Loaded, MAX_FRAMES, Press, ROOM, SILENCE, Stamped, State, Status, rise};

/// How long a start rises, in milliseconds. The track frame at the position sounds this long after `at`.
pub const START_MS: f64 = 2.0;

/// How long a stop falls, in milliseconds.
pub const STOP_MS: f64 = 10.0;

/// How much decoded audio must lie ahead before starting or resuming after an underrun (rule 24).
const READY_MS: f64 = 50.0;

/// Upper limit on card sample rate so bad input cannot reserve unbounded memory.
const MAX_RATE: u32 = 1_000_000;

/// The number of output frames in `ms`, to the nearest whole frame. Every part that needs a length in frames uses this.
pub fn frames_in(ms: f64, rate: u32) -> u64 {
    (ms * f64::from(rate) / 1000.0).round() as u64
}

/// Snapshot of a track's decode progress, taken once per block (rule 24).
#[derive(Debug, Clone, Copy)]
struct TrackSnap {
    len: Option<u64>,
    decoded: u64,
}

/// Information kept when a playing track reaches its end, for rule 13's late pause.
#[derive(Debug, Clone, Copy)]
struct EndedInfo {
    end_frame: u64,
    user_start_at: u64,
    user_start_pos: f64,
}

/// A press waiting in the deck's queue with its resolved execution frame.
#[derive(Debug)]
struct QueuedPress {
    press: Press,
    at: u64,
    heard: u64,
}

/// Active playback phase while `state` is `Playing` or `Previewing`.
#[derive(Debug, Clone, Copy)]
enum Playback {
    None,
    /// Waiting for 50 ms decoded ahead (or track end) before starting the 2 ms rise.
    StartWaiting {
        start_pos: f64,
    },
    /// Making sound (either in the 2 ms rise, steady playback, or an underrun fall).
    Sounding {
        start_at: u64,
        start_pos: f64,
        /// The output frame and track position of the start that began this play (for rule 10).
        user_start_at: u64,
        user_start_pos: f64,
        /// Output frame where a decode-underrun fall began, if one is running.
        underrun_fall: Option<u64>,
    },
    /// Silent after an underrun fall finished; position keeps moving forward.
    UnderrunSilent {
        origin_at: u64,
        origin_pos: f64,
        user_start_at: u64,
        user_start_pos: f64,
    },
}

/// Fixed-capacity ring queue that never allocates or drops after creation.
#[derive(Debug)]
struct RingQueue<T> {
    slots: Box<[Option<T>]>,
    head: usize,
    len: usize,
}

impl<T> RingQueue<T> {
    fn with_capacity(cap: usize) -> RingQueue<T> {
        let mut slots = Vec::with_capacity(cap);
        for _ in 0..cap {
            slots.push(None);
        }
        RingQueue { slots: slots.into_boxed_slice(), head: 0, len: 0 }
    }

    fn capacity(&self) -> usize {
        self.slots.len()
    }

    fn len(&self) -> usize {
        self.len
    }

    fn is_full(&self) -> bool {
        self.len >= self.slots.len()
    }

    fn push(&mut self, item: T) -> Result<(), T> {
        let cap = self.slots.len();
        if cap == 0 || self.len >= cap {
            return Err(item);
        }
        let idx = (self.head + self.len) % cap;
        if let Some(slot) = self.slots.get_mut(idx) {
            *slot = Some(item);
            self.len += 1;
            Ok(())
        } else {
            Err(item)
        }
    }

    fn peek(&self) -> Option<&T> {
        if self.len == 0 {
            return None;
        }
        self.slots.get(self.head).and_then(Option::as_ref)
    }

    fn pop(&mut self) -> Option<T> {
        let cap = self.slots.len();
        if cap == 0 || self.len == 0 {
            return None;
        }
        let item = self.slots.get_mut(self.head).and_then(Option::take);
        if item.is_some() {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        item
    }
}

/// Ring buffer holding future frames of overlapping falls (rule 6).
struct FallRing {
    frames: Box<[Frame]>,
    head: usize,
    active: usize,
}

impl std::fmt::Debug for FallRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FallRing").field("len", &self.frames.len()).field("active", &self.active).finish()
    }
}

impl FallRing {
    fn new(len: usize) -> FallRing {
        let size = len.max(1);
        FallRing { frames: vec![SILENCE; size].into_boxed_slice(), head: 0, active: 0 }
    }

    /// Adds `samples[0..]` starting at the current head.
    fn add_at_head(&mut self, samples: &[Frame]) {
        let cap = self.frames.len();
        if cap == 0 || samples.is_empty() {
            return;
        }
        let count = samples.len().min(cap);
        let first_part = count.min(cap - self.head);
        if let (Some(dst), Some(src)) =
            (self.frames.get_mut(self.head..self.head + first_part), samples.get(..first_part))
        {
            for (d, &[sl, sr]) in dst.iter_mut().zip(src) {
                d[0] += sl;
                d[1] += sr;
            }
        }
        let second_part = count - first_part;
        if second_part > 0
            && let (Some(dst), Some(src)) = (self.frames.get_mut(..second_part), samples.get(first_part..count))
        {
            for (d, &[sl, sr]) in dst.iter_mut().zip(src) {
                d[0] += sl;
                d[1] += sr;
            }
        }
        if count > self.active {
            self.active = count;
        }
    }

    /// Adds active fall frames onto `out` and zeroes the consumed ring entries.
    fn mix_into(&mut self, out: &mut [Frame]) {
        if self.active == 0 || out.is_empty() {
            return;
        }
        let cap = self.frames.len();
        let take = out.len().min(self.active);
        let first_part = take.min(cap - self.head);
        if let (Some(dst), Some(src)) =
            (out.get_mut(..first_part), self.frames.get_mut(self.head..self.head + first_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                d[0] += s[0];
                d[1] += s[1];
                *s = SILENCE;
            }
        }
        let second_part = take - first_part;
        if second_part > 0
            && let (Some(dst), Some(src)) = (out.get_mut(first_part..take), self.frames.get_mut(..second_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                d[0] += s[0];
                d[1] += s[1];
                *s = SILENCE;
            }
        }
        self.head = (self.head + take) % cap;
        self.active -= take;
    }

    /// Writes active fall frames into `out` (overwriting it) and fills the rest with silence.
    fn drain_into(&mut self, out: &mut [Frame]) {
        if self.active == 0 {
            out.fill(SILENCE);
            return;
        }
        let cap = self.frames.len();
        let take = out.len().min(self.active);
        let first_part = take.min(cap - self.head);
        if let (Some(dst), Some(src)) =
            (out.get_mut(..first_part), self.frames.get_mut(self.head..self.head + first_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                *d = *s;
                *s = SILENCE;
            }
        }
        let second_part = take - first_part;
        if second_part > 0
            && let (Some(dst), Some(src)) = (out.get_mut(first_part..take), self.frames.get_mut(..second_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                *d = *s;
                *s = SILENCE;
            }
        }
        if let Some(rest) = out.get_mut(take..) {
            rest.fill(SILENCE);
        }
        self.head = (self.head + take) % cap;
        self.active -= take;
    }
}

/// Ring buffer recording the track position heard at each past output frame (up to `HEARD_MAX`).
struct HistoryRing {
    positions: Box<[f64]>,
}

impl std::fmt::Debug for HistoryRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryRing").field("len", &self.positions.len()).finish()
    }
}

impl HistoryRing {
    fn new(max_heard_frames: u64) -> HistoryRing {
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        HistoryRing { positions: vec![0.0; len].into_boxed_slice() }
    }

    fn set(&mut self, frame: u64, pos: f64) {
        let len = self.positions.len() as u64;
        if len == 0 {
            return;
        }
        let idx = (frame % len) as usize;
        if let Some(slot) = self.positions.get_mut(idx) {
            *slot = pos;
        }
    }

    fn get(&self, frame: u64) -> f64 {
        let len = self.positions.len() as u64;
        if len == 0 {
            return 0.0;
        }
        let idx = (frame % len) as usize;
        self.positions.get(idx).copied().unwrap_or(0.0)
    }

    fn fill_const(&mut self, from_frame: u64, count: usize, pos: f64) {
        let cap = self.positions.len();
        if cap == 0 || count == 0 {
            return;
        }
        if count >= cap {
            self.positions.fill(pos);
            return;
        }
        let start = (from_frame % cap as u64) as usize;
        let first = count.min(cap - start);
        if let Some(s) = self.positions.get_mut(start..start + first) {
            s.fill(pos);
        }
        let second = count - first;
        if second > 0
            && let Some(s) = self.positions.get_mut(..second)
        {
            s.fill(pos);
        }
    }
}

/// The real deck. Its rules are in `engine/SPEC.md`, "Exact rules: Play, Pause, Cue and loading".
#[derive(Debug)]
pub struct Engine {
    rate: u32,
    frame: u64,
    rate_change_frame: u64,
    state: State,
    track: Option<Loaded>,
    track_count: u64,
    position: f64,
    cue: u64,
    quantize: bool,
    missing: u64,

    playback: Playback,
    /// Cue was held when the track reached its end, so releasing Cue still returns to `cue` (rule 16).
    cue_held_at_end: bool,
    /// Set when a `Playing` track auto-pauses at the end, for rule 13's late pause.
    ended_while_playing: Option<EndedInfo>,
    /// Rule 22: Play and Cue presses with `heard < ignore_before` are ignored.
    ignore_before: u64,

    /// Last accepted press's effective `at`, so later presses never take effect before earlier ones (rule 3).
    last_press_at: u64,
    queue: RingQueue<QueuedPress>,
    pending_loads: usize,
    returned: RingQueue<Loaded>,

    start_frames: u64,
    stop_frames: usize,
    max_heard_frames: u64,
    rise_start: Box<[f32]>,
    rise_stop: Box<[f32]>,
    fall_ring: FallRing,
    fall_scratch: Box<[Frame]>,
    history: HistoryRing,
    sinc: SincTable,
    read_scratch: SincScratch,
}

impl Engine {
    /// A deck without a track. `rate` is the sound card's rate. Everything the deck will ever need is reserved here.
    pub fn new(rate: u32) -> Engine {
        let rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, rate);
        let stop_frames = frames_in(STOP_MS, rate) as usize;
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, rate);
        Engine {
            rate,
            frame: 0,
            rate_change_frame: 0,
            state: State::Empty,
            track: None,
            track_count: 0,
            position: 0.0,
            cue: 0,
            quantize: false,
            missing: 0,
            playback: Playback::None,
            cue_held_at_end: false,
            ended_while_playing: None,
            ignore_before: 0,
            last_press_at: 0,
            queue: RingQueue::with_capacity(ROOM),
            pending_loads: 0,
            returned: RingQueue::with_capacity(ROOM),
            start_frames,
            stop_frames,
            max_heard_frames,
            rise_start: rise(start_frames as usize),
            rise_stop: rise(stop_frames),
            fall_ring: FallRing::new(stop_frames),
            fall_scratch: vec![SILENCE; stop_frames.max(1)].into_boxed_slice(),
            history: HistoryRing::new(max_heard_frames),
            sinc: SincTable::new(rate),
            read_scratch: SincScratch::new(),
        }
    }

    fn snapshot_track(&self) -> TrackSnap {
        match &self.track {
            Some(loaded) => {
                // Read `len` before `decoded` so a known length always implies all frames up to it are decoded.
                let len = loaded.track.len();
                let decoded = loaded.track.decoded();
                TrackSnap { len, decoded }
            }
            None => TrackSnap { len: None, decoded: 0 },
        }
    }

    fn step_for(&self, file_rate: u32) -> f64 {
        f64::from(file_rate) / f64::from(self.rate)
    }

    /// Track frames needed ahead of position before starting or resuming after an underrun.
    fn ready_ahead_frames(&self, file_rate: u32) -> f64 {
        let fifty_ms = frames_in(READY_MS, file_rate).max(1) as f64;
        // Also exceed one fall length + 1 frame so bad low rates cannot enter Sounding and immediately underrun.
        let min_for_fall = self.stop_frames as f64 * self.step_for(file_rate) + 1.0;
        fifty_ms.max(min_for_fall)
    }

    fn clamp_heard(&self, raw_heard: u64, exec_frame: u64) -> u64 {
        let oldest = exec_frame.saturating_sub(self.max_heard_frames).max(self.rate_change_frame);
        raw_heard.max(oldest).min(exec_frame)
    }

    fn is_at_end(&self, len: Option<u64>) -> bool {
        len.is_some_and(|l| self.position >= l as f64)
    }

    /// Current track position belonging to `self.frame`, for `status()` and `set_rate`.
    fn current_position(&self) -> f64 {
        let Some(loaded) = &self.track else {
            return 0.0;
        };
        let file_rate = loaded.track.rate();
        let pos = match self.playback {
            Playback::None => self.position,
            Playback::StartWaiting { start_pos } => start_pos,
            Playback::Sounding { start_at, start_pos, .. } => {
                let k = self.frame.saturating_sub(start_at);
                if k < self.start_frames {
                    start_pos
                } else {
                    track_pos(start_pos, k, self.start_frames, file_rate, self.rate)
                }
            }
            Playback::UnderrunSilent { origin_at, origin_pos, .. } => {
                let elapsed = self.frame.saturating_sub(origin_at);
                track_pos_forward(origin_pos, elapsed, file_rate, self.rate)
            }
        };
        pos.clamp(0.0, MAX_FRAMES as f64)
    }

    /// Enforces a newly discovered track length (rule 24).
    fn apply_known_len(&mut self, len: Option<u64>) {
        let Some(l) = len else {
            return;
        };
        if self.cue >= l {
            self.cue = 0;
        }
        match self.state {
            State::Empty => {}
            State::Paused => {
                if self.position > l as f64 {
                    self.position = l as f64;
                }
            }
            State::Playing | State::Previewing => {
                let pos = self.current_position();
                if pos >= l as f64 {
                    let was_heard = !matches!(self.playback, Playback::StartWaiting { .. });
                    self.finish_at_end(l, was_heard);
                }
            }
        }
    }

    /// Auto-pauses when playback reaches the end of the track (rules 12, 13, 16).
    fn finish_at_end(&mut self, len: u64, was_heard: bool) {
        let was_previewing = self.state == State::Previewing;
        let ended = if self.state == State::Playing && was_heard {
            match self.playback {
                Playback::Sounding { user_start_at, user_start_pos, .. }
                | Playback::UnderrunSilent { user_start_at, user_start_pos, .. } => {
                    Some(EndedInfo { end_frame: self.frame, user_start_at, user_start_pos })
                }
                Playback::None | Playback::StartWaiting { .. } => None,
            }
        } else {
            None
        };
        self.state = State::Paused;
        self.position = len as f64;
        self.playback = Playback::None;
        self.cue_held_at_end = was_previewing;
        self.ended_while_playing = ended;
    }

    /// Rounds a raw track position to a valid paused whole frame (rules 9 and 10).
    fn round_pause_pos(raw: f64, len: Option<u64>) -> u64 {
        let whole = if raw.is_finite() && raw >= 0.0 { raw.round().min(MAX_FRAMES as f64) as u64 } else { 0 };
        match len {
            Some(0) => 0,
            Some(l) => whole.min(l - 1),
            None => whole.min(MAX_FRAMES - 1),
        }
    }

    /// Computes the paused position for rule 10.
    fn pause_position_at(&self, heard: u64, user_start_at: u64, user_start_pos: f64, len: Option<u64>) -> u64 {
        let start_heard_at = user_start_at.saturating_add(self.start_frames);
        let raw = if heard < start_heard_at {
            user_start_pos
        } else if heard == self.frame {
            self.current_position()
        } else {
            self.history.get(heard)
        };
        Self::round_pause_pos(raw, len)
    }

    /// Starts playback from `start_pos` at `self.frame`, waiting for 50 ms if still decoding (rules 4 and 24).
    fn begin_start(&mut self, start_pos: f64, snap: TrackSnap) {
        let Some(loaded) = &self.track else {
            return;
        };
        if let Some(l) = snap.len
            && start_pos >= l as f64
        {
            self.finish_at_end(l, false);
            return;
        }
        let ready_ahead = self.ready_ahead_frames(loaded.track.rate());
        if snap.len.is_some() || start_pos + ready_ahead <= snap.decoded as f64 {
            self.playback = Playback::Sounding {
                start_at: self.frame,
                start_pos,
                user_start_at: self.frame,
                user_start_pos: start_pos,
                underrun_fall: None,
            };
        } else {
            self.playback = Playback::StartWaiting { start_pos };
        }
    }

    /// Pre-bakes the remaining 10 ms fall of the currently sounding track into `fall_ring` (rules 5 and 6).
    fn bake_current_fall(&mut self, snap: TrackSnap) {
        if self.stop_frames == 0 {
            return;
        }
        let Playback::Sounding { start_at, start_pos, underrun_fall, .. } = self.playback else {
            return;
        };
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.frame == start_at {
            return;
        }
        let Some(loaded) = &self.track else {
            return;
        };

        let file_rate = loaded.track.rate();
        let k0 = self.frame.saturating_sub(start_at);
        let mut fall_len = self.stop_frames;
        let underrun_fk0 = if let Some(fall_start) = underrun_fall {
            let fk0 = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            if fk0 >= self.stop_frames {
                return;
            }
            fall_len = fall_len.min(self.stop_frames - fk0);
            Some(fk0)
        } else {
            None
        };

        // Cut the fall where the track itself ends (rule 8: after the end is silence).
        if let Some(l) = snap.len {
            let until_end = self.frames_until_end(start_pos, k0, file_rate, l, fall_len);
            fall_len = fall_len.min(until_end);
        }
        if fall_len == 0 {
            return;
        }

        if let Some(buf) = self.fall_scratch.get_mut(..fall_len) {
            self.sinc.read_span(
                &loaded.track,
                start_pos,
                k0,
                self.start_frames,
                self.rate,
                buf,
                &mut self.read_scratch,
            );
            // Bounded by `fall_len <= stop_frames`.
            for (j, sample) in buf.iter_mut().enumerate() {
                let k = k0.saturating_add(j as u64);
                let rise_gain =
                    if k < self.start_frames { self.rise_start.get(k as usize).copied().unwrap_or(1.0) } else { 1.0 };
                let stop_gain = 1.0 - self.rise_stop.get(j).copied().unwrap_or(1.0);
                let mut gain = rise_gain * stop_gain;
                if let Some(fk0) = underrun_fk0 {
                    let u_gain = 1.0 - self.rise_stop.get(fk0 + j).copied().unwrap_or(1.0);
                    gain *= u_gain;
                }
                sample[0] *= gain;
                sample[1] *= gain;
            }
            self.fall_ring.add_at_head(buf);
        }
    }

    /// Applies one press at `self.frame`. `bake_fall` is false during `set_rate` (rule 26).
    fn apply_press(&mut self, item: QueuedPress, snap: &mut TrackSnap, bake_fall: bool) {
        let heard = self.clamp_heard(item.heard, self.frame);
        match item.press {
            Press::Quantize(on) => {
                self.quantize = on;
            }
            Press::Load(loaded) => {
                self.pending_loads = self.pending_loads.saturating_sub(1);
                if matches!(self.state, State::Playing | State::Previewing) {
                    self.ignore_before = self.frame;
                    if bake_fall {
                        self.bake_current_fall(*snap);
                    }
                }
                let same_track = self.track.as_ref().is_some_and(|old| old.track.same(&loaded.track));
                if let Some(old) = self.track.replace(loaded) {
                    // Rule 23 guaranteed a free slot when this Load was accepted.
                    let _ = self.returned.push(old);
                }
                if !same_track {
                    *snap = self.snapshot_track();
                }
                self.track_count = self.track_count.saturating_add(1);
                self.state = State::Paused;
                self.position = 0.0;
                self.cue = 0;
                self.playback = Playback::None;
                self.cue_held_at_end = false;
                self.ended_while_playing = None;
            }
            Press::Play => {
                if heard < self.ignore_before {
                    return;
                }
                match self.state {
                    State::Empty => {}
                    State::Playing => {
                        if bake_fall {
                            self.bake_current_fall(*snap);
                        }
                        let new_pos = match self.playback {
                            Playback::StartWaiting { start_pos } => Self::round_pause_pos(start_pos, snap.len),
                            Playback::Sounding { user_start_at, user_start_pos, .. }
                            | Playback::UnderrunSilent { user_start_at, user_start_pos, .. } => {
                                self.pause_position_at(heard, user_start_at, user_start_pos, snap.len)
                            }
                            Playback::None => Self::round_pause_pos(self.position, snap.len),
                        };
                        self.state = State::Paused;
                        self.position = new_pos as f64;
                        self.playback = Playback::None;
                        self.ended_while_playing = None;
                    }
                    State::Previewing => {
                        // Rule 14: keeps playing with no change in sound; Cue release now does nothing.
                        self.state = State::Playing;
                    }
                    State::Paused => {
                        if self.cue_held_at_end {
                            // Rule 16: ended while Cue was held, Play does nothing.
                        } else if self.is_at_end(snap.len) {
                            // Rule 13: late pause if the owner still heard the track before it ended.
                            if let Some(ended) = self.ended_while_playing
                                && heard < ended.end_frame
                            {
                                let new_pos =
                                    self.pause_position_at(heard, ended.user_start_at, ended.user_start_pos, snap.len);
                                self.position = new_pos as f64;
                                self.ended_while_playing = None;
                            }
                        } else {
                            self.state = State::Playing;
                            self.ended_while_playing = None;
                            self.begin_start(self.position, *snap);
                        }
                    }
                }
            }
            Press::CueDown => {
                if heard < self.ignore_before {
                    return;
                }
                match self.state {
                    State::Empty | State::Previewing => {}
                    State::Playing => {
                        if bake_fall {
                            self.bake_current_fall(*snap);
                        }
                        self.state = State::Paused;
                        self.position = self.cue as f64;
                        self.playback = Playback::None;
                        self.ended_while_playing = None;
                    }
                    State::Paused => {
                        if self.is_at_end(snap.len) {
                            // Rule 19: comes before rules 16 and 17, also on a 0-frame track.
                            self.position = self.cue as f64;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                        } else if (self.position - self.cue as f64).abs() < 0.5 {
                            // Rule 16: paused at cue point -> preview while held.
                            self.state = State::Previewing;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                            self.begin_start(self.cue as f64, *snap);
                        } else {
                            // Rules 17 and 18: paused elsewhere -> move cue point (and position) here.
                            let mut new_cue = self.position.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                            if self.quantize
                                && let Some(loaded) = &self.track
                                && let Some(beat) = loaded.beats.nearest(self.position, snap.len)
                            {
                                new_cue = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                            }
                            if let Some(l) = snap.len
                                && l > 0
                            {
                                new_cue = new_cue.min(l - 1);
                            }
                            self.cue = new_cue;
                            self.position = new_cue as f64;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                        }
                    }
                }
            }
            Press::CueUp => {
                if heard < self.ignore_before {
                    return;
                }
                match self.state {
                    State::Previewing => {
                        if bake_fall {
                            self.bake_current_fall(*snap);
                        }
                        self.state = State::Paused;
                        self.position = self.cue as f64;
                        self.playback = Playback::None;
                        self.ended_while_playing = None;
                    }
                    State::Paused if self.cue_held_at_end => {
                        self.position = self.cue as f64;
                        self.cue_held_at_end = false;
                        self.ended_while_playing = None;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Number of frames in `0..=limit` starting at `k0` before `k >= start_frames && track_pos >= len`.
    fn frames_until_end(&self, start_pos: f64, k0: u64, file_rate: u32, len: u64, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        let len_f = len as f64;
        if start_pos >= len_f {
            return 0;
        }
        let rise_rem = self.start_frames.saturating_sub(k0);
        if rise_rem >= limit as u64 {
            return limit;
        }
        let after_start = k0.saturating_sub(self.start_frames);
        let pos_at_steady = track_pos(start_pos, self.start_frames.max(k0), self.start_frames, file_rate, self.rate);
        if pos_at_steady >= len_f {
            return rise_rem as usize;
        }
        let step = self.step_for(file_rate);
        let est = ((len_f - start_pos) / step).ceil().max(0.0);
        let steady_rem_limit = (limit as u64).saturating_sub(rise_rem);
        let mut n = if est >= (after_start.saturating_add(steady_rem_limit)) as f64 {
            steady_rem_limit
        } else {
            (est as u64).saturating_sub(after_start).min(steady_rem_limit)
        };
        // Adjust by at most a few frames for exact floating-point agreement with `track_pos`.
        // Bounded by 8 iterations.
        for _ in 0..8 {
            if n < steady_rem_limit {
                let k = self.start_frames.max(k0).saturating_add(n);
                if track_pos(start_pos, k, self.start_frames, file_rate, self.rate) < len_f {
                    n += 1;
                    continue;
                }
            }
            if n > 0 {
                let k = self.start_frames.max(k0).saturating_add(n - 1);
                if track_pos(start_pos, k, self.start_frames, file_rate, self.rate) >= len_f {
                    n -= 1;
                    continue;
                }
            }
            break;
        }
        (rise_rem.saturating_add(n) as usize).min(limit)
    }

    /// Number of frames in `0..=limit` starting at `k0` before `read_pos + stop_frames * step >= decoded`.
    fn frames_until_underrun(&self, start_pos: f64, k0: u64, file_rate: u32, decoded: u64, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        let step = self.step_for(file_rate);
        let margin = self.stop_frames as f64 * step;
        let threshold = decoded as f64 - margin;
        if track_pos(start_pos, k0, self.start_frames, file_rate, self.rate) >= threshold {
            return 0;
        }
        let pos0 = track_pos(start_pos, k0, self.start_frames, file_rate, self.rate);
        let est = ((threshold - pos0) / step).ceil().max(0.0);
        let mut n = if est >= limit as f64 { limit } else { est as usize };
        // Bounded by 8 iterations.
        for _ in 0..8 {
            if n < limit {
                let k = k0.saturating_add(n as u64);
                if track_pos(start_pos, k, self.start_frames, file_rate, self.rate) < threshold {
                    n += 1;
                    continue;
                }
            }
            if n > 0 {
                let k = k0.saturating_add((n - 1) as u64);
                if track_pos(start_pos, k, self.start_frames, file_rate, self.rate) >= threshold {
                    n -= 1;
                    continue;
                }
            }
            break;
        }
        n.min(limit)
    }

    /// Renders a press-free segment `out` using the block's track snapshot.
    fn render_segment(&mut self, out: &mut [Frame], snap: TrackSnap) {
        let mut done = 0usize;
        let total = out.len();
        // Fixed upper bound: at most 4 state transitions per frame plus final fill.
        let max_iters = total.saturating_mul(4).saturating_add(4);
        for _ in 0..max_iters {
            if done >= total {
                break;
            }
            let rem = total - done;
            match self.state {
                State::Empty | State::Paused => {
                    if let Some(dst) = out.get_mut(done..) {
                        self.fall_ring.drain_into(dst);
                    }
                    let pos = if self.state == State::Paused { self.position } else { 0.0 };
                    self.history.fill_const(self.frame, rem, pos);
                    self.frame = self.frame.saturating_add(rem as u64);
                    break;
                }
                State::Playing | State::Previewing => {
                    let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
                        self.state = State::Empty;
                        continue;
                    };
                    match self.playback {
                        Playback::None => {
                            self.state = State::Paused;
                            continue;
                        }
                        Playback::StartWaiting { start_pos } => {
                            if let Some(l) = snap.len
                                && start_pos >= l as f64
                            {
                                self.finish_at_end(l, false);
                                continue;
                            }
                            let ready_ahead = self.ready_ahead_frames(file_rate);
                            if snap.len.is_some() || start_pos + ready_ahead <= snap.decoded as f64 {
                                self.playback = Playback::Sounding {
                                    start_at: self.frame,
                                    start_pos,
                                    user_start_at: self.frame,
                                    user_start_pos: start_pos,
                                    underrun_fall: None,
                                };
                                continue;
                            }
                            if let Some(dst) = out.get_mut(done..) {
                                self.fall_ring.drain_into(dst);
                            }
                            self.history.fill_const(self.frame, rem, start_pos);
                            self.missing = self.missing.saturating_add(rem as u64);
                            self.frame = self.frame.saturating_add(rem as u64);
                            break;
                        }
                        Playback::UnderrunSilent { origin_at, origin_pos, user_start_at, user_start_pos } => {
                            let elapsed = self.frame.saturating_sub(origin_at);
                            let pos_now = track_pos_forward(origin_pos, elapsed, file_rate, self.rate);
                            if let Some(l) = snap.len
                                && pos_now >= l as f64
                            {
                                self.finish_at_end(l, true);
                                continue;
                            }
                            let ready_ahead = self.ready_ahead_frames(file_rate);
                            if snap.len.is_some() || pos_now + ready_ahead <= snap.decoded as f64 {
                                self.playback = Playback::Sounding {
                                    start_at: self.frame,
                                    start_pos: pos_now,
                                    user_start_at,
                                    user_start_pos,
                                    underrun_fall: None,
                                };
                                continue;
                            }
                            // `snap.len` is None and `pos_now` only grows, so this lasts for the rest of `out`.
                            if let Some(dst) = out.get_mut(done..) {
                                self.fall_ring.drain_into(dst);
                            }
                            for i in 0..rem {
                                let f = self.frame.saturating_add(i as u64);
                                let e = f.saturating_sub(origin_at);
                                let p = track_pos_forward(origin_pos, e, file_rate, self.rate);
                                self.history.set(f, p);
                            }
                            self.missing = self.missing.saturating_add(rem as u64);
                            self.frame = self.frame.saturating_add(rem as u64);
                            break;
                        }
                        Playback::Sounding { start_at, start_pos, user_start_at, user_start_pos, underrun_fall } => {
                            let k0 = self.frame.saturating_sub(start_at);
                            let mut run_len = rem;

                            if let Some(l) = snap.len {
                                let until_end = self.frames_until_end(start_pos, k0, file_rate, l, run_len);
                                if until_end == 0 {
                                    self.finish_at_end(l, true);
                                    continue;
                                }
                                run_len = run_len.min(until_end);
                            }

                            if let Some(fall_start) = underrun_fall {
                                let fk0 = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
                                if fk0 >= self.stop_frames {
                                    let (origin_at, origin_pos) =
                                        if self.frame >= start_at.saturating_add(self.start_frames) {
                                            (start_at.saturating_add(self.start_frames), start_pos)
                                        } else {
                                            (self.frame, start_pos)
                                        };
                                    self.playback = Playback::UnderrunSilent {
                                        origin_at,
                                        origin_pos,
                                        user_start_at,
                                        user_start_pos,
                                    };
                                    continue;
                                }
                                run_len = run_len.min(self.stop_frames - fk0);
                            } else if snap.len.is_none() {
                                let until_ur =
                                    self.frames_until_underrun(start_pos, k0, file_rate, snap.decoded, run_len);
                                if until_ur == 0 {
                                    if self.stop_frames == 0 {
                                        let (origin_at, origin_pos) =
                                            if self.frame >= start_at.saturating_add(self.start_frames) {
                                                (start_at.saturating_add(self.start_frames), start_pos)
                                            } else {
                                                (self.frame, start_pos)
                                            };
                                        self.playback = Playback::UnderrunSilent {
                                            origin_at,
                                            origin_pos,
                                            user_start_at,
                                            user_start_pos,
                                        };
                                    } else {
                                        self.playback = Playback::Sounding {
                                            start_at,
                                            start_pos,
                                            user_start_at,
                                            user_start_pos,
                                            underrun_fall: Some(self.frame),
                                        };
                                    }
                                    continue;
                                }
                                run_len = run_len.min(until_ur);
                            }

                            if let (Some(loaded), Some(dst)) = (&self.track, out.get_mut(done..done + run_len)) {
                                self.sinc.read_span(
                                    &loaded.track,
                                    start_pos,
                                    k0,
                                    self.start_frames,
                                    self.rate,
                                    dst,
                                    &mut self.read_scratch,
                                );

                                // Apply rise envelope (first 2 ms) and underrun fall envelope if active.
                                let rise_count = usize::try_from(self.start_frames.saturating_sub(k0))
                                    .unwrap_or(usize::MAX)
                                    .min(run_len);
                                if rise_count > 0 && underrun_fall.is_none() {
                                    if let Some(slice) = dst.get_mut(..rise_count) {
                                        for (i, sample) in slice.iter_mut().enumerate() {
                                            let g = self.rise_start.get(k0 as usize + i).copied().unwrap_or(1.0);
                                            sample[0] *= g;
                                            sample[1] *= g;
                                        }
                                    }
                                } else if let Some(fall_start) = underrun_fall {
                                    let fk0 =
                                        usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
                                    for (i, sample) in dst.iter_mut().enumerate() {
                                        let k = k0.saturating_add(i as u64);
                                        let r_g = if k < self.start_frames {
                                            self.rise_start.get(k as usize).copied().unwrap_or(1.0)
                                        } else {
                                            1.0
                                        };
                                        let f_g = 1.0 - self.rise_stop.get(fk0 + i).copied().unwrap_or(1.0);
                                        let g = r_g * f_g;
                                        sample[0] *= g;
                                        sample[1] *= g;
                                    }
                                }

                                self.fall_ring.mix_into(dst);
                            }

                            // Record heard position history for each rendered frame.
                            for i in 0..run_len {
                                let f = self.frame.saturating_add(i as u64);
                                let k = k0.saturating_add(i as u64);
                                let p = if k < self.start_frames {
                                    start_pos
                                } else {
                                    track_pos(start_pos, k, self.start_frames, file_rate, self.rate)
                                };
                                self.history.set(f, p);
                            }

                            self.frame = self.frame.saturating_add(run_len as u64);
                            done += run_len;

                            // Transition immediately after the final frame so `status()` never depends on block size.
                            if let Some(fall_start) = underrun_fall
                                && self.frame.saturating_sub(fall_start) >= self.stop_frames as u64
                            {
                                let (origin_at, origin_pos) =
                                    if self.frame >= start_at.saturating_add(self.start_frames) {
                                        (start_at.saturating_add(self.start_frames), start_pos)
                                    } else {
                                        (self.frame, start_pos)
                                    };
                                self.playback =
                                    Playback::UnderrunSilent { origin_at, origin_pos, user_start_at, user_start_pos };
                            } else if let Some(l) = snap.len {
                                let k_next = self.frame.saturating_sub(start_at);
                                if k_next >= self.start_frames
                                    && track_pos(start_pos, k_next, self.start_frames, file_rate, self.rate) >= l as f64
                                {
                                    self.finish_at_end(l, true);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

impl Deck for Engine {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if self.queue.is_full() {
            return Err(press);
        }
        if matches!(press.press, Press::Load(_)) {
            // Rule 23: reserve a return slot for every track that queued loads plus this one will displace.
            let displaced = usize::from(self.track.is_some()) + self.pending_loads;
            if self.returned.len() + displaced > self.returned.capacity() {
                return Err(press);
            }
        }

        let is_load = matches!(press.press, Press::Load(_));
        let effective_at = press.at.max(self.frame).max(self.last_press_at);
        let raw_heard = press.heard.min(press.at);
        let queued = QueuedPress { press: press.press, at: effective_at, heard: raw_heard };
        // `queue.is_full()` was checked above, so `push` always succeeds.
        if self.queue.push(queued).is_ok() {
            self.last_press_at = effective_at;
            if is_load {
                self.pending_loads += 1;
            }
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        if out.is_empty() {
            return;
        }
        let mut snap = self.snapshot_track();
        self.apply_known_len(snap.len);

        let mut written = 0usize;
        let total = out.len();
        // Fixed upper bound: at most `total` segments plus `ROOM` queued presses.
        let max_iters = total.saturating_add(ROOM).saturating_add(1);
        for _ in 0..max_iters {
            if written >= total {
                break;
            }
            // Bounded by `ROOM`: the queue holds at most `ROOM` presses.
            for _ in 0..ROOM {
                let due = self.queue.peek().is_some_and(|p| p.at <= self.frame);
                if !due {
                    break;
                }
                if let Some(item) = self.queue.pop() {
                    self.apply_press(item, &mut snap, true);
                }
            }

            let rem = total - written;
            let seg_len = match self.queue.peek() {
                Some(next) => usize::try_from(next.at.saturating_sub(self.frame)).unwrap_or(usize::MAX).min(rem),
                None => rem,
            };
            if seg_len == 0 {
                break;
            }
            if let Some(seg) = out.get_mut(written..written + seg_len) {
                self.render_segment(seg, snap);
            }
            written += seg_len;
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: self.state,
            track: self.track_count,
            position: self.current_position(),
            cue: self.cue,
            quantize: self.quantize,
            missing: self.missing,
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.returned.pop()
    }

    fn set_rate(&mut self, rate: u32) {
        let mut snap = self.snapshot_track();
        self.apply_known_len(snap.len);

        // Rule 26: waiting presses take effect first, in order and without sound.
        // Bounded by `ROOM`.
        for _ in 0..ROOM {
            let Some(item) = self.queue.pop() else {
                break;
            };
            self.apply_press(item, &mut snap, false);
        }
        self.last_press_at = self.frame;

        let resume_pos =
            if matches!(self.state, State::Playing | State::Previewing) { Some(self.current_position()) } else { None };

        let new_rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, new_rate);
        let stop_frames = frames_in(STOP_MS, new_rate) as usize;
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, new_rate);

        self.rate = new_rate;
        self.rate_change_frame = self.frame;
        self.start_frames = start_frames;
        self.stop_frames = stop_frames;
        self.max_heard_frames = max_heard_frames;
        self.rise_start = rise(start_frames as usize);
        self.rise_stop = rise(stop_frames);
        self.fall_ring = FallRing::new(stop_frames);
        self.fall_scratch = vec![SILENCE; stop_frames.max(1)].into_boxed_slice();
        self.history = HistoryRing::new(max_heard_frames);
        self.sinc.set_rate(new_rate);
        self.ended_while_playing = None;

        if let Some(pos) = resume_pos {
            self.begin_start(pos, snap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Beats, Track};
    use std::sync::Arc;

    fn loaded_frames(rate: u32, frames: &[Frame], beats: Beats) -> Loaded {
        Loaded { track: Track::from_frames(rate, frames), beats: Arc::new(beats) }
    }

    fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
        Stamped { press, at, heard }
    }

    #[test]
    fn exact_bit_for_bit_at_same_rate() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate) as usize;
        let data: Vec<Frame> = (0..500)
            .map(|i| {
                let v = (i as f32 + 1.0) * 0.001;
                [v, -v]
            })
            .collect();
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        let mut out = vec![[f32::NAN; 2]; s + 500];
        deck.render(&mut out);

        for f in &out[..s] {
            assert_eq!(*f, SILENCE);
        }
        for i in 0..500 {
            assert_eq!(out[s + i][0].to_bits(), data[i][0].to_bits());
            assert_eq!(out[s + i][1].to_bits(), data[i][1].to_bits());
        }
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 500.0);
    }

    #[test]
    fn stop_at_same_frame_as_start_makes_no_sound() {
        let rate = 44_100;
        let data = vec![[0.8, -0.8]; 10_000];
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(10, 10, Press::Play)).unwrap();
        deck.press(stamp(10, 10, Press::Play)).unwrap();

        let mut out = vec![[f32::NAN; 2]; 1000];
        deck.render(&mut out);
        assert!(out.iter().all(|&f| f == SILENCE));
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 0.0);
    }

    #[test]
    fn cue_release_play_order_at_same_frame() {
        let rate = 44_100;
        let data = vec![[0.5, 0.5]; 20_000];

        // Play then CueUp at frame 200 -> keeps playing with no fall.
        let mut d1 = Engine::new(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d1.press(stamp(0, 0, Press::CueDown)).unwrap();
        d1.press(stamp(200, 200, Press::Play)).unwrap();
        d1.press(stamp(200, 200, Press::CueUp)).unwrap();
        let mut o1 = vec![SILENCE; 400];
        d1.render(&mut o1);
        assert_eq!(d1.status().state, State::Playing);
        assert_eq!(o1[250], [0.5, 0.5]);

        // CueUp then Play at frame 200 -> falls AND restarts from 0, so sum differs from steady 0.5.
        let mut d2 = Engine::new(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d2.press(stamp(0, 0, Press::CueDown)).unwrap();
        d2.press(stamp(200, 200, Press::CueUp)).unwrap();
        d2.press(stamp(200, 200, Press::Play)).unwrap();
        let mut o2 = vec![SILENCE; 400];
        d2.render(&mut o2);
        assert_eq!(d2.status().state, State::Playing);
        // At frame 200, old sound falls with (1 - rise[0]) > 0.49 while new start at 0 reads silence before 0.
        assert!(o2[200][0] > 0.45 && o2[200][0] < 0.5);
        // At frame 200 + S, old fall + new start both sound so sum exceeds 0.5.
        let s = frames_in(START_MS, rate) as usize;
        assert!(o2[200 + s][0] > 0.8);
    }

    #[test]
    fn pause_just_after_track_end_uses_heard_position() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = vec![[0.25, 0.25]; 100];
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut out = vec![SILENCE; (s + 110) as usize];
        deck.render(&mut out);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 100.0);

        // Press Play with heard = s + 40 (before end at s + 100) -> pauses at 40.
        deck.press(stamp(s + 110, s + 40, Press::Play)).unwrap();
        let mut out2 = vec![SILENCE; 10];
        deck.render(&mut out2);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 40.0);
    }

    #[test]
    fn cue_held_across_end_returns_on_release_and_ignores_play() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = vec![[0.25, 0.25]; 50];
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::CueDown)).unwrap();
        let mut out = vec![SILENCE; (s + 60) as usize];
        deck.render(&mut out);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 50.0);

        // Play does nothing while Cue is held at the end, even with heard before the end.
        deck.press(stamp(s + 60, s + 10, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 4]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 50.0);

        // CueUp returns to cue point 0.
        deck.press(stamp(s + 64, s + 64, Press::CueUp)).unwrap();
        deck.render(&mut [SILENCE; 4]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 0.0);
    }

    #[test]
    fn load_guard_ignores_old_presses_and_second_load_keeps_guard() {
        let rate = 44_100;
        let data = vec![[0.5, 0.5]; 10_000];
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 500]);

        // Load while playing sets guard at 500.
        deck.press(stamp(500, 500, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        // Second load while paused does not move guard from 500.
        deck.press(stamp(520, 520, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        // Play with heard = 499 < 500 is ignored.
        deck.press(stamp(530, 499, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 40]);
        assert_eq!(deck.status().state, State::Paused);

        // Play with heard = 500 is accepted (guard stayed at 500, did not move to 520).
        deck.press(stamp(540, 500, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 10]);
        assert_eq!(deck.status().state, State::Playing);
    }

    #[test]
    fn streaming_decode_start_wait_underrun_and_recovery() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);
        let (mut writer, track) = Track::new(rate, None);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        // Nothing decoded yet: waits at 0, counts missing.
        let mut out = vec![SILENCE; 200];
        deck.render(&mut out);
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().position, 0.0);
        assert_eq!(deck.status().missing, 200);
        assert!(out.iter().all(|&x| x == SILENCE));

        // Push 1 chunk (16384 frames > 50 ms): starts rising and plays up to underrun.
        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        let mut out2 = vec![SILENCE; (s + crate::CHUNK as u64 + 100) as usize];
        deck.render(&mut out2);
        // After 1 chunk, it fell over last F frames and then counted 100 missing frames.
        assert_eq!(deck.status().missing, 200 + 100);
        // The last F frames before chunk end faded down, then silence.
        assert!(out2[(s + crate::CHUNK as u64 - f) as usize][0] < 0.5);
        assert_eq!(out2[(s + crate::CHUNK as u64) as usize], SILENCE);

        // Finish track with another chunk: recovers on next block.
        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        writer.finish();
        let mut out3 = vec![SILENCE; (s + 20) as usize];
        deck.render(&mut out3);
        assert_eq!(out3[s as usize], [0.5, 0.5]);
    }

    #[test]
    fn return_slots_refuse_load_when_full() {
        let rate = 44_100;
        let data = vec![[0.1, 0.1]; 16];
        let mut deck = Engine::new(rate);
        // First load populates deck, next ROOM loads fill return queue once executed.
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.render(&mut [SILENCE; 1]);
        for i in 1..=ROOM {
            deck.press(stamp(i as u64, i as u64, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        }
        deck.render(&mut vec![SILENCE; ROOM + 1]);
        // Return queue now holds ROOM tracks; another Load must be refused unchanged.
        let extra = stamp(1000, 1000, Press::Load(loaded_frames(rate, &data, Beats::default())));
        let refused = deck.press(extra).unwrap_err();
        assert_eq!(refused.at, 1000);
        // Taking one back frees a slot.
        assert!(deck.take_back().is_some());
        deck.press(refused).unwrap();
    }

    #[test]
    fn bad_inputs_never_panic_or_make_nan() {
        let mut deck = Engine::new(0);
        deck.render(&mut []);
        let empty = loaded_frames(0, &[], Beats::default());
        deck.press(stamp(u64::MAX, u64::MAX, Press::Load(empty.clone()))).unwrap();
        deck.set_rate(0);
        deck.press(stamp(0, 999, Press::Load(empty))).unwrap();
        deck.press(stamp(0, 999, Press::Play)).unwrap();
        deck.press(stamp(0, 999, Press::CueDown)).unwrap();
        let mut out = vec![[f32::NAN; 2]; 100_000];
        deck.render(&mut out);
        assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
        assert!(deck.status().position.is_finite());

        // 1-frame track at 192 kHz on 1 Hz card.
        let one = loaded_frames(192_000, &[[0.5, -0.5]], Beats::default());
        deck.press(stamp(0, 0, Press::Load(one))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut out2 = vec![[f32::NAN; 2]; 10];
        deck.render(&mut out2);
        assert!(out2.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    }

    #[test]
    fn set_rate_applies_waiting_presses_drops_falls_and_keeps_tracks() {
        let data = vec![[0.6, -0.6]; 48_000];
        let t1 = loaded_frames(44_100, &data, Beats::default());
        let t2 = loaded_frames(44_100, &data, Beats::default());
        let mut deck = Engine::new(44_100);
        deck.press(stamp(0, 0, Press::Load(t1))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 500]);

        // Start a fall at frame 500, then queue a Load for frame 600 and call set_rate at frame 510.
        deck.press(stamp(500, 500, Press::CueDown)).unwrap();
        deck.render(&mut [SILENCE; 10]);
        deck.press(stamp(600, 600, Press::Load(t2))).unwrap();
        deck.press(stamp(600, 600, Press::Play)).unwrap();
        deck.set_rate(48_000);

        // Waiting Load ran without dropping old track; old track is available via take_back.
        assert!(deck.take_back().is_some());
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().frame, 510);

        // Old fall was dropped, so early rise frames well before frame 0 are pure silence (no ~0.6 fall tail).
        let s48 = frames_in(START_MS, 48_000) as usize;
        let mut out = vec![[f32::NAN; 2]; s48 + 10];
        deck.render(&mut out);
        assert!(out[..50].iter().all(|&f| f == SILENCE));

        // Pause with heard before rate change (510) clamps heard to 510 -> starting point 0.
        deck.press(stamp(510 + s48 as u64 + 10, 400, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 0.0);
    }

    #[test]
    fn quantize_cue_tie_end_and_shorter_real_length() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let (mut writer, track) = Track::new(rate, Some(100_000));
        writer.push(&vec![[0.2, 0.2]; crate::CHUNK]).unwrap();
        let beats = Beats::new([100.0, 200.0, 16_384.0, 20_000.0]);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(beats) }))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        // Pause at exact midpoint 150 between 100 and 200 -> earlier beat 100 wins (rule 18).
        deck.press(stamp(s + 150, s + 150, Press::Play)).unwrap();
        deck.press(stamp(s + 150, s + 150, Press::CueDown)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 151) as usize]);
        assert_eq!(deck.status().cue, 100);
        assert_eq!(deck.status().position, 100.0);

        // Play past decoded into UnderrunSilent, pause at ~19100, set cue (snaps to 20000 while len is None).
        deck.press(stamp(s + 151, s + 151, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 19_000) as usize]);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::Play)).unwrap();
        deck.press(stamp(now, now, Press::CueDown)).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().cue, 20_000);

        // Now finish track at CHUNK (16384): position becomes 16384, cue past end becomes 0 (rule 24).
        writer.finish();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().position, crate::CHUNK as f64);
        assert_eq!(deck.status().cue, 0);
    }

    #[test]
    fn underrun_fall_finishes_even_when_more_audio_arrives_mid_fall() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate);
        let (mut writer, track) = Track::new(rate, None);
        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        // Render halfway into the 10 ms underrun fall.
        let half_fall = s + crate::CHUNK as u64 - f / 2;
        let mut out1 = vec![SILENCE; half_fall as usize];
        deck.render(&mut out1);

        // Now finish the track with plenty of audio: the fall must still finish to 0 before rising back (rule 24).
        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        writer.finish();
        let mut out2 = vec![SILENCE; (f + s + 10) as usize];
        deck.render(&mut out2);

        let fall_end = (f - f / 2) as usize;
        // Last frame of fall is near 0, then rise starts from near 0 and reaches 0.5 after S frames.
        assert!(out2[fall_end - 1][0] < 0.01);
        assert!(out2[fall_end][0] < 0.01);
        assert_eq!(out2[fall_end + s as usize], [0.5, 0.5]);
        assert_eq!(deck.status().missing, 0);
    }

    #[test]
    fn pause_before_start_heard_returns_starting_point_not_old_history() {
        let rate = 44_100;
        let data = vec![[0.5, 0.5]; 50_000];
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 10_000]);

        // Cue back to 0 at frame 10000, immediately Play at 10010, then Pause at 10020 with heard = 9500.
        deck.press(stamp(10_000, 10_000, Press::CueDown)).unwrap();
        deck.press(stamp(10_010, 10_010, Press::Play)).unwrap();
        deck.press(stamp(10_020, 9_500, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 30]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 0.0);
    }

    #[test]
    fn three_hour_position_stays_exact_at_mismatched_rates() {
        let card_rate = 44_100u32;
        let file_rate = 96_000u32;
        let s = frames_in(START_MS, card_rate);
        let three_hours_out = 3 * 3600 * u64::from(card_rate);
        let got = track_pos(0.0, s + three_hours_out, s, file_rate, card_rate);
        let exact = 3.0 * 3600.0 * f64::from(file_rate);
        assert!((got - exact).abs() < 1e-3, "drift after 3 hours: {}", (got - exact).abs());
    }
}
