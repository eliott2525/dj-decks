use crate::falls::{BlendWeight, Fall, FallCtx, Falls, Weights};
use crate::history::{ExitShift, HistoryRing};
use crate::key_lock::{
    BaseVoice, Entry, OutgoingVoice, Reentry, Source, StretchPool, StretchSlot, StretchedFall, VoiceMode,
    first_mat_for_straight,
};
use crate::loops::{
    ActiveBlend, BLEND_CHUNK, Fade, Mark, PendingExit, beats_inclusive, blend_frames, jump_blend_len, lap_at_place,
    max_blend_frames, min_loop_frames, short_blend_frames, whole_beat_length, wrap_paused_pos,
};
use crate::place::{Line, Playhead, fall_before_underrun_speed, round_pause_pos};
use crate::ring::{QueuedPress, RingQueue};
use crate::sinc::{SincScratch, SincTable};
use crate::{
    Deck, Frame, HEARD_MAX, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop,
    MAX_FRAMES, MakeStretch, Press, ROOM, SILENCE, Stamped, State, Status, TEMPO_MAX, TEMPO_MS, rise,
};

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
    head: Playhead,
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
        head: Playhead,
        /// Output frame where the volume began to rise: `head.start_at()`, or the end of the last hole (rule 24).
        rise_at: u64,
        /// Output frame where a decode-underrun fall began, if one is running.
        underrun_fall: Option<u64>,
        /// Trajectory frozen when `underrun_fall` began; later tempo moves do not touch it (rule 43).
        underrun_line: Option<Line>,
    },
    /// Silent after an underrun fall finished; position and loop laps keep moving forward.
    UnderrunSilent {
        head: Playhead,
    },
}

/// Why the sound falls.
#[derive(Debug, Clone, Copy)]
enum FallCause {
    /// A press. The length of the track, if it is known.
    Stop(Option<u64>),
    /// The position reached the end of the track, which is this long.
    End(u64),
}

/// How one part of the voice falls.
#[derive(Debug, Clone, Copy)]
struct PartFall {
    behind: u64,
    blend: Option<ActiveBlend>,
    weight: Option<BlendWeight>,
    /// The output frame where its weights have ended it. `None`: it falls over the 10 ms of a stop.
    until: Option<u64>,
}

/// The real deck. Its rules are in `engine/SPEC.md` (rules 1 to 54).
#[derive(Debug)]
pub struct Engine {
    rate: u32,
    frame: u64,
    rate_change_frame: u64,
    state: State,
    track: Option<Loaded>,
    /// Real length of `track` as of the last block snapshot (rule 24), so `status()` never reads past it.
    known_len: Option<u64>,
    track_count: u64,
    position: f64,
    cue: u64,
    quantize: bool,
    tempo: f64,
    key_lock: bool,
    mark: Option<Mark>,
    looping: Option<Loop>,
    loop_seq: u32,
    /// Longest blend at a jump, in milliseconds (rule 31).
    loop_ms: f64,
    missing: u64,

    playback: Playback,
    /// Current key-lock reading mode while `playback` is `Sounding`.
    voice: VoiceMode,
    /// Grain machine slot (`0` or `1`) currently preparing for key lock, if any.
    preparing: Option<usize>,
    /// Active 10 ms fall of a stopped stretched sound, if any (at most one can exist at a time).
    stretched_fall: Option<StretchedFall>,
    /// Cue was held when the track reached its end, so releasing Cue still returns to `cue` (rule 16).
    cue_held_at_end: bool,
    /// Set when a `Playing` track auto-pauses at the end, for rule 13's late pause.
    ended_while_playing: Option<EndedInfo>,
    /// Rules 22 and 39: presses (except Cue release) with `heard < ignore_before` are ignored.
    ignore_before: u64,

    /// Last accepted press's effective `at`, so later presses never take effect before earlier ones (rule 3).
    last_press_at: u64,
    queue: RingQueue<QueuedPress>,
    pending_loads: usize,
    returned: RingQueue<Loaded>,

    start_frames: u64,
    stop_frames: usize,
    max_fall_frames: usize,
    tempo_frames: u64,
    key_lock_ready_frames: u64,
    key_lock_blend_frames: usize,
    max_heard_frames: u64,
    rise_start: Box<[f32]>,
    rise_stop: Box<[f32]>,
    falls: Falls,
    history: HistoryRing,
    sinc: SincTable,
    read_scratch: SincScratch,
    blend_scratch: Box<[Frame]>,
    make_stretch: Option<MakeStretch>,
    stretch_pool: Option<StretchPool>,
}

impl Engine {
    /// A deck without a track. `rate` is the sound card's rate. Everything the deck will ever need is reserved here.
    pub fn new(rate: u32) -> Engine {
        Engine::with_key_lock(rate, None)
    }

