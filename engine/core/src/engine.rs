use crate::falls::{BlendWeight, Fall, FallCtx, Falls, Loudness};
use crate::history::HistoryRing;
use crate::key_lock::{BaseVoice, OutgoingVoice, StretchPool, StretchedFall, VoiceMode, first_mat_for_straight};
use crate::loops::{
    ActiveBlend, BLEND_CHUNK, Mark, PendingExit, blend_frames, jump_blend_len, lap_at_place, max_blend_frames,
    min_loop_frames, nearest_beat_inclusive, one_beat_gap, short_blend_frames, wrap_paused_pos,
};
use crate::path::{Bends, Path};
use crate::place::{Line, Playhead, fall_before_underrun_speed, round_pause_pos};
use crate::ring::{QueuedPress, RingQueue};
use crate::scratch::{HandMode, new_own};
use crate::sinc::{SincScratch, SincTable};
use crate::{
    Deck, Frame, HAND_ROOM, HEARD_MAX, Hand, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, Loaded, Loop, MAX_FRAMES,
    MakeStretch, Press, ROOM, SILENCE, Stamped, State, Status, TEMPO_MAX, TEMPO_MS, TOUCH_MS, Wheel, blend_at, rise,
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
pub(crate) struct TrackSnap {
    pub len: Option<u64>,
    pub decoded: u64,
}

/// Information kept when a playing track reaches its end, for rule 13's late pause.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EndedInfo {
    pub end_frame: u64,
    pub head: Playhead,
}

/// Active playback phase while `state` is `Playing` or `Previewing`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Playback {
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

/// The real deck. Its rules are in `engine/SPEC.md` (rules 1 to 70).
#[derive(Debug)]
pub struct Engine {
    pub(crate) rate: u32,
    pub(crate) frame: u64,
    pub(crate) rate_change_frame: u64,
    pub(crate) state: State,
    pub(crate) track: Option<Loaded>,
    /// Real length of `track` as of the last block snapshot (rule 24), so `status()` never reads past it.
    pub(crate) known_len: Option<u64>,
    track_count: u64,
    pub(crate) position: f64,
    pub(crate) cue: u64,
    pub(crate) quantize: bool,
    pub(crate) tempo: f64,
    pub(crate) key_lock: bool,
    pub(crate) mark: Option<Mark>,
    pub(crate) looping: Option<Loop>,
    loop_seq: u32,
    pub(crate) missing: u64,

    pub(crate) playback: Playback,
    /// Current key-lock reading mode while `playback` is `Sounding`.
    pub(crate) voice: VoiceMode,
    /// Grain machine slot (`0` or `1`) currently preparing for key lock, if any.
    pub(crate) preparing: Option<usize>,
    /// Active 10 ms fall of a stopped stretched sound, if any (at most one can exist at a time).
    pub(crate) stretched_fall: Option<StretchedFall>,
    /// Cue was held when the track reached its end, so releasing Cue still returns to `cue` (rule 16).
    pub(crate) cue_held_at_end: bool,
    /// Set when a `Playing` track auto-pauses at the end, for rule 13's late pause.
    pub(crate) ended_while_playing: Option<EndedInfo>,
    /// Rules 22 and 39: presses (except Cue release) with `heard < ignore_before` are ignored.
    pub(crate) ignore_before: u64,

    /// Last accepted press's effective `at`, so later presses never take effect before earlier ones (rule 3).
    last_press_at: u64,
    queue: RingQueue<QueuedPress>,
    pending_loads: usize,
    returned: RingQueue<Loaded>,

