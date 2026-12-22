use crate::falls::{BlendFall, Fall, FallCtx, Falls};
use crate::history::{ExitShift, HistoryRing};
use crate::loops::{
    ActiveBlend, BLEND_CHUNK, Mark, PendingExit, ReturnBlend, SAME, beats_inclusive, blend_frames, jump_blend_len,
    lap_at_place, max_blend_frames, min_loop_frames, short_blend_frames, whole_beat_length, wrap_paused_pos,
};
use crate::place::{Playhead, fall_before_underrun, round_pause_pos};
use crate::ring::{QueuedPress, RingQueue};
use crate::sinc::{SincScratch, SincTable};
use crate::{
    Deck, Frame, HEARD_MAX, LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop, MAX_FRAMES, Press, ROOM, SILENCE,
    Stamped, State, Status, rise,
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
        /// Output frame where the volume began to rise: `head.start_at`, or the end of the last hole (rule 24).
        rise_at: u64,
        /// Output frame where a decode-underrun fall began, if one is running.
        underrun_fall: Option<u64>,
    },
    /// Silent after an underrun fall finished; position and loop laps keep moving forward.
    UnderrunSilent {
        head: Playhead,
    },
}

/// The real deck. Its rules are in `engine/SPEC.md` (rules 1 to 39).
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
    mark: Option<Mark>,
    looping: Option<Loop>,
    loop_seq: u32,
    /// Longest blend at a jump, in milliseconds (rule 31).
    loop_ms: f64,
    missing: u64,

    playback: Playback,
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
    max_heard_frames: u64,
    rise_start: Box<[f32]>,
    rise_stop: Box<[f32]>,
    falls: Falls,
    history: HistoryRing,
    sinc: SincTable,
    read_scratch: SincScratch,
    blend_scratch: Box<[Frame]>,
}