    /// A deck with a grain machine for key lock. Without one, the deck reads directly, also when key lock is on.
    pub fn with_key_lock(rate: u32, make: Option<MakeStretch>) -> Engine {
        let rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, rate);
        let stop_frames = frames_in(STOP_MS, rate) as usize;
        // Room for a finishing loop blend followed by its rule 29 way-back fall (up to 2 * LOOP_LONG_MS).
        let max_fall_frames = stop_frames.max(max_blend_frames(rate).saturating_mul(2));
        let tempo_frames = frames_in(TEMPO_MS, rate);
        let key_lock_ready_frames = frames_in(KEY_LOCK_READY_MS, rate);
        let key_lock_blend_frames = frames_in(KEY_LOCK_BLEND_MS, rate) as usize;
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, rate);
        let stretch_pool = make.map(|m| StretchPool::new(rate, max_fall_frames, m));
        Engine {
            rate,
            frame: 0,
            rate_change_frame: 0,
            state: State::Empty,
            track: None,
            known_len: None,
            track_count: 0,
            position: 0.0,
            cue: 0,
            quantize: false,
            tempo: 0.0,
            key_lock: false,
            mark: None,
            looping: None,
            loop_seq: 0,
            loop_ms: LOOP_MS,
            missing: 0,
            playback: Playback::None,
            voice: VoiceMode::Direct,
            preparing: None,
            stretched_fall: None,
            cue_held_at_end: false,
            ended_while_playing: None,
            ignore_before: 0,
            last_press_at: 0,
            queue: RingQueue::with_capacity(ROOM),
            pending_loads: 0,
            returned: RingQueue::with_capacity(ROOM),
            start_frames,
            stop_frames,
            max_fall_frames,
            tempo_frames,
            key_lock_ready_frames,
            key_lock_blend_frames,
            max_heard_frames,
            rise_start: rise(start_frames as usize),
            rise_stop: rise(stop_frames),
            falls: Falls::new(max_fall_frames),
            history: HistoryRing::new(max_heard_frames),
            sinc: SincTable::new(rate),
            read_scratch: SincScratch::new(),
            blend_scratch: vec![SILENCE; BLEND_CHUNK].into_boxed_slice(),
            make_stretch: make,
            stretch_pool,
        }
    }

    fn next_loop_id(&mut self) -> u32 {
        self.loop_seq = self.loop_seq.wrapping_add(1).max(1);
        self.loop_seq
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

    /// Extra lookahead in track frames needed by the grain machine when key lock is active (rule 53).
    fn extra_stretch_lookahead(&self, file_rate: u32, exact_zero: bool) -> f64 {
        let needs_machine =
            (self.key_lock && !exact_zero) || self.voice.active_slot().is_some() || self.preparing.is_some();
        if !needs_machine {
            return 0.0;
        }
        self.stretch_pool.as_ref().map_or(0.0, |pool| pool.extra_lookahead_frames(file_rate, self.rate))
    }

    /// Track frames needed ahead of position before starting or resuming after an underrun (rules 24 and 53).
    fn ready_ahead_frames(&self, file_rate: u32, max_speed: f64, exact_zero: bool) -> f64 {
        let extra = self.extra_stretch_lookahead(file_rate, exact_zero);
        let fifty_ms = frames_in(READY_MS, file_rate).max(1) as f64 + extra;
        // Also exceed one fall length + 1 frame so bad low rates cannot enter Sounding and immediately underrun.
        let min_for_fall =
            fall_before_underrun_speed(self.stop_frames, file_rate, self.rate, max_speed, exact_zero, &self.sinc)
                + extra
                + 1.0;
        fifty_ms.max(min_for_fall)
    }

    fn cancel_preparing(&mut self) {
        if let Some(slot) = self.preparing.take()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
    }

    fn release_voice_slot(&mut self) {
        if let Some(slot) = self.voice.active_slot()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
        self.voice = VoiceMode::Direct;
    }

    fn start_preparing(&mut self, since: u64, looping: Option<Loop>, base_behind: u64) {
        if self.preparing.is_some() || self.stretch_pool.is_none() {
            return;
        }
        let mut free = self.stretch_pool.as_ref().and_then(StretchPool::alloc_free);
        if free.is_none()
            && let Some(sf) = self.stretched_fall.take()
        {
            // A chained rule 29 blend fall can last up to 80 ms (> 60 ms ready time); finish its tail into the ring
            // so two grain machines are always enough.
            self.finish_stretched_fall_early(sf);
            free = self.stretch_pool.as_ref().and_then(StretchPool::alloc_free);
        }
        if let (Some(slot), Some(pool)) = (free, &mut self.stretch_pool) {
            if let Some(s) = pool.slots.get_mut(slot) {
                s.start_session(since, self.key_lock_ready_frames, looping, base_behind, self.loop_ms);
            }
            self.preparing = Some(slot);
        }
    }

    /// Sets up `self.voice` and optional preparation when entering `Playback::Sounding` (rules 49 and 53).
    fn init_voice_for_start(&mut self, head: Playhead, is_recovery: bool, file_rate: u32) {
        self.cancel_preparing();
        self.release_voice_slot();
        if !self.key_lock || self.stretch_pool.is_none() {
            self.voice = VoiceMode::Direct;
            return;
        }
        let natural_line = if head.line.exact_zero {
            head.line
        } else if is_recovery {
            let raw_now = head.line.pos_minus(0, self.frame, self.start_frames, file_rate, self.rate);
            Line::steady_one(self.frame, raw_now)
        } else {
            Line::new(head.start_at(), self.start_frames, head.start_pos(), 1.0)
        };
        self.voice = VoiceMode::Natural { line: natural_line };
        if !head.line.exact_zero {
            self.start_preparing(self.frame, self.looping, head.future_base_behind());
        }
    }

    /// Starts preparing if we are playing Natural with key lock on and tempo has just left 0% (rule 49).
    fn maybe_prepare_after_tempo_move(&mut self, pressed_at: u64, head: Playhead, underrun_fall: Option<u64>) {
        if underrun_fall.is_none()
            && self.key_lock
            && self.stretch_pool.is_some()
            && !head.line.exact_zero
            && matches!(self.voice, VoiceMode::Natural { .. })
            && self.preparing.is_none()
        {
            self.start_preparing(pressed_at, self.looping, head.future_base_behind());
        }
    }

    /// Whether the active loop's end (plus sinc reach) is already decoded (rule 37).
    fn is_loop_decoded(&self, file_rate: u32, max_speed: f64, exact_zero: bool, snap: TrackSnap) -> bool {
        self.looping.is_some_and(|lp| {
            lp.end() + self.sinc.reach_for_speed(file_rate, self.rate, max_speed, exact_zero) as f64
                <= snap.decoded as f64
        })
    }

    /// Current playback speed at `self.frame` (`0.0` when standing still).
    fn current_speed(&self) -> f64 {
        match self.state {
            State::Empty | State::Paused => 0.0,
            State::Playing | State::Previewing => match self.playback {
                Playback::None | Playback::StartWaiting { .. } => 0.0,
                Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => head.line.speed_at(self.frame),
            },
        }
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
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                head.place_at(self.frame, self.start_frames, file_rate, self.rate, self.looping)
            }
        };
        let limit = self.known_len.unwrap_or(MAX_FRAMES) as f64;
        pos.clamp(0.0, limit)
    }

    /// Enforces a newly discovered track length (rules 24 and 37).
    fn apply_known_len(&mut self, len: Option<u64>) {
        self.known_len = len;
        let Some(l) = len else {
            return;
        };
        let file_rate = self.track.as_ref().map_or(self.rate, |loaded| loaded.track.rate());
        if self.cue >= l {
            self.cue = 0;
        }
        // Rule 37: a marked start at the end or past it is forgotten.
        if let Some(mark) = self.mark
            && mark.start >= l
        {
            self.mark = None;
        }
        // Rule 37: a loop that ends more than one frame after the real length ends there, and is off if < 10 ms is left.
        let old_loop = self.looping;
        let before = self.playback;
        let mut loop_changed = false;
        if let Some(mut lp) = self.looping {
            if lp.start >= l {
                self.looping = None;
                loop_changed = true;
                if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                    head.loop_id = 0;
                }
            } else if lp.end() > l as f64 + 1.0 {
                lp.length = l as f64 - lp.start as f64;
                loop_changed = true;
                if lp.length < min_loop_frames(file_rate) {
                    self.looping = None;
                    if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                        head.loop_id = 0;
                    }
                } else {
                    self.looping = Some(lp);
                    let mut rebase_blend = false;
                    let mut rebase_now = false;
                    if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                        if let Some(b) = head.blend
                            && b.loop_id != 0
                            && b.loop_id == head.loop_id
                        {
                            rebase_blend = true;
                        } else if head.lap > 0 {
                            rebase_now = true;
                        } else {
                            head.loop_spec = lp;
                        }
                    }
                    if rebase_blend {
                        let new_id = self.next_loop_id();
                        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback
                            && let Some(b) = &mut head.blend
                        {
                            // Keep `loop_id` and `base_behind` while this blend finishes so a rule 29 Exit
                            // still knows a jump has begun, then rebase laps with `new_id` once the blend ends.
                            b.rebase_on_end = Some((new_id, lp));
                        }
                    } else if rebase_now {
                        let id = self.next_loop_id();
                        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback
                        {
                            head.start_loop(id, lp);
                        }
                    }
                }
            }
        }
        if loop_changed
            && let Playback::Sounding { head, underrun_fall: None, .. } = self.playback
            && let Playback::Sounding { head: before, .. } = before
        {
            match (self.looping, old_loop) {
                (Some(lp), _) => self.on_new_loop_key_lock(lp, head, head.future_base_behind(), file_rate),
                (None, Some(lp)) => {
                    self.on_no_loop_key_lock(lp, before, before.target_lap(), head.target_behind(), file_rate);
                }
                (None, None) => {}
            }
        }
        match self.state {
            State::Empty => {}
            State::Paused => {
                if self.position > l as f64 {
                    self.position = l as f64;
                }
                // Rule 37: a paused deck at or past the real end goes back into a loop that stayed on (rule 33).
                if let Some(lp) = self.looping {
                    let pos = self.position.max(0.0).min(MAX_FRAMES as f64) as u64;
                    let wrapped = wrap_paused_pos(pos, lp, Some(l));
                    if wrapped as f64 != self.position {
                        self.position = wrapped as f64;
                        self.ended_while_playing = None;
                    }
                }
            }
            State::Playing | State::Previewing => {
                // Rule 36: a loop ending at `l` jumps instead of pausing at the end.
                if self.looping.is_none() && self.current_position() >= l as f64 {
                    let was_heard = !matches!(self.playback, Playback::StartWaiting { .. });
                    self.finish_at_end(l, was_heard, None);
                }
            }
        }
    }

    /// Tells the grain machines about a loop that is new, or that rule 37 made shorter. Its laps count from `base`. A
    /// machine that has already read its first jump goes on as it is, and `follow_jump` takes over when the jump begins.
    fn on_new_loop_key_lock(&mut self, lp: Loop, head: Playhead, base: u64, file_rate: u32) {
        let Some(pool) = &mut self.stretch_pool else {
            return;
        };
        let blend = blend_frames(self.loop_ms, lp, file_rate, self.rate);
        let jump = lp.start.saturating_add(lp.behind(1)) as f64;
        let from_mat = first_mat_for_straight(jump, base, file_rate, self.rate).saturating_sub(blend as i64);
        let j = head.line.first_frame_at_or_after(base, jump, self.start_frames, file_rate, self.rate);
        let late = self.frame >= j.saturating_sub(blend as u64);

        if let Some(s) = self.voice.main_slot().and_then(|slot| pool.slots.get_mut(slot)) {
            if s.session.looping == Some(lp) && s.session.base_behind == base {
                // The same loop is back before its jump, so the deck makes it after all.
                s.session.cancelled = None;
            } else if !late && head.blend.is_none() && s.session.cancelled.is_none() && !s.has_read(from_mat) {
                s.set_loop(Some(lp), base, self.loop_ms, from_mat);
            }
        }
        if let Some(s) = self.preparing.and_then(|slot| pool.slots.get_mut(slot)) {
            if late || (s.session.grains_done > 0 && (s.session.base_behind != base || s.has_read(from_mat))) {
                s.start_session(self.frame, self.key_lock_ready_frames, Some(lp), base, self.loop_ms);
            } else {
                s.set_loop(Some(lp), base, self.loop_ms, from_mat);
            }
        }
    }

    /// Tells the grain machines that the deck, which was on `lap` of the loop `lp`, goes on straight on the lap `base`. A
    /// machine that has already read the next jump goes on as it is, and leaves at that jump (rule 51).
    fn on_no_loop_key_lock(&mut self, lp: Loop, before: Playhead, lap: u64, base: u64, file_rate: u32) {
        let Some(pool) = &mut self.stretch_pool else {
            return;
        };
        let next = lap.saturating_add(1);
        let jump = lp.start.saturating_add(lp.behind(next)) as f64;
        let jump = first_mat_for_straight(jump, before.base_behind, file_rate, self.rate);
        let read = |s: &StretchSlot| {
            let blend = blend_frames(s.session.blend_ms_of(next), lp, file_rate, self.rate) as i64;
            let from_mat = jump.saturating_sub(blend);
            (from_mat, before.blend.is_some() || s.has_read(from_mat))
        };
        if let Some(s) = self.voice.main_slot().and_then(|slot| pool.slots.get_mut(slot))
            && s.has_loop(Some(lp), before.base_behind)
        {
            match read(s) {
                (_, true) => s.session.cancelled = Some(next),
                (from_mat, false) => s.set_loop(None, base, self.loop_ms, from_mat),
            }
        }
        if let Some(s) = self.preparing.and_then(|slot| pool.slots.get_mut(slot)) {
            match read(s) {
                (_, true) if s.session.grains_done > 0 => {
                    s.start_session(self.frame, self.key_lock_ready_frames, None, base, self.loop_ms);
                }
                (from_mat, _) => s.set_loop(None, base, self.loop_ms, from_mat),
            }
        }
    }

    /// Auto-pauses when playback reaches the end of the track (rules 12, 13 and 16). What still sounds falls: the lap
    /// that a way back leaves (rule 29), and what key lock plays (rule 54).
    fn finish_at_end(&mut self, len: u64, was_heard: bool, explicit_end_frame: Option<u64>) {
        let was_previewing = self.state == State::Previewing;
        let ended = if self.state == State::Playing && was_heard {
            match self.playback {
                Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                    let end_frame = match explicit_end_frame {
                        Some(frame) => frame,
                        None => {
                            // After a hole at the end, the length can become known after the place passed it.
                            // Search recorded history (which includes all tempo moves in the last second) for the exact
                            // crossing, never earlier than `head.voice_since`.
                            let len_f = len as f64;
                            if self.frame == 0 || self.history.get(self.frame - 1).pos < len_f {
                                self.frame
                            } else {
                                let min_f = self
                                    .frame
                                    .saturating_sub(self.max_heard_frames)
                                    .max(self.rate_change_frame)
                                    .max(head.start_at().saturating_add(self.start_frames))
                                    .max(head.voice_since)
                                    .min(self.frame);
                                let mut lo = min_f;
                                let mut hi = self.frame;
                                // History holds at most 1 second (<= 1_000_000 frames), so 24 bisections always finish.
                                for _ in 0..24 {
                                    if hi <= lo {
                                        break;
                                    }
                                    let mid = lo + (hi - lo) / 2;
                                    if self.history.get(mid).pos < len_f {
                                        lo = mid + 1;
                                    } else {
                                        hi = mid;
                                    }
                                }
                                lo
                            }
                        }
                    };
                    Some(EndedInfo { end_frame, head })
                }
                Playback::None | Playback::StartWaiting { .. } => None,
            }
        } else {
            None
        };
        if was_heard {
            self.begin_fall(FallCause::End(len));
        }
        self.cancel_preparing();
        self.release_voice_slot();
        self.state = State::Paused;
        self.position = len as f64;
        self.playback = Playback::None;
        self.cue_held_at_end = was_previewing;
        self.ended_while_playing = ended;
    }

    /// Computes the paused position for rule 10.
    fn pause_position_at(&self, heard: u64, head: Playhead, len: Option<u64>) -> u64 {
        let start_heard_at = head.start_at().saturating_add(self.start_frames);
        let raw = if heard < start_heard_at {
            head.start_pos()
        } else if heard == self.frame {
            self.current_position()
        } else {
            self.history.get(heard).pos
        };
        round_pause_pos(raw, len)
    }

    /// Track frame heard at `heard` while `Playing` or `Previewing` (rules 10, 27, 28).
    fn heard_playing_pos(&self, heard: u64, len: Option<u64>) -> u64 {
        match self.playback {
            Playback::StartWaiting { start_pos } => round_pause_pos(start_pos, len),
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                self.pause_position_at(heard, head, len)
            }
            Playback::None => round_pause_pos(self.position, len),
        }
    }

    /// Rule 34: each time the position goes to the cue point, keep the loop only if `cue` is more than one frame before
    /// `start + O(1)`.
    fn check_loop_at_cue(&mut self) {
        if let Some(lp) = self.looping
            && self.cue.saturating_add(1) >= lp.start.saturating_add(lp.behind(1))
        {
            self.looping = None;
            self.mark = None;
        }
    }

    /// Starts playback from `start_pos` at `self.frame`, waiting for 50 ms if still decoding (rules 4, 24, 37, 42).
    fn begin_start(&mut self, start_pos: f64, snap: TrackSnap) {
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        if let Some(l) = snap.len
            && start_pos >= l as f64
            && self.looping.is_none()
        {
            self.finish_at_end(l, false, None);
            return;
        }
        let start_speed = 1.0 + self.tempo;
        let exact_zero = self.tempo == 0.0 && start_pos.fract() == 0.0;
        let ready_ahead = self.ready_ahead_frames(file_rate, start_speed, exact_zero);
        if snap.len.is_some()
            || self.is_loop_decoded(file_rate, start_speed, exact_zero, snap)
            || start_pos + ready_ahead <= snap.decoded as f64
        {
            let (loop_id, loop_spec) = match self.looping {
                Some(lp) => (self.next_loop_id(), lp),
                None => (0, Loop { start: 0, length: 0.0 }),
            };
            let head = Playhead::new(self.frame, self.start_frames, start_pos, start_speed, loop_id, loop_spec);
            self.playback = Playback::Sounding { head, rise_at: self.frame, underrun_fall: None, underrun_line: None };
            self.init_voice_for_start(head, false, file_rate);
        } else {
            self.cancel_preparing();
            self.release_voice_slot();
            self.playback = Playback::StartWaiting { start_pos };
        }
    }

    /// Adds a fall that reads the track along `line`. It ends early when the track, `track_len` long, ends first.
    #[allow(clippy::too_many_arguments)]
    fn push_track_fall(
        &mut self,
        line: Line,
        part: PartFall,
        weights: Weights,
        rise_at: u64,
        underrun_fall: Option<u64>,
        track_len: Option<u64>,
        file_rate: u32,
    ) {
        let mut len = self.fall_frames(part.until, underrun_fall);
        // Cut the fall only after both voices of any running blend have passed the end of the track (rules 8 and 35).
        if let Some(l) = track_len {
            let latest = part.blend.map_or(part.behind, |b| b.old_behind.max(b.new_behind));
            len = line.frames_until_end(latest, self.frame, self.start_frames, file_rate, self.rate, l, len);
        }
        if len == 0 {
            return;
        }
        let fall = Fall {
            line,
            behind: part.behind,
            blend: part.blend,
            weights,
            rise_at,
            underrun_fall,
            stop_at: part.until.is_none().then_some(self.frame),
            end: self.frame.saturating_add(len as u64),
            leaving: false,
        };
        let mut ctx = FallCtx {
            frame: self.frame,
            rate: self.rate,
            start_frames: self.start_frames,
            rise_start: &self.rise_start,
            rise_stop: &self.rise_stop,
            track: self.track.as_ref(),
            sinc: &self.sinc,
            read_scratch: &mut self.read_scratch,
            blend_scratch: &mut self.blend_scratch,
        };
        self.falls.push(fall, &mut ctx);
    }

    /// Output frames that a fall lasts: until `until`, or 10 ms. A fall of rule 24 that already goes on ends it earlier.
    fn fall_frames(&self, until: Option<u64>, underrun_fall: Option<u64>) -> usize {
        let since = |from: u64, to: u64| usize::try_from(to.saturating_sub(from)).unwrap_or(usize::MAX);
        let len = until.map_or(self.stop_frames, |end| since(self.frame, end));
        match underrun_fall {
            Some(start) => len.min(self.stop_frames.saturating_sub(since(start, self.frame))),
            None => len,
        }
    }

    /// Lets grain machine `slot` fall (rules 5, 29, 43 and 54).
    fn push_stretched_fall(
        &mut self,
        slot: usize,
        line: Line,
        until: Option<u64>,
        weights: Weights,
        rise_at: u64,
        underrun_fall: Option<u64>,
    ) {
        let len = self.fall_frames(until, underrun_fall).min(self.max_fall_frames);
        if len == 0 {
            if let Some(pool) = &mut self.stretch_pool {
                pool.release(slot);
            }
            return;
        }
        // Finish any previous stretched fall early if one remained (e.g. overlapping an 80 ms chained fall).
        if let Some(prev) = self.stretched_fall.take() {
            self.finish_stretched_fall_early(prev);
        }
        self.stretched_fall = Some(StretchedFall {
            slot,
            line,
            weights,
            rise_at,
            underrun_fall,
            stop_at: until.is_none().then_some(self.frame),
            end: self.frame.saturating_add(len as u64),
            leaving: false,
        });
    }

    /// What sounds now begins to fall (rules 5, 6, 29, 35, 43 and 54).
    fn begin_fall(&mut self, cause: FallCause) {
        self.cancel_preparing();
        let file_rate = self.track.as_ref().map(|loaded| loaded.track.rate());
        let (Playback::Sounding { head, rise_at, underrun_fall, underrun_line }, Some(file_rate)) =
            (self.playback, file_rate)
        else {
            self.release_voice_slot();
            return;
        };
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.frame == rise_at {
            self.release_voice_slot();
            return;
        }
        let deck_line = underrun_line.unwrap_or(head.line);
        let blend = head.blend.filter(|b| self.frame < b.end_frame());
        let machine_is_voice = self.voice.main_slot().is_some();
        let parts = self.voice.parts(deck_line);
        self.voice = VoiceMode::Direct;
        let track_len = match cause {
            FallCause::Stop(len) => len,
            FallCause::End(len) => Some(len),
        };
        for part in parts.into_iter().flatten() {
            let fall = match cause {
                FallCause::Stop(_) => PartFall {
                    behind: if let Source::Lap { behind, .. } = part.source { behind } else { head.target_behind() },
                    blend: if let Source::Deck { .. } = part.source { blend } else { None },
                    weight: None,
                    until: None,
                },
                FallCause::End(len) => {
                    self.part_fall_at_end(part.source, head, blend, deck_line, machine_is_voice, len, file_rate)
                }
            };
            let weights = fall.weight.map_or(part.weights, |w| part.weights.with(w));
            match part.source {
                Source::Deck { line } | Source::Lap { line, .. } => {
                    self.push_track_fall(line, fall, weights, rise_at, underrun_fall, track_len, file_rate);
                }
                Source::Machine { slot, .. } => {
                    self.push_stretched_fall(slot, deck_line, fall.until, weights, rise_at, underrun_fall);
                }
            }
        }
    }

    /// How one part of the voice falls when the position reaches the end of the track. The lap of the position is over
    /// then. Another lap can still sound, and it falls as in the blend that it belongs to (rule 29).
    #[allow(clippy::too_many_arguments)]
    fn part_fall_at_end(
        &self,
        source: Source,
        head: Playhead,
        blend: Option<ActiveBlend>,
        deck_line: Line,
        machine_is_voice: bool,
        track_len: u64,
        file_rate: u32,
    ) -> PartFall {
        let stop = |behind| PartFall { behind, blend: None, weight: None, until: None };
        let last_lap = head.target_behind();
        if let Source::Machine { leaves: until @ Some(_), .. } = source {
            return PartFall { until, ..stop(last_lap) };
        }
        let Some(b) = blend else {
            return stop(if let Source::Lap { behind, .. } = source { behind } else { last_lap });
        };
        let blend_end = b.end_frame();
        if b.guard_start.is_none() {
            // After a hole the other lap doesn't sound any more (rule 37).
            if b.alone && matches!(source, Source::Deck { .. }) {
                return PartFall { until: Some(self.frame), ..stop(last_lap) };
            }
            // A way back, whose lap is the one that is over.
            let (behind, weight) = if b.fade.back.is_some() {
                (b.new_behind, BlendWeight::New(b.fade))
            } else {
                (b.old_behind, BlendWeight::Old(b.fade))
            };
            return match source {
                Source::Deck { .. } => PartFall { behind, blend: None, weight: Some(weight), until: Some(blend_end) },
                // Its own weight already has the way back in it.
                Source::Lap { behind: lap, .. } if lap == b.new_behind && b.fade.back.is_some() => {
                    PartFall { until: Some(blend_end), ..stop(lap) }
                }
                Source::Lap { behind: lap, .. } => stop(lap),
                // The machine didn't know the way back, so it plays the lap that is left.
                Source::Machine { .. } if machine_is_voice => {
                    let rest = usize::try_from(blend_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                    let weight = Some(BlendWeight::Old(Fade::new(self.frame, rest)));
                    PartFall { weight, until: Some(blend_end), ..stop(last_lap) }
                }
                Source::Machine { .. } => stop(last_lap),
            };
        }
        // The jump of a loop that is off now. Its blend goes on, and then the new lap falls as in a way back.
        let rise_end = deck_line.start_at.saturating_add(self.start_frames).min(deck_line.anchor_frame);
        let new_at_end =
            deck_line.pos_minus(b.new_behind, blend_end.max(rise_end), self.start_frames, file_rate, self.rate);
        let fall_len = head.pending_exit.map_or(b.fade.len, |pe| pe.blend_len);
        let falls = new_at_end < track_len as f64 && fall_len > 0;
        let weight = falls.then(|| BlendWeight::Old(Fade::new(blend_end, fall_len)));
        let until = Some(if falls { blend_end.saturating_add(fall_len as u64) } else { blend_end });
        match source {
            Source::Deck { .. } => PartFall { behind: b.new_behind, blend: Some(b), weight, until },
            Source::Lap { behind, .. } if behind == b.new_behind => PartFall { behind, blend: None, weight, until },
            Source::Lap { behind, .. } => stop(behind),
            Source::Machine { .. } if falls => PartFall { behind: last_lap, blend: None, weight, until },
            Source::Machine { .. } => stop(last_lap),
        }
    }

    /// If a waiting way back of rule 29 lands at or past `snap.len`, pauses at the end at once and lets the old lap fall
    /// as in a blend.
    fn end_on_way_back_if_past_end(&mut self, pe: PendingExit, snap: TrackSnap) -> bool {
        let Some(l) = snap.len else {
            return false;
        };
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return false;
        };
        let Playback::Sounding { head, .. } = &mut self.playback else {
            return false;
        };
        if head.voice_place_at(pe.target_behind, self.frame, self.start_frames, file_rate, self.rate) < l as f64 {
            return false;
        }
        head.begin_way_back(self.frame, pe);
        self.history.push_shift(ExitShift { until: self.frame, ..pe.undone });
        self.finish_at_end(l, true, Some(self.frame));
        true
    }

    /// Renders `n` frames of `sf` into `pool.fall_scratch[..n]` and applies start/stop/blend/underrun envelopes.
    fn render_stretched_fall_into(&mut self, sf: StretchedFall, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let Some(pool) = &mut self.stretch_pool else {
            return 0;
        };
        let track = if sf.leaving { self.falls.leaving_track() } else { self.track.as_ref() };
        let Some(loaded) = track else {
            return 0;
        };
        let count = n.min(pool.fall_scratch.len());
        let Some(slot) = pool.slots.get_mut(sf.slot) else {
            return 0;
        };
        let Some(buf) = pool.fall_scratch.get_mut(..count) else {
            return 0;
        };
        slot.render_frames(
            self.frame,
            &loaded.track,
            &sf.line,
            self.rate,
            &self.sinc,
            &mut self.read_scratch,
            &mut self.blend_scratch,
            buf,
        );
        let at = |curve: &[f32], since: u64, i: usize| {
            let from = usize::try_from(self.frame.saturating_sub(since)).unwrap_or(usize::MAX);
            curve.get(from.saturating_add(i)).copied().unwrap_or(1.0)
        };
        for (i, sample) in buf.iter_mut().enumerate() {
            let mut gain = at(&self.rise_start, sf.rise_at, i);
            if let Some(stop_at) = sf.stop_at {
                gain *= 1.0 - at(&self.rise_stop, stop_at, i);
            }
            gain *= sf.weights.gain_at(self.frame.saturating_add(i as u64));
            if let Some(fall_start) = sf.underrun_fall {
                gain *= 1.0 - at(&self.rise_stop, fall_start, i);
            }
            sample[0] *= gain;
            sample[1] *= gain;
        }
        count
    }

    /// Finishes `sf` immediately into `self.falls`' ring and releases its grain machine slot.
    fn finish_stretched_fall_early(&mut self, sf: StretchedFall) {
        let rest = usize::try_from(sf.end.saturating_sub(self.frame)).unwrap_or(usize::MAX).min(self.max_fall_frames);
        let made = self.render_stretched_fall_into(sf, rest);
        if let Some(pool) = &mut self.stretch_pool {
            if let Some(samples) = pool.fall_scratch.get(..made) {
                self.falls.add_to_ring(samples);
            }
            pool.release(sf.slot);
        }
    }

    /// Adds every fall (stretched and direct) to `out`, whose first frame is `self.frame`.
    fn add_falls(&mut self, out: &mut [Frame]) {
        if let Some(sf) = self.stretched_fall {
            let rest = usize::try_from(sf.end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
            let n = rest.min(out.len()).min(self.max_fall_frames);
            let made = self.render_stretched_fall_into(sf, n);
            if let Some(pool) = &mut self.stretch_pool {
                if let Some(samples) = pool.fall_scratch.get(..made) {
                    for (sum, one) in out.iter_mut().zip(samples) {
                        sum[0] += one[0];
                        sum[1] += one[1];
                    }
                }
                if n == rest {
                    pool.release(sf.slot);
                    self.stretched_fall = None;
                }
            }
        }
        let keep_leaving = self.stretched_fall.is_some_and(|sf| sf.leaving);
        let mut ctx = FallCtx {
            frame: self.frame,
            rate: self.rate,
            start_frames: self.start_frames,
            rise_start: &self.rise_start,
            rise_stop: &self.rise_stop,
            track: self.track.as_ref(),
            sinc: &self.sinc,
            read_scratch: &mut self.read_scratch,
            blend_scratch: &mut self.blend_scratch,
        };
        self.falls.add_to(out, keep_leaving, &mut ctx, &mut self.returned);
    }

    /// Handles `Press::LoopIn` (rule 27).
    fn apply_loop_in(&mut self, heard: u64, snap: TrackSnap) {
        if self.looping.is_some() {
            return;
        }
        let Some(loaded) = &self.track else {
            return;
        };
        if self.state == State::Empty || (self.state == State::Paused && self.is_at_end(snap.len)) {
            return;
        }
        let place = match self.state {
            State::Playing | State::Previewing => self.heard_playing_pos(heard, snap.len),
            State::Paused => round_pause_pos(self.position, snap.len),
            State::Empty => return,
        };
        let (start, exact) = if self.quantize
            && let Some(beat) = loaded.beats.nearest(place as f64, snap.len)
        {
            let mut whole = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
            if let Some(l) = snap.len
                && l > 0
            {
                whole = whole.min(l - 1);
            }
            (whole, beat)
        } else {
            (place, place as f64)
        };
        self.mark = Some(Mark { start, exact });
        self.cue = start;
        if self.state == State::Paused {
            self.position = start as f64;
        }
    }

    /// The blend between two ways of reading, from now on (rules 49 and 50).
    fn key_lock_fade(&self) -> Fade {
        Fade::new(self.frame, self.key_lock_blend_frames)
    }

    /// Rule 51: a new natural sound takes over from the playing grain machine during `fade`, and is on the line where that
    /// ends. The other machine gets ready from `until` on, on the lap `new_base_behind`. `before` is where the deck read
    /// until now. `lap` is where it jumps to, or `None` for no jump.
    fn reenter_natural(
        &mut self,
        before: Playhead,
        lap: Option<u64>,
        fade: Fade,
        until: u64,
        new_base_behind: u64,
        file_rate: u32,
    ) {
        let Playback::Sounding { rise_at, .. } = self.playback else {
            return;
        };
        let (slot, entry) = match self.voice {
            VoiceMode::Stretched { slot } => (slot, None),
            VoiceMode::ToStretched(entry) => (entry.slot, Some(entry)),
            _ => return,
        };
        self.cancel_preparing();
        let end = fade.end_frame();
        let line = Line::steady_one(end, before.line.pos_minus(0, end, self.start_frames, file_rate, self.rate));
        if fade.len == 0 {
            if let Some(pool) = &mut self.stretch_pool {
                pool.release(slot);
            }
            self.voice = VoiceMode::Natural { line };
        } else {
            if let Some(entry) = entry {
                // The machine was still coming in. What it was replacing goes on falling, or it would click.
                let from = match entry.from {
                    BaseVoice::Direct => before.line,
                    BaseVoice::Natural { line } => line,
                };
                let part = PartFall {
                    behind: before.target_behind(),
                    blend: before.blend,
                    weight: None,
                    until: Some(entry.fade.end_frame()),
                };
                let weights = Weights::default().with(BlendWeight::Old(entry.fade)).with(BlendWeight::Old(fade));
                self.push_track_fall(from, part, weights, rise_at, None, self.known_len, file_rate);
            }
            let entry = entry.map(|e| e.fade);
            self.voice = VoiceMode::Reenter(Reentry { slot, entry, line, lap, fade, until });
        }
        if self.key_lock {
            self.start_preparing(until, self.looping, new_base_behind);
        }
    }

    /// Rule 51: the deck has just begun to jump, from `before` to `head`. A grain machine that has the jump in its material
    /// goes on. If not, it plays the old sound of the blend, and the new one is natural.
    fn follow_jump(&mut self, before: Playhead, head: Playhead, file_rate: u32, snap: TrackSnap) {
        let Some(pool) = &mut self.stretch_pool else {
            return;
        };
        let Some(slot) = self.voice.main_slot() else {
            // A way back: a machine that gets ready has the loop in its material, so it begins again.
            if self.looping.is_none()
                && let Some(s) = self.preparing.and_then(|slot| pool.slots.get_mut(slot))
            {
                s.start_session(self.frame, self.key_lock_ready_frames, None, head.base_behind, self.loop_ms);
            }
            // A machine that stays after a way back is on the lap before this jump, so it leaves as soon as it can.
            if let VoiceMode::Reenter(Reentry { slot, fade: Fade { back: Some(_), .. }, .. }) = self.voice
                && let Some(s) = pool.slots.get_mut(slot)
            {
                s.set_loop(None, s.session.base_behind, self.loop_ms, i64::MAX);
                s.session.cancelled = Some(0);
            }
            return;
        };
        let joined = pool.slots.get(slot).is_some_and(|s| s.has_loop(self.looping, head.base_behind));
        if joined {
            return;
        }
        let (lap, mut fade) = match head.blend {
            Some(b) => (b.dest_behind(), b.fade.back.map_or(b.fade, |(start, len)| Fade::new(start, len))),
            None => (head.behind, Fade::new(self.frame, 0)),
        };
        if self.looping.is_some() && snap.len.is_none() {
            // Rule 31: the old lap may run out of decoded file. The machine reads further ahead than the lap itself, so
            // for it that comes earlier. The laps of the deck don't change (rule 48).
            let ahead = pool.extra_lookahead_frames(file_rate, self.rate);
            let rest = before.frames_until_file_end(
                before.behind,
                self.frame,
                self.start_frames,
                file_rate,
                self.rate,
                &self.sinc,
                ahead,
                None,
                snap.decoded,
                fade.len,
            );
            if rest >= short_blend_frames(self.rate) {
                fade.len = rest;
            }
        }
        // The natural sound stays on its lap until the blend of the deck is over too.
        let until = head.blend.map_or(self.frame, |b| b.end_frame()).max(fade.end_frame());
        self.reenter_natural(before, Some(lap), fade, until, head.base_behind, file_rate);
    }

    /// Rule 51: lets the playing grain machine leave where a jump that was cancelled would have been. The blend is the one
    /// that the jump would have had. Gives the output frames until then.
    fn step_cancelled_jump(&mut self, head: Playhead, file_rate: u32, snap: TrackSnap, rem: usize) -> usize {
        let now = self.frame;
        let (Some(slot), Some(pool), None) = (self.voice.main_slot(), &self.stretch_pool, head.blend) else {
            return rem;
        };
        let Some(s) = pool.slots.get(slot) else {
            return rem;
        };
        let (left, len) = if let Some(lap) = s.session.cancelled {
            let (due, len) = s.session.looping.map_or((now, self.key_lock_blend_frames), |lp| {
                let jump = lp.start.saturating_add(lp.behind(lap)) as f64;
                let base = s.session.base_behind;
                let j = head.line.first_frame_at_or_after(base, jump, self.start_frames, file_rate, self.rate);
                let blend = blend_frames(s.session.blend_ms_of(lap), lp, file_rate, self.rate);
                let len = jump_blend_len(now, j, blend, short_blend_frames(self.rate));
                (j.saturating_sub(blend as u64), len)
            });
            (usize::try_from(due.saturating_sub(now)).unwrap_or(usize::MAX), len)
        } else if self.looping.is_some() && snap.len.is_none() && !s.has_loop(self.looping, head.base_behind) {
            // The loop is decoded, but this machine reads on after its end. It leaves before that part runs out.
            let left = head.frames_until_underrun(
                head.behind,
                now,
                self.start_frames,
                self.stop_frames.max(self.key_lock_blend_frames),
                file_rate,
                self.rate,
                &self.sinc,
                pool.extra_lookahead_frames(file_rate, self.rate),
                snap.decoded,
                rem,
            );
            (left, self.key_lock_blend_frames)
        } else {
            return rem;
        };
        if left == 0 {
            let fade = Fade::new(now, len);
            self.reenter_natural(head, None, fade, fade.end_frame(), head.base_behind, file_rate);
            return rem;
        }
        rem.min(left)
    }

    /// Tells the grain machines about a new length of the blend.
    fn on_loop_blend_key_lock(&mut self) {
        let (Some(loaded), Some(pool)) = (&self.track, &mut self.stretch_pool) else {
            return;
        };
        for slot in [self.voice.main_slot(), self.preparing].into_iter().flatten() {
            if let Some(s) = pool.slots.get_mut(slot) {
                s.set_blend(self.loop_ms, loaded.track.rate(), self.rate);
            }
        }
    }

    /// Handles `Press::LoopOut` (rules 28, 33 and 51).
    fn apply_loop_out(&mut self, heard: u64, snap: TrackSnap) {
        if self.looping.is_some() {
            return;
        }
        let (Some(mark), Some(loaded)) = (self.mark, &self.track) else {
            return;
        };
        let file_rate = loaded.track.rate();
        let place = match self.state {
            State::Playing | State::Previewing => self.heard_playing_pos(heard, snap.len) as f64,
            State::Paused => self.position,
            State::Empty => return,
        };
        let beat_slice = if self.quantize { beats_inclusive(&loaded.beats, snap.len) } else { &[] };
        let length = if beat_slice.len() >= 2 {
            let Some(mut len) = whole_beat_length(beat_slice, mark, place, snap.len) else {
                return;
            };
            if snap.len.is_none() {
                len = len.min(MAX_FRAMES as f64 - mark.start as f64);
            }
            len
        } else {
            let mut len = place - mark.exact;
            if let Some(l) = snap.len {
                if mark.start as f64 + len > l as f64 + 1.0 {
                    len = l as f64 - mark.start as f64;
                }
            } else {
                len = len.min(MAX_FRAMES as f64 - mark.start as f64);
            }
            len
        };
        if !length.is_finite() || length < min_loop_frames(file_rate) {
            return;
        }
        let lp = Loop { start: mark.start, length };
        self.looping = Some(lp);
        self.mark = None;
        if self.state == State::Paused {
            let wrapped = wrap_paused_pos(self.position.max(0.0).min(MAX_FRAMES as f64) as u64, lp, snap.len);
            if wrapped as f64 != self.position {
                self.position = wrapped as f64;
                self.ended_while_playing = None;
            }
        } else {
            let id = self.next_loop_id();
            let mut sounding_head = None;
            if let Playback::Sounding { head, underrun_fall, .. } = &mut self.playback {
                head.start_loop(id, lp);
                if underrun_fall.is_none() {
                    sounding_head = Some(*head);
                }
            } else if let Playback::UnderrunSilent { head } = &mut self.playback {
                head.start_loop(id, lp);
            }
            if let Some(head) = sounding_head {
                self.on_new_loop_key_lock(lp, head, head.base_behind, file_rate);
            }
        }
    }

    /// Handles `Press::LoopExit` (rules 29 and 51).
    fn apply_loop_exit(&mut self, heard: u64, snap: TrackSnap) {
        self.mark = None;
        let Some(lp) = self.looping.take() else {
            return;
        };
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let b_len = blend_frames(self.loop_ms, lp, file_rate, self.rate);
        let start_frames = self.start_frames;
        let card_rate = self.rate;
        let now = self.frame;

        let mut heads = None;
        let mut jumped = false;
        let mut new_shift = None;
        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
            head.finish_blend_if_done(now);
            let before = *head;
            let target_lap = head.target_lap();
            let current_id = head.loop_id;
            let heard_lap = if target_lap == 0 || heard < head.start_at().saturating_add(start_frames) {
                0
            } else {
                let h = if heard == now {
                    head.heard_at(now, start_frames, file_rate, card_rate)
                } else {
                    self.history.get(heard)
                };
                if h.loop_id == current_id { u64::from(h.lap) } else { 0 }
            };
            // The laps count as `loop_spec` says, also when the real length has just made the loop shorter.
            let counted = head.loop_spec;
            let undone = ExitShift { until: now, loop_id: current_id, lp: counted, target_lap: heard_lap };
            if heard_lap < target_lap {
                if let Some(b) = &mut head.blend
                    && b.loop_id != 0
                    && b.loop_id == current_id
                    && b.old_lap == heard_lap
                {
                    let rest = usize::try_from(b.end_frame().saturating_sub(now)).unwrap_or(usize::MAX);
                    let len = rest.max(short_blend_frames(card_rate));
                    new_shift = Some(undone);
                    head.base_behind = b.old_behind;
                    if b.alone {
                        // The new lap sounds alone already (rule 37), so there is nothing to multiply.
                        *b = ActiveBlend {
                            old_behind: b.new_behind,
                            new_behind: b.old_behind,
                            old_lap: b.new_lap,
                            new_lap: 0,
                            fade: Fade::new(now, len),
                            alone: false,
                            ..*b
                        };
                    } else {
                        b.fade.back = Some((now, len));
                    }
                    b.loop_id = 0;
                    b.guard_start = None;
                    b.rebase_on_end = None;
                    head.voice_since = now;
                    head.lap = 0;
                    jumped = true;
                } else {
                    let target_behind = head.base_behind.saturating_add(counted.behind(heard_lap));
                    let pe = PendingExit { target_behind, blend_len: b_len, left: lp, undone };
                    if head.blend.is_some() {
                        head.pending_exit = Some(pe);
                    } else {
                        head.begin_way_back(now, pe);
                        new_shift = Some(undone);
                        jumped = true;
                    }
                }
            } else if head.blend.is_none() {
                head.base_behind = head.behind;
                head.lap = 0;
            }
            head.loop_id = 0;
            heads = Some((before, *head));
        }
        if let Some(shift) = new_shift {
            self.history.push_shift(shift);
        }

        // Rules 3 and 29: if turning off the loop (or starting the way back) puts the deck at or past the real end,
        // pause at the end at once so a later press at the same frame sees a paused deck at EOF.
        if matches!(self.state, State::Playing | State::Previewing)
            && let Some(l) = snap.len
            && self.current_position() >= l as f64
        {
            let was_heard = !matches!(self.playback, Playback::StartWaiting { .. });
            self.finish_at_end(l, was_heard, Some(now));
            return;
        }
        if let Some((before, head)) = heads {
            self.on_loop_exit_key_lock(lp, before, head, jumped, file_rate, snap);
        }
    }

    /// Updates active/preparing grain machines after an Exit that took the deck from `before` to `head` (rule 51).
    fn on_loop_exit_key_lock(
        &mut self,
        lp: Loop,
        before: Playhead,
        head: Playhead,
        jumped: bool,
        file_rate: u32,
        snap: TrackSnap,
    ) {
        if self.stretch_pool.is_none() {
            return;
        }
        // The jump that is turned back wasn't in the material either, so the machine still plays the lap that comes back.
        // It goes on, and only the new lap leaves again.
        if jumped
            && let Some(b) = head.blend
            && let VoiceMode::Reenter(reentry) = &mut self.voice
            && b.fade.back.is_some()
            && reentry.lap == Some(b.new_behind)
        {
            reentry.fade.back = b.fade.back;
            // The machine stays, so it must be completely there.
            reentry.until = b.end_frame().max(reentry.entry.map_or(0, |entry| entry.end_frame()));
            let slot = reentry.slot;
            self.cancel_preparing();
            if let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(slot))
                && s.session.cancelled.is_none()
                && (s.session.looping.is_some() || s.session.base_behind != b.old_behind)
            {
                s.set_loop(None, b.old_behind, self.loop_ms, i64::MIN);
            }
            return;
        }
        // A sound that falls because of rule 24 goes on as it is. A way back that waits comes to `follow_jump` later.
        if !matches!(self.playback, Playback::Sounding { underrun_fall: None, .. }) || head.pending_exit.is_some() {
            return;
        }
        if jumped {
            self.follow_jump(before, head, file_rate, snap);
            return;
        }

        self.on_no_loop_key_lock(lp, before, before.target_lap(), head.target_behind(), file_rate);
    }

    /// Applies one press at `self.frame`. `with_fall` is false during `set_rate` (rule 26).
    fn apply_press(&mut self, item: QueuedPress, snap: &mut TrackSnap, with_fall: bool) {
        let heard = self.clamp_heard(item.heard, self.frame);
        match item.press {
            Press::Quantize(on) => {
                self.quantize = on;
            }
            Press::Load(loaded) => {
                self.pending_loads = self.pending_loads.saturating_sub(1);
                let plays = matches!(self.state, State::Playing | State::Previewing);
                // A Cue that is still held after the end belongs to the old track too.
                if plays || self.cue_held_at_end {
                    self.ignore_before = self.frame;
                }
                // A second load within 10 ms finishes any leaving stretched fall early so the old track can go back.
                if let Some(sf) = self.stretched_fall
                    && sf.leaving
                {
                    self.stretched_fall = None;
                    self.finish_stretched_fall_early(sf);
                }
                if plays && with_fall {
                    self.begin_fall(FallCause::Stop(snap.len));
                } else {
                    self.cancel_preparing();
                    self.release_voice_slot();
                }
                if let Some(sf) = &mut self.stretched_fall {
                    sf.leaving = true;
                }
                let keep_leaving = self.stretched_fall.is_some_and(|sf| sf.leaving);
                let same_track = self.track.as_ref().is_some_and(|old| old.track.same(&loaded.track));
                if let Some(old) = self.track.replace(loaded) {
                    let mut ctx = FallCtx {
                        frame: self.frame,
                        rate: self.rate,
                        start_frames: self.start_frames,
                        rise_start: &self.rise_start,
                        rise_stop: &self.rise_stop,
                        track: self.track.as_ref(),
                        sinc: &self.sinc,
                        read_scratch: &mut self.read_scratch,
                        blend_scratch: &mut self.blend_scratch,
                    };
                    self.falls.send_away(old, keep_leaving, &mut ctx, &mut self.returned);
                }
                if !same_track {
                    *snap = self.snapshot_track();
                }
                self.known_len = snap.len;
                self.track_count = self.track_count.saturating_add(1);
                self.state = State::Paused;
                self.position = 0.0;
                self.cue = 0;
                self.mark = None;
                self.looping = None;
                self.playback = Playback::None;
                self.cue_held_at_end = false;
                self.ended_while_playing = None;
                self.history.clear_shifts();
            }
            Press::Play => {
                if heard < self.ignore_before {
                    return;
                }
                match self.state {
                    State::Empty => {}
                    State::Playing => {
                        if with_fall {
                            self.begin_fall(FallCause::Stop(snap.len));
                        } else {
                            self.cancel_preparing();
                            self.release_voice_slot();
                        }
                        let mut new_pos = self.heard_playing_pos(heard, snap.len);
                        if let Some(lp) = self.looping {
                            new_pos = wrap_paused_pos(new_pos, lp, snap.len);
                        }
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
                                let new_pos = self.pause_position_at(heard, ended.head, snap.len);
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
                        if with_fall {
                            self.begin_fall(FallCause::Stop(snap.len));
                        } else {
                            self.cancel_preparing();
                            self.release_voice_slot();
                        }
                        self.state = State::Paused;
                        self.position = self.cue as f64;
                        self.playback = Playback::None;
                        self.ended_while_playing = None;
                        self.check_loop_at_cue();
                    }
                    State::Paused => {
                        if self.is_at_end(snap.len) {
                            // Rule 19: comes before rules 16 and 17, also on a 0-frame track.
                            self.position = self.cue as f64;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                            self.check_loop_at_cue();
                        } else if (self.position - self.cue as f64).abs() < 0.5 {
                            // Rule 16: paused at cue point -> preview while held.
                            self.state = State::Previewing;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                            self.begin_start(self.cue as f64, *snap);
                        } else {
                            // Rules 17, 18 and 34: paused elsewhere -> move cue point (and position) here.
                            let pos = self.position.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                            let mut new_cue = pos;
                            let mut snapped_to_beat = false;
                            if self.quantize
                                && let Some(loaded) = &self.track
                                && let Some(beat) = loaded.beats.nearest(self.position, snap.len)
                            {
                                new_cue = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                                snapped_to_beat = true;
                            }
                            if let Some(l) = snap.len
                                && l > 0
                            {
                                new_cue = new_cue.min(l - 1);
                            }
                            // Rule 34: Cue with quantize on, paused inside the loop, goes to the start when the
                            // nearest beat is the end of the loop or after it.
                            if snapped_to_beat
                                && let Some(lp) = self.looping
                                && pos >= lp.start
                                && pos < lp.start.saturating_add(lp.behind(1))
                                && new_cue.saturating_add(1) >= lp.start.saturating_add(lp.behind(1))
                            {
                                new_cue = lp.start;
                            }
                            self.cue = new_cue;
                            self.position = new_cue as f64;
                            self.cue_held_at_end = false;
                            self.ended_while_playing = None;
                            self.check_loop_at_cue();
                        }
                    }
                }
            }
            // Rule 22 doesn't hold for a release: it can only end a hold, and a hold that never ends plays for ever.
            Press::CueUp => match self.state {
                State::Previewing => {
                    if with_fall {
                        self.begin_fall(FallCause::Stop(snap.len));
                    } else {
                        self.cancel_preparing();
                        self.release_voice_slot();
                    }
                    self.state = State::Paused;
                    self.position = self.cue as f64;
                    self.playback = Playback::None;
                    self.ended_while_playing = None;
                    self.check_loop_at_cue();
                }
                State::Paused if self.cue_held_at_end => {
                    self.position = self.cue as f64;
                    self.cue_held_at_end = false;
                    self.ended_while_playing = None;
                    self.check_loop_at_cue();
                }
                _ => {}
            },
            Press::LoopIn => {
                if heard < self.ignore_before {
                    return;
                }
                self.apply_loop_in(heard, *snap);
            }
            Press::LoopOut => {
                if heard < self.ignore_before {
                    return;
                }
                self.apply_loop_out(heard, *snap);
            }
            Press::Tempo(raw) => {
                // Rule 40: NaN does nothing; out-of-range clamps to +/-TEMPO_MAX.
                if raw.is_nan() {
                    return;
                }
                let clamped = raw.clamp(-TEMPO_MAX, TEMPO_MAX);
                self.tempo = if clamped == 0.0 { 0.0 } else { clamped };
                let new_speed = 1.0 + self.tempo;
                let mut check_prep = None;
                if matches!(self.state, State::Playing | State::Previewing)
                    && let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate())
                {
                    match &mut self.playback {
                        Playback::Sounding { head, underrun_fall, .. } => {
                            let rise_end = head.start_at().saturating_add(self.start_frames);
                            if self.frame < rise_end {
                                // Rule 42: waits until the 2 ms rise ends; last move wins.
                                head.pending_start_tempo = Some((new_speed, self.frame));
                            } else {
                                head.line.move_to(self.frame, new_speed, self.tempo_frames, file_rate, self.rate);
                                check_prep = Some((*head, *underrun_fall));
                            }
                        }
                        Playback::UnderrunSilent { head } => {
                            let rise_end = head.start_at().saturating_add(self.start_frames);
                            if self.frame < rise_end {
                                head.pending_start_tempo = Some((new_speed, self.frame));
                            } else {
                                head.line.move_to(self.frame, new_speed, self.tempo_frames, file_rate, self.rate);
                            }
                        }
                        Playback::None | Playback::StartWaiting { .. } => {}
                    }
                }
                if let Some((head, underrun_fall)) = check_prep {
                    self.maybe_prepare_after_tempo_move(self.frame, head, underrun_fall);
                }
            }
            Press::KeyLock(on) => {
                self.key_lock = on;
                if self.stretch_pool.is_none() || !matches!(self.state, State::Playing | State::Previewing) {
                    return;
                }
                let Playback::Sounding { head, underrun_fall: None, .. } = self.playback else {
                    return;
                };
                if on {
                    let prep_base = head.future_base_behind();
                    match self.voice {
                        VoiceMode::Direct => {
                            if head.line.exact_zero {
                                // Rule 50: 0% and always was since start -> nothing changes.
                                self.voice = VoiceMode::Natural { line: head.line };
                            } else {
                                self.start_preparing(self.frame, self.looping, prep_base);
                            }
                        }
                        VoiceMode::Natural { .. } => {
                            if !head.line.exact_zero {
                                self.start_preparing(self.frame, self.looping, prep_base);
                            }
                        }
                        VoiceMode::ToDirect { .. } => {
                            self.start_preparing(self.frame, self.looping, prep_base);
                        }
                        VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. } | VoiceMode::Reenter { .. } => {}
                    }
                } else {
                    self.cancel_preparing();
                    let fade = self.key_lock_fade();
                    match self.voice {
                        VoiceMode::Direct | VoiceMode::ToDirect { .. } => {}
                        VoiceMode::Natural { line } if head.line.exact_zero && line.exact_zero => {
                            self.voice = VoiceMode::Direct;
                        }
                        VoiceMode::Natural { line } => {
                            if fade.len == 0 {
                                self.voice = VoiceMode::Direct;
                            } else {
                                let from = OutgoingVoice::Natural { line };
                                self.voice = VoiceMode::ToDirect { from, fade };
                            }
                        }
                        VoiceMode::Stretched { slot } => {
                            if fade.len == 0 {
                                self.release_voice_slot();
                            } else {
                                let from = OutgoingVoice::Stretched { slot };
                                self.voice = VoiceMode::ToDirect { from, fade };
                            }
                        }
                        VoiceMode::ToStretched(entry) => {
                            if fade.len == 0 {
                                self.release_voice_slot();
                            } else {
                                self.voice = VoiceMode::ToDirect { from: OutgoingVoice::ToStretched(entry), fade };
                            }
                        }
                        VoiceMode::Reenter(reentry) => {
                            if fade.len == 0 {
                                self.release_voice_slot();
                            } else {
                                self.voice = VoiceMode::ToDirect { from: OutgoingVoice::Reenter(reentry), fade };
                            }
                        }
                    }
                }
            }
            Press::LoopExit => {
                if heard < self.ignore_before {
                    return;
                }
                self.apply_loop_exit(heard, *snap);
            }
        }
    }

    /// Starts any due Exit-return blend or loop blend at `self.frame`, and returns the max frames until the next blend
    /// event (`Some(limit)`), or `None` if a zero-frame lap jump occurred and the caller should re-check.
    /// Sets `jumped` when a jump began at `self.frame`.
    fn step_loop_state(
        &mut self,
        head: &mut Playhead,
        file_rate: u32,
        snap: TrackSnap,
        rem: usize,
        jumped: &mut bool,
    ) -> Option<usize> {
        let now = self.frame;
        head.finish_blend_if_done(now);

        if head.blend.is_none()
            && let Some(pe) = head.pending_exit.take()
        {
            *jumped = true;
            self.history.push_shift(ExitShift { until: now, ..pe.undone });
            head.begin_way_back(now, pe);
            head.blend?;
        }

        if let Some(b) = head.blend {
            let until_end = usize::try_from(b.end_frame().saturating_sub(now)).unwrap_or(usize::MAX);
            return Some(rem.min(until_end));
        }

        if let Some(lp) = self.looping {
            let next_lap = head.lap.saturating_add(1);
            let target_pos = (lp.start.saturating_add(lp.behind(next_lap))) as f64;
            let j = head.first_frame_for_straight(target_pos, self.start_frames, file_rate, self.rate);
            let b_full = blend_frames(self.loop_ms, lp, file_rate, self.rate);
            let trigger = j.saturating_sub(b_full as u64);
            if now >= trigger {
                let straight_now = head.straight_place_at(now, self.start_frames, file_rate, self.rate);
                let new_lap = lap_at_place(lp, straight_now).max(next_lap);
                let new_behind = head.base_behind.saturating_add(lp.behind(new_lap));
                let short_min = short_blend_frames(self.rate);
                let mut actual_len = jump_blend_len(now, j, b_full, short_min);
                if j < now.saturating_add(short_min as u64) && actual_len > short_min {
                    let left = head.frames_until_file_end(
                        head.behind,
                        now,
                        self.start_frames,
                        file_rate,
                        self.rate,
                        &self.sinc,
                        0.0,
                        snap.len,
                        snap.decoded,
                        actual_len,
                    );
                    if left >= short_min && left < actual_len {
                        actual_len = left;
                    }
                }
                *jumped = true;
                if actual_len == 0 {
                    head.lap = new_lap;
                    head.behind = new_behind;
                    head.voice_since = now;
                    return None;
                }
                head.blend = Some(ActiveBlend {
                    old_behind: head.behind,
                    new_behind,
                    old_lap: head.lap,
                    new_lap,
                    loop_id: head.loop_id,
                    fade: Fade::new(now, actual_len),
                    guard_start: Some(lp.start),
                    rebase_on_end: None,
                    alone: false,
                });
                return Some(rem.min(actual_len));
            }
            let until_trigger = usize::try_from(trigger.saturating_sub(now)).unwrap_or(usize::MAX);
            return Some(rem.min(until_trigger));
        }

        Some(rem)
    }

    /// Finishes any completed key-lock transition blend at `self.frame`.
    fn finish_voice_blend_if_done(&mut self) {
        let Some(end) = self.voice.blend_end_frame() else {
            return;
        };
        if self.frame < end {
            return;
        }
        match self.voice {
            VoiceMode::ToStretched(Entry { slot, .. }) => {
                self.voice = VoiceMode::Stretched { slot };
            }
            VoiceMode::ToDirect { .. } => self.release_voice_slot(),
            VoiceMode::Reenter(Reentry { slot, line, fade, .. }) => {
                if fade.back.is_some() {
                    self.voice = VoiceMode::Stretched { slot };
                } else {
                    self.release_voice_slot();
                    self.voice = VoiceMode::Natural { line };
                }
            }
            VoiceMode::Direct | VoiceMode::Natural { .. } | VoiceMode::Stretched { .. } => {}
        }
    }

    /// Advances key-lock transitions and scheduled preparation grains at `self.frame`, returning the max frames
    /// until the next key-lock event so rendering never depends on block size (rules 49, 50 and 52).
    fn step_key_lock_state(&mut self, head: Playhead, underrun_fall: Option<u64>, rem: usize) -> usize {
        self.finish_voice_blend_if_done();
        if underrun_fall.is_none()
            && let Some(prep_slot) = self.preparing
            && let (Some(loaded), Some(pool)) = (&self.track, &mut self.stretch_pool)
            && let Some(slot) = pool.slots.get_mut(prep_slot)
        {
            slot.step_prepare(
                self.frame,
                &loaded.track,
                &head.line,
                self.rate,
                &self.sinc,
                &mut self.read_scratch,
                &mut self.blend_scratch,
            );
            if self.frame >= slot.session.ready_at {
                self.preparing = None;
                let fade = self.key_lock_fade();
                if fade.len == 0 {
                    self.release_voice_slot();
                    self.voice = VoiceMode::Stretched { slot: prep_slot };
                } else {
                    let from = match self.voice {
                        VoiceMode::Natural { line } => BaseVoice::Natural { line },
                        _ => BaseVoice::Direct,
                    };
                    self.voice = VoiceMode::ToStretched(Entry { from, slot: prep_slot, fade });
                }
            }
        }

        let mut limit = rem;
        if let Some(end) = self.voice.blend_end_frame() {
            let until = usize::try_from(end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
            limit = limit.min(until);
        }
        if underrun_fall.is_none()
            && let Some(prep_slot) = self.preparing
            && let Some(slot) = self.stretch_pool.as_ref().and_then(|p| p.slots.get(prep_slot))
        {
            if let Some(due) = slot.next_lead_frame() {
                let until = usize::try_from(due.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                limit = limit.min(until);
            }
            let until_ready = usize::try_from(slot.session.ready_at.saturating_sub(self.frame)).unwrap_or(usize::MAX);
            limit = limit.min(until_ready);
        }
        limit
    }

    /// Reads `dst` from `head` (one voice or a two-voice blend) along `render_line`, without volume envelopes.
    fn render_direct_raw(&mut self, head: Playhead, render_line: Line, frame0: u64, dst: &mut [Frame]) {
        let Some(loaded) = &self.track else {
            dst.fill(SILENCE);
            return;
        };
        if let Some(b) = head.blend {
            let mut done = 0usize;
            let max_chunk = self.blend_scratch.len().clamp(1, BLEND_CHUNK);
            // Bounded by `dst.len()`.
            while done < dst.len() {
                let chunk = (dst.len() - done).min(max_chunk);
                let frame_chunk = frame0.saturating_add(done as u64);
                if let (Some(out_chunk), Some(new_buf)) =
                    (dst.get_mut(done..done + chunk), self.blend_scratch.get_mut(..chunk))
                {
                    self.sinc.read_line(
                        &loaded.track,
                        &render_line,
                        b.old_behind,
                        frame_chunk,
                        self.start_frames,
                        self.rate,
                        out_chunk,
                        &mut self.read_scratch,
                    );
                    self.sinc.read_line(
                        &loaded.track,
                        &render_line,
                        b.new_behind,
                        frame_chunk,
                        self.start_frames,
                        self.rate,
                        new_buf,
                        &mut self.read_scratch,
                    );
                    for (i, (old, new)) in out_chunk.iter_mut().zip(new_buf.iter()).enumerate() {
                        let [g_old, g_new] = b.weights_at(frame_chunk.saturating_add(i as u64));
                        old[0] = old[0] * g_old + new[0] * g_new;
                        old[1] = old[1] * g_old + new[1] * g_new;
                    }
                }
                done += chunk;
            }
        } else {
            self.sinc.read_line(
                &loaded.track,
                &render_line,
                head.behind,
                frame0,
                self.start_frames,
                self.rate,
                dst,
                &mut self.read_scratch,
            );
        }
    }

    /// Reads `dst` from grain machine `slot` along `render_line`.
    fn render_slot_raw(&mut self, slot_idx: usize, render_line: Line, frame0: u64, dst: &mut [Frame]) {
        let (Some(loaded), Some(pool)) = (&self.track, &mut self.stretch_pool) else {
            dst.fill(SILENCE);
            return;
        };
        if let Some(slot) = pool.slots.get_mut(slot_idx) {
            slot.render_frames(
                frame0,
                &loaded.track,
                &render_line,
                self.rate,
                &self.sinc,
                &mut self.read_scratch,
                &mut self.blend_scratch,
                dst,
            );
        } else {
            dst.fill(SILENCE);
        }
    }

    /// Reads `dst` while a grain machine takes over from direct or natural reading.
    fn render_entry_raw(&mut self, head: Playhead, render_line: Line, entry: Entry, frame0: u64, dst: &mut [Frame]) {
        let from_line = match entry.from {
            BaseVoice::Direct => render_line,
            BaseVoice::Natural { line } => line,
        };
        let mut buf = [SILENCE; BLEND_CHUNK];
        for (i, out_chunk) in dst.chunks_mut(BLEND_CHUNK).enumerate() {
            let f_chunk = frame0.saturating_add((i * BLEND_CHUNK) as u64);
            if let Some(new) = buf.get_mut(..out_chunk.len()) {
                self.render_direct_raw(head, from_line, f_chunk, out_chunk);
                self.render_slot_raw(entry.slot, render_line, f_chunk, new);
                mix(out_chunk, new, f_chunk, |f| entry.fade.weights_at(f));
            }
        }
    }

    /// Reads `dst` while a new natural sound takes over from a grain machine.
    fn render_reentry_raw(&mut self, head: Playhead, render_line: Line, re: Reentry, frame0: u64, dst: &mut [Frame]) {
        let mut natural_head = head;
        if let Some(lap) = re.lap {
            natural_head.behind = lap;
            natural_head.blend = None;
        }
        let mut buf = [SILENCE; BLEND_CHUNK];
        for (i, out_chunk) in dst.chunks_mut(BLEND_CHUNK).enumerate() {
            let f_chunk = frame0.saturating_add((i * BLEND_CHUNK) as u64);
            if let Some(new) = buf.get_mut(..out_chunk.len()) {
                self.render_slot_raw(re.slot, render_line, f_chunk, out_chunk);
                self.render_direct_raw(natural_head, re.line, f_chunk, new);
                mix(out_chunk, new, f_chunk, |f| re.weights_at(f));
            }
        }
    }

    /// Reads `dst` according to `self.voice` along `render_line`, then applies start rise and underrun fall envelopes.
    fn render_head(
        &mut self,
        head: Playhead,
        render_line: Line,
        rise_at: u64,
        underrun_fall: Option<u64>,
        dst: &mut [Frame],
    ) {
        let frame0 = self.frame;
        match self.voice {
            VoiceMode::Direct => self.render_direct_raw(head, render_line, frame0, dst),
            VoiceMode::Natural { line } => self.render_direct_raw(head, line, frame0, dst),
            VoiceMode::Stretched { slot } => self.render_slot_raw(slot, render_line, frame0, dst),
            VoiceMode::ToStretched(entry) => self.render_entry_raw(head, render_line, entry, frame0, dst),
            VoiceMode::Reenter(re) => self.render_reentry_raw(head, render_line, re, frame0, dst),
            VoiceMode::ToDirect { from, fade } => {
                match from {
                    OutgoingVoice::Natural { line } => self.render_direct_raw(head, line, frame0, dst),
                    OutgoingVoice::Stretched { slot } => self.render_slot_raw(slot, render_line, frame0, dst),
                    OutgoingVoice::ToStretched(entry) => self.render_entry_raw(head, render_line, entry, frame0, dst),
                    OutgoingVoice::Reenter(re) => self.render_reentry_raw(head, render_line, re, frame0, dst),
                }
                let mut buf = [SILENCE; BLEND_CHUNK];
                for (i, out_chunk) in dst.chunks_mut(BLEND_CHUNK).enumerate() {
                    let f_chunk = frame0.saturating_add((i * BLEND_CHUNK) as u64);
                    if let Some(new) = buf.get_mut(..out_chunk.len()) {
                        self.render_direct_raw(head, render_line, f_chunk, new);
                        mix(out_chunk, new, f_chunk, |f| fade.weights_at(f));
                    }
                }
            }
        }

        let risen = usize::try_from(self.frame.saturating_sub(rise_at)).unwrap_or(usize::MAX);
        // Nothing left of the curve once the start is over.
        if let Some(curve) = self.rise_start.get(risen..) {
            for (sample, gain) in dst.iter_mut().zip(curve) {
                sample[0] *= gain;
                sample[1] *= gain;
            }
        }
        if let Some(fall_start) = underrun_fall {
            let fallen = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            // Caller clamps `dst.len()` so it never goes past the end of the curve.
            for (sample, part) in dst.iter_mut().zip(self.rise_stop.iter().skip(fallen)) {
                sample[0] *= 1.0 - part;
                sample[1] *= 1.0 - part;
            }
        }
    }

    /// Renders a press-free segment `out` using the block's track snapshot.
    fn render_segment(&mut self, out: &mut [Frame], snap: TrackSnap) {
        let mut done = 0usize;
        let total = out.len();
        // Fixed upper bound: at most 4 state transitions per frame plus final fill.
        let max_iters = total.saturating_mul(4).saturating_add(8);
        for _ in 0..max_iters {
            if done >= total {
                break;
            }
            let rem = total - done;
            match self.state {
                State::Empty | State::Paused => {
                    if let Some(dst) = out.get_mut(done..) {
                        dst.fill(SILENCE);
                        self.add_falls(dst);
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
                                && self.looping.is_none()
                            {
                                self.finish_at_end(l, false, None);
                                continue;
                            }
                            let start_speed = 1.0 + self.tempo;
                            let exact_zero = self.tempo == 0.0 && start_pos.fract() == 0.0;
                            let loop_decoded = self.is_loop_decoded(file_rate, start_speed, exact_zero, snap);
                            let ready_ahead = self.ready_ahead_frames(file_rate, start_speed, exact_zero);
                            if snap.len.is_some() || loop_decoded || start_pos + ready_ahead <= snap.decoded as f64 {
                                let (loop_id, loop_spec) = match self.looping {
                                    Some(lp) => (self.next_loop_id(), lp),
                                    None => (0, Loop { start: 0, length: 0.0 }),
                                };
                                let head = Playhead::new(
                                    self.frame,
                                    self.start_frames,
                                    start_pos,
                                    start_speed,
                                    loop_id,
                                    loop_spec,
                                );
                                self.playback = Playback::Sounding {
                                    head,
                                    rise_at: self.frame,
                                    underrun_fall: None,
                                    underrun_line: None,
                                };
                                self.init_voice_for_start(head, false, file_rate);
                                continue;
                            }
                            if let Some(dst) = out.get_mut(done..) {
                                dst.fill(SILENCE);
                                self.add_falls(dst);
                            }
                            self.history.fill_const(self.frame, rem, start_pos);
                            self.missing = self.missing.saturating_add(rem as u64);
                            self.frame = self.frame.saturating_add(rem as u64);
                            break;
                        }
                        Playback::UnderrunSilent { mut head } => {
                            head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            );
                            // Rule 37: laps and their blends go on at the same moments, without sound. Key lock has no
                            // sound that must follow a jump here.
                            let step = self.step_loop_state(&mut head, file_rate, snap, rem, &mut false);
                            let Some(mut run_len) = step else {
                                self.playback = Playback::UnderrunSilent { head };
                                continue;
                            };
                            if head.pending_start_tempo.is_some() {
                                let rise_end = head.start_at().saturating_add(self.start_frames);
                                let until_rise_end =
                                    usize::try_from(rise_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                                run_len = run_len.min(until_rise_end);
                            }
                            let pos_now =
                                head.place_at(self.frame, self.start_frames, file_rate, self.rate, self.looping);
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                                && pos_now >= l as f64
                            {
                                self.playback = Playback::UnderrunSilent { head };
                                self.finish_at_end(l, true, None);
                                continue;
                            }
                            let max_speed = head.line.max_speed_from(self.frame);
                            // What must be decoded changes when the ramp is over, so that is looked at again there.
                            let ramp_left = head.line.frames_left_of_ramp(self.frame);
                            if ramp_left > 0 {
                                run_len = run_len.min(ramp_left);
                            }
                            let exact_zero = head.line.exact_zero;
                            let loop_decoded = self.is_loop_decoded(file_rate, max_speed, exact_zero, snap);
                            let ready_ahead = self.ready_ahead_frames(file_rate, max_speed, exact_zero);
                            if snap.len.is_some() || loop_decoded || pos_now + ready_ahead <= snap.decoded as f64 {
                                // Each frame sounds where it would have without the hole, so the beat stays in time.
                                head.come_back_alone();
                                // Rule 53: with key lock, recovery starts natural and prepares stretched as after a start.
                                self.playback = Playback::Sounding {
                                    head,
                                    rise_at: self.frame,
                                    underrun_fall: None,
                                    underrun_line: None,
                                };
                                self.init_voice_for_start(head, true, file_rate);
                                continue;
                            }
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                            {
                                let behind =
                                    head.position_behind_at(self.frame, self.start_frames, file_rate, self.rate);
                                let until_end = head.frames_until_end(
                                    behind,
                                    self.frame,
                                    self.start_frames,
                                    file_rate,
                                    self.rate,
                                    l,
                                    run_len,
                                );
                                if until_end == 0 {
                                    self.playback = Playback::UnderrunSilent { head };
                                    self.finish_at_end(l, true, None);
                                    continue;
                                }
                                run_len = run_len.min(until_end);
                            }
                            // The sound can come back as soon as the position is in the new lap, so look again there.
                            if let Some(jump) =
                                head.next_position_jump(self.frame, self.start_frames, file_rate, self.rate)
                            {
                                let until = usize::try_from(jump.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                                run_len = run_len.min(until);
                            }
                            if run_len == 0 {
                                self.playback = Playback::UnderrunSilent { head };
                                continue;
                            }

                            if let Some(dst) = out.get_mut(done..done + run_len) {
                                dst.fill(SILENCE);
                                self.add_falls(dst);
                            }
                            for i in 0..run_len {
                                let f = self.frame.saturating_add(i as u64);
                                self.history.set(f, head.heard_at(f, self.start_frames, file_rate, self.rate));
                            }
                            self.missing = self.missing.saturating_add(run_len as u64);
                            self.frame = self.frame.saturating_add(run_len as u64);
                            done += run_len;

                            head.finish_blend_if_done(self.frame);
                            head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            );
                            self.playback = Playback::UnderrunSilent { head };

                            let over = self.frame.saturating_sub(head.start_at()) >= self.start_frames;
                            let place =
                                head.place_at(self.frame, self.start_frames, file_rate, self.rate, self.looping);
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                                && over
                                && place >= l as f64
                            {
                                self.finish_at_end(l, true, None);
                            }
                        }
                        Playback::Sounding { mut head, rise_at, underrun_fall, underrun_line } => {
                            head.finish_blend_if_done(self.frame);
                            if let Some(pressed_at) = head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            ) {
                                self.maybe_prepare_after_tempo_move(pressed_at, head, underrun_fall);
                            }
                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                            {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                if self.end_on_way_back_if_past_end(pe, snap) {
                                    continue;
                                }
                            }
                            let before = head;
                            let mut jumped = false;
                            let step = self.step_loop_state(&mut head, file_rate, snap, rem, &mut jumped);
                            if jumped && underrun_fall.is_none() {
                                self.follow_jump(before, head, file_rate, snap);
                            }
                            let Some(mut run_len) = step else {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                continue;
                            };
                            if head.pending_start_tempo.is_some() {
                                let rise_end = head.start_at().saturating_add(self.start_frames);
                                let until_rise_end =
                                    usize::try_from(rise_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                                run_len = run_len.min(until_rise_end);
                            }
                            if underrun_fall.is_none() {
                                run_len = self.step_cancelled_jump(head, file_rate, snap, run_len);
                            }
                            run_len = self.step_key_lock_state(head, underrun_fall, run_len);

                            if let Some(l) = snap.len
                                && self.looping.is_none()
                            {
                                let behind =
                                    head.position_behind_at(self.frame, self.start_frames, file_rate, self.rate);
                                let until_end = head.frames_until_end(
                                    behind,
                                    self.frame,
                                    self.start_frames,
                                    file_rate,
                                    self.rate,
                                    l,
                                    run_len,
                                );
                                if until_end == 0 {
                                    self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                    self.finish_at_end(l, true, None);
                                    continue;
                                }
                                run_len = run_len.min(until_end);
                            }

                            let max_speed = head.line.max_speed_from(self.frame);
                            // What must be decoded changes when the ramp is over, so that is looked at again there.
                            let ramp_left = head.line.frames_left_of_ramp(self.frame);
                            if ramp_left > 0 {
                                run_len = run_len.min(ramp_left);
                            }
                            let loop_decoded = self.is_loop_decoded(file_rate, max_speed, head.line.exact_zero, snap);

                            if let Some(fall_start) = underrun_fall {
                                let since =
                                    usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
                                if since >= self.stop_frames {
                                    self.cancel_preparing();
                                    self.release_voice_slot();
                                    self.playback = Playback::UnderrunSilent { head };
                                    continue;
                                }
                                run_len = run_len.min(self.stop_frames - since);
                            } else if snap.len.is_none() && !loop_decoded {
                                let extra = self.extra_stretch_lookahead(file_rate, head.line.exact_zero);
                                let ur_behind = head.underrun_behind(
                                    self.frame,
                                    self.start_frames,
                                    file_rate,
                                    self.rate,
                                    &self.sinc,
                                    extra,
                                    snap.decoded,
                                );
                                let until_ur = head.frames_until_underrun(
                                    ur_behind,
                                    self.frame,
                                    self.start_frames,
                                    self.stop_frames,
                                    file_rate,
                                    self.rate,
                                    &self.sinc,
                                    extra,
                                    snap.decoded,
                                    run_len,
                                );
                                if until_ur == 0 {
                                    // Rule 43: freeze the falling sound's line when the underrun fall begins.
                                    self.cancel_preparing();
                                    self.playback = Playback::Sounding {
                                        head,
                                        rise_at,
                                        underrun_fall: Some(self.frame),
                                        underrun_line: Some(head.line),
                                    };
                                    continue;
                                }
                                run_len = run_len.min(until_ur);
                            }
                            if run_len == 0 {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                continue;
                            }

                            let render_line = underrun_line.unwrap_or(head.line);
                            if let Some(dst) = out.get_mut(done..done + run_len) {
                                self.render_head(head, render_line, rise_at, underrun_fall, dst);
                                self.add_falls(dst);
                            }

                            // Record heard position and lap history for each rendered frame.
                            for i in 0..run_len {
                                let f = self.frame.saturating_add(i as u64);
                                self.history.set(f, head.heard_at(f, self.start_frames, file_rate, self.rate));
                            }

                            self.frame = self.frame.saturating_add(run_len as u64);
                            done += run_len;

                            // Transition immediately after the final frame so `status()` never depends on block size.
                            head.finish_blend_if_done(self.frame);
                            if let Some(pressed_at) = head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            ) {
                                self.maybe_prepare_after_tempo_move(pressed_at, head, underrun_fall);
                            }
                            self.finish_voice_blend_if_done();
                            self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };

                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                                && self.end_on_way_back_if_past_end(pe, snap)
                            {
                                continue;
                            }
                            let over = self.frame.saturating_sub(head.start_at()) >= self.start_frames;
                            let place =
                                head.place_at(self.frame, self.start_frames, file_rate, self.rate, self.looping);
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                                && over
                                && place >= l as f64
                            {
                                self.finish_at_end(l, true, None);
                            } else if let Some(fall_start) = underrun_fall
                                && self.frame.saturating_sub(fall_start) >= self.stop_frames as u64
                            {
                                self.cancel_preparing();
                                self.release_voice_slot();
                                self.playback = Playback::UnderrunSilent { head };
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Adds `new` to `out`, whose first output frame is `frame0`, with the volumes `[out, new]` of each frame.
#[inline]
fn mix(out: &mut [Frame], new: &[Frame], frame0: u64, weights_at: impl Fn(u64) -> [f32; 2]) {
    for (i, (old, new)) in out.iter_mut().zip(new).enumerate() {
        let [g_old, g_new] = weights_at(frame0.saturating_add(i as u64));
        old[0] = old[0] * g_old + new[0] * g_new;
        old[1] = old[1] * g_old + new[1] * g_new;
    }
}

impl Deck for Engine {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if self.queue.is_full() {
            return Err(press);
        }
        if matches!(press.press, Press::Load(_)) {
            // Rule 23: reserve a return slot for every track that queued loads plus this one will displace.
            let displaced =
                usize::from(self.track.is_some()) + usize::from(self.falls.has_leaving()) + self.pending_loads;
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
            mark: self.mark.map(|m| m.start),
            looping: self.looping,
            tempo: self.tempo,
            speed: self.current_speed(),
            key_lock: self.key_lock,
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

        if matches!(self.state, State::Playing | State::Previewing)
            && self.looping.is_none()
            && let Some(l) = snap.len
            && self.current_position() >= l as f64
        {
            let was_heard = !matches!(self.playback, Playback::StartWaiting { .. });
            self.finish_at_end(l, was_heard, None);
        }

        // Rules 26 and 38: from a whole frame, keeping the loop with laps counted from 0 and dropping any blend.
        let resume_pos = matches!(self.state, State::Playing | State::Previewing).then(|| {
            let mut pos = round_pause_pos(self.current_position(), snap.len);
            if let Some(lp) = self.looping {
                pos = wrap_paused_pos(pos, lp, snap.len);
            }
            pos as f64
        });

        let new_rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, new_rate);
        let stop_frames = frames_in(STOP_MS, new_rate) as usize;
        let max_fall_frames = stop_frames.max(max_blend_frames(new_rate).saturating_mul(2));
        let tempo_frames = frames_in(TEMPO_MS, new_rate);
        let key_lock_ready_frames = frames_in(KEY_LOCK_READY_MS, new_rate);
        let key_lock_blend_frames = frames_in(KEY_LOCK_BLEND_MS, new_rate) as usize;
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, new_rate);

        // Rule 26: drop falls (including any stretched fall) and rebuild grain machines for the new rate.
        self.stretched_fall = None;
        self.preparing = None;
        self.voice = VoiceMode::Direct;
        self.rate = new_rate;
        self.rate_change_frame = self.frame;
        self.start_frames = start_frames;
        self.stop_frames = stop_frames;
        self.max_fall_frames = max_fall_frames;
        self.tempo_frames = tempo_frames;
        self.key_lock_ready_frames = key_lock_ready_frames;
        self.key_lock_blend_frames = key_lock_blend_frames;
        self.max_heard_frames = max_heard_frames;
        self.rise_start = rise(start_frames as usize);
        self.rise_stop = rise(stop_frames);
        self.falls.reset(max_fall_frames, &mut self.returned);
        self.history.reset(max_heard_frames);
        self.sinc.set_rate(new_rate);
        if let (Some(pool), Some(make)) = (&mut self.stretch_pool, self.make_stretch) {
            pool.rebuild(new_rate, max_fall_frames, make);
        }
        self.ended_while_playing = None;

        if let Some(pos) = resume_pos {
            self.begin_start(pos, snap);
        }
    }

    fn set_loop_blend(&mut self, ms: f64) {
        if ms.is_nan() {
            return;
        }
        let ms = ms.clamp(LOOP_SHORT_MS, LOOP_LONG_MS);
        // The program for the Mac says it before each block.
        if ms == self.loop_ms {
            return;
        }
        self.loop_ms = ms;
        let file_rate = self.track.as_ref().map_or(self.rate, |loaded| loaded.track.rate());
        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback
            && let Some(back) = &mut head.pending_exit
        {
            back.blend_len = blend_frames(self.loop_ms, back.left, file_rate, self.rate);
        }
        self.on_loop_blend_key_lock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sinc::track_pos;
    use crate::{Beats, Track, blend_at};
    use std::sync::Arc;

    fn loaded_frames(rate: u32, frames: &[Frame], beats: Beats) -> Loaded {
        Loaded { track: Track::from_frames(rate, frames), beats: Arc::new(beats) }
    }

    fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
        Stamped { press, at, heard }
    }

    /// A deck with the longest blends, so that a press can come at many places in one.
    fn long_blends(rate: u32) -> Engine {
        let mut deck = Engine::new(rate);
        deck.set_loop_blend(LOOP_LONG_MS);
        deck
    }

    fn ramp_track(len: usize) -> Vec<Frame> {
        (0..len).map(|i| [i as f32 * 1e-4, -(i as f32) * 1e-4]).collect()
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
        assert!(o2[200][0] > 0.45 && o2[200][0] < 0.5);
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

        deck.press(stamp(s + 60, s + 10, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 4]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 50.0);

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

        deck.press(stamp(500, 500, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(520, 520, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(530, 499, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 40]);
        assert_eq!(deck.status().state, State::Paused);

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

        let mut out = vec![SILENCE; 200];
        deck.render(&mut out);
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().position, 0.0);
        assert_eq!(deck.status().missing, 200);
        assert!(out.iter().all(|&x| x == SILENCE));

        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        let mut out2 = vec![SILENCE; (s + crate::CHUNK as u64 + 100) as usize];
        deck.render(&mut out2);
        assert_eq!(deck.status().missing, 200 + 100);
        assert!(out2[(s + crate::CHUNK as u64 - f) as usize][0] < 0.5);
        assert_eq!(out2[(s + crate::CHUNK as u64) as usize], SILENCE);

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
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.render(&mut [SILENCE; 1]);
        for i in 1..=ROOM {
            deck.press(stamp(i as u64, i as u64, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        }
        deck.render(&mut vec![SILENCE; ROOM + 1]);
        let extra = stamp(1000, 1000, Press::Load(loaded_frames(rate, &data, Beats::default())));
        let refused = deck.press(extra).unwrap_err();
        assert_eq!(refused.at, 1000);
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

        deck.press(stamp(500, 500, Press::CueDown)).unwrap();
        deck.render(&mut [SILENCE; 10]);
        deck.press(stamp(600, 600, Press::Load(t2))).unwrap();
        deck.press(stamp(600, 600, Press::Play)).unwrap();
        deck.set_rate(48_000);

        assert!(deck.take_back().is_some());
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().frame, 510);

        let s48 = frames_in(START_MS, 48_000) as usize;
        let mut out = vec![[f32::NAN; 2]; s48 + 10];
        deck.render(&mut out);
        assert!(out[..50].iter().all(|&f| f == SILENCE));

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
        deck.press(stamp(s + 150, s + 150, Press::Play)).unwrap();
        deck.press(stamp(s + 150, s + 150, Press::CueDown)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 151) as usize]);
        assert_eq!(deck.status().cue, 100);
        assert_eq!(deck.status().position, 100.0);

        deck.press(stamp(s + 151, s + 151, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 19_000) as usize]);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::Play)).unwrap();
        deck.press(stamp(now, now, Press::CueDown)).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().cue, 20_000);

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

        let half_fall = s + crate::CHUNK as u64 - f / 2;
        let mut out1 = vec![SILENCE; half_fall as usize];
        deck.render(&mut out1);

        writer.push(&vec![[0.5, 0.5]; crate::CHUNK]).unwrap();
        writer.finish();
        let mut out2 = vec![SILENCE; (f + s + 10) as usize];
        deck.render(&mut out2);

        let fall_end = (f - f / 2) as usize;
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

    #[test]
    fn loop_same_rate_is_bit_exact_outside_blends_and_exact_inside_blend() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let b = (LOOP_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([2000.0, 12_000.0, 22_000.0]);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        // Pressed at 8000 (nearer to 12000 than 2000), so loop [2000, 12000] is set 4000 frames before J.
        deck.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();

        let total = (s + 25_000) as usize;
        let mut out = vec![SILENCE; total];
        deck.render(&mut out);

        assert_eq!(deck.status().looping, Some(Loop { start: 2000, length: 10_000.0 }));
        assert_eq!(deck.status().mark, None);
        assert_eq!(deck.status().cue, 2000);

        // First jump J = s + 12000; blend is [J - b, J).
        let j1 = (s + 12_000) as usize;
        // Just before blend: bit-for-bit data[12000 - b - 1].
        assert_eq!(out[j1 - b - 1][0].to_bits(), data[12_000 - b - 1][0].to_bits());
        // Mid-blend: exact `blend_at`.
        for i in [0, 1, b / 2, b - 1] {
            let [go, gn] = blend_at(i, b);
            let old = data[12_000 - b + i];
            let new = data[2_000 - b + i];
            let want = [old[0] * go + new[0] * gn, old[1] * go + new[1] * gn];
            assert_eq!(out[j1 - b + i][0].to_bits(), want[0].to_bits());
            assert_eq!(out[j1 - b + i][1].to_bits(), want[1].to_bits());
        }
        // Frame J itself and steady lap 1: bit-for-bit data[2000..].
        for offset in [0usize, 1, 500, 4000] {
            assert_eq!(out[j1 + offset][0].to_bits(), data[2000 + offset][0].to_bits());
        }
        // Second jump J2 = s + 22000: frame J2 is bit-for-bit data[2000].
        let j2 = (s + 22_000) as usize;
        assert_eq!(out[j2][0].to_bits(), data[2000][0].to_bits());
    }

    #[test]
    fn short_10ms_loop_in_huge_block_matches_one_frame_blocks() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(10_000);

        let run_with_block = |block: usize| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(s + 500, s + 500, Press::LoopIn)).unwrap();
            deck.press(stamp(s + 941, s + 941, Press::LoopOut)).unwrap();
            let mut out = vec![SILENCE; 6000];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };

        let (big, st_big) = run_with_block(4096);
        let (one, st_one) = run_with_block(1);
        assert_eq!(big, one);
        assert_eq!(st_big, st_one);
    }

    #[test]
    fn short_blend_when_j_between_5ms_and_40ms_and_full_when_closer() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let b_full = (LOOP_LONG_MS * f64::from(rate) / 1000.0).floor() as usize;
        let short_min = (LOOP_SHORT_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([1000.0, 11_000.0, 21_000.0]);

        // Case 1: LoopOut takes effect 500 frames before J (500 >= 220, < 1764) -> 500-frame blend ending at J.
        let mut d1 = long_blends(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        d1.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d1.press(stamp(0, 0, Press::Play)).unwrap();
        d1.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
        d1.press(stamp(s + 10_500, s + 10_500, Press::LoopOut)).unwrap();
        let mut o1 = vec![SILENCE; (s + 12_000) as usize];
        d1.render(&mut o1);
        let j = (s + 11_000) as usize;
        // At frame J, blend is already over: exact data[1000].
        assert_eq!(o1[j][0].to_bits(), data[1000][0].to_bits());
        // Midpoint of the 500-frame blend matches `blend_at(250, 500)`.
        let [go, gn] = blend_at(250, 500);
        let want = data[10_750][0] * go + data[750][0] * gn;
        assert_eq!(o1[j - 250][0].to_bits(), want.to_bits());

        // Case 2: LoopOut takes effect `short_min - 1` frames before J -> full B-frame blend running past J.
        let mut d2 = long_blends(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
        let at = s + 11_000 - (short_min as u64 - 1);
        d2.press(stamp(at, at, Press::LoopOut)).unwrap();
        let mut o2 = vec![SILENCE; (at + b_full as u64 + 10) as usize];
        d2.render(&mut o2);
        // At frame `at + b_full - 1`, still blending with `blend_at(b_full - 1, b_full)`.
        let [go, gn] = blend_at(b_full - 1, b_full);
        let old_idx = (at - s) as usize + b_full - 1;
        let want = data[old_idx][0] * go + data[old_idx - 10_000][0] * gn;
        assert_eq!(o2[at as usize + b_full - 1][0].to_bits(), want.to_bits());
        // At frame `at + b_full`, blend is over.
        assert_eq!(o2[at as usize + b_full][0].to_bits(), data[old_idx + 1 - 10_000][0].to_bits());
    }

    #[test]
    fn late_exit_mid_blend_finishes_current_blend_then_returns_to_heard_lap() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let b = (LOOP_LONG_MS * f64::from(rate) / 1000.0).floor() as usize;
        let short_min = (LOOP_SHORT_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([2000.0, 12_000.0, 22_000.0]);

        // Case 1: Exit 500 frames (>= LOOP_SHORT_MS) before J during the blend leaving lap 0.
        // Rule 29: way back begins at once, multiplies the first blend, and ends at J.
        let mut deck = long_blends(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();

        let j = s + 12_000;
        let exit_at = j - 500;
        deck.press(stamp(exit_at, j - 1000, Press::LoopExit)).unwrap();

        let mut out = vec![SILENCE; (j as usize) + 100];
        deck.render(&mut out[..exit_at as usize + 50]);
        // From the press on, position is the one of the lap that was heard (lap 0).
        assert_eq!(deck.status().looping, None);
        assert_eq!(deck.status().mark, None);
        assert_eq!(deck.status().position, (exit_at + 50 - s) as f64);
        deck.render(&mut out[exit_at as usize + 50..]);

        // Just before Exit: first blend unchanged.
        let pre = exit_at - 1;
        let [go, gn] = blend_at((pre - (j - b as u64)) as usize, b);
        let want_pre = data[(pre - s) as usize][0] * go + data[(pre - s - 10_000) as usize][0] * gn;
        assert_eq!(out[pre as usize][0].to_bits(), want_pre.to_bits());

        // During [exit_at, J): new lap has weight n1 * (1 - n2), old lap has 1 - n1 * (1 - n2).
        for offset in [0usize, 100, 250, 499] {
            let f = exit_at + offset as u64;
            let [_, n1] = blend_at((f - (j - b as u64)) as usize, b);
            let [keep_new, _] = blend_at(offset, 500);
            let g_new = n1 * keep_new;
            let g_old = 1.0 - g_new;
            let want = data[(f - s) as usize][0] * g_old + data[(f - s - 10_000) as usize][0] * g_new;
            assert_eq!(out[f as usize][0].to_bits(), want.to_bits());
        }
        // At frame J, the way back has finished: bit-for-bit lap 0.
        assert_eq!(out[j as usize][0].to_bits(), data[12_000][0].to_bits());
        assert_eq!(out[j as usize + 50][0].to_bits(), data[12_050][0].to_bits());

        // Case 2: Exit 50 frames (< LOOP_SHORT_MS) before J extends to `exit_at + short_min`.
        let mut d2 = long_blends(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        d2.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();
        let late_exit = j - 50;
        d2.press(stamp(late_exit, j - 1000, Press::LoopExit)).unwrap();
        let mut o2 = vec![SILENCE; (late_exit as usize) + short_min + 20];
        d2.render(&mut o2);
        // Past J (where n1 == 1), still blending back for the remainder of `short_min`.
        let past_j = j + 30;
        let idx2 = (past_j - late_exit) as usize;
        let [keep_new, _] = blend_at(idx2, short_min);
        let g_new = keep_new;
        let g_old = 1.0 - g_new;
        let want_past = data[(past_j - s) as usize][0] * g_old + data[(past_j - s - 10_000) as usize][0] * g_new;
        assert_eq!(o2[past_j as usize][0].to_bits(), want_past.to_bits());
        // At `late_exit + short_min`, back on lap 0 bit-for-bit.
        let done_f = late_exit + short_min as u64;
        assert_eq!(o2[done_f as usize][0].to_bits(), data[(done_f - s) as usize][0].to_bits());
    }

    #[test]
    fn double_blend_interactions_with_stop_loop_out_and_eof() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f_stop = frames_in(STOP_MS, rate) as usize;
        let b = (LOOP_LONG_MS * f64::from(rate) / 1000.0).floor() as usize;
        let short_min = (LOOP_SHORT_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([2000.0, 12_000.0, 22_000.0]);
        let j = s + 12_000;

        // 1. Stop at the same frame as Exit multiplies the double-blend and continues on old lap after blend ends.
        let mut d1 = long_blends(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        d1.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d1.press(stamp(0, 0, Press::Play)).unwrap();
        d1.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        d1.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();
        let at = j - 300;
        d1.press(stamp(at, j - 1000, Press::LoopExit)).unwrap();
        d1.press(stamp(at, at, Press::Play)).unwrap();
        let mut o1 = vec![SILENCE; (at as usize) + f_stop + 10];
        d1.render(&mut o1);
        assert_eq!(d1.status().state, State::Paused);
        let stop_curve = rise(f_stop);
        // 150 frames into fall (still inside 300-frame double-blend):
        let [_, n1] = blend_at((at + 150 - (j - b as u64)) as usize, b);
        let [keep_new, _] = blend_at(150, 300);
        let g_new = n1 * keep_new;
        let g_old = 1.0 - g_new;
        let blended = data[(at + 150 - s) as usize][0] * g_old + data[(at + 150 - s - 10_000) as usize][0] * g_new;
        assert!((o1[at as usize + 150][0] - blended * (1.0 - stop_curve[150])).abs() < 1e-6);
        // 350 frames into fall (50 frames after double-blend ended, still in 10 ms stop): falls on old lap (lap 0).
        let after = data[(at + 350 - s) as usize][0] * (1.0 - stop_curve[350]);
        assert!((o1[at as usize + 350][0] - after).abs() < 1e-6);

        // 2. LoopIn + LoopOut during the double-blend does not cancel it and starts the new loop on lap 0.
        let mut d2 = long_blends(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        d2.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();
        d2.press(stamp(j - 500, j - 1000, Press::LoopExit)).unwrap();
        d2.press(stamp(j - 400, j - 400, Press::LoopIn)).unwrap();
        d2.press(stamp(j - 300, j - 300, Press::LoopOut)).unwrap();
        let mut o2 = vec![SILENCE; (j as usize) + 100];
        d2.render(&mut o2);
        // Double-blend was not cancelled: at j - 250 it still matches n1 * (1 - n2).
        let [_, n1] = blend_at(b - 250, b);
        let [keep_new, _] = blend_at(250, 500);
        let g_new = n1 * keep_new;
        let g_old = 1.0 - g_new;
        let want = data[12_000 - 250][0] * g_old + data[2_000 - 250][0] * g_new;
        assert_eq!(o2[j as usize - 250][0].to_bits(), want.to_bits());
        assert_eq!(d2.status().looping, Some(Loop { start: 12_000, length: 10_000.0 }));

        // 3. Track ends during the 5 ms tail of a double-blend: pauses at EOF and lets the incoming lap fall smoothly.
        let short_data = ramp_track(12_000);
        let short_beats = Beats::new([2000.0, 12_000.0]);
        let mut d3 = long_blends(rate);
        d3.press(stamp(0, 0, Press::Load(loaded_frames(rate, &short_data, short_beats)))).unwrap();
        d3.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d3.press(stamp(0, 0, Press::Play)).unwrap();
        d3.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        d3.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();
        let tail_exit = j - 50;
        d3.press(stamp(tail_exit, j - 1000, Press::LoopExit)).unwrap();
        let mut o3 = vec![SILENCE; (tail_exit as usize) + short_min + 20];
        d3.render(&mut o3);
        assert_eq!(d3.status().state, State::Paused);
        assert_eq!(d3.status().position, 12_000.0);
        // 30 frames past J (old lap already at EOF): new lap still falls with `1 - n2`.
        let [keep_new, _] = blend_at(50 + 30, short_min);
        let want_tail = short_data[2030][0] * keep_new;
        assert!((o3[(j + 30) as usize][0] - want_tail).abs() < 1e-6);
        assert_eq!(o3[(tail_exit + short_min as u64) as usize], SILENCE);
    }

    #[test]
    fn loop_at_end_of_track_jumps_instead_of_pausing() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(10_000);
        let beats = Beats::new([5_000.0, 10_000.0]);

        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 5000, s + 5000, Press::LoopIn)).unwrap();
        // Heard at 8000 snaps to beat 10000 on the very end of the track (rule 28).
        deck.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();

        let mut out = vec![SILENCE; (s + 18_000) as usize];
        deck.render(&mut out);

        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().looping, Some(Loop { start: 5000, length: 5000.0 }));
        assert_eq!(out[(s + 10_000) as usize][0].to_bits(), data[5000][0].to_bits());
        assert_eq!(out[(s + 15_000) as usize][0].to_bits(), data[5000][0].to_bits());
    }

    #[test]
    fn loop_ending_inside_decoded_chunk_never_underruns() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let beats = Beats::new([1000.0, crate::CHUNK as f64]);
        let (mut writer, track) = Track::new(rate, None);
        writer.push(&ramp_track(crate::CHUNK)).unwrap();
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(beats) }))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 10_000, s + 10_000, Press::LoopOut)).unwrap();

        let mut out = vec![SILENCE; (s + 40_000) as usize];
        deck.render(&mut out);
        assert_eq!(deck.status().missing, 0);
        assert_eq!(deck.status().state, State::Playing);
        drop(writer);
    }

    #[test]
    fn stop_mid_blend_continues_blend_in_fall() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate) as usize;
        let b = (LOOP_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([2000.0, 12_000.0, 22_000.0]);

        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();

        // Pause 200 frames before J (well inside the 40 ms blend).
        let stop_at = s + 12_000 - 200;
        deck.press(stamp(stop_at, stop_at, Press::Play)).unwrap();
        let mut out = vec![SILENCE; (stop_at as usize) + f + 10];
        deck.render(&mut out);

        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().looping, Some(Loop { start: 2000, length: 10_000.0 }));

        let stop_curve = rise(f);
        // 100 frames into the fall: still mid-blend (100 frames before J), multiplied by (1 - stop_curve[100]).
        let i_blend = b - 100;
        let [go, gn] = blend_at(i_blend, b);
        let blended = data[12_000 - 100][0] * go + data[2_000 - 100][0] * gn;
        let want_during = blended * (1.0 - stop_curve[100]);
        assert!((out[stop_at as usize + 100][0] - want_during).abs() < 1e-6);

        // 250 frames into the fall: 50 frames past J (blend finished), only new lap * (1 - stop_curve[250]).
        let want_after = data[2_000 + 50][0] * (1.0 - stop_curve[250]);
        assert!((out[stop_at as usize + 250][0] - want_after).abs() < 1e-6);

        // After fall ends: exact silence.
        assert_eq!(out[stop_at as usize + f], SILENCE);
    }

    #[test]
    fn cue_rule_34_and_set_rate_rule_38() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(40_000);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 7000, s + 7000, Press::LoopOut)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 8000) as usize]);
        assert_eq!(deck.status().looping, Some(Loop { start: 2000, length: 5000.0 }));

        // Cue at 2000 (< 7000) keeps the loop.
        deck.press(stamp(s + 8000, s + 8000, Press::CueDown)).unwrap();
        deck.render(&mut [SILENCE; 10]);
        assert_eq!(deck.status().looping, Some(Loop { start: 2000, length: 5000.0 }));
        assert_eq!(deck.status().position, 2000.0);

        // Play again and change card rate: loop stays on (rule 38).
        deck.press(stamp(s + 8010, s + 8010, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 3000]);
        deck.set_rate(48_000);
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().looping, Some(Loop { start: 2000, length: 5000.0 }));

        // Move cue past loop end via quantize on paused deck -> loop turns off (rule 34).
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().state, State::Paused);
        // Loop stays on after pause.
        assert!(deck.status().looping.is_some());
    }

    #[test]
    fn very_late_loop_out_calculates_lap_in_constant_time() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(60_000);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
        // Render 44100 frames (1 second) ahead, then press LoopOut with `heard` 1 second old (at frame s + 1441).
        // That is a 10 ms (441-frame) loop pressed ~100 laps late!
        let at = s + 1441 + 44_100;
        deck.press(stamp(at, s + 1441, Press::LoopOut)).unwrap();
        let mut out = vec![SILENCE; (at + 1000) as usize];
        deck.render(&mut out);
        assert_eq!(deck.status().looping, Some(Loop { start: 1000, length: 441.0 }));
        let pos = deck.status().position;
        assert!((1000.0..1441.0).contains(&pos), "position {pos} outside loop");
    }

    #[test]
    fn loop_at_frame_zero_blends_silence_before_start() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let b = (LOOP_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = vec![[0.5, -0.5]; 20_000];
        let beats = Beats::new([0.0, 10_000.0, 20_000.0]);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s, s, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 6000, s + 6000, Press::LoopOut)).unwrap();

        let j = (s + 10_000) as usize;
        let mut out = vec![SILENCE; j + 10];
        deck.render(&mut out);
        // Before frame 0 of lap 1 is silence, so during the blend only old * g_old sounds (rule 36).
        for i in [0, b / 2, b - 1] {
            let [go, _] = blend_at(i, b);
            assert_eq!(out[j - b + i][0].to_bits(), (0.5 * go).to_bits());
        }
        assert_eq!(out[j], [0.5, -0.5]);
    }

    #[test]
    fn load_mid_blend_forgets_loop_and_ignores_old_loop_presses() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate) as usize;
        let data = vec![[0.4, 0.4]; 20_000];
        let beats = Beats::new([1000.0, 11_000.0, 20_000.0]);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 7000, s + 7000, Press::LoopOut)).unwrap();
        // Load a second track mid-blend (200 frames before J = s + 11000).
        let load_at = s + 10_800;
        deck.press(stamp(load_at, load_at, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        // LoopIn with heard < load_at must be ignored (rule 39 / 22).
        deck.press(stamp(load_at + 10, load_at - 1, Press::LoopIn)).unwrap();
        deck.render(&mut vec![SILENCE; (load_at + 20) as usize]);

        assert_eq!(deck.status().looping, None);
        assert_eq!(deck.status().mark, None);
        // Old track stays until its fall finishes.
        assert!(deck.take_back().is_none());
        deck.render(&mut vec![SILENCE; f]);
        assert!(deck.take_back().is_some());
    }

    #[test]
    fn real_length_shortens_or_cancels_loop_and_forgets_past_mark() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let (mut writer, track) = Track::new(rate, None);
        writer.push(&vec![[0.2, 0.2]; crate::CHUNK]).unwrap();
        let beats = Beats::new([10_000.0, 20_000.0, 30_000.0]);
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(beats) }))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 16_000, s + 16_000, Press::LoopOut)).unwrap();
        deck.render(&mut vec![SILENCE; (s + 16_100) as usize]);
        assert_eq!(deck.status().looping, Some(Loop { start: 10_000, length: 10_000.0 }));

        // Finish at CHUNK (16384): loop shortens to [10000, 16384] (>= 10 ms) and keeps playing.
        writer.finish();
        deck.render(&mut vec![SILENCE; 5000]);
        assert_eq!(deck.status().looping, Some(Loop { start: 10_000, length: (crate::CHUNK - 10_000) as f64 }));
        assert_eq!(deck.status().state, State::Playing);
    }

    #[test]
    fn mismatched_rate_fractional_loop_stays_exact_and_block_invariant() {
        let card_rate = 44_100;
        let file_rate = 48_000;
        let data: Vec<Frame> = (0..100_000)
            .map(|i| {
                let x = (i as f32 * 0.01).sin() * 0.5;
                [x, -x]
            })
            .collect();
        let beats = Beats::steady(127.0, 0.0, file_rate, 100_000);
        let run = |block: usize| {
            let mut deck = Engine::new(card_rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(file_rate, &data, beats.clone())))).unwrap();
            deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(200, 200, Press::LoopIn)).unwrap();
            deck.press(stamp(500, 500, Press::LoopOut)).unwrap();
            let mut out = vec![SILENCE; 60_000];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };
        let (a, sa) = run(256);
        let (b, sb) = run(127);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        let lp = sa.looping.expect("1-beat quantized loop");
        let expected_len = 60.0 / 127.0 * f64::from(file_rate);
        assert!((lp.length - expected_len).abs() < 1e-6);
    }

    #[test]
    fn eight_stops_in_one_block_during_blend_stays_block_invariant() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(40_000);
        let beats = Beats::new([1000.0, 11_000.0, 21_000.0]);
        let run = |block: usize| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
            deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(s + 1000, s + 1000, Press::LoopIn)).unwrap();
            deck.press(stamp(s + 7000, s + 7000, Press::LoopOut)).unwrap();
            // Inside the 40 ms blend before J = s + 11000, toggle pause/play 8 times within one 256-frame block.
            let base = s + 10_000;
            for i in 0..8u64 {
                let pause_at = base + i * 24;
                let play_at = pause_at + 12;
                deck.press(stamp(pause_at, pause_at, Press::Play)).unwrap();
                deck.press(stamp(play_at, play_at, Press::Play)).unwrap();
            }
            let mut out = vec![SILENCE; (base + 1024) as usize];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            out
        };
        assert_eq!(run(256), run(1));
    }

    #[test]
    fn tempo_clamp_nan_and_preserved_across_load_pause_set_rate() {
        let rate = 44_100;
        let data = ramp_track(10_000);
        let mut deck = Engine::new(rate);
        assert_eq!(deck.status().tempo, 0.0);
        assert_eq!(deck.status().speed, 0.0);

        deck.press(stamp(0, 0, Press::Tempo(0.5))).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().tempo, TEMPO_MAX);

        deck.press(stamp(1, 1, Press::Tempo(-0.9))).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().tempo, -TEMPO_MAX);

        deck.press(stamp(2, 2, Press::Tempo(f64::NAN))).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().tempo, -TEMPO_MAX);

        deck.press(stamp(3, 3, Press::Tempo(0.08))).unwrap();
        deck.press(stamp(3, 3, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(3, 3, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 10]);
        assert_eq!(deck.status().tempo, 0.08);
        assert!((deck.status().speed - 1.08).abs() < 1e-12);

        deck.set_rate(48_000);
        assert_eq!(deck.status().tempo, 0.08);
        assert!((deck.status().speed - 1.08).abs() < 1e-12);
    }

    #[test]
    fn tempo_move_during_start_rise_waits_and_last_move_wins() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let r = frames_in(TEMPO_MS, rate);
        let data = ramp_track(20_000);

        let run = |block: usize| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            // Two moves during the 2 ms rise: only the last (-0.06) takes effect once the rise ends at `s`.
            deck.press(stamp(20, 20, Press::Tempo(0.14))).unwrap();
            deck.press(stamp(50, 50, Press::Tempo(-0.06))).unwrap();
            let mut out = vec![SILENCE; (s + r + 500) as usize];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };

        let (a, sa) = run(256);
        let (b, sb) = run(1);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        // At frame `s` (start_pos), still at 0.0 before moving, then ramps 1.0 -> 0.94 over `r`, then 500 frames at 0.94.
        let want_pos = 0.5 * (1.0 + 0.94) * r as f64 + 500.0 * 0.94;
        assert!((sa.position - want_pos).abs() < 1e-6, "got {}, want {want_pos}", sa.position);
        assert!((sa.speed - 0.94).abs() < 1e-12);
    }

    #[test]
    fn tempo_move_during_fall_does_not_touch_falling_sound() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let f = frames_in(STOP_MS, rate) as usize;
        let data = ramp_track(20_000);

        let run_case = |move_during_fall: bool| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(s + 500, s + 500, Press::Play)).unwrap();
            if move_during_fall {
                deck.press(stamp(s + 600, s + 600, Press::Tempo(0.16))).unwrap();
            }
            let mut out = vec![SILENCE; (s + 500) as usize + f + 20];
            deck.render(&mut out);
            out
        };

        assert_eq!(run_case(false), run_case(true));
    }

    #[test]
    fn tempo_twenty_moves_in_one_block_and_back_to_zero() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(30_000);

        let run = |block: usize| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            // 20 moves inside one 256-frame block, ending back at 0%.
            let base = s + 1000;
            for i in 0..20u64 {
                let t = if i == 19 {
                    0.0
                } else if i % 2 == 0 {
                    0.12
                } else {
                    -0.08
                };
                deck.press(stamp(base + i * 10, base + i * 10, Press::Tempo(t))).unwrap();
            }
            let mut out = vec![SILENCE; (base + 1500) as usize];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };

        let (a, sa) = run(256);
        let (b, sb) = run(1);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        assert_eq!(sa.tempo, 0.0);
        assert_eq!(sa.speed, 1.0);
        // Rule 44: keeps its fraction back at 0%.
        assert!(sa.position.fract() != 0.0, "expected fractional position after returning to 0%");

        // After pausing and restarting at 0% on a whole frame, output is bit-for-bit the file again.
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 200, s + 200, Press::Tempo(0.10))).unwrap();
        deck.press(stamp(s + 700, s + 700, Press::Tempo(0.0))).unwrap();
        deck.render(&mut vec![SILENCE; (s + 1500) as usize]);
        let f_stop = deck.status().frame;
        deck.press(stamp(f_stop, f_stop, Press::Play)).unwrap();
        let pause_wait = frames_in(STOP_MS, rate) + 10;
        deck.render(&mut vec![SILENCE; pause_wait as usize]);
        let start_pos = deck.status().position as usize;
        let f_play = deck.status().frame;
        deck.press(stamp(f_play, f_play, Press::Play)).unwrap();
        let mut out = vec![SILENCE; s as usize + 100];
        deck.render(&mut out);
        for i in 0..100 {
            assert_eq!(out[s as usize + i][0].to_bits(), data[start_pos + i][0].to_bits());
        }
    }

    #[test]
    fn tempo_history_tracks_moves_for_pause_and_loops_and_blend_keeps_length() {
        let rate = 44_100;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(60_000);
        let beats = Beats::new([2_000.0, 12_000.0, 22_000.0]);

        let run = |block: usize| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
            deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
            deck.press(stamp(s + 7000, s + 7000, Press::LoopOut)).unwrap();
            // Move tempo during the 40 ms loop blend before J = s + 12000.
            deck.press(stamp(s + 11_000, s + 11_000, Press::Tempo(0.16))).unwrap();
            deck.press(stamp(s + 11_500, s + 11_500, Press::Tempo(-0.16))).unwrap();
            let mut out = vec![SILENCE; (s + 20_000) as usize];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };

        let (a, sa) = run(256);
        let (b, sb) = run(1);
        assert_eq!(a, b);
        assert_eq!(sa, sb);

        // History pause test: ramp tempo up and down, then pause with `heard` 2000 frames in the past.
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 500, s + 500, Press::Tempo(0.16))).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::Tempo(-0.12))).unwrap();
        deck.render(&mut vec![SILENCE; (s + 2500) as usize]);
        let expected_at_2500 = deck.status().position;
        deck.render(&mut vec![SILENCE; 2000]);
        let now = deck.status().frame;
        deck.press(stamp(now, s + 2500, Press::Play)).unwrap();
        deck.render(&mut [SILENCE; 1]);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, expected_at_2500.round());
    }

    // --- Key lock test stretchers and tests (rules 48 to 54) ---

    /// Test stretcher that writes the middle of its material (`material[reach]`) into every output frame,
    /// so the output reveals the exact track place each grain received.
    struct MiddleStretch {
        hop: usize,
        reach: usize,
        behind: usize,
        lead: usize,
        began: bool,
    }

    impl crate::Stretch for MiddleStretch {
        fn hop(&self) -> usize {
            self.hop
        }
        fn reach(&self) -> usize {
            self.reach
        }
        fn behind(&self) -> usize {
            self.behind
        }
        fn lead(&self) -> usize {
            self.lead
        }
        fn begin(&mut self) {
            self.began = true;
        }
        fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
            assert!(self.began, "grain called without begin");
            assert_eq!(material.len(), 2 * self.reach);
            assert_eq!(out.len(), self.hop);
            assert!(moved <= 2 * self.hop, "moved {moved} > 2 * hop ({})", 2 * self.hop);
            let mid = material.get(self.reach).copied().unwrap_or(SILENCE);
            out.fill(mid);
        }
    }

    fn make_middle_512(_rate: u32) -> Box<dyn crate::Stretch> {
        // Real machine 1 shape at 48 kHz: hop 512, reach 2048, behind 1024, lead 3 (lead*hop > behind).
        Box::new(MiddleStretch { hop: 512, reach: 2048, behind: 1024, lead: 3, began: false })
    }

    fn make_middle_320(_rate: u32) -> Box<dyn crate::Stretch> {
        // Real machine 2 shape: hop 320, reach 960, behind 640, lead 3.
        Box::new(MiddleStretch { hop: 320, reach: 960, behind: 640, lead: 3, began: false })
    }

    fn make_middle_nonround(rate: u32) -> Box<dyn crate::Stretch> {
        // Real machine 3 shape with non-round sizes at 44.1 / 48 / 96 kHz: lead 1, reach ~24 ms.
        let reach = ((24.0 * f64::from(rate) / 1000.0).round() as usize).max(16);
        let hop = (reach / 3).max(7);
        let behind = reach / 2 + 13;
        Box::new(MiddleStretch { hop, reach, behind, lead: 1, began: false })
    }

    /// Contract-checking stretcher: verifies `material.len() == 2 * reach`, `out.len() == hop`, `begin` before every
    /// new sound, `moved <= 2 * hop`, and (when `check_places` is true on a same-rate unlooped encoded track where
    /// frame `i` stores `[i as f32 * 1e-4, 1.0]`) checks `moved` against the places and checks that steady-tempo
    /// places never leave the continuous line by more than 0.5 frames.
    struct ContractStretch {
        hop: usize,
        reach: usize,
        behind: usize,
        lead: usize,
        began: bool,
        grains_since_begin: u64,
        prev_place: Option<i64>,
        check_places: bool,
        /// Optional expected constant speed to check `<= 0.5` frame deviation from some continuous line.
        steady_speed: Option<f64>,
        min_offset: f64,
        max_offset: f64,
    }

    impl crate::Stretch for ContractStretch {
        fn hop(&self) -> usize {
            self.hop
        }
        fn reach(&self) -> usize {
            self.reach
        }
        fn behind(&self) -> usize {
            self.behind
        }
        fn lead(&self) -> usize {
            self.lead
        }
        fn begin(&mut self) {
            self.began = true;
            self.grains_since_begin = 0;
            self.prev_place = None;
            self.min_offset = f64::INFINITY;
            self.max_offset = f64::NEG_INFINITY;
        }
        fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
            assert!(self.began, "begin must be called before grain");
            assert_eq!(material.len(), 2 * self.reach, "material size must be 2 * reach");
            assert_eq!(out.len(), self.hop, "out size must be hop");
            assert!(moved <= 2 * self.hop, "moved {moved} exceeds 2 * hop ({})", 2 * self.hop);

            let mid = material[self.reach];
            if self.check_places && mid[1] > 0.5 {
                let place = (f64::from(mid[0]) * 10_000.0).round() as i64;
                if let Some(prev) = self.prev_place {
                    assert_eq!(
                        place - prev,
                        moved as i64,
                        "moved ({moved}) disagrees with material places ({prev} -> {place})"
                    );
                }
                if let Some(speed) = self.steady_speed {
                    // `place - g * speed * hop` is the implied line intercept; all grains lie within +/-0.5 of one line
                    // iff the spread between min and max intercepts is <= 1.0 frame.
                    let intercept = place as f64 - self.grains_since_begin as f64 * speed * self.hop as f64;
                    self.min_offset = self.min_offset.min(intercept);
                    self.max_offset = self.max_offset.max(intercept);
                    assert!(
                        self.max_offset - self.min_offset <= 1.0001,
                        "grain {} place {place} spread {:.4} exceeds 1.0 frame (+/-0.5 from line)",
                        self.grains_since_begin,
                        self.max_offset - self.min_offset
                    );
                }
                self.prev_place = Some(place);
            }
            self.grains_since_begin += 1;
            out.fill(mid);
        }
    }

    fn make_contract_steady_108(_rate: u32) -> Box<dyn crate::Stretch> {
        Box::new(ContractStretch {
            hop: 320,
            reach: 960,
            behind: 640,
            lead: 3,
            began: false,
            grains_since_begin: 0,
            prev_place: None,
            check_places: true,
            steady_speed: Some(1.08),
            min_offset: f64::INFINITY,
            max_offset: f64::NEG_INFINITY,
        })
    }

    fn make_contract_free(rate: u32) -> Box<dyn crate::Stretch> {
        let reach = ((24.0 * f64::from(rate) / 1000.0).round() as usize).max(16);
        let hop = (reach / 3).max(7);
        let behind = reach / 2 + 11;
        Box::new(ContractStretch {
            hop,
            reach,
            behind,
            lead: 2,
            began: false,
            grains_since_begin: 0,
            prev_place: None,
            check_places: false,
            steady_speed: None,
            min_offset: f64::INFINITY,
            max_offset: f64::NEG_INFINITY,
        })
    }

    /// Track where frame `i` stores `[i as f32, 1.0]` for exact place checking (valid up to 2^24 frames).
    fn exact_index_track(len: usize) -> Vec<Frame> {
        // TrackWriter clamps to LOUDEST (8.0), so scale by 1e-4 to keep exact integers for len <= 80_000.
        (0..len).map(|i| [i as f32 * 1e-4, 1.0]).collect()
    }

    #[test]
    fn key_lock_without_machine_reads_directly() {
        let rate = 44_100;
        let data = ramp_track(20_000);
        let run = |kl: bool| {
            let mut deck = Engine::new(rate);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(0.10))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(kl))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            let mut out = vec![SILENCE; 6000];
            deck.render(&mut out);
            (out, deck.status())
        };
        let (off, s_off) = run(false);
        let (on, s_on) = run(true);
        assert_eq!(off, on);
        assert!(!s_off.key_lock);
        assert!(s_on.key_lock);
    }

    #[test]
    fn key_lock_at_zero_is_bit_exact_and_leaving_zero_prepares_and_blends() {
        let rate = 48_000;
        let s = frames_in(START_MS, rate) as usize;
        let ready = frames_in(KEY_LOCK_READY_MS, rate) as usize;
        let blend_len = frames_in(KEY_LOCK_BLEND_MS, rate) as usize;
        let data = exact_index_track(40_000);

        // Start at 0% with key lock on: output stays bit-for-bit the file (natural, no machine).
        let mut deck = Engine::with_key_lock(rate, Some(make_middle_512));
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut out1 = vec![SILENCE; s + 2000];
        deck.render(&mut out1);
        for i in 0..2000 {
            assert_eq!(out1[s + i][0].to_bits(), data[i][0].to_bits());
        }

        // Now move tempo to +8%: prepares over `ready` frames, blends over `blend_len`, then stretched!
        let move_at = deck.status().frame;
        deck.press(stamp(move_at, move_at, Press::Tempo(0.08))).unwrap();
        let mut out2 = vec![SILENCE; ready + blend_len + 2000];
        deck.render(&mut out2);
        // After `ready + blend_len`, MiddleStretch outputs constant plateaus of length `hop = 512`.
        let stretched_start = ready + blend_len + 512;
        assert_eq!(out2[stretched_start], out2[stretched_start + 1]);
        assert_eq!(out2[stretched_start], out2[stretched_start + 10]);

        // Move back to 0%: stays stretched with no blend (rule 49).
        let back_at = deck.status().frame;
        deck.press(stamp(back_at, back_at, Press::Tempo(0.0))).unwrap();
        let mut out3 = vec![SILENCE; 4000];
        deck.render(&mut out3);
        // Still stretched (hop plateaus of 512).
        let check = 2000;
        assert_eq!(out3[check], out3[check + 1]);
    }

    #[test]
    fn key_lock_middle_stretch_places_and_contract_across_all_three_machines() {
        for (rate, make) in [
            (48_000u32, make_middle_512 as crate::MakeStretch),
            (48_000, make_middle_320),
            (44_100, make_middle_nonround),
            (96_000, make_middle_nonround),
        ] {
            let s = frames_in(START_MS, rate);
            let ready = frames_in(KEY_LOCK_READY_MS, rate);
            let blend = frames_in(KEY_LOCK_BLEND_MS, rate);
            let data = exact_index_track(60_000);

            let run = |block: usize| {
                let mut deck = Engine::with_key_lock(rate, Some(make));
                deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
                deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
                deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
                deck.press(stamp(0, 0, Press::Play)).unwrap();
                let mut out = vec![SILENCE; (ready + blend + 3000) as usize];
                let mut pos = 0;
                while pos < out.len() {
                    let n = block.min(out.len() - pos);
                    deck.render(&mut out[pos..pos + n]);
                    pos += n;
                }
                (out, deck.status())
            };

            let (a, sa) = run(256);
            let (b, sb) = run(127);
            assert_eq!(a, b, "block-size mismatch at rate {rate}");
            assert_eq!(sa, sb);

            // Check that the first kick (frame `s`) was played naturally from track frame 0.
            assert_eq!(a[s as usize][0].to_bits(), data[0][0].to_bits());
            // Check Rule 48: status matches key lock OFF to the last bit!
            let mut off_deck = Engine::new(rate);
            off_deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            off_deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
            off_deck.press(stamp(0, 0, Press::Play)).unwrap();
            off_deck.render(&mut vec![SILENCE; a.len()]);
            assert_eq!(sa.position.to_bits(), off_deck.status().position.to_bits());
            assert_eq!(sa.speed.to_bits(), off_deck.status().speed.to_bits());
        }

        // Contract check at steady +8% on exact encoded index track at 48 kHz.
        let rate = 48_000u32;
        let data = exact_index_track(50_000);
        let mut deck = Engine::with_key_lock(rate, Some(make_contract_steady_108));
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
        deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.render(&mut vec![SILENCE; 15_000]);
    }

    #[test]
    fn key_lock_contract_verifies_moved_and_line_deviation_with_encoded_places() {
        let rate = 48_000u32;
        let s = frames_in(START_MS, rate);
        let ready = frames_in(KEY_LOCK_READY_MS, rate);
        // Continuous line intercept for grain 0: `n_0 = ready + behind(1024) - lead(3) * hop(512)`.
        struct ExactLineContract {
            hop: usize,
            reach: usize,
            behind: usize,
            lead: usize,
            began: bool,
            grains: u64,
            prev: Option<i64>,
            u0: f64,
            speed: f64,
        }
        impl crate::Stretch for ExactLineContract {
            fn hop(&self) -> usize {
                self.hop
            }
            fn reach(&self) -> usize {
                self.reach
            }
            fn behind(&self) -> usize {
                self.behind
            }
            fn lead(&self) -> usize {
                self.lead
            }
            fn begin(&mut self) {
                self.began = true;
                self.grains = 0;
                self.prev = None;
            }
            fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
                assert!(self.began);
                assert_eq!(material.len(), 2 * self.reach);
                assert_eq!(out.len(), self.hop);
                assert!(moved <= 2 * self.hop);
                let mid = material[self.reach];
                if mid[1] > 0.5 {
                    let place = (f64::from(mid[0]) * 10_000.0).round() as i64;
                    if let Some(prev) = self.prev {
                        assert_eq!(place - prev, moved as i64, "moved {moved} != {place} - {prev}");
                    }
                    let expected = self.u0 + self.grains as f64 * self.speed * self.hop as f64;
                    assert!(
                        (place as f64 - expected).abs() <= 0.5001,
                        "grain {} place {place} left exact line {expected} by {}",
                        self.grains,
                        (place as f64 - expected).abs()
                    );
                    self.prev = Some(place);
                }
                self.grains += 1;
                out.fill(mid);
            }
        }
        fn make_exact_line(rate: u32) -> Box<dyn crate::Stretch> {
            let s = frames_in(START_MS, rate) as i64;
            let ready = frames_in(KEY_LOCK_READY_MS, rate) as i64;
            let n0 = ready + 1024 - 3 * 512;
            let speed = 1.07;
            let u0 = (n0 - s) as f64 * speed;
            Box::new(ExactLineContract {
                hop: 512,
                reach: 2048,
                behind: 1024,
                lead: 3,
                began: false,
                grains: 0,
                prev: None,
                u0,
                speed,
            })
        }

        let data = exact_index_track(60_000);
        let mut deck = Engine::with_key_lock(rate, Some(make_exact_line));
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Tempo(0.07))).unwrap();
        deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut out = vec![SILENCE; 20_000];
        deck.render(&mut out);

        // Verify output frame at `ready + 2*512 + 100` (after 10 ms blend) matches `line(grain_middle)`.
        let grain_idx = 2u64;
        let sample_frame = (ready + grain_idx * 512 + 100) as usize;
        let got_place = (f64::from(out[sample_frame][0]) * 10_000.0).round();
        let n_mid = ready + grain_idx * 512 + 1024;
        let want_place = ((n_mid - s) as f64 * 1.07).round();
        assert!((got_place - want_place).abs() <= 1.0, "got {got_place}, want {want_place}");
    }

    #[test]
    fn key_lock_stop_while_preparing_and_50_switches_in_a_second() {
        let rate = 44_100;
        let data = exact_index_track(80_000);

        // 1. Stop while preparing, then restart cleanly (block-size invariant).
        let run_stop_prep = |block: usize| {
            let mut deck = Engine::with_key_lock(rate, Some(make_middle_320));
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(0.12))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            // Pause 25 ms in (mid-preparation), then play again 10 ms later.
            deck.press(stamp(1100, 1100, Press::Play)).unwrap();
            deck.press(stamp(1550, 1550, Press::Play)).unwrap();
            let mut out = vec![SILENCE; 8000];
            let mut pos = 0;
            while pos < out.len() {
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            out
        };
        assert_eq!(run_stop_prep(256), run_stop_prep(64));

        // 2. 50 switches of key lock in 1 second (every 20 ms), starting from stretched.
        let run_50 = |block: usize| {
            let mut deck = Engine::with_key_lock(rate, Some(make_middle_512));
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(-0.14))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            let mut out = vec![SILENCE; 50_000];
            let mut pos = 0usize;
            let mut next_switch = 4000u64;
            let mut switches = 0usize;
            let mut on = true;
            while pos < out.len() {
                while switches < 50 && next_switch < (pos + block) as u64 {
                    on = !on;
                    let _ = deck.press(stamp(next_switch, next_switch, Press::KeyLock(on)));
                    next_switch += 882; // 20 ms
                    switches += 1;
                }
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            (out, deck.status())
        };
        let (a, sa) = run_50(256);
        let (b, sb) = run_50(127);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        assert!(a.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    }

    #[test]
    fn key_lock_10ms_loop_late_out_exit_load_and_set_rate() {
        let rate = 44_100;
        let data = exact_index_track(80_000);
        let data_48 = exact_index_track(80_000);

        // 10 ms loop with key lock on, mismatched file rate (48 -> 44.1 kHz), early Out, Exit, late Out, Load, set_rate.
        let run = |block: usize| {
            let mut deck = Engine::with_key_lock(rate, Some(make_contract_free));
            deck.press(stamp(0, 0, Press::Load(loaded_frames(48_000, &data_48, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(0.16))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            // After stretched (> 70 ms = 3087 frames), mark a 10 ms loop (480 frames at 48 kHz).
            deck.press(stamp(4000, 4000, Press::LoopIn)).unwrap();
            deck.press(stamp(4500, 4500, Press::LoopOut)).unwrap();
            // Exit after ~10 laps, then late LoopIn/LoopOut, then Load a second track mid-stretched!
            deck.press(stamp(9000, 9000, Press::LoopExit)).unwrap();
            deck.press(stamp(10_000, 10_000, Press::LoopIn)).unwrap();
            deck.press(stamp(12_000, 10_600, Press::LoopOut)).unwrap();
            deck.press(stamp(14_000, 14_000, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(14_050, 14_050, Press::Play)).unwrap();

            let mut out = vec![SILENCE; 22_000];
            let mut pos = 0;
            while pos < out.len() {
                if pos == 19_200 {
                    deck.set_rate(48_000);
                }
                let n = block.min(out.len() - pos);
                deck.render(&mut out[pos..pos + n]);
                while deck.take_back().is_some() {}
                pos += n;
            }
            (out, deck.status())
        };

        let (a, sa) = run(256);
        let (b, sb) = run(100);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        assert_eq!(sa.state, State::Playing);
        assert!(sa.key_lock);
        assert!(a.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    }

    #[test]
    fn key_lock_falls_at_end_of_track_and_counts_decode_lookahead() {
        /// Stretcher that averages its whole material window (so it still produces audio from the left half of its
        /// window right after the end of the track, exercising rule 54's 10 ms end-of-track fall).
        struct WindowAvgStretch;
        impl crate::Stretch for WindowAvgStretch {
            fn hop(&self) -> usize {
                320
            }
            fn reach(&self) -> usize {
                1280
            }
            fn behind(&self) -> usize {
                640
            }
            fn lead(&self) -> usize {
                2
            }
            fn begin(&mut self) {}
            fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
                let mut sum = [0.0_f32; 2];
                for &[l, r] in material {
                    sum[0] += l;
                    sum[1] += r;
                }
                let inv = 1.0 / material.len().max(1) as f32;
                out.fill([sum[0] * inv, sum[1] * inv]);
            }
        }
        fn make_avg(_rate: u32) -> Box<dyn crate::Stretch> {
            Box::new(WindowAvgStretch)
        }

        let rate = 48_000;
        let stop_f = frames_in(STOP_MS, rate) as usize;
        // Rule 54: stretched sound falls for 10 ms at the end of the track.
        let data = vec![[0.5, -0.5]; 6000];
        let mut deck = Engine::with_key_lock(rate, Some(make_avg));
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Tempo(0.10))).unwrap();
        deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        let mut out = vec![SILENCE; 8000];
        deck.render(&mut out);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 6000.0);
        // Track ends around frame `96 + 6000 / 1.10 = 5551`; stretched fall continues past it for `stop_f` frames.
        let end_approx = 96 + (6000.0 / 1.10) as usize;
        assert!(out[end_approx + 50][0].abs() > 0.01, "expected stretched fall past track end");
        assert!(out[end_approx + stop_f - 50][0].abs() < out[end_approx + 50][0].abs());
        assert_eq!(out[end_approx + stop_f + 20], SILENCE);

        // Rule 53: streaming decode counts machine lookahead and recovers cleanly.
        let (mut writer, track) = Track::new(rate, None);
        let mut d2 = Engine::with_key_lock(rate, Some(make_middle_512));
        d2.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
        d2.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
        d2.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        // Push only 60 ms (2880 frames): without key lock 50 ms would start, but with behind=1024 + reach=2048
        // (~3072 extra frames) it must still wait!
        writer.push(&vec![[0.4, 0.4]; 2880]).unwrap();
        d2.render(&mut vec![SILENCE; 256]);
        assert_eq!(d2.status().missing, 256);

        // Push enough decoded audio (CHUNK = 16384 frames): starts and plays cleanly.
        writer.push(&vec![[0.4, 0.4]; crate::CHUNK]).unwrap();
        writer.finish();
        let mut out2 = vec![SILENCE; 6000];
        d2.render(&mut out2);
        assert!(out2[5000][0].abs() > 0.1);
    }

    #[test]
    fn late_exit_past_track_end_at_plus_8_with_and_without_key_lock() {
        let rate = 48_000u32;
        let s = frames_in(START_MS, rate);
        let track_len = 12_000usize;
        let data = vec![[0.5, -0.5]; track_len];
        // Include two beats strictly before track end so LoopIn quantizes to 4000 (rule 18) and LoopOut to 12_000.
        let beats = Beats::new([2000.0, 4000.0, 12_000.0]);
        let b_len = blend_frames(LOOP_LONG_MS, Loop { start: 4000, length: 8000.0 }, rate, rate);
        // At +8% from frame 0, straight place reaches 12_000 at `s + ceil(12_000 / 1.08) = 96 + 11_112 = 11_208`.
        let jump = s + (12_000.0 / 1.08_f64).ceil() as u64;

        // 1. Exit after lap 1 began (`at = jump + 400`), heard in lap 0 (`jump - 400`), so lap 0 is past `12_000`.
        let at_after = jump + 400;
        let run_case = |make: Option<MakeStretch>, kl: bool, at_exit: u64, heard_exit: u64, block: usize| {
            let mut deck = Engine::with_key_lock(rate, make);
            deck.set_loop_blend(LOOP_LONG_MS);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
            deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(kl))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(4000, 4000, Press::LoopIn)).unwrap();
            deck.press(stamp(8000, 8000, Press::LoopOut)).unwrap();
            deck.press(stamp(at_exit, heard_exit, Press::LoopExit)).unwrap();

            let total = (at_exit as usize) + b_len + 2000;
            let mut out = vec![SILENCE; total];
            let mut pos = 0;
            let mut status_after = None;
            while pos < total {
                let n = block.min(total - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
                if status_after.is_none() && pos as u64 > at_exit {
                    status_after = Some(deck.status());
                }
            }
            (out, status_after.unwrap(), deck.status())
        };

        let (off_out, off_mid, off_end) = run_case(None, false, at_after, jump - 400, 1);
        let (off_blk, _, _) = run_case(None, false, at_after, jump - 400, 127);
        assert_eq!(off_out, off_blk, "direct late exit past end must be block-size invariant");
        assert_eq!(off_mid.state, State::Paused);
        assert_eq!(off_mid.position, track_len as f64);
        assert_eq!(off_mid.looping, None);
        assert_eq!(off_end.position, track_len as f64);
        for k in 0..b_len {
            let want = 0.5 * blend_at(k, b_len)[0];
            let got = off_out[at_after as usize + k][0];
            assert!((got - want).abs() < 1e-4, "direct blend fall k={k}: got {got}, want {want}");
        }
        assert!(off_out[at_after as usize + b_len..].iter().all(|&f| f == SILENCE));

        for make in [make_middle_512 as MakeStretch, make_middle_nonround as MakeStretch] {
            let (kl_out, kl_mid, kl_end) = run_case(Some(make), true, at_after, jump - 400, 1);
            let (kl_blk, _, _) = run_case(Some(make), true, at_after, jump - 400, 127);
            assert_eq!(kl_out, kl_blk, "stretched late exit past end must be block-size invariant");
            // Rule 48: status matches key lock OFF to the last bit.
            assert_eq!(kl_mid.state, State::Paused);
            assert_eq!(kl_mid.position.to_bits(), off_mid.position.to_bits());
            assert_eq!(kl_mid.looping, None);
            assert_eq!(kl_end.position.to_bits(), off_end.position.to_bits());
            // The stretched old lap falls with the exact blend curve and then reaches silence.
            for k in 0..b_len {
                let want = 0.5 * blend_at(k, b_len)[0];
                let got = kl_out[at_after as usize + k][0];
                assert!((got - want).abs() < 1e-4, "stretched blend fall k={k}: got {got}, want {want}");
            }
            assert!(kl_out[at_after as usize + b_len..].iter().all(|&f| f == SILENCE));
        }

        // 2. Exit in the blend that leaves the lap that was heard: the way back begins at once, and ends at `jump` with the
        // track. Both laps have the same sound, so nothing shows before.
        let at_mid = jump - 500;
        for (make, kl) in [(None, false), (Some(make_middle_320 as MakeStretch), true)] {
            let (out, _, end) = run_case(make, kl, at_mid, jump - 1000, 64);
            assert_eq!(out, run_case(make, kl, at_mid, jump - 1000, 1).0);
            assert_eq!((end.state, end.position), (State::Paused, track_len as f64));
            // Between two numbers, the hard end of the file rings a little before it comes, and its last frames go down.
            let (steady, near_end) = out[at_mid as usize - 1000..jump as usize - 4].split_at(1300);
            assert!(steady.iter().all(|f| (f[0] - 0.5).abs() < 1e-3), "key lock {kl}: a hole before the end");
            assert!(near_end.iter().all(|f| (f[0] - 0.5).abs() < 0.1), "key lock {kl}: a hole at the end");
            // With key lock the sound falls over 10 ms at the most.
            let quiet = jump as usize + if kl { frames_in(STOP_MS, rate) as usize } else { 0 };
            assert!(out[quiet..].iter().all(|&f| f == SILENCE), "key lock {kl}: it sounds after the end");
        }

        // 3. Exit in the blend at the end of lap 1, heard in lap 0: it waits for the end of the blend, and lands past the
        // end of the track.
        let jump = s + (20_000.0 / 1.08_f64).ceil() as u64;
        let (at_mid, heard) = (jump - 500, jump - 8000);
        let (off_ch, _, off_ch_end) = run_case(None, false, at_mid, heard, 64);
        let (kl_ch, _, kl_ch_end) = run_case(Some(make_middle_320), true, at_mid, heard, 64);
        let (kl_ch_1, _, _) = run_case(Some(make_middle_320), true, at_mid, heard, 1);
        assert_eq!(kl_ch, kl_ch_1);
        assert_eq!(off_ch_end.state, State::Paused);
        assert_eq!(kl_ch_end.state, State::Paused);
        assert_eq!(off_ch_end.position, track_len as f64);
        assert_eq!(kl_ch_end.position, track_len as f64);
        for k in 0..b_len {
            let want = 0.5 * blend_at(k, b_len)[0];
            assert!((off_ch[jump as usize + k][0] - want).abs() < 1e-4);
            assert!((kl_ch[jump as usize + k][0] - want).abs() < 1e-4);
        }
        assert!(off_ch[jump as usize + b_len..].iter().all(|&f| f == SILENCE));
        assert!(kl_ch[jump as usize + b_len..].iter().all(|&f| f == SILENCE));
    }

    #[test]
    fn play_heard_just_before_late_exit_end_at_plus_8() {
        let rate = 48_000u32;
        let s = frames_in(START_MS, rate);
        let track_len = 12_000usize;
        let data = vec![[0.5, -0.5]; track_len];
        let beats = Beats::new([2000.0, 4000.0, 12_000.0]);
        let jump = s + (12_000.0 / 1.08_f64).ceil() as u64;
        let at_exit = jump + 400;
        let play_at = at_exit + 100;
        let play_heard = at_exit - 50;

        // Since the Exit, that moment counts as a place on lap 0, past the end. So the deck pauses on the last frame.
        let expected_pos = (track_len - 1) as f64;

        for (make, kl) in [(None, false), (Some(make_middle_512 as MakeStretch), true)] {
            // Case A: Play heard 50 frames BEFORE `at_exit` -> rule 13 late pause at the place heard.
            let mut deck = Engine::with_key_lock(rate, make);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
            deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
            deck.press(stamp(0, 0, Press::KeyLock(kl))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.press(stamp(4000, 4000, Press::LoopIn)).unwrap();
            deck.press(stamp(8000, 8000, Press::LoopOut)).unwrap();
            deck.press(stamp(at_exit, jump - 400, Press::LoopExit)).unwrap();

            deck.render(&mut vec![SILENCE; (at_exit + 10) as usize]);
            assert_eq!(deck.status().state, State::Paused);
            assert_eq!(deck.status().position, track_len as f64);

            deck.press(stamp(play_at, play_heard, Press::Play)).unwrap();
            deck.render(&mut vec![SILENCE; 200]);
            assert_eq!(deck.status().state, State::Paused);
            assert_eq!(deck.status().position, expected_pos);

            // Case B: Play heard AT `at_exit` (not before the end) -> does nothing, stays at `track_len`.
            let mut d2 = Engine::with_key_lock(rate, make);
            d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
            d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
            d2.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
            d2.press(stamp(0, 0, Press::KeyLock(kl))).unwrap();
            d2.press(stamp(0, 0, Press::Play)).unwrap();
            d2.press(stamp(4000, 4000, Press::LoopIn)).unwrap();
            d2.press(stamp(8000, 8000, Press::LoopOut)).unwrap();
            d2.press(stamp(at_exit, jump - 400, Press::LoopExit)).unwrap();
            d2.press(stamp(play_at, at_exit, Press::Play)).unwrap();
            d2.render(&mut vec![SILENCE; (play_at + 100) as usize]);
            assert_eq!(d2.status().state, State::Paused);
            assert_eq!(d2.status().position, track_len as f64);
        }
    }

    #[test]
    fn track_turns_out_shorter_during_blend_while_tempo_moves() {
        let rate = 48_000u32;
        let beats = Arc::new(Beats::new([10_000.0, 40_000.0]));

        // Test both:
        // - `real_len = 39_800`, cut at frame 38_400 (mid-blend while still sounding, before `old_pos` reaches `real_len`)
        // - `real_len = 39_000`, cut at frame 39_400 (mid-blend after `old_pos` already passed `real_len`)
        for (real_len, render_before_cut) in [(39_800usize, 38_400usize), (39_000usize, 39_400usize)] {
            let data: Vec<Frame> = (0..real_len)
                .map(|i| {
                    let x = (i as f32 * 0.01).sin() * 0.4;
                    [x, -x]
                })
                .collect();

            let run_shortened = |make: Option<MakeStretch>, kl: bool, exit_mid_blend: bool| {
                let (mut writer, track) = Track::new(rate, None);
                writer.push(&data).unwrap();
                let mut deck = Engine::with_key_lock(rate, make);
                deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: beats.clone() }))).unwrap();
                deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
                deck.press(stamp(0, 0, Press::KeyLock(kl))).unwrap();
                deck.press(stamp(0, 0, Press::Play)).unwrap();
                deck.press(stamp(10_200, 10_200, Press::LoopIn)).unwrap();
                deck.press(stamp(30_000, 30_000, Press::LoopOut)).unwrap();

                // Move tempo to +12% right as the blend begins, then reverse to -8% when the track turns out shorter.
                deck.render(&mut vec![SILENCE; 37_900]);
                deck.press(stamp(37_900, 37_900, Press::Tempo(0.12))).unwrap();
                deck.render(&mut vec![SILENCE; render_before_cut - 37_900]);
                let cut_frame = deck.status().frame;
                deck.press(stamp(cut_frame, cut_frame, Press::Tempo(-0.08))).unwrap();
                if exit_mid_blend {
                    deck.press(stamp(cut_frame + 50, cut_frame - 800, Press::LoopExit)).unwrap();
                }
                writer.finish();

                let mut positions = Vec::new();
                let mut out = vec![SILENCE; 6000];
                for chunk in out.chunks_mut(64) {
                    deck.render(chunk);
                    let st = deck.status();
                    assert!(st.position <= real_len as f64, "position {} past real end {}", st.position, real_len);
                    positions.push(st.position);
                }
                assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
                (positions, deck.status())
            };

            let (off_pos, off_st) = run_shortened(None, false, false);
            let (kl_pos, kl_st) = run_shortened(Some(make_middle_320), true, false);
            assert_eq!(off_st.state, State::Playing);
            assert_eq!(off_st.looping, Some(Loop { start: 10_000, length: (real_len - 10_000) as f64 }));
            assert_eq!(kl_st.state, State::Playing);
            assert_eq!(kl_st.looping, off_st.looping);
            assert_eq!(off_pos.len(), kl_pos.len());
            for (a, b) in off_pos.iter().zip(&kl_pos) {
                assert_eq!(a.to_bits(), b.to_bits(), "Rule 48 position mismatch: {a} vs {b}");
            }

            // With Exit mid-blend after rebase_on_end: pauses at `real_len` cleanly both with and without key lock.
            let (off_ex_pos, off_ex_st) = run_shortened(None, false, true);
            let (kl_ex_pos, kl_ex_st) = run_shortened(Some(make_middle_320), true, true);
            assert_eq!(off_ex_st.state, State::Paused);
            assert_eq!(off_ex_st.position, real_len as f64);
            assert_eq!(kl_ex_st.state, State::Paused);
            assert_eq!(kl_ex_st.position, real_len as f64);
            for (a, b) in off_ex_pos.iter().zip(&kl_ex_pos) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
    }

    #[test]
    fn loop_cut_under_a_machine_that_gets_ready() {
        let rate = 48_000u32;
        let ready = frames_in(KEY_LOCK_READY_MS, rate);
        let blend = frames_in(KEY_LOCK_BLEND_MS, rate);
        let beats = Arc::new(Beats::new([10_000.0, 50_000.0]));

        // `TrackWriter` publishes full `CHUNK`s (2 * 16_384 = 32_768) before `finish()`.
        // Start preparing at frame 24_500 and cut at 26_500 (pos ~28_516 at +8%, well before 32_768 decoded):
        // - `33_000`: lead grains already read past the new blend start (`33_000 - 1920 = 31_080`), so prep restarts.
        // - `40_000`: lead grains have not reached `40_000 - 1920 = 38_080`, so prep keeps going with the new loop.
        for (cut_len, expect_restart) in [(33_000usize, true), (40_000usize, false)] {
            // Encode each frame `i` as `[i as f32 * 1e-4, 1.0]` so `MiddleStretch` reveals the exact track frame.
            let data = exact_index_track(cut_len);

            for make in [make_middle_512 as MakeStretch, make_middle_nonround as MakeStretch] {
                let run_one = |with_kl: bool| {
                    let (mut writer, track) = Track::new(rate, None);
                    writer.push(&data).unwrap();
                    let mut deck = Engine::with_key_lock(rate, with_kl.then_some(make));
                    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: beats.clone() }))).unwrap();
                    deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
                    deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
                    deck.press(stamp(0, 0, Press::Play)).unwrap();
                    deck.press(stamp(10_500, 10_500, Press::LoopIn)).unwrap();
                    deck.press(stamp(14_000, 14_000, Press::LoopOut)).unwrap();

                    // Start preparing key lock at frame 24_500 (so by 26_500 lead grains have run, not ready yet).
                    if with_kl {
                        deck.press(stamp(24_500, 24_500, Press::KeyLock(true))).unwrap();
                    }
                    deck.render(&mut vec![SILENCE; 26_500]);
                    if with_kl {
                        assert!(deck.preparing.is_some(), "machine should still be preparing when cut arrives");
                    }

                    // Cut the track length right under the preparing machine!
                    writer.finish();

                    let after_frames = (ready + blend + 6000) as usize;
                    let mut out = vec![SILENCE; after_frames];
                    let mut statuses = Vec::new();
                    for chunk in out.chunks_mut(128) {
                        deck.render(chunk);
                        let st = deck.status();
                        assert!(st.position <= cut_len as f64, "position {} past cut {}", st.position, cut_len);
                        statuses.push((st.state, st.position, st.looping));
                    }
                    (out, statuses)
                };

                let (_, off_st) = run_one(false);
                let (kl_out, kl_st) = run_one(true);

                // Rule 48: state, position, and shortened loop match key lock OFF at every step.
                assert_eq!(off_st.len(), kl_st.len());
                for (a, b) in off_st.iter().zip(&kl_st) {
                    assert_eq!(a.0, b.0);
                    assert_eq!(a.1.to_bits(), b.1.to_bits());
                    assert_eq!(a.2, b.2);
                }
                let final_loop = kl_st.last().unwrap().2;
                assert_eq!(final_loop, Some(Loop { start: 10_000, length: (cut_len - 10_000) as f64 }));

                // Once stretched (after `ready + blend`), every output frame comes from inside `[10_000, cut_len)`
                // and never reads silence past `cut_len` (right channel stays > 0.5).
                let check_from = (ready + blend + 1500) as usize;
                for (idx, frame) in kl_out[check_from..].iter().enumerate() {
                    assert!(
                        frame[1] > 0.5,
                        "cut_len={cut_len} (restart={expect_restart}) frame +{} read past track end: {:?}",
                        idx,
                        frame
                    );
                    let place = (f64::from(frame[0]) * 10_000.0).round();
                    assert!(
                        place >= 10_000.0 - 2000.0 && place <= cut_len as f64 + 1.0,
                        "cut_len={cut_len} frame +{} out of shortened loop: place={place}",
                        idx
                    );
                }
            }
        }
    }

    #[test]
    fn exit_history_shift_applies_to_pause_loop_in_out_and_two_exits() {
        let rate = 48_000;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(120_000);

        // 1. Pause after an Exit that went back uses the corrected lap position.
        let mut d1 = Engine::new(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d1.press(stamp(0, 0, Press::Play)).unwrap();
        d1.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        d1.press(stamp(s + 20_000, s + 20_000, Press::LoopOut)).unwrap();
        // Jump J1 = s + 20000. Exit heard at s + 19900 (lap 0), takes effect at s + 20500 (on lap 1).
        d1.press(stamp(s + 20_500, s + 19_900, Press::LoopExit)).unwrap();
        // Pause heard at s + 20200 (after J1, before Exit took effect) must land on lap 0: 20200, not 10200.
        d1.press(stamp(s + 20_800, s + 20_200, Press::Play)).unwrap();
        d1.render(&mut vec![SILENCE; (s + 21_000) as usize]);
        assert_eq!(d1.status().state, State::Paused);
        assert_eq!(d1.status().position, 20_200.0);

        // 2. Two Exits within 1 s both correct their own undone jumps for later presses.
        let mut d2 = Engine::new(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        // Loop 1: [10000, 12000], J1 = s + 12000.
        d2.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        d2.press(stamp(s + 12_000, s + 12_000, Press::LoopOut)).unwrap();
        // Exit 1 goes back from lap 1 to lap 0 at s + 12500.
        d2.press(stamp(s + 12_500, s + 11_900, Press::LoopExit)).unwrap();
        // Loop 2: In heard at s + 12200 -> corrected to 12200; Out heard at s + 14200 -> [12200, 14200].
        d2.press(stamp(s + 12_800, s + 12_200, Press::LoopIn)).unwrap();
        d2.press(stamp(s + 14_200, s + 14_200, Press::LoopOut)).unwrap();
        // Exit 2 goes back from lap 1 of Loop 2 to lap 0 of Loop 2 at s + 14700.
        d2.press(stamp(s + 14_700, s + 14_100, Press::LoopExit)).unwrap();
        // Pause heard at s + 14400 (after Loop 2's jump, before Exit 2) -> corrected to 14400.
        d2.press(stamp(s + 15_000, s + 14_400, Press::Play)).unwrap();
        d2.render(&mut vec![SILENCE; (s + 15_200) as usize]);
        assert_eq!(d2.status().state, State::Paused);
        assert_eq!(d2.status().position, 14_400.0);
    }

    #[test]
    fn cue_paused_inside_loop_wraps_to_start_only_with_quantize() {
        let rate = 48_000;
        let s = frames_in(START_MS, rate);
        let data = ramp_track(60_000);
        let beats = Beats::new([10_000.0, 20_000.0, 30_000.0]);

        // Quantize ON, paused at 18_000 (inside [10_000, 20_000]): nearest beat 20_000 wraps cue to 10_000, keeps loop.
        let mut d1 = Engine::new(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats.clone())))).unwrap();
        d1.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d1.press(stamp(0, 0, Press::Play)).unwrap();
        d1.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        d1.press(stamp(s + 18_000, s + 18_000, Press::LoopOut)).unwrap();
        d1.press(stamp(s + 18_000, s + 18_000, Press::Play)).unwrap();
        d1.press(stamp(s + 19_000, s + 19_000, Press::CueDown)).unwrap();
        d1.render(&mut vec![SILENCE; (s + 20_000) as usize]);
        assert_eq!(d1.status().cue, 10_000);
        assert_eq!(d1.status().position, 10_000.0);
        assert_eq!(d1.status().looping, Some(Loop { start: 10_000, length: 10_000.0 }));

        // Quantize OFF, paused at 19_999 (1 frame before start + O(1) = 20_000): Cue moves to 19_999 and turns loop off.
        let mut d2 = Engine::new(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        d2.press(stamp(s + 18_000, s + 18_000, Press::LoopOut)).unwrap();
        d2.press(stamp(s + 19_999, s + 19_999, Press::Play)).unwrap();
        d2.press(stamp(s + 20_100, s + 20_100, Press::Quantize(false))).unwrap();
        d2.press(stamp(s + 20_100, s + 20_100, Press::CueDown)).unwrap();
        d2.render(&mut vec![SILENCE; (s + 20_200) as usize]);
        assert_eq!(d2.status().cue, 19_999);
        assert_eq!(d2.status().position, 19_999.0);
        assert_eq!(d2.status().looping, None);
    }
}