    pub(crate) start_frames: u64,
    pub(crate) stop_frames: usize,
    pub(crate) max_fall_frames: usize,
    pub(crate) tempo_frames: u64,
    pub(crate) touch_frames: u64,
    pub(crate) key_lock_ready_frames: u64,
    pub(crate) key_lock_blend_frames: usize,
    max_heard_frames: u64,
    pub(crate) rise_start: Box<[f32]>,
    pub(crate) rise_stop: Box<[f32]>,
    pub(crate) falls: Falls,
    pub(crate) history: HistoryRing,
    pub(crate) sinc: SincTable,
    pub(crate) read_scratch: SincScratch,
    pub(crate) blend_scratch: Box<[Frame]>,
    make_stretch: Option<MakeStretch>,
    pub(crate) stretch_pool: Option<StretchPool>,
    pub(crate) path: Path,
    pub(crate) hand_mode: Option<HandMode>,
    /// Touches and releases whose 10 ms aren't over yet: steps of the deck's own speed (rule 59). They count only in
    /// `hand_mode`.
    pub(crate) own: Bends,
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
        // Room for a finishing loop blend followed by its rule 29 way-back fall (up to 2 * LOOP_MS).
        let max_fall_frames = stop_frames.max(max_blend_frames(rate).saturating_mul(2));
        let tempo_frames = frames_in(TEMPO_MS, rate);
        let touch_frames = frames_in(TOUCH_MS, rate);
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
            touch_frames,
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
            path: Path::new(rate),
            hand_mode: None,
            own: new_own(touch_frames),
        }
    }

    pub(crate) fn next_loop_id(&mut self) -> u32 {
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
    fn extra_stretch_lookahead(&self, file_rate: u32, max_speed: f64, exact_zero: bool) -> f64 {
        let needs_machine = (self.key_lock && !exact_zero) || self.voice.uses_stretched() || self.preparing.is_some();
        if !needs_machine {
            return 0.0;
        }
        self.stretch_pool.as_ref().map_or(0.0, |pool| pool.extra_lookahead_frames(file_rate, self.rate, max_speed))
    }

    /// Track frames needed ahead of position before starting or resuming after an underrun (rules 24 and 53).
    fn ready_ahead_frames(&self, file_rate: u32, max_speed: f64, exact_zero: bool) -> f64 {
        let extra = self.extra_stretch_lookahead(file_rate, max_speed, exact_zero);
        let fifty_ms = frames_in(READY_MS, file_rate).max(1) as f64 + extra;
        // Also exceed one fall length + 1 frame so bad low rates cannot enter Sounding and immediately underrun.
        let min_for_fall =
            fall_before_underrun_speed(self.stop_frames, file_rate, self.rate, max_speed, exact_zero, &self.sinc)
                + extra
                + 1.0;
        fifty_ms.max(min_for_fall)
    }

    pub(crate) fn cancel_preparing(&mut self) {
        if let Some(slot) = self.preparing.take()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
    }

    pub(crate) fn release_voice_slot(&mut self) {
        if let Some(slot) = self.voice.active_slot()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
        self.voice = VoiceMode::Direct;
    }

    pub(crate) fn start_preparing(&mut self, looping: Option<Loop>, base_behind: u64) {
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
                s.start_session(self.frame, self.key_lock_ready_frames, looping, base_behind);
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
        let natural_line = if is_recovery {
            let raw_now = head.line.pos_minus(0, self.frame, self.start_frames, file_rate, self.rate);
            Line::steady_one(self.frame, raw_now)
        } else {
            Line::new(head.start_at(), self.start_frames, head.start_pos(), 1.0)
        };
        self.voice = VoiceMode::Natural { line: natural_line };
        if !head.line.exact_zero {
            self.start_preparing(self.looping, head.base_behind);
        }
    }

    /// Starts preparing if we are playing Natural with key lock on and tempo has just left 0% (rule 49).
    fn maybe_prepare_after_tempo_move(&mut self, head: Playhead, underrun_fall: Option<u64>) {
        if underrun_fall.is_none()
            && self.key_lock
            && self.stretch_pool.is_some()
            && !head.line.exact_zero
            && matches!(self.voice, VoiceMode::Natural { .. })
            && self.preparing.is_none()
        {
            self.start_preparing(self.looping, head.future_base_behind());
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
        if let Some(speed) = self.hand_speed() {
            return speed;
        }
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
        if let Some(pos) = self.hand_position() {
            return pos;
        }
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
        // Rule 37: a loop that ends after the real length ends there, and is off if less than 10 ms is left.
        let old_loop = self.looping;
        let old_base_behind = match self.playback {
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => head.base_behind,
            Playback::None | Playback::StartWaiting { .. } => 0,
        };
        let mut loop_changed = false;
        if let Some(mut lp) = self.looping {
            if lp.start >= l {
                self.looping = None;
                loop_changed = true;
                if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                    head.loop_id = 0;
                }
                if let Some(hm) = &mut self.hand_mode {
                    hm.loop_id = 0;
                }
            } else if lp.end() > l as f64 {
                lp.length = l as f64 - lp.start as f64;
                loop_changed = true;
                if lp.length < min_loop_frames(file_rate) {
                    self.looping = None;
                    if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                        head.loop_id = 0;
                    }
                    if let Some(hm) = &mut self.hand_mode {
                        hm.loop_id = 0;
                    }
                } else {
                    self.looping = Some(lp);
                    let mut rebase_now = false;
                    if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                        if let Some(b) = &mut head.blend
                            && b.loop_id != 0
                            && b.loop_id == head.loop_id
                        {
                            // Keep `loop_id` and `base_behind` while this blend finishes so a rule 29 Exit
                            // still knows a jump has begun, then rebase laps once the blend ends.
                            b.rebase_on_end = true;
                        } else if head.lap > 0 {
                            rebase_now = true;
                        }
                    }
                    if rebase_now {
                        let id = self.next_loop_id();
                        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback
                        {
                            head.start_loop(id);
                        }
                    }
                    let mut rebase_hand = false;
                    if let Some(hm) = &mut self.hand_mode {
                        if let Some(b) = &mut hm.blend
                            && b.loop_id != 0
                            && b.loop_id == hm.loop_id
                        {
                            b.rebase_on_end = true;
                        } else if hm.lap > 0 {
                            rebase_hand = true;
                        }
                    }
                    if rebase_hand {
                        let id = self.next_loop_id();
                        if let Some(hm) = &mut self.hand_mode {
                            hm.base_behind = hm.behind;
                            hm.lap = 0;
                            hm.loop_id = id;
                        }
                    }
                }
            }
        }
        if loop_changed
            && self.stretch_pool.is_some()
            && let Playback::Sounding { head, underrun_fall: None, .. } = self.playback
        {
            self.on_loop_cut_key_lock(old_loop, old_base_behind, head, l, file_rate);
        }
        // Rule 63: under the hand the deck does not pause or clamp its real place at the end.
        if self.hand_mode.is_none() {
            match self.state {
                State::Empty => {}
                State::Paused => {
                    if self.position > l as f64 {
                        self.position = l as f64;
                    }
                    // Rule 37: a paused deck at or past the real end goes back into a loop that stayed on (rule 33).
                    if let Some(lp) = self.looping {
                        let pos = self.position.max(0.0).min(MAX_FRAMES as f64) as u64;
                        let wrapped = wrap_paused_pos(pos, lp);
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
                        self.finish_at_end_with_blend_fall(l, was_heard, None);
                    }
                }
            }
        }
    }

    /// Updates active/preparing grain machines after rule 37 shortens or cancels a loop.
    fn on_loop_cut_key_lock(
        &mut self,
        old_loop: Option<Loop>,
        old_base_behind: u64,
        head: Playhead,
        track_len: u64,
        file_rate: u32,
    ) {
        if let Some(lp) = self.looping {
            let new_base = head.future_base_behind();
            let b_full = blend_frames(lp, file_rate, self.rate);
            let target_1 = lp.start.saturating_add(lp.behind(1)) as f64;
            let m_blend_1 =
                first_mat_for_straight(target_1, new_base, file_rate, self.rate).saturating_sub(b_full as i64);
            let j = head.line.first_frame_at_or_after(new_base, target_1, self.start_frames, file_rate, self.rate);
            let late_for_head = self.frame >= j.saturating_sub(b_full as u64);

            let mut reentered = false;
            if let Some(slot) = self.voice.active_slot()
                && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
            {
                let stale = self.stretch_pool.as_ref().and_then(|p| p.slots.get(slot)).is_some_and(|s| {
                    s.session.base_behind != new_base
                        || (s.session.grains_done > 0
                            && s.session.last_center.saturating_add(s.reach as i64) > m_blend_1)
                });
                if !late_for_head && !stale {
                    if let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(slot)) {
                        s.session.looping = Some(lp);
                        s.session.base_behind = new_base;
                        s.invalidate_from(m_blend_1);
                    }
                } else if late_for_head {
                    let straight_now =
                        head.line.pos_minus(new_base, self.frame, self.start_frames, file_rate, self.rate);
                    let new_lap = lap_at_place(lp, straight_now).max(1);
                    let new_behind = new_base.saturating_add(lp.behind(new_lap));
                    let actual_len = jump_blend_len(self.frame, j, b_full, short_blend_frames(self.rate));
                    self.trigger_reenter_natural(head, new_behind, actual_len, Some(lp), new_base, file_rate);
                    reentered = true;
                } else {
                    self.trigger_reenter_natural(
                        head,
                        head.target_behind(),
                        self.key_lock_blend_frames,
                        Some(lp),
                        new_base,
                        file_rate,
                    );
                    reentered = true;
                }
            }

            if !reentered
                && let Some(prep_slot) = self.preparing
                && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
            {
                let stale = s.session.grains_done > 0
                    && (s.session.base_behind != new_base
                        || late_for_head
                        || s.session.last_center.saturating_add(s.reach as i64) > m_blend_1);
                if stale {
                    s.start_session(self.frame, self.key_lock_ready_frames, Some(lp), new_base);
                } else {
                    s.session.looping = Some(lp);
                    s.session.base_behind = new_base;
                    s.invalidate_from(i64::MIN);
                }
            }
            return;
        }

        // Loop was cancelled. If we are already at/past `track_len`, `finish_at_end_with_blend_fall` handles it right after.
        if self.current_position() >= track_len as f64 {
            return;
        }
        let new_base = head.target_behind();
        let old_m_blend = old_loop.map_or(i64::MIN, |olp| {
            let b_old = blend_frames(olp, file_rate, self.rate) as i64;
            let target_1 = olp.start.saturating_add(olp.behind(1)) as f64;
            first_mat_for_straight(target_1, old_base_behind, file_rate, self.rate).saturating_sub(b_old)
        });
        let mut reentered = false;
        if let Some(slot) = self.voice.active_slot()
            && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
        {
            let stale = self.stretch_pool.as_ref().and_then(|p| p.slots.get(slot)).is_some_and(|s| {
                s.session.grains_done > 0
                    && (s.session.base_behind != new_base
                        || s.session.last_center.saturating_add(s.reach as i64) > old_m_blend)
            });
            if !stale {
                if let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(slot)) {
                    s.session.looping = None;
                    s.session.base_behind = new_base;
                    s.invalidate_from(i64::MIN);
                }
            } else {
                self.trigger_reenter_natural(head, new_base, self.key_lock_blend_frames, None, new_base, file_rate);
                reentered = true;
            }
        }
        if !reentered
            && let Some(prep_slot) = self.preparing
            && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
        {
            let stale = s.session.grains_done > 0
                && (s.session.base_behind != new_base
                    || s.session.last_center.saturating_add(s.reach as i64) > old_m_blend);
            if stale {
                s.start_session(self.frame, self.key_lock_ready_frames, None, new_base);
            } else {
                s.session.looping = None;
                s.session.base_behind = new_base;
                s.invalidate_from(i64::MIN);
            }
        }
    }

    /// Auto-pauses at `len`, letting any active blend finish and fall without clicking (rule 29).
    fn finish_at_end_with_blend_fall(&mut self, len: u64, was_heard: bool, explicit_end_frame: Option<u64>) {
        if let Playback::Sounding { head, rise_at, underrun_fall, underrun_line } = self.playback
            && let Some(b) = head.blend
            && self.frame < b.end_frame()
        {
            if b.guard_start.is_none() {
                self.begin_blend_fall(
                    head,
                    b.old_behind,
                    b.start_frame,
                    b.len,
                    rise_at,
                    underrun_fall,
                    underrun_line,
                    len,
                );
            } else {
                self.begin_chained_blend_fall(head, b, rise_at, underrun_fall, underrun_line, len);
            }
        }
        self.finish_at_end(len, was_heard, explicit_end_frame);
    }

    /// Auto-pauses when playback reaches the end of the track (rules 12, 13, 16 and 54).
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
                                    .max(head.start_heard_at)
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
        // Rule 54: a stretched sound falls for 10 ms at the end of the track too.
        if was_heard && matches!(self.playback, Playback::Sounding { .. }) && self.voice.uses_stretched() {
            self.begin_fall(TrackSnap { len: None, decoded: len });
        }
        self.cancel_preparing();
        self.release_voice_slot();
        self.state = State::Paused;
        self.position = len as f64;
        self.playback = Playback::None;
        self.cue_held_at_end = was_previewing;
        self.ended_while_playing = ended;
    }

    /// Raw heard position for rules 10 and 13.
    fn raw_pause_position_at(&self, heard: u64, head: Playhead) -> f64 {
        if heard < head.start_heard_at {
            head.start_pos()
        } else if heard == self.frame {
            self.current_position()
        } else {
            self.history.get(heard).pos
        }
    }

    /// Computes the paused position for rule 10.
    fn pause_position_at(&self, heard: u64, head: Playhead, len: Option<u64>) -> u64 {
        round_pause_pos(self.raw_pause_position_at(heard, head), len)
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

    /// Rule 34: each time the position goes to the cue point, keep the loop only if `cue` is before `start + O(1)`.
    pub(crate) fn check_loop_at_cue(&mut self) {
        if let Some(lp) = self.looping
            && self.cue >= lp.start.saturating_add(lp.behind(1))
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
            let loop_id = if self.looping.is_some() { self.next_loop_id() } else { 0 };
            let head = Playhead::new(self.frame, self.start_frames, start_pos, start_speed, loop_id);
            self.playback = Playback::Sounding { head, rise_at: self.frame, underrun_fall: None, underrun_line: None };
            self.init_voice_for_start(head, false, file_rate);
        } else {
            self.cancel_preparing();
            self.release_voice_slot();
            self.playback = Playback::StartWaiting { start_pos };
        }
    }

    /// Pushes a non-stretched fall along `fall_line` into `self.falls`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_direct_fall(
        &mut self,
        fall_line: Line,
        behind: u64,
        active_blend: Option<ActiveBlend>,
        weight: Option<BlendWeight>,
        rise_at: u64,
        underrun_fall: Option<u64>,
        snap: TrackSnap,
        file_rate: u32,
    ) {
        let mut len = self.stop_frames;
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            len = len.min(self.stop_frames.saturating_sub(since));
        }
        // Cut the fall only after both voices of any running blend have passed the end of the track (rules 8 and 35).
        if let Some(l) = snap.len {
            let latest_behind = match active_blend {
                Some(b) => b.old_behind.max(b.new_behind),
                None => behind,
            };
            len =
                fall_line.frames_until_end(latest_behind, self.frame, self.start_frames, file_rate, self.rate, l, len);
        }
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            line: fall_line,
            behind,
            blend: active_blend,
            weight,
            fade: None,
            gain: Loudness::FULL,
            hand: false,
            blend_fall: None,
            rise_at: Some(rise_at),
            underrun_fall,
            stop_at: Some(self.frame),
            end,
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

    /// Pushes a non-stretched blend fall (rule 29) along `fall_line` into `self.falls`.
    #[allow(clippy::too_many_arguments)]
    fn push_direct_blend_fall(
        &mut self,
        fall_line: Line,
        behind: u64,
        active_blend: Option<ActiveBlend>,
        blend_fall: Option<(u64, usize)>,
        weight: Option<BlendWeight>,
        rise_at: u64,
        underrun_fall: Option<u64>,
        track_len: u64,
        max_len: usize,
        file_rate: u32,
    ) {
        let latest_behind = match active_blend {
            Some(b) => b.old_behind.max(b.new_behind),
            None => behind,
        };
        let len = fall_line.frames_until_end(
            latest_behind,
            self.frame,
            self.start_frames,
            file_rate,
            self.rate,
            track_len,
            max_len,
        );
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            line: fall_line,
            behind,
            blend: active_blend,
            weight,
            fade: None,
            gain: Loudness::FULL,
            hand: false,
            blend_fall,
            rise_at: Some(rise_at),
            underrun_fall,
            stop_at: None,
            end,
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

    /// Moves an active stretched grain machine `slot` into `self.stretched_fall` (rules 5, 29, 43 and 54).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_stretched_fall(
        &mut self,
        slot: usize,
        fall_line: Line,
        weight: Option<BlendWeight>,
        blend_fall: Option<(u64, usize)>,
        stop_at: Option<u64>,
        rise_at: u64,
        underrun_fall: Option<u64>,
        mut len: usize,
    ) {
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            len = len.min(self.stop_frames.saturating_sub(since));
        }
        len = len.min(self.max_fall_frames);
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
        let end = self.frame.saturating_add(len as u64);
        self.stretched_fall = Some(StretchedFall {
            slot,
            line: fall_line,
            weight,
            fade: None,
            gain: Loudness::FULL,
            blend_fall,
            rise_at,
            underrun_fall,
            stop_at,
            end,
            leaving: false,
        });
    }

    /// What sounds now begins to fall (rules 5, 6, 35, 43 and 54).
    fn begin_fall(&mut self, snap: TrackSnap) {
        self.cancel_preparing();
        let Playback::Sounding { head, rise_at, underrun_fall, underrun_line } = self.playback else {
            self.release_voice_slot();
            return;
        };
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.frame == rise_at {
            self.release_voice_slot();
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            self.release_voice_slot();
            return;
        };
        let fall_line = underrun_line.unwrap_or(head.line);
        let active_blend = head.blend.filter(|b| self.frame < b.end_frame());
        let behind = match active_blend {
            Some(b) => b.new_behind,
            None => head.behind,
        };
        let stop_len = self.stop_frames;
        let stop_at = Some(self.frame);
        let voice = self.voice;
        self.voice = VoiceMode::Direct;

        match voice {
            VoiceMode::Direct => {
                self.push_direct_fall(fall_line, behind, active_blend, None, rise_at, underrun_fall, snap, file_rate);
            }
            VoiceMode::Natural { line } => {
                self.push_direct_fall(line, behind, active_blend, None, rise_at, underrun_fall, snap, file_rate);
            }
            VoiceMode::Stretched { slot } => {
                self.push_stretched_fall(slot, fall_line, None, None, stop_at, rise_at, underrun_fall, stop_len);
            }
            VoiceMode::ToStretched { from, slot, start_frame, len } => {
                let from_line = match from {
                    BaseVoice::Direct => fall_line,
                    BaseVoice::Natural { line } => line,
                };
                self.push_direct_fall(
                    from_line,
                    behind,
                    active_blend,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    snap,
                    file_rate,
                );
                self.push_stretched_fall(
                    slot,
                    fall_line,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    None,
                    stop_at,
                    rise_at,
                    underrun_fall,
                    stop_len,
                );
            }
            VoiceMode::ToDirect { from, start_frame, len } => {
                self.push_direct_fall(
                    fall_line,
                    behind,
                    active_blend,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    snap,
                    file_rate,
                );
                let out_w = Some(BlendWeight::FadeOut { start: start_frame, len });
                match from {
                    OutgoingVoice::Natural { line } => {
                        self.push_direct_fall(
                            line,
                            behind,
                            active_blend,
                            out_w,
                            rise_at,
                            underrun_fall,
                            snap,
                            file_rate,
                        );
                    }
                    OutgoingVoice::Stretched { slot }
                    | OutgoingVoice::ToStretched { slot, .. }
                    | OutgoingVoice::ReenterNatural { old_slot: slot, .. } => {
                        self.push_stretched_fall(
                            slot,
                            fall_line,
                            out_w,
                            None,
                            stop_at,
                            rise_at,
                            underrun_fall,
                            stop_len,
                        );
                    }
                }
            }
            VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                self.push_direct_fall(
                    natural_line,
                    head.target_behind(),
                    None,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    snap,
                    file_rate,
                );
                self.push_stretched_fall(
                    old_slot,
                    fall_line,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    None,
                    stop_at,
                    rise_at,
                    underrun_fall,
                    stop_len,
                );
            }
        }
    }

    /// Lets the previously playing lap (direct, natural, or stretched) fall with the blend curve when a rule 29 way
    /// back lands past the end of the track.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin_blend_fall(
        &mut self,
        head: Playhead,
        old_behind: u64,
        blend_start: u64,
        blend_len: usize,
        rise_at: u64,
        underrun_fall: Option<u64>,
        underrun_line: Option<Line>,
        track_len: u64,
    ) {
        if self.frame == rise_at || blend_len == 0 {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let blend_end = blend_start.saturating_add(blend_len as u64);
        let mut max_len = usize::try_from(blend_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            max_len = max_len.min(self.stop_frames.saturating_sub(since));
        }
        if max_len == 0 {
            return;
        }
        let fall_line = underrun_line.unwrap_or(head.line);
        let bf = Some((blend_start, blend_len));
        self.cancel_preparing();
        let voice = self.voice;
        self.voice = VoiceMode::Direct;

        match voice {
            VoiceMode::Direct => {
                self.push_direct_blend_fall(
                    fall_line,
                    old_behind,
                    None,
                    bf,
                    None,
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
            }
            VoiceMode::Natural { line } => {
                self.push_direct_blend_fall(
                    line,
                    old_behind,
                    None,
                    bf,
                    None,
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
            }
            VoiceMode::Stretched { slot } => {
                self.push_stretched_fall(slot, fall_line, None, bf, None, rise_at, underrun_fall, max_len);
            }
            VoiceMode::ToStretched { from, slot, start_frame, len } => {
                let from_line = match from {
                    BaseVoice::Direct => fall_line,
                    BaseVoice::Natural { line } => line,
                };
                self.push_direct_blend_fall(
                    from_line,
                    old_behind,
                    None,
                    bf,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                self.push_stretched_fall(
                    slot,
                    fall_line,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    bf,
                    None,
                    rise_at,
                    underrun_fall,
                    max_len,
                );
            }
            VoiceMode::ToDirect { from, start_frame, len } => {
                self.push_direct_blend_fall(
                    fall_line,
                    old_behind,
                    None,
                    bf,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                let out_w = Some(BlendWeight::FadeOut { start: start_frame, len });
                match from {
                    OutgoingVoice::Natural { line } => {
                        self.push_direct_blend_fall(
                            line,
                            old_behind,
                            None,
                            bf,
                            out_w,
                            rise_at,
                            underrun_fall,
                            track_len,
                            max_len,
                            file_rate,
                        );
                    }
                    OutgoingVoice::Stretched { slot }
                    | OutgoingVoice::ToStretched { slot, .. }
                    | OutgoingVoice::ReenterNatural { old_slot: slot, .. } => {
                        self.push_stretched_fall(slot, fall_line, out_w, bf, None, rise_at, underrun_fall, max_len);
                    }
                }
            }
            VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                self.push_direct_blend_fall(
                    natural_line,
                    old_behind,
                    None,
                    bf,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                self.push_stretched_fall(
                    old_slot,
                    fall_line,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    bf,
                    None,
                    rise_at,
                    underrun_fall,
                    max_len,
                );
            }
        }
    }

    /// Lets an active loop blend finish and then fall via its rule 29 way-back curve when the old lap reaches
    /// `track_len` after an Exit mid-blend (or when rule 37 cancels the loop mid-blend).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin_chained_blend_fall(
        &mut self,
        head: Playhead,
        b: ActiveBlend,
        rise_at: u64,
        underrun_fall: Option<u64>,
        underrun_line: Option<Line>,
        track_len: u64,
    ) {
        if self.frame == rise_at {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let fall_line = underrun_line.unwrap_or(head.line);
        let blend_end = b.end_frame();
        let rise_end = fall_line.start_at.saturating_add(self.start_frames).min(fall_line.anchor_frame);
        let new_at_end =
            fall_line.pos_minus(b.new_behind, blend_end.max(rise_end), self.start_frames, file_rate, self.rate);
        let (blend_fall, mut total_end) = if new_at_end < track_len as f64 {
            let fall_len = head.pending_exit.map_or(b.len, |pe| pe.blend_len);
            if fall_len > 0 {
                (Some((blend_end, fall_len)), blend_end.saturating_add(fall_len as u64))
            } else {
                (None, blend_end)
            }
        } else {
            (None, blend_end)
        };
        if let Some(fall_start) = underrun_fall {
            total_end = total_end.min(fall_start.saturating_add(self.stop_frames as u64));
        }
        let max_len = usize::try_from(total_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
        // Rule 54: if no way-back blend fall follows, a stretched voice still falls for 10 ms at track end.
        let (st_bf, st_stop_at, st_len) =
            if blend_fall.is_some() { (blend_fall, None, max_len) } else { (None, Some(self.frame), self.stop_frames) };

        self.cancel_preparing();
        let voice = self.voice;
        self.voice = VoiceMode::Direct;

        match voice {
            VoiceMode::Direct => {
                self.push_direct_blend_fall(
                    fall_line,
                    b.new_behind,
                    Some(b),
                    blend_fall,
                    None,
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
            }
            VoiceMode::Natural { line } => {
                self.push_direct_blend_fall(
                    line,
                    b.new_behind,
                    Some(b),
                    blend_fall,
                    None,
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
            }
            VoiceMode::Stretched { slot } => {
                self.push_stretched_fall(slot, fall_line, None, st_bf, st_stop_at, rise_at, underrun_fall, st_len);
            }
            VoiceMode::ToStretched { from, slot, start_frame, len } => {
                let from_line = match from {
                    BaseVoice::Direct => fall_line,
                    BaseVoice::Natural { line } => line,
                };
                self.push_direct_blend_fall(
                    from_line,
                    b.new_behind,
                    Some(b),
                    blend_fall,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                self.push_stretched_fall(
                    slot,
                    fall_line,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    st_bf,
                    st_stop_at,
                    rise_at,
                    underrun_fall,
                    st_len,
                );
            }
            VoiceMode::ToDirect { from, start_frame, len } => {
                self.push_direct_blend_fall(
                    fall_line,
                    b.new_behind,
                    Some(b),
                    blend_fall,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                let out_w = Some(BlendWeight::FadeOut { start: start_frame, len });
                match from {
                    OutgoingVoice::Natural { line } => {
                        self.push_direct_blend_fall(
                            line,
                            b.new_behind,
                            Some(b),
                            blend_fall,
                            out_w,
                            rise_at,
                            underrun_fall,
                            track_len,
                            max_len,
                            file_rate,
                        );
                    }
                    OutgoingVoice::Stretched { slot }
                    | OutgoingVoice::ToStretched { slot, .. }
                    | OutgoingVoice::ReenterNatural { old_slot: slot, .. } => {
                        self.push_stretched_fall(
                            slot,
                            fall_line,
                            out_w,
                            st_bf,
                            st_stop_at,
                            rise_at,
                            underrun_fall,
                            st_len,
                        );
                    }
                }
            }
            VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                self.push_direct_blend_fall(
                    natural_line,
                    b.new_behind,
                    None,
                    blend_fall,
                    Some(BlendWeight::FadeIn { start: start_frame, len }),
                    rise_at,
                    underrun_fall,
                    track_len,
                    max_len,
                    file_rate,
                );
                self.push_stretched_fall(
                    old_slot,
                    fall_line,
                    Some(BlendWeight::FadeOut { start: start_frame, len }),
                    st_bf,
                    st_stop_at,
                    rise_at,
                    underrun_fall,
                    st_len,
                );
            }
        }
    }

    /// If a rule 29 way back to `target_behind` lands at or past `snap.len`, pauses at the end at once and lets the
    /// old lap fall as in a blend.
    fn end_on_way_back_if_past_end(
        &mut self,
        head: Playhead,
        old_behind: u64,
        target_behind: u64,
        blend_len: usize,
        snap: TrackSnap,
        with_fall: bool,
    ) -> bool {
        let Some(l) = snap.len else {
            return false;
        };
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return false;
        };
        let target_pos = head.voice_place_at(target_behind, self.frame, self.start_frames, file_rate, self.rate);
        if target_pos < l as f64 {
            return false;
        }
        if with_fall && let Playback::Sounding { rise_at, underrun_fall, underrun_line, .. } = self.playback {
            self.begin_blend_fall(head, old_behind, self.frame, blend_len, rise_at, underrun_fall, underrun_line, l);
        }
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
            let frame = self.frame.saturating_add(i as u64);
            let mut gain = sf.gain.at(frame) * at(&self.rise_start, sf.rise_at, i);
            if let Some(stop_at) = sf.stop_at {
                gain *= 1.0 - at(&self.rise_stop, stop_at, i);
            }
            if let Some((bf_start, bf_len)) = sf.blend_fall {
                let f = self.frame.saturating_add(i as u64);
                if f >= bf_start {
                    let idx = usize::try_from(f - bf_start).unwrap_or(usize::MAX);
                    gain *= blend_at(idx, bf_len)[0];
                }
            }
            if let Some(fall_start) = sf.underrun_fall {
                gain *= 1.0 - at(&self.rise_stop, fall_start, i);
            }
            for w in [sf.weight, sf.fade].into_iter().flatten() {
                gain *= w.gain_at(self.frame.saturating_add(i as u64));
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
    pub(crate) fn add_falls(&mut self, out: &mut [Frame]) {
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

    /// Rule 51: switches an active stretched voice into a blend from the old stretched sound to a new natural sound
    /// on `target_behind`, while preparing the other grain machine on `(new_looping, new_base_behind)`.
    #[allow(clippy::too_many_arguments)]
    fn trigger_reenter_natural(
        &mut self,
        head: Playhead,
        target_behind: u64,
        blend_len: usize,
        new_looping: Option<Loop>,
        new_base_behind: u64,
        file_rate: u32,
    ) {
        let Some(old_slot) = self.voice.active_slot() else {
            return;
        };
        self.cancel_preparing();
        let pos_now = head.voice_place_at(target_behind, self.frame, self.start_frames, file_rate, self.rate);
        let natural_line = Line::steady_one(self.frame, pos_now + target_behind as f64);
        if blend_len == 0 {
            if let Some(pool) = &mut self.stretch_pool {
                pool.release(old_slot);
            }
            self.voice = VoiceMode::Natural { line: natural_line };
        } else {
            self.voice = VoiceMode::ReenterNatural { old_slot, natural_line, start_frame: self.frame, len: blend_len };
        }
        if self.key_lock {
            self.start_preparing(new_looping, new_base_behind);
        }
    }

    /// Updates active/preparing grain machines after `LoopOut` (rule 51).
    fn on_loop_out_key_lock(&mut self, lp: Loop, head: Playhead, file_rate: u32) {
        if self.stretch_pool.is_none() {
            return;
        }
        let b_full = blend_frames(lp, file_rate, self.rate);
        let b_mat = b_full as i64;
        let target_1 = lp.start.saturating_add(lp.behind(1)) as f64;
        let m_blend_1 = first_mat_for_straight(target_1, head.base_behind, file_rate, self.rate).saturating_sub(b_mat);
        let j = head.first_frame_for_straight(target_1, self.start_frames, file_rate, self.rate);
        let late_for_head = self.frame >= j.saturating_sub(b_full as u64);

        let mut reentered = false;
        if let Some(slot) = self.voice.active_slot()
            && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
        {
            let already_past = self.stretch_pool.as_ref().and_then(|p| p.slots.get(slot)).is_some_and(|s| {
                s.session.grains_done > 0 && s.session.last_center.saturating_add(s.reach as i64) > m_blend_1
            });
            if !late_for_head && !already_past {
                if let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(slot)) {
                    s.session.looping = Some(lp);
                    s.session.base_behind = head.base_behind;
                    s.invalidate_from(m_blend_1);
                }
            } else if late_for_head {
                let straight_now = head.straight_place_at(self.frame, self.start_frames, file_rate, self.rate);
                let new_lap = lap_at_place(lp, straight_now).max(1);
                let new_behind = head.base_behind.saturating_add(lp.behind(new_lap));
                let short_min = short_blend_frames(self.rate);
                let actual_len = jump_blend_len(self.frame, j, b_full, short_min);
                self.trigger_reenter_natural(head, new_behind, actual_len, Some(lp), head.base_behind, file_rate);
                reentered = true;
            } else {
                self.trigger_reenter_natural(
                    head,
                    head.target_behind(),
                    self.key_lock_blend_frames,
                    Some(lp),
                    head.base_behind,
                    file_rate,
                );
                reentered = true;
            }
        }

        if !reentered
            && let Some(prep_slot) = self.preparing
            && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
        {
            if s.session.grains_done > 0
                && (late_for_head || s.session.last_center.saturating_add(s.reach as i64) > m_blend_1)
            {
                s.start_session(self.frame, self.key_lock_ready_frames, Some(lp), head.base_behind);
            } else {
                s.session.looping = Some(lp);
                s.session.base_behind = head.base_behind;
                s.invalidate_from(m_blend_1);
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
        let end_exact =
            if self.quantize { nearest_beat_inclusive(&loaded.beats, place, snap.len).unwrap_or(place) } else { place };
        let mut length = end_exact - mark.exact;
        if self.quantize
            && let Some(gap) = one_beat_gap(&loaded.beats, mark.exact, snap.len)
        {
            length = length.max(gap);
        }
        let max_end = snap.len.unwrap_or(MAX_FRAMES) as f64;
        length = length.min(max_end - mark.start as f64);
        if !length.is_finite() || length < min_loop_frames(file_rate) {
            return;
        }
        let lp = Loop { start: mark.start, length };
        self.looping = Some(lp);
        self.mark = None;
        if self.state == State::Paused {
            let wrapped = wrap_paused_pos(self.position.max(0.0).min(MAX_FRAMES as f64) as u64, lp);
            if wrapped as f64 != self.position {
                self.position = wrapped as f64;
                self.ended_while_playing = None;
            }
        } else {
            let id = self.next_loop_id();
            let mut sounding_head = None;
            if let Playback::Sounding { head, underrun_fall, .. } = &mut self.playback {
                head.start_loop(id);
                if underrun_fall.is_none() {
                    sounding_head = Some(*head);
                }
            } else if let Playback::UnderrunSilent { head } = &mut self.playback {
                head.start_loop(id);
            }
            if let Some(head) = sounding_head {
                self.on_loop_out_key_lock(lp, head, file_rate);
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
        let b_len = blend_frames(lp, file_rate, self.rate);
        let start_frames = self.start_frames;
        let card_rate = self.rate;
        let now = self.frame;

        let mut exit_info: Option<(Playhead, u64, u64, bool, bool, u64)> = None;
        if let Playback::Sounding { head, underrun_fall, .. } = &mut self.playback {
            head.finish_blend_if_done(now);
            let old_base_behind = head.base_behind;
            let old_target_lap = head.target_lap();
            let current_id = head.loop_id;
            let mut started_return_now = false;
            let mut queued_pending_exit = false;
            let mut return_target_behind = head.target_behind();

            if old_target_lap > 0 {
                let start_heard_at = head.start_heard_at;
                let heard_lap = if heard < start_heard_at {
                    0
                } else if heard == now {
                    let h = head.heard_at(now, start_frames, file_rate, card_rate);
                    if h.loop_id == current_id { u64::from(h.lap) } else { 0 }
                } else {
                    let h = self.history.get(heard);
                    if h.loop_id == current_id { u64::from(h.lap) } else { 0 }
                };
                if heard_lap < old_target_lap {
                    let target_behind = match head.blend {
                        Some(b) if b.rebase_on_end && heard_lap == b.old_lap => b.old_behind,
                        _ => head.base_behind.saturating_add(lp.behind(heard_lap)),
                    };
                    return_target_behind = target_behind;
                    if head.blend.is_some() {
                        head.pending_exit = Some(PendingExit { target_behind, blend_len: b_len });
                        queued_pending_exit = true;
                    } else if b_len == 0 {
                        head.behind = target_behind;
                        head.base_behind = target_behind;
                        head.voice_since = now;
                        head.lap = 0;
                        started_return_now = true;
                    } else {
                        head.blend = Some(ActiveBlend {
                            old_behind: head.behind,
                            new_behind: target_behind,
                            old_lap: head.lap,
                            new_lap: 0,
                            loop_id: 0,
                            start_frame: now,
                            len: b_len,
                            guard_start: None,
                            rebase_on_end: false,
                        });
                        head.base_behind = target_behind;
                        head.voice_since = now;
                        head.lap = 0;
                        started_return_now = true;
                    }
                } else if head.blend.is_none() {
                    head.base_behind = head.behind;
                    head.lap = 0;
                }
            } else if head.blend.is_none() {
                head.base_behind = head.behind;
                head.lap = 0;
            }
            head.loop_id = 0;
            if underrun_fall.is_none() {
                exit_info = Some((
                    *head,
                    old_base_behind,
                    old_target_lap,
                    started_return_now,
                    queued_pending_exit,
                    return_target_behind,
                ));
            }
        } else if let Playback::UnderrunSilent { head } = &mut self.playback {
            head.finish_blend_if_done(now);
            let target_lap = head.target_lap();
            let current_id = head.loop_id;
            if target_lap > 0 {
                let start_heard_at = head.start_heard_at;
                let heard_lap = if heard < start_heard_at {
                    0
                } else if heard == now {
                    let h = head.heard_at(now, start_frames, file_rate, card_rate);
                    if h.loop_id == current_id { u64::from(h.lap) } else { 0 }
                } else {
                    let h = self.history.get(heard);
                    if h.loop_id == current_id { u64::from(h.lap) } else { 0 }
                };
                if heard_lap < target_lap {
                    let target_behind = match head.blend {
                        Some(b) if b.rebase_on_end && heard_lap == b.old_lap => b.old_behind,
                        _ => head.base_behind.saturating_add(lp.behind(heard_lap)),
                    };
                    if head.blend.is_some() {
                        head.pending_exit = Some(PendingExit { target_behind, blend_len: b_len });
                    } else if b_len == 0 {
                        head.behind = target_behind;
                        head.base_behind = target_behind;
                        head.voice_since = now;
                        head.lap = 0;
                    } else {
                        head.blend = Some(ActiveBlend {
                            old_behind: head.behind,
                            new_behind: target_behind,
                            old_lap: head.lap,
                            new_lap: 0,
                            loop_id: 0,
                            start_frame: now,
                            len: b_len,
                            guard_start: None,
                            rebase_on_end: false,
                        });
                        head.base_behind = target_behind;
                        head.voice_since = now;
                        head.lap = 0;
                    }
                } else if head.blend.is_none() {
                    head.base_behind = head.behind;
                    head.lap = 0;
                }
            } else if head.blend.is_none() {
                head.base_behind = head.behind;
                head.lap = 0;
            }
            head.loop_id = 0;
        }

        let Some((head, old_base_behind, old_target_lap, started_return_now, queued_pending_exit, return_target)) =
            exit_info
        else {
            return;
        };
        if self.stretch_pool.is_none() {
            return;
        }
        let m_cancelled = first_mat_for_straight(
            lp.start.saturating_add(lp.behind(old_target_lap.saturating_add(1))) as f64,
            old_base_behind,
            file_rate,
            self.rate,
        )
        .saturating_sub(b_len as i64);

        if started_return_now {
            // If the way back already lands past the end of the track, keep the active stretched voice intact so
            // `finish_at_end_with_blend_fall` can let it fall smoothly as in a blend (rule 29).
            let past_end = snap.len.is_some_and(|l| {
                head.voice_place_at(return_target, now, start_frames, file_rate, card_rate) >= l as f64
            });
            if !past_end {
                if self.voice.active_slot().is_some()
                    && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
                {
                    self.trigger_reenter_natural(head, return_target, b_len, None, return_target, file_rate);
                } else if let Some(prep_slot) = self.preparing
                    && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
                {
                    s.start_session(self.frame, self.key_lock_ready_frames, None, return_target);
                }
            }
        } else if !queued_pending_exit {
            let new_base = head.target_behind();
            let mut reentered = false;
            if let Some(slot) = self.voice.active_slot()
                && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
            {
                let already_past = self.stretch_pool.as_ref().and_then(|p| p.slots.get(slot)).is_some_and(|s| {
                    s.session.grains_done > 0 && s.session.last_center.saturating_add(s.reach as i64) > m_cancelled
                });
                if !already_past {
                    if let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(slot)) {
                        s.session.looping = None;
                        s.session.base_behind = new_base;
                        s.invalidate_from(m_cancelled);
                    }
                } else {
                    self.trigger_reenter_natural(head, new_base, self.key_lock_blend_frames, None, new_base, file_rate);
                    reentered = true;
                }
            }
            if !reentered
                && let Some(prep_slot) = self.preparing
                && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
            {
                if s.session.grains_done > 0 && s.session.last_center.saturating_add(s.reach as i64) > m_cancelled {
                    s.start_session(self.frame, self.key_lock_ready_frames, None, new_base);
                } else {
                    s.session.looping = None;
                    s.session.base_behind = new_base;
                    s.invalidate_from(m_cancelled);
                }
            }
        }
    }

    /// Applies one press at `self.frame`. `with_fall` is false during `set_rate` (rule 26).
    fn apply_press(&mut self, item: QueuedPress, snap: &mut TrackSnap, with_fall: bool) {
        let heard = self.clamp_heard(item.heard, self.frame);
        if self.apply_press_in_hand_mode(&item.press, heard, *snap, with_fall) {
            return;
        }
        match item.press {
            Press::Quantize(on) => {
                self.quantize = on;
            }
            Press::Load(loaded) => {
                self.pending_loads = self.pending_loads.saturating_sub(1);
                let plays = matches!(self.state, State::Playing | State::Previewing);
                let had_hand = self.hand_mode.is_some();
                // A Cue that is still held after the end, or an active hand, belongs to the old track too.
                if plays || self.cue_held_at_end || had_hand {
                    self.ignore_before = self.frame;
                }
                // A second load within 10 ms finishes any leaving stretched fall early so the old track can go back.
                if let Some(sf) = self.stretched_fall
                    && sf.leaving
                {
                    self.stretched_fall = None;
                    self.finish_stretched_fall_early(sf);
                }
                if had_hand {
                    self.forget_hand_on_load(*snap, with_fall);
                } else {
                    self.path.forget();
                    if plays && with_fall {
                        self.begin_fall(*snap);
                    } else {
                        self.cancel_preparing();
                        self.release_voice_slot();
                    }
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
            }
            Press::Play => {
                if heard < self.ignore_before {
                    return;
                }
                match self.state {
                    State::Empty => {}
                    State::Playing => {
                        if with_fall {
                            self.begin_fall(*snap);
                        } else {
                            self.cancel_preparing();
                            self.release_voice_slot();
                        }
                        let mut new_pos = self.heard_playing_pos(heard, snap.len);
                        if let Some(lp) = self.looping {
                            new_pos = wrap_paused_pos(new_pos, lp);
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
                                let raw = self.raw_pause_position_at(heard, ended.head);
                                if snap.len.is_none_or(|l| raw < l as f64) {
                                    self.position = round_pause_pos(raw, snap.len) as f64;
                                    self.ended_while_playing = None;
                                }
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
                            self.begin_fall(*snap);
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
                            self.check_loop_at_cue();
                        }
                    }
                }
            }
            // Rule 22 doesn't hold for a release: it can only end a hold, and a hold that never ends plays for ever.
            Press::CueUp => match self.state {
                State::Previewing => {
                    if with_fall {
                        self.begin_fall(*snap);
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
                            if self.frame < head.start_heard_at {
                                // Rule 42: waits until the 2 ms rise ends; last move wins.
                                head.pending_start_tempo = Some(new_speed);
                            } else {
                                head.line.move_to(self.frame, new_speed, self.tempo_frames, file_rate, self.rate);
                                check_prep = Some((*head, *underrun_fall));
                            }
                        }
                        Playback::UnderrunSilent { head } => {
                            if self.frame < head.start_heard_at {
                                head.pending_start_tempo = Some(new_speed);
                            } else {
                                head.line.move_to(self.frame, new_speed, self.tempo_frames, file_rate, self.rate);
                            }
                        }
                        Playback::None | Playback::StartWaiting { .. } => {}
                    }
                }
                if let Some((head, underrun_fall)) = check_prep {
                    self.maybe_prepare_after_tempo_move(head, underrun_fall);
                }
            }
            // Step 5 fills these in (rules 71 to 94).
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => {}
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
                                self.start_preparing(self.looping, prep_base);
                            }
                        }
                        VoiceMode::Natural { .. } => {
                            if !head.line.exact_zero {
                                self.start_preparing(self.looping, prep_base);
                            }
                        }
                        VoiceMode::ToDirect { .. } => {
                            self.start_preparing(self.looping, prep_base);
                        }
                        VoiceMode::Stretched { .. }
                        | VoiceMode::ToStretched { .. }
                        | VoiceMode::ReenterNatural { .. } => {}
                    }
                } else {
                    self.cancel_preparing();
                    let b_len = self.key_lock_blend_frames;
                    match self.voice {
                        VoiceMode::Direct | VoiceMode::ToDirect { .. } => {}
                        VoiceMode::Natural { line } if head.line.exact_zero && line.exact_zero => {
                            self.voice = VoiceMode::Direct;
                        }
                        VoiceMode::Natural { line } => {
                            if b_len == 0 {
                                self.voice = VoiceMode::Direct;
                            } else {
                                self.voice = VoiceMode::ToDirect {
                                    from: OutgoingVoice::Natural { line },
                                    start_frame: self.frame,
                                    len: b_len,
                                };
                            }
                        }
                        VoiceMode::Stretched { slot } => {
                            if b_len == 0 {
                                self.release_voice_slot();
                            } else {
                                self.voice = VoiceMode::ToDirect {
                                    from: OutgoingVoice::Stretched { slot },
                                    start_frame: self.frame,
                                    len: b_len,
                                };
                            }
                        }
                        VoiceMode::ToStretched { from, slot, start_frame, len } => {
                            if b_len == 0 {
                                self.release_voice_slot();
                            } else {
                                self.voice = VoiceMode::ToDirect {
                                    from: OutgoingVoice::ToStretched { from, slot, start_frame, len },
                                    start_frame: self.frame,
                                    len: b_len,
                                };
                            }
                        }
                        VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                            if b_len == 0 {
                                self.release_voice_slot();
                            } else {
                                self.voice = VoiceMode::ToDirect {
                                    from: OutgoingVoice::ReenterNatural { old_slot, natural_line, start_frame, len },
                                    start_frame: self.frame,
                                    len: b_len,
                                };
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
    /// Sets `fired_exit` if a queued `pending_exit` return blend began at `self.frame`.
    fn step_loop_state(
        &self,
        head: &mut Playhead,
        file_rate: u32,
        rem: usize,
        fired_exit: &mut Option<PendingExit>,
    ) -> Option<usize> {
        let now = self.frame;
        head.finish_blend_if_done(now);

        if head.blend.is_none()
            && let Some(pe) = head.pending_exit.take()
        {
            *fired_exit = Some(pe);
            if pe.blend_len == 0 {
                head.behind = pe.target_behind;
                head.base_behind = pe.target_behind;
                head.voice_since = now;
                head.lap = 0;
                return None;
            }
            head.blend = Some(ActiveBlend {
                old_behind: head.behind,
                new_behind: pe.target_behind,
                old_lap: head.lap,
                new_lap: 0,
                loop_id: 0,
                start_frame: now,
                len: pe.blend_len,
                guard_start: None,
                rebase_on_end: false,
            });
            head.base_behind = pe.target_behind;
            head.voice_since = now;
            head.lap = 0;
        }

        if let Some(b) = head.blend {
            let until_end = usize::try_from(b.end_frame().saturating_sub(now)).unwrap_or(usize::MAX);
            return Some(rem.min(until_end));
        }

        if let Some(lp) = self.looping {
            let next_lap = head.lap.saturating_add(1);
            let target_pos = (lp.start.saturating_add(lp.behind(next_lap))) as f64;
            let j = head.first_frame_for_straight(target_pos, self.start_frames, file_rate, self.rate);
            let b_full = blend_frames(lp, file_rate, self.rate);
            let trigger = j.saturating_sub(b_full as u64);
            if now >= trigger {
                let straight_now = head.straight_place_at(now, self.start_frames, file_rate, self.rate);
                let new_lap = lap_at_place(lp, straight_now).max(next_lap);
                let new_behind = head.base_behind.saturating_add(lp.behind(new_lap));
                let short_min = short_blend_frames(self.rate);
                let actual_len = jump_blend_len(now, j, b_full, short_min);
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
                    start_frame: now,
                    len: actual_len,
                    guard_start: Some(lp.start),
                    rebase_on_end: false,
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
            VoiceMode::ToStretched { slot, .. } => {
                self.voice = VoiceMode::Stretched { slot };
            }
            VoiceMode::ToDirect { from, .. } => {
                if let Some(slot) = from.active_slot()
                    && let Some(pool) = &mut self.stretch_pool
                {
                    pool.release(slot);
                }
                self.voice = VoiceMode::Direct;
            }
            VoiceMode::ReenterNatural { old_slot, natural_line, .. } => {
                if let Some(pool) = &mut self.stretch_pool {
                    pool.release(old_slot);
                }
                self.voice = VoiceMode::Natural { line: natural_line };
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
                let b_len = self.key_lock_blend_frames;
                if b_len == 0 {
                    self.release_voice_slot();
                    self.voice = VoiceMode::Stretched { slot: prep_slot };
                } else {
                    let from = match self.voice {
                        VoiceMode::Natural { line } => BaseVoice::Natural { line },
                        _ => BaseVoice::Direct,
                    };
                    self.voice = VoiceMode::ToStretched { from, slot: prep_slot, start_frame: self.frame, len: b_len };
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
    pub(crate) fn render_direct_raw(&mut self, head: Playhead, render_line: Line, frame0: u64, dst: &mut [Frame]) {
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
                    let idx0 = usize::try_from(frame_chunk.saturating_sub(b.start_frame)).unwrap_or(usize::MAX);
                    for (i, (old, new)) in out_chunk.iter_mut().zip(new_buf.iter()).enumerate() {
                        let [g_old, g_new] = blend_at(idx0.saturating_add(i), b.len);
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
    pub(crate) fn render_slot_raw(&mut self, slot_idx: usize, render_line: Line, frame0: u64, dst: &mut [Frame]) {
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

    /// Mixes `from` (base direct or natural) into `slot` over `[start_frame, start_frame + len)` into `dst`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_to_stretched_raw(
        &mut self,
        head: Playhead,
        render_line: Line,
        from: BaseVoice,
        slot_idx: usize,
        start_frame: u64,
        len: usize,
        frame0: u64,
        dst: &mut [Frame],
    ) {
        let from_line = match from {
            BaseVoice::Direct => render_line,
            BaseVoice::Natural { line } => line,
        };
        let mut done = 0usize;
        // Bounded by `dst.len()`.
        while done < dst.len() {
            let chunk = (dst.len() - done).min(BLEND_CHUNK);
            let f_chunk = frame0.saturating_add(done as u64);
            if let Some(out_chunk) = dst.get_mut(done..done + chunk) {
                self.render_direct_raw(head, from_line, f_chunk, out_chunk);
                if let (Some(loaded), Some(pool)) = (&self.track, &mut self.stretch_pool)
                    && let Some(slot) = pool.slots.get_mut(slot_idx)
                    && let Some(st_buf) = pool.mix_scratch.get_mut(..chunk)
                {
                    slot.render_frames(
                        f_chunk,
                        &loaded.track,
                        &render_line,
                        self.rate,
                        &self.sinc,
                        &mut self.read_scratch,
                        &mut self.blend_scratch,
                        st_buf,
                    );
                    let idx0 = usize::try_from(f_chunk.saturating_sub(start_frame)).unwrap_or(usize::MAX);
                    for (i, (old, new)) in out_chunk.iter_mut().zip(st_buf.iter()).enumerate() {
                        let [g_old, g_new] = blend_at(idx0.saturating_add(i), len);
                        old[0] = old[0] * g_old + new[0] * g_new;
                        old[1] = old[1] * g_old + new[1] * g_new;
                    }
                }
            }
            done += chunk;
        }
    }

    /// Mixes `old_slot` into `natural_line` (on `head.target_behind()`) over `[start_frame, start_frame + len)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_reenter_natural_raw(
        &mut self,
        head: Playhead,
        render_line: Line,
        old_slot: usize,
        natural_line: Line,
        start_frame: u64,
        len: usize,
        frame0: u64,
        dst: &mut [Frame],
    ) {
        let mut done = 0usize;
        let target_behind = head.target_behind();
        // Bounded by `dst.len()`.
        while done < dst.len() {
            let chunk = (dst.len() - done).min(BLEND_CHUNK);
            let f_chunk = frame0.saturating_add(done as u64);
            if let Some(out_chunk) = dst.get_mut(done..done + chunk) {
                self.render_slot_raw(old_slot, render_line, f_chunk, out_chunk);
                if let (Some(loaded), Some(pool)) = (&self.track, &mut self.stretch_pool)
                    && let Some(nat_buf) = pool.mix_scratch.get_mut(..chunk)
                {
                    self.sinc.read_line(
                        &loaded.track,
                        &natural_line,
                        target_behind,
                        f_chunk,
                        self.start_frames,
                        self.rate,
                        nat_buf,
                        &mut self.read_scratch,
                    );
                    let idx0 = usize::try_from(f_chunk.saturating_sub(start_frame)).unwrap_or(usize::MAX);
                    for (i, (old, new)) in out_chunk.iter_mut().zip(nat_buf.iter()).enumerate() {
                        let [g_old, g_new] = blend_at(idx0.saturating_add(i), len);
                        old[0] = old[0] * g_old + new[0] * g_new;
                        old[1] = old[1] * g_old + new[1] * g_new;
                    }
                }
            }
            done += chunk;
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
            VoiceMode::ToStretched { from, slot, start_frame, len } => {
                self.render_to_stretched_raw(head, render_line, from, slot, start_frame, len, frame0, dst);
            }
            VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                self.render_reenter_natural_raw(
                    head,
                    render_line,
                    old_slot,
                    natural_line,
                    start_frame,
                    len,
                    frame0,
                    dst,
                );
            }
            VoiceMode::ToDirect { from, start_frame, len } => {
                let mut done = 0usize;
                // Bounded by `dst.len()`.
                while done < dst.len() {
                    let chunk = (dst.len() - done).min(BLEND_CHUNK);
                    let f_chunk = frame0.saturating_add(done as u64);
                    if let Some(out_chunk) = dst.get_mut(done..done + chunk) {
                        match from {
                            OutgoingVoice::Natural { line } => {
                                self.render_direct_raw(head, line, f_chunk, out_chunk);
                            }
                            OutgoingVoice::Stretched { slot } => {
                                self.render_slot_raw(slot, render_line, f_chunk, out_chunk);
                            }
                            OutgoingVoice::ToStretched { from: inner, slot, start_frame: s0, len: l0 } => {
                                self.render_to_stretched_raw(
                                    head,
                                    render_line,
                                    inner,
                                    slot,
                                    s0,
                                    l0,
                                    f_chunk,
                                    out_chunk,
                                );
                            }
                            OutgoingVoice::ReenterNatural { old_slot, natural_line, start_frame: s0, len: l0 } => {
                                self.render_reenter_natural_raw(
                                    head,
                                    render_line,
                                    old_slot,
                                    natural_line,
                                    s0,
                                    l0,
                                    f_chunk,
                                    out_chunk,
                                );
                            }
                        }
                        // Now render Direct into `mix_scratch` (no longer aliased) and blend into `out_chunk`.
                        let mut dir_buf = [SILENCE; BLEND_CHUNK];
                        if let Some(dir_chunk) = dir_buf.get_mut(..chunk) {
                            self.render_direct_raw(head, render_line, f_chunk, dir_chunk);
                            let idx0 = usize::try_from(f_chunk.saturating_sub(start_frame)).unwrap_or(usize::MAX);
                            for (i, (old, new)) in out_chunk.iter_mut().zip(dir_chunk.iter()).enumerate() {
                                let [g_old, g_new] = blend_at(idx0.saturating_add(i), len);
                                old[0] = old[0] * g_old + new[0] * g_new;
                                old[1] = old[1] * g_old + new[1] * g_new;
                            }
                        }
                    }
                    done += chunk;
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
                                let loop_id = if self.looping.is_some() { self.next_loop_id() } else { 0 };
                                let head =
                                    Playhead::new(self.frame, self.start_frames, start_pos, start_speed, loop_id);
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
                            head.finish_blend_if_done(self.frame);
                            head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            );
                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                            {
                                self.playback = Playback::UnderrunSilent { head };
                                if self.end_on_way_back_if_past_end(
                                    head,
                                    head.behind,
                                    pe.target_behind,
                                    pe.blend_len,
                                    snap,
                                    true,
                                ) {
                                    continue;
                                }
                            }
                            let mut fired_exit = None;
                            let Some(mut run_len) = self.step_loop_state(&mut head, file_rate, rem, &mut fired_exit)
                            else {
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
                            let exact_zero = head.line.exact_zero;
                            let loop_decoded = self.is_loop_decoded(file_rate, max_speed, exact_zero, snap);
                            let ready_ahead = self.ready_ahead_frames(file_rate, max_speed, exact_zero);
                            if snap.len.is_some() || loop_decoded || pos_now + ready_ahead <= snap.decoded as f64 {
                                // Each frame sounds where it would have without the hole, so the beat stays in time.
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

                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                                && self.end_on_way_back_if_past_end(
                                    head,
                                    head.behind,
                                    pe.target_behind,
                                    pe.blend_len,
                                    snap,
                                    true,
                                )
                            {
                                continue;
                            }
                            let over = self.frame >= head.start_heard_at;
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
                            if head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            ) {
                                self.maybe_prepare_after_tempo_move(head, underrun_fall);
                            }
                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                            {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                if self.end_on_way_back_if_past_end(
                                    head,
                                    head.behind,
                                    pe.target_behind,
                                    pe.blend_len,
                                    snap,
                                    true,
                                ) {
                                    continue;
                                }
                            }
                            let mut fired_exit = None;
                            let Some(mut run_len) = self.step_loop_state(&mut head, file_rate, rem, &mut fired_exit)
                            else {
                                if let Some(pe) = fired_exit
                                    && underrun_fall.is_none()
                                {
                                    if self.voice.active_slot().is_some()
                                        && matches!(
                                            self.voice,
                                            VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. }
                                        )
                                    {
                                        self.trigger_reenter_natural(
                                            head,
                                            pe.target_behind,
                                            pe.blend_len,
                                            None,
                                            pe.target_behind,
                                            file_rate,
                                        );
                                    } else if let Some(prep_slot) = self.preparing
                                        && let Some(s) =
                                            self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
                                    {
                                        s.start_session(self.frame, self.key_lock_ready_frames, None, pe.target_behind);
                                    }
                                }
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };
                                continue;
                            };
                            if let Some(pe) = fired_exit
                                && underrun_fall.is_none()
                            {
                                if self.voice.active_slot().is_some()
                                    && matches!(self.voice, VoiceMode::Stretched { .. } | VoiceMode::ToStretched { .. })
                                {
                                    self.trigger_reenter_natural(
                                        head,
                                        pe.target_behind,
                                        pe.blend_len,
                                        None,
                                        pe.target_behind,
                                        file_rate,
                                    );
                                } else if let Some(prep_slot) = self.preparing
                                    && let Some(s) = self.stretch_pool.as_mut().and_then(|p| p.slots.get_mut(prep_slot))
                                {
                                    s.start_session(self.frame, self.key_lock_ready_frames, None, pe.target_behind);
                                }
                            }
                            if head.pending_start_tempo.is_some() {
                                let rise_end = head.start_at().saturating_add(self.start_frames);
                                let until_rise_end =
                                    usize::try_from(rise_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
                                run_len = run_len.min(until_rise_end);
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
                                    self.finish_at_end_with_blend_fall(l, true, None);
                                    continue;
                                }
                                run_len = run_len.min(until_end);
                            }

                            let max_speed = head.line.max_speed_from(self.frame);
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
                                let extra = self.extra_stretch_lookahead(file_rate, max_speed, head.line.exact_zero);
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
                            if head.apply_pending_start_tempo(
                                self.frame,
                                self.start_frames,
                                self.tempo_frames,
                                file_rate,
                                self.rate,
                            ) {
                                self.maybe_prepare_after_tempo_move(head, underrun_fall);
                            }
                            self.finish_voice_blend_if_done();
                            self.playback = Playback::Sounding { head, rise_at, underrun_fall, underrun_line };

                            if head.blend.is_none()
                                && let Some(pe) = head.pending_exit
                                && self.end_on_way_back_if_past_end(
                                    head,
                                    head.behind,
                                    pe.target_behind,
                                    pe.blend_len,
                                    snap,
                                    true,
                                )
                            {
                                continue;
                            }
                            let over = self.frame >= head.start_heard_at;
                            let place =
                                head.place_at(self.frame, self.start_frames, file_rate, self.rate, self.looping);
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                                && over
                                && place >= l as f64
                            {
                                self.finish_at_end_with_blend_fall(l, true, None);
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

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        self.path.push(hand)
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.path.set_wheel(wheel);
    }

    fn render(&mut self, out: &mut [Frame]) {
        if out.is_empty() {
            return;
        }
        let mut snap = self.snapshot_track();
        self.apply_known_len(snap.len);

        let mut written = 0usize;
        let total = out.len();
        // Fixed upper bound: at most `total` segments plus queued presses and hand events.
        let max_iters = total.saturating_add(ROOM).saturating_add(HAND_ROOM).saturating_add(4);
        for _ in 0..max_iters {
            if written >= total {
                break;
            }
            // Bounded by `ROOM`: rule 55 says presses run before hand reports at the same frame.
            for _ in 0..ROOM {
                let due = self.queue.peek().is_some_and(|p| p.at <= self.frame);
                if !due {
                    break;
                }
                if let Some(item) = self.queue.pop() {
                    self.apply_press(item, &mut snap, true);
                }
            }

            self.sync_hand_at_frame(snap);

            let rem = total - written;
            let next_press = self.queue.peek().map(|p| p.at);
            let seg_len = if self.hand_mode.is_some() {
                match next_press {
                    Some(at) => usize::try_from(at.saturating_sub(self.frame)).unwrap_or(usize::MAX).min(rem),
                    None => rem,
                }
            } else {
                let next_hand = self.path.next_report_at();
                let next_event = match (next_press, next_hand) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                match next_event {
                    Some(at) => usize::try_from(at.saturating_sub(self.frame)).unwrap_or(usize::MAX).min(rem),
                    None => rem,
                }
            };
            if seg_len == 0 {
                break;
            }
            if let Some(seg) = out.get_mut(written..written + seg_len) {
                if self.hand_mode.is_some() {
                    let done = self.render_hand_segment(seg, snap);
                    written += done;
                    continue;
                }
                self.path.advance_idle(seg_len as u64);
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
            loop_beats: None,
            slip: false,
            ghost: None,
            tempo: self.tempo,
            speed: self.current_speed(),
            key_lock: self.key_lock,
            hand: self.is_hand_active(),
            missing: self.missing,
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.returned.pop()
    }

    fn set_rate(&mut self, rate: u32) {
        let mut snap = self.snapshot_track();
        self.apply_known_len(snap.len);

        // Rules 26 and 68: waiting presses and reports take effect first, in order and without sound.
        // Bounded by the room of both queues.
        let held = self.path.held();
        for _ in 0..ROOM.saturating_add(HAND_ROOM) {
            let report = self.path.next_report_at();
            if self.queue.peek().is_some_and(|press| report.is_none_or(|at| press.at <= at))
                && let Some(item) = self.queue.pop()
            {
                self.apply_press(item, &mut snap, false);
            } else if let Some(at) = report {
                self.take_waiting_reports(at, held, snap);
            } else {
                break;
            }
        }
        self.last_press_at = self.frame;

        if self.hand_mode.is_none()
            && matches!(self.state, State::Playing | State::Previewing)
            && self.looping.is_none()
            && let Some(l) = snap.len
            && self.current_position() >= l as f64
        {
            let was_heard = !matches!(self.playback, Playback::StartWaiting { .. });
            self.finish_at_end(l, was_heard, None);
        }

        let old_rate = self.rate;
        let pre_pos = self.current_position();
        // Rules 26 and 38: compute resume position at `old_rate` before updating `self.rate`.
        let resume_pos = matches!(self.state, State::Playing | State::Previewing).then(|| {
            let mut pos = round_pause_pos(pre_pos, snap.len);
            if let Some(lp) = self.looping {
                pos = wrap_paused_pos(pos, lp);
            }
            pos as f64
        });

        let new_rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, new_rate);
        let stop_frames = frames_in(STOP_MS, new_rate) as usize;
        let max_fall_frames = stop_frames.max(max_blend_frames(new_rate).saturating_mul(2));
        let tempo_frames = frames_in(TEMPO_MS, new_rate);
        let touch_frames = frames_in(TOUCH_MS, new_rate);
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
        self.touch_frames = touch_frames;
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

        // Rule 68: the hand stays on.
        if self.set_rate_hand(old_rate, new_rate, snap) {
            return;
        }

        if let Some(pos) = resume_pos {
            self.begin_start(pos, snap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sinc::track_pos;
    use crate::{Beats, LOOP_MS, LOOP_SHORT_MS, Track};
    use std::sync::Arc;

    fn loaded_frames(rate: u32, frames: &[Frame], beats: Beats) -> Loaded {
        Loaded { track: Track::from_frames(rate, frames), beats: Arc::new(beats) }
    }

    fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
        Stamped { press, at, heard }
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
        let b_full = (LOOP_MS * f64::from(rate) / 1000.0).floor() as usize;
        let short_min = (LOOP_SHORT_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([1000.0, 11_000.0, 21_000.0]);

        // Case 1: LoopOut takes effect 500 frames before J (500 >= 220, < 1764) -> 500-frame blend ending at J.
        let mut d1 = Engine::new(rate);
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
        let mut d2 = Engine::new(rate);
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
        let b = (LOOP_MS * f64::from(rate) / 1000.0).floor() as usize;
        let data = ramp_track(40_000);
        let beats = Beats::new([2000.0, 12_000.0, 22_000.0]);

        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        deck.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.press(stamp(s + 2000, s + 2000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 8000, s + 8000, Press::LoopOut)).unwrap();

        // Jump J = s + 12000, blend 0->1 is [J - b, J). Press Exit at J - 500 with heard = J - 1000 (lap 0).
        let j = s + 12_000;
        deck.press(stamp(j - 500, j - 1000, Press::LoopExit)).unwrap();

        let mut out = vec![SILENCE; (j as usize) + b + 100];
        deck.render(&mut out);

        assert_eq!(deck.status().looping, None);
        assert_eq!(deck.status().mark, None);

        // During [J - 500, J), the 0->1 blend finishes unchanged.
        let i = b - 100;
        let [go, gn] = blend_at(i, b);
        let want_first = data[12_000 - b + i][0] * go + data[2_000 - b + i][0] * gn;
        assert_eq!(out[j as usize - 100][0].to_bits(), want_first.to_bits());

        // Starting at J, return blend 1->0 runs for b frames.
        let k = b / 2;
        let [go, gn] = blend_at(k, b);
        let want_ret = data[2_000 + k][0] * go + data[12_000 + k][0] * gn;
        assert_eq!(out[j as usize + k][0].to_bits(), want_ret.to_bits());

        // After J + b, back on lap 0 bit-for-bit.
        assert_eq!(out[j as usize + b + 10][0].to_bits(), data[12_000 + b + 10][0].to_bits());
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
        let b_len = blend_frames(Loop { start: 4000, length: 8000.0 }, rate, rate);
        // At +8% from frame 0, straight place reaches 12_000 at `s + ceil(12_000 / 1.08) = 96 + 11_112 = 11_208`.
        let jump = s + (12_000.0 / 1.08_f64).ceil() as u64;

        // 1. Exit after lap 1 began (`at = jump + 400`), heard in lap 0 (`jump - 400`), so lap 0 is past `12_000`.
        let at_after = jump + 400;
        let run_case = |make: Option<MakeStretch>, kl: bool, at_exit: u64, heard_exit: u64, block: usize| {
            let mut deck = Engine::with_key_lock(rate, make);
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

        // 2. Exit mid-blend (`at = jump - 500`, `heard = jump - 1000`): pending_exit fires at `jump` past the end.
        let at_mid = jump - 500;
        let (off_ch, _, off_ch_end) = run_case(None, false, at_mid, jump - 1000, 64);
        let (kl_ch, _, kl_ch_end) = run_case(Some(make_middle_320), true, at_mid, jump - 1000, 64);
        let (kl_ch_1, _, _) = run_case(Some(make_middle_320), true, at_mid, jump - 1000, 1);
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

        // Expected lap-1 position at `play_heard`: straight place minus O(1) = 8000.
        let expected_pos = ((play_heard - s) as f64 * 1.08 - 8000.0).round();

        for (make, kl) in [(None, false), (Some(make_middle_512 as MakeStretch), true)] {
            // Case A: Play heard 50 frames BEFORE `at_exit` -> rule 13 late pause at lap-1's heard position.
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
}