impl Engine {
    /// A deck without a track. `rate` is the sound card's rate. Everything the deck will ever need is reserved here.
    pub fn new(rate: u32) -> Engine {
        let rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, rate);
        let stop_frames = frames_in(STOP_MS, rate) as usize;
        // Room for a finishing loop blend followed by its rule 29 way-back fall (up to 2 * LOOP_LONG_MS).
        let max_fall_frames = stop_frames.max(max_blend_frames(rate).saturating_mul(2));
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, rate);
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
            mark: None,
            looping: None,
            loop_seq: 0,
            loop_ms: LOOP_MS,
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
            falls: Falls::new(max_fall_frames),
            history: HistoryRing::new(max_heard_frames),
            sinc: SincTable::new(rate),
            read_scratch: SincScratch::new(),
            blend_scratch: vec![SILENCE; BLEND_CHUNK].into_boxed_slice(),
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

    /// Track frames needed ahead of position before starting or resuming after an underrun.
    fn ready_ahead_frames(&self, file_rate: u32) -> f64 {
        let fifty_ms = frames_in(READY_MS, file_rate).max(1) as f64;
        // Also exceed one fall length + 1 frame so bad low rates cannot enter Sounding and immediately underrun.
        let min_for_fall = fall_before_underrun(self.stop_frames, file_rate, self.rate) + 1.0;
        fifty_ms.max(min_for_fall)
    }

    /// Whether the active loop's end (plus sinc reach) is already decoded (rule 37).
    fn is_loop_decoded(&self, file_rate: u32, snap: TrackSnap) -> bool {
        self.looping.is_some_and(|lp| lp.end() + SincTable::reach(file_rate, self.rate) as f64 <= snap.decoded as f64)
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
        if let Some(mut lp) = self.looping {
            if lp.start >= l {
                self.looping = None;
                if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                    head.loop_id = 0;
                }
            } else if lp.end() > l as f64 + 1.0 {
                lp.length = l as f64 - lp.start as f64;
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
                    self.finish_at_end_with_blend_fall(l, was_heard, None);
                }
            }
        }
    }

    /// Auto-pauses at `len`, letting any active blend finish and fall without clicking (rule 29).
    fn finish_at_end_with_blend_fall(&mut self, len: u64, was_heard: bool, explicit_end_frame: Option<u64>) {
        if let Playback::Sounding { head, rise_at, underrun_fall } = self.playback
            && let Some(b) = head.blend
            && self.frame < b.end_frame()
        {
            if b.back.is_some() {
                self.begin_return_blend_fall(head, b, rise_at, underrun_fall, len);
            } else if b.guard_start.is_none() {
                // After a hole, the lap that was left doesn't sound any more (rule 37).
                let left_len = if b.alone { 0 } else { b.len };
                self.begin_blend_fall(head, b.old_behind, b.start_frame, left_len, rise_at, underrun_fall, len);
            } else {
                self.begin_chained_blend_fall(head, b, rise_at, underrun_fall, len);
            }
        }
        self.finish_at_end(len, was_heard, explicit_end_frame);
    }

    /// Auto-pauses when playback reaches the end of the track (rules 12, 13, 16).
    fn finish_at_end(&mut self, len: u64, was_heard: bool, explicit_end_frame: Option<u64>) {
        let was_previewing = self.state == State::Previewing;
        let ended = if self.state == State::Playing && was_heard {
            match self.playback {
                Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                    let end_frame = match explicit_end_frame {
                        Some(frame) => frame,
                        None => {
                            // After a hole at the end, the length can become known long after the place went past it.
                            let since = usize::try_from(self.frame.saturating_sub(head.start_at)).unwrap_or(usize::MAX);
                            let file_rate = self.track.as_ref().map_or(self.rate, |loaded| loaded.track.rate());
                            let behind = head.position_behind_at(self.frame, self.start_frames, file_rate, self.rate);
                            let until_end =
                                head.frames_until_end(behind, 0, self.start_frames, file_rate, self.rate, len, since);
                            head.start_at.saturating_add(until_end as u64).max(head.voice_since).min(self.frame)
                        }
                    };
                    Some(EndedInfo { end_frame, head })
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

    /// Computes the paused position for rule 10.
    fn pause_position_at(&self, heard: u64, head: Playhead, len: Option<u64>) -> u64 {
        let start_heard_at = head.start_at.saturating_add(self.start_frames);
        let raw = if heard < start_heard_at {
            head.start_pos
        } else if heard < self.frame {
            self.history.get(heard).pos
        } else if head.pending_exit.is_some()
            && let Some(loaded) = &self.track
        {
            // This frame isn't in the history yet, and the Exit already counts for it (rule 29).
            let entry = head.heard_at(self.frame, self.start_frames, loaded.track.rate(), self.rate);
            self.history.corrected(self.frame, entry).pos
        } else {
            self.current_position()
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

    /// Starts playback from `start_pos` at `self.frame`, waiting for 50 ms if still decoding (rules 4, 24, 37).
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
        let ready_ahead = self.ready_ahead_frames(file_rate);
        if snap.len.is_some() || self.is_loop_decoded(file_rate, snap) || start_pos + ready_ahead <= snap.decoded as f64
        {
            let (loop_id, loop_spec) = match self.looping {
                Some(lp) => (self.next_loop_id(), lp),
                None => (0, Loop { start: 0, length: 0.0 }),
            };
            self.playback = Playback::Sounding {
                head: Playhead::new(self.frame, start_pos, loop_id, loop_spec),
                rise_at: self.frame,
                underrun_fall: None,
            };
        } else {
            self.playback = Playback::StartWaiting { start_pos };
        }
    }

    /// What sounds now begins to fall (rules 5, 6 and 35).
    fn begin_fall(&mut self, snap: TrackSnap) {
        let Playback::Sounding { head, rise_at, underrun_fall } = self.playback else {
            return;
        };
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.frame == rise_at {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let active_blend = head.blend.filter(|b| self.frame < b.end_frame());
        let behind = match active_blend {
            Some(b) => b.dest_behind(),
            None => head.behind,
        };
        let mut len = self.stop_frames;
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            len = len.min(self.stop_frames.saturating_sub(since));
        }
        // Cut the fall only after both voices of any running blend have passed the end of the track (rules 8 and 35).
        if let Some(l) = snap.len {
            let k0 = self.frame.saturating_sub(head.start_at);
            let latest_behind = match active_blend {
                Some(b) => b.old_behind.max(b.new_behind),
                None => behind,
            };
            len = head.frames_until_end(latest_behind, k0, self.start_frames, file_rate, self.rate, l, len);
        }
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            start_at: head.start_at,
            start_pos: head.start_pos,
            behind,
            blend: active_blend,
            blend_fall: BlendFall::None,
            rise_at,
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

    /// Lets the previously playing lap fall with the blend curve when a rule 29 way back lands past the end of the track.
    #[allow(clippy::too_many_arguments)]
    fn begin_blend_fall(
        &mut self,
        head: Playhead,
        old_behind: u64,
        blend_start: u64,
        blend_len: usize,
        rise_at: u64,
        underrun_fall: Option<u64>,
        track_len: u64,
    ) {
        if self.frame == rise_at || blend_len == 0 {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let blend_end = blend_start.saturating_add(blend_len as u64);
        let mut len = usize::try_from(blend_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            len = len.min(self.stop_frames.saturating_sub(since));
        }
        let k0 = self.frame.saturating_sub(head.start_at);
        len = head.frames_until_end(old_behind, k0, self.start_frames, file_rate, self.rate, track_len, len);
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            start_at: head.start_at,
            start_pos: head.start_pos,
            behind: old_behind,
            blend: None,
            blend_fall: BlendFall::Simple { start: blend_start, len: blend_len },
            rise_at,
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

    /// Lets an active loop blend finish and then fall via its rule 29 way-back curve when the old lap reaches
    /// `track_len` after an Exit mid-blend.
    fn begin_chained_blend_fall(
        &mut self,
        head: Playhead,
        b: ActiveBlend,
        rise_at: u64,
        underrun_fall: Option<u64>,
        track_len: u64,
    ) {
        if self.frame == rise_at {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let blend_end = b.end_frame();
        let new_at_end = head.voice_place_at(b.new_behind, blend_end, self.start_frames, file_rate, self.rate);
        let (blend_fall, mut total_end) = if new_at_end < track_len as f64 {
            let fall_len = head.pending_exit.map_or(b.len, |pe| pe.blend_len);
            if fall_len > 0 {
                (BlendFall::Simple { start: blend_end, len: fall_len }, blend_end.saturating_add(fall_len as u64))
            } else {
                (BlendFall::None, blend_end)
            }
        } else {
            (BlendFall::None, blend_end)
        };
        if let Some(fall_start) = underrun_fall {
            total_end = total_end.min(fall_start.saturating_add(self.stop_frames as u64));
        }
        let max_len = usize::try_from(total_end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
        let k0 = self.frame.saturating_sub(head.start_at);
        let latest_behind = b.old_behind.max(b.new_behind);
        let len = head.frames_until_end(latest_behind, k0, self.start_frames, file_rate, self.rate, track_len, max_len);
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            start_at: head.start_at,
            start_pos: head.start_pos,
            behind: b.new_behind,
            blend: Some(b),
            blend_fall,
            rise_at,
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

    /// Lets the incoming loop lap fall with `n1 * (1 - n2)` when a rule 29 double-blend reaches the end of the track.
    fn begin_return_blend_fall(
        &mut self,
        head: Playhead,
        b: ActiveBlend,
        rise_at: u64,
        underrun_fall: Option<u64>,
        track_len: u64,
    ) {
        if self.frame == rise_at {
            return;
        }
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let mut len = usize::try_from(b.end_frame().saturating_sub(self.frame)).unwrap_or(usize::MAX);
        if let Some(fall_start) = underrun_fall {
            let since = usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
            len = len.min(self.stop_frames.saturating_sub(since));
        }
        let k0 = self.frame.saturating_sub(head.start_at);
        len = head.frames_until_end(b.new_behind, k0, self.start_frames, file_rate, self.rate, track_len, len);
        if len == 0 {
            return;
        }
        let end = self.frame.saturating_add(len as u64);
        let fall = Fall {
            start_at: head.start_at,
            start_pos: head.start_pos,
            behind: b.new_behind,
            blend: None,
            blend_fall: BlendFall::ReturnNew(b),
            rise_at,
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
        if with_fall && let Playback::Sounding { rise_at, underrun_fall, .. } = self.playback {
            self.begin_blend_fall(head, old_behind, self.frame, blend_len, rise_at, underrun_fall, l);
        }
        self.finish_at_end(l, true, Some(self.frame));
        true
    }

    /// Adds every fall to `out`, whose first frame is `self.frame`.
    fn add_falls(&mut self, out: &mut [Frame]) {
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
        self.falls.add_to(out, &mut ctx, &mut self.returned);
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

    /// Handles `Press::LoopOut` (rules 28 and 33).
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
            if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
                head.start_loop(id, lp);
            }
        }
    }

    /// Handles `Press::LoopExit` (rule 29).
    fn apply_loop_exit(&mut self, heard: u64, snap: TrackSnap, with_fall: bool) {
        self.mark = None;
        let Some(lp) = self.looping.take() else {
            return;
        };
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        let b_len = blend_frames(LOOP_SHORT_MS, lp, file_rate, self.rate);
        let start_frames = self.start_frames;
        let card_rate = self.rate;
        let now = self.frame;

        let mut new_shift = None;
        if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &mut self.playback {
            head.finish_blend_if_done(now);
            let target_lap = head.target_lap();
            let current_id = head.loop_id;
            let shift_lp = head.loop_spec;
            if target_lap > 0 {
                let start_heard_at = head.start_at.saturating_add(start_frames);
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
                    let leaving_heard =
                        head.blend.is_some_and(|b| b.loop_id != 0 && b.loop_id == current_id && b.old_lap == heard_lap);
                    if leaving_heard && let Some(b) = &mut head.blend {
                        let rem1 = usize::try_from(b.end_frame().saturating_sub(now)).unwrap_or(usize::MAX);
                        let r_len = rem1.max(short_blend_frames(card_rate));
                        head.base_behind = b.old_behind;
                        if b.alone {
                            // The new lap sounds alone already (rule 37), so there is nothing to multiply.
                            *b = ActiveBlend {
                                old_behind: b.new_behind,
                                new_behind: b.old_behind,
                                old_lap: b.new_lap,
                                new_lap: 0,
                                start_frame: now,
                                len: r_len,
                                alone: false,
                                ..*b
                            };
                        } else {
                            b.back = Some(ReturnBlend { start_frame: now, len: r_len });
                        }
                        b.loop_id = 0;
                        b.guard_start = None;
                        b.rebase_on_end = None;
                        head.voice_since = now;
                        head.lap = 0;
                        new_shift =
                            Some(ExitShift { until: now, loop_id: current_id, lp: shift_lp, target_lap: heard_lap });
                    } else {
                        let target_behind = match head.blend {
                            Some(b) if b.rebase_on_end.is_some() && heard_lap == b.old_lap => b.old_behind,
                            _ => head.base_behind.saturating_add(shift_lp.behind(heard_lap)),
                        };
                        if head.blend.is_some() {
                            head.pending_exit = Some(PendingExit { target_behind, blend_len: b_len });
                            // For every later press, also while the way back still waits.
                            new_shift = Some(ExitShift {
                                until: u64::MAX,
                                loop_id: current_id,
                                lp: shift_lp,
                                target_lap: heard_lap,
                            });
                        } else if b_len == 0 {
                            head.behind = target_behind;
                            head.base_behind = target_behind;
                            head.voice_since = now;
                            head.lap = 0;
                            new_shift = Some(ExitShift {
                                until: now,
                                loop_id: current_id,
                                lp: shift_lp,
                                target_lap: heard_lap,
                            });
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
                                rebase_on_end: None,
                                back: None,
                                alone: false,
                            });
                            head.base_behind = target_behind;
                            head.voice_since = now;
                            head.lap = 0;
                            new_shift = Some(ExitShift {
                                until: now,
                                loop_id: current_id,
                                lp: shift_lp,
                                target_lap: heard_lap,
                            });
                        }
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
            if with_fall {
                self.finish_at_end_with_blend_fall(l, was_heard, Some(now));
            } else {
                self.finish_at_end(l, was_heard, Some(now));
            }
        }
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
                if plays && with_fall {
                    self.begin_fall(*snap);
                }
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
                    self.falls.send_away(old, &mut ctx, &mut self.returned);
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
                            self.begin_fall(*snap);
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
                            self.begin_fall(*snap);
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
                            let mut beat_at_track_end = false;
                            if self.quantize
                                && let Some(loaded) = &self.track
                            {
                                if let Some(beat) = loaded.beats.nearest(self.position, snap.len) {
                                    new_cue = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                                    snapped_to_beat = true;
                                }
                                // Rule 34: a beat at the end of the track, up to one frame after it, counts too when the
                                // deck is in a loop. `nearest` leaves out a beat on its own limit, so that is a frame later.
                                beat_at_track_end = snap.len.is_some_and(|l| {
                                    let beat = loaded.beats.nearest(self.position, Some(l.saturating_add(2)));
                                    beat.is_some_and(|beat| beat.round() >= l as f64 && beat - l as f64 <= 1.0 + SAME)
                                });
                            }
                            if let Some(l) = snap.len
                                && l > 0
                            {
                                new_cue = new_cue.min(l - 1);
                            }
                            // Rule 34: Cue with quantize on, paused inside the loop, goes to the start when the
                            // nearest beat is the end of the loop or after it.
                            if let Some(lp) = self.looping
                                && pos >= lp.start
                                && pos < lp.start.saturating_add(lp.behind(1))
                                && (beat_at_track_end
                                    || snapped_to_beat
                                        && new_cue.saturating_add(1) >= lp.start.saturating_add(lp.behind(1)))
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
                        self.begin_fall(*snap);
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
            Press::LoopExit => {
                if heard < self.ignore_before {
                    return;
                }
                self.apply_loop_exit(heard, *snap, with_fall);
            }
        }
    }

    /// Starts any due Exit-return blend or loop blend at `self.frame`, and returns the max frames until the next blend
    /// event (`Some(limit)`), or `None` if a zero-frame lap jump occurred and the caller should re-check.
    fn step_loop_state(&mut self, head: &mut Playhead, file_rate: u32, snap: TrackSnap, rem: usize) -> Option<usize> {
        let now = self.frame;
        head.finish_blend_if_done(now);

        if head.blend.is_none()
            && let Some(pe) = head.pending_exit.take()
        {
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
                rebase_on_end: None,
                back: None,
                alone: false,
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
            let b_full = blend_frames(self.loop_ms, lp, file_rate, self.rate);
            let trigger = j.saturating_sub(b_full as u64);
            if now >= trigger {
                let straight_now = head.straight_place_at(now, self.start_frames, file_rate, self.rate);
                let new_lap = lap_at_place(lp, straight_now).max(next_lap);
                let new_behind = head.base_behind.saturating_add(lp.behind(new_lap));
                let short_min = short_blend_frames(self.rate);
                let mut actual_len = jump_blend_len(now, j, b_full, short_min);
                if j < now.saturating_add(short_min as u64) && actual_len > short_min {
                    let k0 = now.saturating_sub(head.start_at);
                    let left = head.frames_until_file_end(
                        head.behind,
                        k0,
                        self.start_frames,
                        file_rate,
                        self.rate,
                        snap.len,
                        snap.decoded,
                        actual_len,
                    );
                    if left >= short_min && left < actual_len {
                        actual_len = left;
                    }
                }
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
                    rebase_on_end: None,
                    back: None,
                    alone: false,
                });
                return Some(rem.min(actual_len));
            }
            let until_trigger = usize::try_from(trigger.saturating_sub(now)).unwrap_or(usize::MAX);
            return Some(rem.min(until_trigger));
        }

        Some(rem)
    }

    /// Reads `dst` from `head` (one voice or a two-voice blend), then applies start rise and underrun fall envelopes.
    fn render_head(&mut self, head: Playhead, rise_at: u64, underrun_fall: Option<u64>, dst: &mut [Frame]) {
        let Some(loaded) = &self.track else {
            dst.fill(SILENCE);
            return;
        };
        let k0 = self.frame.saturating_sub(head.start_at);
        if let Some(b) = head.blend {
            let mut done = 0usize;
            let max_chunk = self.blend_scratch.len().clamp(1, BLEND_CHUNK);
            // Bounded by `dst.len()`.
            while done < dst.len() {
                let chunk = (dst.len() - done).min(max_chunk);
                let k_chunk = k0.saturating_add(done as u64);
                let frame_chunk = self.frame.saturating_add(done as u64);
                if let (Some(out_chunk), Some(new_buf)) =
                    (dst.get_mut(done..done + chunk), self.blend_scratch.get_mut(..chunk))
                {
                    self.sinc.read_span(
                        &loaded.track,
                        head.start_pos,
                        b.old_behind,
                        k_chunk,
                        self.start_frames,
                        self.rate,
                        out_chunk,
                        &mut self.read_scratch,
                    );
                    self.sinc.read_span(
                        &loaded.track,
                        head.start_pos,
                        b.new_behind,
                        k_chunk,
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
            self.sinc.read_span(
                &loaded.track,
                head.start_pos,
                head.behind,
                k0,
                self.start_frames,
                self.rate,
                dst,
                &mut self.read_scratch,
            );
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
                    let loop_decoded = self.is_loop_decoded(file_rate, snap);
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
                            let ready_ahead = self.ready_ahead_frames(file_rate);
                            if snap.len.is_some() || loop_decoded || start_pos + ready_ahead <= snap.decoded as f64 {
                                let (loop_id, loop_spec) = match self.looping {
                                    Some(lp) => (self.next_loop_id(), lp),
                                    None => (0, Loop { start: 0, length: 0.0 }),
                                };
                                self.playback = Playback::Sounding {
                                    head: Playhead::new(self.frame, start_pos, loop_id, loop_spec),
                                    rise_at: self.frame,
                                    underrun_fall: None,
                                };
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
                            // Rule 37: laps and their blends go on at the same moments, without sound.
                            let Some(mut run_len) = self.step_loop_state(&mut head, file_rate, snap, rem) else {
                                self.playback = Playback::UnderrunSilent { head };
                                continue;
                            };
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
                            let ready_ahead = self.ready_ahead_frames(file_rate);
                            if snap.len.is_some() || loop_decoded || pos_now + ready_ahead <= snap.decoded as f64 {
                                // Each frame sounds where it would have without the hole, so the beat stays in time.
                                head.come_back_alone();
                                self.playback = Playback::Sounding { head, rise_at: self.frame, underrun_fall: None };
                                continue;
                            }
                            if let Some(l) = snap.len
                                && self.looping.is_none()
                            {
                                let k0 = self.frame.saturating_sub(head.start_at);
                                let behind =
                                    head.position_behind_at(self.frame, self.start_frames, file_rate, self.rate);
                                let until_end = head.frames_until_end(
                                    behind,
                                    k0,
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
                            self.playback = Playback::UnderrunSilent { head };

                            let over = self.frame.saturating_sub(head.start_at) >= self.start_frames;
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
                        Playback::Sounding { mut head, rise_at, underrun_fall } => {
                            head.finish_blend_if_done(self.frame);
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
                            let Some(mut run_len) = self.step_loop_state(&mut head, file_rate, snap, rem) else {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall };
                                continue;
                            };
                            let k0 = self.frame.saturating_sub(head.start_at);

                            if let Some(l) = snap.len
                                && self.looping.is_none()
                            {
                                let behind =
                                    head.position_behind_at(self.frame, self.start_frames, file_rate, self.rate);
                                let until_end = head.frames_until_end(
                                    behind,
                                    k0,
                                    self.start_frames,
                                    file_rate,
                                    self.rate,
                                    l,
                                    run_len,
                                );
                                if until_end == 0 {
                                    self.playback = Playback::Sounding { head, rise_at, underrun_fall };
                                    self.finish_at_end_with_blend_fall(l, true, None);
                                    continue;
                                }
                                run_len = run_len.min(until_end);
                            }

                            if let Some(fall_start) = underrun_fall {
                                let since =
                                    usize::try_from(self.frame.saturating_sub(fall_start)).unwrap_or(usize::MAX);
                                if since >= self.stop_frames {
                                    self.playback = Playback::UnderrunSilent { head };
                                    continue;
                                }
                                run_len = run_len.min(self.stop_frames - since);
                            } else if snap.len.is_none() && !loop_decoded {
                                let ur_behind =
                                    head.underrun_behind(self.start_frames, file_rate, self.rate, snap.decoded);
                                let until_ur = head.frames_until_underrun(
                                    ur_behind,
                                    k0,
                                    self.start_frames,
                                    self.stop_frames,
                                    file_rate,
                                    self.rate,
                                    snap.decoded,
                                    run_len,
                                );
                                if until_ur == 0 {
                                    self.playback =
                                        Playback::Sounding { head, rise_at, underrun_fall: Some(self.frame) };
                                    continue;
                                }
                                run_len = run_len.min(until_ur);
                            }
                            if run_len == 0 {
                                self.playback = Playback::Sounding { head, rise_at, underrun_fall };
                                continue;
                            }

                            if let Some(dst) = out.get_mut(done..done + run_len) {
                                self.render_head(head, rise_at, underrun_fall, dst);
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
                            self.playback = Playback::Sounding { head, rise_at, underrun_fall };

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
                            let over = self.frame.saturating_sub(head.start_at) >= self.start_frames;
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
            let mut place = self.current_position();
            // Rules 29 and 38: a way back that still waits has taken place.
            if let Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } = &self.playback
                && let Some(back) = head.pending_exit
                && let Some(loaded) = &self.track
            {
                let file_rate = loaded.track.rate();
                place = head.voice_place_at(back.target_behind, self.frame, self.start_frames, file_rate, self.rate);
            }
            let mut pos = round_pause_pos(place, snap.len);
            if let Some(lp) = self.looping {
                pos = wrap_paused_pos(pos, lp, snap.len);
            }
            pos as f64
        });

        let new_rate = rate.clamp(1, MAX_RATE);
        let start_frames = frames_in(START_MS, new_rate);
        let stop_frames = frames_in(STOP_MS, new_rate) as usize;
        let max_fall_frames = stop_frames.max(max_blend_frames(new_rate).saturating_mul(2));
        let max_heard_frames = frames_in(HEARD_MAX * 1000.0, new_rate);

        self.rate = new_rate;
        self.rate_change_frame = self.frame;
        self.start_frames = start_frames;
        self.stop_frames = stop_frames;
        self.max_heard_frames = max_heard_frames;
        self.rise_start = rise(start_frames as usize);
        self.rise_stop = rise(stop_frames);
        self.falls.reset(max_fall_frames, &mut self.returned);
        self.history.reset(max_heard_frames);
        self.sinc.set_rate(new_rate);
        self.ended_while_playing = None;

        if let Some(pos) = resume_pos {
            self.begin_start(pos, snap);
        }
    }

    fn set_loop_blend(&mut self, ms: f64) {
        if ms.is_nan() {
            return;
        }
        self.loop_ms = ms.clamp(LOOP_SHORT_MS, LOOP_LONG_MS);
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
